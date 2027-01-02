// SPDX-License-Identifier: CC0-1.0

//! HOW MANY PROBES A CLIENT THAT ONLY POLLS NEEDS TO REACH A VERDICT — the whole provisioning
//! walk of a directory, counted in PROBES rather than in seconds.
//!
//! A `CreateMicrosoftAD`/`CreateDirectory` answers a `DirectoryId` and no status, and so does
//! `DeleteDirectory` (`smithy_query(query="operation",operation="CreateMicrosoftAD,\
//! DeleteDirectory")`), so the only signal a provisioning client has for either call is the
//! reporting read scoped by that id. Such a client probes on an INTERVAL: it looks once straight
//! after the call and then looks again every interval, so what decides whether it can provision
//! at all is not how long a chain takes but how many of its own probes the chain costs it.
//!
//! RULE: every chain this service owes such a client — the one a create owes
//! (`Requested` -> `Creating` -> `Active`) and the one a delete owes (`Deleting` -> `Deleted` ->
//! the record leaves the account) — runs out within one interval of the call that started it for
//! any interval at least as wide as the chain's own published spans. So a client polling at that
//! cadence reaches a verdict in TWO probes per call: the probe it takes straight after the call
//! reads a TRANSIENT value of the modelled walk — the walk is not collapsed to zero length, so
//! the stage-gated refusals stay reachable — and its very next probe reads the settled answer,
//! `Active` for the create and the modelled not-found refusal for the delete. Between
//! them every `Active`-gated call it makes is served off the directory's own state, and once the
//! teardown has run out every call naming the dead id — a MUTATION and the filtered read alike —
//! is refused exactly as one naming an id the account was never issued is.
//!
//! Why the clock is SUPPLIED rather than waited for: the materialisation seam every reporting
//! operation of this service calls takes the instant it materialises FOR
//! (`state::ComAmazonawsDirectoryserviceDirectoryservice20150416State::advance_clock`), so each
//! cadence below — up to a client that looks again only once an hour — is graded without this
//! test sleeping for one and without any case depending on how fast the host runs. Everything
//! else is the client's own path: the create, the configure, the delete and the reads are the
//! modelled operations, over the wire.
//!
//! Neighbours, so no rule is pinned twice: `stage_settles_at_a_clients_poll_cadence` and
//! `teardown_settles_at_a_clients_poll_cadence` own WHAT one late probe is told for each chain
//! (the stage, and the instant it was reached at), `directory_build_stages` owns the spans of the
//! create chain and the refusals its transient stages gate, and `reads_scoped_by_a_deleted_\
//! directory` owns which reads a deleted id is refused for. What is this suite's own is the
//! BOUND: that the whole walk — create, settle, configure, delete, confirm — costs a bounded
//! poll two probes per call at any cadence from the chain's own length upwards.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_directoryservice_directoryservice_20150416::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::directory_deletion::{does_not_exist, invalid_directory_ids, refused_with};
use crate::harness::{call, clock_reaches, creates, ok, service_with_its_store, string};

/// The slack a probe computed from an instant the wire reported is taken with: the wire carries
/// a timestamp as seconds with a fraction, so an offset added to the instant a record reports
/// lands just BEFORE the one it stands for. One millisecond later keeps a probe meant to land ON
/// a step's due instant on the due side of it, and is far inside every span of either chain.
const WIRE_RESOLUTION: Duration = Duration::from_millis(1);

/// The most probes this rule allows a client to need after a call: the one it takes straight
/// after the call, and the first one after that.
const PROBES_ALLOWED: usize = 2;

/// How many probes a case takes before it gives up, well past [`PROBES_ALLOWED`], so a chain that
/// needs more probes than the rule allows is reported as the number it really needed rather than
/// as a hang.
const PROBES_BEFORE_GIVING_UP: usize = 8;

/// A well-formed `DirectoryId` (`^d-[0-9a-f]{10}$`) no directory of this account is minted under,
/// so it reaches a read as an id the account was NEVER issued.
const NEVER_ISSUED: &str = "d-9f8e7d6c5b";

/// The remote domain the gated write below points the directory at, and the addresses it is
/// submitted with: deliberately out of sorted order and repeating one of them, which `DnsIpAddrs`
/// admits (a plain list of `IpAddr` with no `@uniqueItems`).
const REMOTE_DOMAIN: &str = "remote.sim2real.test";
const SUBMITTED_ADDRESSES: [&str; 4] = [
    "198.51.100.11",
    "198.51.100.5",
    "198.51.100.200",
    "198.51.100.5",
];

/// One row of the table: the interval a client's waiter looks again at.
struct Cadence {
    case: &'static str,
    interval: Duration,
}

/// The cadences the rule is graded over: the tightest one it covers (a client that looks again
/// exactly as often as the longer of the two chains lasts), the interval a waiter of this service
/// is written at, and two far wider ones — so no row can pass by a chain happening to be shorter
/// than one particular interval.
fn cadences() -> Vec<Cadence> {
    vec![
        Cadence {
            case: "a client that looks again as often as the chain itself lasts",
            interval: longest_chain(),
        },
        Cadence {
            case: "a waiter's own interval",
            interval: Duration::from_secs(20),
        },
        Cadence {
            case: "a client that looks again every five minutes",
            interval: Duration::from_secs(5 * 60),
        },
        Cadence {
            case: "a client that looks again once an hour",
            interval: Duration::from_secs(60 * 60),
        },
    ]
}

/// How long the chain a create owes lasts: the leg the request is accepted in, then the leg the
/// directory's servers come up in. Read off the service's own published spans, so the table states
/// the rule and not a clock reading.
fn create_chain() -> Duration {
    state::DIRECTORY_REQUESTED_SPAN.saturating_add(state::DIRECTORY_BUILD_SPAN)
}

/// How long the chain a delete owes lasts: the leg what the directory was given is released in,
/// then the leg the record of the torn-down directory is still reported in.
fn teardown_chain() -> Duration {
    state::DIRECTORY_DELETING_SPAN.saturating_add(state::DIRECTORY_DELETED_SPAN)
}

/// The longer of the two, which is the tightest cadence this rule is stated for.
fn longest_chain() -> Duration {
    create_chain().max(teardown_chain())
}

/// One look at `DescribeDirectories` filtered by the one id: the description the page reports
/// under it, or `None` for a SERVED page that reports nothing under it.
/// The description a look at the account's inventory, filtered by the one id, is told — or
/// `None` once the account holds no directory under it at all, which the read states with the
/// modelled not-found refusal.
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

/// The stage a look is told, or `"<no directory under the id>"` for the not-found refusal.
fn told(observed: &Option<Value>) -> String {
    match observed {
        Some(described) => described["Stage"].as_str().unwrap_or_default().to_string(),
        None => "<no directory under the id>".to_string(),
    }
}

/// A timestamp member of a description, in the seconds the wire carries it in.
fn instant(described: &Value, member: &str, case: &str) -> f64 {
    described[member]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} timestamp, got {described}"))
}

/// Drive the probes of ONE client waiter over the chain a call owes, and answer how many it took
/// and what each of them was told.
///
/// `started` is the instant the call that owes the chain was answered at, as the record itself
/// reports it, so each probe lands at the cadence's own multiple of it rather than at a reading of
/// this test's clock; `settled` says which answer ends the wait.
async fn probed(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    directory_id: &str,
    case: &str,
    started: f64,
    interval: Duration,
    settled: impl Fn(&Option<Value>) -> bool,
) -> (usize, Vec<String>) {
    let mut observed: Vec<String> = Vec::new();
    for probe in 0..PROBES_BEFORE_GIVING_UP {
        // The instant this probe lands at: the call's own instant plus one interval per look
        // already taken. The first look is the one a client takes straight after the call.
        let at = SystemTime::UNIX_EPOCH
            + Duration::from_secs_f64(started)
            + interval.saturating_mul(u32::try_from(probe).unwrap_or(u32::MAX))
            + WIRE_RESOLUTION;
        clock_reaches(engine, at);
        let answer = look(router, directory_id, case).await;
        observed.push(told(&answer));
        if settled(&answer) {
            return (probe + 1, observed);
        }
    }
    (PROBES_BEFORE_GIVING_UP, observed)
}

/// RULE (above): a client that only polls reaches a verdict on each call of the provisioning walk
/// within [`PROBES_ALLOWED`] probes of its own cadence — the first reading a transient stage of
/// the modelled walk, the next the settled answer — and the `Active`-gated calls between them are
/// served.
///
/// The rows differ along what the rule generalises over: the interval the client looks again at
/// (from the length of the chain itself up to an hour) and which create answered the directory
/// early (two directory types, each with its own create chain).
#[tokio::test]
async fn a_bounded_poll_reaches_a_verdict_on_every_call_of_the_walk() {
    for (index, cadence) in cadences().into_iter().enumerate() {
        for (kind, operation, body) in creates(&format!("bounded{index}.sim2real.test")) {
            let case = &format!("{kind}, {}", cadence.case);
            let (router, engine) = service_with_its_store();

            let answered = ok(&router, operation, body, case).await;
            let directory_id = string(&answered, "DirectoryId", case);

            // The create's own instant, as the record itself reports it: every probe of the
            // create's chain is one cadence interval from it.
            let described = look(&router, &directory_id, case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: expected the created directory"));
            let launched = instant(&described, "LaunchTime", case);
            assert_eq!(
                described["Stage"],
                json!(state::STAGE_REQUESTED),
                "case {case:?}: expected the look a client takes straight after the create to read \
                 a transient stage of the walk, got {described}"
            );

            let (probes, observed) = probed(
                &router,
                &engine,
                &directory_id,
                case,
                launched,
                cadence.interval,
                |answer| {
                    answer
                        .as_ref()
                        .is_some_and(|described| described["Stage"] == json!(state::STAGE_ACTIVE))
                },
            )
            .await;
            assert!(
                probes <= PROBES_ALLOWED,
                "case {case:?}: expected a client polling every {:?} to read the settled stage \
                 within {PROBES_ALLOWED} probes, it took {probes} and was told {observed:?}",
                cadence.interval
            );
            assert_eq!(
                observed.first().map(String::as_str),
                Some(state::STAGE_REQUESTED),
                "case {case:?}: expected the client's first probe to read a transient stage of the \
                 walk rather than a settled one, it was told {observed:?}"
            );

            // From that settled stage the Active-gated write is SERVED off the directory's own
            // state, and the representation it stored is given back element for element.
            let gated = ok(
                &router,
                "CreateConditionalForwarder",
                json!({
                    "DirectoryId": &directory_id,
                    "RemoteDomainName": REMOTE_DOMAIN,
                    "DnsIpAddrs": SUBMITTED_ADDRESSES,
                }),
                case,
            )
            .await;
            assert_eq!(
                gated,
                json!({}),
                "case {case:?}: expected the Active-gated write to answer an empty result body, \
                 got {gated}"
            );
            let reported = ok(
                &router,
                "DescribeConditionalForwarders",
                json!({ "DirectoryId": &directory_id, "RemoteDomainNames": [REMOTE_DOMAIN] }),
                case,
            )
            .await;
            assert_eq!(
                reported["ConditionalForwarders"],
                json!([{
                    "RemoteDomainName": REMOTE_DOMAIN,
                    "DnsIpAddrs": SUBMITTED_ADDRESSES,
                    "DnsIpv6Addrs": [],
                    "ReplicationScope": "Domain",
                }]),
                "case {case:?}: expected the forwarder to be reported with the submitted addresses \
                 element for element in the submitted order, got {reported}"
            );

            // And the delete the client ends the walk with costs it the same two probes: the look
            // straight after the call reads the teardown's first stage, and the next one is told
            // the account holds nothing under the id.
            ok(
                &router,
                "DeleteDirectory",
                json!({ "DirectoryId": &directory_id }),
                case,
            )
            .await;
            let accepted = look(&router, &directory_id, case)
                .await
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the look a client takes straight after the delete \
                         to still report the record"
                    )
                });
            assert_eq!(
                accepted["Stage"],
                json!(state::STAGE_DELETING),
                "case {case:?}: expected that look to read the teardown's first stage, got \
                 {accepted}"
            );
            let ordered = instant(&accepted, "StageLastUpdatedDateTime", case);

            let (probes, observed) = probed(
                &router,
                &engine,
                &directory_id,
                case,
                ordered,
                cadence.interval,
                Option::is_none,
            )
            .await;
            assert!(
                probes <= PROBES_ALLOWED,
                "case {case:?}: expected a client polling every {:?} to be told the end of its own \
                 teardown within {PROBES_ALLOWED} probes, it took {probes} and was told \
                 {observed:?}",
                cadence.interval
            );
            assert_eq!(
                observed.first().map(String::as_str),
                Some(state::STAGE_DELETING),
                "case {case:?}: expected the client's first probe after the delete to read a \
                 transient stage of the teardown, it was told {observed:?}"
            );

            // The verdict the client settles on is the modelled not-found refusal, the same one
            // a MUTATION of the dead id and a read of an id the account was never issued draw:
            // the account holds no directory under any of them.
            for unresolved in [directory_id.as_str(), NEVER_ISSUED] {
                refused_with(
                    &router,
                    "DescribeDirectories",
                    json!({ "DirectoryIds": [unresolved] }),
                    &invalid_directory_ids(&[unresolved]),
                    case,
                )
                .await;
            }
            refused_with(
                &router,
                "DeleteDirectory",
                json!({ "DirectoryId": &directory_id }),
                &does_not_exist(&directory_id),
                case,
            )
            .await;
        }
    }
}
