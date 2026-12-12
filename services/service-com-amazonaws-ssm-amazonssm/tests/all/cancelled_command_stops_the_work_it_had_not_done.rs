// SPDX-License-Identifier: CC0-1.0

//! Cancelling a command STOPS the work its script had not done, in the guest of the node it was
//! running on — driven end to end with Systems Manager, Amazon EC2 and IAM on one engine.
//!
//! THE RULE: an invocation's run lasts as long as the script states it takes — "In Progress:
//! The command has been sent to the managed node but hasn't reached a terminal state"
//! (`CommandInvocation$StatusDetails`) is what it reports while a wait of that script is still
//! running — so what the script writes after a wait is on the node once the run has reached
//! that wait and not before, and "attempts to cancel the command specified by the Command ID"
//! (`CancelCommand`) stops the work the script had not got to: that write never happens. What
//! the script had already written is work that was done, and a cancel does not take it back.
//!
//! The rows span what the rule generalises over: how many waits the script takes before it
//! writes, whether the cancel lands while it is waiting or after the whole run is over, and the
//! control that cancels nothing at all — whose every write does land, which is what tells a
//! cancellation that reached the work from one that only renamed the invocation's status.
//!
//! Every case goes through the front door a client uses: `AmazonSSM.SendCommand`,
//! `AmazonSSM.CancelCommand` and `AmazonSSM.GetCommandInvocation` over `awsJson1_1`, with the
//! instance launched over EC2's `ec2Query` wire. What the node holds afterwards is read the only
//! way a client can read it — by sending another command that names those paths — so what is
//! asserted is what the machine really holds.
//!
//! Nothing here sleeps for a span or asserts on elapsed time: a case LOOKS AGAIN until the
//! status it waits for is reported, or until the file it waits for is on the node, up to a
//! deadline far longer than any span the emulator owes.

use std::time::{Duration, Instant};

use serde_json::json;

use super::ec2_instance_managed_nodes::{Emulator, REGION};
use super::run_command_in_the_guest::{finish_due, finished, node, send};

/// A wait no case gets to the end of: longer than the whole suite takes, so a cancel that lands
/// while the script is waiting is never racing the end of the run.
const A_LONG_WAIT: &str = "sleep 300";

/// A wait every case DOES get past, for the writes that have to land: short enough that a case
/// reaches them, and never asserted on as a span — a case looks again until the write is there.
const A_SHORT_WAIT: &str = "sleep 1";

/// How long a case looks for the node to hold what a run owes it. Far longer than any span this
/// service owes, so the case is decided by what the node holds rather than by how fast the host
/// runs.
const HOLDS_DEADLINE: Duration = Duration::from_secs(120);

/// How long a case waits before it looks at the node again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row: the script sent, whether the cancel lands while its wait is still running, and the
/// paths the node must hold and must not hold afterwards.
struct Row {
    case: &'static str,
    /// The lines the command carries.
    script: Vec<String>,
    /// Whether this row cancels the command at all.
    cancels: bool,
    /// The status the invocation must end in.
    ends_in: &'static str,
    /// The paths the node must hold once the invocation has ended.
    holds: Vec<String>,
    /// ... and the ones it must not.
    holds_not: Vec<String>,
}

/// The path a row writes under `name`.
fn path(case: &str, name: &str) -> String {
    format!("/var/tmp/{case}-{name}")
}

/// The line that writes [`path`].
fn writes(case: &str, name: &str) -> String {
    format!("echo written > {}", path(case, name))
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one-wait",
            script: vec![
                writes("one-wait", "before"),
                A_LONG_WAIT.to_string(),
                writes("one-wait", "after"),
            ],
            cancels: true,
            ends_in: "Cancelled",
            holds: vec![path("one-wait", "before")],
            holds_not: vec![path("one-wait", "after")],
        },
        Row {
            case: "two-waits",
            script: vec![
                writes("two-waits", "before"),
                A_LONG_WAIT.to_string(),
                writes("two-waits", "between"),
                A_LONG_WAIT.to_string(),
                writes("two-waits", "after"),
            ],
            cancels: true,
            ends_in: "Cancelled",
            holds: vec![path("two-waits", "before")],
            holds_not: vec![
                path("two-waits", "between"),
                path("two-waits", "after"),
            ],
        },
        // A script that states no time at all is over as it is performed, so a cancel reaching
        // its invocation stops no work: what it wrote is on the node and stays there.
        Row {
            case: "no-wait",
            script: vec![writes("no-wait", "only")],
            cancels: true,
            ends_in: "Cancelled",
            holds: vec![path("no-wait", "only")],
            holds_not: Vec::new(),
        },
        // The control: nothing cancels this one, so the run reaches the write after its wait and
        // the node holds both.
        Row {
            case: "not-cancelled",
            script: vec![
                writes("not-cancelled", "before"),
                A_SHORT_WAIT.to_string(),
                writes("not-cancelled", "after"),
            ],
            cancels: false,
            ends_in: "Success",
            holds: vec![
                path("not-cancelled", "before"),
                path("not-cancelled", "after"),
            ],
            holds_not: Vec::new(),
        },
    ]
}

/// RULE over the whole table: a cancel stops the writes its script had not reached, leaves the
/// ones it had made, and the command nothing cancelled makes every one of them.
#[tokio::test]
async fn a_cancel_stops_the_writes_its_script_had_not_reached() {
    let emulator = Emulator::new();
    let instance = node(&emulator, "the cancellation table", "cancelled-work-role").await;

    let rows = rows();
    let mut sent: Vec<String> = Vec::new();
    for row in &rows {
        let lines: Vec<&str> = row.script.iter().map(String::as_str).collect();
        let command_id = send(&emulator, row.case, &instance, &lines).await;
        if row.cancels {
            cancel(&emulator, row.case, &command_id, &instance).await;
        }
        sent.push(command_id);
    }

    for (row, command_id) in rows.iter().zip(&sent) {
        let answered = finished(&emulator, row.case, command_id, &instance).await;
        assert_eq!(
            answered["Status"].as_str(),
            Some(row.ends_in),
            "case {:?}: expected the invocation to end {:?}, got {answered}",
            row.case,
            row.ends_in
        );
        let held = held(&emulator, row.case, &instance, &row.holds, &row.holds_not).await;
        for path in &row.holds {
            assert!(
                held.contains(path),
                "case {:?}: expected the node to hold {path:?} \u{2014} work the script had \
                 done \u{2014} got {held:?}",
                row.case
            );
        }
        for path in &row.holds_not {
            assert!(
                !held.contains(path),
                "case {:?}: expected {path:?} never to be written \u{2014} the cancel stopped \
                 that work \u{2014} got {held:?}",
                row.case
            );
        }
    }
}

/// RULE: the writes a run had already reached are work that was DONE, so they are on the node
/// before the run ends and a cancel of what is left does not take them back.
///
/// The one case that watches a run reach a write while it is still running: it looks again until
/// the node holds what the script wrote after its first wait, cancels then, and reads the node
/// once more.
#[tokio::test]
async fn a_write_a_run_had_already_reached_survives_its_cancel() {
    let case = "the write already made";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "reached-work-role").await;
    let (early, middle, late) = (
        path("reached", "early"),
        path("reached", "middle"),
        path("reached", "late"),
    );
    let command_id = send(
        &emulator,
        case,
        &instance,
        &[
            &writes("reached", "early"),
            A_SHORT_WAIT,
            &writes("reached", "middle"),
            A_LONG_WAIT,
            &writes("reached", "late"),
        ],
    )
    .await;

    // The CONDITION this waits on: the write the script made after its first wait being on the
    // node. The run is still going — its long wait is nowhere near over — so this is the run
    // reaching a write rather than the run ending.
    let deadline = Instant::now() + HOLDS_DEADLINE;
    let mut held_now: Vec<String> = Vec::new();
    while Instant::now() < deadline {
        held_now = held(
            &emulator,
            case,
            &instance,
            ::std::slice::from_ref(&early),
            ::std::slice::from_ref(&middle),
        )
        .await;
        if held_now.contains(&middle) {
            break;
        }
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        held_now.contains(&middle),
        "case {case:?}: expected the node to hold {middle:?} once the run had reached it, got \
         {held_now:?}"
    );

    cancel(&emulator, case, &command_id, &instance).await;
    let answered = finished(&emulator, case, &command_id, &instance).await;
    assert_eq!(
        answered["Status"].as_str(),
        Some("Cancelled"),
        "case {case:?}: expected the cancelled invocation to end Cancelled, got {answered}"
    );
    let held_after = held(
        &emulator,
        case,
        &instance,
        &[early.clone(), middle.clone()],
        ::std::slice::from_ref(&late),
    )
    .await;
    for path in [&early, &middle] {
        assert!(
            held_after.contains(path),
            "case {case:?}: expected {path:?} to survive the cancel, got {held_after:?}"
        );
    }
    assert!(
        !held_after.contains(&late),
        "case {case:?}: expected {late:?} never to be written \u{2014} the cancel stopped that \
         work \u{2014} got {held_after:?}"
    );
}

/// Cancel `command_id` on `instance` and assert the cancel is served.
async fn cancel(emulator: &Emulator, case: &str, command_id: &str, instance: &str) {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "CancelCommand",
            &json!({"CommandId": command_id, "InstanceIds": [instance]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the cancel must be served, got {status}: {answered}"
    );
}

/// Which of `paths` the node's own storage holds, read the only way a client can read it: by
/// sending a command that names each of them.
///
/// `ls` writes the path it was given back when the machine holds it and reports it on standard
/// error when it does not, so what the invocation reports on standard output is the set of paths
/// the node holds. `absent` are named in the same script, so one read answers for every path a
/// case asks about.
async fn held(
    emulator: &Emulator,
    case: &str,
    instance: &str,
    present: &[String],
    absent: &[String],
) -> Vec<String> {
    let script: Vec<String> = present
        .iter()
        .chain(absent)
        .map(|path| format!("ls {path}"))
        .collect();
    let lines: Vec<&str> = script.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &lines).await;
    // This read's own script states no time at all, so its run is over as the send goes
    // through: the span the clock owes its move off `Pending` is moved to now rather than waited
    // out, the way every suite of this slice moves an owed instant.
    finish_due(emulator, &command_id);
    let answered = finished(emulator, case, &command_id, instance).await;
    answered["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}
