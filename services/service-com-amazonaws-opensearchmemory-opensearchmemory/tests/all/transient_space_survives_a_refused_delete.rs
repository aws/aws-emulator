// SPDX-License-Identifier: CC0-1.0

//! A refused delete leaves the space it named exactly as it found it.
//!
//! One rule is pinned here, over the whole class of transient statuses a space passes
//! through rather than over one request: while a move the clock owes is still in flight —
//! `CREATING` from the create, `UPDATING` from a configuration change — `DeleteSpace` is
//! refused as a conflict, and that refusal CHANGES NOTHING. The space is still reported by
//! `GetSpace` in the transient status it was in, still settles to `ACTIVE` when the move
//! comes due, is still usable then, and is only taken by a delete that arrives after it has
//! settled — which then reports `DELETING` until the deletion's own move comes due, after
//! which the space is not found.
//!
//! The rule is the two operations' own documented sentences, read together
//! (`smithy_query query="doc" shape="CreateSpace"` / `shape="DeleteSpace"`):
//! "The operation returns before provisioning finishes, with status CREATING. Call GetSpace
//! until the status is ACTIVE, and then use the space", and "A space that is CREATING or
//! UPDATING can't be deleted until that finishes: the request fails with ConflictException
//! … The operation returns with status DELETING. When deletion finishes, GetSpace returns
//! ResourceNotFoundException".
//!
//! It is the sequence a caller that cleans up after itself produces — create, try to delete
//! straight away, retry the delete, then read the space — so the rows below walk the
//! transient statuses and the number of refused attempts rather than a single request. None
//! of it is about how fast the host runs: every move the clock owes is brought due through
//! the store and then POLLED for, so nothing waits on the wall clock.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// How long a poll loop waits for a move the clock owes before giving up. Deliberately far
/// larger than `osm_state::TRANSITION_SPAN`, so a loaded machine cannot fail it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long that poll loop pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The actor and session the event written into a settled space belongs to.
const ACTOR: &str = "actor1";
const SESSION: &str = "session1";

/// The error class a delete of a space that has not finished its move is refused with.
const CONFLICT: &str = "ConflictException";

/// The error class a read of a space the clock has purged is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, operation: &str, body: Value) -> Call {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("OpenSearchMemory.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTOPENSEARCHMEMORY/20261127/{REGION}/osm/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call {
            status,
            body,
            error_type_header,
        }
    }

    /// Bring every status move the clock owes due, the way the passage of time would: the
    /// due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does, and the next operation materialises the move.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    async fn get_space(&self, space_id: &str) -> Call {
        self.call("GetSpace", json!({"spaceId": space_id})).await
    }

    async fn delete_space(&self, space_id: &str) -> Call {
        self.call("DeleteSpace", json!({"spaceId": space_id})).await
    }

    /// Look at `GetSpace` until it reports `want`, or until [`SETTLE_DEADLINE`] passes.
    /// Waits for the CONDITION, never for a span of the wall clock.
    async fn poll_until_status(&self, case: &str, space_id: &str, want: &str) {
        let started = Instant::now();
        loop {
            let got = self.get_space(space_id).await;
            if got.status == 200 && got.body["status"].as_str() == Some(want) {
                return;
            }
            assert!(
                started.elapsed() < SETTLE_DEADLINE,
                "case {case:?}: GetSpace never reported status {want}; last answer was \
                 HTTP {} with body {}",
                got.status,
                got.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Look at `GetSpace` until the space is gone, and answer that last refusal.
    async fn poll_until_absent(&self, case: &str, space_id: &str) -> Call {
        let started = Instant::now();
        loop {
            let got = self.get_space(space_id).await;
            if got.status != 200 {
                return got;
            }
            assert!(
                started.elapsed() < SETTLE_DEADLINE,
                "case {case:?}: GetSpace still served the deleted space; last answer was \
                 HTTP {} with body {}",
                got.status,
                got.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

impl Call {
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            self.status, self.body
        );
        &self.body
    }

    /// The wire error code, from the body's `__type` or the error-type header.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .or(self.error_type_header.as_deref())
            .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
            .unwrap_or_default()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// Assert this answer is a refusal of `class`, reported as a client fault.
    fn assert_refused(&self, case: &str, class: &str) {
        assert!(
            (400..500).contains(&self.status),
            "case {case:?}: expected a client-error status, got HTTP {} with body {}",
            self.status,
            self.body
        );
        assert_eq!(
            self.code(),
            class,
            "case {case:?}: expected the {class} class, got {:?} with body {}",
            self.code(),
            self.body
        );
    }
}

/// A `conversational` payload carrying one `role`/`text` turn.
fn conversational_payload(role: &str, text: &str) -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": [{"role": role, "content": {"text": text}}]
    }}}}})
}

/// Which transient status the space is in when the refused delete arrives, and therefore
/// which move the clock still owes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Transient {
    /// Straight out of `CreateSpace`, which "returns before provisioning finishes".
    Creating,
    /// In the middle of the configuration change `UpdateSpace` accepted.
    Updating,
}

/// One row: the transient status the space is in, and how many times the caller tries to
/// delete it before the move the clock owes comes due.
struct Row {
    case: &'static str,
    name: &'static str,
    transient: Transient,
    attempts: usize,
}

/// The table: both transient statuses a space reports while a move is owed, each with a
/// caller that tries once and a caller that retries — the shape a cleanup that backs off
/// produces.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a space still provisioning, deleted once",
            name: "provisioning delete once",
            transient: Transient::Creating,
            attempts: 1,
        },
        Row {
            case: "a space still provisioning, deleted by a retrying caller",
            name: "provisioning delete retried",
            transient: Transient::Creating,
            attempts: 3,
        },
        Row {
            case: "a space applying a configuration change, deleted once",
            name: "updating delete once",
            transient: Transient::Updating,
            attempts: 1,
        },
        Row {
            case: "a space applying a configuration change, deleted by a retrying caller",
            name: "updating delete retried",
            transient: Transient::Updating,
            attempts: 2,
        },
    ]
}

#[tokio::test]
async fn a_delete_refused_while_a_move_is_owed_leaves_the_space_readable_and_usable() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;

        let created = emulator
            .call("CreateSpace", json!({"name": row.name}))
            .await;
        let create_body = created.ok(case).clone();
        let space_id = create_body["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // Put the space into the transient status this row is about.
        let transient = match row.transient {
            Transient::Creating => "CREATING",
            Transient::Updating => {
                emulator.bring_pending_due();
                emulator.poll_until_status(case, &space_id, "ACTIVE").await;
                let updated = emulator
                    .call(
                        "UpdateSpace",
                        json!({"spaceId": space_id, "eventExpiryDays": 30}),
                    )
                    .await;
                assert_eq!(
                    updated.ok(case)["status"].as_str(),
                    Some("UPDATING"),
                    "case {case:?}: a change to the space's retention is applied through \
                     UPDATING, got body {}",
                    updated.body
                );
                "UPDATING"
            }
        };

        let before = emulator.get_space(&space_id).await;
        assert_eq!(
            before.ok(case)["status"].as_str(),
            Some(transient),
            "case {case:?}: GetSpace reports the transient status the space is in, got \
             body {}",
            before.body
        );
        let before_body = before.body.clone();

        // Every attempt to delete it while the move is owed is refused as a conflict, and
        // leaves the record it named untouched: the read after each one still serves the
        // space, in the same status and with the same identifiers.
        for attempt in 1..=row.attempts {
            let refused = emulator.delete_space(&space_id).await;
            refused.assert_refused(case, CONFLICT);
            assert!(
                !refused.message().is_empty(),
                "case {case:?}: attempt {attempt}: the conflict states a reason, got body {}",
                refused.body
            );

            let after = emulator.get_space(&space_id).await;
            let after_body = after.ok(case).clone();
            assert_eq!(
                after_body, before_body,
                "case {case:?}: attempt {attempt}: a refused delete changes nothing the \
                 read reports, got {after_body} against {before_body}"
            );
        }

        // The move the clock owes still comes due, and the space settles.
        emulator.bring_pending_due();
        emulator.poll_until_status(case, &space_id, "ACTIVE").await;

        // "and then use the space": the contents plane answers for it, and what it wrote is
        // what the listing reads back.
        let written = emulator
            .call(
                "CreateEvent",
                json!({
                    "spaceId": space_id,
                    "actorId": ACTOR,
                    "sessionId": SESSION,
                    "payload": conversational_payload("USER", "where did we leave off?"),
                }),
            )
            .await;
        let event_id = written.ok(case)["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            !event_id.is_empty(),
            "case {case:?}: a space that survived the refused delete takes events, got \
             body {}",
            written.body
        );
        let listed = emulator
            .call(
                "ListEvents",
                json!({"spaceId": space_id, "actorId": ACTOR, "sessionId": SESSION}),
            )
            .await;
        let listed_ids: Vec<String> = listed.ok(case)["events"]
            .as_array()
            .map(|events| {
                events
                    .iter()
                    .map(|event| event["eventId"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            listed_ids,
            vec![event_id],
            "case {case:?}: the space lists back the event written into it, got body {}",
            listed.body
        );

        // Only a delete that arrives after the space has settled takes it, and the space
        // keeps reporting DELETING until the deletion's own move comes due.
        let deleting = emulator.delete_space(&space_id).await;
        assert_eq!(
            deleting.ok(case),
            &json!({"spaceId": space_id, "status": "DELETING"}),
            "case {case:?}: a delete of a settled space is accepted and answers DELETING, \
             got body {}",
            deleting.body
        );
        let during = emulator.get_space(&space_id).await;
        assert_eq!(
            during.ok(case)["status"].as_str(),
            Some("DELETING"),
            "case {case:?}: GetSpace reports DELETING until the deletion finishes, got \
             body {}",
            during.body
        );

        emulator.bring_pending_due();
        let gone = emulator.poll_until_absent(case, &space_id).await;
        gone.assert_refused(case, NOT_FOUND);
        assert_eq!(
            gone.message(),
            format!("Space not found: {space_id}"),
            "case {case:?}: once deletion finishes the space is refused as absent, got \
             body {}",
            gone.body
        );
    }
}
