// SPDX-License-Identifier: CC0-1.0

//! THE END OF A TEARDOWN, AS A CLIENT THAT ONLY POLLS IS TOLD IT — at the cadence such a
//! client polls at.
//!
//! `DeleteDirectory` answers a `DirectoryId` and no status, so the only signal a
//! delete-and-wait client has is what the reporting read SCOPED by that id answers: the stage
//! the teardown has reached while its chain runs, and the modelled not-found refusal once that
//! chain has run out and the account holds no directory under the id. The stages after the call
//! are owed to the CLOCK, and this suite grades what the clock owes as a reader is TOLD it:
//!
//! RULE: the chain a delete owes runs out the spans this service publishes after the CALL that
//! ordered it, and each stage of it is reported as reached at the instant its leg fell DUE —
//! never at the instant of the look. So a client whose probes are seconds or minutes apart (the
//! cadence a waiter polls a delete at, not the milliseconds a test can poll at) reads the END of
//! the teardown on its first probe after those spans, however late that probe lands — the
//! modelled not-found refusal — while a probe taken inside the chain reads the stage the
//! clock had already made due then, and reading again moves neither the answer nor the instant.
//!
//! Why the clock is SUPPLIED here rather than waited for: the materialisation seam every
//! reporting operation of this service calls takes the instant it materialises FOR
//! (`state::ComAmazonawsDirectoryserviceDirectoryservice20150416State::advance_clock`), so every
//! probe cadence below — up to a probe taken a whole day after the delete — is graded without a
//! test sleeping for one and without any case depending on how fast the host runs. Everything
//! else is the client's own path: the create, the delete and the reads are the modelled
//! operations, over the wire.
//!
//! Neighbours, so no rule is pinned twice: `stage_settles_at_a_clients_poll_cadence` owns this
//! same cadence rule for the chain a CREATE owes, `delete_and_wait_poll` owns what such a
//! client's poll settles on when it polls as fast as it can, and `directory_deletion` owns what
//! a teardown takes with it. What is this suite's own is the CADENCE of the teardown: that the
//! settled end — and the refusal contrast that goes with it — is what a probe taken LATE is
//! told, off the stored record, with the instant each leg really fell due.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_directoryservice_directoryservice_20150416::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::directory_deletion::{delete, does_not_exist, invalid_directory_ids, refused_with};
use crate::directory_lifecycle::{call, emulator_on, minimal_create, ok, string, STAGE_ACTIVE};
use crate::microsoft_ad::minimal_microsoft_ad;

/// How far apart two instants the wire reports in seconds may be and still count as the same
/// instant: the wire carries a timestamp as seconds with a fraction, and the instants this
/// suite computes go through that same `f64`, so the comparison is made to the millisecond
/// rather than bit for bit.
const SAME_INSTANT: f64 = 1e-3;

/// The slack a look computed from a reported instant is taken with: the wire carries an instant
/// truncated to the millisecond, so an offset added to the instant the record reports lands just
/// BEFORE the one it stands for. One millisecond later keeps a look that is meant to land ON a
/// leg's due instant on the due side of it, and is far inside every span of the chain, so no row
/// is turned into another row by it.
const WIRE_RESOLUTION: Duration = Duration::from_millis(1);

/// How far before a leg's due instant the row that looks "a moment before" it looks: wide enough
/// that [`WIRE_RESOLUTION`] cannot tip the look over the due instant, and far inside the leg.
const A_MOMENT: Duration = Duration::from_millis(10);

/// The cadence a client's waiter polls a delete at: looks spaced far wider than any span the
/// teardown chain publishes, which is the cadence its end has to be settled for. Twenty seconds
/// stands for it, as a waiter's interval rather than as a span of this service.
const WAITER_INTERVAL: Duration = Duration::from_secs(20);

/// Two looks taken far later than any span this service publishes, so an answer that depends on
/// the instant of the LOOK cannot pass for one that depends on when a leg fell due.
const AN_HOUR: Duration = Duration::from_secs(60 * 60);
const A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Well-formed `DirectoryId`s (`^d-[0-9a-f]{10}$`) no directory of this account is ever minted
/// under, so each one reaches a read as an id the account was NEVER issued. Varied along their
/// digits, so no case can pass by matching one value.
const NEVER_ISSUED: [&str; 4] = ["d-0000000000", "d-ffffffffff", "d-1234abcdef", "d-a0b1c2d3e4"];

/// When the whole chain a delete owes has run out: one leg while what the directory was given is
/// released, then one in which the record of the directory that has reached the terminal stage is
/// still reported. Read off the service's own published spans, so the table states the rule and
/// not a clock reading.
fn chain_runs_out() -> Duration {
    state::DIRECTORY_DELETING_SPAN.saturating_add(state::DIRECTORY_DELETED_SPAN)
}

/// When the chain a CREATE owes has run out, which every case settles before it deletes: a client
/// deletes a directory it has seen in service.
fn create_runs_out() -> Duration {
    state::DIRECTORY_REQUESTED_SPAN.saturating_add(state::DIRECTORY_BUILD_SPAN)
}

/// What a look at the id has to be told.
#[derive(Debug)]
enum Told {
    /// The account still holds the record, reported in this stage, which the chain reached this
    /// long after the delete.
    Stage(&'static str, Duration),
    /// The page is SERVED and reports nothing under the id: the END of the teardown, which is
    /// what a delete-and-wait client's poll settles on.
    Nothing,
}

/// One probe of the table: when a client's poll looks, and what the record has to tell it.
struct Probe {
    case: &'static str,
    /// How long after the delete the look is taken.
    at: Duration,
    /// What that look has to be told.
    told: Told,
}

/// The probes the rule is graded over: one taken at the delete's own instant, one just inside the
/// first leg, one exactly as that leg falls due, one inside the leg after it, one exactly as the
/// whole chain runs out, one at the interval a client's waiter looks again at, and two taken long
/// after everything was due.
fn probes() -> Vec<Probe> {
    vec![
        Probe {
            case: "a look at the delete's own instant",
            at: Duration::ZERO,
            told: Told::Stage(state::STAGE_DELETING, Duration::ZERO),
        },
        Probe {
            case: "a look a moment before the first leg falls due",
            at: state::DIRECTORY_DELETING_SPAN.saturating_sub(A_MOMENT),
            told: Told::Stage(state::STAGE_DELETING, Duration::ZERO),
        },
        Probe {
            case: "a look the instant the first leg falls due",
            at: state::DIRECTORY_DELETING_SPAN,
            told: Told::Stage(state::STAGE_DELETED, state::DIRECTORY_DELETING_SPAN),
        },
        Probe {
            case: "a look inside the leg the record is still reported in",
            at: state::DIRECTORY_DELETING_SPAN
                .saturating_add(state::DIRECTORY_DELETED_SPAN / 2),
            told: Told::Stage(state::STAGE_DELETED, state::DIRECTORY_DELETING_SPAN),
        },
        Probe {
            case: "a look the instant the chain runs out",
            at: chain_runs_out(),
            told: Told::Nothing,
        },
        Probe {
            case: "a waiter's next look after the delete",
            at: WAITER_INTERVAL,
            told: Told::Nothing,
        },
        Probe {
            case: "a look an hour after the delete",
            at: AN_HOUR,
            told: Told::Nothing,
        },
        Probe {
            case: "a look a day after the delete",
            at: A_DAY,
            told: Told::Nothing,
        },
    ]
}

/// The creates whose directories are deleted here, each with a minimal well-formed body: the rule
/// belongs to the CHAIN a delete owes rather than to one directory type, so every type is graded
/// over the same probes.
fn creates(name: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "a Managed Microsoft AD",
            "CreateMicrosoftAD",
            minimal_microsoft_ad(name),
        ),
        ("a Simple AD", "CreateDirectory", minimal_create(name)),
    ]
}

/// This service and the engine it holds its records in: a store of its own per case, so the
/// instant one case materialises its chain for cannot reach another case's record.
fn service_with_its_store() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    (emulator_on(Arc::clone(&engine)), engine)
}

/// Materialise, for the store behind `engine`, everything the clock owes at `at` — the one seam
/// every reporting operation of this service calls, handed the instant a client's probe lands at
/// instead of the instant this test runs at.
fn clock_reaches(engine: &engine::InMemoryEngine, at: SystemTime) {
    state::service_state(engine)
        .expect("the in-memory engine carries this service's store")
        .lock()
        .advance_clock(at);
}

/// One look at `DescribeDirectories` filtered by the one id: the description the page reports
/// under it, or `None` once the account holds no directory under it, which that read states with
/// the modelled not-found refusal.
async fn look(router: &MultiServiceRouter, directory_id: &str, case: &str) -> Option<Value> {
    let (status, answered) = call(
        router,
        "DescribeDirectories",
        json!({ "DirectoryIds": [directory_id] }),
    )
    .await;
    if status == 400 {
        assert_eq!(
            answered["__type"],
            json!("EntityDoesNotExistException"),
            "case {case:?}: expected the modelled not-found refusal for an id the account holds \
             no directory under, got {answered}"
        );
        return None;
    }
    assert_eq!(
        status, 200,
        "case {case:?}: expected the read of {directory_id} to be served or refused as absent, \
         got {status} with {answered}"
    );
    let page: Vec<Value> = answered["DirectoryDescriptions"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a served page of descriptions, got {answered}")
        });
    assert!(
        page.len() <= 1,
        "case {case:?}: expected a read filtered by one id to report at most that one directory, \
         got {page:?}"
    );
    page.into_iter().next()
}

/// A timestamp member of a description, in the seconds the wire carries it in.
fn instant(described: &Value, member: &str, case: &str) -> f64 {
    described[member]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} timestamp, got {described}"))
}

/// RULE: a delete-and-wait client is told the stage the CLOCK had already made due at the instant
/// of its look, reported as reached at the instant that leg fell due — so its first probe after
/// the chain the delete owes has run out reads the END of the teardown, whatever cadence it polls
/// at, and a later probe reads the same thing.
///
/// The rows differ along what the rule generalises over: which create persisted the directory the
/// delete takes away (two directory types), and how far after the delete the look is taken — at
/// the delete's own instant, inside each leg of the chain, exactly as each leg falls due, at the
/// interval a client's waiter looks again at, and an hour and a day later.
#[tokio::test]
async fn a_poll_after_a_delete_is_told_the_end_of_the_teardown_however_late_it_looks() {
    for (index, probe) in probes().into_iter().enumerate() {
        for (kind, operation, body) in creates(&format!("gone{index}.sim2real.test")) {
            let case = &format!("{kind}, {}", probe.case);
            let (router, engine) = service_with_its_store();

            // A control directory of the same store, created first and never deleted, so what a
            // look below is told is about the deleted id rather than about the account emptying.
            let control = ok(
                &router,
                "CreateDirectory",
                minimal_create(&format!("control{index}.sim2real.test")),
                case,
            )
            .await;
            let control = string(&control, "DirectoryId", case);

            let answered = ok(&router, operation, body, case).await;
            let directory_id = string(&answered, "DirectoryId", case);

            // A client deletes a directory it has seen IN SERVICE, so the chain the create owes
            // is settled first — by supplying the clock, not by waiting for it.
            let described = look(&router, &directory_id, case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: expected the created directory"));
            let launched = instant(&described, "LaunchTime", case);
            clock_reaches(
                &engine,
                SystemTime::UNIX_EPOCH
                    + Duration::from_secs_f64(launched)
                    + create_runs_out()
                    + WIRE_RESOLUTION,
            );
            let in_service = look(&router, &directory_id, case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: expected the directory in service"));
            assert_eq!(
                in_service["Stage"],
                json!(STAGE_ACTIVE),
                "case {case:?}: expected the create's own chain to have settled before the \
                 delete, got {in_service}"
            );

            delete(&router, &directory_id, case).await;

            // The delete's own instant, as the record itself reports it: the probe of this row is
            // computed from it, so the case states an offset from the delete rather than a
            // reading of this test's clock. This look is the one a client takes straight after
            // the call, before it sleeps.
            let first = look(&router, &directory_id, case)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the first look after the delete to still report \
                         the record"
                    )
                });
            assert_eq!(
                first["Stage"],
                json!(state::STAGE_DELETING),
                "case {case:?}: expected the look a client takes straight after the delete to \
                 report the teardown's first stage, got {first}"
            );
            let deleted_at = instant(&first, "StageLastUpdatedDateTime", case);
            let look_at = SystemTime::UNIX_EPOCH
                + Duration::from_secs_f64(deleted_at)
                + probe.at
                + WIRE_RESOLUTION;

            clock_reaches(&engine, look_at);
            let observed = look(&router, &directory_id, case).await;

            match probe.told {
                Told::Stage(stage, reached) => {
                    let described = observed.unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected the account to still report the record {:?} \
                             after the delete",
                            probe.at
                        )
                    });
                    assert_eq!(
                        described["Stage"],
                        json!(stage),
                        "case {case:?}: expected the stage the clock had made due by {:?} after \
                         the delete, got {described}",
                        probe.at
                    );
                    let reported = instant(&described, "StageLastUpdatedDateTime", case);
                    let expected = deleted_at + reached.as_secs_f64();
                    assert!(
                        (reported - expected).abs() < SAME_INSTANT,
                        "case {case:?}: expected {stage} to be reported as reached {reached:?} \
                         after the delete ({expected}), got {reported}"
                    );
                    // Reading again at the same instant changes nothing: the stage a read reports
                    // is the one the record carries, not one the read decided.
                    let again = look(&router, &directory_id, case).await;
                    assert_eq!(
                        again.as_ref().map(|described| described["Stage"].clone()),
                        Some(json!(stage)),
                        "case {case:?}: expected a second read to report the same stage, got \
                         {again:?}"
                    );
                }
                Told::Nothing => {
                    assert!(
                        observed.is_none(),
                        "case {case:?}: expected the probe taken {:?} after the delete to be told \
                         the account holds no directory under the id, got {observed:?}",
                        probe.at
                    );
                    // That refusal is what ENDS a delete-and-wait client's poll, and it is the
                    // same answer every other call naming the dead id draws: a call whose SUBJECT
                    // the directory is refuses it as a directory the account does not have, and
                    // an id this account was NEVER issued is refused as the same unresolved
                    // filter value.
                    for operation in ["DeleteDirectory", "GetSnapshotLimits"] {
                        refused_with(
                            &router,
                            operation,
                            json!({ "DirectoryId": &directory_id }),
                            &does_not_exist(&directory_id),
                            case,
                        )
                        .await;
                    }
                    let never = NEVER_ISSUED[index % NEVER_ISSUED.len()];
                    for unresolved in [directory_id.as_str(), never] {
                        refused_with(
                            &router,
                            "DescribeDirectories",
                            json!({ "DirectoryIds": [unresolved] }),
                            &invalid_directory_ids(&[unresolved]),
                            case,
                        )
                        .await;
                    }
                }
            }

            // The control directory went through none of it: a teardown is the deleted
            // directory's, and the store still reports what it holds.
            let still = look(&router, &control, case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: expected the control directory"));
            assert_eq!(
                still["Stage"],
                json!(STAGE_ACTIVE),
                "case {case:?}: expected the untouched directory to still be in service, got \
                 {still}"
            );
        }
    }
}
