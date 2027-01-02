// SPDX-License-Identifier: CC0-1.0

//! The Automation slice: an automation execution a caller started, the step executions it
//! is made of, and the walk through them the clock owes.
//!
//! `StartAutomationExecution` resolves the Automation runbook a start names, reads the
//! steps out of that version's content ([`runbook`]), resolves the execution's parameters
//! against the ones the runbook declares and writes ONE
//! [`AutomationExecutionRecord`] here; `GetAutomationExecution` reports that record. An
//! execution is keyed by `(region, execution id)`: an automation runs at the Systems
//! Manager endpoint of one Region and is identified there by the id the start minted.
//!
//! # What runs, and what does not
//!
//! An execution is minted `Pending` — nothing has picked it up yet — and the service picks
//! it up [`PICKUP_DELAY`] later, which is the one transition this emulator owes a start.
//! From then on the walk runs the steps the runbook declares, in the order its `nextStep`
//! and `onFailure` members lay out, and every status, instant and input it reports is
//! COMPUTED by that walk:
//!
//! * `aws:branch` decides its own choice from the execution's own values and goes to the
//!   step that choice names ([`runbook::holds`]) — the whole of what that action does;
//! * `aws:sleep` waits out the span its `Duration` names, or until the instant its
//!   `Timestamp` names, read with the one ISO 8601 reading this emulator has
//!   (`service_common::iso8601_span`). That wait is the span the RUNBOOK asked for and it
//!   keeps its value on the HOST's clock: the step is reported `InProgress` and the execution
//!   stands at it until that instant has arrived, so a caller can stop, signal or read the
//!   execution standing there, whatever span the runbook asked for
//!   ([`AutomationExecutionRecord::materialize_due`]);
//! * `aws:changeInstanceState` brings the Amazon EC2 instances its `InstanceIds` name to
//!   the state its `DesiredState` asks for, by calling THAT service — the instance is its
//!   resource and the transition is its own — and the step is reported `InProgress` until
//!   that service reports every named instance at a state the step accepts
//!   ([`instance_state`]);
//! * `aws:pause` stops the walk with the step `Waiting`, which is what the action does:
//!   the execution resumes on the `Resume` signal a caller sends
//!   (`crate::ops::send_automation_signal`), and `aws:approve` waits the same way for the
//!   `Approve` or `Reject` signal its approvers send. An `Interactive` execution waits the
//!   same way, before each step, for the `StartStep` signal that mode requires;
//! * `aws:loop` runs the steps its own `Steps` declares once per iteration — once per value
//!   of its `Iterators`, or for as long as its `LoopCondition` holds, and never more than its
//!   `MaxIterations` ([`runbook::loop_of`]). The iterations are walked HERE: every step of a
//!   loop's body is a step of this same runbook, materialised as a step execution of its own
//!   that reports the loop step as its `ParentStepDetails`;
//! * `aws:executeAwsApi`, `aws:executeScript`, `aws:assertAwsResourceProperty`,
//!   `aws:waitForAwsResourceProperty`, `aws:createTags` and `aws:runCommand` are RUN, but not
//!   here: the walk resolves their inputs and PARKS at the step, because each of them
//!   dispatches a call into this emulator or runs caller-supplied code, and neither can be
//!   done under this store's lock. The step is
//!   reported `InProgress` until the host has run it ([`actions`]), which is what records its
//!   `Outputs` and moves the walk on — and a wait for a resource property stays parked, read
//!   again by each call, until the property is at a value the step accepts or the step
//!   outlives its own `timeoutSeconds`.
//!
//! Every other action runs somewhere this emulator does not reach — a managed node's agent,
//! another orchestration service — so the walk runs NOTHING for it and reports the step
//! `Failed` with a failure message naming the action it did not run. Nothing here reports a
//! step as having succeeded, produced output or taken time unless the walk above, or the
//! host run it parked for, did that work.
//!
//! A step that declares a `timeoutSeconds` is held to it whatever it is waiting for: the
//! window opens when the step does and a step still running when it closes ends `TimedOut`,
//! which ends the execution `TimedOut` when that step is critical
//! ([`AutomationExecutionRecord::time_out_step`]). The window is the step's OWN, so a step
//! waiting on nothing but its own clock is held to it on the execution's own clock — a wait
//! longer than the window the runbook gave it ends `TimedOut` as soon as the walk is asked,
//! and one that fits inside it ends `Success` — while a step waiting for another party is held
//! to it in host time. A step that declares a `maxAttempts` is
//! given that many TRIES of its action: a try that fails does not fail the step while another
//! is left, so the walk runs its action again
//! ([`AutomationExecutionRecord::retry_failed_step`]) and the step is failed only once its
//! tries are spent.
//!
//! # Rate control
//!
//! A start that names a `TargetParameterName` and a `Targets` entry is a rate-controlled
//! automation: "A key-value mapping to target resources" resolves to a set of VALUES, and
//! each of them gets its own execution with that parameter bound to it and
//! `ParentAutomationExecutionId` naming the start's own execution
//! ([`ComAmazonawsSsmAmazonssmState::advance_automations`]). `MaxConcurrency` is how many
//! of those child executions run at a time and `MaxErrors` how many of them may fail
//! before the rest are cancelled, both read through [`rate_count`]. The parent runs no
//! step of its own: its status is the aggregate of its children's.
//!
//! # What one call does
//!
//! The walk is pure computation and runs under the one store lock, so what it can do in
//! one call is bounded by this store's own bounds rather than by the request: at most
//! [`MAX_EXECUTIONS_RETAINED`] executions are held at all and [`MAX_CONCURRENT_EXECUTIONS`]
//! of one Region's are walkable, each walks at most [`MAX_STEP_ENTRIES`] steps of a runbook
//! whose whole content was admitted within the document-content limit
//! ([`super::MAX_DOCUMENT_CONTENT`]), an execution holds at most [`MAX_STEP_RECORDS`] step
//! executions however many iterations its loops run, each branch condition is bounded in
//! depth ([`runbook`]), and what resolving those steps' references may EXPAND that content
//! into
//! is bounded per execution by [`runbook::MAX_RESOLVED_INPUT_BYTES`] — the one cap on the
//! product of how many references a runbook carries and how long each of them resolves to.
//! Nothing in it sleeps, reads a clock twice, allocates from a size the request chose or
//! reaches outside this store.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use ::serde_json::{Map, Value};

use crate::ops::types::{
    AlarmConfiguration, AlarmStateInformation, AutomationExecution, FailureDetails,
    ParentStepDetails, ResolvedTargets, StepExecution, Target, TargetLocation, TargetsSummary,
};

use super::ComAmazonawsSsmAmazonssmState;

/// The Automation runbook an execution walks: the steps its content declares and the
/// decisions they carry.
pub mod runbook;

/// The report of the executions a Region holds: which of them a request's filters select,
/// and the metadata each is reported as.
pub mod report;

/// The step actions a HOST run performs: the API call an `aws:executeAwsApi` step makes and
/// the script an `aws:executeScript` step runs, neither of which can happen under this
/// store's lock.
pub mod actions;

/// The `aws:changeInstanceState` action: the step that changes the state of the Amazon EC2
/// instances it names, in that service itself.
pub mod instance_state;

/// The system variables every execution resolves its steps' references against: the
/// `automation:` and `global:` namespaces Systems Manager binds whatever the runbook declares.
pub mod system_variables;

/// The inputs each Automation ACTION defines, and the refusal of a runbook whose step
/// declares one its action does not.
pub mod action_inputs;

/// The CloudWatch alarms a RUNNING execution's `AlarmConfiguration` names: the poll of their
/// state between steps, and the cancellation an alarming or unreadable one earns.
pub mod alarm_watch;
mod signal_wording;
pub use signal_wording::*;

pub use system_variables::system_variables;

/// The `AutomationExecutionStatus` an execution is minted with: nothing has picked it up
/// yet. From the modelled enum (`crate::ops::types::AUTOMATION_EXECUTION_STATUS_VALUES`).
pub const STATUS_PENDING: &str = "Pending";

/// The `AutomationExecutionStatus` of an execution the service has picked up and is
/// walking (same enum).
pub const STATUS_IN_PROGRESS: &str = "InProgress";

/// The `AutomationExecutionStatus` of an execution that is waiting for a caller's signal
/// (same enum).
pub const STATUS_WAITING: &str = "Waiting";

/// The `AutomationExecutionStatus` of an execution whose every step succeeded (same enum).
pub const STATUS_SUCCESS: &str = "Success";

/// The `AutomationExecutionStatus` of an execution a critical step failed in (same enum).
pub const STATUS_FAILED: &str = "Failed";

/// The `AutomationExecutionStatus` of an execution a stop ended (same enum).
pub const STATUS_CANCELLED: &str = "Cancelled";

/// The `AutomationExecutionStatus` of an execution a stop has reached but not ended yet
/// (same enum): the cancellation is being carried out — the step the automation stood at has
/// been cancelled and the handler that step's `onCancel` names is being processed — and the
/// execution reaches [`STATUS_CANCELLED`] once that handler is finished with.
pub const STATUS_CANCELLING: &str = "Cancelling";

/// The `AutomationExecutionStatus` of an execution a step outlived its own
/// `timeoutSeconds` in (same enum): the step ran out of the window the runbook gave it, so
/// the automation ended at that window rather than at an outcome its action reached.
pub const STATUS_TIMED_OUT: &str = "TimedOut";

/// The `AutomationExecutionStatus` of a step the walk LEFT before it was finished with it
/// (same enum): the step an `aws:loop` runs its iterations under, once a step inside the
/// loop has sent the walk somewhere outside it.
pub const STATUS_EXITED: &str = "Exited";

/// The `StopType` that CANCELS the automation: "The stop request type … The default type
/// is Cancel" (`StopAutomationExecutionRequest$Type`). From the modelled `StopType` enum.
pub const STOP_TYPE_CANCEL: &str = "Cancel";

/// The `StopType` that COMPLETES the automation (same enum), which is what tells the two
/// types apart: the automation ends where it stands either way, cancelled by the one and
/// completed by the other — and a completion is a request only an `Interactive` automation
/// admits, because only such an automation is waiting for its caller to run the rest of it.
pub const STOP_TYPE_COMPLETE: &str = "Complete";

/// The `AutomationExecutionStatus` values an execution never leaves again: a read of one
/// reports it unchanged however long after it ended.
pub const TERMINAL_STATUSES: &[&str] = &[
    STATUS_SUCCESS,
    STATUS_FAILED,
    STATUS_CANCELLED,
    STATUS_TIMED_OUT,
    STATUS_EXITED,
];

/// Whether `status` is one an execution or a step never leaves ([`TERMINAL_STATUSES`]).
pub fn is_terminal(status: &str) -> bool {
    TERMINAL_STATUSES.contains(&status)
}

/// The `ExecutionMode` an automation runs in when the start names none: "The default mode
/// is Auto" (`StartAutomationExecutionRequest$Mode`). From the modelled `ExecutionMode`
/// enum.
pub const EXECUTION_MODE_AUTO: &str = "Auto";

/// The `ExecutionMode` in which each step waits for the `StartStep` signal before it runs
/// (same enum).
pub const EXECUTION_MODE_INTERACTIVE: &str = "Interactive";

/// The `DocumentType` of a document `StartAutomationExecution` runs: an Automation runbook
/// ("Initiates execution of an Automation runbook"). From the modelled `DocumentType`
/// enum.
pub const AUTOMATION_DOCUMENT_TYPE: &str = "Automation";

/// The `MaxConcurrency` a start that names none runs with: "The default value is 10"
/// (`StartAutomationExecutionRequest$MaxConcurrency`).
pub const DEFAULT_MAX_CONCURRENCY: &str = "10";

/// The `MaxErrors` a start that names none runs with: the whole target set, so no number
/// of failures short of all of them stops an automation nobody set a threshold for.
///
/// RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
/// `ssm-automation-target-parameter-name-length-bound` step `task#5`): an execution started
/// without the member reports `100%` as the `MaxErrors` it runs with, which is the largest
/// value the member's own pattern admits (`^([1-9][0-9]*|[0]|[1-9][0-9]%|[0-9]%|100%)$`).
pub const DEFAULT_MAX_ERRORS: &str = "100%";

/// How many tags a start may carry: "When calling the StartAutomationExecution action, you
/// can specify a maximum of 5 tags" (`StartAutomationExecutionRequest$Tags`).
pub const MAX_TAGS_PER_AUTOMATION: usize = 5;

/// How many automation executions one Region runs at a time, from the Systems Manager
/// service quota for concurrently running automations. A start past it is what
/// `AutomationExecutionLimitExceededException` ("The number of simultaneously running
/// Automation executions exceeded the allowable limit") reports.
pub const MAX_CONCURRENT_EXECUTIONS: usize = 100;

/// How many automation executions this store keeps at once, oldest evicted first.
///
/// The emulator's own guard — not an AWS quota — the same shape as the command store's:
/// past it the oldest execution is forgotten, so a caller starting automations in a loop
/// cannot grow this store without bound.
pub const MAX_EXECUTIONS_RETAINED: usize = 1_000;

/// How long after a start the service picks the execution up: the one transition this
/// emulator owes an automation, from `Pending` ("the execution hasn't started") to
/// `InProgress`. A span this emulator chooses, so that a caller acting straight after the
/// start still sees the execution it was answered with.
pub const PICKUP_DELAY: Duration = Duration::from_secs(3);

/// The `Key` of a target whose `Values` ARE the target values, rather than a criterion
/// resolved against the managed nodes: `Key=ParameterValues,Values=value-1,value-2`, the
/// form the Systems Manager User Guide's rate-control walkthrough uses to run an
/// automation once per value.
pub const TARGET_KEY_PARAMETER_VALUES: &str = "ParameterValues";

/// The lowercase spelling of the node-id target key, which Systems Manager admits beside
/// `InstanceIds` — both are named in the vocabulary an automation's own refusal states
/// ([`UNRESOLVABLE_TARGET_KEY_MESSAGE`]), so a start spelling the key either way names the same
/// nodes.
pub const TARGET_KEY_INSTANCE_IDS_LOWERCASE: &str = "instanceids";

/// The `Key` of a target naming cloud connectors, and the two provider spellings of it — the
/// remaining keys the vocabulary an automation draws its target keys from names (same
/// message). Each NAMES the connectors it targets rather than describing them.
pub const TARGET_KEY_CLOUD_CONNECTOR: &str = "CloudConnector";

/// See [`TARGET_KEY_CLOUD_CONNECTOR`].
pub const TARGET_KEY_AZURE_CLOUD_CONNECTOR: &str = "AzureCloudConnector";

/// See [`TARGET_KEY_CLOUD_CONNECTOR`].
pub const TARGET_KEY_GCP_CLOUD_CONNECTOR: &str = "GcpCloudConnector";

/// The `FailureDetails$FailureStage` of a step that failed while it was running, from the
/// stages Automation reports a failure in ("InputValidation, PreVerification, Invocation,
/// PostVerification", `FailureDetails$FailureStage`).
pub const FAILURE_STAGE_EXECUTION: &str = "Execution";

/// The `FailureDetails$FailureStage` of a step whose failure is the REFUSAL of the one API
/// call it invoked: the step failed making the call rather than running an action of its
/// own (same stages).
pub const FAILURE_STAGE_INVOCATION: &str = "Invocation";

/// The `FailureDetails$FailureType` of a step whose ACTION is what failed — it could not be run
/// at all ("Action, Permission, Throttling, Verification, Internal",
/// `FailureDetails$FailureType`).
pub const FAILURE_TYPE_ACTION: &str = "Action";

/// The `FailureDetails$FailureType` of a step whose ONE API call did not hold: that call was
/// REFUSED, or it was answered and the property the step asserted was not at a value the step
/// accepts — either way what failed is the step's verification of the call (same types).
pub const FAILURE_TYPE_VERIFICATION: &str = "Verification";

/// The `FailureDetails$Details` key the text of what the step's call came to is reported under,
/// and the ONLY key a failure of that class reports.
pub const DETAIL_VERIFICATION_ERROR_MESSAGE: &str = "VerificationErrorMessage";

/// The `aws:branch` action: "aws:branch" runs a conditional branch over the execution's
/// own values, from the Systems Manager Automation action reference.
pub const ACTION_BRANCH: &str = "aws:branch";

/// The `aws:sleep` action: it delays the automation for a span or until an instant (same
/// reference).
pub const ACTION_SLEEP: &str = "aws:sleep";

/// The `aws:pause` action: it pauses the automation until a caller resumes it (same
/// reference).
pub const ACTION_PAUSE: &str = "aws:pause";

/// The `aws:approve` action: it "temporarily pauses an automation until designated
/// principals either approve or reject the action" (same reference) — so, like
/// [`ACTION_PAUSE`], the walk stops at it with the step waiting for a caller's signal.
pub const ACTION_APPROVE: &str = "aws:approve";

/// The `aws:approve` input listing the principals that may answer its gate: "a list of
/// Amazon Web Services authenticated principals able to either approve or reject the
/// action", named as an IAM user name, a user ARN, a role ARN or an assumed-role user ARN
/// (the Systems Manager Automation action reference for `aws:approve`).
pub const APPROVERS_INPUT: &str = "Approvers";

/// The `aws:approve` input saying how many of those principals have to approve before the
/// automation carries on: "the minimum number of approvals required to resume the
/// automation" (same reference).
pub const MIN_REQUIRED_APPROVALS_INPUT: &str = "MinRequiredApprovals";

/// How many approvals an `aws:approve` step that declares no [`MIN_REQUIRED_APPROVALS_INPUT`]
/// requires: "If you don't specify a value, the system defaults to one" (same reference).
pub const DEFAULT_MIN_REQUIRED_APPROVALS: usize = 1;

/// Why the walk FAILED an approval step whose gate can never be answered
/// ([`StepExecutionRecord::approval_is_unsatisfiable`]): the step it stopped at, and the two
/// counts that cannot be reconciled.
///
/// `FailureMessage` is what an execution states about the step it failed on, so the sentence
/// names the gate rather than only the fact that something went wrong — a caller reading it
/// knows which step to correct and by how much. The WORDING is this emulator's own: what the
/// service publishes for this condition is the terminal `AutomationExecutionStatus` the
/// execution reaches, and no documentation of this service states a sentence for it, so the
/// variable parts are read off the step (its name and its two resolved inputs) and nothing of
/// any one run is written in.
pub fn unsatisfiable_approval_message(
    step_name: &str,
    required: usize,
    approvers: usize,
) -> String {
    format!(
        "The approval step {step_name} requires {required} approvals and names {approvers} \
         approver(s), so no set of approvals can release it"
    )
}

/// The output an `aws:approve` step reports its decision under: "ApprovalStatus — the
/// approval status of the step" (same reference), which is what a runbook branching on the
/// outcome reads and what an audit of who decided reads.
pub const APPROVAL_STATUS_OUTPUT: &str = "ApprovalStatus";

/// The [`APPROVAL_STATUS_OUTPUT`] value of a gate its approvers released (same reference).
pub const APPROVAL_STATUS_APPROVED: &str = "Approved";

/// The [`APPROVAL_STATUS_OUTPUT`] value of a gate an approver turned down (same reference).
pub const APPROVAL_STATUS_REJECTED: &str = "Rejected";

/// The output an `aws:approve` step reports the DECISIONS it was answered with under: "a
/// JSON map that includes the approval decision of each approver" (same reference) — so an
/// audit of who decided what, and with which comment, reads it off the step beside the
/// status the gate came to.
pub const APPROVER_DECISIONS_OUTPUT: &str = "ApproverDecisions";

/// The member of one such decision naming the principal that made it: the identity the
/// signal was sent by, as `sts:GetCallerIdentity` reports it.
pub const DECISION_APPROVER_MEMBER: &str = "Approver";

/// The member carrying what that principal decided: [`APPROVAL_STATUS_APPROVED`] or
/// [`APPROVAL_STATUS_REJECTED`].
pub const DECISION_MEMBER: &str = "Decision";

/// The member carrying the comment the signal sent with the decision: "For Approve and
/// Reject signal types, the payload is an optional comment that you can send with the signal
/// type" (`SendAutomationSignalRequest$Payload`), so a decision sent without one carries no
/// such member.
pub const DECISION_COMMENT_MEMBER: &str = "Comment";

/// The `aws:executeAwsApi` action: it "calls and runs a single Amazon Web Services API
/// action" (same reference), which is what [`actions`] dispatches for it.
pub const ACTION_EXECUTE_AWS_API: &str = "aws:executeAwsApi";

/// The `aws:executeScript` action: it "runs the Python or PowerShell script provided using
/// the specified runtime and handler" (same reference), which is what [`actions`] runs for
/// it.
pub const ACTION_EXECUTE_SCRIPT: &str = "aws:executeScript";

/// The `aws:assertAwsResourceProperty` action: it "determines whether a specific resource
/// is in the state you specify" — it reads one property of one resource through that
/// service's own API and the step succeeds only if the value it holds is among the step's
/// `DesiredValues` (same reference), which is what [`actions`] performs for it.
pub const ACTION_ASSERT_PROPERTY: &str = "aws:assertAwsResourceProperty";

/// The `aws:waitForAwsResourceProperty` action: the same read, POLLED — it "enables your
/// automation to wait for a specific resource state or event state before continuing"
/// (same reference), so the step is `InProgress` until the property is at one of its
/// `DesiredValues` or the step outlives its own `timeoutSeconds`.
pub const ACTION_WAIT_FOR_PROPERTY: &str = "aws:waitForAwsResourceProperty";

/// The `aws:loop` action: it runs the steps its own `Steps` declares once per iteration,
/// while the loop's `Iterators` have values left or its `LoopCondition` holds and within
/// its `MaxIterations` (same reference). The iterations are walked HERE, by this walk,
/// because every step inside a loop is a step of this same runbook.
pub const ACTION_LOOP: &str = "aws:loop";

/// The `aws:executeAutomation` action: it "runs a secondary automation by calling a
/// secondary runbook" (same reference), which is the action a RATE-CONTROLLED automation
/// fans its target parameter out with — one such step per target, each invoking the child
/// execution that runs the runbook for that target
/// ([`StepExecutionRecord::fan_out`]). Nothing dispatches it from a runbook's own content:
/// an `aws:executeAutomation` a runbook declares is walked as any other action is.
pub const ACTION_EXECUTE_AUTOMATION: &str = "aws:executeAutomation";

/// The fixed text the unit a TARGET MAP names is known by begins with, before the map's
/// 1-based place in the submitted list ([`target_map_unit_name`]).
pub const TARGET_MAP_UNIT_PREFIX: &str = "Target_";

/// The actions whose work a HOST run performs rather than the walk: the walk resolves the
/// step's inputs and parks at it ([`Walked::Pending`]), and [`actions`] runs it.
///
/// Each of them reaches outside this store: three dispatch a call into this emulator, one runs
/// caller-supplied code, one polls a call until the property it reads is where the step wants
/// it, one tags another service's resources and one sends a command and waits for it.
pub const HOST_RUN_ACTIONS: &[&str] = &[
    ACTION_EXECUTE_AWS_API,
    ACTION_EXECUTE_SCRIPT,
    ACTION_ASSERT_PROPERTY,
    ACTION_WAIT_FOR_PROPERTY,
    actions::create_tags_step::ACTION_CREATE_TAGS,
    actions::run_command_step::ACTION_RUN_COMMAND,
];

/// The runbook parameter an automation names the role its steps act as: "The ARN of the
/// role that allows Automation to perform the actions on your behalf" is the
/// `AutomationAssumeRole` parameter every AWS-published Automation runbook declares, and
/// the one an `aws:executeAwsApi` call and an `aws:executeScript` script are performed as.
pub const ASSUME_ROLE_PARAMETER: &str = "AutomationAssumeRole";

/// How long a step a caller took to run is left to that caller before another call may take
/// it again, for the action whose run may be in flight the LONGEST — a script, which waits for
/// an interpreter and then for the thread it runs on.
///
/// A host run happens outside this store's lock, so the call that took the step marks it
/// taken ([`StepExecutionRecord::host_action`]) and no other call runs it meanwhile. A
/// caller that never comes back — a request whose client went away mid-call, a task this host
/// stopped — would otherwise leave the execution parked for the life of the process, so the
/// claim lapses after the span its own run may take ([`claim_lease`]) and the next call to
/// reach the execution runs the step.
pub const ACTION_CLAIM_LEASE: Duration = Duration::from_secs(120);

/// The grace a lapsing claim is given past the span the run it was taken for may take: the
/// outcome is recorded after the run answers, so a claim that lapsed AT that span could be
/// taken from a caller about to record one.
pub const ACTION_CLAIM_GRACE: Duration = Duration::from_secs(5);

/// How long the step taken for a run of `action` is left to the caller that took it.
///
/// The span that action's own run may be in flight, plus [`ACTION_CLAIM_GRACE`]: a call's run
/// of an API step is bounded by the action's own ceiling
/// ([`actions::ACTION_CEILING`]), while a script waits for an interpreter and then for the
/// thread it runs on, which is the longest a single run may be in flight
/// ([`ACTION_CLAIM_LEASE`]). A step whose caller went away is therefore owed its run again as
/// soon as that caller could no longer be running it, rather than after the longest span ANY
/// action may take — an execution parked on an API call must not wait out a script's span for a
/// caller that is not coming back.
#[must_use]
pub fn claim_lease(action: &str) -> Duration {
    match action {
        ACTION_EXECUTE_SCRIPT | actions::run_command_step::ACTION_RUN_COMMAND => {
            ACTION_CLAIM_LEASE
        }
        _ => actions::ACTION_CEILING.saturating_add(ACTION_CLAIM_GRACE),
    }
}

/// How many step entries one walk makes before this emulator gives up on it.
///
/// `nextStep` and the `step:` form of `onFailure` both name a step by name, so a runbook
/// can name a step the walk has already run. The walk refuses to re-enter a step that has
/// already ended (that is the loop), and this is the second bound: whatever the content
/// says, one call walks a bounded number of steps. An `aws:loop` re-enters its own step
/// once per iteration and enters each step it materialises for the iteration, so the bound
/// allows for every record an execution may hold ([`MAX_STEP_RECORDS`]) beside the entries
/// a runbook's own steps make.
pub const MAX_STEP_ENTRIES: usize = MAX_STEP_RECORDS + runbook::MAX_RUNBOOK_STEPS * 2;

/// How far ahead of the host's clock one execution's own clock may run
/// ([`AutomationExecutionRecord::materialize_due`]).
///
/// CHOSEN, and the one bound on the walk's own clock. The instant it carries is the pickup this
/// emulator owes a start ([`PICKUP_DELAY`]) — a span this emulator invented rather than one the
/// caller asked for, so it is materialised rather than made a caller wait. A span the RUNBOOK
/// declared is never carried: the wait an `aws:sleep` asks for and the window a step's
/// `timeoutSeconds` gives it keep their value on the host's clock, so the execution stands at
/// the step, `InProgress`, for a caller to stop, signal or read it standing there until that
/// instant has arrived. What the execution waits for ANOTHER party to do is never carried
/// either, however short its instant.
pub const OWN_CLOCK_HORIZON: Duration = Duration::from_secs(120);

/// How many step execution records ONE execution holds.
///
/// A runbook declares at most [`runbook::MAX_RUNBOOK_STEPS`] steps, and an `aws:loop`
/// MATERIALISES one record per step of its body per iteration — so the records an execution
/// holds are a product of what the content declares and how many times it is iterated.
/// This is the cap on that product: an iteration that would take an execution past it is
/// not started, and the loop step that asked for it fails.
pub const MAX_STEP_RECORDS: usize = runbook::MAX_RUNBOOK_STEPS * 10;

/// How deep one `aws:loop` may be nested inside another before the walk stops reading the
/// chain of loops a step is inside.
///
/// The nesting comes from caller-supplied content and the readings that walk UP it
/// ([`AutomationExecutionRecord::close_loops_left`]) descend as far as the content does, so
/// the descent carries its own bound.
pub const MAX_LOOP_NESTING: usize = 16;

/// How many tries of ONE step's action this emulator performs, whatever its `maxAttempts`
/// declares.
///
/// CHOSEN, not an AWS limit: the count comes from caller-supplied content, so a runbook could
/// otherwise ask one step to be run an unbounded number of times. Well above the retries a
/// runbook waiting for a resource to settle declares, and far below what would keep one
/// execution's walk going without end ([`MAX_STEP_ENTRIES`] bounds that too).
pub const MAX_STEP_ATTEMPTS: u32 = 50;

/// How this service states that a step's ACTION came to a failure.
///
/// Systems Manager wraps what the action came to in its own sentence and points the reader
/// at the service's troubleshooting guide: the two sentences around it are fixed text, and
/// the one variable part is `detail`, which is whatever failed the action — the refusal the
/// called API worded, or the property that was not at a value the step accepts. The detail
/// keeps its own punctuation, so a detail that is itself a sentence is followed by the stop
/// that belongs to this one.
pub fn step_action_failure_message(detail: &str) -> String {
    format!(
        "Step fails when it is Execute/Cancelling action. {detail}. Please refer to Automation \
         Service Troubleshooting Guide for more diagnosis details."
    )
}

/// How this service states that a step outlived the window its own declaration gave it.
///
/// The step's name is the one variable part and it comes from the runbook; the rest is
/// fixed text naming the member the window was declared in
/// (`StepExecution$TimeoutSeconds`).
pub fn step_timed_out_message(step_name: &str) -> String {
    format!("Step timed out while step is in progress: {step_name} ran past its timeoutSeconds.")
}

/// The `StepExecutionFilterKey` that selects the steps that started before an instant.
pub const STEP_FILTER_KEY_START_TIME_BEFORE: &str = "StartTimeBefore";

/// The `StepExecutionFilterKey` that selects the steps that started after an instant.
pub const STEP_FILTER_KEY_START_TIME_AFTER: &str = "StartTimeAfter";

/// The `StepExecutionFilterKey` that selects the steps a status holds for.
pub const STEP_FILTER_KEY_STEP_EXECUTION_STATUS: &str = "StepExecutionStatus";

/// The `StepExecutionFilterKey` that selects ONE step execution by its id.
pub const STEP_FILTER_KEY_STEP_EXECUTION_ID: &str = "StepExecutionId";

/// The `StepExecutionFilterKey` that selects the steps the runbook declares under a name.
pub const STEP_FILTER_KEY_STEP_NAME: &str = "StepName";

/// The `StepExecutionFilterKey` that selects the steps running an action.
pub const STEP_FILTER_KEY_ACTION: &str = "Action";

/// The `StepExecutionFilterKey` that selects the steps run inside the step of that id —
/// `ParentStepDetails$StepExecutionId`.
pub const STEP_FILTER_KEY_PARENT_STEP_EXECUTION_ID: &str = "ParentStepExecutionId";

/// The `StepExecutionFilterKey` that selects the steps of one iteration of a parent step —
/// `ParentStepDetails$Iteration`, a number.
pub const STEP_FILTER_KEY_PARENT_STEP_ITERATION: &str = "ParentStepIteration";

/// The `StepExecutionFilterKey` that selects the steps of the iteration a parent step was
/// at one value of its iterator — `ParentStepDetails$IteratorValue`.
pub const STEP_FILTER_KEY_PARENT_STEP_ITERATOR_VALUE: &str = "ParentStepIteratorValue";

/// The bounds the modelled `MaxResults` of a step-execution report carries (range 1..50).
pub const MIN_STEP_EXECUTION_PAGE_SIZE: i32 = 1;

/// See [`MIN_STEP_EXECUTION_PAGE_SIZE`]. It is also the page size a request naming no
/// `MaxResults` is served, the way every other read of this service serves one.
pub const MAX_STEP_EXECUTION_PAGE_SIZE: i32 = 50;

/// The page size a step-execution report serves, or the refusal message for a `MaxResults`
/// outside the modelled range — which the protocol's boundary validator already refuses,
/// so this is a backstop rather than the first line of defence.
pub fn step_execution_page_size(max_results: Option<i32>) -> Result<usize, String> {
    super::page_size(
        max_results,
        MIN_STEP_EXECUTION_PAGE_SIZE,
        MAX_STEP_EXECUTION_PAGE_SIZE,
    )
}

/// Whether `key` is a filter key a step-execution report accepts: the modelled
/// `StepExecutionFilterKey` enum is that whole set, so nothing else names a property of a
/// step execution to narrow by.
pub fn is_step_execution_filter_key(key: &str) -> bool {
    crate::ops::types::STEP_EXECUTION_FILTER_KEY_VALUES.contains(&key)
}

/// The step-execution filter key naming the step a looped step execution belongs to, and the
/// two that narrow by a position WITHIN that step's iterations — all three from the modelled
/// `StepExecutionFilterKey` enum (`crate::ops::types::STEP_EXECUTION_FILTER_KEY_VALUES`).
const PARENT_STEP_EXECUTION_ID_FILTER: &str = "ParentStepExecutionId";
const PARENT_STEP_ITERATION_FILTER: &str = "ParentStepIteration";
const PARENT_STEP_ITERATOR_VALUE_FILTER: &str = "ParentStepIteratorValue";

/// How a step-execution report states that a filter narrowing by a position inside a parent
/// step's iterations was named without the filter that names the parent step.
///
/// RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
/// `ssm-automation-step-filter-values-and-parent-iteration-key`): the sentence is entirely
/// fixed text naming the two filters and which of them the other requires — it carries nothing
/// of the request, because the rule is about the pair of keys and not about their values.
pub fn dependent_step_filter_message(dependent: &str, required: &str) -> String {
    format!("The {required} filter must be provided when the {dependent} filter is present.")
}

/// Why a step-execution report's filter keys cannot hold together because one of them narrows
/// by a position inside a parent step's iterations while nothing names that parent step, or
/// `None` when they can.
///
/// "The iteration number" and "the iterator value" a filter narrows by are positions WITHIN
/// one looped step's iterations, so neither names a step execution until the parent step
/// itself is named: the dependent filter is admitted only beside
/// `ParentStepExecutionId`. The refusal names the pair
/// ([`dependent_step_filter_message`]).
pub fn dependent_step_filter_rejection<'a>(
    keys: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let named: Vec<&str> = keys.into_iter().collect();
    if named.contains(&PARENT_STEP_EXECUTION_ID_FILTER) {
        return None;
    }
    [
        PARENT_STEP_ITERATION_FILTER,
        PARENT_STEP_ITERATOR_VALUE_FILTER,
    ]
    .into_iter()
    .find(|dependent| named.contains(dependent))
    .map(|dependent| {
        dependent_step_filter_message(dependent, PARENT_STEP_EXECUTION_ID_FILTER)
    })
}

/// Why an Automation report's filter list cannot hold together because it names ONE
/// filter key more than once, or `None` when every key it names is distinct.
///
/// A filter list is a CONJUNCTION of filters on distinct properties of what the report is
/// about, and each filter's own values are the set that property may hold: two filters on the
/// same key would be two answers to the same question, so the request is refused instead of
/// being served under one reading of it. The refusal names the key the caller repeated, taken
/// from the request, so the caller knows which filter to drop.
///
/// The DEDUP is this crate's one reading of that rule
/// ([`super::repeated_filter_key`]); the sentence is the Automation reports' own — the
/// execution report and the step report word it alike — which is why it is worded here rather
/// than shared with the managed-node describes' wording of it.
pub fn duplicate_automation_filter_key<'a>(
    keys: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    super::repeated_filter_key(keys)
        .map(|key| format!("Cannot specify duplicate filter keys for {key}"))
}

/// The instant member an automation report's filter key narrows by, or `None` for a key that
/// narrows by something else.
///
/// Such a key is the MEMBER it filters followed by the side of it the value bounds — the
/// execution report's `StartTime…`/`ScheduledTime…` keys and the step report's `StartTime…`
/// ones — so the member is the key without that suffix. It is what the refusal of an
/// unreadable value names ([`unreadable_instant_filter_message`]) and what carries ONE bound
/// ([`duplicate_filter_values_rejection`]).
pub fn instant_filter_member(key: &str) -> Option<&str> {
    key.strip_suffix("Before")
        .or_else(|| key.strip_suffix("After"))
        .filter(|member| member.ends_with("Time"))
}

/// How the Automation reports word the refusal of a filter value their key cannot read as an
/// instant: the member the key narrows by and the value that was sent, with the one format
/// the service asks such a value to be written in.
///
/// RECORDED BEHAVIOUR: a `StartTimeAfter` value that is not an ISO 8601 instant is refused
/// `InvalidFilterValue` with this sentence, which names the MEMBER (`StartTime`) rather than
/// the filter key and the value exactly as the request wrote it.
pub fn unreadable_instant_filter_message(key: &str, value: &str) -> String {
    let member = instant_filter_member(key).unwrap_or(key);
    format!(
        "Fail to parse the {member} filter value: {value}. Please use date time in format \
         2018-01-01T00:00:00Z"
    )
}

/// Why a filter cannot carry the values it carries, or `None` when it may.
///
/// A key that bounds an instant ([`instant_filter_member`]) is ONE bound: two values would be
/// two answers to the same question, so the filter is refused rather than served under one of
/// them. Every other key carries a SET of values of the member it narrows by, so it may carry
/// as many as the model admits.
pub fn duplicate_filter_values_rejection(key: &str, values: &[String]) -> Option<String> {
    (instant_filter_member(key).is_some() && values.len() > 1)
        .then(|| format!("Cannot specify duplicate filter values for {key}"))
}

/// Whether `key` names a filter whose value is MATCHED against what the records hold rather
/// than validated against the enum of the member it narrows by: the status keys of the two
/// Automation reports (`ExecutionStatus` and `StepExecutionStatus`).
///
/// RECORDED BEHAVIOUR: a status filter value that names no `AutomationExecutionStatus` is
/// served HTTP 200 with an empty page rather than refused, so such a value selects no record
/// instead of being held to the enum.
pub fn matched_not_validated_filter_key(key: &str) -> bool {
    key == STEP_FILTER_KEY_STEP_EXECUTION_STATUS
        || key == report::FILTER_KEY_EXECUTION_STATUS
}

/// How this slice words the refusal of a filter value its key cannot carry: the value that
/// was sent, the key it was sent for, and what that key does take.
///
/// One wording for every filter of the Automation slice, so the two reports that take
/// filters — the executions a Region holds and the steps of one of them — cannot word the
/// same refusal differently.
pub fn invalid_filter_value_message(key: &str, value: &str, takes: &str) -> String {
    format!("The following filter value is not valid: {value}. The {key} filter key takes {takes}.")
}

/// Why a stop does not apply to the execution it named, which is what the refusal it is
/// answered with words ([`stop_not_valid_message`], [`complete_not_interactive_message`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopRefused {
    /// The execution has already reached a terminal status, so it is running nothing to
    /// stop.
    Ended,
    /// The stop asked for the automation to be COMPLETED and the automation is not running
    /// in `Interactive` mode, which is the one mode a completion is supported in.
    NotInteractive,
}

/// What one entry into a step did to the walk.
enum Walked {
    /// The step is running and has not ended: the walk stops here and the execution stays
    /// `InProgress` (an `aws:sleep` whose instant has not passed).
    Running,
    /// The step's action is one a HOST run performs ([`HOST_RUN_ACTIONS`]): the walk stops
    /// here with the step `InProgress` and its inputs resolved, and the execution stays
    /// `InProgress` until that run has been performed ([`actions`]).
    Pending,
    /// The step is waiting for a caller's signal: the execution is `Waiting`.
    Waiting,
    /// The step ended; the walk goes to the step this names, or ends when it names none.
    Moved(Option<usize>),
}

/// Why one step failed: the message `StepExecution$FailureMessage` reports and the
/// `StepExecution$FailureDetails` that go with it.
///
/// "Information about the Automation failure" is reported as a STAGE the failure happened
/// in, a TYPE of failure and the details of it, so the three are decided together — by
/// whatever failed the step — rather than filled in from the fact that a step failed.
#[derive(Debug, Clone)]
pub struct StepFailure {
    /// "If a step failed, this message explains why the execution failed"
    /// (`StepExecution$FailureMessage`).
    pub message: String,
    /// "The stage of the Automation execution when the failure occurred"
    /// (`FailureDetails$FailureStage`).
    pub stage: String,
    /// "The type of Automation failure" (`FailureDetails$FailureType`).
    pub failure_type: String,
    /// "Detailed information about the Automation step failure" (`FailureDetails$Details`),
    /// empty for a failure that has none of its own.
    pub details: BTreeMap<String, Vec<String>>,
}

impl StepFailure {
    /// A step whose own ACTION failed, or that the walk could not run at all: the failure
    /// happened where the step was running and it is a failure of the action
    /// ([`FAILURE_STAGE_EXECUTION`], [`FAILURE_TYPE_ACTION`]), with no details beyond the
    /// message.
    pub fn acted(message: String) -> Self {
        Self {
            message,
            stage: FAILURE_STAGE_EXECUTION.to_string(),
            failure_type: FAILURE_TYPE_ACTION.to_string(),
            details: BTreeMap::new(),
        }
    }

    /// A step whose ONE API call did not hold — the API REFUSED it, or answered it with a
    /// property outside the values the step accepts.
    ///
    /// Either way the failure happened where that call was being made
    /// ([`FAILURE_STAGE_INVOCATION`]) and what failed is the step's verification of that call
    /// ([`FAILURE_TYPE_VERIFICATION`]), whose details carry exactly one key
    /// ([`DETAIL_VERIFICATION_ERROR_MESSAGE`]) holding what the call came to — the refusal as
    /// the SDK the action calls through renders it, or the mismatch the step read — which the
    /// step's own message wraps besides. Nothing of the call itself is reported beside it.
    pub fn verification(detail: String) -> Self {
        Self {
            details: BTreeMap::from([(
                DETAIL_VERIFICATION_ERROR_MESSAGE.to_string(),
                vec![detail.clone()],
            )]),
            message: step_action_failure_message(&detail),
            stage: FAILURE_STAGE_INVOCATION.to_string(),
            failure_type: FAILURE_TYPE_VERIFICATION.to_string(),
        }
    }

    /// The modelled `FailureDetails` this failure reports.
    pub fn to_failure_details(&self) -> FailureDetails {
        FailureDetails {
            failure_stage: Some(self.stage.clone()),
            failure_type: Some(self.failure_type.clone()),
            details: (!self.details.is_empty()).then(|| {
                self.details
                    .iter()
                    .map(|(name, values)| (name.clone(), values.clone()))
                    .collect()
            }),
        }
    }
}

/// The step an `aws:loop` ran this step execution INSIDE, which is what/// `StepExecution$ParentStepDetails` reports ("Information about the parent step").
#[derive(Debug, Clone)]
pub struct ParentStep {
    /// Where the parent step's own record is in [`AutomationExecutionRecord::steps`], so
    /// the walk reaches it without searching. Not on the wire.
    pub step_index: usize,
    /// "The unique ID of a step execution" of the parent step.
    pub step_execution_id: String,
    /// "The name of the step" the parent is declared under.
    pub step_name: String,
    /// "The name of the automation action" the parent step performs.
    pub action: String,
    /// "The current repetition of the loop represented by an integer", counted from one.
    pub iteration: i32,
    /// "The current value of the specified iterator in the loop", for a loop that iterates
    /// over values; `None` for one that iterates on a condition.
    pub iterator_value: Option<String>,
}

impl ParentStep {
    /// The modelled `ParentStepDetails` this parent reports.
    pub fn to_parent_step_details(&self) -> ParentStepDetails {
        ParentStepDetails {
            step_execution_id: Some(self.step_execution_id.clone()),
            step_name: Some(self.step_name.clone()),
            action: Some(self.action.clone()),
            iteration: Some(self.iteration),
            iterator_value: self.iterator_value.clone(),
        }
    }
}

/// The loop one `aws:loop` step is running: what one iteration runs, what decides whether
/// another one does, and how many have been started.
#[derive(Debug, Clone)]
pub struct LoopRun {
    /// The loop as the step's inputs declare it ([`runbook::loop_of`]).
    pub declared: runbook::Loop,
    /// How many iterations have been STARTED, which is the iteration number the records of
    /// the newest one carry.
    pub started: usize,
}

/// ONE step execution of an automation: the step as the runbook declares it, and what the
/// walk has done with it.
#[derive(Debug, Clone)]
pub struct StepExecutionRecord {
    /// The step as the runbook declared it when the execution started, so a later edit of
    /// the document cannot change what this execution runs.
    pub definition: runbook::RunbookStep,
    /// "The unique ID of a step execution" (`StepExecution$StepExecutionId`), minted by
    /// this store's own minter.
    pub step_execution_id: String,
    /// An `AutomationExecutionStatus` value, which is what `StepExecution$StepStatus`
    /// carries.
    pub status: String,
    /// The status this step execution has already been PUBLISHED at
    /// ([`super::automation_bus_events`]), which is what tells a move that is owed an event
    /// from one already announced: the status the record was minted with is what the start's
    /// own answer already carried, so it begins published.
    pub published_status: String,
    /// "Fully-resolved values passed into the step before execution"
    /// (`StepExecution$Inputs`), written when the step starts and never before: a step in
    /// `Pending` has had nothing resolved into it.
    pub inputs: BTreeMap<String, String>,
    /// "If a step has begun execution, this contains the time the step started"
    /// (`StepExecution$ExecutionStartTime`).
    pub started_at: Option<SystemTime>,
    /// Where this step falls in the order the walk STARTED this execution's steps: `0` for the
    /// first step started, counted up as each further step is opened, and `None` for a step
    /// nothing has started yet. The order the step executions are REPORTED in
    /// ([`AutomationExecutionRecord::step_executions_in_order`]) — the order they ran, which the
    /// instants alone do not give: one walk is carried over the instants the execution is
    /// waiting for while the work parked steps are carried on by happens at the host's.
    pub started_sequence: Option<usize>,
    /// "If a step has finished execution, this contains the time the execution ended"
    /// (`StepExecution$ExecutionEndTime`).
    pub ended_at: Option<SystemTime>,
    /// The instant this step's own wait ends, for the one action that waits out a span
    /// (`aws:sleep`); `None` for every other step.
    pub due_at: Option<SystemTime>,
    /// "If a step failed, this message explains why the execution failed"
    /// (`StepExecution$FailureMessage`).
    pub failure_message: Option<String>,
    /// "Returned values from the execution of the step" (`StepExecution$Outputs`): the
    /// outputs the step DECLARED, each selected out of what its action answered
    /// ([`actions`]). Empty for a step that declared none and for one whose action produced
    /// nothing.
    pub outputs: BTreeMap<String, Vec<String>>,
    /// The action a HOST run still owes this step, for the two actions the walk parks at
    /// ([`HOST_RUN_ACTIONS`]): the step's own resolved inputs, and whether a call has
    /// already taken it to run. `None` for every step the walk runs itself, and for one
    /// whose host run has been recorded.
    pub host_action: Option<HostAction>,
    /// Whether a caller has signalled this step to start, which is what an `Interactive`
    /// execution's `StartStep` signal does: such an execution waits before each step until
    /// the signal that names it arrives.
    pub signalled: bool,
    /// What this step asked Amazon EC2 for, for the one action whose work is that service's
    /// ([`instance_state`]); `None` for every other step. The step is running until that
    /// service reports the instances at the state it asked for.
    pub instance_state: Option<instance_state::InstanceStateChange>,
    /// The instant this step's own `timeoutSeconds` window closes at, written when the step
    /// opens; `None` for a step whose declaration names no timeout. A step still running at
    /// that instant has outlived the window the runbook gave it
    /// ([`AutomationExecutionRecord::time_out_step`]).
    pub timeout_at: Option<SystemTime>,
    /// Why this step failed, where it did: the stage, the type and the details
    /// `StepExecution$FailureDetails` reports beside the message. `None` for a step that has
    /// not failed.
    pub failure: Option<StepFailure>,
    /// The `aws:loop` step this step execution was materialised INSIDE, for a step of a
    /// loop's body; `None` for a step the runbook declares at top level.
    pub parent: Option<ParentStep>,
    /// The loop THIS step is running, for an `aws:loop` step the walk has opened; `None` for
    /// every other step and for a loop that has finished iterating.
    pub loop_run: Option<LoopRun>,
    /// Where the walk goes after this step when nothing NAMES a successor, overriding the
    /// runbook's own ordering: the loop step a materialised iteration's LAST step returns
    /// to, so the loop decides whether another iteration runs. `None` for every step the
    /// runbook's own order answers for.
    pub returns_to: Option<usize>,
    /// The principals that have APPROVED this step, for the one action that waits for an
    /// approval ([`ACTION_APPROVE`]): each principal counted once, so a principal signalling
    /// twice does not answer for two of the approvals the step requires
    /// ([`StepExecutionRecord::min_required_approvals`]). Empty for every other step and for
    /// an approval step nobody has approved.
    pub approvals: Vec<String>,
    /// How many tries of this step's action have FAILED so far, which is what the step's own
    /// `maxAttempts` is counted against ([`AutomationExecutionRecord::retry_failed_step`]).
    /// Zero for a step that has not failed a try. Not on the wire: what a read reports is the
    /// number of tries the step was GIVEN (`StepExecution$MaxAttempts`), as the runbook
    /// declared it.
    pub failed_attempts: u32,
    /// "The CloudWatch alarms that were invoked by the automation"
    /// (`StepExecution$TriggeredAlarms`): the alarms of the execution's own
    /// `AlarmConfiguration` that stopped the automation AT this step ([`alarm_watch`]).
    /// Empty for every step no alarm ended, which is no alarm invoked.
    pub triggered_alarms: Vec<AlarmStateInformation>,
}

/// The host run one step is parked for: what to run it with, and whether a call is running
/// it.
#[derive(Debug, Clone)]
pub struct HostAction {
    /// The step's `inputs` as the walk resolved them, which is what the action is run with:
    /// the JSON the content declared with this execution's own values substituted in, kept
    /// as the document the action takes rather than as the text a step reports.
    pub inputs: Map<String, Value>,
    /// When a call TOOK this step to run it, so no second call runs the same step beside
    /// it. The claim lapses after [`ACTION_CLAIM_LEASE`], so a caller that never came back
    /// does not park the execution for good.
    pub claimed_at: Option<SystemTime>,
    /// When this step's action was last RUN and left the step parked — a wait whose property
    /// was not at a desired value yet, a script that waited for an interpreter and got none.
    /// `None` for a step whose action nothing has run yet, which is what makes it the first
    /// one taken ([`ComAmazonawsSsmAmazonssmState::claim_automation_action`] takes the step
    /// run longest ago), so the runs the clock owes a Region are spread over the executions
    /// owed them rather than spent on whichever execution the Region holds first.
    pub ran_at: Option<SystemTime>,
}

impl StepExecutionRecord {
    /// The step execution a start creates for one declared step: nothing has run it, so it
    /// is `Pending` with no resolved inputs, no window and no outcome.
    pub fn pending(definition: runbook::RunbookStep, step_execution_id: String) -> Self {
        Self {
            definition,
            step_execution_id,
            status: STATUS_PENDING.to_string(),
            published_status: STATUS_PENDING.to_string(),
            inputs: BTreeMap::new(),
            started_at: None,
            started_sequence: None,
            ended_at: None,
            due_at: None,
            failure_message: None,
            outputs: BTreeMap::new(),
            host_action: None,
            signalled: false,
            instance_state: None,
            timeout_at: None,
            failure: None,
            parent: None,
            loop_run: None,
            returns_to: None,
            approvals: Vec::new(),
            failed_attempts: 0,
            triggered_alarms: Vec::new(),
        }
    }

    /// The step execution a RATE-CONTROLLED automation's parent records for ONE of the
    /// units it fanned the runbook out over: the invocation of the child execution that runs
    /// the runbook for that unit.
    ///
    /// Such a parent walks no step of the runbook itself — the runbook is walked once per
    /// unit, by the children — so what its own step executions report is the fan-out, not
    /// the runbook: "the action this step performs" is the one that runs a secondary
    /// automation ([`ACTION_EXECUTE_AUTOMATION`]), "the name of this execution step" is the
    /// unit's own name and the step's "fully-resolved values passed into the step before
    /// execution" (`StepExecution$Inputs`) are the parameters that unit binds —
    /// which is what differs per unit ([`AutomationExecutionRecord::child`] binds the same
    /// values in the child's parameters). The inputs are resolved by the FAN-OUT rather than
    /// by a walk, so they are on the record from the start.
    ///
    /// A start that binds no parameter through its fan-out has nothing to bind, so such a
    /// step carries no resolved input; the fan-out itself is what the step reports either way.
    ///
    /// `step_execution_id` is the id of the child execution this step invokes: the step IS
    /// that invocation, so "the id of a step execution in progress" (`StepExecution$StepExecutionId`)
    /// is the "unique ID of a newly scheduled automation execution" the invocation started —
    /// which is how a client reading the parent's steps follows one of them to the run it
    /// began. RECORDED BEHAVIOUR.
    pub fn fan_out(fanned: &FanOutUnit, step_execution_id: String) -> Self {
        let inputs: BTreeMap<String, String> = fanned
            .bindings
            .iter()
            .map(|(name, values)| (name.clone(), values.join(",")))
            .collect();
        Self {
            inputs,
            ..Self::pending(
                runbook::RunbookStep {
                    name: fanned.name.clone(),
                    action: ACTION_EXECUTE_AUTOMATION.to_string(),
                    // The step's DECLARATION is the fan-out's, not a runbook's: nothing
                    // declared it, so it names no flow member, no window and no output, and
                    // the values it was resolved with are the ones above.
                    inputs: Map::new(),
                    next_step: None,
                    is_end: None,
                    on_failure: None,
                    is_critical: None,
                    max_attempts: None,
                    timeout_seconds: None,
                    on_cancel: None,
                    outputs: Vec::new(),
                },
                step_execution_id,
            )
        }
    }

    /// Whether this step execution meets the filter `key` = `values`.
    ///
    /// A filter carries one or more values of its key ("The values of the filter key",
    /// `StepExecutionFilter$Values`), so the step meets the filter when it meets the key's
    /// test for ANY of them; the report then keeps the steps that meet EVERY filter.
    pub fn matches_filter(&self, key: &str, values: &[String]) -> bool {
        values
            .iter()
            .any(|value| self.matches_filter_value(key, value))
    }

    /// Whether this step execution meets the filter key `key` at the single value `value`.
    ///
    /// The three parent keys filter `StepExecution$ParentStepDetails` — the step an action
    /// that runs other steps ran this one inside of ([`ParentStep`]), which is what an
    /// `aws:loop` materialises its body under; a step the runbook declares at top level
    /// carries no such details, so no parent filter selects it.
    ///
    /// An instant BOUND is read as the bound it states: a value that is no timestamp states no
    /// bound at all, so such a filter narrows nothing rather than being refused or read as a
    /// bound nothing meets. Every other key names a VALUE of the member it narrows by and the
    /// step is selected by holding it, so a value no step holds — a status, a name, an action,
    /// an id, or an iteration no parent step reached — selects no step
    /// (`crate::ops::describe_automation_step_executions` states that reading).
    fn matches_filter_value(&self, key: &str, value: &str) -> bool {
        let started_at_satisfies = |ordering: ::std::cmp::Ordering| {
            let Some(bound) = super::commands::parse_filter_instant(value) else {
                return true;
            };
            match self.started_at {
                Some(started) => started.cmp(&bound) == ordering,
                // "If the step is in Pending status, this field isn't populated"
                // (`StepExecution$ExecutionStartTime`): a step that has not started is
                // neither before nor after an instant.
                None => false,
            }
        };
        match key {
            STEP_FILTER_KEY_STEP_NAME => self.definition.name == value,
            STEP_FILTER_KEY_ACTION => self.definition.action == value,
            STEP_FILTER_KEY_STEP_EXECUTION_ID => self.step_execution_id == value,
            STEP_FILTER_KEY_STEP_EXECUTION_STATUS => self.status == value,
            STEP_FILTER_KEY_START_TIME_BEFORE => started_at_satisfies(::std::cmp::Ordering::Less),
            STEP_FILTER_KEY_START_TIME_AFTER => started_at_satisfies(::std::cmp::Ordering::Greater),
            STEP_FILTER_KEY_PARENT_STEP_EXECUTION_ID => self
                .parent
                .as_ref()
                .is_some_and(|parent| parent.step_execution_id == value),
            STEP_FILTER_KEY_PARENT_STEP_ITERATION => self
                .parent
                .as_ref()
                .is_some_and(|parent| parent.iteration.to_string() == value),
            STEP_FILTER_KEY_PARENT_STEP_ITERATOR_VALUE => self.parent.as_ref().is_some_and(
                |parent| parent.iterator_value.as_deref() == Some(value),
            ),
            _ => false,
        }
    }

    /// The principals an `aws:approve` step admits an answer from: the step's own resolved
    /// [`APPROVERS_INPUT`], read back out of the values the walk resolved into it, so a
    /// runbook that names its approvers through a parameter is read at the values this
    /// execution was started with. Empty for every step that declares none — which is every
    /// step of every other action.
    ///
    /// The member is a list, and a declaration carrying one principal as a bare string is
    /// read as the one-entry list it means.
    pub fn approvers(&self) -> Vec<String> {
        let Some(rendered) = self.inputs.get(APPROVERS_INPUT) else {
            return Vec::new();
        };
        match ::serde_json::from_str::<Value>(rendered) {
            Ok(Value::Array(values)) => values
                .iter()
                .filter_map(|value| match value {
                    Value::String(named) => Some(named.clone()),
                    _ => None,
                })
                .collect(),
            Ok(Value::String(named)) => vec![named],
            _ => Vec::new(),
        }
    }

    /// How many of those principals have to approve before the walk carries on past this
    /// step: the step's own resolved [`MIN_REQUIRED_APPROVALS_INPUT`], or
    /// [`DEFAULT_MIN_REQUIRED_APPROVALS`] where it declares none.
    ///
    /// Reported as the runbook DECLARED it, never held down to the number of principals the
    /// step names: a gate asking for more approvals than it has approvers is a gate no set of
    /// approvals could ever release, and what the walk does with such a step is fail it
    /// ([`StepExecutionRecord::approval_is_unsatisfiable`]) rather than quietly release it on
    /// fewer approvals than the runbook asked for.
    pub fn min_required_approvals(&self) -> usize {
        self.inputs
            .get(MIN_REQUIRED_APPROVALS_INPUT)
            .and_then(|rendered| ::serde_json::from_str::<Value>(rendered).ok())
            .and_then(|value| match value {
                Value::Number(count) => count.as_u64(),
                Value::String(count) => count.parse::<u64>().ok(),
                _ => None,
            })
            .and_then(|count| usize::try_from(count).ok())
            .filter(|count| *count > 0)
            .unwrap_or(DEFAULT_MIN_REQUIRED_APPROVALS)
    }

    /// Whether this approval gate can NEVER be satisfied: it names the principals it admits an
    /// answer from, and requires more approvals than there are of them.
    ///
    /// "aws:approve … temporarily pauses an automation until designated principals either
    /// approve or reject the action", each principal answering once
    /// ([`AutomationExecutionRecord::approve_waiting_step`]) — so a gate requiring more
    /// approvals than it names approvers has no set of answers that releases it, and an
    /// execution parked at one would wait for ever. A gate that names NO approver withholds the
    /// answer from nobody, so no count of named principals bounds it.
    ///
    /// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, unit
    /// `ssm.approval-needing-more-approvals-than-approvers-fails-the-run`): an execution whose
    /// approval step requires two approvals of one approver ends `Failed`.
    pub fn approval_is_unsatisfiable(&self) -> bool {
        let approvers = self.approvers().len();
        self.definition.action == ACTION_APPROVE
            && approvers > 0
            && self.min_required_approvals() > approvers
    }

    /// Record the DECISION `principal` answered this approval step with, as one entry of its
    /// own [`APPROVER_DECISIONS_OUTPUT`]: who decided, what they decided and the comment they
    /// sent with it, as the JSON object each entry of that output is.
    ///
    /// One entry per decision, in the order the signals arrived, so a gate several principals
    /// answered reports each of them.
    fn record_decision(&mut self, principal: &str, decision: &str, comment: Option<&str>) {
        let mut recorded = ::serde_json::Map::new();
        recorded.insert(
            DECISION_APPROVER_MEMBER.to_string(),
            Value::String(principal.to_string()),
        );
        recorded.insert(
            DECISION_MEMBER.to_string(),
            Value::String(decision.to_string()),
        );
        if let Some(comment) = comment {
            recorded.insert(
                DECISION_COMMENT_MEMBER.to_string(),
                Value::String(comment.to_string()),
            );
        }
        self.outputs
            .entry(APPROVER_DECISIONS_OUTPUT.to_string())
            .or_default()
            .push(Value::Object(recorded).to_string());
    }

    /// The modelled `StepExecution` for this step: the runbook's own declaration beside
    /// what the walk did. A member nothing has produced is left unset rather than filled
    /// in — a step that has not started reports no window, one that ran no action reports
    /// no response, and a flow member the step's declaration does not set (`MaxAttempts`,
    /// `IsCritical`) is absent rather than carrying the default the walk runs the step
    /// with: what the declaration left out is not on the wire.
    ///
    /// The PARAMETER MAP a step always carries is `OverriddenParameters`, which is on the
    /// wire for every step a read reports, empty for a step nothing overrode a parameter of,
    /// rather than being left out — so a client that indexes it finds it on every step of
    /// every read. `Outputs` is not such a map: it reports what the step PRODUCED, so a step
    /// the walk has not started reports no map at all, as it reports no window and no
    /// resolved inputs.
    ///
    /// `valid_next_steps` is where the runbook's graph may take the walk after this step
    /// ([`AutomationExecutionRecord::valid_next_steps`]), which only the whole runbook
    /// knows; empty for a step the walk can go nowhere from, which reports no such member.
    pub fn to_step_execution(&self, valid_next_steps: Vec<String>) -> StepExecution {
        StepExecution {
            step_name: Some(self.definition.name.clone()),
            action: Some(self.definition.action.clone()),
            timeout_seconds: self.definition.timeout_seconds,
            on_failure: Some(self.definition.on_failure().to_string()),
            // "The maximum number of tries to run the action of the step": what the step's
            // own declaration asked for, and nothing where it asked for nothing.
            max_attempts: self.definition.max_attempts,
            execution_start_time: self.started_at.map(crate::state::wire_instant),
            execution_end_time: self.ended_at.map(crate::state::wire_instant),
            step_status: Some(self.status.clone()),
            response_code: None,
            inputs: (!self.inputs.is_empty()).then(|| {
                self.inputs
                    .iter()
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect()
            }),
            // "Returned values from the execution of the step": what the step's own action
            // produced, reported for every step the walk has STARTED — empty for a step that
            // declared no output and for one whose action produced nothing — and left out
            // for a step the walk has not reached, which has produced nothing at all. The
            // same reading as the step's `Inputs` and its window, neither of which a step in
            // `Pending` carries either.
            outputs: self.started_at.map(|_| {
                self.outputs
                    .iter()
                    .map(|(name, values)| (name.clone(), values.clone()))
                    .collect()
            }),
            response: None,
            failure_message: self.failure_message.clone(),
            warning_message: None,
            failure_details: self.failure.as_ref().map(StepFailure::to_failure_details),
            step_execution_id: Some(self.step_execution_id.clone()),
            // "A user-specified list of parameters to override when running a step": the
            // runbook's own steps are what this walk runs, and nothing overrides a
            // parameter of one, so the map is empty — and reported empty.
            overridden_parameters: Some(::std::collections::HashMap::new()),
            is_end: self.definition.is_end,
            next_step: self.definition.next_step.clone(),
            // "The flag which can be used to help decide whether the failure of current
            // step leads to the Automation failure": the step's own declaration, and
            // nothing where it declares none.
            is_critical: self.definition.is_critical,
            valid_next_steps: (!valid_next_steps.is_empty()).then_some(valid_next_steps),
            targets: None,
            target_location: None,
            // "The CloudWatch alarms that were invoked by the automation": the alarms that
            // stopped the automation at this step, and nothing for a step none stopped — the
            // modelled list carries between one and one entry, so an empty one is no list.
            triggered_alarms: (!self.triggered_alarms.is_empty())
                .then(|| self.triggered_alarms.clone()),
            parent_step_details: self.parent.as_ref().map(ParentStep::to_parent_step_details),
        }
    }
}

/// The map an automation execution's parameters, and ONE entry of a start's `TargetMaps`,
/// are held in: one whose iteration follows the order its entries were inserted in.
///
/// The entries are inserted in the order the REQUEST wrote them — the framework's streaming
/// request reader hands a map's entries over in the order the body carries them — so holding
/// them this way is what carries that order through this store and out again: "the key-value
/// map of execution parameters, which were supplied when calling StartAutomationExecution"
/// (`AutomationExecution$Parameters`) is reported in the order it was supplied in, and a child
/// of a rate-controlled start reports the parameters one `TargetMaps` entry bound in that
/// entry's own key order. A map ordered by hash loses that order and serializes a different
/// one per map, so two reads of one run, and two children of one start, would not agree.
/// RECORDED BEHAVIOUR.
pub type ParameterMap = ::indexmap::IndexMap<String, Vec<String>>;

/// ONE unit a rate-controlled start fans the runbook out over: the child execution that
/// start begins for it, and the parameters that child runs with.
///
/// A start says which resources it runs the runbook for in one of two ways, and both fan the
/// runbook out the same way — one child execution per unit, each running the runbook with the
/// parameters that unit binds:
///
/// * "a key-value mapping to target resources" bound to "the name of the parameter used as
///   the target resource for the rate-controlled execution" (`Targets` with
///   `TargetParameterName`): each VALUE the targets resolved to is a unit, binding that one
///   parameter to that one value;
/// * "a key-value mapping of document parameters to target resources" (`TargetMaps`): each
///   MAP is a unit, binding every parameter that map names to the values it names for it.
///
/// The two cannot both be named ([`TARGETS_AND_TARGET_MAPS_MESSAGE`]), so a start fans out
/// one way or the other, and a start that names neither fans out at all: it walks the
/// runbook itself.
#[derive(Debug, Clone)]
pub struct FanOutUnit {
    /// What this unit is known by: the parent's own step execution for it carries this as
    /// its step name and the child it starts reports it as "the target of the execution"
    /// (`AutomationExecution$Target`) — the target's own VALUE where the start resolved
    /// targets, which is the one value that unit runs for, and the unit's own POSITION in
    /// the fan-out ([`target_map_unit_name`]) where a target map bound several parameters at
    /// once and so left no single value to name it by.
    pub name: String,
    /// The runbook parameters this unit binds, and the values it binds them to, in the order
    /// the start named them ([`ParameterMap`]).
    pub bindings: ParameterMap,
}

/// The units a start fans the runbook out over ([`FanOutUnit`]), in the order the start
/// named them, and EMPTY for a start that fans out over nothing — which is the start that
/// walks the runbook itself.
///
/// ONE statement of the fan-out, so how many children a start begins and what each of them
/// runs with are decided in one place, whichever of the two ways the start said which
/// resources it runs the runbook for.
pub fn fan_out_units(
    target_parameter_name: Option<&str>,
    resolved_target_values: &[String],
    target_maps: &[ParameterMap],
) -> Vec<FanOutUnit> {
    let mut units: Vec<FanOutUnit> = resolved_target_values
        .iter()
        .map(|value| FanOutUnit {
            name: value.clone(),
            bindings: target_parameter_name
                .map(|name| {
                    ParameterMap::from_iter([(name.to_string(), vec![value.clone()])])
                })
                .unwrap_or_default(),
        })
        .collect();
    for (position, map) in target_maps.iter().enumerate() {
        // The entry's own key order is the order the child that runs for it binds those
        // parameters in, so the map is copied entry by entry rather than re-keyed.
        let bindings: ParameterMap = map
            .iter()
            .map(|(parameter, values)| (parameter.clone(), values.clone()))
            .collect();
        units.push(FanOutUnit {
            name: target_map_unit_name(position),
            bindings,
        });
    }
    units
}

/// What the unit ONE target map names is known by: the fixed text [`TARGET_MAP_UNIT_PREFIX`]
/// and `position` read as a 1-based index into the list the start submitted.
///
/// A map binds SEVERAL parameters to values of their own, so — unlike a target, which is one
/// value bound to one parameter — it leaves no value of its own to be known by: what
/// identifies it is its place in "a key-value mapping of document parameters to target
/// resources" (`StartAutomationExecutionRequest$TargetMaps`), which is the order the start
/// submitted the maps in and the order the fan-out runs them in. The map's own keys and
/// values are no part of that identity: they are what the CHILD runs with, and a read of the
/// child reports them as its own "key-value map of execution parameters"
/// (`AutomationExecution$Parameters`) — so a parent's step identity neither carries the
/// request's payload nor changes when that payload does. RECORDED BEHAVIOUR.
pub fn target_map_unit_name(position: usize) -> String {
    format!("{TARGET_MAP_UNIT_PREFIX}{}", position.saturating_add(1))
}

/// One automation execution as this store holds it: the start as Systems Manager received
/// it, the runbook it resolved, and what the walk has done with it.
#[derive(Debug, Clone)]
pub struct AutomationExecutionRecord {
    /// "The execution ID" (`AutomationExecution$AutomationExecutionId`), and part of the
    /// store key.
    pub execution_id: String,
    /// The Region the automation runs in; the other part of its store key.
    pub region: String,
    /// "The name of the Automation runbook used during the execution", by the name the
    /// document is held under rather than the ARN spelling a start may have named it by.
    pub document_name: String,
    /// The version the start RESOLVED, which is the one whose content this execution runs.
    pub document_version: String,
    /// An `ExecutionMode` value.
    pub mode: String,
    /// "The key-value map of execution parameters, which were supplied when calling
    /// StartAutomationExecution" — the start's own values, in the order the start supplied
    /// them ([`ParameterMap`]), so two reads agree and so does every child of one parent.
    pub supplied_parameters: ParameterMap,
    /// The parameters the walk resolves references against: the supplied values, plus the
    /// default of every declared parameter the start named no value for.
    pub resolved_parameters: BTreeMap<String, Vec<String>>,
    /// The TYPE the runbook declares for each of its parameters, by parameter name — the
    /// `type` of its `parameters` entry, for the parameters that declare one.
    ///
    /// Read out of the version this execution runs when it started, beside the values
    /// themselves: what a step input that NAMES one parameter resolves to is that parameter's
    /// value in the type its declaration gives it ([`Self::typed_values`]), so the type has to
    /// travel with the execution.
    pub parameter_types: BTreeMap<String, String>,
    /// The search criteria the start named.
    pub targets: Vec<Target>,
    /// "The name of the parameter used as the target resource for the rate-controlled
    /// execution" (`StartAutomationExecutionRequest$TargetParameterName`).
    pub target_parameter_name: Option<String>,
    /// "The target of the execution" (`AutomationExecution$Target`): the one value a child
    /// of a rate-controlled automation runs for.
    pub target: Option<String>,
    /// The values the start's targets resolved to, which is what `ResolvedTargets` reports
    /// and what the children were created for.
    pub resolved_target_values: Vec<String>,
    /// "A key-value mapping of document parameters to target resources"
    /// (`StartAutomationExecutionRequest$TargetMaps`), as the start supplied it — each entry in
    /// the order its own keys arrived in ([`ParameterMap`]).
    pub target_maps: Vec<ParameterMap>,
    /// The Regions and accounts the start named.
    pub target_locations: Vec<TargetLocation>,
    /// "A publicly accessible URL for a file that contains the TargetLocations body".
    pub target_locations_url: Option<String>,
    /// "The AutomationExecutionId of the parent automation", for a child of a
    /// rate-controlled automation.
    pub parent_execution_id: Option<String>,
    /// The executions this one started, one per resolved target value, by their ids.
    pub children: Vec<String>,
    pub max_concurrency: String,
    pub max_errors: String,
    /// The tags the start carried, reachable through the tag plane by this execution's id.
    pub tags: BTreeMap<String, String>,
    pub alarm_configuration: Option<AlarmConfiguration>,
    /// "The CloudWatch alarm that was invoked by the automation"
    /// (`AutomationExecution$TriggeredAlarms`): the alarms of [`Self::alarm_configuration`]
    /// that STOPPED this execution ([`alarm_watch`]), each at the `ExternalAlarmState` the
    /// poll read for it. Empty for every execution no alarm stopped, which is no alarm
    /// invoked.
    pub triggered_alarms: Vec<AlarmStateInformation>,
    /// "User-provided idempotency token" — what makes a retried start the SAME execution.
    pub client_token: Option<String>,
    /// What the idempotency token was used WITH, so a retry carrying the same token and
    /// different members is told apart from a retry of the same call
    /// ([`request_fingerprint`]).
    pub fingerprint: String,
    /// "The Amazon Resource Name (ARN) of the user who ran the automation"
    /// (`AutomationExecution$ExecutedBy`).
    pub executed_by: String,
    /// "The time the execution started" (`AutomationExecution$ExecutionStartTime`).
    pub started_at: SystemTime,
    /// "The time the execution finished", once it has.
    pub ended_at: Option<SystemTime>,
    /// When the service picks this execution up ([`PICKUP_DELAY`]); `None` for a child a
    /// rate-controlled parent has not released yet, which is why such a child stays
    /// `Pending`.
    pub runnable_at: Option<SystemTime>,
    /// An `AutomationExecutionStatus` value.
    pub status: String,
    /// The status this execution has already been PUBLISHED at
    /// ([`super::automation_bus_events`]), for the reason
    /// [`StepExecutionRecord::published_status`] gives.
    pub published_status: String,
    /// "A message describing why an execution has failed, if the status is set to Failed",
    /// written by the walk from the step that failed it.
    pub failure_message: Option<String>,
    /// Whether what failed this execution was a step OUTLIVING its own `timeoutSeconds`
    /// rather than an outcome its action reached: such an execution ends
    /// [`STATUS_TIMED_OUT`] rather than [`STATUS_FAILED`]. Written beside
    /// [`Self::failure_message`], by the same step, so the two cannot disagree.
    pub timed_out: bool,
    /// Whether a CANCELLATION has reached this execution: the stop cancelled the step it
    /// stood at and the walk is processing the handler that step's `onCancel` named, so the
    /// walk ends the execution [`STATUS_CANCELLED`] rather than at an outcome of its own
    /// ([`Self::cancel_where_it_stands`]).
    pub cancelling: bool,
    /// The outputs the RUNBOOK declares at document level, read out of the version this
    /// execution runs when it started ([`runbook::declared_outputs`]): each names one
    /// step's output as `<step>.<output>`, and what the steps produced for them is what
    /// `AutomationExecution$Outputs` reports ([`Self::projected_outputs`]).
    pub declared_outputs: Vec<String>,
    /// One record per step the runbook declares, in the runbook's own order. A
    /// rate-controlled parent holds the FAN-OUT instead — one record per resolved target,
    /// each the invocation of the child that runs the runbook for it
    /// ([`StepExecutionRecord::fan_out`]) — reporting where that child stands
    /// ([`ComAmazonawsSsmAmazonssmState::summarize_parent_steps`]).
    pub steps: Vec<StepExecutionRecord>,
    /// The step the walk is at, by index into [`Self::steps`]; `None` once the walk has
    /// left the last step.
    pub current: Option<usize>,
    /// What is LEFT of this execution's budget for RESOLVED step inputs
    /// ([`runbook::MAX_RESOLVED_INPUT_BYTES`]): resolving a reference expands the
    /// runbook's own content into the values the execution holds, so the walk charges
    /// every step it resolves against this one budget and fails the step that runs over
    /// it. One budget per execution is what bounds the product of how many references a
    /// runbook carries and how long each of them resolves to.
    pub resolved_input_budget: usize,
}

impl AutomationExecutionRecord {
    /// A child of this rate-controlled execution: the same start, with the parameters the
    /// fan-out unit `fanned` binds written over the parent's, and its own steps.
    ///
    /// "The combination of … where you want to run the automation" is the parent's; what
    /// differs per child is what that unit binds — the ONE value of the target parameter for a
    /// start that targets resources, and the parameters one target map carries for a start
    /// that maps them ([`FanOutUnit`]) — so a child resolves its references against the
    /// parent's parameters with those values written over them.
    ///
    /// Those bindings are the child's OWN execution parameters as well as the values its
    /// references resolve to: "The name of the parameter used as the target resource for the
    /// rate-controlled execution" (`StartAutomationExecutionRequest$TargetParameterName`) and
    /// the keys of "a key-value mapping of document parameters to target resources"
    /// (`StartAutomationExecutionRequest$TargetMaps`) are parameters of the runbook, and the
    /// child is the run of that runbook FOR one of them — so "the key-value map of execution
    /// parameters" the child reports (`AutomationExecution$Parameters`) carries them at that
    /// child's own values, which is how a client reading the children of a rate-controlled
    /// start tells which unit each of them ran for. Written beside
    /// [`Self::resolved_parameters`] from the one set of bindings, so what a child reports and
    /// what it resolved its steps' inputs against cannot disagree.
    pub fn child(
        &self,
        execution_id: String,
        fanned: &FanOutUnit,
        steps: Vec<StepExecutionRecord>,
        runnable_at: Option<SystemTime>,
    ) -> Self {
        let mut resolved_parameters = self.resolved_parameters.clone();
        let mut supplied_parameters = self.supplied_parameters.clone();
        for (name, values) in &fanned.bindings {
            resolved_parameters.insert(name.clone(), values.clone());
            supplied_parameters.insert(name.clone(), values.clone());
        }
        Self {
            execution_id,
            resolved_parameters,
            supplied_parameters,
            target: Some(fanned.name.clone()),
            targets: Vec::new(),
            resolved_target_values: Vec::new(),
            // A child runs ONE unit of the fan-out, so it fans nothing out of its own: the
            // members that say what was fanned out belong to the parent alone.
            target_maps: Vec::new(),
            parent_execution_id: Some(self.execution_id.clone()),
            children: Vec::new(),
            // A child is watched by the parent's alarms as the parent is, and nothing has
            // stopped it yet: the alarms a run was stopped by are that run's own.
            triggered_alarms: Vec::new(),
            client_token: None,
            runnable_at,
            current: (!steps.is_empty()).then_some(0),
            steps,
            // Each child walks its own copy of the runbook, so each has its own budget.
            resolved_input_budget: runbook::MAX_RESOLVED_INPUT_BYTES,
            ..self.clone()
        }
    }

    /// Whether this execution has ended ([`TERMINAL_STATUSES`]).
    pub fn ended(&self) -> bool {
        is_terminal(&self.status)
    }

    /// The step executions this execution REPORTS, in the runbook's own order: the step
    /// records a read of it carries at all.
    ///
    /// An `Interactive` execution's steps run when its caller starts them — "you must
    /// manually start each step" — so which step runs next is the caller's to decide rather
    /// than a plan the service holds: a step execution of such an execution exists once a
    /// `StartStep` signal has started that step, and a step no signal has started is
    /// reported for nothing. An execution that walks the runbook ITSELF holds the whole plan
    /// from the start, so every step of it is reported, the steps the walk never reached
    /// included.
    fn reported_steps(&self) -> Vec<&StepExecutionRecord> {
        self.steps
            .iter()
            .filter(|step| {
                self.mode != EXECUTION_MODE_INTERACTIVE || step.started_at.is_some()
            })
            .collect()
    }

    /// This execution's step executions in the order a report reads them: the order the
    /// walk STARTED them in ([`StepExecutionRecord::started_sequence`]), with the steps
    /// nothing has started yet after those, in the runbook's own order.
    ///
    /// `reverse` reads that order backwards: "Indicates whether to list step executions in
    /// reverse order by start time" (`DescribeAutomationStepExecutionsRequest$ReverseOrder`).
    /// The order is the one the steps RAN in rather than the one their stored instants sort
    /// by: a step the walk opened at an instant the execution was waiting for and a step
    /// carried on at the host's own instant are stamped on two clocks, so comparing the
    /// instants alone can read a run backwards. Steps no walk of this record started — the
    /// fan-out steps of a rate-controlled parent — and steps that have not started at all are
    /// ordered by their place in the record, which is what makes the order total and a page of
    /// it resumable.
    pub fn step_executions_in_order(&self, reverse: bool) -> Vec<&StepExecutionRecord> {
        let mut ordered: Vec<(usize, &StepExecutionRecord)> =
            self.reported_steps().into_iter().enumerate().collect();
        ordered.sort_by(|(left_at, left), (right_at, right)| {
            left.started_at
                .is_none()
                .cmp(&right.started_at.is_none())
                .then_with(|| left.started_sequence.cmp(&right.started_sequence))
                .then_with(|| left_at.cmp(right_at))
        });
        let mut ordered: Vec<&StepExecutionRecord> =
            ordered.into_iter().map(|(_, step)| step).collect();
        if reverse {
            ordered.reverse();
        }
        ordered
    }

    /// The modelled `StepExecution` for one step of this execution: the step's own
    /// projection ([`StepExecutionRecord::to_step_execution`]), carrying the steps the
    /// runbook may take the walk to after it — which only the whole runbook knows.
    pub fn step_execution_report(&self, step: &StepExecutionRecord) -> StepExecution {
        let at = self
            .steps
            .iter()
            .position(|held| held.step_execution_id == step.step_execution_id);
        step.to_step_execution(at.map(|at| self.valid_next_steps(at)).unwrap_or_default())
    }

    /// The step the walk enters after the step at `index` when nothing NAMES one: the step
    /// that step's own `nextStep` names, or the step the runbook declares after it at the
    /// same level — the ordering [`Self::step_after`] resolves for the walk, read here as a
    /// step NAME so the projection below can report it. `None` for the last step of a
    /// runbook that names none.
    fn unnamed_successor(&self, index: usize, definition: &runbook::RunbookStep) -> Option<String> {
        definition.next_step.clone().or_else(|| {
            self.falls_through_to(index)
                .and_then(|next| self.steps.get(next))
                .map(|next| next.definition.name.clone())
        })
    }

    /// The step the runbook declares AFTER the step at `index` at the same level: the next
    /// record of the same scope, where a scope is the runbook's own steps or ONE iteration of
    /// one loop ([`Self::scope_of`]).
    ///
    /// A loop materialises its body as records of its own, appended after every step the
    /// runbook declares, so "the next record" is not "the next step" for the last step of a
    /// scope: the last step of a runbook is followed by the first step of whatever iteration
    /// ran, and the last step of an iteration by the first step of the next one. Neither is
    /// where the walk falls through to, so neither is answered here — an iteration's last
    /// step returns to its loop ([`StepExecutionRecord::returns_to`]) and a runbook's last
    /// step ends the walk.
    fn falls_through_to(&self, index: usize) -> Option<usize> {
        let scope = self.scope_of(index);
        let next = index.saturating_add(1);
        (next < self.steps.len() && self.scope_of(next) == scope).then_some(next)
    }

    /// Which scope the step at `index` belongs to: `None` for a step the runbook declares
    /// itself, and the loop step and repetition for a step one iteration of a loop
    /// materialised.
    fn scope_of(&self, index: usize) -> Option<(usize, i32)> {
        self.steps
            .get(index)?
            .parent
            .as_ref()
            .map(|parent| (parent.step_index, parent.iteration))
    }

    /// The steps the walk may enter after the step at `index`, by name, in the order the
    /// runbook's own graph offers them ("Strings that describe the step's valid next steps",
    /// `StepExecution$ValidNextSteps`).
    ///
    /// Where the walk goes from a step is what [`Self::succeed_step`] and [`Self::fail_step`]
    /// decide, so the same members decide this: a choice of an `aws:branch` names the step it
    /// goes to and the branch its own default, or — where it declares none — the step it falls
    /// through to ([`Self::unnamed_successor`]); any other step goes to the step its `nextStep`
    /// names, or to the step the runbook declares after it, and a `step:` `onFailure` adds the
    /// step a failure sends the walk to. A step that ends the automation (`isEnd`) is followed
    /// by nothing, and neither is the last step of a runbook that names no successor.
    ///
    /// A name the runbook holds no step of is left out: it names no step the walk could
    /// enter — such a flow member ends the execution instead ([`Self::step_after`]).
    pub fn valid_next_steps(&self, index: usize) -> Vec<String> {
        // A rate-controlled parent's step executions are the fan-out, one per target
        // ([`StepExecutionRecord::fan_out`]): the walk never enters one after another — the
        // targets are run by children, under `MaxConcurrency` — so no such step names a
        // next step.
        if !self.children.is_empty() {
            return Vec::new();
        }
        let Some(definition) = self.steps.get(index).map(|step| step.definition.clone()) else {
            return Vec::new();
        };
        if definition.is_end.unwrap_or(false) {
            return Vec::new();
        }
        let mut named: Vec<String> = Vec::new();
        if definition.action == ACTION_BRANCH {
            // "If no choices match and a Default is specified, the automation goes to that
            // step": a branch goes to one of its choices, or to its default — and a branch
            // that declares NO default names nowhere of its own, so it goes where every step
            // goes when nothing names a successor ([`Self::succeed_step`]).
            if let Ok(branch) = runbook::branch_of(&definition.inputs) {
                named.extend(branch.choices.into_iter().map(|choice| choice.next_step));
                named.extend(
                    branch
                        .default
                        .or_else(|| self.unnamed_successor(index, &definition)),
                );
            }
        } else {
            named.extend(self.unnamed_successor(index, &definition));
            // "With conditional branching, we add step:stepName to support the automation
            // to go to another specific step": a failure of this step goes there.
            if let Some(on_failure) = definition
                .on_failure()
                .strip_prefix(runbook::ON_FAILURE_STEP_PREFIX)
            {
                named.push(on_failure.to_string());
            }
        }
        let mut valid: Vec<String> = Vec::with_capacity(named.len());
        for name in named {
            if self.steps.iter().any(|step| step.definition.name == name)
                && !valid.contains(&name)
            {
                valid.push(name);
            }
        }
        valid
    }

    /// Materialise everything this execution's own clock owes at `now` — the pickup its start
    /// was answered with, and every step the walk can run from where it stands.
    ///
    /// Owed whether or not anybody called, which is why a read may run it: nothing here
    /// depends on the request, only on the instant.
    ///
    /// The ONE span this emulator carries ahead of the host's clock is the pickup its start was
    /// answered with ([`PICKUP_DELAY`]), as far ahead as this clock reaches
    /// ([`OWN_CLOCK_HORIZON`]) — a span this emulator INVENTED for a transition the real service
    /// makes without one, so it is materialised rather than made a caller wait, and the walk it
    /// releases opens its first step at `now`: no span of this emulator's own is added to the
    /// ones the runbook declared.
    ///
    /// Every span the RUNBOOK declared is reached on the host's clock — the wait an `aws:sleep`
    /// asks for ([`StepExecutionRecord::due_at`]) and the window a step's own `timeoutSeconds`
    /// gives it ([`StepExecutionRecord::timeout_at`]) keep their value, so an execution inside
    /// one of them is left standing at the step, `InProgress`, which is what lets a caller stop
    /// it, signal it or read it standing there, what a `StopAutomationExecution` of a running
    /// automation is applied to and what the state-dependent refusals of a signal are defined
    /// over. An automation whose wait the host's clock has since passed is carried on by the
    /// next call, or by the clock this store runs for one ([`super::automation_bus_events`]).
    ///
    /// What the execution is waiting for ANOTHER party to do is not carried either, however short
    /// its instant: a step parked for a host run ([`actions`]), one waiting on an Amazon EC2
    /// instance ([`instance_state`]), an `aws:pause`, an `aws:approve` and an `Interactive`
    /// execution's next step all wait for something that happens outside this record — the step is
    /// `InProgress` or `Waiting` until that party has acted, and its own window closes in host
    /// time.
    pub fn materialize_due(&mut self, now: SystemTime) {
        self.materialize_owed(now);
    }

    /// Everything this execution's clock owes AT `now`, with nothing carried past it: the
    /// pickup, and the walk from where it stands.
    fn materialize_owed(&mut self, now: SystemTime) {
        if self.ended() {
            return;
        }
        if self.status == STATUS_PENDING {
            // A child the parent has not released yet has no pickup owed to it.
            let Some(runnable_at) = self.runnable_at else {
                return;
            };
            // The pickup is this emulator's OWN span, so it is materialised rather than waited
            // out: an execution whose pickup falls inside the span this clock reaches
            // ([`OWN_CLOCK_HORIZON`]) is picked up here, and the walk it releases runs at `now`
            // — the spans the runbook's own steps declare are then waited out from the instant
            // a caller is reading at, with nothing of this emulator's added to them.
            if now
                .checked_add(OWN_CLOCK_HORIZON)
                .is_none_or(|reaches| runnable_at > reaches)
            {
                return;
            }
            self.status = STATUS_IN_PROGRESS.to_string();
        }
        // A RATE-CONTROLLED start whose targets resolved to no resource fans out over nothing:
        // it holds no child to run and no step of its own, so there is nothing left for it to
        // do at the instant the service picked it up, and its status is the aggregate of the no
        // children it started — the same reading
        // ([`ComAmazonawsSsmAmazonssmState::advance_rate_control`]) a parent whose children have
        // all ended is given.
        if self.steps.is_empty() && self.children.is_empty() {
            self.status = STATUS_SUCCESS.to_string();
            self.ended_at = Some(now);
            return;
        }
        if self.steps.is_empty() {
            return;
        }
        // An execution WAITING for a caller to act is waiting for that party and not for an
        // instant, so nothing of it is carried on the clock — except the close of the window
        // the step's own `timeoutSeconds` gives it. "The timeout seconds of the step"
        // (`StepExecution$TimeoutSeconds`) is a window on the STEP, which runs out whatever the
        // step is waiting for: a pause nobody answers inside it is a step that outlived its
        // window, so the walk is carried on here and ends it exactly as it ends any other step
        // past its window ([`Self::enter_step`], which reads the same instant). The window
        // closes in HOST time ([`Self::next_instant_of_its_own`] carries no instant of a
        // waiting execution ahead of the clock), so a caller reading the execution before it is
        // out still sees it waiting.
        if self.status == STATUS_WAITING {
            if !self.waiting_step_outlived_its_window(now) {
                return;
            }
            self.status = STATUS_IN_PROGRESS.to_string();
        }
        // A rate-controlled parent walks nothing itself: the runbook is walked once per
        // target by the children it started, and this record's own step executions report
        // what those children have done with each step
        // ([`ComAmazonawsSsmAmazonssmState::advance_rate_control`]).
        if !self.children.is_empty() {
            return;
        }
        self.walk(now);
    }

    /// Whether the step the walk STANDS at has outlived the window its own `timeoutSeconds`
    /// gave it, for an execution that is waiting for a caller to act.
    ///
    /// The window is the step's ([`StepExecutionRecord::timeout_at`], written when the step was
    /// opened), so it is read here exactly as the walk reads it — what the step BECOMES past it
    /// is the walk's own answer ([`Self::enter_step`]) and nothing is decided twice.
    fn waiting_step_outlived_its_window(&self, now: SystemTime) -> bool {
        self.current
            .and_then(|index| self.steps.get(index))
            .is_some_and(|step| step.timeout_at.is_some_and(|closes| closes <= now))
    }

    /// Walk the steps from where the walk stands, as far as `now` allows, and come to rest.
    ///
    /// The one loop over the runbook's steps: both the walk the clock owes
    /// ([`Self::materialize_due`]) and the one a host run or a caller's signal carries on
    /// run it, so where an execution comes to rest is decided in one place.
    fn walk(&mut self, now: SystemTime) {
        let mut entries = 0usize;
        while let Some(index) = self.current {
            entries += 1;
            if entries > MAX_STEP_ENTRIES {
                self.failure_message = Some(format!(
                    "The runbook's steps did not end after {MAX_STEP_ENTRIES} step entries"
                ));
                self.current = None;
                break;
            }
            match self.enter_step(index, now) {
                Walked::Running | Walked::Pending => return,
                Walked::Waiting => {
                    self.status = STATUS_WAITING.to_string();
                    return;
                }
                Walked::Moved(next) => self.current = next,
            }
        }
        // A CANCELLATION has already decided what this execution ends as: the walk was
        // carrying on only to process the handler the cancelled step's `onCancel` named, and
        // whatever that handler came to, the automation was cancelled
        // ([`Self::cancel_where_it_stands`]).
        if self.cancelling {
            self.status = STATUS_CANCELLED.to_string();
            self.ended_at = Some(now);
            return;
        }
        // "Interactive … you must manually start each step": such an automation is its
        // CALLER's to carry on and to END — the walk running out of steps leaves it waiting
        // for the caller, and what finishes it is the caller's own completion ([`Self::stop`]
        // with [`STOP_TYPE_COMPLETE`], the stop type only this mode admits) or a
        // cancellation. An automation whose walk FAILED is ended by that failure whatever
        // mode it runs in: there is no step left for a caller to start.
        if self.mode == EXECUTION_MODE_INTERACTIVE && self.failure_message.is_none() {
            self.status = STATUS_WAITING.to_string();
            return;
        }
        self.status = if self.failure_message.is_some() {
            // A step that outlived its own window is what `TimedOut` reports, and an
            // outcome a step's action reached is what `Failed` does.
            if self.timed_out {
                STATUS_TIMED_OUT.to_string()
            } else {
                STATUS_FAILED.to_string()
            }
        } else {
            STATUS_SUCCESS.to_string()
        };
        self.ended_at = Some(now);
    }

    /// Run what the step at `index` can run at `now`.
    ///
    /// `index` is this record's own ([`Self::current`], which [`Self::step_after`] keeps
    /// inside [`Self::steps`]), never a request's; every read of it below still goes
    /// through `get`, so a walk can only ever end early rather than reach past the steps
    /// the runbook declared.
    fn enter_step(&mut self, index: usize, now: SystemTime) -> Walked {
        let Some(step) = self.steps.get(index) else {
            return Walked::Moved(None);
        };
        if is_terminal(&step.status) {
            // The walk was sent back to a step that has already ended, so the runbook's
            // own flow members loop. Nothing runs a step twice here.
            let name = step.definition.name.clone();
            self.failure_message = Some(format!(
                "Step {name} was reached twice; a runbook's steps cannot loop"
            ));
            return Walked::Moved(None);
        }
        if step.status == STATUS_PENDING {
            return self.start_step(index, now);
        }
        // "The timeout seconds of the step" (`StepExecution$TimeoutSeconds`) is the window
        // the runbook gave this step, and the step has outlived it: whatever it was waiting
        // for, it is not going to be reported as having reached it. A step whose own wait came
        // due no later than the window closed did NOT outlive it, however long after both
        // instants this walk arrives, so that step is taken at the outcome its wait reached
        // below.
        if step.timeout_at.is_some_and(|closes| {
            closes <= now && step.due_at.is_none_or(|due| closes < due)
        }) {
            let why = step_timed_out_message(&step.definition.name);
            return self.time_out_step(index, now, why);
        }
        // An `aws:loop` step is entered again after each iteration of its own body, which
        // is what decides whether another iteration runs.
        if step.loop_run.is_some() {
            return self.continue_loop(index, now);
        }
        // A step whose action a host run performs is parked until that run has been
        // recorded: nothing about it is decided here.
        if step.host_action.is_some() {
            return Walked::Pending;
        }
        // A step whose work is another service's is running until that service answers: what
        // it asked for is recorded on the step, and the answer is fed back into it
        // ([`Self::record_instance_state`]), so the walk reads the outcome here rather than
        // deciding one of its own.
        if let Some(change) = step.instance_state.clone() {
            let name = step.definition.name.clone();
            if let Some(why) = change.failure {
                return self.fail_step(index, now, why);
            }
            if change.settled {
                return self.succeed_step(index, now, None);
            }
            // "DesiredStateTransitionTimeout — The amount of time to complete the desired
            // state transition": past it the instances are not where the step asked for
            // them, which fails the step.
            return match step.due_at {
                Some(due) if due <= now => self.fail_step(
                    index,
                    now,
                    instance_state::transition_timed_out_message(&change, &name),
                ),
                _ => Walked::Running,
            };
        }
        // The only step the walk leaves running is a wait, and what it is waiting for is
        // its own instant.
        match step.due_at {
            Some(due) if now < due => Walked::Running,
            _ => self.succeed_step(index, now, None),
        }
    }

    /// Resolve the step's inputs and run its action, as far as `now` allows.
    fn start_step(&mut self, index: usize, now: SystemTime) -> Walked {
        // "Interactive … you must manually start each step": a step of an interactive
        // execution runs when the caller signals it, so the walk waits here until the
        // `StartStep` signal that names this step has arrived.
        if self.mode == EXECUTION_MODE_INTERACTIVE
            && !self.steps.get(index).is_some_and(|step| step.signalled)
        {
            return Walked::Waiting;
        }
        let resolved = match self.open_step(index, now) {
            Ok(resolved) => resolved,
            Err(walked) => return walked,
        };
        let Some(definition) = self.steps.get(index).map(|step| step.definition.clone()) else {
            return Walked::Moved(None);
        };
        match definition.action.as_str() {
            ACTION_BRANCH => self.run_branch(index, now, &resolved),
            ACTION_SLEEP => self.run_sleep(index, now, &definition.name, &resolved),
            ACTION_LOOP => self.run_loop(index, now, &resolved),
            instance_state::ACTION_CHANGE_INSTANCE_STATE => {
                self.run_change_instance_state(index, now, &definition.name, &resolved)
            }
            // "aws:pause … pauses the automation": the execution waits for the caller's
            // signal, which is exactly what the action does. `aws:approve` waits the same
            // way, for the approval or the rejection its approvers send — unless the gate it
            // declares can never be answered at all, which fails the step the instant the walk
            // reaches it rather than parking the execution on it for ever
            // ([`StepExecutionRecord::approval_is_unsatisfiable`]).
            ACTION_PAUSE | ACTION_APPROVE => {
                if let Some(why) = self
                    .steps
                    .get(index)
                    .filter(|step| step.approval_is_unsatisfiable())
                    .map(|step| {
                        unsatisfiable_approval_message(
                            &definition.name,
                            step.min_required_approvals(),
                            step.approvers().len(),
                        )
                    })
                {
                    return self.fail_step(index, now, why);
                }
                if let Some(step) = self.steps.get_mut(index) {
                    step.status = STATUS_WAITING.to_string();
                }
                Walked::Waiting
            }
            // The actions whose work happens outside this store's lock: the step keeps
            // the inputs the walk just resolved and the host runs it ([`actions`]).
            action if HOST_RUN_ACTIONS.contains(&action) => {
                if let Some(step) = self.steps.get_mut(index) {
                    step.host_action = Some(HostAction {
                        inputs: resolved,
                        claimed_at: None,
                        ran_at: None,
                    });
                }
                Walked::Pending
            }
            action => self.fail_step(
                index,
                now,
                format!(
                    "The {action} action of step {} runs where this emulator does not reach, so \
                     nothing ran for this step",
                    definition.name
                ),
            ),
        }
    }

    /// OPEN the step at `index`: the values the execution holds are resolved into it and its
    /// window opens, which is what starting a step is — and what every step this store
    /// reports as started has had done to it. `Err` is what the walk does with a step whose
    /// references could not be resolved at all.
    ///
    /// Opening a step runs NOTHING of its action: what the action does is
    /// [`Self::start_step`]'s, and a step a stop ends is opened and never run.
    fn open_step(&mut self, index: usize, now: SystemTime) -> Result<Map<String, Value>, Walked> {
        let variables = self.variables_at(index, now);
        let Some(definition) = self.steps.get(index).map(|step| step.definition.clone()) else {
            return Err(Walked::Moved(None));
        };
        // The two members of an `aws:loop` that are read PER ITERATION are not resolved
        // here: resolving them at the loop's own opening would freeze the body's inputs and
        // the loop's condition at the values of this one instant
        // ([`runbook::LOOP_DEFERRED_INPUTS`]).
        let deferred: &[&str] = if definition.action == ACTION_LOOP {
            runbook::LOOP_DEFERRED_INPUTS
        } else {
            &[]
        };
        let mut to_resolve = Map::new();
        for (member, declared) in &definition.inputs {
            if !deferred.contains(&member.as_str()) {
                to_resolve.insert(member.clone(), declared.clone());
            }
        }
        let mut budget = self.resolved_input_budget;
        let typed = self.typed_values();
        let mut resolved = match runbook::resolve_inputs(&to_resolve, &variables, &typed, &mut budget)
        {
            Ok(resolved) => resolved,
            Err(why) => return Err(self.fail_step(index, now, why)),
        };
        self.resolved_input_budget = budget;
        for member in deferred {
            if let Some(declared) = definition.inputs.get(*member) {
                resolved.insert((*member).to_string(), declared.clone());
            }
        }
        // "The timeout seconds of the step": the window opens when the step does, so a step
        // that declares one is held to it from this instant.
        let timeout_at = definition
            .timeout_seconds
            .filter(|seconds| *seconds > 0)
            .and_then(|seconds| u64::try_from(seconds).ok())
            .and_then(|seconds| now.checked_add(Duration::from_secs(seconds)));
        // Where this step falls in the order the walk started this execution's steps, taken
        // before the step is written and kept once taken: a step the walk RE-opens (a try of a
        // step its `maxAttempts` gives another) was started where it was started.
        let sequence = self.next_started_sequence();
        if let Some(step) = self.steps.get_mut(index) {
            step.inputs = resolved
                .iter()
                .map(|(name, value)| (name.clone(), runbook::reported(value)))
                .collect();
            step.status = STATUS_IN_PROGRESS.to_string();
            step.started_at = Some(now);
            step.started_sequence = step.started_sequence.or(Some(sequence));
            step.timeout_at = timeout_at;
        }
        Ok(resolved)
    }

    /// The place in the started order the NEXT step this walk opens takes
    /// ([`StepExecutionRecord::started_sequence`]): one past the furthest place any step of this
    /// execution holds, and `0` where the walk has started none.
    fn next_started_sequence(&self) -> usize {
        self.steps
            .iter()
            .filter_map(|step| step.started_sequence)
            .max()
            .map_or(0, |held| held.saturating_add(1))
    }

    /// Decide an `aws:branch` step's choice and go where it points.
    fn run_branch(&mut self, index: usize, now: SystemTime, inputs: &Map<String, Value>) -> Walked {
        let branch = match runbook::branch_of(inputs) {
            Ok(branch) => branch,
            Err(why) => return self.fail_step(index, now, why),
        };
        for choice in &branch.choices {
            match runbook::holds(&choice.condition, 0) {
                Ok(true) => return self.succeed_step(index, now, Some(choice.next_step.clone())),
                Ok(false) => {}
                Err(why) => return self.fail_step(index, now, why),
            }
        }
        // "If no choices match and a Default is specified, the automation goes to that
        // step". With no `Default` the branch names nowhere of its own, so the step takes
        // the ordering every step of a runbook takes when nothing names a successor: the
        // walk goes on to the step declared after it, which is also what its own `nextStep`
        // and `isEnd` are read against ([`Self::succeed_step`]).
        match branch.default.clone() {
            Some(default) => self.succeed_step(index, now, Some(default)),
            None => self.succeed_step(index, now, None),
        }
    }

    /// Wait out an `aws:sleep` step's own span.
    fn run_sleep(
        &mut self,
        index: usize,
        now: SystemTime,
        name: &str,
        inputs: &Map<String, Value>,
    ) -> Walked {
        let duration = inputs.get("Duration").map(runbook::rendered);
        let timestamp = inputs.get("Timestamp").map(runbook::rendered);
        let due = match (duration.as_deref(), timestamp.as_deref()) {
            // The span the step asks to wait keeps its value: it is the wait the runbook
            // asked for, not one this emulator chose. A span no instant can be reached by
            // adding is no span to wait out, so it fails the step rather than the call.
            (Some(duration), _) if !duration.is_empty() => {
                match ::service_common::iso8601_span::iso8601_span(duration)
                    .and_then(|span| now.checked_add(span))
                {
                    Some(due) => due,
                    None => {
                        return self.fail_step(
                            index,
                            now,
                            format!(
                                "The Duration {duration:?} of step {name} is not an ISO 8601 \
                                 duration"
                            ),
                        )
                    }
                }
            }
            (_, Some(timestamp)) if !timestamp.is_empty() => {
                match ::aws_smithy_types::DateTime::from_str(
                    timestamp,
                    ::aws_smithy_types::date_time::Format::DateTime,
                )
                .ok()
                .and_then(|at| SystemTime::try_from(at).ok())
                {
                    Some(at) => at,
                    None => {
                        return self.fail_step(
                            index,
                            now,
                            format!(
                                "The Timestamp {timestamp:?} of step {name} is not an ISO 8601 \
                                 timestamp"
                            ),
                        )
                    }
                }
            }
            _ => {
                return self.fail_step(
                    index,
                    now,
                    format!("Step {name} declares neither a Duration nor a Timestamp to sleep for"),
                )
            }
        };
        if let Some(step) = self.steps.get_mut(index) {
            step.due_at = Some(due);
        }
        if now < due {
            return Walked::Running;
        }
        self.succeed_step(index, now, None)
    }

    /// Record what an `aws:changeInstanceState` step asks Amazon EC2 for and leave the step
    /// running.
    ///
    /// The instance is that service's resource and the transition is its own, so nothing is
    /// decided here: the call is made off the store lock
    /// ([`instance_state::drive_due`]) and its answer comes back through
    /// [`Self::record_instance_state`]. The step's own window is the one its
    /// `DesiredStateTransitionTimeout` asks for, which is what [`Self::enter_step`] holds it
    /// to.
    fn run_change_instance_state(
        &mut self,
        index: usize,
        now: SystemTime,
        name: &str,
        inputs: &Map<String, Value>,
    ) -> Walked {
        let change = match instance_state::change_of(inputs, name) {
            Ok(change) => change,
            Err(why) => return self.fail_step(index, now, why),
        };
        let Some(due) = now.checked_add(change.transition_timeout) else {
            return self.fail_step(
                index,
                now,
                format!(
                    "The DesiredStateTransitionTimeout of step {name} names no instant this \
                     step could wait until"
                ),
            );
        };
        if let Some(step) = self.steps.get_mut(index) {
            step.due_at = Some(due);
            step.instance_state = Some(change);
        }
        Walked::Running
    }

    /// Reserve the ONE call the `aws:changeInstanceState` step `step_execution_id` makes to
    /// Amazon EC2, by marking its change as asked BEFORE that call is made.
    ///
    /// "the change is asked for ONCE, and everything after it is that service's own
    /// transition" ([`instance_state::InstanceStateChange::asked`]) — and what reports an
    /// automation is whichever operation a caller happens to make, so two reports can reach
    /// the same waiting step at the same instant. Recording the ask only when the call
    /// ANSWERS would let both of them ask that service to move the instance, and the second
    /// move would fight the first: a stop asked twice around a start lands on an instance
    /// that service has already begun starting. The reservation is taken under this store's
    /// lock, where the step is picked, so exactly one of them makes the call and the others
    /// go on reading the state back.
    pub fn reserve_instance_state_ask(&mut self, step_execution_id: &str) {
        let Some(step) = self
            .steps
            .iter_mut()
            .find(|step| step.step_execution_id == step_execution_id)
        else {
            return;
        };
        if let Some(change) = step.instance_state.as_mut() {
            change.asked = true;
        }
    }

    /// Record what Amazon EC2 answered about the step `step_execution_id`, and let the walk
    /// go on from where it stopped.
    ///
    /// The one way that service's answer reaches this execution: a step waiting on it is
    /// `InProgress` until the answer says the instances are where it asked for them
    /// ([`instance_state::Answered::Settled`]), that service refused the call
    /// ([`instance_state::Answered::Failed`], which fails the step as the action's own
    /// failure does), or the step's window runs out — and the walk decides each of those in
    /// [`Self::enter_step`], so the transition is the walk's whatever a caller polls.
    pub fn record_instance_state(
        &mut self,
        step_execution_id: &str,
        answered: instance_state::Answered,
        now: SystemTime,
    ) {
        let Some(step) = self
            .steps
            .iter_mut()
            .find(|step| step.step_execution_id == step_execution_id)
        else {
            return;
        };
        let Some(change) = step.instance_state.as_mut() else {
            return;
        };
        match answered {
            instance_state::Answered::Asked => change.asked = true,
            instance_state::Answered::Settled => {
                change.asked = true;
                change.settled = true;
            }
            instance_state::Answered::Failed(why) => change.failure = Some(why),
        }
        self.materialize_due(now);
    }

    /// End the step at `index` with `status`, closing its execution window.
    fn end_step(&mut self, index: usize, now: SystemTime, status: &str) {
        if let Some(step) = self.steps.get_mut(index) {
            step.status = status.to_string();
            step.ended_at = Some(now);
            step.due_at = None;
            step.timeout_at = None;
        }
    }

    /// The step succeeded: the walk goes to `named`, to the step the definition's
    /// `nextStep` names, or to the step declared after it.
    fn succeed_step(&mut self, index: usize, now: SystemTime, named: Option<String>) -> Walked {
        self.end_step(index, now, STATUS_SUCCESS);
        let Some(definition) = self.steps.get(index).map(|step| step.definition.clone()) else {
            return Walked::Moved(None);
        };
        if definition.is_end.unwrap_or(false) {
            return self.step_after(index, None, now, true);
        }
        let next = named.or(definition.next_step);
        self.step_after(index, next, now, false)
    }

    /// The step failed: the execution fails with it when the step is critical, and the
    /// walk does what the step's `onFailure` says.
    fn fail_step(&mut self, index: usize, now: SystemTime, why: String) -> Walked {
        self.end_failed_step(index, now, STATUS_FAILED, StepFailure::acted(why), false)
    }

    /// The same, for a step whose failure carries its own stage, type and details
    /// ([`StepFailure`]) — the refusal of the API call the step invoked.
    fn fail_step_with(&mut self, index: usize, now: SystemTime, failure: StepFailure) -> Walked {
        self.end_failed_step(index, now, STATUS_FAILED, failure, false)
    }

    /// The step outlived its own `timeoutSeconds`: the step ends `TimedOut` and, when it is
    /// critical, so does the execution — the automation ran out of the window the runbook
    /// gave that step rather than reaching an outcome.
    ///
    /// Where the walk goes next is the step's own `onFailure`, exactly as for a failure its
    /// action reached: a non-critical step the runbook continues past leaves the automation
    /// running.
    fn time_out_step(&mut self, index: usize, now: SystemTime, why: String) -> Walked {
        self.end_failed_step(index, now, STATUS_TIMED_OUT, StepFailure::acted(why), true)
    }

    /// End the step at `index` unsuccessfully at `status` and route the walk on.
    ///
    /// The one place a step's failure is recorded and the execution's own outcome decided
    /// from it: the step keeps the message and the details of what failed it, a CRITICAL
    /// step's failure becomes the execution's (and `timed_out` says which outcome that is),
    /// and the walk then does what the step's `onFailure` says — abort, continue past it, or
    /// go to the step it names.
    ///
    /// A step INSIDE a loop is a step like any other: the loop is not failed by it — how
    /// many iterations a loop runs is what its `Iterators`, its `LoopCondition` and its
    /// `MaxIterations` say — and what its failure does to the automation is what its own
    /// `onFailure` and `isCritical` say, so a non-critical failure the runbook continues past
    /// leaves the loop iterating and the automation running.
    fn end_failed_step(
        &mut self,
        index: usize,
        now: SystemTime,
        status: &str,
        failure: StepFailure,
        timed_out: bool,
    ) -> Walked {
        // "maxAttempts: The number of times the step should be retried in case of failure"
        // (`StepExecution$MaxAttempts`): a step the runbook gave more than one try is not
        // failed until its tries are spent, so another try is begun here rather than the
        // step being ended ([`Self::retry_failed_step`]). A step that outlived its own
        // `timeoutSeconds` is not retried: what ended it is the WINDOW the runbook gave it,
        // which another try inside the same window would only run out of again.
        if !timed_out && self.retry_failed_step(index, &failure) {
            return Walked::Moved(Some(index));
        }
        self.end_step(index, now, status);
        let Some(step) = self.steps.get_mut(index) else {
            return Walked::Moved(None);
        };
        step.failure_message = Some(failure.message.clone());
        step.failure = Some(failure.clone());
        let definition = step.definition.clone();
        if definition.critical() && self.failure_message.is_none() {
            self.failure_message = Some(failure.message);
            self.timed_out = timed_out;
        }
        if definition.is_end.unwrap_or(false) {
            return self.step_after(index, None, now, true);
        }
        let on_failure = definition.on_failure();
        if let Some(named) = on_failure.strip_prefix(runbook::ON_FAILURE_STEP_PREFIX) {
            let named = named.to_string();
            return self.step_after(index, Some(named), now, false);
        }
        if on_failure == runbook::ON_FAILURE_CONTINUE {
            let next = definition.next_step.clone();
            return self.step_after(index, next, now, false);
        }
        // "Abort will fail the automation when the step fails", which is the default.
        self.step_after(index, None, now, true)
    }

    /// Give the step at `index` ANOTHER try of its action, answering whether one was left.
    ///
    /// "maxAttempts: The number of times the step should be retried in case of failure"
    /// (`StepExecution$MaxAttempts`), so a step the runbook gave more than one try has failed
    /// only once every try has: the step is opened again — its inputs resolved and its window
    /// opened afresh, the way starting a step does it ([`Self::open_step`]) — and its action
    /// run again. What the try that failed came to is kept on the step while the next one
    /// runs, so a read taken between two tries says what the last one came to rather than
    /// reporting nothing at all.
    ///
    /// How many tries this emulator performs for one step is bounded besides
    /// ([`MAX_STEP_ATTEMPTS`]), like everything else one execution may ask of this store.
    fn retry_failed_step(&mut self, index: usize, failure: &StepFailure) -> bool {
        let Some(step) = self.steps.get_mut(index) else {
            return false;
        };
        // A declaration that names no count, or one below a single try, is one try: the step
        // runs once and is failed by it.
        let declared = step
            .definition
            .max_attempts
            .and_then(|declared| u32::try_from(declared).ok())
            .unwrap_or(1)
            .clamp(1, MAX_STEP_ATTEMPTS);
        let failed = step.failed_attempts.saturating_add(1);
        step.failed_attempts = failed;
        if failed >= declared {
            return false;
        }
        step.failure_message = Some(failure.message.clone());
        step.failure = Some(failure.clone());
        // Nothing of the try that failed stands in for the work the next one has to do: the
        // step goes back to where a step the walk has not run yet stands, and the walk starts
        // it again.
        step.status = STATUS_PENDING.to_string();
        step.ended_at = None;
        step.due_at = None;
        step.timeout_at = None;
        step.host_action = None;
        step.instance_state = None;
        step.outputs = BTreeMap::new();
        true
    }

    /// Where the walk goes after the step at `index`: the step `named` names, or the one
    /// the runbook declares after it. A name the runbook holds no step of ends the
    /// execution with that as its failure.
    ///
    /// `ends` is a step the walk goes NOWHERE from — a step that aborted the automation or
    /// one whose `isEnd` ends it — which is still a move, because leaving a step is what
    /// tells a loop the walk has left it ([`Self::close_loops_left`]).
    fn step_after(
        &mut self,
        index: usize,
        named: Option<String>,
        now: SystemTime,
        ends: bool,
    ) -> Walked {
        let next = match (ends, named) {
            (true, _) => None,
            // A cancellation runs the ONE step the cancelled step's `onCancel` named and
            // nothing after it: the automation is being cancelled, so where that handler's
            // own flow members point is not somewhere the walk goes
            // ([`Self::cancel_where_it_stands`]).
            _ if self.cancelling => None,
            // A step the LOOP materialised returns to the loop step when nothing names a
            // successor, so the loop decides whether another iteration runs; every other
            // step falls through to the step the runbook declares after it at its own level
            // ([`Self::falls_through_to`]).
            (false, None) => self
                .steps
                .get(index)
                .and_then(|step| step.returns_to)
                .or_else(|| self.falls_through_to(index)),
            (false, Some(name)) => match self.step_named(&name) {
                Some(next) => Some(next),
                None => {
                    if self.failure_message.is_none() {
                        self.failure_message =
                            Some(format!("The runbook declares no step named {name}"));
                    }
                    None
                }
            },
        };
        self.close_loops_left(index, next, now);
        Walked::Moved(next)
    }

    /// The step `name` names, by index: the first step of that name the walk could still
    /// enter, and otherwise the first step that carries it.
    ///
    /// A step an `aws:loop` materialises carries the name its declaration gives it in every
    /// iteration, so one name may be held by several records; the one a flow member names is
    /// the one that has not ended — the iteration being walked — and a name whose every
    /// record has ended is left to the walk's own "a step cannot be reached twice" reading.
    fn step_named(&self, name: &str) -> Option<usize> {
        self.steps
            .iter()
            .position(|step| step.definition.name == name && !is_terminal(&step.status))
            .or_else(|| {
                self.steps
                    .iter()
                    .position(|step| step.definition.name == name)
            })
    }

    /// End every loop step the walk has just LEFT, from the step at `from` to `to`.
    ///
    /// A step inside a loop may send the walk outside it — an `aws:branch` naming a step of
    /// the runbook itself, a failure that aborts the automation — and the loop step is then
    /// finished with without its own iterations having run out: that is what `Exited` says
    /// (`AutomationExecutionStatus`). A move that stays inside the loop, or that goes to the
    /// loop step itself, leaves it running.
    fn close_loops_left(&mut self, from: usize, to: Option<usize>, now: SystemTime) {
        let mut left = self.loop_of(from);
        let mut depth = 0usize;
        while let Some(loop_index) = left {
            depth += 1;
            if depth > MAX_LOOP_NESTING {
                return;
            }
            let inside = to.is_some_and(|to| {
                to == loop_index || self.loops_containing(to).contains(&loop_index)
            });
            if inside {
                return;
            }
            self.end_step(loop_index, now, STATUS_EXITED);
            if let Some(step) = self.steps.get_mut(loop_index) {
                step.loop_run = None;
            }
            left = self.loop_of(loop_index);
        }
    }

    /// The loop step the step at `index` was materialised inside, if any.
    fn loop_of(&self, index: usize) -> Option<usize> {
        self.steps
            .get(index)?
            .parent
            .as_ref()
            .map(|parent| parent.step_index)
    }

    /// Every loop step the step at `index` is inside, innermost first.
    fn loops_containing(&self, index: usize) -> Vec<usize> {
        let mut holding: Vec<usize> = Vec::new();
        let mut at = Some(index);
        while let Some(held) = at.and_then(|held| self.loop_of(held)) {
            if holding.len() >= MAX_LOOP_NESTING || holding.contains(&held) {
                break;
            }
            holding.push(held);
            at = Some(held);
        }
        holding
    }

    /// Open the loop the step at `index` declares and begin its first iteration.
    ///
    /// Nothing of the loop is RUN here: what a loop does is run the steps its `Steps`
    /// declares, and those are steps of this same runbook — so the iteration is
    /// materialised as step executions of its own and the walk enters them
    /// ([`Self::begin_iteration`]).
    fn run_loop(&mut self, index: usize, now: SystemTime, inputs: &Map<String, Value>) -> Walked {
        let Some(definition) = self.steps.get(index).map(|step| step.definition.clone()) else {
            return Walked::Moved(None);
        };
        let declared = match runbook::loop_of(inputs, &definition.inputs, &definition.name) {
            Ok(declared) => declared,
            Err(why) => return self.fail_step(index, now, why),
        };
        if let Some(step) = self.steps.get_mut(index) {
            step.loop_run = Some(LoopRun {
                declared,
                started: 0,
            });
        }
        self.continue_loop(index, now)
    }

    /// Decide whether the loop at `index` runs another iteration, and run it when it does.
    ///
    /// Entered when the loop opens and again after each iteration's last step, so the
    /// decision is made in one place: a loop iterating over values has one iteration per
    /// value, a loop iterating on a condition has one for as long as that condition holds
    /// — read again here, against the values the previous iteration produced — and either
    /// is held to its own `MaxIterations`. A loop with no iteration left SUCCEEDS, and the
    /// walk goes where the loop step's own flow members say.
    fn continue_loop(&mut self, index: usize, now: SystemTime) -> Walked {
        let Some(run) = self
            .steps
            .get(index)
            .and_then(|step| step.loop_run.clone())
        else {
            return self.succeed_step(index, now, None);
        };
        let iterator_value = match &run.declared.iterator_values {
            Some(values) => match values.get(run.started) {
                Some(value) => Some(value.clone()),
                // Every value has had its iteration.
                None => return self.finish_loop(index, now),
            },
            None => None,
        };
        if run.started >= run.declared.max_iterations {
            return self.finish_loop(index, now);
        }
        if let Some(condition) = &run.declared.condition {
            let variables = self.variables_at(index, now);
            let resolved = match runbook::resolve(&Value::Object(condition.clone()), &variables) {
                Ok(resolved) => resolved,
                Err(why) => return self.fail_step(index, now, why),
            };
            let holds = resolved
                .as_object()
                .map(|condition| runbook::holds(condition, 0))
                .unwrap_or_else(|| {
                    Err(format!(
                        "The {} of a loop step must be a condition",
                        runbook::LOOP_CONDITION_INPUT
                    ))
                });
            match holds {
                Ok(true) => {}
                Ok(false) => return self.finish_loop(index, now),
                Err(why) => return self.fail_step(index, now, why),
            }
        }
        self.begin_iteration(index, now, run, iterator_value)
    }

    /// The loop has no iteration left: the loop step succeeds and the walk carries on past
    /// it.
    fn finish_loop(&mut self, index: usize, now: SystemTime) -> Walked {
        if let Some(step) = self.steps.get_mut(index) {
            step.loop_run = None;
        }
        self.succeed_step(index, now, None)
    }

    /// Materialise the next iteration of the loop at `index` and enter its first step.
    ///
    /// One step execution per step the loop's `Steps` declares, each carrying the loop step
    /// as its [`ParentStep`] — "Information about the parent step", with the repetition and
    /// the iterator value this iteration runs for — and the LAST of them returning to the
    /// loop step, which is what makes the loop iterate rather than fall through.
    fn begin_iteration(
        &mut self,
        index: usize,
        now: SystemTime,
        run: LoopRun,
        iterator_value: Option<String>,
    ) -> Walked {
        let body = run.declared.body.clone();
        let iteration = run.started.saturating_add(1);
        if self.steps.len().saturating_add(body.len()) > MAX_STEP_RECORDS {
            let why = format!(
                "This automation's steps would run past the {MAX_STEP_RECORDS} step executions \
                 one execution holds"
            );
            return self.fail_step(index, now, why);
        }
        let Some(parent) = self.steps.get(index).map(|step| ParentStep {
            step_index: index,
            step_execution_id: step.step_execution_id.clone(),
            step_name: step.definition.name.clone(),
            action: step.definition.action.clone(),
            iteration: i32::try_from(iteration).unwrap_or(i32::MAX),
            iterator_value: iterator_value.clone(),
        }) else {
            return Walked::Moved(None);
        };
        let first = self.steps.len();
        let last = first.saturating_add(body.len()).saturating_sub(1);
        for definition in body {
            let step_execution_id = self.mint_step_execution_id();
            let mut record = StepExecutionRecord::pending(definition, step_execution_id);
            record.parent = Some(parent.clone());
            self.steps.push(record);
        }
        if let Some(step) = self.steps.get_mut(last) {
            step.returns_to = Some(index);
        }
        if let Some(step) = self.steps.get_mut(index) {
            if let Some(run) = step.loop_run.as_mut() {
                run.started = iteration;
            }
        }
        Walked::Moved(Some(first))
    }

    /// The id of a step execution this execution materialises for a loop's iteration.
    ///
    /// "The unique ID of a step execution" is minted by the store when an execution starts;
    /// a step a loop materialises is minted from the EXECUTION's own id and the number of
    /// records it already holds, which is unique within the execution and stable for the
    /// record it names — the walk runs under the store lock and may not reach the store's
    /// own minter from here.
    fn mint_step_execution_id(&self) -> String {
        super::minted_uuid_in_scope(
            super::ID_KIND_AUTOMATION_EXECUTION,
            self.execution_id.as_bytes(),
            self.steps.len() as u64,
        )
    }

    /// The step the walk is RUNNING, which is what "the step that is currently running"
    /// (`AutomationExecution$CurrentStepName`) names: the step the walk stands at, once it
    /// has started and before it has ended. `None` for an execution nothing has picked up
    /// yet, one whose walk has left its last step, and one that runs children rather than
    /// steps of its own.
    pub fn running_step(&self) -> Option<&StepExecutionRecord> {
        self.current
            .and_then(|index| self.steps.get(index))
            .filter(|step| !is_terminal(&step.status) && step.started_at.is_some())
    }

    /// The step execution the walk is PARKED at for a host run, if any: the step whose
    /// action [`actions`] performs, with the inputs the walk resolved for it.
    pub fn host_action_step(&self) -> Option<&StepExecutionRecord> {
        self.current
            .and_then(|index| self.steps.get(index))
            .filter(|step| step.host_action.is_some())
    }

    /// TAKE the host run this execution is parked for, so this caller runs it and no other
    /// does: the step's index and everything running its action takes.
    ///
    /// `None` when the execution is parked for nothing, and when another call took the step
    /// less than that step's own claim lease ago ([`claim_lease`]) — that call is running it.
    pub fn claim_host_action(&mut self, now: SystemTime) -> Option<actions::ClaimedAction> {
        let index = self.current?;
        let execution_id = self.execution_id.clone();
        let region = self.region.clone();
        let assume_role = self.assume_role();
        let started_by = self.executed_by.clone();
        let step = self.steps.get_mut(index)?;
        let definition = step.definition.clone();
        let closes_at = step.timeout_at;
        let lease = claim_lease(&definition.action);
        let pending = step.host_action.as_mut()?;
        if pending
            .claimed_at
            .is_some_and(|claimed| now < claimed + lease)
        {
            return None;
        }
        pending.claimed_at = Some(now);
        Some(actions::ClaimedAction {
            execution_id,
            region,
            step_index: index,
            step_name: definition.name,
            action: definition.action,
            inputs: pending.inputs.clone(),
            outputs: definition.outputs,
            assume_role,
            started_by,
            closes_at,
        })
    }

    /// The role this execution's steps act as: the `AutomationAssumeRole` its parameters
    /// resolved to ([`ASSUME_ROLE_PARAMETER`]), or `None` where the runbook declares none.
    fn assume_role(&self) -> Option<String> {
        self.resolved_parameters
            .get(ASSUME_ROLE_PARAMETER)
            .and_then(|values| values.first())
            .filter(|role| !role.is_empty())
            .cloned()
    }

    /// Record what a host run of the step at `index` came to, and carry the walk on from
    /// there.
    ///
    /// Does nothing when that step is no longer parked for a run — another call already
    /// recorded one, or the execution was stopped meanwhile — so one step's action is
    /// recorded once however many callers reached it.
    pub fn record_host_action(
        &mut self,
        index: usize,
        outcome: actions::ActionOutcome,
        now: SystemTime,
    ) {
        if self.ended() {
            return;
        }
        // Nothing was established about the step, so nothing is recorded for it: the claim
        // is given back and the step stays parked for the next call to run. That the step WAS
        // run is taken down, though — it is what puts the executions still owed a run ahead of
        // this one next time ([`HostAction::ran_at`]).
        if let actions::ActionOutcome::NotRun(_) = outcome {
            if let Some(pending) = self
                .steps
                .get_mut(index)
                .and_then(|step| step.host_action.as_mut())
            {
                pending.claimed_at = None;
                pending.ran_at = Some(now);
            }
            return;
        }
        // The step is parked for exactly one run: taking the claim here is what makes the
        // record the FIRST caller's, so a second one that answers later records nothing.
        let claimed = self
            .steps
            .get_mut(index)
            .and_then(|step| step.host_action.take());
        if claimed.is_none() {
            return;
        }
        let walked = match outcome {
            actions::ActionOutcome::Succeeded(outputs) => {
                if let Some(step) = self.steps.get_mut(index) {
                    step.outputs = outputs;
                }
                self.succeed_step(index, now, None)
            }
            // The step's own action came to a failure, which Systems Manager words in its
            // own sentence around what the action came to
            // ([`step_action_failure_message`]).
            actions::ActionOutcome::Failed(why) => {
                self.fail_step(index, now, step_action_failure_message(&why))
            }
            // The one call the step made did not hold: the API REFUSED it, or answered it with
            // a property outside the values the step accepts. Either way the step failed where
            // that call was being made and what failed is the verification of it
            // ([`StepFailure::verification`]).
            actions::ActionOutcome::Refused(detail)
            | actions::ActionOutcome::Verification(detail) => {
                self.fail_step_with(index, now, StepFailure::verification(detail))
            }
            // Answered above.
            actions::ActionOutcome::NotRun(_) => return,
        };
        self.carry_on(walked, now);
    }

    /// The step this execution is WAITING at, if any: the step a caller's signal is about.
    pub fn waiting_step(&self) -> Option<&StepExecutionRecord> {
        self.current
            .and_then(|index| self.steps.get(index))
            .filter(|_| self.status == STATUS_WAITING)
    }

    /// The caller's signal resumed the waiting step: it ENDED, and the walk carries on from
    /// it.
    ///
    /// What `aws:pause` and `aws:approve` wait for is exactly this, so the step the
    /// execution is parked at succeeds and the walk goes where its flow members say — which
    /// is how a paused automation reaches its own end rather than being moved there.
    pub fn resume_waiting_step(&mut self, now: SystemTime) {
        let Some(index) = self.current.filter(|_| self.status == STATUS_WAITING) else {
            return;
        };
        self.status = STATUS_IN_PROGRESS.to_string();
        // A step of an `Interactive` execution has not STARTED yet when the execution waits
        // at it: the signal releases it, and the walk runs it.
        if self.steps.get(index).is_some_and(|step| step.status == STATUS_PENDING) {
            if let Some(step) = self.steps.get_mut(index) {
                step.signalled = true;
            }
            self.walk(now);
            return;
        }
        let walked = self.succeed_step(index, now, None);
        self.carry_on(walked, now);
    }

    /// The caller's signal APPROVED the step this execution is waiting at: `true` once that
    /// step has the approvals it requires and the walk has carried on from it, `false` while
    /// the gate is still waiting for another principal to answer.
    ///
    /// "aws:approve … temporarily pauses an automation until designated principals either
    /// approve or reject the action", and how many of them have to approve is the step's own
    /// [`MIN_REQUIRED_APPROVALS_INPUT`] — so one principal's approval releases a gate that
    /// requires one and is recorded against a gate that requires more. A principal is counted
    /// ONCE however many times it signals, so a gate requiring two approvals is not released
    /// by one principal signalling twice. The decision is recorded as the step's own
    /// [`APPROVAL_STATUS_OUTPUT`] when it is reached, so a runbook branching on the outcome
    /// and an audit of what was decided read it off the step.
    pub fn approve_waiting_step(
        &mut self,
        principal: &str,
        comment: Option<&str>,
        now: SystemTime,
    ) -> bool {
        let Some(index) = self.current.filter(|_| self.status == STATUS_WAITING) else {
            return false;
        };
        let Some(step) = self.steps.get_mut(index) else {
            return false;
        };
        if step.approvals.iter().any(|held| held == principal) {
            // The principal has already answered this gate, so there is no second decision
            // of its to record and no approval of another principal's to stand in for.
            return false;
        }
        step.approvals.push(principal.to_string());
        step.record_decision(principal, APPROVAL_STATUS_APPROVED, comment);
        if step.approvals.len() < step.min_required_approvals() {
            return false;
        }
        step.outputs.insert(
            APPROVAL_STATUS_OUTPUT.to_string(),
            vec![APPROVAL_STATUS_APPROVED.to_string()],
        );
        self.resume_waiting_step(now);
        true
    }

    /// The caller's signal REJECTED the waiting step: the step failed with `why`, and the
    /// walk does what its `onFailure` says.
    ///
    /// A rejection is ONE principal's: an approval gate it answers is turned down however
    /// many approvals that gate required, so the decision is recorded as the step's own
    /// [`APPROVAL_STATUS_OUTPUT`] and [`APPROVER_DECISIONS_OUTPUT`] and the step fails —
    /// which is what fails the automation a critical gate belongs to.
    pub fn reject_waiting_step(
        &mut self,
        principal: &str,
        comment: Option<&str>,
        why: String,
        now: SystemTime,
    ) {
        let Some(index) = self.current.filter(|_| self.status == STATUS_WAITING) else {
            return;
        };
        if let Some(step) = self
            .steps
            .get_mut(index)
            .filter(|step| step.definition.action == ACTION_APPROVE)
        {
            step.record_decision(principal, APPROVAL_STATUS_REJECTED, comment);
            step.outputs.insert(
                APPROVAL_STATUS_OUTPUT.to_string(),
                vec![APPROVAL_STATUS_REJECTED.to_string()],
            );
        }
        self.status = STATUS_IN_PROGRESS.to_string();
        let walked = self.fail_step(index, now, why);
        self.carry_on(walked, now);
    }

    /// STOP the step `step_name` names, which stops the automation with it: `true` when
    /// that name is the step this execution STANDS at and that step has not ended.
    ///
    /// Stopping the step the automation stands at is stopping the automation — there is no
    /// later step to go to once the one it stands at has been cancelled. A step the walk has
    /// not reached is running nothing to stop, so its name names no step this signal applies
    /// to.
    pub fn stop_step(&mut self, step_name: &str, now: SystemTime) -> bool {
        let names_the_step_it_stands_at = self.current.is_some_and(|index| {
            self.steps.get(index).is_some_and(|step| {
                step.definition.name == step_name && !is_terminal(&step.status)
            })
        });
        if !names_the_step_it_stands_at {
            return false;
        }
        self.cancel_where_it_stands(now);
        true
    }

    /// STOP this execution — "Stop an Automation that is currently running" — as the
    /// `StopType` `stop_type` asks for, or why the stop does not apply to it.
    ///
    /// Either type ends the automation WHERE IT STANDS: the step it was standing at is ended
    /// with it, and no step after that one is ever entered, whatever the runbook's own flow
    /// members say. What the two differ in is the outcome the automation is left with —
    /// [`STOP_TYPE_CANCEL`], the type a request naming none is served, CANCELS it, and
    /// [`STOP_TYPE_COMPLETE`] COMPLETES it — and a completion is a request only an
    /// `Interactive` automation admits: such an automation is waiting for its caller to run
    /// each of its steps, so completing it is saying the rest will not be run, while an
    /// automation running itself has nothing for a caller to complete.
    ///
    /// A cancellation reaches the automation a start answered even inside the span this
    /// emulator picks it up over ([`Self::open_the_step_it_is_stopped_at`]), and an
    /// automation that has already ENDED is answered as the comment on that case says.
    ///
    /// RECORDED BEHAVIOUR for a CANCELLATION of an execution that has ended (corpus
    /// `simparity-behavioral-aws-v1`, units `ssm.cancelled-automation-never-runs-its-pending-step`
    /// and `ssm.stopped-automation-cancels-running-step-and-never-starts-the-next`): both
    /// checks send one — the first to an execution they had let run to `Success`, the second
    /// within 25 ms of its own first cancel — and neither treats it as a failure, so the
    /// refusal belongs to the other stop type rather than to a terminal status. The report
    /// that filed these units states the opposite, and this is the recording it is read
    /// against.
    pub fn stop(&mut self, stop_type: &str, now: SystemTime) -> Result<(), StopRefused> {
        // A CANCELLATION asks for an automation NOT TO RUN, and an automation that has
        // already ended is running nothing: the cancellation it asks for needs nothing done
        // to it, so the stop is answered with that success and moves nothing — an execution
        // that ended keeps the status and the end instant it ended with, however many
        // cancellations reach it afterwards. A COMPLETION is a different request: it asks for
        // an outcome of its OWN, which is the status update this operation refuses to make
        // for an automation that has already reached one.
        if self.ended() {
            return if stop_type == STOP_TYPE_COMPLETE {
                Err(StopRefused::Ended)
            } else {
                Ok(())
            };
        }
        if stop_type == STOP_TYPE_COMPLETE {
            if self.mode != EXECUTION_MODE_INTERACTIVE {
                return Err(StopRefused::NotInteractive);
            }
            self.end_where_it_stands(now, STATUS_SUCCESS);
            return Ok(());
        }
        self.open_the_step_it_is_stopped_at(now);
        self.cancel_where_it_stands(now);
        Ok(())
    }

    /// CANCEL this execution where it stands: the step it was standing at ends `Cancelled`,
    /// and the step that step's `onCancel` names is processed before the execution ends
    /// `Cancelled`.
    ///
    /// "Specify which step the automation processes immediately following a request to cancel
    /// the automation": a cancelled step whose declaration names such a handler does not end
    /// the automation — the handler step is entered and run, which is what lets a runbook
    /// release what the cancelled step held — and the automation reports
    /// [`STATUS_CANCELLING`] until the handler is finished with and [`STATUS_CANCELLED`]
    /// afterwards, whatever that handler itself came to. Nothing the cancelled step would
    /// otherwise have flowed to is entered either way: the only step a cancellation runs is
    /// the handler, and the steps the walk never reached keep their `Pending` status.
    ///
    /// A step that declares no handler, and one naming a step the runbook holds none of, end
    /// the execution where it stands ([`Self::end_where_it_stands`]).
    fn cancel_where_it_stands(&mut self, now: SystemTime) {
        let handler = self
            .current
            .and_then(|index| self.steps.get(index))
            .filter(|step| !is_terminal(&step.status))
            .and_then(|step| step.definition.on_cancel_step().map(str::to_string))
            .and_then(|named| self.step_named(&named));
        let Some(handler) = handler else {
            self.end_where_it_stands(now, STATUS_CANCELLED);
            return;
        };
        self.end_where_it_stands(now, STATUS_CANCELLING);
        // The automation has NOT ended: the handler is entered from where the cancelled step
        // stood, and the walk ends the execution once it is finished with it
        // ([`Self::walk`]).
        self.ended_at = None;
        self.cancelling = true;
        self.current = Some(handler);
        self.walk(now);
    }

    /// Open the step a stop is about to end ([`Self::open_step`]) when nothing has opened it
    /// yet, so the step the automation is stopped at reports the values that were resolved
    /// into it and the window it was stopped in.
    ///
    /// "Stop an Automation that is currently running": what a stop is of is a RUNNING
    /// automation, and the automation a start answered is running its first step from the
    /// instant the service picks it up ([`PICKUP_DELAY`] is this emulator's own span for
    /// that, not a wait the service makes a caller see) — so a stop that reaches the
    /// automation inside that span stops it at that first step rather than recording it
    /// stopped at a step nothing ever resolved. An `Interactive` automation is the one
    /// exception: its steps run when its caller starts them, so a step no caller started is
    /// a step that was never opened.
    ///
    /// Nothing of the step's action is RUN here, and nothing later is entered: the step is
    /// opened and ended in the same instant.
    fn open_the_step_it_is_stopped_at(&mut self, now: SystemTime) {
        if self.status != STATUS_PENDING
            || self.runnable_at.is_none()
            || self.mode == EXECUTION_MODE_INTERACTIVE
        {
            return;
        }
        self.status = STATUS_IN_PROGRESS.to_string();
        let standing = self.current.filter(|index| {
            self.steps
                .get(*index)
                .is_some_and(|step| step.status == STATUS_PENDING)
        });
        if let Some(index) = standing {
            // The walk this would have carried on with is not run: whatever resolving the
            // step's inputs came to, the step is ended with the automation below.
            let _ = self.open_step(index, now);
        }
    }

    /// End this execution where it stands at `status`: the step it was standing at is ended
    /// `Cancelled` with it, and nothing later is entered.
    ///
    /// The step the automation STANDS at is ended whether or not the walk had started it —
    /// nothing is going to run it to its own end once the automation has ended, which is
    /// what a cancelled step is — and it is ended as it stands: a step that had started
    /// keeps the instant it started at and the inputs that were resolved into it, and one
    /// that had not reports neither. The steps the walk never reached keep their `Pending`
    /// status: the automation ended before it came to them.
    fn end_where_it_stands(&mut self, now: SystemTime, status: &str) {
        let standing = self.current.filter(|index| {
            self.steps
                .get(*index)
                .is_some_and(|step| !is_terminal(&step.status))
        });
        if let Some(index) = standing {
            self.end_step(index, now, STATUS_CANCELLED);
            if let Some(step) = self.steps.get_mut(index) {
                // Nothing is left to run for a step that has been cancelled: the host run
                // it was parked for and the transition it was waiting on are given up with
                // it.
                step.host_action = None;
                step.instance_state = None;
            }
        }
        self.current = None;
        self.status = status.to_string();
        self.ended_at = Some(now);
    }

    /// Carry the walk on from what one step came to.
    fn carry_on(&mut self, walked: Walked, now: SystemTime) {
        match walked {
            Walked::Running | Walked::Pending => {}
            Walked::Waiting => self.status = STATUS_WAITING.to_string(),
            Walked::Moved(next) => {
                self.current = next;
                self.walk(now);
            }
        }
    }

    /// "The list of execution outputs as defined in the Automation runbook"
    /// (`AutomationExecution$Outputs`): each output the runbook declares at document level,
    /// under the `<step>.<output>` name it declares it by, carrying what that step's own
    /// outputs hold for it.
    ///
    /// An output whose step has not produced it — a step that has not run, or one whose
    /// action produced no such value — is reported for nothing, so what this answers is
    /// exactly what the steps have produced so far.
    pub fn projected_outputs(&self) -> BTreeMap<String, Vec<String>> {
        let mut projected: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for declared in &self.declared_outputs {
            let Some((step_name, output)) = declared.split_once('.') else {
                continue;
            };
            let Some(step) = self
                .steps
                .iter()
                .find(|step| step.definition.name == step_name)
            else {
                continue;
            };
            if let Some(values) = step.outputs.get(output) {
                projected.insert(declared.clone(), values.clone());
            }
        }
        projected
    }

    /// The values a step's `{{ … }}` references resolve to: this execution's parameters,
    /// and the system variables Automation defines for every execution.
    ///
    /// A parameter holding one value resolves to that value; one holding several resolves
    /// to them separated by commas, the way a `StringList` is written.
    fn variables(&self, now: SystemTime) -> BTreeMap<String, String> {
        let mut variables: BTreeMap<String, String> = self
            .resolved_parameters
            .iter()
            .map(|(name, values)| (name.clone(), values.join(",")))
            .collect();
        // A step's own outputs are what the rest of the runbook references as
        // `{{ <step>.<output> }}`: the values an earlier step produced resolve into a later
        // step's inputs exactly as the execution's parameters do, which is what makes one
        // step's answer the next step's input. A step that has produced nothing yet
        // resolves nothing, so a reference to it fails the step that carries it rather than
        // passing on an empty value.
        for step in &self.steps {
            for (output, values) in &step.outputs {
                variables.insert(
                    format!("{}.{output}", step.definition.name),
                    values.join(","),
                );
            }
        }
        for (name, value) in system_variables(&self.execution_id, &self.region, now) {
            variables.insert(name, value);
        }
        variables
    }

    /// The values a step input that NAMES one of them resolves to IN ITS OWN TYPE: this
    /// execution's parameters and the steps' outputs, each read as the type its own declaration
    /// states.
    ///
    /// A runbook declares a `Type` for every parameter and for every output a step produces
    /// (`String`, `Integer`, `Boolean`, `StringList`, `StringMap`, `MapList` —
    /// [`runbook::OUTPUT_TYPE_STRING`] and its siblings), and that type is what the value IS:
    /// an input of a step whose whole value is one reference to it is handed that value as that
    /// type, so an `Integer` output reaches the API the next step calls as a number and a
    /// `StringList` output as a list of its values. An input that merely mentions a reference
    /// inside a longer text is text, and so is a reference to anything this execution holds no
    /// declared type for — the system variables, a loop's iterator value and a parameter the
    /// runbook typed as a `String` are all text already ([`Self::variables`] resolves those).
    ///
    /// A value that is not of the type its declaration states is left as the text it is: a step
    /// reports what the action answered, so nothing here invents a number out of a value that is
    /// not one.
    fn typed_values(&self) -> BTreeMap<String, Value> {
        let mut typed: BTreeMap<String, Value> = BTreeMap::new();
        for (name, values) in &self.resolved_parameters {
            let declared = self.parameter_types.get(name).map(String::as_str);
            if let Some(held) = runbook::typed_value(declared, values) {
                typed.insert(name.clone(), held);
            }
        }
        for step in &self.steps {
            for (output, values) in &step.outputs {
                let declared = step
                    .definition
                    .outputs
                    .iter()
                    .find(|declared| &declared.name == output)
                    .map(|declared| declared.output_type.as_str());
                if let Some(held) = runbook::typed_value(declared, values) {
                    typed.insert(format!("{}.{output}", step.definition.name), held);
                }
            }
        }
        typed
    }

    /// The values a `{{ … }}` reference of the step at `index` resolves against: this
    /// execution's own ([`Self::variables`]), plus the value every loop that step runs
    /// INSIDE is on — bound under that loop step's own name
    /// ([`runbook::LOOP_ITERATOR_VALUE_VARIABLE`]).
    ///
    /// A step of a loop's body runs once per iteration and reads the item that iteration is
    /// for, so the binding belongs to the step being opened rather than to the execution: a
    /// step outside every loop resolves no such reference, and a step inside nested loops
    /// resolves one per enclosing loop, each under its own loop's name. The value is the one
    /// this iteration was materialised with ([`ParentStep::iterator_value`]), so it is the
    /// loop's own item and never a value recomputed here; a loop that iterates on a
    /// condition binds nothing, because such a loop is on no value.
    fn variables_at(&self, index: usize, now: SystemTime) -> BTreeMap<String, String> {
        let mut variables = self.variables(now);
        let mut enclosing = self.steps.get(index).and_then(|step| step.parent.clone());
        let mut depth = 0usize;
        while let Some(parent) = enclosing {
            depth += 1;
            if depth > MAX_LOOP_NESTING {
                break;
            }
            if let Some(value) = parent.iterator_value.clone() {
                // The INNERMOST loop that binds a name wins, which is the loop the step is
                // in: an outer loop of the same name cannot shadow it.
                variables
                    .entry(format!(
                        "{}.{}",
                        parent.step_name,
                        runbook::LOOP_ITERATOR_VALUE_VARIABLE
                    ))
                    .or_insert(value);
            }
            enclosing = self
                .steps
                .get(parent.step_index)
                .and_then(|step| step.parent.clone());
        }
        variables
    }

    /// The modelled `AutomationExecution` for this execution: every member either echoed
    /// from the start as it was received, resolved by the start, or written by the walk. A
    /// member nothing has produced is left unset rather than invented.
    ///
    /// The exception is the five members an automation ALWAYS carries — its `Parameters`,
    /// its `Outputs`, its `Targets`, its `ResolvedTargets` and its `StepExecutions` — which
    /// are on the wire for every execution a read reports, holding nothing for a start that
    /// supplied no parameter, a runbook that declares no output, a start that named no
    /// target and an execution that walks no step of its own, rather than being left out: a
    /// client that indexes any of them finds it on every read.
    ///
    /// The rate-control members are the exception the other way: they describe the fan-out and
    /// so belong to the parent alone ([`Self::reported_rate_control`]).
    pub fn to_automation_execution(&self, targets_summary: Option<TargetsSummary>) -> AutomationExecution {
        let running = self.running_step();
        let (target_parameter_name, max_concurrency, max_errors) = self.reported_rate_control();
        AutomationExecution {
            automation_execution_id: Some(self.execution_id.clone()),
            document_name: Some(self.document_name.clone()),
            document_version: Some(self.document_version.clone()),
            execution_start_time: Some(crate::state::wire_instant(self.started_at)),
            execution_end_time: self.ended_at.map(crate::state::wire_instant),
            automation_execution_status: Some(self.status.clone()),
            step_executions: Some(
                self.step_executions_in_order(false)
                    .into_iter()
                    .map(|step| self.step_execution_report(step))
                    .collect(),
            ),
            // Every step this execution holds is reported, so the list is never the
            // truncated one `DescribeAutomationStepExecutions` exists for.
            step_executions_truncated: false,
            parameters: Some(
                self.supplied_parameters
                    .iter()
                    .map(|(name, values)| (name.clone(), values.clone()))
                    .collect(),
            ),
            // "The list of execution outputs as defined in the Automation runbook": the
            // outputs the runbook declares, carrying what the steps that produced them
            // selected out of their own actions' answers.
            outputs: Some(self.projected_outputs().into_iter().collect()),
            failure_message: self.failure_message.clone(),
            warning_message: None,
            mode: Some(self.mode.clone()),
            parent_automation_execution_id: self.parent_execution_id.clone(),
            executed_by: Some(self.executed_by.clone()),
            current_step_name: running.map(|step| step.definition.name.clone()),
            current_action: running.map(|step| step.definition.action.clone()),
            target_parameter_name,
            targets: Some(self.targets.clone()),
            target_maps: (!self.target_maps.is_empty()).then(|| self.target_maps.clone()),
            resolved_targets: Some(ResolvedTargets {
                parameter_values: Some(self.resolved_target_values.clone()),
                truncated: false,
            }),
            max_concurrency,
            max_errors,
            target: self.target.clone(),
            target_locations: (!self.target_locations.is_empty())
                .then(|| self.target_locations.clone()),
            // "An aggregate of step execution statuses displayed … for a multi-Region and
            // multi-account Automation execution", which this execution is not.
            progress_counters: None,
            alarm_configuration: self.alarm_configuration.clone(),
            // "The CloudWatch alarm that was invoked by the automation": the alarms of that
            // configuration that STOPPED this execution ([`alarm_watch`]), and nothing for an
            // execution none stopped.
            triggered_alarms: self.reported_triggered_alarms(),
            target_locations_url: self.target_locations_url.clone(),
            // The Change Manager members: an automation started through this operation is
            // not a change request, so it carries no subtype, schedule, runbook list,
            // OpsItem, association or change request name.
            automation_subtype: None,
            scheduled_time: None,
            runbooks: None,
            ops_item_id: None,
            association_id: None,
            change_request_name: None,
            // "Variables defined for the automation": a runbook declares none through this
            // operation's members.
            variables: None,
            // "A summary of the child executions that a rate control execution started for
            // its targets. This field is returned only for rate control executions" — which
            // is what the caller resolved before this report was built
            // ([`ComAmazonawsSsmAmazonssmState::rate_control_targets_summary`]), because the
            // children's own records are what it counts.
            targets_summary,
        }
    }
}

/// What a rate-controlled parent's own record of ONE fan-out step reads as, read off the
/// child execution that step invoked
/// ([`ComAmazonawsSsmAmazonssmState::summarize_parent_steps`]).
#[derive(Debug)]
struct SummarizedStep {
    /// The child execution's own status, which is this step's: the step is the invocation
    /// of that child, so it is where the child is.
    status: String,
    /// When the service picked the child up, and `None` while the parent has not released
    /// it: nothing has started the invocation of a target that is still queued.
    started_at: Option<SystemTime>,
    /// When the child ended, and `None` while it has not.
    ended_at: Option<SystemTime>,
    /// Why the child ended as it did, for one that failed: "if a step failed, this message
    /// explains why the execution failed" (`StepExecution$FailureMessage`).
    failure_message: Option<String>,
}

/// How many of `total` a `MaxConcurrency` or `MaxErrors` value names: "You can specify
/// either an absolute number … or a percentage of the target set, for example 10%".
///
/// A percentage is taken of the target set and floored, and a value that names fewer than
/// nothing names nothing: `MaxErrors` of `0` means "stop after the first error result"
/// while `MaxConcurrency` is held to at least one target at a time by its own pattern. A
/// value that is neither — which the modelled patterns already refuse before a handler
/// sees it — names ONE target, the most conservative reading of both members, rather than
/// every target.
pub fn rate_count(value: &str, total: usize) -> usize {
    match value.strip_suffix('%') {
        Some(percentage) => percentage
            .parse::<usize>()
            .map_or(1, |percentage| total.saturating_mul(percentage) / 100),
        None => value.parse::<usize>().unwrap_or(1),
    }
}

/// What an idempotency token was used WITH: the members of the start that have to match
/// for a retry carrying the same `ClientToken` to be a retry of the SAME call.
///
/// "Error returned when an idempotent operation is retried and the parameters don't match
/// the original call to the API with the same idempotency token"
/// (`IdempotentParameterMismatch`), so these are what the caller asked for — the runbook,
/// the version, the parameters, the mode, the targets and the rate — and nothing the
/// service resolved for it.
pub struct StartedWith<'a> {
    pub document_name: &'a str,
    pub document_version: &'a str,
    pub parameters: &'a ParameterMap,
    pub mode: &'a str,
    pub target_parameter_name: Option<&'a str>,
    pub targets: &'a [Target],
    pub target_maps: &'a [ParameterMap],
    pub target_locations: &'a [TargetLocation],
    pub max_concurrency: &'a str,
    pub max_errors: &'a str,
}

/// The fingerprint of what a start asked for ([`StartedWith`]), which is what a later
/// start carrying the same `ClientToken` is compared against.
///
/// The separators are the ASCII unit and record separators, which no modelled member of a
/// start can carry, so two different starts cannot render alike.
pub fn request_fingerprint(started_with: &StartedWith<'_>) -> String {
    use ::std::fmt::Write;

    let StartedWith {
        document_name,
        document_version,
        parameters,
        mode,
        target_parameter_name,
        targets,
        target_maps,
        target_locations,
        max_concurrency,
        max_errors,
    } = started_with;
    let mut rendered = String::new();
    let _ = write!(
        rendered,
        "{document_name}\u{1f}{document_version}\u{1f}{mode}\u{1f}{max_concurrency}\u{1f}\
         {max_errors}\u{1f}{}",
        target_parameter_name.unwrap_or_default()
    );
    // The parameters are rendered in KEY order, so two starts that supplied the same values
    // render alike whatever order each wrote them in: what the token identifies is what the
    // start asked for, and a map's entry order is not part of that.
    for (name, values) in parameters.iter().collect::<BTreeMap<&String, &Vec<String>>>() {
        let _ = write!(rendered, "\u{1f}{name}={}", values.join("\u{1e}"));
    }
    for target in *targets {
        let _ = write!(
            rendered,
            "\u{1f}{}={}",
            target.key.clone().unwrap_or_default(),
            target.values.clone().unwrap_or_default().join("\u{1e}")
        );
    }
    // A target map and a target location carry several members each, so each is rendered
    // member by member — a map in key order, so two starts that named the same mapping
    // render alike whatever order it arrived in.
    for map in *target_maps {
        for (key, values) in map.iter().collect::<BTreeMap<&String, &Vec<String>>>() {
            let _ = write!(rendered, "\u{1f}{key}={}", values.join("\u{1e}"));
        }
    }
    for location in *target_locations {
        let _ = write!(
            rendered,
            "\u{1f}{}\u{1e}{}\u{1e}{}\u{1e}{}\u{1e}{}",
            location.accounts.clone().unwrap_or_default().join("\u{1d}"),
            location.regions.clone().unwrap_or_default().join("\u{1d}"),
            location
                .target_location_max_concurrency
                .clone()
                .unwrap_or_default(),
            location
                .target_location_max_errors
                .clone()
                .unwrap_or_default(),
            location.execution_role_name.clone().unwrap_or_default()
        );
    }
    rendered
}

impl ComAmazonawsSsmAmazonssmState {
    /// The automation execution `execution_id` names in `region`, or `None` when that
    /// Region holds none.
    pub fn automation_execution(
        &self,
        region: &str,
        execution_id: &str,
    ) -> Option<&AutomationExecutionRecord> {
        self.automation_executions
            .get(&(region.to_string(), execution_id.to_string()))
    }

    /// The same execution, to write it — its tags, say.
    pub fn automation_execution_mut(
        &mut self,
        region: &str,
        execution_id: &str,
    ) -> Option<&mut AutomationExecutionRecord> {
        self.automation_executions
            .get_mut(&(region.to_string(), execution_id.to_string()))
    }

    /// The execution a `ClientToken` already started in `region`, or `None` when that
    /// token has started none: "User-provided idempotency token … is case insensitive …
    /// and can't be reused", so the token names at most one execution whatever case it is
    /// spelled in.
    pub fn automation_execution_with_token(
        &self,
        region: &str,
        client_token: &str,
    ) -> Option<&AutomationExecutionRecord> {
        self.automation_executions
            .iter()
            .filter(|((held, _), _)| held == region)
            .map(|(_, execution)| execution)
            .find(|execution| {
                execution
                    .client_token
                    .as_deref()
                    .is_some_and(|held| held.eq_ignore_ascii_case(client_token))
            })
    }

    /// How many automation executions `region` is running: what the concurrent-automation
    /// quota ([`MAX_CONCURRENT_EXECUTIONS`]) is measured against.
    pub fn running_automation_executions(&self, region: &str) -> usize {
        self.automation_executions
            .iter()
            .filter(|((held, _), _)| held == region)
            .filter(|(_, execution)| !execution.ended())
            .count()
    }

    /// Store `record` as `region`'s automation execution of that id.
    ///
    /// Past [`MAX_EXECUTIONS_RETAINED`] the oldest execution is forgotten, so this store
    /// holds a bounded number of records however many starts arrive.
    pub fn insert_automation_execution(&mut self, record: AutomationExecutionRecord) {
        let key = (record.region.clone(), record.execution_id.clone());
        self.automation_executions.insert(key, record);
        while self.automation_executions.len() > MAX_EXECUTIONS_RETAINED {
            let Some(oldest) = self
                .automation_executions
                .iter()
                .min_by_key(|(_, execution)| execution.started_at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.automation_executions.remove(&oldest);
        }
    }

    /// Mint the id of an automation execution, or of one of its step executions.
    ///
    /// "The unique ID of a newly scheduled automation execution"
    /// (`StartAutomationExecutionResult$AutomationExecutionId`), modelled exactly 36
    /// characters long — the hyphenated UUID form, minted through
    /// [`super::minted_uuid`] from this store's own creation instant and its mint counter,
    /// so no two executions of one run collide and the value is not a count a caller can
    /// read off the wire.
    pub fn mint_automation_id(&mut self) -> String {
        self.minted_automation_ids += 1;
        let since_epoch = self
            .created_at
            .duration_since(::std::time::UNIX_EPOCH)
            .unwrap_or_default();
        super::minted_uuid(
            super::ID_KIND_AUTOMATION_EXECUTION,
            since_epoch.as_nanos(),
            self.minted_automation_ids,
        )
    }

    /// Materialise everything the clock owes every automation execution at `now`: each
    /// execution's own walk, and then the rate control a parent exercises over its
    /// children.
    pub fn advance_automations(&mut self, now: SystemTime) {
        for execution in self.automation_executions.values_mut() {
            execution.materialize_due(now);
        }
        let parents: Vec<(String, String)> = self
            .automation_executions
            .iter()
            .filter(|(_, execution)| !execution.children.is_empty() && !execution.ended())
            .map(|(key, _)| key.clone())
            .collect();
        for key in parents {
            self.advance_rate_control(&key, now);
        }
    }

    /// The summary of the child executions a rate control execution started for its
    /// targets, or `None` for an execution that is not one: "this field is returned only for
    /// rate control executions" (`AutomationExecution$TargetsSummary`).
    ///
    /// A rate control execution is the one a start said WHICH resources to run the runbook for:
    /// it fans the runbook out over the units its `Targets` or its `TargetMaps` name, running a
    /// child execution per unit rather than steps of its own
    /// ([`AutomationExecutionRecord::child`]). So it is the execution that named them that
    /// carries the summary — including one whose targets resolved to no value at all, which
    /// started no child and counts none — while a child of one, and an execution that was never
    /// rate-controlled, carry none.
    ///
    /// Each count is read off the children's own records: a child is STARTED once the parent's
    /// `MaxConcurrency` has released it, COMPLETED once it has ended whether it succeeded or
    /// failed, and FAILED when it ended at any status but success — "failed, timed out, or
    /// were canceled".
    pub fn rate_control_targets_summary(
        &self,
        execution: &AutomationExecutionRecord,
    ) -> Option<TargetsSummary> {
        if execution.is_rate_control_child()
            || (execution.targets.is_empty() && execution.target_maps.is_empty())
        {
            return None;
        }
        let children: Vec<&AutomationExecutionRecord> = execution
            .children
            .iter()
            .filter_map(|child_id| self.automation_execution(&execution.region, child_id))
            .collect();
        let counted = |held: usize| i32::try_from(held).unwrap_or(i32::MAX);
        Some(TargetsSummary {
            // "The total number of targets in the rate control execution": one child per
            // target it resolved.
            total_count: counted(execution.children.len()),
            started_count: counted(
                children
                    .iter()
                    .filter(|child| child.runnable_at.is_some())
                    .count(),
            ),
            completed_count: counted(children.iter().filter(|child| child.ended()).count()),
            successful_count: counted(
                children
                    .iter()
                    .filter(|child| child.ended() && child.status == STATUS_SUCCESS)
                    .count(),
            ),
            failed_count: counted(
                children
                    .iter()
                    .filter(|child| child.ended() && child.status != STATUS_SUCCESS)
                    .count(),
            ),
        })
    }

    /// Carry where each child of one rate-controlled execution stands up to the parent's OWN
    /// step executions.
    ///
    /// A rate-controlled parent walks nothing itself — the runbook is walked once per target,
    /// by the children — and its own step executions are the FAN-OUT, one invocation per
    /// target ([`StepExecutionRecord::fan_out`]), so each of its step records reports where
    /// the child that invocation started stands: the step is at the child's own status, it
    /// started when the service picked that child up, it ended when the child ended, and it
    /// carries the message the child failed with.
    ///
    /// Each step is matched to its child by POSITION: the start creates one step and one
    /// child per unit it fanned the runbook out over, in the one order
    /// ([`fan_out_units`]), so the two cannot drift apart however a unit is named.
    ///
    /// Materialised rather than projected, so the step report
    /// (`DescribeAutomationStepExecutions`) and the execution read agree about one step, and
    /// owed by the CLOCK: it is the same transition of the same children that the release
    /// above is owed for.
    fn summarize_parent_steps(&mut self, key: &(String, String)) {
        let Some(parent) = self.automation_executions.get(key) else {
            return;
        };
        if parent.children.is_empty() {
            return;
        }
        let region = parent.region.clone();
        let children = parent.children.clone();
        let summarized: Vec<Option<SummarizedStep>> = children
            .iter()
            .map(|child_id| {
                let child = self.automation_execution(&region, child_id)?;
                Some(SummarizedStep {
                    status: child.status.clone(),
                    // The invocation of a unit is under way from the instant the
                    // service picked its child up, which is the instant the child left
                    // `Pending`; a unit the parent has not released yet has nothing
                    // started for it.
                    started_at: (child.status != STATUS_PENDING)
                        .then_some(child.runnable_at)
                        .flatten(),
                    ended_at: child.ended_at,
                    failure_message: child.failure_message.clone(),
                })
            })
            .collect();
        let Some(parent) = self.automation_executions.get_mut(key) else {
            return;
        };
        for (step, summary) in parent.steps.iter_mut().zip(summarized) {
            let Some(summary) = summary else {
                continue;
            };
            step.status = summary.status.clone();
            step.started_at = summary.started_at;
            step.ended_at = summary.ended_at;
            step.failure_message = summary.failure_message.clone();
        }
    }

    /// Release the children of one rate-controlled execution that its `MaxConcurrency`
    /// allows to start, cancel the rest once `MaxErrors` has been reached, and carry the
    /// children's outcome up to the parent.
    ///
    /// A child that has ENDED frees its slot at the instant it ended, so the release of the next
    /// one was owed from there: the release runs again while another child can be let go, which
    /// is what carries a whole queue of targets under a `MaxConcurrency` of one in the pass that
    /// finds the first of them finished, rather than one target per call.
    fn advance_rate_control(&mut self, key: &(String, String), now: SystemTime) {
        let Some(parent) = self.automation_executions.get(key) else {
            return;
        };
        if parent.status == STATUS_PENDING {
            return;
        }
        let region = parent.region.clone();
        let children = parent.children.clone();
        let concurrency = rate_count(&parent.max_concurrency, children.len()).max(1);
        // "If you specify 3, for example, the system stops running the automation when the
        // fourth error is received", so the release stops once MORE than that many
        // children have failed.
        let errors_allowed = rate_count(&parent.max_errors, children.len());

        // Bounded by the children themselves: each pass either lets at least one of them go or
        // ends the loop, so a parent is never walked more times than it has targets.
        for _ in 0..=children.len() {
            let mut failed = 0usize;
            let mut in_flight = 0usize;
            let mut queued: Vec<String> = Vec::new();
            for child_id in &children {
                let Some(child) = self.automation_execution(&region, child_id) else {
                    continue;
                };
                if child.ended() {
                    if child.status != STATUS_SUCCESS {
                        failed += 1;
                    }
                } else if child.runnable_at.is_none() {
                    queued.push(child_id.clone());
                } else {
                    in_flight += 1;
                }
            }
            let mut releasable = concurrency.saturating_sub(in_flight);
            let mut let_go = false;
            // "the system stops running the automation on additional targets": once MORE than
            // `MaxErrors` children have failed, the targets that have not started are stopped
            // rather than left waiting; while that threshold is not reached, a target waits
            // its turn under `MaxConcurrency`.
            for child_id in queued {
                let stopped = failed > errors_allowed;
                if !stopped && releasable == 0 {
                    continue;
                }
                let Some(child) = self.automation_execution_mut(&region, &child_id) else {
                    continue;
                };
                let_go = true;
                if stopped {
                    child.status = STATUS_CANCELLED.to_string();
                    child.ended_at = Some(now);
                    continue;
                }
                // Released now, and walked now: the release is a transition the clock already
                // owed, so it does not wait for another call.
                child.runnable_at = Some(now);
                child.materialize_due(now);
                releasable -= 1;
                if child.ended() && child.status != STATUS_SUCCESS {
                    failed += 1;
                }
            }
            if !let_go {
                break;
            }
        }

        let outstanding = children
            .iter()
            .filter_map(|child_id| self.automation_execution(&region, child_id))
            .filter(|child| !child.ended())
            .count();
        let failed = children
            .iter()
            .filter_map(|child_id| self.automation_execution(&region, child_id))
            .filter(|child| child.ended() && child.status != STATUS_SUCCESS)
            .count();
        // A parent is over once the last of its children is, so the instant it ended at is the
        // latest of theirs: a child walked to an instant this service's own clock carried it to
        // ([`AutomationExecutionRecord::materialize_due`]) ended THERE, and a parent reported as
        // having ended before a child it was waiting for would contradict it.
        let last_child_ended = children
            .iter()
            .filter_map(|child_id| self.automation_execution(&region, child_id))
            .filter_map(|child| child.ended_at)
            .max();
        // What the children have done with each step of the runbook is what the parent's
        // own step executions report, whether or not every child has ended yet.
        self.summarize_parent_steps(key);
        if outstanding > 0 {
            return;
        }
        let Some(parent) = self.automation_executions.get_mut(key) else {
            return;
        };
        // Every target's execution has ended, so the parent's own status is their
        // aggregate. The children carry their own failure messages; the parent reports the
        // status they add up to.
        parent.status = if failed > 0 {
            STATUS_FAILED.to_string()
        } else {
            STATUS_SUCCESS.to_string()
        };
        parent.ended_at = Some(last_child_ended.unwrap_or(now).max(now));
    }

    /// TAKE one host run `region`'s automation executions are parked for, so the caller
    /// runs it ([`AutomationExecutionRecord::claim_host_action`]).
    ///
    /// `about` narrows the search to ONE execution and the children a rate-controlled one
    /// runs — whose outcome is that parent's own status, so they are part of what a read of
    /// it is about; `None` searches every execution of the Region.
    ///
    /// `already_parked` names the (execution, step index) pairs the CALLER has already found
    /// parked in this pass: a step nothing could be established about stays owed its run, and
    /// taking it again inside the same pass would spend that pass on the one step that cannot
    /// advance while every other execution of the Region stood still. They are skipped here,
    /// so one execution waiting on a resource that never reaches its desired value never
    /// withholds another execution's run.
    ///
    /// For the same reason the steps are taken LEAST RECENTLY RUN first
    /// ([`HostAction::ran_at`]): a step nothing has run yet goes ahead of one a pass already
    /// ran and left parked, so what a pass may perform ([`actions::MAX_ACTIONS_PER_CALL`]) is
    /// spread over the executions owed a run rather than spent again and again on whichever
    /// ones the Region holds first — which is what a Region holding MORE parked steps than one
    /// pass may run needs, where skipping inside the pass alone would still leave the same
    /// first steps claimed by every pass.
    ///
    /// `performable` narrows it to the steps whose ACTION the caller performs at all — a call
    /// that reports an execution performs the runs that answer inside one call's own ceiling
    /// ([`actions::REPORT_PERFORMED_ACTIONS`]) and leaves the rest to the clock, which passes
    /// `None` and takes every parked step.
    ///
    /// `None` when no execution in that scope is parked for a run another caller is not
    /// already performing, and none it is not owed again, which is what ends
    /// [`actions::advance_automation_actions`]'s loop.
    pub fn claim_automation_action(
        &mut self,
        region: &str,
        about: Option<&str>,
        now: SystemTime,
        already_parked: &[(String, usize)],
        performable: Option<&[&str]>,
    ) -> Option<actions::ClaimedAction> {
        let mut candidates: Vec<(Option<SystemTime>, (String, String))> = self
            .automation_executions
            .iter()
            .filter(|((held, _), execution)| {
                held == region
                    && execution.host_action_step().is_some()
                    && !already_parked.iter().any(|(execution_id, step_index)| {
                        *execution_id == execution.execution_id
                            && execution.current == Some(*step_index)
                    })
                    && about.is_none_or(|about| {
                        execution.execution_id == about
                            || execution.parent_execution_id.as_deref() == Some(about)
                    })
            })
            .filter_map(|((held, name), execution)| {
                let step = execution.host_action_step()?;
                if performable
                    .is_some_and(|actions| !actions.contains(&step.definition.action.as_str()))
                {
                    return None;
                }
                let parked = step.host_action.as_ref()?;
                Some((parked.ran_at, (held.clone(), name.clone())))
            })
            .collect();
        // Taken one at a time rather than in a sorted run, so a step another caller is already
        // running is passed over and the next one by the same reading is taken: the step run
        // longest ago, and one nothing has run at all ahead of every step that has been
        // (`None` is before every `Some`).
        while !candidates.is_empty() {
            let at = candidates
                .iter()
                .enumerate()
                .min_by_key(|(_, (ran_at, _))| *ran_at)
                .map(|(at, _)| at)?;
            let (_, key) = candidates.swap_remove(at);
            let claimed = self
                .automation_executions
                .get_mut(&key)
                .and_then(|execution| execution.claim_host_action(now));
            if claimed.is_some() {
                return claimed;
            }
        }
        None
    }

    /// Record what a host run of one execution's step came to, and carry that execution's
    /// walk on from there ([`AutomationExecutionRecord::record_host_action`]).
    ///
    /// The rate control a parent exercises is run after it, because a child that has just
    /// ended is what releases the next one.
    pub fn record_automation_action(
        &mut self,
        claimed: &actions::ClaimedAction,
        outcome: actions::ActionOutcome,
        now: SystemTime,
    ) {
        if let Some(execution) =
            self.automation_execution_mut(&claimed.region, &claimed.execution_id)
        {
            execution.record_host_action(claimed.step_index, outcome, now);
        }
        self.advance_automations(now);
    }

    /// The values a rate-controlled start's targets resolve to, or `Err(key)` when the
    /// target's key is not one an automation targets by.
    ///
    /// A target either NAMES the resources it targets or DESCRIBES them, and that is what
    /// decides where its values come from.
    ///
    /// A key that NAMES them — [`TARGET_KEY_PARAMETER_VALUES`], the two node-id spellings, the
    /// EC2 spelling and the cloud-connector ones ([`names_its_target_values`]) — carries the
    /// values themselves, so they resolve to exactly what the start named, whatever this Region
    /// happens to hold.
    ///
    /// A key that DESCRIBES them — a tag, a resource group, or any key carrying the wildcard —
    /// is a CRITERION over the account's resources:
    ///
    /// * the managed nodes it describes, through the one node matcher this service has
    ///   ([`super::commands::nodes_matching_target`]), which is what the node-id and
    ///   resource-group forms select by — asked under the spelling that matcher knows, so the
    ///   lowercase node-id key describes the same nodes as the capitalised one;
    /// * and, for a TAG criterion, every other resource of the Region carrying that tag
    ///   ([`ComAmazonawsSsmAmazonssmState::resources_carrying_tag`]) — an automation acts on a
    ///   resource through that resource's own service rather than through a node's agent, so
    ///   "a key-value mapping to target resources" (`StartAutomationExecutionRequest$Targets`)
    ///   resolves to whatever RESOURCES the tag names, each by the id it is addressed by, and
    ///   the target parameter is bound to them one at a time.
    ///
    /// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, check
    /// `ssm.tag-target-on-parameter-typed-runbook-rejected-as-invalid-target`): a tag target of
    /// a runbook that declares no target type resolves to the Parameter Store parameters
    /// carrying that tag, each as its own name, and the start runs one child execution per
    /// parameter.
    ///
    /// A criterion that describes no resource at all resolves to nothing, which is a start that
    /// fans out over nothing rather than a refusal. A key outside the vocabulary an automation
    /// draws its target keys from ([`is_automation_target_key`]) resolves nothing at all: it is
    /// the key itself that is refused ([`UNRESOLVABLE_TARGET_KEY_MESSAGE`]).
    pub fn automation_target_values(
        &self,
        region: &str,
        target: &Target,
    ) -> Result<Vec<String>, String> {
        let key = target.key.as_deref().unwrap_or_default();
        if !is_automation_target_key(key) {
            return Err(key.to_string());
        }
        let values = target.values.clone().unwrap_or_default();
        if names_its_target_values(target) {
            return Ok(values);
        }
        // The node matcher knows the Run Command vocabulary, so a criterion is asked of it
        // under the spelling it knows ([`canonical_target_key`]); a key it knows nothing of —
        // a cloud connector carrying the wildcard — describes no managed node, which is an
        // empty resolution rather than a refusal, the key itself having been admitted above.
        let criterion = Target {
            key: Some(canonical_target_key(key).to_string()),
            values: target.values.clone(),
        };
        let mut resolved: Vec<String> = Vec::new();
        for id in
            super::commands::nodes_matching_target(self, region, &criterion).unwrap_or_default()
        {
            if !resolved.iter().any(|held| held == id) {
                resolved.push(id.to_string());
            }
        }
        if let Some(key) = target.key.as_deref().filter(|key| describes_resources_by_tag(key)) {
            let values = target.values.clone().unwrap_or_default();
            for id in self.resources_carrying_tag(region, key, &values) {
                if !resolved.iter().any(|held| held == &id) {
                    resolved.push(id);
                }
            }
        }
        Ok(resolved)
    }

    /// `values` with every Parameter Store reference in them resolved to the value this
    /// Region's Parameter Store holds ([`PARAMETER_STORE_REFERENCE_PREFIX`]).
    ///
    /// "To reference a parameter you created in Parameter Store, you can reference the
    /// parameter using `{{ssm:parameter-name}}`": such a reference is resolved by Systems
    /// Manager BEFORE the document runs, so what a step is handed is the parameter's value
    /// and not the reference — which is why it is resolved here, when the execution's
    /// parameters are being worked out, rather than by the walk.
    ///
    /// Only a reference this store can answer is resolved: a name no parameter of the Region
    /// carries, and a `SecureString` — which that form does not read, the secure form being
    /// its own — are left standing exactly as the runbook wrote them, so nothing is
    /// substituted for a value this store does not hold. Every other `{{ … }}` reference is
    /// left standing too: they are the execution's own, resolved by the walk against the
    /// values the execution holds.
    pub fn resolve_parameter_store_references(
        &self,
        region: &str,
        values: BTreeMap<String, Vec<String>>,
    ) -> BTreeMap<String, Vec<String>> {
        let held = |name: &str| -> Option<String> {
            let parameter = name.strip_prefix(PARAMETER_STORE_REFERENCE_PREFIX)?;
            let version = self.parameter(region, parameter)?.latest()?;
            (version.type_ != super::TYPE_SECURE_STRING).then(|| version.value.clone())
        };
        let mut budget = runbook::MAX_RESOLVED_INPUT_BYTES;
        values
            .into_iter()
            .map(|(name, values)| {
                let resolved = values
                    .into_iter()
                    .map(|value| {
                        super::document_references::resolved_leaving_unheld(
                            &value,
                            &held,
                            &mut budget,
                        )
                        .unwrap_or(value)
                    })
                    .collect();
                (name, resolved)
            })
            .collect()
    }
}

/// How an Automation start words the refusal of parameters that are not the ones the
/// runbook declares, or `None` when they are.
///
/// The reading is the one every document-running operation applies
/// ([`super::commands::parameter_mismatch`]); what belongs to the Automation plane is the ORDER
/// two of those faults are stated in — a required parameter left without a value is stated
/// ahead of an input the runbook declares no parameter of — and the WORDING of three of them:
/// an execution input the runbook declares no parameter
/// of, stated as the set of such inputs ([`undefined_execution_inputs_message`]), a value
/// outside a parameter's own `allowedValues`, which states the parameter, the value that was
/// refused and the values the runbook enumerates ([`parameter_not_allowed_message`]), and a
/// value outside its `allowedPattern`, which states the parameter, the value and the pattern
/// it had to match ([`parameter_not_matching_message`]) — so a caller sees WHICH value was
/// refused and WHAT it had to be. A value outside one of the BANDS the declaration states is
/// worded the same way, naming the bound that was broken and what was supplied against it
/// ([`parameter_character_bound_message`], [`parameter_item_bound_message`]). Every other
/// mismatch is worded the one way this service words it.
pub fn parameter_rejection(
    document_name: &str,
    document: &super::ParsedDocumentContent,
    supplied: &BTreeMap<String, Vec<String>>,
) -> Option<String> {
    // A required parameter the start left WITHOUT A VALUE is stated first, ahead of an input
    // the runbook declares no parameter of: the omission is about the runbook's own
    // declaration — the execution could not be assembled at all without that value — while an
    // undefined input is about a name the caller added, so a start that does both is told what
    // its execution is MISSING.
    //
    // RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
    // `ssm-rate-control-start-parameter-refusals` step `task#3`): a
    // `StartAutomationExecution` whose user inputs both omit a parameter its runbook requires
    // and name one the runbook declares none of is refused
    // `InvalidAutomationExecutionParametersException` naming the omitted parameter
    // (`super::commands::parameter_mismatch_message`), not the input it added.
    if let Some(missing) = super::commands::missing_required_parameter(document, supplied) {
        return Some(super::commands::parameter_mismatch_message(
            document_name,
            &super::commands::ParameterMismatch::Missing(missing),
        ));
    }
    // Every input the runbook does not declare is stated TOGETHER, in the one sentence this
    // plane words for them ([`undefined_execution_inputs_message`]), because that sentence
    // names a SET: a start naming two such inputs is one refusal listing both.
    let undefined = undefined_execution_inputs(document, supplied);
    if !undefined.is_empty() {
        return Some(undefined_execution_inputs_message(&undefined));
    }
    let mismatch = super::commands::parameter_mismatch(document, supplied)?;
    Some(match &mismatch {
        super::commands::ParameterMismatch::Undeclared(name) => {
            undefined_execution_inputs_message(&[(*name).to_string()])
        }
        super::commands::ParameterMismatch::NotAllowed {
            name,
            value,
            allowed,
        } => parameter_not_allowed_message(name, value, allowed),
        super::commands::ParameterMismatch::NotMatchingPattern {
            name,
            value,
            pattern,
        } => parameter_not_matching_message(name, value, pattern),
        super::commands::ParameterMismatch::NotOfType {
            name,
            declared_type,
            ..
        } => parameter_type_message(name, declared_type),
        super::commands::ParameterMismatch::CharacterBound {
            name,
            bound,
            limit,
            supplied,
        } => parameter_character_bound_message(name, *bound, *limit, *supplied),
        super::commands::ParameterMismatch::ItemBound {
            name,
            bound,
            limit,
            supplied,
        } => parameter_item_bound_message(name, *bound, *limit, *supplied),
        held => super::commands::parameter_mismatch_message(document_name, held),
    })
}

/// The execution inputs a start named that `document` declares no parameter of, in the order
/// the request's own inputs are read in.
///
/// An execution input is a parameter of the runbook — "a key-value map of execution
/// parameters, which match the declared parameters in the Automation runbook" — so a name the
/// runbook does not declare is an input the runbook defines nothing for, whichever member of
/// the start named it ([`named_parameters`] collects all three).
fn undefined_execution_inputs(
    document: &super::ParsedDocumentContent,
    supplied: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    supplied
        .keys()
        .filter(|name| !declares_parameter(&document.parameters, name))
        .cloned()
        .collect()
}

/// Whether `declared` holds a parameter of the name `name`, which is how an execution input
/// is matched to the runbook's own declaration.
fn declares_parameter(declared: &[crate::ops::types::DocumentParameter], name: &str) -> bool {
    declared
        .iter()
        .any(|parameter| parameter.name.as_deref() == Some(name))
}

/// How the Automation plane states that a start named execution inputs the runbook declares
/// no parameter of: `Undefined execution inputs: [<the names>].`
///
/// Fixed text — `Undefined execution inputs: [` and `].` — around the names the REQUEST
/// supplied, listed as this plane lists a set of inputs. Nothing of the runbook is in it: the
/// sentence is about the inputs the caller named, so it names neither the document nor what
/// the document does declare.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, check
/// `ssm.rate-control-target-parameter-the-runbook-lacks-rejected`): a rate-controlled
/// `StartAutomationExecution` whose `TargetParameterName` names a parameter the runbook does
/// not declare is refused `InvalidAutomationExecutionParametersException` with this sentence
/// and the undeclared name between the brackets.
pub fn undefined_execution_inputs_message(names: &[String]) -> String {
    format!(
        "Undefined execution inputs: [{}].",
        names.join(UNDEFINED_INPUT_SEPARATOR)
    )
}

/// How the sentence above separates two names of one set.
const UNDEFINED_INPUT_SEPARATOR: &str = ", ";

/// How the Automation plane states that a value supplied for a parameter is not of the type
/// the runbook declares for it.
///
/// The parameter's name and the type it declares are the variable parts, the first from the
/// request and the second from the runbook; the rest is fixed text, two sentences each ended
/// by its own full stop.
pub fn parameter_type_message(name: &str, declared_type: &str) -> String {
    format!("Parameter type error. The value supplied for {name} is not a valid {declared_type}.")
}

/// How the Automation plane states that a value is outside the `allowedValues` the runbook
/// enumerates for that parameter.
///
/// The parameter's name, the value the start supplied and the values the document admits are
/// the variable parts — the first two from the request, the third from the runbook — and the
/// rest is fixed text: the quoted name, the quoted value and the enumeration in brackets,
/// separated by commas, ended by a full stop.
pub fn parameter_not_allowed_message(name: &str, value: &str, allowed: &[String]) -> String {
    format!(
        "Parameter \"{name}\" has value \"{value}\" not found in [{}].",
        allowed.join(", ")
    )
}

/// How the Automation plane states that a value does not match the `allowedPattern` the
/// runbook declares for that parameter.
///
/// The parameter's name, the value the start supplied and the pattern the runbook declares
/// are the variable parts — the first two from the request, the third from the runbook — and
/// the rest is fixed text: the quoted name, the quoted value and the quoted pattern, ended by
/// a full stop. The sibling of [`parameter_not_allowed_message`], which states the same
/// refusal for the enumeration a parameter declares instead.
pub fn parameter_not_matching_message(name: &str, value: &str, pattern: &str) -> String {
    format!("Parameter \"{name}\" has value \"{value}\" not matching \"{pattern}\".")
}

/// How the Automation plane states that a value is longer or shorter than the characters the
/// runbook's own declaration of that parameter admits.
///
/// The parameter's name, which bound was broken, that bound and the length supplied are the
/// variable parts — the name from the request's own inputs, the bound from the document's
/// `minChars`/`maxChars` and the length from the value the start supplied — and the rest is
/// fixed text: the quoted name, `values requires`, the requirement, the bound in characters and
/// the length that was supplied, ended by a full stop. The value itself is NOT in it: this
/// sentence states the requirement and the measurement, not the text that was measured.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, check
/// `ssm.automation-parameter-outside-its-character-bounds-rejected`): a start supplying a value
/// shorter than the `minChars` its runbook declares, and one longer than its `maxChars`, are
/// each refused `InvalidAutomationExecutionParametersException` with this sentence.
pub fn parameter_character_bound_message(
    name: &str,
    bound: super::commands::ParameterBound,
    limit: usize,
    supplied: usize,
) -> String {
    format!(
        "Parameter \"{name}\" values requires {} {limit} characters, got {supplied}.",
        bound.requirement()
    )
}

/// How it states that MORE or FEWER values were supplied for a parameter than the runbook's own
/// declaration of it admits.
///
/// The sibling of [`parameter_character_bound_message`], for the band a declaration states over
/// how many values there may be rather than over how long each is: the same quoted name and the
/// same requirement, with the bound in items and the number of values the start supplied, and
/// no `values` before the requirement — this sentence is about the list itself.
///
/// RECORDED BEHAVIOUR (same corpus, check
/// `ssm.automation-string-list-outside-its-item-bounds-rejected`): a start supplying fewer
/// values than the `minItems` its runbook declares, and more than its `maxItems`, are each
/// refused that same error with this sentence.
pub fn parameter_item_bound_message(
    name: &str,
    bound: super::commands::ParameterBound,
    limit: usize,
    supplied: usize,
) -> String {
    format!(
        "Parameter \"{name}\" requires {} {limit} items, got {supplied}.",
        bound.requirement()
    )
}

/// The prefix a reference to a Parameter Store parameter carries inside a document:
/// `{{ssm:<parameter name>}}` ("you can reference the parameter using
/// `{{ssm:parameter-name}}`").
pub const PARAMETER_STORE_REFERENCE_PREFIX: &str = "ssm:";

/// The parameter values an execution runs with: the ones the start supplied, plus the
/// default of every parameter the runbook declares that the start named no value for.
///
/// "A key-value map of execution parameters, which match the declared parameters in the
/// Automation runbook" is what the start supplies; a declared parameter the start left out
/// runs at the default the runbook declares for it, which is what makes that parameter
/// optional in the first place.
///
/// The one resolution of a document's declared defaults this crate has, so a runbook's
/// execution and a State Manager association's runtime configuration
/// ([`super::association_create`]) resolve a default alike — the supplied values read entry by
/// entry, so either map they are held in resolves the same way.
pub fn resolved_parameters<'a>(
    declared: &[crate::ops::types::DocumentParameter],
    supplied: impl IntoIterator<Item = (&'a String, &'a Vec<String>)>,
) -> BTreeMap<String, Vec<String>> {
    let mut resolved: BTreeMap<String, Vec<String>> = supplied
        .into_iter()
        .map(|(name, values)| (name.clone(), values.clone()))
        .collect();
    for parameter in declared {
        let (Some(name), Some(default)) = (parameter.name.as_deref(), &parameter.default_value)
        else {
            continue;
        };
        resolved
            .entry(name.to_string())
            .or_insert_with(|| default_values(parameter.r#type.as_deref(), default));
    }
    resolved
}

/// The VALUES a declared default states for a parameter of `declared_type`.
///
/// A parameter's values are a `ParameterValueList`, however many values its type takes: a
/// parameter of a type that takes ONE value (`String`, `Integer`, `Boolean`, `StringMap`) is
/// stated by the one value its default is, and a parameter of a LIST type
/// (`super::documents::LIST_PARAMETER_TYPES`: `StringList`, `MapList`) by each element of the
/// list its default is — the default of such a parameter is that list, so the values it states
/// are its elements and not the rendering of the whole list as one value.
///
/// The default reaches this as the single string `DocumentParameter$DefaultValue` reports it
/// ([`super::documents::default_value_string`]), which for a list or a mapping is its JSON
/// rendering; a list default is therefore read back from that rendering, and each element
/// stated as the value it is — a string as itself, anything else as its own JSON. A default
/// that is not the list its type declares states the one value it is, so nothing is invented
/// for a document whose default disagrees with its own type.
///
/// A parameter that declares NO type states the one value its default is, which is the other
/// reading of an undeclared type from the one the VALUES a call supplies are held to
/// (`super::documents::DeclaredParameterConstraints::takes_several_values` admits however many
/// a call sent): what a caller may send is unrestricted where the document restricted nothing,
/// while the default the DOCUMENT wrote is one value unless the document wrote a list type for
/// it — so nothing splits a default the document never said was a list.
fn default_values(declared_type: Option<&str>, default: &str) -> Vec<String> {
    let takes_several = declared_type
        .is_some_and(|declared| super::documents::LIST_PARAMETER_TYPES.contains(&declared));
    if !takes_several {
        return vec![default.to_string()];
    }
    let Ok(elements) = ::serde_json::from_str::<Vec<Value>>(default) else {
        return vec![default.to_string()];
    };
    elements
        .iter()
        .map(|element| {
            element
                .as_str()
                .map_or_else(|| element.to_string(), ToString::to_string)
        })
        .collect()
}

/// How an automation words the refusal of a target `Key` that is not one it resolves its
/// targets by: the vocabulary a target key is drawn from.
///
/// RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
/// `ssm-automation-rate-control-target-forms`): such a target is refused
/// `InvalidAutomationExecutionParametersException` with this sentence, which states the
/// vocabulary a key has to come from rather than the key the caller sent — FIXED text with no
/// variable part, reproduced from the recording, enumeration included: it names the keys an
/// automation resolves its targets by, which [`is_automation_target_key`] admits — in each of
/// the spellings this service's own target matcher takes for the same selection.
pub const UNRESOLVABLE_TARGET_KEY_MESSAGE: &str =
    "Target key can have only following values : ParameterValues, ResourceGroup or begin with \
     tag:, AWS::EC2::Instance, InstanceIds, instanceids, CloudConnector, AzureCloudConnector, \
     GcpCloudConnector";

/// Whether `key` is a `Key` an automation resolves its targets by: the vocabulary
/// [`UNRESOLVABLE_TARGET_KEY_MESSAGE`] states — the parameter-value form, a resource group,
/// any tag, the EC2 spelling, both spellings of the node-id form, and the three
/// cloud-connector ones — each in the spellings this service's target matcher takes for the
/// same selection: a tag by key alone ([`super::TAG_KEY_FILTER_KEY`]) and a resource group by
/// the Run Command spelling of it ([`super::commands::TARGET_KEY_RESOURCE_GROUP_NAME`]) select
/// what the enumerated spellings select. The Automation plane draws its target keys from this
/// set alone, which is narrower than the one a send targets nodes by
/// ([`super::commands::supported_target_keys`]).
#[must_use]
pub fn is_automation_target_key(key: &str) -> bool {
    [
        TARGET_KEY_PARAMETER_VALUES,
        super::commands::TARGET_KEY_RESOURCE_GROUP,
        super::commands::TARGET_KEY_RESOURCE_GROUP_NAME,
        super::commands::TARGET_KEY_EC2_INSTANCE,
        super::commands::TARGET_KEY_INSTANCE_IDS,
        TARGET_KEY_INSTANCE_IDS_LOWERCASE,
        super::TAG_KEY_FILTER_KEY,
        TARGET_KEY_CLOUD_CONNECTOR,
        TARGET_KEY_AZURE_CLOUD_CONNECTOR,
        TARGET_KEY_GCP_CLOUD_CONNECTOR,
    ]
    .contains(&key)
        || key
            .strip_prefix(super::TAG_FILTER_KEY_PREFIX)
            .is_some_and(|name| !name.is_empty())
}

/// The spelling of `key` the node matcher knows: both spellings of the node-id key are the ONE
/// key ([`TARGET_KEY_INSTANCE_IDS_LOWERCASE`]), so a criterion written either way describes the
/// same nodes. Every other key is its own spelling.
#[must_use]
pub fn canonical_target_key(key: &str) -> &str {
    if key == TARGET_KEY_INSTANCE_IDS_LOWERCASE {
        super::commands::TARGET_KEY_INSTANCE_IDS
    } else {
        key
    }
}

/// Whether one target NAMES the resources it targets, rather than DESCRIBING them.///
/// A target keyed by the parameter-value form, by a node id in either spelling, by the EC2
/// spelling or by a cloud connector names what it targets: its `Values` ARE the values, so
/// they are what the target resolves to. A tag and a resource group describe whatever matches
/// them, and so does any key carrying the wildcard ("`Key=InstanceIds,Values=*`", the `Target`
/// doc), which selects every resource the key can select rather than naming one — so those
/// resolve against what the Region holds.
#[must_use]
pub fn names_its_target_values(target: &Target) -> bool {
    let values = target.values.as_deref().unwrap_or_default();
    if values
        .iter()
        .any(|value| value == super::commands::TARGET_VALUE_ALL)
    {
        return false;
    }
    [
        TARGET_KEY_PARAMETER_VALUES,
        super::commands::TARGET_KEY_EC2_INSTANCE,
        super::commands::TARGET_KEY_INSTANCE_IDS,
        TARGET_KEY_INSTANCE_IDS_LOWERCASE,
        TARGET_KEY_CLOUD_CONNECTOR,
        TARGET_KEY_AZURE_CLOUD_CONNECTOR,
        TARGET_KEY_GCP_CLOUD_CONNECTOR,
    ]
    .contains(&target.key.as_deref().unwrap_or_default())
}

/// How an automation start words the refusal of a request that supplies BOTH `Targets` and
/// `TargetMaps`, which name the targets two ways at once.
///
/// A FIXED sentence with no variable parts: it names the two members and nothing the
/// caller sent, and it terminates with a period. Systems Manager words this one refusal
/// differently per input family — an association's create and update word it as
/// [`super::associations::TARGETS_AND_TARGET_MAPS`] — so the automation wording lives
/// here, where both operations that take automation execution inputs
/// (`StartAutomationExecution`, `StartExecutionPreview`) read it and so cannot word one
/// refusal two ways.
pub const TARGETS_AND_TARGET_MAPS_MESSAGE: &str =
    "Targets and TargetMaps cannot both be provided.";

/// How an automation start words the refusal of a start that names `Targets` without the
/// runbook parameter their values are bound to.
///
/// A FIXED sentence with no variable parts, reproduced character for character — the trailing
/// space included. It names the FEATURE the pair serves ("rate control") rather than the member
/// beside the missing one: `TargetParameterName` is "the name of the parameter used as the
/// target resource for the rate-controlled execution", so what a start naming targets without it
/// asked for is a rate-controlled execution the service cannot bind a target to.
///
/// RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
/// `ssm-rate-control-start-parameter-refusals` step `task#2`): a `StartAutomationExecution`
/// carrying targets and no target parameter is refused
/// `InvalidAutomationExecutionParametersException` with exactly this sentence.
///
/// Stated here, where both operations that take automation execution inputs
/// (`StartAutomationExecution`, `StartExecutionPreview`) read it, so neither can word one
/// refusal its own way.
pub const TARGET_PARAMETER_NAME_REQUIRED_MESSAGE: &str =
    "TargetParameterName must be specified for rate control. ";

/// How an automation start words the refusal of a target VALUE that could not be a value of
/// the key the target names: the key the request carried, which is the only variable part.
///
/// RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
/// `ssm-automation-rate-control-target-forms`): a target whose value is not a value its key
/// admits is refused `InvalidAutomationExecutionParametersException` with this sentence — a
/// refusal of the execution's PARAMETERS, taken before the targets are resolved against the
/// Region's resources, where a well-formed value that names nothing is the empty resolution
/// `InvalidTarget` reports.
#[must_use]
pub fn invalid_target_value_message(key: &str) -> String {
    format!("Invalid target value for key {key}")
}

/// The `TargetType` values a runbook may declare and still have a TAG target resolved for it:
/// the managed-node resource types, in the slash-prefixed spelling a document's target type is
/// declared in ("to run a document on EC2 instances, specify the following value:
/// `/AWS::EC2::Instance`", `CreateDocumentRequest$TargetType`), plus the `/` that says "the
/// document can run on all types of resources" (same doc).
///
/// A tag target is a CRITERION over the resources the runbook is typed for, and Systems Manager
/// resolves such a criterion through a resource-type filter built from that declared type: the
/// resources an automation runs for are managed nodes, which are the two types this service's
/// own resource reporting spells ([`super::execution_previews::TARGET_TYPE_EC2_INSTANCE`],
/// [`super::execution_previews::TARGET_TYPE_MANAGED_INSTANCE`]), so a runbook typed for any
/// other single resource type has a filter no such resolution supports
/// ([`unsupported_tag_target_type`]). A runbook that declares NO target type restricts the
/// resolution not at all, which is why it is held to what the criterion selected instead.
pub const TAG_RESOLVED_TARGET_TYPES: &[&str] = &[
    TARGET_TYPE_EVERY_RESOURCE,
    "/AWS::EC2::Instance",
    "/AWS::SSM::ManagedInstance",
];

/// The `TargetType` that declares a document runs on every kind of resource: "if you specify a
/// value of '/' the document can run on all types of resources"
/// (`CreateDocumentRequest$TargetType`).
pub const TARGET_TYPE_EVERY_RESOURCE: &str = "/";

/// How an automation start words the refusal of a tag target on a runbook typed for a resource
/// type no such resolution supports: the type the RUNBOOK declares, which is the only variable
/// part.
///
/// RECORDED BEHAVIOUR (corpus `simparity-behavioral-aws-v1`, check
/// `ssm.tag-target-on-parameter-typed-runbook-rejected-as-invalid-target`): a start whose tag
/// target is resolved for a runbook typed `/AWS::SSM::Parameter` is refused `InvalidTarget`
/// with this sentence, whose text up to the declared type is fixed — including the service the
/// filter was read as. The SAME tag target on a runbook that declares no target type is served
/// by that recording, which is what makes this a refusal of the declared TYPE rather than of
/// what the criterion selected.
#[must_use]
pub fn unsupported_target_type_message(declared: &str) -> String {
    format!("Unsupported service=/AWS in ResourceTypeFilter - {declared}")
}

/// The target type the runbook declares that a TAG target of this start cannot be resolved
/// over ([`TAG_RESOLVED_TARGET_TYPES`]), or `None` when every target the start names is one
/// this runbook's type admits.
///
/// A target that NAMES its resources — node ids, the values of the target parameter itself —
/// is resolved from the request rather than by describing the Region's resources, so no
/// resource-type filter is involved in it and the runbook's declared type restricts it not at
/// all; a target that DESCRIBES them by tag is the one resolved through that filter.
pub fn unsupported_tag_target_type<'a>(
    declared_target_type: Option<&'a str>,
    targets: &[Target],
) -> Option<&'a str> {
    let declared = declared_target_type.filter(|declared| !declared.is_empty())?;
    if TAG_RESOLVED_TARGET_TYPES.contains(&declared) {
        return None;
    }
    targets
        .iter()
        .any(|target| {
            target
                .key
                .as_deref()
                .is_some_and(describes_resources_by_tag)
        })
        .then_some(declared)
}

/// Whether a target `Key` describes its resources by TAG: the two tag forms a target is
/// written in ("Valid tag examples: `Key=tag-key,Values=Purpose`", `Key=tag:Purpose,
/// Values=Test`", the `Target` doc's own forms — [`super::TAG_KEY_FILTER_KEY`] and
/// [`super::TAG_FILTER_KEY_PREFIX`]).
fn describes_resources_by_tag(key: &str) -> bool {
    key == super::TAG_KEY_FILTER_KEY
        || key
            .strip_prefix(super::TAG_FILTER_KEY_PREFIX)
            .is_some_and(|name| !name.is_empty())
}

/// The `Key` of a target that NAMES managed nodes this Region holds none of, or `None` when
/// every node it names is one the Region holds.
///
/// A target keyed by node id NAMES the nodes themselves ([`node_ids_an_automation_target_names`])
/// rather than describing them, so each of its values has to be a managed node of this Region:
/// an id the Region holds no node for names no resource the automation could be run for, which
/// is a value its key does not admit rather than a criterion that selected nothing. A target
/// that DESCRIBES nodes — a tag, a resource group, the wildcard — is held to no such rule:
/// criteria that match nothing select nothing, which is what the targets RESOLVING to nothing
/// reports.
pub fn unheld_named_node_key<'a>(
    store: &super::ComAmazonawsSsmAmazonssmState,
    region: &str,
    target: &'a Target,
) -> Option<&'a str> {
    node_ids_an_automation_target_names(target)
        .iter()
        .any(|id| store.managed_node(region, id).is_none())
        .then(|| target.key.as_deref().unwrap_or_default())
}

/// The managed-node ids one automation target NAMES, as opposed to the nodes it describes.
///
/// The node-id forms of the key name the nodes themselves, in BOTH spellings an automation
/// admits ([`TARGET_KEY_INSTANCE_IDS_LOWERCASE`]) and in the EC2 spelling, so the same target
/// names the same nodes however its key was written; the wildcard describes every node the key
/// can select rather than naming one, so it is left out.
#[must_use]
pub fn node_ids_an_automation_target_names(target: &Target) -> Vec<&str> {
    let key = target.key.as_deref().unwrap_or_default();
    if key != super::commands::TARGET_KEY_INSTANCE_IDS
        && key != TARGET_KEY_INSTANCE_IDS_LOWERCASE
        && key != super::commands::TARGET_KEY_EC2_INSTANCE
    {
        return Vec::new();
    }
    target
        .values
        .as_deref()
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .filter(|value| *value != super::commands::TARGET_VALUE_ALL)
        .collect()
}

/// The target `Key` whose VALUES are not values that key admits, or `None` for a target whose
/// values are all values its key could carry.
///
/// A target selects "by a Key,Value combination that you specify" (`Targets`), so the VALUES
/// are what it selects by: a target naming a key and no value at all — an absent or empty
/// `Values`, or values that are all empty text — states no value for its key to select by.
/// Beyond that, what a value may BE follows from the key: the node-id forms carry managed-node
/// ids, in either spelling of the key ([`TARGET_KEY_INSTANCE_IDS_LOWERCASE`]), so a value
/// outside that identifier space ([`super::managed_node_id_is_well_formed`]) is no value of
/// that key at all, while a tag, a resource group or a parameter value is free-form text no
/// shape bounds.
/// The wildcard is a value a node-id key admits ("`Key=InstanceIds,Values=*`", the `Target`
/// doc), so it is never the offending one.
fn target_value_rejection(target: &Target) -> Option<&str> {
    let key = target.key.as_deref().filter(|key| !key.is_empty())?;
    let values = target.values.as_deref().unwrap_or_default();
    if values.iter().all(|value| value.is_empty()) {
        return Some(key);
    }
    if key != super::commands::TARGET_KEY_INSTANCE_IDS
        && key != TARGET_KEY_INSTANCE_IDS_LOWERCASE
        && key != super::commands::TARGET_KEY_EC2_INSTANCE
    {
        return None;
    }
    values
        .iter()
        .any(|value| {
            value != super::commands::TARGET_VALUE_ALL
                && !super::managed_node_id_is_well_formed(value)
        })
        .then_some(key)
}

/// Why the start's `TargetParameterName`, `Targets` and `TargetMaps` cannot hold together,
/// or `None` when they can.
///
/// "Required if you specify targets" (`TargetParameterName`) and "Required if you specify
/// TargetParameterName" (`Targets`) make the pair all-or-nothing, "Both Targets and
/// TargetMaps can't be specified together" (`TargetMaps`) makes the two exclusive, and a
/// target parameter is one of the runbook's own parameters — it is the parameter each
/// target's value is bound to, so a name the runbook does not declare names nothing to
/// bind.
pub fn target_rejection(
    declared: &[crate::ops::types::DocumentParameter],
    target_parameter_name: Option<&str>,
    targets: &[Target],
    target_maps: usize,
) -> Option<String> {
    target_member_rejection(target_parameter_name, targets, target_maps)
        .or_else(|| undeclared_target_parameter_rejection(declared, target_parameter_name))
}

/// The half of [`target_rejection`] that is about the REQUEST alone: why
/// `TargetParameterName`, `Targets` and `TargetMaps` cannot hold together as members of one
/// request, or `None` when they can.
///
/// "Required if you specify targets" (`TargetParameterName`), "Required if you specify
/// TargetParameterName" (`Targets`) and "Both Targets and TargetMaps can't be specified
/// together" (`TargetMaps`) are rules about the members themselves, so nothing has to
/// resolve for them to be judged — which is why they are separable from the half below. So is
/// what a target's VALUES may be, which follows from the key the target names alone
/// ([`target_value_rejection`]).
pub fn target_member_rejection(
    target_parameter_name: Option<&str>,
    targets: &[Target],
    target_maps: usize,
) -> Option<String> {
    match (target_parameter_name, targets.is_empty()) {
        (Some(name), true) => {
            return Some(format!(
                "Targets must be specified with TargetParameterName {name}"
            ))
        }
        (None, false) => {
            return Some(TARGET_PARAMETER_NAME_REQUIRED_MESSAGE.to_string());
        }
        _ => {}
    }
    // What a target's VALUES may be follows from the key alone, so it is judged here with
    // the other facts of the request: a value no value of its key could be is a refusal of
    // the execution's parameters, taken BEFORE the targets are resolved against what the
    // Region holds ([`target_value_rejection`]), where a well-formed value that names nothing
    // is the empty resolution the start reports as an invalid target.
    if let Some(key) = targets.iter().find_map(target_value_rejection) {
        return Some(invalid_target_value_message(key));
    }
    (!targets.is_empty() && target_maps > 0).then(|| TARGETS_AND_TARGET_MAPS_MESSAGE.to_string())
}

/// The other half of [`target_rejection`]: why the runbook the start resolved declares no
/// parameter of the name the targets are bound to, or `None` when it declares one.
///
/// A target parameter is one of the runbook's own parameters — it is the parameter each
/// target's value is bound to — so a name the runbook does not declare names nothing to
/// bind: it is an execution input the runbook defines nothing for, and it is stated as one
/// ([`undefined_execution_inputs_message`]), exactly as a name the start's own `Parameters`
/// carried would be. Judged only once a runbook has resolved, because its declaration is
/// what it is judged against.
pub fn undeclared_target_parameter_rejection(
    declared: &[crate::ops::types::DocumentParameter],
    target_parameter_name: Option<&str>,
) -> Option<String> {
    let name = target_parameter_name?;
    (!declares_parameter(declared, name))
        .then(|| undefined_execution_inputs_message(&[name.to_string()]))
}

/// Every parameter of the runbook a start or a preview SUPPLIES a value for: the ones it
/// named through its own `Parameters`, the one its targets are bound to, and every one a
/// target map binds.
///
/// A runbook's parameters are supplied three ways, and the declared-parameter check is
/// about all three: `Parameters` is "a key-value map of execution parameters, which match
/// the declared parameters in the Automation runbook", `TargetParameterName` is "the name
/// of the parameter used as the target resource for the rate-controlled execution" — the
/// parameter each target's value is BOUND to — and `TargetMaps` is "a key-value mapping of
/// document parameters to target resources", whose KEYS are therefore parameters of the
/// runbook with values of their own. So a parameter named any of those ways is named for
/// the reading `super::commands::parameter_rejection` applies, and only a parameter named
/// NO way at all is missing from the user inputs.
///
/// One statement of it, because both operations that take automation execution inputs
/// (`StartAutomationExecution`, `StartExecutionPreview`) read the same three members and so
/// cannot judge one request two ways. The maps are read ENTRY BY ENTRY rather than by one map
/// type, so the same reading holds whichever map the caller's inputs are held in — the
/// order-preserving one an automation start's parameters and target maps travel in
/// ([`ParameterMap`]) and the plain one an association's do.
pub fn named_parameters<'a, S, M>(
    supplied: S,
    target_parameter_name: Option<&str>,
    target_maps: &'a [M],
) -> BTreeMap<String, Vec<String>>
where
    S: IntoIterator<Item = (&'a String, &'a Vec<String>)>,
    &'a M: IntoIterator<Item = (&'a String, &'a Vec<String>)>,
{
    let mut named: BTreeMap<String, Vec<String>> = supplied
        .into_iter()
        .map(|(name, values)| (name.clone(), values.clone()))
        .collect();
    if let Some(name) = target_parameter_name {
        named.entry(name.to_string()).or_default();
    }
    for map in target_maps {
        for (parameter, values) in map {
            named
                .entry(parameter.clone())
                .or_insert_with(|| values.clone());
        }
    }
    named
}

/// The step names a runbook's flow members name that the runbook does not declare.
///
/// `nextStep` and the `step:` form of `onFailure` both name a step by name, and a name no
/// step carries is a flow the walk could not follow — reported before the execution is
/// persisted rather than discovered halfway through the walk.
pub fn unknown_step_references(steps: &[runbook::RunbookStep]) -> Vec<String> {
    let declared: BTreeSet<&str> = steps.iter().map(|step| step.name.as_str()).collect();
    let mut unknown: Vec<String> = Vec::new();
    let mut note = |named: &str| {
        if !declared.contains(named) && !unknown.iter().any(|held| held == named) {
            unknown.push(named.to_string());
        }
    };
    for step in steps {
        if let Some(next) = step.next_step.as_deref() {
            note(next);
        }
        if let Some(named) = step
            .on_failure()
            .strip_prefix(runbook::ON_FAILURE_STEP_PREFIX)
        {
            note(named);
        }
        // The step a cancellation sends the walk to is named the same way, so it is resolved
        // against the declared steps the same way ([`runbook::RunbookStep::on_cancel_step`]).
        if let Some(named) = step.on_cancel_step() {
            note(named);
        }
        if step.action == ACTION_BRANCH {
            if let Ok(branch) = runbook::branch_of(&step.inputs) {
                for choice in &branch.choices {
                    note(&choice.next_step);
                }
                if let Some(default) = branch.default.as_deref() {
                    note(default);
                }
            }
        }
    }
    unknown
}
