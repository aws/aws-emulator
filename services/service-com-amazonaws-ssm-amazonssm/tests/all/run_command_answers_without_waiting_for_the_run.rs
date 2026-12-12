// SPDX-License-Identifier: CC0-1.0

//! What a run the SEND DID NOT WAIT FOR comes to, once it ends.
//!
//! RULE under test: Run Command is answered on the COMMAND it recorded, never on the agent's run
//! of it — a send answers with the command `Pending` ("the command hasn't been sent to any
//! managed nodes", `CommandInvocation$StatusDetails`) and a client learns what the script did by
//! READING the invocation. So a script still running when the send has spent the span it waits
//! for its deliveries is not lost and is not guessed at: what that run comes to is recorded on
//! the invocation when it ends, and `GetCommandInvocation` then reports that step's exit code and
//! the two streams it wrote — while a run that reports nothing back leaves the invocation waiting
//! rather than reporting an exit code no plugin produced.
//!
//! The rows span what the rule generalises over: what the run comes to — a script that succeeded,
//! a script that ended on a non-zero exit code, several lines on a stream, and a run that answered
//! nothing at all.
//!
//! The command and every observation go through the front door: `AmazonSSM.SendCommand` and
//! `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the node launched over Amazon EC2's
//! `ec2Query` wire. What each case supplies of its own is the RUN — a test cannot ask a guest to
//! spend an unbounded span, and the run is the one thing this rule is about — handed to the seam
//! the send hands its unfinished runs to (`state::command_deliveries::FinishingDelivery`).

use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use service_com_amazonaws_ec2_amazonec2::state::GuestRun;
use service_com_amazonaws_ssm_amazonssm::state::command_deliveries::{
    record_finishing_deliveries, FinishingDelivery,
};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::send;

/// The step of `AWS-RunShellScript` a Linux node runs, which is what `PluginName` reports.
const LINUX_STEP: &str = "aws:runShellScript";

/// The script every case sends. What it says decides no assertion below — each case supplies the
/// run itself — so it is the plainest script there is.
const SCRIPT: &[&str] = &["echo sent"];

/// How long a case looks for the invocation to report what the run came to: far longer than the
/// span the clock owes an invocation's move off `Pending` after the agent took the command
/// (`state::commands::INVOCATION_COMPLETES_AFTER`).
const REPORT_DEADLINE: Duration = Duration::from_secs(60);

/// How often it looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long a case that expects NO report keeps looking. Deliberately LONGER than the span the
/// clock owes an invocation's move off `Pending` after its agent took the command
/// (`state::commands::INVOCATION_COMPLETES_AFTER`, 3 s) and than the end a recorded run is owed
/// at (`run_finishes_at`): a run that HAD been recorded reports its own status inside this
/// window, so an invocation still waiting at the end of it is one nothing was recorded for.
const QUIET_WINDOW: Duration = Duration::from_secs(6);

/// How long a case holds the node's GUEST down: longer than the case itself takes, so the only
/// run that ever answers anything for the invocation is the one the case supplies.
const GUEST_STAYS_DOWN: Duration = Duration::from_secs(3_600);

/// One row: what the agent's run comes to, and what the invocation reports once it has.
struct Row {
    case: &'static str,
    /// What the run hands back — `None` for a run that answered nothing at all.
    answered: Option<GuestRun>,
    /// The `CommandInvocationStatus` and `StatusDetails` the invocation then reports, or `None`
    /// for a run nothing is reported for, which leaves the invocation waiting.
    reported: Option<(&'static str, &'static str)>,
    /// The exit code `ResponseCode` reports, where the run left one.
    response_code: Option<i64>,
    /// What `StandardOutputContent` and `StandardErrorContent` report.
    output: &'static str,
    errors: &'static str,
}

/// The run of a script that wrote `output` on standard output, `errors` on standard error and
/// exited with `status`.
fn ran(output: &[&str], errors: &[&str], status: i32) -> Option<GuestRun> {
    Some(GuestRun {
        output: output.iter().map(|line| (*line).to_string()).collect(),
        errors: errors.iter().map(|line| (*line).to_string()).collect(),
        status,
        output_ends_with_newline: !output.is_empty(),
        errors_end_with_newline: !errors.is_empty(),
        took: Duration::ZERO,
        // This run states no time at all, so it left nothing to write on the node later
        // (`state::command_guest_writes`).
        staged: Vec::new(),
    })
}

/// RULE: what a run the send did not wait for comes to is recorded on its invocation when the run
/// ends, whatever it comes to — and a run that answers nothing leaves the invocation waiting.
#[tokio::test]
async fn a_run_the_send_did_not_wait_for_is_reported_when_it_ends() {
    let rows = vec![
        Row {
            case: "a script that succeeded",
            answered: ran(&["hello from the guest"], &[], 0),
            reported: Some(("Success", "Success")),
            response_code: Some(0),
            output: "hello from the guest\n",
            errors: "",
        },
        Row {
            case: "a script that ended on a non-zero exit code",
            answered: ran(&[], &["sh: nosuchthing: command not found"], 127),
            reported: Some(("Failed", "Failed")),
            response_code: Some(127),
            output: "",
            errors: "sh: nosuchthing: command not found\n",
        },
        Row {
            case: "a script that wrote several lines on both streams",
            answered: ran(&["first", "second"], &["warned", "warned again"], 0),
            reported: Some(("Success", "Success")),
            response_code: Some(0),
            output: "first\nsecond\n",
            errors: "warned\nwarned again\n",
        },
        Row {
            case: "a run that answered nothing at all",
            answered: None,
            // Nothing came back for this invocation to report, so it keeps waiting for the step
            // it is running rather than reporting an exit code no plugin produced.
            reported: None,
            response_code: None,
            output: "",
            errors: "",
        },
    ];
    for row in rows {
        let emulator = Emulator::new();
        let instance = node(&emulator, row.case, "finishing-run-role").await;
        // The node's guest stays DOWN for the whole case: a send to it leaves its delivery owed
        // and every run this emulator performs for it answers nothing, so what the invocation
        // ends up reporting is the run the case supplies and nothing else.
        emulator.guest_not_up_for(&instance, GUEST_STAYS_DOWN);
        let command = send(&emulator, row.case, &instance, SCRIPT).await;
        // The run this send did not wait for, held on its own thread until this case lets it end.
        let (release, held) = mpsc::channel::<()>();
        let answered = row.answered.clone();
        let run = ::tokio::task::spawn_blocking(move || {
            held.recv().expect("the case releases the run it is holding");
            answered
        });
        record_finishing_deliveries(
            emulator.engine(),
            &emulator.callback(),
            REGION,
            vec![FinishingDelivery {
                command_id: command.clone(),
                instance_id: instance.clone(),
                plugin_name: LINUX_STEP.to_string(),
                due_at: SystemTime::now(),
                log_group: None,
                run,
            }],
        );
        release
            .send(())
            .expect("the thread the run is held on is still waiting");
        let Some((status, status_details)) = row.reported else {
            let last = stayed_waiting(&emulator, row.case, &command, &instance).await;
            assert_eq!(
                last["Status"].as_str(),
                Some("Pending"),
                "case {:?}: an invocation nothing reported back for keeps waiting for its \
                 agent, got {last}",
                row.case
            );
            assert_eq!(
                last["ResponseCode"].as_i64(),
                Some(-1),
                "case {:?}: an invocation nothing reported back for has no exit code to \
                 report, got {last}",
                row.case
            );
            assert_eq!(
                last["StandardOutputContent"].as_str(),
                Some(""),
                "case {:?}: and nothing written on either stream, got {last}",
                row.case
            );
            continue;
        };
        let reported = reported_as(&emulator, row.case, &command, &instance, status).await;
        assert_eq!(
            reported["StatusDetails"].as_str(),
            Some(status_details),
            "case {:?}: expected StatusDetails {status_details:?}, got {reported}",
            row.case
        );
        assert_eq!(
            reported["PluginName"].as_str(),
            Some(LINUX_STEP),
            "case {:?}: expected the step the run performed, got {reported}",
            row.case
        );
        assert_eq!(
            reported["StandardOutputContent"].as_str(),
            Some(row.output),
            "case {:?}: expected the run's standard output {:?}, got {reported}",
            row.case,
            row.output
        );
        assert_eq!(
            reported["StandardErrorContent"].as_str(),
            Some(row.errors),
            "case {:?}: expected the run's standard error {:?}, got {reported}",
            row.case,
            row.errors
        );
        if let Some(response_code) = row.response_code {
            assert_eq!(
                reported["ResponseCode"].as_i64(),
                Some(response_code),
                "case {:?}: expected ResponseCode {response_code}, got {reported}",
                row.case
            );
        }
    }
}

/// Launch an instance that becomes a managed node and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Read the invocation `GetCommandInvocation` reports for `command` on `instance`.
async fn read(emulator: &Emulator, case: &str, command: &str, instance: &str) -> Value {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "GetCommandInvocation",
            &json!({"CommandId": command, "InstanceId": instance}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read must be served, got {status}: {answered}"
    );
    answered
}

/// Look again until the invocation reports `status`, and answer what it reported then.
///
/// A poll for the CONDITION: the move the clock owes an invocation whose agent has taken the
/// command falls due at its own instant, so this waits for the report rather than for a span of
/// this host's clock.
async fn reported_as(
    emulator: &Emulator,
    case: &str,
    command: &str,
    instance: &str,
    status: &str,
) -> Value {
    let deadline = Instant::now() + REPORT_DEADLINE;
    let mut last = Value::Null;
    while Instant::now() < deadline {
        last = read(emulator, case, command, instance).await;
        if last["Status"].as_str() == Some(status) {
            return last;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: the invocation never reported {status:?}; last read {last}")
}

/// Look again for the whole of [`QUIET_WINDOW`] and answer the last read, requiring the
/// invocation to have reached no terminal status in any of those looks — a window that OUTLASTS
/// the span a recorded run's own status would have been reported inside.
async fn stayed_waiting(emulator: &Emulator, case: &str, command: &str, instance: &str) -> Value {
    /// The `CommandInvocationStatus` values that are terminal, from the modelled enum
    /// (`smithy_query(query="shape",shape="CommandInvocationStatus")` — the ones
    /// `CommandInvocation$StatusDetails` documents as final).
    const TERMINAL: &[&str] = &["Success", "Cancelled", "Failed", "TimedOut"];

    let until = Instant::now() + QUIET_WINDOW;
    let mut last = Value::Null;
    while Instant::now() < until {
        last = read(emulator, case, command, instance).await;
        let status = last["Status"].as_str().unwrap_or_default();
        assert!(
            !TERMINAL.contains(&status),
            "case {case:?}: a run that reported nothing back must leave the invocation waiting, \
             got {last}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    last
}
