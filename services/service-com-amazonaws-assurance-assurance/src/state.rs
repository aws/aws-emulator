// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-assurance-assurance service.
//!
//! The governance ENVIRONMENT is this service's root resource — nearly every operation
//! in the model takes an `environmentArn` — and a PROJECT is its child. Both live here,
//! in the single store the handlers reach through [`service_state`], so one operation's
//! write is what the next operation reads.

use std::collections::BTreeMap;

use crate::ops::types::{Control, ControlGroup, Environment, Framework, ProjectSummary, Requirement};

/// The FORM a value naming an environment must take, which every lookup is held to before
/// this store is asked anything. See that module's own docs.
pub mod environment_lookup;

/// The not-applicable decisions a project declares on a control or one of its requirements, and
/// the effective status they combine into. See that module's own docs.
pub mod control_decisions;

/// The evidence a project holds — the document, its versions, and how each refusal about one
/// is worded. See that module's own docs.
pub mod evidence;

/// The assessments a project runs against a framework version's controls, what one scores from the
/// project's own state, and the remediation tasks its gaps open. See that module's own docs.
pub mod assessments;

/// The journal a run writes as it goes — the trace of the phases it took and the steps it took in
/// them — and the page of it a read reports. See that module's own docs.
pub mod journal;

/// How a listing selects and pages the remediation tasks a project holds. See that module's own
/// docs.
pub mod tasks;

/// The region an ARN is minted in when the request carries no SigV4 credential scope to
/// read one from.
pub const DEFAULT_REGION: &str = "us-east-1";

/// This service's ARN namespace (`smithy_query(query="service_info")`: arnNamespace
/// `assurance`), which every ARN it mints carries.
pub const ARN_NAMESPACE: &str = "assurance";

/// The status of a governance environment.
///
/// `EnvironmentStatus` declares exactly one value — `CREATED`
/// (`smithy_query(query="shape",shape="EnvironmentStatus")`) — so an environment reaches
/// its only, terminal status the moment it is created and no later call moves it.
pub const STATUS_CREATED: &str = "CREATED";

/// The evaluation scope an environment created without one gets.
///
/// `CreateEnvironmentInput$environmentScope`: "If you omit the scope, AWS Assurance uses
/// SINGLE_ACCOUNT."
pub const DEFAULT_ENVIRONMENT_SCOPE: &str = "SINGLE_ACCOUNT";

/// The type of a framework this service minted for a caller.
///
/// `CreateFramework` "creates a CUSTOM framework" and `Framework$environment` is "present
/// for CUSTOM frameworks" (`smithy_query(query="shape",shape="Framework")`), so every
/// framework created under a governance environment carries this one of the two values
/// `FrameworkType` declares; `MANAGED` is AWS's own catalogue, which no create mints.
pub const FRAMEWORK_TYPE_CUSTOM: &str = "CUSTOM";

/// The release status a framework is created in.
///
/// `CreateFramework`: "New frameworks are created in PENDING status. Use PublishFramework
/// to make them ACTIVE."
pub const STATUS_PENDING: &str = "PENDING";

/// The type of a control or control group this service minted for a caller.
///
/// `ControlType` declares `MANAGED` and `CUSTOM`
/// (`smithy_query(query="shape",shape="ControlType")`), and `CreateControlGroup` "creates a
/// control group within a custom framework", so a group a caller created carries this one of
/// the two; `MANAGED` is AWS's own catalogue, which no create mints into.
pub const CONTROL_TYPE_CUSTOM: &str = "CUSTOM";

/// How an assessment evaluates a leaf control that was classified by control intent without
/// naming a workflow.
///
/// `CreateControlInput$workflowType`: "When omitted and controlIntents are present, the
/// service defaults this to automated-scan."
pub const DEFAULT_WORKFLOW_TYPE: &str = "automated-scan";

/// How an assessment evaluates a leaf control it has no technical control intent to scan for.
///
/// `WorkflowType` declares `automated-scan`, `document` and `hybrid`
/// (`smithy_query(query="shape",shape="WorkflowType")`), and `Control$controlIntents` classifies
/// "how an assessment evaluates this leaf control" — so this is the one of the three that asks an
/// assessment for nothing to scan.
pub const WORKFLOW_TYPE_FROM_DOCUMENTS: &str = "document";

/// The release status a framework settles in once it has been published.
///
/// `PublishFramework`: "Publishes a custom framework, transitioning its status from PENDING
/// to ACTIVE. You can enable only ACTIVE frameworks on an environment."
pub const STATUS_ACTIVE: &str = "ACTIVE";

/// How an assessment runs for a framework a caller enabled without choosing a mode.
///
/// `EnableFrameworkInput$assessmentMode`: "The way that assessments run for the framework. The
/// default is SCHEDULED."
pub const DEFAULT_ASSESSMENT_MODE: &str = "SCHEDULED";

/// The framework-name prefix AWS keeps for its own managed frameworks.
///
/// `CreateFramework`: "The framework name must not start with AWS:", and
/// `Framework$frameworkName`: "Names that begin with AWS: are reserved for AWS managed
/// frameworks."
pub const RESERVED_FRAMEWORK_NAME_PREFIX: &str = "AWS:";

/// The name of the project every governance environment manages itself.
///
/// AWS answers an operation that would create, update or delete a project of this name with
/// a `ValidationException` stating that it is system-managed, and an environment's listing
/// never carries a project a caller created under it — so the name is AWS's, not a
/// caller's, and this store never holds one (see [`names_the_system_managed_project`]).
pub const SYSTEM_MANAGED_PROJECT_NAME: &str = "DEFAULT";

/// The scope whose evaluation covers an organization's member accounts, and the only one
/// an environment may be scoped to organizational units under.
///
/// `CreateEnvironmentInput$organizationalUnitIds`: "Only valid when the environment scope
/// is ORGANIZATION."
pub const ORGANIZATION_ENVIRONMENT_SCOPE: &str = "ORGANIZATION";

/// The service principal this service assumes roles under, which is the directory its
/// service-linked role is written beneath.
///
/// Every service-linked role lives at `role/aws-service-role/<service principal>/<role name>`,
/// and this service's principal is its own namespace under `amazonaws.com`.
pub const SERVICE_PRINCIPAL: &str = "assurance.amazonaws.com";

/// The name of the service-linked role this service assumes in an account it evaluates.
///
/// `Environment$serviceRole` names it: "The IAM role AWS Assurance assumes to discover and
/// evaluate the account's resources. Not set for ORGANIZATION environments, which always use
/// the AWS Assurance service-linked role (AWSServiceRoleForAssurance) in each member account"
/// (`smithy_query(query="doc",shape="Environment",member="serviceRole")`).
pub const SERVICE_LINKED_ROLE_NAME: &str = "AWSServiceRoleForAssurance";

/// The ARN of this service's service-linked role in this account.
///
/// IAM is a global service, so the ARN carries no Region; the account is this emulator's own
/// (`::emulator_server::emulator_arn`), which is the account every environment is created in.
pub fn service_linked_role_arn() -> String {
    ::emulator_server::emulator_arn(
        "iam",
        "",
        &format!("role/aws-service-role/{SERVICE_PRINCIPAL}/{SERVICE_LINKED_ROLE_NAME}"),
    )
}

/// The role an environment evaluating `scope` assumes to discover and evaluate resources —
/// `None` for the one scope the member is documented as not set for.
///
/// An environment that evaluates its own account assumes this account's service-linked role,
/// so that is the role the environment reports; an environment whose evaluation covers an
/// organization assumes the service-linked role of each MEMBER account instead, which is no
/// role of the environment's own, so it reports none. No create or update names a service
/// role, so this is what every environment's `serviceRole` is derived from.
pub fn service_role_for_scope(scope: &str) -> Option<String> {
    (scope != ORGANIZATION_ENVIRONMENT_SCOPE).then(service_linked_role_arn)
}

/// How many records one page of a listing of this service may carry at most.
///
/// The modelled maximum of `maxResults` (range 1..1000) and of every list shape this service pages
/// (`ProjectSummaryList` and `AssessmentJournalRecordList` are both `length ..1000`), which is
/// therefore the page size a caller that set no bound is served.
pub const MAX_RECORDS_PER_PAGE: usize = 1000;

/// How many environments this store holds at once, past which `CreateEnvironment` refuses
/// rather than growing this process's memory for as long as a caller keeps asking.
///
/// An emulator-chosen bound, not an AWS-published limit: AWS publishes no quota for the
/// number of governance environments, so this number caps the store rather than
/// reproducing a documented service limit.
pub const MAX_ENVIRONMENTS: usize = 100;

/// How many projects one environment holds at once, past which `CreateProject` refuses,
/// for the same reason.
///
/// Also an emulator-chosen bound. It is no larger than what a listing can report about
/// one environment at all: `ProjectSummaryList` is modelled `length ..1000`.
pub const MAX_PROJECTS_PER_ENVIRONMENT: usize = 100;

/// How many frameworks one environment holds at once, past which `CreateFramework`
/// refuses rather than growing this process's memory for as long as a caller keeps asking.
///
/// Also an emulator-chosen bound rather than an AWS-published quota. It is no larger than
/// what a listing can report about one environment at all: `FrameworkSummaryList` is
/// modelled `length ..1000`.
pub const MAX_FRAMEWORKS_PER_ENVIRONMENT: usize = 100;

/// How many control groups one framework version holds at once, past which
/// `CreateControlGroup` refuses rather than growing this process's memory for as long as a
/// caller keeps asking.
///
/// An emulator-chosen bound rather than an AWS-published quota. It is no larger than what a
/// listing can report about one framework version at all: `ControlGroupSummaryList` is
/// modelled `length ..1000`.
pub const MAX_CONTROL_GROUPS_PER_FRAMEWORK: usize = 100;

/// The longest identifier a control group may be created under.
///
/// The service caps it BELOW what the modelled `ControlID` admits
/// (`smithy_query(query="shape",shape="ControlID")`: `length 1..256`), so a create naming a
/// longer identifier is refused even though the boundary validator passed it: the modelled
/// maximum is the widest an identifier may be anywhere in the model, and the control-group
/// create is held to this narrower service limit.
pub const MAX_CONTROL_GROUP_ID_LENGTH: usize = 240;

/// How many leaf controls one framework version holds at once, past which `CreateControl`
/// refuses rather than growing this process's memory for as long as a caller keeps asking.
///
/// An emulator-chosen bound rather than an AWS-published quota. It is no larger than what a
/// listing can report about one control group at all: `ControlSummaryList` is modelled
/// `length ..1000`.
pub const MAX_CONTROLS_PER_FRAMEWORK: usize = 1000;

/// A project of one governance environment: its name, the resource filters that decide
/// which resources are in its scope, and when it was created.
#[derive(Debug, Clone)]
pub struct Project {
    /// The project's name, which is its identity within its environment.
    pub name: String,
    /// `resourceFilters` exactly as the create supplied it — absent when the create
    /// named none, which is a different statement from an empty list ("A list of filters
    /// that determine which resources are in scope",
    /// `smithy_query(query="shape",shape="ResourceFiltersList")`), so the distinction the
    /// caller made survives into every later read.
    pub resource_filters: Option<Vec<String>>,
    /// When the project was created. Not reported by any operation in this slice;
    /// `ListProjects` orders by name, so this records the fact rather than driving it.
    pub created_at: ::aws_smithy_types::DateTime,
    /// The framework versions enabled for this project, keyed by the framework's name
    /// together with its version.
    ///
    /// "Enables a compliance framework for a PROJECT in a governance environment"
    /// (`smithy_query(query="doc",shape="EnableFramework")`), so an enablement belongs to the
    /// project it was made for: two projects of one environment enable and disable the same
    /// framework version independently, and a deleted project takes its own enablements with
    /// it.
    pub enabled_frameworks: BTreeMap<(String, String), FrameworkEnablement>,
    /// The not-applicable decisions declared for this project, keyed by the framework version
    /// and the control they are about.
    ///
    /// A decision "applies only to the specified project and framework version"
    /// (`smithy_query(query="doc",shape="PutControlStatusOverride")`), so it is held under the
    /// project it was declared for: two projects of one environment decide the same control
    /// independently, and a deleted project takes its decisions with it.
    pub control_decisions:
        BTreeMap<control_decisions::ControlKey, control_decisions::ControlDecisions>,
    /// The evidence added to this project, keyed by `evidenceId`.
    ///
    /// Evidence is addressed by an environment, a project and an id
    /// (`smithy_query(query="operation",operation="GetEvidence")`), so it is held under the
    /// project it was added to: two projects of one environment hold their own documents, and
    /// a deleted project takes its evidence with it.
    pub evidence: BTreeMap<String, evidence::StoredEvidence>,
    /// The assessments run for this project, keyed by the framework version, the control each one
    /// scored and the identifier of the run it belongs to.
    ///
    /// An assessment is started for "a project in a governance environment"
    /// (`smithy_query(query="operation",operation="StartAssessment")`: `project` is `@required`),
    /// so it is held under the project it was run for: two projects of one environment assess the
    /// same framework version independently, and a deleted project takes its assessments with it.
    pub assessments: BTreeMap<assessments::AssessmentKey, assessments::StoredAssessment>,
    /// The remediation tasks this project holds, keyed by the framework version, the control each
    /// one is about and the task's own identifier.
    ///
    /// A task is addressed by an environment, a project, a framework version, a control and a task
    /// id (`smithy_query(query="operation",operation="GetTask")`), so it is held under the project
    /// whose gap it is: the record IS the modelled `Task` shape, so a read reports what opened it
    /// rather than a second projection of it that could drift.
    pub tasks: BTreeMap<assessments::TaskKey, crate::ops::types::Task>,
}

impl Project {
    /// Whether this project currently enables the framework `name` at `version`.
    ///
    /// The pair is what one enablement is held under, and a decision on a control — like the
    /// status that reports one — applies only to a framework version "which must be enabled in
    /// the project" (`smithy_query(query="doc",shape="PutControlStatusOverride")`), so both the
    /// declaration and the read ask this one question rather than each composing the key.
    pub fn enables(&self, name: &str, version: &str) -> bool {
        self.enabled_frameworks
            .contains_key(&(name.to_string(), version.to_string()))
    }
}

/// What one project's enablement of one framework version records.
///
/// The framework and the version are the key this is held under, so what is held here is only
/// what the enable itself chose and when it chose it.
#[derive(Debug, Clone)]
pub struct FrameworkEnablement {
    /// "The way that assessments run for the framework"
    /// (`EnableFrameworkOutput$assessmentMode`), as the enable supplied it — absent when it
    /// named none, which the model words as the field being empty.
    pub assessment_mode: Option<String>,
    /// When the framework was first enabled for this project
    /// (`EnabledFrameworkSummary$createdAt`).
    pub created_at: ::aws_smithy_types::DateTime,
    /// When the enablement was last changed (`EnabledFrameworkSummary$updatedAt`) — the same
    /// instant as [`Self::created_at`] until a later enable of the same pair changes how its
    /// assessments run.
    pub updated_at: ::aws_smithy_types::DateTime,
}

/// One governance environment: the record every reader reports, plus the projects under
/// it.
///
/// The record IS the modelled `Environment` shape, so `GetEnvironment` reports what
/// `CreateEnvironment` stored rather than a second projection of it that could drift.
#[derive(Debug, Clone)]
pub struct StoredEnvironment {
    /// The environment as every read reports it.
    pub environment: Environment,
    /// The environment's projects, keyed by name — so a project lookup is scoped to its
    /// owning environment and `ListProjects` has a stable order to page through.
    pub projects: BTreeMap<String, Project>,
    /// The environment's custom frameworks, keyed by name AND version.
    ///
    /// Every framework operation names a framework by `framework` together with
    /// `frameworkVersion` (`smithy_query(query="operation",operation="GetFramework")`:
    /// both are `@required`), so two versions of one name are two resources and the pair
    /// is the identity.
    pub frameworks: BTreeMap<(String, String), StoredFramework>,
}

/// One custom framework version: the record every reader reports, plus the control groups
/// held within it.
///
/// A control group "within a custom framework"
/// (`smithy_query(query="doc",shape="CreateControlGroup")`) lives under the framework VERSION
/// that owns it, so it is held here rather than beside the frameworks: deleting or reading one
/// version never reaches another version's groups.
#[derive(Debug, Clone)]
pub struct StoredFramework {
    /// The framework as every read reports it. The record IS the modelled `Framework`
    /// shape, so a read reports what the create stored rather than a second projection of
    /// it.
    pub framework: Framework,
    /// The framework version's control groups, keyed by `controlId` — the identifier that
    /// names one within its framework version — so a lookup is scoped to its owner and a
    /// listing has a stable order to page through.
    pub control_groups: BTreeMap<String, ControlGroupRecord>,
    /// The framework version's LEAF controls, keyed by `controlId`.
    ///
    /// A leaf control is "a control with no child controls, in a custom framework"
    /// (`smithy_query(query="doc",shape="CreateControl")`) created inside one of the groups
    /// above, so it is held beside them under the version that owns both: the group it belongs
    /// to is a member of the record rather than a second map, which is what lets one lookup
    /// answer both "does this version hold that control" and "does that group still hold
    /// controls".
    pub controls: BTreeMap<String, ControlRecord>,
}

/// What a create supplied about one control group, held under the framework version that
/// owns it.
///
/// Only the attributes a caller chose are held: a group's identity (`controlId`, the
/// framework and the version) is where it is stored, its `type` is the one a create mints
/// ([`CONTROL_TYPE_CUSTOM`]) and its `status` is its framework version's release status, which
/// is the unit `PublishFramework` moves. Every reader builds its own reported shape from this
/// one record — `ControlGroup` for a read, `ControlGroupSummary` for a listing — so the two
/// cannot drift.
#[derive(Debug, Clone)]
pub struct ControlGroupRecord {
    /// The group's display name, which `CreateControlGroup` requires.
    pub title: String,
    /// The group's description, absent when the create named none.
    pub description: Option<String>,
    /// "The ordering key that determines the display sequence within the framework"
    /// (`CreateControlGroupInput$displayOrder`), as the create supplied it. No modelled
    /// control-group shape has a member for it, so it is never reported back: it is held
    /// because it is the sequence the caller chose for its groups, which is what
    /// `ListControlGroups` orders a page by once that operation is implemented — dropping it
    /// here would lose a choice no later call could recover.
    pub display_order: Option<i32>,
}

/// What a create supplied about one leaf control, held under the framework version that owns
/// it.
///
/// Its identity (`controlId`, the framework and the version) is where it is stored, its `type`
/// is the one a create mints ([`CONTROL_TYPE_CUSTOM`]) and its `status` is its framework
/// version's release status, which is the unit `PublishFramework` moves — so neither is held
/// here. Every reader builds its own reported shape from this one record, so a read and a
/// listing cannot drift.
#[derive(Debug, Clone)]
pub struct ControlRecord {
    /// The control group this control was created inside: `CreateControlInput$parentControlId`
    /// is "The identifier of the parent control group", and `Control$groupId` reports it.
    pub group_id: String,
    /// The control's display name, which `CreateControl` requires.
    pub title: String,
    /// The control's description, absent when the create named none.
    pub description: Option<String>,
    /// "The individual checks an assessment scores for this control"
    /// (`Control$requirements`), as the create supplied them — absent when it supplied none,
    /// which `Control$requirements` words as "Absent when the control has none".
    pub requirements: Option<Vec<Requirement>>,
    /// "The technical control intents classify how an assessment evaluates this leaf control"
    /// (`Control$controlIntents`), as the create supplied them.
    pub control_intents: Option<Vec<String>>,
    /// How an assessment evaluates this control, as [`workflow_type_of`] settled it from what
    /// the create supplied. Every leaf control is evaluated one of the modelled ways, so this is
    /// never absent: a create that named no workflow was settled a default rather than left
    /// undecided.
    pub workflow_type: String,
    /// "The ordering key that determines the display sequence within the framework"
    /// (`CreateControlInput$displayOrder`), as the create supplied it. No modelled control
    /// shape has a member for it, so it is never reported back: it is held because it is the
    /// sequence the caller chose, which `ListControls` orders a page by, and dropping it would
    /// lose a choice no later call could recover.
    pub display_order: Option<i32>,
    /// When the control was created (`Control$createdAt`).
    pub created_at: ::aws_smithy_types::DateTime,
    /// When the control was last changed (`Control$updatedAt`) — the same instant as
    /// [`Self::created_at`] until an update rewrites it.
    pub updated_at: ::aws_smithy_types::DateTime,
}

impl StoredFramework {
    /// Whether this framework version has been published, which is the point its definition
    /// stops being editable.
    ///
    /// `PublishFramework` "publishes a custom framework, transitioning its status from PENDING to
    /// ACTIVE", and what it publishes is the framework's definition — the control tree a caller
    /// built in it — so a version that has reached [`STATUS_ACTIVE`] is a released one, and a
    /// caller that wants to change what it holds releases another version instead (see
    /// [`framework_published_message`]).
    pub fn is_published(&self) -> bool {
        self.framework.status.as_deref() == Some(STATUS_ACTIVE)
    }

    /// The control group this framework version holds under `control_id`, as a read reports
    /// it.
    pub fn control_group(&self, control_id: &str) -> Option<ControlGroup> {
        let record = self.control_groups.get(control_id)?;
        Some(ControlGroup {
            r#type: CONTROL_TYPE_CUSTOM.to_string(),
            framework: self.framework.framework_name.clone(),
            framework_version: self.framework.framework_version.clone(),
            control_id: Some(control_id.to_string()),
            title: Some(record.title.clone()),
            description: record.description.clone(),
            // A group has no publish of its own: the framework version is what
            // `PublishFramework` moves from PENDING to ACTIVE, so the group's lifecycle
            // status is its framework version's.
            status: self.framework.status.clone(),
        })
    }

    /// The record of the control group this framework version holds under `control_id`, to be
    /// REWRITTEN in place — `None` when the version holds no such group.
    ///
    /// An update addresses the group by the identifier it was created under, so it reaches the
    /// one record every reader builds its reported shape from (see [`Self::control_group`]):
    /// what an update writes here is what the next read reports.
    pub fn control_group_mut(&mut self, control_id: &str) -> Option<&mut ControlGroupRecord> {
        self.control_groups.get_mut(control_id)
    }

    /// Whether this framework version already holds as many control groups as it may
    /// ([`MAX_CONTROL_GROUPS_PER_FRAMEWORK`]), past which a create is refused.
    pub fn control_groups_are_full(&self) -> bool {
        self.control_groups.len() >= MAX_CONTROL_GROUPS_PER_FRAMEWORK
    }

    /// Whether this framework version holds no controls at all — no node of the control tree
    /// bound to it — which is the state a publish refuses.
    ///
    /// A control tree hangs off the framework version: a control group is the node a create
    /// puts in it, and a leaf control is created inside a group, so a version holding either
    /// holds a control.
    pub fn holds_no_controls(&self) -> bool {
        self.control_groups.is_empty() && self.controls.is_empty()
    }

    /// The leaf control this framework version holds under `control_id`, as a read reports it.
    pub fn control(&self, control_id: &str) -> Option<Control> {
        let record = self.controls.get(control_id)?;
        Some(Control {
            r#type: CONTROL_TYPE_CUSTOM.to_string(),
            framework: self.framework.framework_name.clone(),
            control_id: Some(control_id.to_string()),
            framework_version: self.framework.framework_version.clone(),
            group_id: Some(record.group_id.clone()),
            title: Some(record.title.clone()),
            description: record.description.clone(),
            requirements: record.requirements.clone(),
            // "The technical control intents classify how an assessment evaluates this leaf
            // control" (`Control$controlIntents`): every leaf control is classified, by none or
            // by several, so the member is always PRESENT and a control classified by none
            // carries the empty classification — unlike `requirements`, which `Control` words as
            // "Absent when the control has none".
            control_intents: Some(record.control_intents.clone().unwrap_or_default()),
            // "How AWS Assurance evaluates the control. Applies only to leaf controls"
            // (`Control$workflowType`): every leaf control is evaluated one of the modelled ways,
            // so the member is always PRESENT — settled by [`workflow_type_of`] when the request
            // that stored the control named none.
            workflow_type: Some(record.workflow_type.clone()),
            // A leaf control has no publish of its own: the framework version is what
            // `PublishFramework` moves from PENDING to ACTIVE, so the control's lifecycle
            // status is its framework version's.
            status: self.framework.status.clone(),
            created_at: Some(record.created_at),
            updated_at: Some(record.updated_at),
        })
    }

    /// The record of the leaf control this framework version holds under `control_id`, to be
    /// REWRITTEN in place — `None` when the version holds no such control.
    ///
    /// An update addresses the control by the identifier it was created under, so it reaches the
    /// one record every reader builds its reported shape from (see [`Self::control`]): what an
    /// update writes here is what the next read reports.
    pub fn control_mut(&mut self, control_id: &str) -> Option<&mut ControlRecord> {
        self.controls.get_mut(control_id)
    }

    /// Whether the control group `control_id` names still holds leaf controls.
    ///
    /// "The group must be empty (no child controls) before you delete it"
    /// (`smithy_query(query="doc",shape="DeleteControlGroup")`), and a child control names the
    /// group it was created inside, so the answer is whether any control of this version names
    /// that group.
    pub fn group_holds_controls(&self, control_id: &str) -> bool {
        self.controls
            .values()
            .any(|control| control.group_id == control_id)
    }

    /// Whether this framework version already holds as many leaf controls as it may
    /// ([`MAX_CONTROLS_PER_FRAMEWORK`]), past which a create is refused.
    pub fn controls_are_full(&self) -> bool {
        self.controls.len() >= MAX_CONTROLS_PER_FRAMEWORK
    }

    /// Remove the leaf control this framework version holds under `control_id` and answer the
    /// record that was removed — `None` when the version holds no such control.
    pub fn remove_control(&mut self, control_id: &str) -> Option<ControlRecord> {
        self.controls.remove(control_id)
    }

    /// Remove the control group this framework version holds under `control_id` and answer
    /// the record that was removed — `None` when the version holds no such group.
    ///
    /// The group's own record is all this removes. Whether it may be removed at all is the
    /// caller's question: "the group must be empty (no child controls) before you delete it"
    /// (`smithy_query(query="doc",shape="DeleteControlGroup")`) is a precondition answered as
    /// a conflict, not a cascade that would take the child controls with it (see
    /// [`Self::group_holds_controls`]).
    pub fn remove_control_group(&mut self, control_id: &str) -> Option<ControlGroupRecord> {
        self.control_groups.remove(control_id)
    }
}

impl StoredEnvironment {
    /// The environment's id, which is what both its ARN and its portal domain are built
    /// from.
    pub fn id(&self) -> &str {
        &self.environment.environment_id
    }

    /// The framework this environment holds under `name` at `version`.
    pub fn framework(&self, name: &str, version: &str) -> Option<&StoredFramework> {
        self.frameworks
            .get(&(name.to_string(), version.to_string()))
    }

    /// The same record, for an operation that writes to the framework or to what it holds —
    /// a publish that advances its release status, an update that rewords it, or a create
    /// that puts a control group inside it.
    pub fn framework_mut(&mut self, name: &str, version: &str) -> Option<&mut StoredFramework> {
        self.frameworks
            .get_mut(&(name.to_string(), version.to_string()))
    }

    /// Whether this environment already holds as many frameworks as it may
    /// ([`MAX_FRAMEWORKS_PER_ENVIRONMENT`]), past which a create is refused.
    pub fn frameworks_are_full(&self) -> bool {
        self.frameworks.len() >= MAX_FRAMEWORKS_PER_ENVIRONMENT
    }

    /// The version of `name` an enable that named no version is about: the last of the
    /// versions of that name this environment holds, in the order versions sort in.
    ///
    /// `EnableFrameworkInput$frameworkVersion` is the one member of a framework's identity the
    /// operation does not require, so a call that omits it still has to name one version to
    /// enable — and the one a caller asking for "that framework" means is the newest it
    /// created, which is the last version of that name in this store's order.
    pub fn latest_framework_version(&self, name: &str) -> Option<&str> {
        self.frameworks
            .keys()
            .filter(|(held, _)| held == name)
            .map(|(_, version)| version.as_str())
            .next_back()
    }

    /// Whether any project of this environment currently enables the framework `name` at
    /// `version`.
    ///
    /// `DeleteFramework`: "Before you delete a framework, you must disable it in every project
    /// where it is enabled", so the question a delete asks is about EVERY project at once.
    pub fn framework_is_enabled(&self, name: &str, version: &str) -> bool {
        let identity = (name.to_string(), version.to_string());
        self.projects
            .values()
            .any(|project| project.enabled_frameworks.contains_key(&identity))
    }

    /// Remove the framework this environment holds under `name` at `version`, with the control
    /// groups held within it, and answer the record that was removed — `None` when the
    /// environment holds no such framework version.
    ///
    /// The pair is the framework's identity, so a sibling version of the same name is left
    /// exactly as it was.
    pub fn remove_framework(&mut self, name: &str, version: &str) -> Option<StoredFramework> {
        self.frameworks
            .remove(&(name.to_string(), version.to_string()))
    }
}

/// Per-service state for com-amazonaws-assurance-assurance. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsAssuranceAssuranceState {
    /// Every environment, keyed by `environmentId`.
    ///
    /// Keyed by the ID rather than by the ARN because `EnvironmentArn` is modelled as
    /// EITHER the full ARN or the bare id, so both forms of one reference have to reach
    /// the same record (see [`environment_id_of`]).
    environments: BTreeMap<String, StoredEnvironment>,
    /// `environmentName` -> `environmentId`, so a create can see that the name is taken
    /// without scanning every environment.
    environments_by_name: BTreeMap<String, String>,
    /// Portal domain prefix -> `environmentId`, so the `domain` arm of
    /// `EnvironmentLookup` resolves without a scan and a create can see that the prefix
    /// is taken.
    environments_by_domain: BTreeMap<String, String>,
    /// The number of environments minted so far, which the next `environmentId` is
    /// derived from.
    next_environment_seq: u64,
    /// The number of assessment runs started so far, which orders the runs of one project
    /// ([`assessments::StoredAssessment::sequence`]).
    next_assessment_seq: u64,
    /// The last `assessmentId` this store minted, which the next one is issued above so that two
    /// runs of one millisecond still get identifiers of their own.
    last_assessment_id: u64,
}

impl ComAmazonawsAssuranceAssuranceState {
    /// The environment a reference — an ARN or a bare id — names.
    pub fn environment(&self, reference: &str) -> Option<&StoredEnvironment> {
        self.environments.get(environment_id_of(reference))
    }

    /// The same record, for an operation that writes to it.
    pub fn environment_mut(&mut self, reference: &str) -> Option<&mut StoredEnvironment> {
        self.environments.get_mut(environment_id_of(reference))
    }

    /// The environment whose portal domain is `domain`.
    pub fn environment_by_domain(&self, domain: &str) -> Option<&StoredEnvironment> {
        let id = self.environments_by_domain.get(domain)?;
        self.environments.get(id)
    }

    /// Whether an environment already carries `name`, which a create may not duplicate.
    pub fn environment_name_taken(&self, name: &str) -> bool {
        self.environments_by_name.contains_key(name)
    }

    /// Whether an environment already publishes its portal under `domain`.
    ///
    /// `CreateEnvironmentInput$domainPrefix`: "The prefix must be unique within the AWS
    /// Region."
    pub fn domain_taken(&self, domain: &str) -> bool {
        self.environments_by_domain.contains_key(domain)
    }

    /// Whether this store already holds as many environments as it may
    /// ([`MAX_ENVIRONMENTS`]), past which a create is refused rather than served.
    pub fn environments_are_full(&self) -> bool {
        self.environments.len() >= MAX_ENVIRONMENTS
    }

    /// The id the next environment gets.
    ///
    /// The id is UUID-shaped for a reason the model states: the portal domain of an
    /// environment created without a `domainPrefix` IS its id
    /// (`CreateEnvironmentInput$domainPrefix`: "If you don't specify a prefix, AWS
    /// Assurance uses the environment ID"), and `EnvironmentLookup$domain` accepts "a
    /// domain prefix or UUID" — a `DomainPrefix` (`^[a-z][a-z0-9-]{1,62}[a-z0-9]$`) or a
    /// UUID. A value satisfying `EnvironmentId`, `DomainPrefix` and that UUID form at
    /// once is a lowercase-hex UUID whose first character is a letter, so that is what is
    /// minted: the sequence is written into the first and last groups, and the two groups
    /// are masked to the width they occupy so a long-lived store cannot widen the id past
    /// the 36 characters `EnvironmentId` allows.
    fn mint_environment_id(&mut self) -> String {
        self.next_environment_seq += 1;
        let seq = self.next_environment_seq;
        format!(
            "a{:07x}-0000-4000-8000-{:012x}",
            seq & 0x0fff_ffff,
            seq & 0xffff_ffff_ffff
        )
    }

    /// Mint the identifier of a new assessment run, and the position it takes in the order the
    /// runs of this store were started in.
    ///
    /// `AssessmentId` is `@length 1..128, @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$`
    /// (`smithy_query(query="shape",shape="AssessmentId")`), a pattern that admits several forms;
    /// the form an assessment carries is the all-digit, millisecond-wide number the model's own
    /// example of `StartAssessment` answers, and it is the only form `GetAssessment` accepts at all
    /// ([`assessments::names_an_assessment`]). So a run is named by the millisecond instant it
    /// started at — `started_at_millis`, the instant its record reports as `createdAt` — raised
    /// above the last identifier this store minted when the clock has not moved since, which is
    /// what makes every identifier of this store unique and ascending without anything having to be
    /// scanned.
    ///
    /// The sequence is answered beside it because "the most recent assessment of the control"
    /// (`GetControlStatusOutput$lastAssessmentId`) is the LAST run started, a question the order
    /// settles whatever the clock reads.
    pub fn next_assessment_identity(&mut self, started_at_millis: i64) -> (u64, String) {
        self.next_assessment_seq += 1;
        let sequence = self.next_assessment_seq;
        let minted = u64::try_from(started_at_millis)
            .unwrap_or_default()
            .max(self.last_assessment_id.saturating_add(1));
        self.last_assessment_id = minted;
        (sequence, minted.to_string())
    }

    /// Mint an id for a new environment, and the ARN composed from it for `region`.
    ///
    /// Reserving the id here, before the caller fills the record, is what keeps the ARN
    /// and the id of one environment in step: both are derived from this one value.
    pub fn next_environment_identity(&mut self, region: &str) -> (String, String) {
        let id = self.mint_environment_id();
        let arn = environment_arn(region, &id);
        (id, arn)
    }

    /// Store a new environment and index it by name and by portal domain.
    ///
    /// `domain` is the environment's portal domain — the supplied `domainPrefix`, or the
    /// environment id when the create named none.
    pub fn insert_environment(&mut self, environment: Environment, domain: &str) {
        let id = environment.environment_id.clone();
        if let Some(name) = environment.environment_name.clone() {
            self.environments_by_name.insert(name, id.clone());
        }
        self.environments_by_domain
            .insert(domain.to_string(), id.clone());
        self.environments.insert(
            id,
            StoredEnvironment {
                environment,
                projects: BTreeMap::new(),
                frameworks: BTreeMap::new(),
            },
        );
    }

    /// Remove the environment a reference names, with everything it holds, and answer the
    /// record that was removed — `None` when this store held no such environment.
    ///
    /// Removing it from the two indexes as well is what makes the deletion complete: no later
    /// lookup by portal domain resolves it, and the name and the domain prefix it claimed are
    /// free for another create. The indexes are cleared by the id they point at rather than by
    /// the removed record's own members, so an environment created without a `domainPrefix` —
    /// whose portal domain is its id and is held in no member of the record — is unindexed too.
    pub fn remove_environment(&mut self, reference: &str) -> Option<StoredEnvironment> {
        let id = environment_id_of(reference).to_string();
        let removed = self.environments.remove(&id)?;
        self.environments_by_name.retain(|_, held| held != &id);
        self.environments_by_domain.retain(|_, held| held != &id);
        Some(removed)
    }
}

/// The environment id a reference names.
///
/// `EnvironmentArn` is modelled
/// `^(arn:aws[a-zA-Z-]*:assurance:[a-z0-9-]+:[0-9]{12}:environment/<id>|<id>)$`
/// (`smithy_query(query="shape",shape="EnvironmentArn")`), so one environment is named
/// either by its whole ARN or by its bare id, and both forms have to resolve to the same
/// record.
pub fn environment_id_of(reference: &str) -> &str {
    reference
        .rsplit_once(":environment/")
        .map_or(reference, |(_, id)| id)
}

/// The ARN of the environment `environment_id` in `region`.
pub fn environment_arn(region: &str, environment_id: &str) -> String {
    ::emulator_server::emulator_arn(
        ARN_NAMESPACE,
        region,
        &format!("environment/{environment_id}"),
    )
}

/// The region this request was signed for, defaulting to [`DEFAULT_REGION`].
///
/// An environment ARN is region-scoped, and the only region a request carries is the one
/// in its SigV4 credential scope, so that is what an ARN minted while serving it uses.
pub fn request_region(parts: &::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map_or_else(|| DEFAULT_REGION.to_string(), |scope| scope.region)
}

/// Now, truncated to milliseconds, which is the one clock this service reads.
///
/// Truncated so a stored timestamp survives the wire unchanged and a later read reports
/// the same instant the create did.
pub fn now() -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_millis(now_millis())
}

/// That same instant as the number of milliseconds since the epoch, which is what an identifier
/// minted from the instant a record was created is composed of
/// ([`ComAmazonawsAssuranceAssuranceState::next_assessment_identity`]).
pub fn now_millis() -> i64 {
    ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

/// How many records to serve for a listing whose `maxResults` member is `max_results`.
///
/// `maxResults` carries no default, so an absent member is "the caller set no bound",
/// which is served with the modelled maximum rather than with an empty page. A supplied
/// bound is already inside the modelled range by the time a handler runs — the boundary
/// validator refuses anything else — and clamping again keeps this total.
pub fn page_size(max_results: Option<i32>) -> usize {
    match max_results {
        None => MAX_RECORDS_PER_PAGE,
        Some(bound) => usize::try_from(bound)
            .unwrap_or(MAX_RECORDS_PER_PAGE)
            .clamp(1, MAX_RECORDS_PER_PAGE),
    }
}

/// One page of an environment's projects, in name order, plus the `nextToken` to continue
/// from — `None` when the page reached the end, which is what tells a client it holds the
/// last page.
///
/// The token is the NAME OF THE FIRST PROJECT NOT RETURNED, and a resumed call starts at
/// the first name at or after the token. Resuming is therefore well defined even when the
/// project the token names was deleted between the two calls: the scan simply carries on
/// at the next name.
pub fn page_of_projects(
    projects: &BTreeMap<String, Project>,
    next_token: Option<&str>,
    page_size: usize,
) -> (Vec<ProjectSummary>, Option<String>) {
    let mut page = Vec::new();
    // The token is sought rather than scanned past: the map is ordered by the very key
    // the token carries, so a resumed call starts at the first name at or after it.
    let resume_at = next_token.unwrap_or_default().to_string();
    for (name, project) in projects.range(resume_at..) {
        if page.len() == page_size {
            return (page, Some(name.clone()));
        }
        page.push(ProjectSummary {
            project: project.name.clone(),
        });
    }
    (page, None)
}

/// How this service states that it was mounted on an engine holding no store for it —
/// the one failure a handler cannot serve a request through.
pub fn no_store_message() -> String {
    "the Assurance emulator has no state store attached".to_string()
}

/// How this service states that the environment a request named does not exist.
///
/// AWS's template for a resource that was not found: the fixed text naming the kind of
/// resource, then the identifier the request asked for — here the environment id, which is
/// what names one environment whether the request addressed it by its bare id or by the ARN
/// composed from it (see [`environment_id_of`]), so one wording serves both arms of a
/// reference.
pub fn environment_not_found_message(reference: &str) -> String {
    format!("Environment not found: {}", environment_id_of(reference))
}

/// How this service states that no environment publishes its portal under the domain a lookup
/// named.
///
/// The not-found template names the IDENTIFIER of the resource that was not found, and an
/// environment's identifier is its id. A lookup by portal domain that resolves to nothing has no
/// id to name — the domain is the key the environment was sought by, not the identity of
/// anything this store holds — so this refusal is the fixed text alone.
pub fn environment_not_found_by_domain_message() -> String {
    "Environment not found".to_string()
}

/// How this service states that the project a request named does not exist.
///
/// The same template, with the project name the request asked for. A project is named within
/// its environment, which the request addressed separately, so the sentence names the project
/// alone.
pub fn project_not_found_message(project: &str) -> String {
    format!("Project not found: {project}")
}

/// How this service states that the framework a request named does not exist, where the
/// request names the framework and the operation reports on it rather than changing it.
///
/// AWS's template for a framework: the fixed text "Framework not found: " and the name the
/// request asked for. The name alone identifies it in the sentence — neither the version nor
/// the environment is named — so one wording serves every framework a request can name,
/// custom or managed.
pub fn framework_not_found_message(framework: &str) -> String {
    format!("Framework not found: {framework}")
}

/// How this service states that the framework VERSION a request addressed for a change of the
/// framework record itself does not exist.
///
/// An operation that changes the framework record — a publish that moves its release status,
/// an update that rewords it — addresses one version of one name, so its refusal names the
/// identity the request addressed: the same fixed text as [`framework_not_found_message`],
/// then the fixed text " version " and the version the request asked for. A caller can then
/// tell a name it never created from a version of a name it did.
pub fn framework_version_not_found_message(framework: &str, version: &str) -> String {
    format!(
        "{} version {version}",
        framework_not_found_message(framework)
    )
}

/// How this service states that the framework version a publish addressed holds no controls,
/// so there is nothing for a published framework to assess against.
///
/// The sentence names the version the request addressed and what to do about it, because the
/// caller's next call is the create of the control it is missing.
pub fn empty_framework_message(framework: &str, version: &str) -> String {
    format!(
        "Framework {framework} version {version} has no controls. Add at least one control \
         before publishing it"
    )
}

/// How this service states that the framework version a delete addressed is not empty yet.
///
/// `DeleteFramework`: "A framework in PENDING status must be empty (no control groups or
/// controls) before you delete it. Otherwise, you receive a ConflictException." Like every
/// other emptiness precondition this service words — a control group that still holds controls,
/// an environment that still holds projects — the sentence is fixed text: it names the kind of
/// child that blocks the delete and the remediation, which is the caller's next call, and
/// interpolates nothing from the request.
pub fn framework_not_empty_message() -> String {
    "Framework contains control groups. Delete all control groups before deleting the framework."
        .to_string()
}

/// How this service states that the environment already holds that framework version.
///
/// AWS's template for a resource that already exists, in the same form as the not-found one:
/// the fixed text naming the kind of resource and the state it is in, then the identity the
/// request addressed — for a framework its name together with its version, which is what every
/// framework operation names one by. The environment the request scoped the create to is not
/// named: it is a separate member of the same request, not part of the framework's identity.
pub fn framework_conflict_message(framework: &str, version: &str) -> String {
    format!("Framework already exists: {framework} version {version}")
}

/// How this service states that the control group a request named does not exist within the
/// framework version it named.
///
/// AWS's template for a resource that was not found: the fixed text naming the kind of
/// resource, then the identifier the request asked for. A control group, like a leaf control,
/// is identified by the framework it belongs to together with its own `controlId`, joined by a
/// literal slash, so both halves of that identity are named — the framework name and the
/// control id, each taken from the request.
pub fn control_group_not_found_message(framework: &str, control_id: &str) -> String {
    format!("Control group not found: {framework}/{control_id}")
}

/// How this service states, to a request that NAMES a control group as part of what it asks
/// about, that the framework version holds no group under the identifier it named.
///
/// Such a request — the group an update rewrites, the parent a create hangs a leaf control off —
/// names the group by the identifier it was created under, the framework and its version
/// selecting the version to look in rather than being part of what is missing, so the refusal
/// names that identifier alone. Only a READ of the group, whose answer would have CARRIED the
/// group, names it by the framework together with the identifier (see
/// [`control_group_not_found_message`]).
pub fn named_control_group_not_found_message(control_id: &str) -> String {
    format!("Control group not found: {control_id}")
}

/// How this service states that the framework version already holds a control group under
/// that identifier.
///
/// AWS's template for a resource that already exists, in the same form as the not-found one:
/// the fixed text naming the kind of resource, then the identifier from the request.
pub fn control_group_conflict_message(control_id: &str) -> String {
    format!("Control group already exists: {control_id}")
}

/// How this service states that the identifier a create named for a control group is longer
/// than the service allows.
///
/// AWS's template for a value outside a service limit: the member the request carried it in,
/// the limit it is held to, and the length that was submitted — the limit fixed text, the
/// length taken from the request, so a caller can see by how much it overshot.
pub fn control_group_id_too_long_message(length: usize) -> String {
    format!(
        "controlGroupId must be at most {MAX_CONTROL_GROUP_ID_LENGTH} characters (got {length})"
    )
}

/// Whether `control_id` carries a letter this service would have a node of a framework's
/// control tree identified in upper case.
///
/// An identifier a caller creates a control group OR a leaf control under follows the
/// convention AWS's own managed control identifiers are written in, which carries no lower-case
/// letter at all; the digits and the punctuation `ControlID` admits are unaffected, since
/// neither has a case.
pub fn control_id_is_lower_cased(control_id: &str) -> bool {
    control_id.chars().any(char::is_lowercase)
}

/// How this service states that the identifier a create named for a control group is not in
/// the case a control group's identifier is written in.
///
/// The sentence states the rule and why it holds, then names the member the request carried the
/// identifier in, the identifier itself, and the identifier as it would have to be written —
/// both taken from the request, so the caller can resend the same create with the value the
/// message spells out.
pub fn control_group_id_not_upper_case_message(control_id: &str) -> String {
    format!(
        "A new control group id must be upper case, as managed control ids are: controlId \
         \"{control_id}\" contains lower-case letters; use \"{}\"",
        control_id.to_uppercase()
    )
}

/// How this service states that a framework version holds as many control groups as it may.
pub fn control_group_quota_message(framework: &str, version: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_CONTROL_GROUPS_PER_FRAMEWORK} control \
         groups for framework {framework} version {version}. Review your quota and request an \
         increase if needed."
    )
}

/// How this service states that the control group a delete addressed still holds child
/// controls.
///
/// `DeleteControlGroup`: "The group must be empty (no child controls) before you delete it."
/// The sentence is fixed text — it names no value from the request — and states the
/// remediation, which is the caller's next call.
pub fn control_group_not_empty_message() -> String {
    "Control group contains controls. Delete all controls in the group first.".to_string()
}

/// How this service states that the leaf control a request named does not exist within the
/// framework version it named.
///
/// AWS's template for a resource that was not found: the fixed text naming the kind of
/// resource, then the identifier the request asked for. A control is identified by the
/// framework it belongs to together with its own `controlId`, joined by a literal slash, so
/// both halves of that identity are named — the framework name and the control id, each taken
/// from the request.
pub fn control_not_found_message(framework: &str, control_id: &str) -> String {
    format!("Control not found: {framework}/{control_id}")
}

/// How this service states that the framework version already holds a leaf control under that
/// identifier.
pub fn control_conflict_message(control_id: &str) -> String {
    format!("Control already exists: {control_id}")
}

/// How this service states that the identifier a create named for a leaf control is not in the
/// case a node of a framework's control tree is identified in.
///
/// The sentence states the rule and why it holds, then names the member the request carried the
/// identifier in, the identifier itself, and the identifier as it would have to be written —
/// both taken from the request, so the caller can resend the same create with the value the
/// message spells out. It is the leaf-control wording of
/// [`control_group_id_not_upper_case_message`].
pub fn control_id_not_upper_case_message(control_id: &str) -> String {
    format!(
        "A new control id must be upper case, as managed control ids are: controlId \
         \"{control_id}\" contains lower-case letters; use \"{}\"",
        control_id.to_uppercase()
    )
}

/// How this service states that the identifier a create named is already taken, within this
/// framework version, by a control GROUP.
///
/// A control group and a leaf control are two kinds of node of ONE control tree, so they are
/// identified out of one namespace: the sentence names the kind of node that holds the
/// identifier and the identifier the request named, so the caller knows to choose another.
pub fn control_group_holds_id_message(control_id: &str) -> String {
    format!("A control group with this id already exists: {control_id}")
}

/// How this service states that the identifier a create named is already taken, within this
/// framework version, by a LEAF control — the mirror of [`control_group_holds_id_message`]
/// across the one namespace the two kinds of node share.
pub fn control_holds_id_message(control_id: &str) -> String {
    format!("A control with this id already exists: {control_id}")
}

/// The identifier this service issues for the requirement of `control_id` that `requirement_id`
/// names — `None` when the submitted identifier is in none of the forms a requirement may be
/// named by.
///
/// A requirement is addressed WITHIN the control it belongs to — "findings, assessment results,
/// and remediation tasks reference the requirement by id"
/// (`smithy_query(query="doc",shape="Requirement",member="id")`) — so a requirement names one
/// sequence number of its control and this service issues it the identifier
/// `<controlId>-R<n>`. A caller may write that identifier in full, write the number alone as
/// `R<n>`, or join the two with a dot, and the letter's case is its own; anything else names no
/// requirement of the control and is not accepted (see
/// [`requirement_id_unsupported_form_message`]).
pub fn issued_requirement_id(control_id: &str, requirement_id: &str) -> Option<String> {
    // The number may be written on its own or after the control's own identifier, joined to it by
    // either separator.
    let numbered = requirement_id
        .strip_prefix(control_id)
        .and_then(|rest| rest.strip_prefix('-').or_else(|| rest.strip_prefix('.')))
        .unwrap_or(requirement_id);
    let digits = numbered
        .strip_prefix('R')
        .or_else(|| numbered.strip_prefix('r'))?;
    // `parse` alone would accept a sign, which no sequence number carries.
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number = digits.parse::<u32>().ok()?;
    // The sequence starts at the control's first requirement, so there is no number before it.
    (number > 0).then(|| format!("{control_id}-R{number}"))
}

/// The first requirement of `requirements` whose submitted identifier names no requirement of the
/// control `control_id` — `None` when every one of them does.
pub fn unsupported_requirement_id(control_id: &str, requirements: &[Requirement]) -> Option<String> {
    requirements
        .iter()
        .find(|requirement| issued_requirement_id(control_id, &requirement.id).is_none())
        .map(|requirement| requirement.id.clone())
}

/// The requirements of a control as this service STORES them: each under the identifier it issues
/// for it ([`issued_requirement_id`]) rather than under the shorthand the request may have written
/// it as.
///
/// "Findings, assessment results, and remediation tasks reference the requirement by id"
/// (`smithy_query(query="doc",shape="Requirement",member="id")`), so what a read reports and what
/// a decision addresses is the issued identifier — one requirement of one control has exactly one,
/// whichever of its accepted forms a caller wrote. An identifier naming no requirement of the
/// control is kept as written: whether it may be stored at all is the caller's question, answered
/// by [`unsupported_requirement_id`] before anything is stored.
pub fn issued_requirements(
    control_id: &str,
    requirements: Option<&Vec<Requirement>>,
) -> Option<Vec<Requirement>> {
    let issued: Vec<Requirement> = requirements
        .into_iter()
        .flatten()
        .map(|requirement| Requirement {
            id: issued_requirement_id(control_id, &requirement.id)
                .unwrap_or_else(|| requirement.id.clone()),
            description: requirement.description.clone(),
        })
        .collect();
    // "Absent when the control has none" (`Control$requirements`), so a request carrying an empty
    // list carries no requirements rather than a list of none: the control holds nothing to score
    // either way, and that is reported as the absent member.
    (!issued.is_empty()).then_some(issued)
}

/// The first two requirements of `requirements` that name the SAME requirement of the control
/// `control_id`, as (the earlier submitted identifier, the later one, the identifier they both
/// name) — `None` when every requirement in the list names a different one.
///
/// A requirement is addressed by the identifier this service issues for it
/// ([`issued_requirement_id`]), so two entries of one submitted list that issue the same
/// identifier are one requirement submitted twice, whatever the caller wrote them as. An entry
/// naming no requirement at all is passed over here: it is refused for its form instead.
pub fn colliding_requirements(
    control_id: &str,
    requirements: &[Requirement],
) -> Option<(String, String, String)> {
    let mut issued: BTreeMap<String, String> = BTreeMap::new();
    for requirement in requirements {
        let Some(canonical) = issued_requirement_id(control_id, &requirement.id) else {
            continue;
        };
        if let Some(first) = issued.get(&canonical) {
            return Some((first.clone(), requirement.id.clone(), canonical));
        }
        issued.insert(canonical, requirement.id.clone());
    }
    None
}

/// How this service states that a submitted requirement identifier names no requirement of the
/// control it was submitted for.
///
/// The sentence names the identifier the request carried and the control it was submitted for,
/// then spells the forms a requirement may be named by OUT, built from that control's own
/// identifier — the first two of the sequence, and the two shorthands with the identifier the
/// shorthand is stored as — so the caller can rewrite the entry from the message alone.
pub fn requirement_id_unsupported_form_message(control_id: &str, requirement_id: &str) -> String {
    format!(
        "Requirement id \"{requirement_id}\" on control \"{control_id}\" is not in a supported \
         form. Use \"{control_id}-R1\", \"{control_id}-R2\", ...; \"R1\" and \"{control_id}.R1\" \
         are also accepted and stored as \"{control_id}-R1\"."
    )
}

/// How this service states that two of the requirements a request carried for one control name
/// the same requirement of it.
///
/// The sentence names both identifiers as the request wrote them, the control they were
/// submitted for, and the identifier they both name ([`issued_requirement_id`]), then states
/// the rule — every value taken from the request and the identifier this service would issue.
pub fn duplicate_requirement_message(
    first: &str,
    second: &str,
    control_id: &str,
    requirement_id: &str,
) -> String {
    format!(
        "Requirements \"{first}\" and \"{second}\" on control \"{control_id}\" are both \
         requirement \"{requirement_id}\"; requirement ids must be unique within a control."
    )
}

/// How this service states that a framework version holds as many leaf controls as it may.
pub fn control_quota_message(framework: &str, version: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_CONTROLS_PER_FRAMEWORK} controls for \
         framework {framework} version {version}. Review your quota and request an increase if \
         needed."
    )
}

/// How this service states that a framework version a request would change has been published.
///
/// The sentence names the identity the request addressed — a framework's name together with its
/// version, which is what every framework operation names one by — the state it is in, and the
/// remediation, which is the caller's next call: another version to make the change in.
pub fn framework_published_message(framework: &str, version: &str) -> String {
    format!(
        "Framework {framework} version {version} is published and can no longer be edited. \
         Create a new version of the framework to make changes"
    )
}

/// How this service states that the framework version a delete addressed is still enabled in a
/// project.
///
/// `DeleteFramework`: "Before you delete a framework, you must disable it in every project
/// where it is enabled. Otherwise, you receive a ConflictException." The sentence names the
/// framework and the version the request addressed — the identity every framework operation
/// names one by — and states the remediation, which is the caller's next call.
pub fn framework_enabled_message(framework: &str, version: &str) -> String {
    format!(
        "Framework {framework} version {version} is currently enabled and must be disabled \
         before deletion"
    )
}

/// How this service states that a framework version a caller asked to enable has not been
/// published yet.
///
/// `PublishFramework`: "You can enable only ACTIVE frameworks on an environment", so a version
/// still in [`STATUS_PENDING`] cannot be enabled; the sentence names the identity the request
/// addressed and the publish that resolves it.
pub fn framework_not_published_message(framework: &str, version: &str) -> String {
    format!("Framework {framework} version {version} is not published. Publish it before enabling.")
}

/// How this service states that the environment a delete addressed still holds projects.
///
/// An environment is this service's root resource and a project is its child, and the delete
/// refuses rather than taking the children with it. The sentence is fixed text — it names no
/// value from the request — and states the remediation, which is the caller's next call.
pub fn environment_has_projects_message() -> String {
    "The environment has projects. Delete the environment's projects, then delete the \
     environment"
        .to_string()
}

/// How an assessment evaluates a leaf control, from what its create supplied.
///
/// A leaf control is always evaluated one of the ways `WorkflowType` declares — "how AWS
/// Assurance evaluates the control" (`Control$workflowType`) — so a request that named no
/// workflow is settled one rather than leaving the control unclassifiable. The default follows
/// what the control gives an assessment to work from: `CreateControlInput$workflowType` is "the
/// optional evaluation workflow type. When omitted and controlIntents are present, the service
/// defaults this to automated-scan" ([`DEFAULT_WORKFLOW_TYPE`], which "evaluates the
/// configuration of your AWS resources"), and a control classified by no intent has no resource
/// configuration to scan, so it is evaluated from the evidence documents a caller provides
/// ([`WORKFLOW_TYPE_FROM_DOCUMENTS`]).
pub fn workflow_type_of(
    workflow_type: Option<String>,
    control_intents: Option<&Vec<String>>,
) -> String {
    match workflow_type {
        Some(chosen) => chosen,
        None if control_intents.is_some_and(|intents| !intents.is_empty()) => {
            DEFAULT_WORKFLOW_TYPE.to_string()
        }
        None => WORKFLOW_TYPE_FROM_DOCUMENTS.to_string(),
    }
}

/// Whether a create asked for the scanning workflow without giving an assessment anything to
/// scan for.
///
/// `CreateControlInput$controlIntents`: "Supplying at least one intent makes the control eligible
/// for automated scanning" — so the scanning workflow ([`DEFAULT_WORKFLOW_TYPE`]) is the one a
/// control reaches BY being classified by intent, and asking for it while classifying the control
/// by none leaves nothing for an assessment to evaluate.
pub fn workflow_needs_a_control_intent(
    workflow_type: Option<&String>,
    control_intents: Option<&Vec<String>>,
) -> bool {
    workflow_type.is_some_and(|chosen| chosen == DEFAULT_WORKFLOW_TYPE)
        && control_intents.is_none_or(|intents| intents.is_empty())
}

/// How this service states that the workflow a create asked for has no control intent to scan
/// for.
///
/// The sentence names the member the request carried the workflow in and the workflow it asked
/// for, the member that would make it evaluable, and the workflow to ask for instead — the
/// workflow that evaluates a control from its documents alone
/// ([`WORKFLOW_TYPE_FROM_DOCUMENTS`]).
pub fn workflow_without_a_control_intent_message(workflow_type: &str) -> String {
    format!(
        "workflowType \"{workflow_type}\" needs at least one controlIntent; use \
         \"{WORKFLOW_TYPE_FROM_DOCUMENTS}\" for a control evaluated only from uploaded documents"
    )
}

/// How this service states that an environment holds as many frameworks as it may.
pub fn framework_quota_message(environment_id: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_FRAMEWORKS_PER_ENVIRONMENT} frameworks \
         for environment {environment_id}. Review your quota and request an increase if \
         needed."
    )
}

/// Whether `framework` names one of AWS's own MANAGED frameworks rather than a custom one.
///
/// `Framework$frameworkName`: "Names that begin with AWS: are reserved for AWS managed
/// frameworks", so a name under that prefix resolves to AWS's own catalogue — which no create
/// mints into ([`FRAMEWORK_TYPE_CUSTOM`]) and which this emulator publishes nothing in, so
/// there is never a managed framework for such a name to be.
pub fn names_a_managed_framework(framework: &str) -> bool {
    framework.starts_with(RESERVED_FRAMEWORK_NAME_PREFIX)
}

/// How this service states that another environment already carries the name a create
/// asked for.
///
/// The same template as every other already-exists refusal: the fixed text naming the kind of
/// resource and the state it is in, then the identifier the request asked for — here the
/// environment name the create supplied.
pub fn environment_name_conflict_message(name: &str) -> String {
    format!("Environment already exists: {name}")
}

/// How this service states that another environment already publishes its portal under
/// the domain prefix a create asked for.
///
/// The portal domain is an environment's other identifier — `EnvironmentLookup$domain` resolves
/// one by it — so the refusal names the kind of resource that already exists and the domain
/// prefix the create asked for, in the same template as the name conflict above.
pub fn domain_prefix_conflict_message(domain_prefix: &str) -> String {
    format!("Environment already exists: {domain_prefix}")
}

/// Whether `project` names the environment's own system-managed project rather than one a
/// caller may own.
///
/// The reserved name is matched without regard to case: AWS refuses a create under it in any
/// case, so an environment's project listing carries no case variant of it either, and a
/// caller cannot reach a writable project by re-casing the reserved name.
pub fn names_the_system_managed_project(project: &str) -> bool {
    project.eq_ignore_ascii_case(SYSTEM_MANAGED_PROJECT_NAME)
}

/// How this service states that the reserved project belongs to the environment itself.
///
/// The sentence is fixed text — it names no value from the request, because the only project
/// it is ever worded about is the one reserved name — and it states every operation the
/// reservation refuses, which is what tells a caller the project is not theirs to manage.
pub fn system_managed_project_message() -> String {
    format!(
        "The {SYSTEM_MANAGED_PROJECT_NAME} project is system-managed and cannot be created, \
         updated, or deleted."
    )
}

/// The filter names a resource filter's `name:value` token may be written under.
///
/// `ResourceFilter` is "a resource filter that uses AWS Resource Explorer query syntax"
/// (`smithy_query(query="shape",shape="ResourceFilter")`), whose query is whitespace-separated
/// tokens: free-form text, or one of Resource Explorer's filter names followed by `:` and the
/// values to match. These are those filter names, as Resource Explorer's search-query syntax
/// documents them; a token under any other name names a property nothing can be searched by,
/// and is refused (see [`forbidden_filter_token`]).
pub const RESOURCE_FILTER_NAMES: [&str; 8] = [
    "arn",
    "id",
    "region",
    "resourcetype",
    "service",
    "tag",
    "tag.key",
    "tag.value",
];

/// The first token of `filters` that names a property no resource filter may be written
/// under — `None` when every token of every filter is free-form text or one of
/// [`RESOURCE_FILTER_NAMES`].
///
/// A token is a run of non-whitespace characters. One carrying a `:` is a filter term, and
/// what precedes the first `:` is the name it filters on, with a leading `-` — Resource
/// Explorer's exclusion operator — belonging to the operator rather than to the name. A token
/// with no `:` is free-form text, which matches resources rather than naming a property, so
/// there is nothing in it to refuse.
pub fn forbidden_filter_token(filters: &[String]) -> Option<&str> {
    filters.iter().flat_map(|filter| filter.split_whitespace()).find(|token| {
        token.split_once(':').is_some_and(|(name, _)| {
            let name = name.strip_prefix('-').unwrap_or(name);
            !RESOURCE_FILTER_NAMES
                .iter()
                .any(|allowed| name.eq_ignore_ascii_case(allowed))
        })
    })
}

/// How this service states that a resource filter names a property it cannot filter on.
///
/// The sentence names the whole TOKEN the request carried — the name together with the values
/// written after it — because that is the part of the filter the caller has to rewrite, and
/// the rest is fixed text.
pub fn forbidden_filter_prefix_message(token: &str) -> String {
    format!("Forbidden filter prefix in token: {token}")
}

/// How this service states that this store holds as many environments as it may.
///
/// The limit is [`MAX_ENVIRONMENTS`], and the sentence names it so a caller can act on
/// the refusal from the message alone.
pub fn environment_quota_message() -> String {
    format!(
        "The request would exceed the quota of {MAX_ENVIRONMENTS} environments for this \
         account. Review your quota and request an increase if needed."
    )
}

/// How this service states that an environment holds as many projects as it may.
pub fn project_quota_message(environment_id: &str) -> String {
    format!(
        "The request would exceed the quota of {MAX_PROJECTS_PER_ENVIRONMENT} projects for \
         environment {environment_id}. Review your quota and request an increase if needed."
    )
}

/// How this service states that an environment may be scoped to organizational units
/// only when it evaluates an organization.
///
/// `CreateEnvironmentInput$organizationalUnitIds`: "Only valid when the environment scope
/// is ORGANIZATION."
pub fn organizational_unit_scope_message() -> String {
    format!(
        "organizationalUnitIds is valid only when environmentScope is \
         {ORGANIZATION_ENVIRONMENT_SCOPE}."
    )
}

/// The first Region `regions` names more than once — `None` when the list names each Region
/// it carries exactly once.
///
/// `RegionList` is "The AWS Regions in scope for evaluation", and AWS refuses a scope that
/// names one of them twice: naming a Region a second time adds nothing to the set of accounts
/// and Regions evaluated, so the service treats the repeat as invalid input rather than
/// collapsing it, and answers the refusal below. The model constrains only how LONG the list
/// may be (`smithy_query(query="shape",shape="RegionList")`: `length ..50`), so this is the
/// service rule that holds beyond the boundary walk — the same kind of rule as the scope
/// combination `organizational_unit_scope_message` words. A Region code has one canonical
/// spelling (`smithy_query(query="shape",shape="AwsRegion")`: "An AWS Region code, such as
/// aa-example-3"), so two entries name the same Region when they are the same string.
pub fn duplicate_region(regions: &[String]) -> Option<&str> {
    let mut seen: ::std::collections::BTreeSet<&str> = ::std::collections::BTreeSet::new();
    regions
        .iter()
        .find(|region| !seen.insert(region.as_str()))
        .map(String::as_str)
}

/// How this service states that a Region is named twice in an environment's evaluation scope.
///
/// The sentence follows this service's refusal template — the fixed text naming what is wrong,
/// then the value the request carried: the Region it repeated, which is the part of the list
/// the caller has to rewrite.
pub fn duplicate_region_message(region: &str) -> String {
    format!("Duplicate region in scope: {region}")
}

/// The confirmation a `DeleteProject` answers with.
///
/// `DeleteProjectOutput$message` is "A human-readable confirmation message describing the
/// deletion result", so it names the project this call removed. A repeat of the call finds
/// no project of that name to remove and is answered as a project that is not found, so
/// this confirmation is only ever worded about a project that existed.
///
/// The wording is the same template the refusals above follow: the fixed text naming the kind
/// of resource and the state the call left it in, then the identifier the request asked for.
pub fn project_deleted_message(project: &str) -> String {
    format!("Project deleted: {project}")
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsAssuranceAssuranceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsAssuranceAssuranceState>)
}
