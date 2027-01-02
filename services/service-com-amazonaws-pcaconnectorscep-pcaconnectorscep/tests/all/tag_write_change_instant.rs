// SPDX-License-Identifier: CC0-1.0

//! The ONE rule both tagging writes land on, driven through both of the operations that reach
//! it: when a write leaves the resource's tag map different from what it was, that record's
//! change instant becomes the instant of the write; when the map ends up exactly as it was,
//! the instant stays where it was.
//!
//! `TagResource` merges entries and `UntagResource` drops keys, but the resource they change
//! is the same record and the instant they move is the same member — "the date and time that
//! the connector was updated" (smithy_query shape Connector, member UpdatedAt) and "the date
//! and time that the challenge was updated" (shape Challenge, member UpdatedAt) — so one table
//! drives both of them over the same rows and asserts the same outcome, with the merge side and
//! the removal side of each row differing only in what it does to the map.
//!
//! The rows differ along what the rule generalises over: which write it is, which of this
//! service's two taggable resource kinds carries the map, whether the write adds, overwrites,
//! drops or touches nothing, and how many entries it names. Each record's timestamps are first
//! moved into the past through the service's own state — the same clock move the harness makes
//! for a pending transition — so "moved to the instant of the write" and "left where it was"
//! are separated by a wide margin rather than by however long a case happens to take.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, new_router, Answer};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

/// A region that is NOT the emulator default, so nothing in a case can rest on a hardcoded one.
const REGION: &str = "eu-central-1";

/// A private-CA ARN matching `CertificateAuthorityArn`'s own pattern.
const CA_ARN: &str = "arn:aws:acm-pca:eu-central-1:000000000000:certificate-authority/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

/// How far into the past a record's stored timestamps are moved before the write under test.
const BACKDATE: Duration = Duration::from_secs(600);

/// How much of [`BACKDATE`] a moved instant must have crossed to count as "moved to the instant
/// of the write" rather than merely nudged.
const MOVED_BY_AT_LEAST: f64 = BACKDATE.as_secs() as f64 / 2.0;

/// Which of this service's two taggable resources carries the map a row writes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Connector,
    Challenge,
}

/// Which of the two writes a row makes, and what it names.
#[derive(Debug, Clone)]
enum Write {
    /// `TagResource` over the entries it merges.
    Merge(Vec<(&'static str, &'static str)>),
    /// `UntagResource` over the keys it drops.
    Remove(Vec<&'static str>),
}

/// One row: what the create stored, the write under test, and whether that write leaves the
/// record's tag map different from what it was.
#[derive(Debug, Clone)]
struct Case {
    name: &'static str,
    initial: Vec<(&'static str, &'static str)>,
    write: Write,
    changes: bool,
}

/// The rows: the merge side and the removal side of the same rule, each from "changes the map"
/// and "leaves it exactly as it was".
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "a merge adding a key the resource does not carry",
            initial: vec![("owner", "platform")],
            write: Write::Merge(vec![("environment", "production")]),
            changes: true,
        },
        Case {
            name: "a merge overwriting one value and adding three keys",
            initial: vec![("owner", "platform"), ("zone", "a")],
            write: Write::Merge(vec![
                ("zone", "b"),
                ("app", "checkout"),
                ("tier", "edge"),
                ("team", "identity"),
            ]),
            changes: true,
        },
        Case {
            name: "a merge of exactly the entries the resource already carries",
            initial: vec![("owner", "platform"), ("zone", "a")],
            write: Write::Merge(vec![("zone", "a"), ("owner", "platform")]),
            changes: false,
        },
        Case {
            name: "a merge carrying no entry at all",
            initial: vec![("owner", "platform")],
            write: Write::Merge(Vec::new()),
            changes: false,
        },
        Case {
            name: "a removal dropping a key the resource carries",
            initial: vec![("owner", "platform"), ("zone", "a")],
            write: Write::Remove(vec!["owner"]),
            changes: true,
        },
        Case {
            name: "a removal dropping every key the resource carries",
            initial: vec![("owner", "platform"), ("zone", "a"), ("tier", "edge")],
            write: Write::Remove(vec!["owner", "zone", "tier"]),
            changes: true,
        },
        Case {
            name: "a removal naming only keys the resource does not carry",
            initial: vec![("owner", "platform")],
            write: Write::Remove(vec!["absent", "also-absent"]),
            changes: false,
        },
        Case {
            name: "a removal against a resource carrying no tags at all",
            initial: Vec::new(),
            write: Write::Remove(vec!["anything"]),
            changes: false,
        },
    ]
}

/// The tag map a row's resource is created with.
fn initial_map(case: &Case) -> BTreeMap<String, String> {
    case.initial
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The tag map the row's resource carries once its write has been answered.
fn expected_map(case: &Case) -> BTreeMap<String, String> {
    let mut tags = initial_map(case);
    match &case.write {
        Write::Merge(entries) => {
            for (key, value) in entries {
                tags.insert((*key).to_string(), (*value).to_string());
            }
        }
        Write::Remove(keys) => {
            for key in keys {
                tags.remove(*key);
            }
        }
    }
    tags
}

fn tags_member(tags: &BTreeMap<String, String>) -> Value {
    Value::Object(
        tags.iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect(),
    )
}

/// Epoch seconds, as the wire reports a timestamp of this `restJson1` service.
fn epoch(instant: SystemTime) -> f64 {
    instant
        .duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// An `ACTIVE` connector carrying `tags`, with the transition the clock owed it settled.
async fn active_connector(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    tags: &BTreeMap<String, String>,
) -> String {
    let created = harness::call(
        router,
        REGION,
        "POST",
        "/connectors",
        Some(json!({ "CertificateAuthorityArn": CA_ARN, "Tags": tags_member(tags) })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "expected 202 from CreateConnector, got {} / {:?}",
        created.status, created.body
    );
    let arn = created.text("ConnectorArn");
    harness::release_pending(engine, &arn);
    let read = read_connector(router, &arn).await;
    assert_eq!(
        read.connector("Status").as_str(),
        Some("ACTIVE"),
        "expected the connector to settle to ACTIVE, got {:?}",
        read.body
    );
    arn
}

/// The challenge a connector mints, carrying `tags`.
async fn challenge_of(
    router: &MultiServiceRouter,
    connector_arn: &str,
    tags: &BTreeMap<String, String>,
) -> String {
    let created = harness::call(
        router,
        REGION,
        "POST",
        "/challenges",
        Some(json!({ "ConnectorArn": connector_arn, "Tags": tags_member(tags) })),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "expected 202 from CreateChallenge, got {} / {:?}",
        created.status, created.body
    );
    created.body["Challenge"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a challenge Arn in {:?}", created.body))
        .to_string()
}

async fn read_connector(router: &MultiServiceRouter, arn: &str) -> Answer {
    harness::call(
        router,
        REGION,
        "GET",
        &format!("/connectors/{}", label(arn)),
        None,
    )
    .await
}

/// The `CreatedAt` and `UpdatedAt` a single read of `arn` reports, through whichever reader its
/// kind has.
async fn timestamps(router: &MultiServiceRouter, kind: Kind, arn: &str) -> (f64, f64) {
    let (answer, member) = match kind {
        Kind::Connector => (read_connector(router, arn).await, "Connector"),
        Kind::Challenge => (
            harness::call(
                router,
                REGION,
                "GET",
                &format!("/challengeMetadata/{}", label(arn)),
                None,
            )
            .await,
            "ChallengeMetadata",
        ),
    };
    assert_eq!(
        answer.status, 200,
        "expected 200 reading {arn}, got {} / {:?}",
        answer.status, answer.body
    );
    let timestamp = |name: &str| {
        answer.body[member][name]
            .as_f64()
            .unwrap_or_else(|| panic!("expected a numeric {name} in {:?}", answer.body))
    };
    (timestamp("CreatedAt"), timestamp("UpdatedAt"))
}

/// The tags `arn` carries, read back through `ListTagsForResource`.
async fn listed_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let listed = harness::call(router, REGION, "GET", &format!("/tags/{}", label(arn)), None).await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListTagsForResource, got {} / {:?}",
        listed.status, listed.body
    );
    listed
        .tags()
        .iter()
        .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
        .collect()
}

/// Move the stored timestamps of the connector or challenge `arn` names [`BACKDATE`] into the
/// past, through the service's own state, and answer the instant they were moved to.
///
/// Strictly a clock move: it rewrites the two timestamps and nothing else — no tags, no status
/// — so the handlers still compute everything they report from this same record.
fn backdate(engine: &engine::InMemoryEngine, arn: &str) -> f64 {
    let when = SystemTime::now() - BACKDATE;
    let shared = scep::state::service_state(engine).expect("the service's own state");
    let mut store = shared.lock();
    match scep::state::connector_arn_of_challenge(arn) {
        Some(connector_arn) => {
            let challenge = store
                .connectors
                .get_mut(connector_arn)
                .and_then(|connector| connector.challenges.get_mut(arn))
                .unwrap_or_else(|| panic!("expected a stored challenge under {arn}"));
            challenge.created_at = when;
            challenge.updated_at = when;
        }
        None => {
            let connector = store
                .connectors
                .get_mut(arn)
                .unwrap_or_else(|| panic!("expected a stored connector under {arn}"));
            connector.created_at = when;
            connector.updated_at = when;
        }
    }
    epoch(when)
}

/// Send the row's write, which is one request either way, and answer what came back.
async fn send(router: &MultiServiceRouter, arn: &str, write: &Write) -> Answer {
    match write {
        Write::Merge(entries) => {
            let tags: BTreeMap<String, String> = entries
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            harness::call(
                router,
                REGION,
                "POST",
                &format!("/tags/{}", label(arn)),
                Some(json!({ "Tags": tags_member(&tags) })),
            )
            .await
        }
        Write::Remove(keys) => harness::untag_resource(router, REGION, arn, keys).await,
    }
}

#[tokio::test]
async fn every_tagging_write_stamps_the_change_instant_exactly_when_it_changed_the_map() {
    for kind in [Kind::Connector, Kind::Challenge] {
        for case in cases() {
            let case_name = format!("{} on a {kind:?}", case.name);
            let (router, engine) = new_router();
            let initial = initial_map(&case);

            let arn = match kind {
                Kind::Connector => active_connector(&router, &engine, &initial).await,
                Kind::Challenge => {
                    let connector = active_connector(&router, &engine, &BTreeMap::new()).await;
                    challenge_of(&router, &connector, &initial).await
                }
            };

            // Both stored instants are moved well into the past, so the write under test is the
            // only thing that could have put either of them near "now".
            let backdated = backdate(&engine, &arn);
            let (created_before, updated_before) = timestamps(&router, kind, &arn).await;
            assert!(
                (updated_before - backdated).abs() < 1.0,
                "case {case_name:?}: expected the backdated instant {backdated} to be what the \
                 record reports, got UpdatedAt {updated_before}"
            );

            let answered = send(&router, &arn, &case.write).await;
            assert_eq!(
                answered.status, 204,
                "case {case_name:?}: expected 204 from the write, got {} / {:?}",
                answered.status, answered.body
            );
            let answered_at = epoch(SystemTime::now());

            let (created_after, updated_after) = timestamps(&router, kind, &arn).await;
            assert_eq!(
                created_after, created_before,
                "case {case_name:?}: CreatedAt must never move, got {created_after} after \
                 {created_before}"
            );
            if case.changes {
                assert!(
                    updated_after - updated_before >= MOVED_BY_AT_LEAST
                        && updated_after <= answered_at + 1.0,
                    "case {case_name:?}: a write that left the map different must report the \
                     instant of the write as UpdatedAt; expected something near {answered_at}, \
                     got {updated_after} (it was {updated_before})"
                );
            } else {
                assert_eq!(
                    updated_after, updated_before,
                    "case {case_name:?}: a write that left the map exactly as it was must leave \
                     UpdatedAt alone; expected {updated_before}, got {updated_after}"
                );
            }

            // The map really did end up where the row says, so the instant above is the instant
            // of THAT write.
            let carried = listed_tags(&router, &arn).await;
            let expected = expected_map(&case);
            assert_eq!(
                carried, expected,
                "case {case_name:?}: expected the resource to carry {expected:?}, got {carried:?}"
            );

            // Repeating the very same write now changes nothing — every entry it merges is one
            // the record carries, every key it drops is gone — so the instant stays put.
            let repeated = send(&router, &arn, &case.write).await;
            assert_eq!(
                repeated.status, 204,
                "case {case_name:?}: expected 204 from the repeated write, got {} / {:?}",
                repeated.status, repeated.body
            );
            let (created_settled, updated_settled) = timestamps(&router, kind, &arn).await;
            assert_eq!(
                (created_settled, updated_settled),
                (created_after, updated_after),
                "case {case_name:?}: a repeated write changes nothing, so both instants must \
                 stay at {created_after} / {updated_after}, got {created_settled} / \
                 {updated_settled}"
            );
            let recarried = listed_tags(&router, &arn).await;
            assert_eq!(
                recarried, expected,
                "case {case_name:?}: the repeated write must leave the same tags {expected:?}, \
                 got {recarried:?}"
            );
        }
    }
}
