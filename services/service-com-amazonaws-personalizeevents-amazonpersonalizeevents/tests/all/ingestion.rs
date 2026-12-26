// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for Amazon Personalize Events ingestion.
//!
//! Every call goes over the wire: a request is built and dispatched through the same
//! [`MultiServiceRouter`] the production emulator mounts, and the status, the
//! `x-amzn-errortype` header and the (always empty) response body are what a client
//! sees. This service models EVERY operation's output as `Unit`, so there is no reader
//! to round-trip through: the only other thing a call produces is what it persists, and
//! these tests read that back through the shared engine's store — the same store the
//! handlers write, so a handler that answered 200 without persisting cannot pass.
//!
//! The tests are tables. Each row is one input along the axis the rule under test
//! generalises over (JSON form, reserved key name and casing, batch shape and ordering,
//! record count, metadata kind, target registration), and the `tracker-1` /
//! `item-1` case from the bootstrap issue is only one row.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_personalizeevents_amazonpersonalizeevents::state::{
    ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState as PersonalizeEventsState, Dataset,
    DatasetType, MetadataKind, Record, StoredActionInteraction, StoredEvent,
    ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE, INVALID_DATASET_ARN_MESSAGE,
    MAX_ACTION_INTERACTIONS_PER_TRACKER, MAX_EVENTS_PER_TRACKER, MAX_EVENT_TRACKERS,
    MAX_RECORDS_PER_DATASET_COLLECTION, RESERVED_PROPERTY_KEYS,
};
use service_com_amazonaws_personalizeevents_amazonpersonalizeevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request is signed for. Nothing in this service is regional (it
/// mints no ARN), but the router resolves the service from the credential scope.
const REGION: &str = "us-east-1";

/// The sigv4 signing name from the model (`smithy_query(query="service_info")`:
/// sigv4Name `personalize`, endpoint prefix `personalize-events`).
const SIGNING_NAME: &str = "personalize";

/// A dataset ARN matching the `datasetArn` pattern the model declares
/// (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`), one per dataset type: the resource
/// segment of a Personalize dataset ARN is `dataset/<datasetGroup>/<TYPE>`, so a test
/// addresses each metadata kind through the ARN of a dataset of that kind.
const ITEMS_DATASET: &str = "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ITEMS";
const USERS_DATASET: &str = "arn:aws:personalize:us-east-1:123456789012:dataset/demo/USERS";
const ACTIONS_DATASET: &str = "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTIONS";

/// The dataset group every tracker these tests seed belongs to (a dataset group ARN's
/// resource is `dataset-group/<name>`), and the Action interactions dataset of that group:
/// an action-interaction stream belongs to such a dataset, so a tracking id ingests one
/// only where the group behind it holds one, and the control plane registers the pair
/// together. The dataset is registered WITHOUT a schema, so it constrains no record — which
/// columns a record is judged against is a different rule, pinned by its own suite.
const DATASET_GROUP: &str = "arn:aws:personalize:us-east-1:123456789012:dataset-group/demo";
const ACTION_INTERACTIONS_DATASET: &str =
    "arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTION_INTERACTIONS";

/// One wire answer, reduced to what a client can branch on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    /// The raw body. Every successful response of this service is empty.
    body: String,
}

/// An emulator with just this service mounted on a fresh engine, driven in-process
/// through the production router. The engine is kept so a test can seed the registry
/// the control plane would fill (`CreateEventTracker` / `CreateDataset` live in the
/// `personalize` service, not this one) and read back what ingestion persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not what these tests are about; the router still routes by the
        // SigV4 credential scope below.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn post(&self, uri: &str, body: &Value) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{SIGNING_NAME}/aws4_request, \
             SignedHeaders=host, Signature=deadbeef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", format!("personalize-events.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize request body"),
            ))
            .expect("build request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        Reply {
            status,
            error_type,
            body,
        }
    }

    /// Register an event tracker, as the Personalize control plane would: against the
    /// dataset group it was minted for, with that group's Action interactions dataset
    /// registered beside it, which is what makes the tracking id one an action-interaction
    /// stream can be ingested through.
    fn seed_tracker(&self, tracking_id: &str) {
        let state = self.engine.state::<PersonalizeEventsState>();
        let mut state = state.lock();
        state
            .register_event_tracker(tracking_id, Some(DATASET_GROUP.to_string()))
            .unwrap_or_else(|| panic!("the store accepts the tracker {tracking_id}"));
        state
            .register_dataset(ACTION_INTERACTIONS_DATASET)
            .expect("the store accepts the group's Action interactions dataset");
    }

    /// Register a dataset, as `CreateDataset` in the Personalize control plane would.
    fn seed_dataset(&self, dataset_arn: &str) {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .register_dataset(dataset_arn)
            .unwrap_or_else(|| panic!("the store accepts the dataset {dataset_arn}"));
    }

    /// Mark a registered dataset busy, so the modelled `ResourceInUseException` is
    /// reachable the way it is on the real service (an import job holding it).
    fn mark_dataset_in_use(&self, dataset_arn: &str) {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset")
            .in_use = true;
    }

    /// Mark a registered tracker busy.
    fn mark_tracker_in_use(&self, tracking_id: &str) {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .event_tracker_mut(tracking_id)
            .expect("the tracker is registered")
            .in_use = true;
    }

    fn stored_events(&self, tracking_id: &str) -> Vec<StoredEvent> {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .event_trackers
            .get(tracking_id)
            .map(|tracker| tracker.events.iter().cloned().collect())
            .unwrap_or_default()
    }

    fn stored_interactions(&self, tracking_id: &str) -> Vec<StoredActionInteraction> {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .event_trackers
            .get(tracking_id)
            .map(|tracker| tracker.action_interactions.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// How many DISTINCT event ids the tracker's item-interaction stream holds records
    /// under.
    fn remembered_event_ids(&self, tracking_id: &str) -> usize {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .event_trackers
            .get(tracking_id)
            .map_or(0, |tracker| tracker.event_ids.len())
    }

    /// How many DISTINCT event ids the tracker's action-interaction stream holds records
    /// under.
    fn remembered_interaction_event_ids(&self, tracking_id: &str) -> usize {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .event_trackers
            .get(tracking_id)
            .map_or(0, |tracker| tracker.action_interaction_event_ids.len())
    }

    fn stored_records(&self, dataset_arn: &str, kind: MetadataKind) -> BTreeMap<String, Record> {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .datasets
            .get(dataset_arn)
            .map(|dataset: &Dataset| dataset.records(kind).clone())
            .unwrap_or_default()
    }

    /// The type the registry derived for a registered dataset, or `None` when it derived
    /// none (or the dataset is not registered at all).
    fn dataset_type(&self, dataset_arn: &str) -> Option<DatasetType> {
        self.engine
            .state::<PersonalizeEventsState>()
            .lock()
            .datasets
            .get(dataset_arn)
            .and_then(|dataset: &Dataset| dataset.dataset_type)
    }
}

/// The event ids of a tracker's item-interaction stream, in ingestion order.
fn event_ids(events: &[StoredEvent]) -> Vec<String> {
    events.iter().map(|event| event.event_id.clone()).collect()
}

/// One `Event` with only the two members the model makes required, plus whatever extra
/// members the caller wants merged in.
fn event(event_type: &str, sent_at: f64, extra: Value) -> Value {
    let mut value = json!({ "eventType": event_type, "sentAt": sent_at });
    if let (Some(object), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
        for (key, member) in extra {
            object.insert(key.clone(), member.clone());
        }
    }
    value
}

fn put_events_body(tracking_id: &str, session_id: &str, events: Vec<Value>) -> Value {
    json!({
        "trackingId": tracking_id,
        "sessionId": session_id,
        "userId": "user-1",
        "eventList": events,
    })
}

fn put_interactions_body(tracking_id: &str, interactions: Vec<Value>) -> Value {
    json!({ "trackingId": tracking_id, "actionInteractions": interactions })
}

/// One `ActionInteraction` with the four members the model makes required, plus extras.
fn interaction(action_id: &str, timestamp: f64, extra: Value) -> Value {
    let mut value = json!({
        "actionId": action_id,
        "sessionId": "session-1",
        "timestamp": timestamp,
        "eventType": "Taken",
    });
    if let (Some(object), Some(extra)) = (value.as_object_mut(), extra.as_object()) {
        for (key, member) in extra {
            object.insert(key.clone(), member.clone());
        }
    }
    value
}

fn assert_accepted(case: &str, reply: &Reply) {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected HTTP 200, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert!(
        reply.body.is_empty(),
        "case {case:?}: every operation of this service models an empty response body, \
         got {:?}",
        reply.body
    );
}

fn assert_refused(case: &str, reply: &Reply, status: u16, error_type: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert_eq!(
        reply.error_type, error_type,
        "case {case:?}: expected {error_type}, got {:?} ({})",
        reply.error_type, reply.body
    );
}

/// Every route that takes a `properties` member, and whether the reserved-key rule
/// applies to it: it is documented on `Event$properties` and
/// `ActionInteraction$properties` only, so item/user/action metadata does not carry it.
const PROPERTY_ROUTES: [(&str, bool); 5] = [
    ("/events", true),
    ("/action-interactions", true),
    ("/items", false),
    ("/users", false),
    ("/actions", false),
];

/// How a `properties` string is classified, independently of the operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// A JSON object with no reserved key: always accepted.
    Object,
    /// A JSON object using a reserved key: refused on the event streams only.
    ReservedKey,
    /// Not a JSON object (malformed, or a non-object JSON value): always refused.
    NotAnObject,
}

/// A `properties` payload for the route `route`, in a request that is otherwise valid.
fn body_with_properties(route: &str, properties: &str) -> Value {
    match route {
        "/events" => put_events_body(
            "tracker-1",
            "session-1",
            vec![event("click", 1_764_000_000.0, json!({ "properties": properties }))],
        ),
        "/action-interactions" => put_interactions_body(
            "tracker-1",
            vec![interaction(
                "action-1",
                1_764_000_000.0,
                json!({ "properties": properties }),
            )],
        ),
        "/items" => json!({
            "datasetArn": ITEMS_DATASET,
            "items": [{ "itemId": "item-1", "properties": properties }],
        }),
        "/users" => json!({
            "datasetArn": USERS_DATASET,
            "users": [{ "userId": "user-1", "properties": properties }],
        }),
        "/actions" => json!({
            "datasetArn": ACTIONS_DATASET,
            "actions": [{ "actionId": "action-1", "properties": properties }],
        }),
        other => panic!("no body builder for {other}"),
    }
}

#[tokio::test]
async fn properties_must_be_a_json_object_and_the_event_streams_reserve_six_keys() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");
    emulator.seed_dataset(ITEMS_DATASET);
    emulator.seed_dataset(USERS_DATASET);
    emulator.seed_dataset(ACTIONS_DATASET);

    // Rows differ along the axis the rule generalises over: JSON form and value type,
    // which reserved name a key uses, and the casing it uses it in. The reserved names
    // themselves come from `RESERVED_PROPERTY_KEYS`, which cites the model docs.
    let mut cases: Vec<(String, Shape)> = vec![
        (r#"{"numberOfRatings":"12"}"#.to_string(), Shape::Object),
        ("{}".to_string(), Shape::Object),
        (
            r#"{"nested":{"a":[1,2,3]},"count":12,"flag":true,"absent":null}"#.to_string(),
            Shape::Object,
        ),
        // A key that merely CONTAINS a reserved name is not a reserved key.
        (
            r#"{"sessionIdentifier":"s","impressionCount":3}"#.to_string(),
            Shape::Object,
        ),
        (r#"{"numberOfRatings":}"#.to_string(), Shape::NotAnObject),
        (r#"{"numberOfRatings":"12""#.to_string(), Shape::NotAnObject),
        ("not json at all".to_string(), Shape::NotAnObject),
        (r#"[{"numberOfRatings":"12"}]"#.to_string(), Shape::NotAnObject),
        (r#""12""#.to_string(), Shape::NotAnObject),
        ("12".to_string(), Shape::NotAnObject),
    ];
    // Every reserved name, in three casings each — the rule is case insensitive, and the
    // issue cited only `sessionId`.
    for reserved in RESERVED_PROPERTY_KEYS {
        for key in [
            reserved.to_string(),
            reserved.to_uppercase(),
            reserved.to_lowercase(),
        ] {
            cases.push((
                format!("{{{:?}:\"x\",\"other\":1}}", key),
                Shape::ReservedKey,
            ));
        }
    }

    for (route, reserved_applies) in PROPERTY_ROUTES {
        for (properties, shape) in &cases {
            let case = format!("{route} properties={properties}");
            let reply = emulator
                .post(route, &body_with_properties(route, properties))
                .await;
            let refused = match shape {
                Shape::NotAnObject => true,
                Shape::ReservedKey => reserved_applies,
                Shape::Object => false,
            };
            if refused {
                assert_refused(&case, &reply, 400, "InvalidInputException");
            } else {
                assert_accepted(&case, &reply);
            }
        }
    }

    // A refused batch ingests nothing, so only the accepted rows are in the stream: the
    // four `Shape::Object` rows, each a distinct (generated) event id.
    let events = emulator.stored_events("tracker-1");
    assert_eq!(
        events.len(),
        4,
        "expected only the four accepted `properties` rows to be ingested, got {:?}",
        event_ids(&events)
    );
    assert!(
        events
            .iter()
            .all(|event| event.properties.as_ref().is_some_and(Value::is_object)),
        "expected every stored event to hold its properties as a JSON object, got {:?}",
        events
            .iter()
            .map(|event| event.properties.clone())
            .collect::<Vec<_>>()
    );
}

/// A batch is all-or-nothing: the call has one status, so one unusable record in it
/// means none of the batch is stored.
#[tokio::test]
async fn a_batch_with_one_unusable_record_ingests_none_of_it() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");
    emulator.seed_dataset(ITEMS_DATASET);

    let events = emulator
        .post(
            "/events",
            &put_events_body(
                "tracker-1",
                "session-1",
                vec![
                    event("click", 1.0, json!({ "eventId": "good-1" })),
                    event(
                        "click",
                        2.0,
                        json!({ "eventId": "bad-1", "properties": r#"{"sessionId":"x"}"# }),
                    ),
                ],
            ),
        )
        .await;
    assert_refused("mixed event batch", &events, 400, "InvalidInputException");
    assert!(
        emulator.stored_events("tracker-1").is_empty(),
        "case \"mixed event batch\": expected no event to be ingested, got {:?}",
        event_ids(&emulator.stored_events("tracker-1"))
    );

    let items = emulator
        .post(
            "/items",
            &json!({
                "datasetArn": ITEMS_DATASET,
                "items": [
                    { "itemId": "item-good", "properties": r#"{"genre":"Horror|Action"}"# },
                    { "itemId": "item-bad", "properties": "{" },
                ],
            }),
        )
        .await;
    assert_refused("mixed item batch", &items, 400, "InvalidInputException");
    assert!(
        emulator
            .stored_records(ITEMS_DATASET, MetadataKind::Items)
            .is_empty(),
        "case \"mixed item batch\": expected no item to be ingested, got {:?}",
        emulator.stored_records(ITEMS_DATASET, MetadataKind::Items)
    );
}

#[tokio::test]
async fn an_unregistered_target_is_refused_by_every_operation() {
    let emulator = Emulator::new();

    // Every operation whose target this emulator must resolve, with a target it does not
    // know. The dataset rows vary the ARN along its pattern (partition, region, account,
    // resource path); the tracker row varies the id form.
    //
    // A `datasetArn` that resolves to no dataset is an INPUT fault, not a not-found, and
    // the refusal names the member rather than echoing the ARN.
    let unknown_datasets = [
        "arn:aws:personalize:us-east-1:123456789012:dataset/unknown/ITEMS",
        "arn:aws-cn:personalize:cn-north-1:210987654321:dataset/other/USERS",
        "arn:aws-us-gov:personalize:us-gov-west-1::dataset/no-account/ACTIONS",
    ];
    for dataset_arn in unknown_datasets {
        for (route, body) in [
            (
                "/items",
                json!({ "datasetArn": dataset_arn, "items": [{ "itemId": "item-1" }] }),
            ),
            (
                "/users",
                json!({ "datasetArn": dataset_arn, "users": [{ "userId": "user-1" }] }),
            ),
            (
                "/actions",
                json!({ "datasetArn": dataset_arn, "actions": [{ "actionId": "action-1" }] }),
            ),
        ] {
            let case = format!("{route} datasetArn={dataset_arn}");
            let reply = emulator.post(route, &body).await;
            assert_refused(&case, &reply, 400, "InvalidInputException");
            assert!(
                reply.body.contains(INVALID_DATASET_ARN_MESSAGE)
                    && !reply.body.contains(dataset_arn),
                "case {case:?}: expected the message {INVALID_DATASET_ARN_MESSAGE:?} and no \
                 echo of the submitted ARN, got {:?}",
                reply.body
            );
        }
    }

    // A `trackingId` this service can ingest no action-interaction stream through is an
    // INPUT fault too, stated without echoing the submitted id.
    for tracking_id in ["unknown-tracker", "1234567890", "a"] {
        let case = format!("/action-interactions trackingId={tracking_id}");
        let reply = emulator
            .post(
                "/action-interactions",
                &put_interactions_body(
                    tracking_id,
                    vec![interaction("action-1", 1_764_000_000.0, json!({}))],
                ),
            )
            .await;
        assert_refused(&case, &reply, 400, "InvalidInputException");
        assert!(
            reply.body.contains(ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE),
            "case {case:?}: expected the message \
             {ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE:?}, got {:?}",
            reply.body
        );
        assert!(
            emulator.stored_interactions(tracking_id).is_empty(),
            "case {case:?}: a refused call must persist nothing, got {:?}",
            emulator.stored_interactions(tracking_id)
        );
    }

    // The target is resolved first: a request that is wrong about BOTH the target and a
    // record answers for the target, the stronger and more specific fault.
    for (case, route, body, status, error_type) in [
        (
            "/items unknown dataset and malformed properties",
            "/items",
            json!({
                "datasetArn": "arn:aws:personalize:us-east-1:123456789012:dataset/unknown/ITEMS",
                "items": [{ "itemId": "item-1", "properties": "{" }],
            }),
            400,
            "InvalidInputException",
        ),
        (
            "/users unknown dataset and malformed properties",
            "/users",
            json!({
                "datasetArn": "arn:aws:personalize:us-east-1:123456789012:dataset/unknown/USERS",
                "users": [{ "userId": "user-1", "properties": "not json" }],
            }),
            400,
            "InvalidInputException",
        ),
        (
            "/action-interactions unknown tracker and a reserved properties key",
            "/action-interactions",
            json!({
                "trackingId": "unknown-tracker",
                "actionInteractions": [{
                    "actionId": "action-1",
                    "sessionId": "session-1",
                    "timestamp": 1_764_000_000,
                    "eventType": "Taken",
                    "properties": r#"{"sessionId":"x"}"#,
                }],
            }),
            400,
            "InvalidInputException",
        ),
    ] {
        let reply = emulator.post(route, &body).await;
        assert_refused(case, &reply, status, error_type);
    }

    // Registering the targets is the only difference, and each now ingests through the
    // operation that matches the dataset type its ARN names.
    for (dataset_arn, route, kind, body) in [
        (
            unknown_datasets[0],
            "/items",
            MetadataKind::Items,
            json!({ "datasetArn": unknown_datasets[0], "items": [{ "itemId": "item-1" }] }),
        ),
        (
            unknown_datasets[1],
            "/users",
            MetadataKind::Users,
            json!({ "datasetArn": unknown_datasets[1], "users": [{ "userId": "user-1" }] }),
        ),
        (
            unknown_datasets[2],
            "/actions",
            MetadataKind::Actions,
            json!({ "datasetArn": unknown_datasets[2], "actions": [{ "actionId": "action-1" }] }),
        ),
    ] {
        emulator.seed_dataset(dataset_arn);
        let case = format!("registered {route} datasetArn={dataset_arn}");
        let reply = emulator.post(route, &body).await;
        assert_accepted(&case, &reply);
        let stored = emulator.stored_records(dataset_arn, kind);
        assert_eq!(
            stored.len(),
            1,
            "case {case:?}: expected exactly the record it carried, got {:?}",
            stored.keys().collect::<Vec<_>>()
        );
    }

    for tracking_id in ["unknown-tracker", "1234567890", "a"] {
        emulator.seed_tracker(tracking_id);
        let case = format!("registered /action-interactions trackingId={tracking_id}");
        let reply = emulator
            .post(
                "/action-interactions",
                &put_interactions_body(
                    tracking_id,
                    vec![interaction("action-1", 1_764_000_000.0, json!({}))],
                ),
            )
            .await;
        assert_accepted(&case, &reply);
        assert_eq!(
            emulator.stored_interactions(tracking_id).len(),
            1,
            "case {case:?}: expected one persisted interaction, got {:?}",
            emulator.stored_interactions(tracking_id)
        );
    }
}

/// `PutEvents` serves only a tracker this emulator knows, like its four siblings; it
/// models no `ResourceNotFoundException`, so the refusal is its one modelled error.
#[tokio::test]
async fn put_events_refuses_a_tracking_id_it_does_not_know() {
    let emulator = Emulator::new();

    // Rows vary the id form: words, digits, the 1-char minimum, the 256-char maximum.
    let unknown = [
        "fresh-tracker".to_string(),
        "1234567890".to_string(),
        "a".to_string(),
        "t".repeat(256),
    ];
    for tracking_id in &unknown {
        let case = format!("/events trackingId={tracking_id}");
        let reply = emulator
            .post(
                "/events",
                &put_events_body(
                    tracking_id,
                    "session-1",
                    vec![event("click", 1_764_000_000.0, json!({ "eventId": "e-1" }))],
                ),
            )
            .await;
        assert_refused(&case, &reply, 400, "InvalidInputException");
        assert!(
            emulator.stored_events(tracking_id).is_empty(),
            "case {case:?}: a refused call must persist nothing, got {:?}",
            event_ids(&emulator.stored_events(tracking_id))
        );
    }

    // Registering the tracker is the only difference, and the identical call ingests.
    for tracking_id in &unknown {
        emulator.seed_tracker(tracking_id);
        let case = format!("registered /events trackingId={tracking_id}");
        let reply = emulator
            .post(
                "/events",
                &put_events_body(
                    tracking_id,
                    "session-1",
                    vec![event("click", 1_764_000_000.0, json!({ "eventId": "e-1" }))],
                ),
            )
            .await;
        assert_accepted(&case, &reply);
        assert_eq!(
            event_ids(&emulator.stored_events(tracking_id)),
            vec!["e-1".to_string()],
            "case {case:?}: expected the event in that tracker's own stream"
        );
    }

    // Registering a tracker that already ingested is idempotent: the stream stands.
    emulator.seed_tracker("fresh-tracker");
    assert_eq!(
        event_ids(&emulator.stored_events("fresh-tracker")),
        vec!["e-1".to_string()],
        "registering an existing tracker must not discard its stream"
    );

    // A tracker marked in use refuses `PutActionInteractions` with the modelled 409 —
    // and still ingests events, because `PutEvents` models no such error.
    emulator.mark_tracker_in_use("fresh-tracker");
    let reply = emulator
        .post(
            "/action-interactions",
            &put_interactions_body(
                "fresh-tracker",
                vec![interaction("action-1", 1_764_000_000.0, json!({}))],
            ),
        )
        .await;
    assert_refused(
        "/action-interactions on an in-use tracker",
        &reply,
        409,
        "ResourceInUseException",
    );
    assert_accepted(
        "/events on an in-use tracker",
        &emulator
            .post(
                "/events",
                &put_events_body(
                    "fresh-tracker",
                    "session-1",
                    vec![event("click", 2.0, json!({ "eventId": "e-2" }))],
                ),
            )
            .await,
    );
}

#[tokio::test]
async fn an_in_use_dataset_refuses_every_metadata_put() {
    let emulator = Emulator::new();
    for dataset_arn in [ITEMS_DATASET, USERS_DATASET, ACTIONS_DATASET] {
        emulator.mark_dataset_in_use(dataset_arn);
    }

    for (route, dataset_arn, kind, body) in [
        (
            "/items",
            ITEMS_DATASET,
            MetadataKind::Items,
            json!({ "datasetArn": ITEMS_DATASET, "items": [{ "itemId": "item-1" }] }),
        ),
        (
            "/users",
            USERS_DATASET,
            MetadataKind::Users,
            json!({ "datasetArn": USERS_DATASET, "users": [{ "userId": "user-1" }] }),
        ),
        (
            "/actions",
            ACTIONS_DATASET,
            MetadataKind::Actions,
            json!({ "datasetArn": ACTIONS_DATASET, "actions": [{ "actionId": "action-1" }] }),
        ),
    ] {
        let case = format!("{route} on an in-use dataset");
        let reply = emulator.post(route, &body).await;
        assert_refused(&case, &reply, 409, "ResourceInUseException");
        assert!(
            emulator.stored_records(dataset_arn, kind).is_empty(),
            "case {case:?}: a refused call must persist nothing, got {:?}",
            emulator.stored_records(dataset_arn, kind)
        );
    }
}

/// One batch of event ids as sent, and the stream the tracker must hold afterwards.
struct DedupCase {
    label: &'static str,
    /// `None` is an event whose caller omitted `eventId`.
    batch: Vec<Option<&'static str>>,
    /// The caller-supplied ids expected in the stream, in arrival order — every one of
    /// them, a repeat included.
    expected_supplied: Vec<&'static str>,
    /// How many events of the batch get a generated id.
    expected_generated: usize,
    /// How many events of the batch model training uses: the FIRST event under each id.
    expected_trained: usize,
}

#[tokio::test]
async fn a_repeated_event_id_is_ingested_and_only_kept_out_of_model_training() {
    // Rows differ along batch size, how often an id repeats, where the repeat sits, and
    // how many ids are omitted. The rule: every event a call carries is ingested, and the
    // only consequence of an id the stream has already seen is that model training does
    // not use that event ("Any subsequent events after the first with the same event ID
    // are not used in model training"); an omitted id is generated.
    let cases = [
        DedupCase {
            label: "one id, sent once",
            batch: vec![Some("e-1")],
            expected_supplied: vec!["e-1"],
            expected_generated: 0,
            expected_trained: 1,
        },
        DedupCase {
            label: "the same id twice in one batch",
            batch: vec![Some("e-1"), Some("e-1")],
            expected_supplied: vec!["e-1", "e-1"],
            expected_generated: 0,
            expected_trained: 1,
        },
        DedupCase {
            label: "a repeat between two distinct ids",
            batch: vec![Some("e-1"), Some("e-2"), Some("e-1"), Some("e-3")],
            expected_supplied: vec!["e-1", "e-2", "e-1", "e-3"],
            expected_generated: 0,
            expected_trained: 3,
        },
        DedupCase {
            label: "every id omitted",
            batch: vec![None, None, None],
            expected_supplied: vec![],
            expected_generated: 3,
            expected_trained: 3,
        },
        DedupCase {
            label: "omitted ids around a repeated one",
            batch: vec![Some("e-1"), None, Some("e-1"), None],
            expected_supplied: vec!["e-1", "e-1"],
            expected_generated: 2,
            expected_trained: 3,
        },
        DedupCase {
            label: "a full batch of ten, half of them repeats",
            batch: vec![
                Some("a"),
                Some("b"),
                Some("c"),
                Some("d"),
                Some("e"),
                Some("a"),
                Some("b"),
                Some("c"),
                Some("d"),
                Some("e"),
            ],
            expected_supplied: vec!["a", "b", "c", "d", "e", "a", "b", "c", "d", "e"],
            expected_generated: 0,
            expected_trained: 5,
        },
    ];

    for case in &cases {
        let label = case.label;
        // A fresh emulator per row, so each row's stream is only its own batch.
        let emulator = Emulator::new();
        emulator.seed_tracker("tracker-1");

        let events: Vec<Value> = case
            .batch
            .iter()
            .enumerate()
            .map(|(index, event_id)| {
                let extra = match event_id {
                    Some(id) => json!({ "eventId": id }),
                    None => json!({}),
                };
                event("click", 1_764_000_000.0 + index as f64, extra)
            })
            .collect();
        let body = put_events_body("tracker-1", "session-1", events);

        let first = emulator.post("/events", &body).await;
        assert_accepted(label, &first);

        // Every event the call carried is in the stream — a repeat is a record of the
        // stream like any other, so the batch's length is the stream's.
        let expected_len = case.batch.len();
        let stored = emulator.stored_events("tracker-1");
        assert_eq!(
            stored.len(),
            expected_len,
            "case {label:?}: expected {expected_len} stored events, got {:?}",
            event_ids(&stored)
        );
        let supplied: Vec<String> = stored
            .iter()
            .map(|event| event.event_id.clone())
            .filter(|id| case.expected_supplied.contains(&id.as_str()))
            .collect();
        assert_eq!(
            supplied,
            case.expected_supplied
                .iter()
                .map(|id| (*id).to_string())
                .collect::<Vec<_>>(),
            "case {label:?}: expected every id the caller sent, in arrival order, got {:?}",
            event_ids(&stored)
        );
        let generated: Vec<String> = event_ids(&stored)
            .into_iter()
            .filter(|id| !case.expected_supplied.contains(&id.as_str()))
            .collect();
        assert_eq!(
            generated.len(),
            case.expected_generated,
            "case {label:?}: expected {} generated ids, got {generated:?}",
            case.expected_generated
        );
        let mut distinct = generated.clone();
        distinct.sort();
        distinct.dedup();
        assert_eq!(
            distinct.len(),
            generated.len(),
            "case {label:?}: a generated event id must be unique, got {generated:?}"
        );
        assert!(
            generated.iter().all(|id| !id.is_empty() && id.len() <= 256),
            "case {label:?}: a generated event id must satisfy length 1..256, got {generated:?}"
        );

        // The one thing a repeated id costs its event: model training. The first event
        // under each id is used, every later one is not.
        assert_training_eligibility(label, &stored, case.expected_trained);

        // Replaying the identical call ingests the batch a second time — nothing is
        // discarded — and no id the stream already held is used in training again, while
        // each omitted id is a new event and so a first.
        let replay = emulator.post("/events", &body).await;
        assert_accepted(label, &replay);
        let after = emulator.stored_events("tracker-1");
        assert_eq!(
            after.len(),
            expected_len * 2,
            "case {label:?}: a replay must ingest its whole batch again, got {:?}",
            event_ids(&after)
        );
        assert_training_eligibility(
            label,
            &after,
            case.expected_trained + case.expected_generated,
        );
    }
}

/// The training half of the rule, over a stream as it stands: an event is used in model
/// training exactly when it is the FIRST the stream holds under its own event id, and
/// `expected_trained` of them are.
fn assert_training_eligibility(label: &str, stored: &[StoredEvent], expected_trained: usize) {
    let mut seen: Vec<&str> = Vec::new();
    for (position, held) in stored.iter().enumerate() {
        let first = !seen.contains(&held.event_id.as_str());
        assert_eq!(
            held.used_in_model_training, first,
            "case {label:?}: event {position} ({:?}) is{} the first with its id, so \
             used_in_model_training must be {first}, got {}",
            held.event_id,
            if first { "" } else { " not" },
            held.used_in_model_training
        );
        seen.push(&held.event_id);
    }
    let trained = stored
        .iter()
        .filter(|held| held.used_in_model_training)
        .count();
    assert_eq!(
        trained, expected_trained,
        "case {label:?}: expected {expected_trained} events used in model training, got \
         {trained} of {:?}",
        event_ids(stored)
    );
}

#[tokio::test]
async fn a_repeated_action_interaction_id_is_ingested_too() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    let body = put_interactions_body(
        "tracker-1",
        vec![
            interaction("action-1", 1.0, json!({ "eventId": "i-1" })),
            interaction("action-2", 2.0, json!({ "eventId": "i-1" })),
            interaction("action-3", 3.0, json!({})),
        ],
    );
    assert_accepted("interaction batch", &emulator.post("/action-interactions", &body).await);

    let stored = emulator.stored_interactions("tracker-1");
    assert_eq!(
        stored.len(),
        3,
        "expected every interaction the call carried to be ingested, got {:?}",
        stored
            .iter()
            .map(|held| (held.event_id.clone(), held.action_id.clone()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        stored
            .iter()
            .map(|held| held.action_id.clone())
            .collect::<Vec<_>>(),
        vec![
            "action-1".to_string(),
            "action-2".to_string(),
            "action-3".to_string()
        ],
        "expected the interactions in arrival order, got {stored:?}"
    );
    assert_eq!(
        stored
            .iter()
            .map(|held| held.used_in_model_training)
            .collect::<Vec<_>>(),
        vec![true, false, true],
        "expected only the SECOND interaction with the repeated id to be kept out of \
         model training, got {stored:?}"
    );
    assert!(
        !stored[2].event_id.is_empty(),
        "expected a generated id for the interaction that omitted one, got {:?}",
        stored[2]
    );

    let replay = emulator.post("/action-interactions", &body).await;
    assert_accepted("interaction replay", &replay);
    let after = emulator.stored_interactions("tracker-1");
    assert_eq!(
        after.len(),
        6,
        "a replay ingests its whole batch again, got {}",
        after.len()
    );
    assert_eq!(
        after
            .iter()
            .filter(|held| held.used_in_model_training)
            .count(),
        3,
        "after the replay only the first interaction under each id — the caller's one — is \
         used in model training, beside the two generated ids, got {after:?}"
    );
}

/// The two streams feed two different datasets (Item interactions and Action
/// interactions), so each reads its OWN ids: one id used in both names two
/// different events.
#[tokio::test]
async fn the_two_streams_of_a_tracker_read_their_own_event_ids() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    for shared_id in ["shared-1", "shared-2"] {
        assert_accepted(
            shared_id,
            &emulator
                .post(
                    "/events",
                    &put_events_body(
                        "tracker-1",
                        "session-1",
                        vec![event("click", 1.0, json!({ "eventId": shared_id }))],
                    ),
                )
                .await,
        );
        assert_accepted(
            shared_id,
            &emulator
                .post(
                    "/action-interactions",
                    &put_interactions_body(
                        "tracker-1",
                        vec![interaction("action-1", 1.0, json!({ "eventId": shared_id }))],
                    ),
                )
                .await,
        );
    }

    assert_eq!(
        event_ids(&emulator.stored_events("tracker-1")),
        vec!["shared-1".to_string(), "shared-2".to_string()],
        "expected the item-interaction stream to hold both ids once"
    );
    assert_eq!(
        emulator
            .stored_interactions("tracker-1")
            .iter()
            .map(|held| held.event_id.clone())
            .collect::<Vec<_>>(),
        vec!["shared-1".to_string(), "shared-2".to_string()],
        "expected the action-interaction stream to hold the same ids once each: an id of \
         the other stream must not hide an interaction"
    );
}

/// One metadata kind: the route, the dataset of that kind it is addressed through, and
/// how a record of it is named in a request.
struct MetadataCase {
    route: &'static str,
    dataset: &'static str,
    kind: MetadataKind,
    collection: &'static str,
    id_member: &'static str,
}

const METADATA_CASES: [MetadataCase; 3] = [
    MetadataCase {
        route: "/items",
        dataset: ITEMS_DATASET,
        kind: MetadataKind::Items,
        collection: "items",
        id_member: "itemId",
    },
    MetadataCase {
        route: "/users",
        dataset: USERS_DATASET,
        kind: MetadataKind::Users,
        collection: "users",
        id_member: "userId",
    },
    MetadataCase {
        route: "/actions",
        dataset: ACTIONS_DATASET,
        kind: MetadataKind::Actions,
        collection: "actions",
        id_member: "actionId",
    },
];

/// One round of metadata puts: the records as SENT, and every record the dataset must
/// hold afterwards. Each entry is `(id, raw properties)`.
struct MetadataRound {
    label: &'static str,
    batch: &'static [(&'static str, Option<&'static str>)],
    expected: &'static [(&'static str, Option<&'static str>)],
}

#[tokio::test]
async fn a_repeated_metadata_id_replaces_its_record_rather_than_adding_one() {
    let emulator = Emulator::new();
    for case in &METADATA_CASES {
        emulator.seed_dataset(case.dataset);
    }

    // Rows differ along record count, which ids repeat, and the properties the repeat
    // carries (a new value, a different key set, or none at all).
    let rounds = [
        MetadataRound {
            label: "first put of two records",
            batch: &[
                ("record-1", Some(r#"{"genre":"Horror|Action"}"#)),
                ("record-2", None),
            ],
            expected: &[
                ("record-1", Some(r#"{"genre":"Horror|Action"}"#)),
                ("record-2", None),
            ],
        },
        MetadataRound {
            label: "re-put one id with new properties",
            batch: &[("record-1", Some(r#"{"genre":"Comedy"}"#))],
            expected: &[
                ("record-1", Some(r#"{"genre":"Comedy"}"#)),
                ("record-2", None),
            ],
        },
        MetadataRound {
            label: "re-put one id with a different key set",
            batch: &[("record-2", Some(r#"{"a":1,"b":{"c":2}}"#))],
            expected: &[
                ("record-1", Some(r#"{"genre":"Comedy"}"#)),
                ("record-2", Some(r#"{"a":1,"b":{"c":2}}"#)),
            ],
        },
        MetadataRound {
            label: "re-put one id with no properties, and add a third",
            batch: &[("record-1", None), ("record-3", Some("{}"))],
            expected: &[
                ("record-1", None),
                ("record-2", Some(r#"{"a":1,"b":{"c":2}}"#)),
                ("record-3", Some("{}")),
            ],
        },
    ];

    for case in &METADATA_CASES {
        for round in &rounds {
            let MetadataRound {
                label,
                batch,
                expected,
            } = round;
            let records: Vec<Value> = batch
                .iter()
                .map(|(id, properties)| {
                    let mut value = json!({ case.id_member: id });
                    if let Some(properties) = properties {
                        value
                            .as_object_mut()
                            .expect("record is an object")
                            .insert("properties".to_string(), json!(properties));
                    }
                    value
                })
                .collect();
            let body = json!({
                "datasetArn": case.dataset,
                case.collection: records,
            });

            let case_label = format!("{} {label}", case.route);
            assert_accepted(&case_label, &emulator.post(case.route, &body).await);

            let stored = emulator.stored_records(case.dataset, case.kind);
            assert_eq!(
                stored.keys().cloned().collect::<Vec<_>>(),
                expected
                    .iter()
                    .map(|(id, _)| (*id).to_string())
                    .collect::<Vec<_>>(),
                "case {case_label:?}: expected one record per id, got {:?}",
                stored.keys().collect::<Vec<_>>()
            );
            for (id, properties) in expected.iter() {
                let record = stored.get(*id).expect("record just asserted present");
                let expected_properties: Option<Value> = properties
                    .map(|raw| serde_json::from_str(raw).expect("expected properties are JSON"));
                assert_eq!(
                    record.properties, expected_properties,
                    "case {case_label:?}: expected {id} to hold {expected_properties:?}, got {:?}",
                    record.properties
                );
                assert_eq!(
                    record.id, *id,
                    "case {case_label:?}: a record must know its own id, got {:?}",
                    record.id
                );
            }
        }
    }
}

/// The whole of an event is persisted: the members it carried, and the session and user
/// of the call that carried it (those are per request, not per event).
#[tokio::test]
async fn an_ingested_event_keeps_every_member_and_the_calls_session_and_user() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    // `sentAt` rows span the epoch-seconds axis: zero, a whole second, and a fractional
    // one (restJson1 binds a timestamp in a JSON body as epoch seconds).
    for (label, sent_at) in [
        ("epoch", 0.0_f64),
        ("whole seconds", 1_764_000_000.0),
        ("fractional seconds", 1_764_000_000.25),
    ] {
        let body = json!({
            "trackingId": "tracker-1",
            "sessionId": format!("session-{label}"),
            "userId": "user-1",
            "eventList": [{
                "eventId": format!("e-{label}"),
                "eventType": "watch",
                "sentAt": sent_at,
                "itemId": "item-2",
                "eventValue": 2.5,
                "properties": r#"{"numberOfRatings":"12"}"#,
                "recommendationId": "rid-1",
                "impression": ["item-1", "item-2", "item-3"],
                "metricAttribution": { "eventAttributionSource": "thirdPartySite" },
            }],
        });
        assert_accepted(label, &emulator.post("/events", &body).await);

        let stored = emulator.stored_events("tracker-1");
        let event = stored
            .iter()
            .find(|event| event.event_id == format!("e-{label}"))
            .unwrap_or_else(|| panic!("case {label:?}: event not ingested, got {stored:?}"));
        assert_eq!(
            event.session_id,
            format!("session-{label}"),
            "case {label:?}: expected the call's sessionId, got {:?}",
            event.session_id
        );
        assert_eq!(
            event.user_id.as_deref(),
            Some("user-1"),
            "case {label:?}: expected the call's userId, got {:?}",
            event.user_id
        );
        assert_eq!(
            event.event_type, "watch",
            "case {label:?}: expected the event type as sent, got {:?}",
            event.event_type
        );
        let seconds = event.sent_at.as_secs_f64();
        assert!(
            (seconds - sent_at).abs() < 1e-6,
            "case {label:?}: expected sentAt {sent_at}, got {seconds}"
        );
        assert_eq!(
            event.item_id.as_deref(),
            Some("item-2"),
            "case {label:?}: expected the itemId as sent, got {:?}",
            event.item_id
        );
        assert_eq!(
            event.event_value,
            Some(2.5),
            "case {label:?}: expected the eventValue as sent, got {:?}",
            event.event_value
        );
        assert_eq!(
            event.properties,
            Some(json!({ "numberOfRatings": "12" })),
            "case {label:?}: expected the properties as a JSON object, got {:?}",
            event.properties
        );
        assert_eq!(
            event.recommendation_id.as_deref(),
            Some("rid-1"),
            "case {label:?}: expected the recommendationId as sent, got {:?}",
            event.recommendation_id
        );
        assert_eq!(
            event.impression,
            vec![
                "item-1".to_string(),
                "item-2".to_string(),
                "item-3".to_string()
            ],
            "case {label:?}: expected the impression list in order, got {:?}",
            event.impression
        );
        assert_eq!(
            event
                .metric_attribution
                .as_ref()
                .map(|attribution| attribution.event_attribution_source.clone()),
            Some("thirdPartySite".to_string()),
            "case {label:?}: expected the metric attribution source, got {:?}",
            event.metric_attribution
        );
    }
}

/// The bootstrap issue's own sequence, end to end: seed, put metadata, put events,
/// replay, put action interactions, and an unknown dataset.
#[tokio::test]
async fn the_reported_ingestion_sequence_works_end_to_end() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");
    // The issue's step 1 seeds one ARN; each metadata kind is addressed through the
    // dataset of its own type, which is how the real control plane mints them.
    emulator.seed_dataset(ITEMS_DATASET);
    emulator.seed_dataset(USERS_DATASET);
    emulator.seed_dataset(ACTIONS_DATASET);

    assert_accepted(
        "PutItems",
        &emulator
            .post(
                "/items",
                &json!({
                    "datasetArn": ITEMS_DATASET,
                    "items": [
                        { "itemId": "item-1", "properties": r#"{"genre":"Horror|Action"}"# },
                        { "itemId": "item-2" },
                    ],
                }),
            )
            .await,
    );
    assert_accepted(
        "PutUsers",
        &emulator
            .post(
                "/users",
                &json!({
                    "datasetArn": USERS_DATASET,
                    "users": [{ "userId": "user-1", "properties": r#"{"numberOfVideosWatched":"45"}"# }],
                }),
            )
            .await,
    );
    assert_accepted(
        "PutActions",
        &emulator
            .post(
                "/actions",
                &json!({
                    "datasetArn": ACTIONS_DATASET,
                    "actions": [{ "actionId": "action-1", "properties": r#"{"value":"100"}"# }],
                }),
            )
            .await,
    );

    let events = put_events_body(
        "tracker-1",
        "session-1",
        vec![
            event(
                "click",
                1_764_000_000.0,
                json!({ "eventId": "e-1", "itemId": "item-1", "eventValue": 1.0 }),
            ),
            event("watch", 1_764_000_001.0, json!({ "itemId": "item-2" })),
        ],
    );
    assert_accepted("PutEvents", &emulator.post("/events", &events).await);
    let after_first = emulator.stored_events("tracker-1");
    assert_eq!(
        after_first.len(),
        2,
        "expected both events in the stream, got {:?}",
        event_ids(&after_first)
    );

    assert_accepted("PutEvents replay", &emulator.post("/events", &events).await);
    let after_replay = emulator.stored_events("tracker-1");
    assert_eq!(
        after_replay
            .iter()
            .filter(|event| event.event_id == "e-1")
            .map(|event| event.used_in_model_training)
            .collect::<Vec<bool>>(),
        vec![true, false],
        "expected the replayed e-1 ingested beside the first and kept out of model \
         training, got {:?}",
        event_ids(&after_replay)
    );

    assert_accepted(
        "PutActionInteractions",
        &emulator
            .post(
                "/action-interactions",
                &put_interactions_body(
                    "tracker-1",
                    vec![interaction(
                        "action-1",
                        1_764_000_002.0,
                        json!({ "userId": "user-1" }),
                    )],
                ),
            )
            .await,
    );
    assert_eq!(
        emulator.stored_interactions("tracker-1").len(),
        1,
        "expected one persisted action interaction, got {:?}",
        emulator.stored_interactions("tracker-1")
    );

    let unknown = emulator
        .post(
            "/items",
            &json!({
                "datasetArn": "arn:aws:personalize:us-east-1:123456789012:dataset/unknown/ITEMS",
                "items": [{ "itemId": "item-1" }],
            }),
        )
        .await;
    assert_refused("PutItems unknown dataset", &unknown, 400, "InvalidInputException");
}

// ---------------------------------------------------------------------------
// The store's capacity: this emulator ingests forever, so every growth site is
// bounded. These are the bounds `src/state.rs` documents.
// ---------------------------------------------------------------------------

/// The modelled constraints are refused before a handler runs, so an ingestion call is
/// never evaluated against a request the real service would reject outright.
#[tokio::test]
async fn the_modelled_constraints_on_a_request_are_refused_with_400() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");
    emulator.seed_dataset(ITEMS_DATASET);

    let over_long = "x".repeat(257);
    let eleven_items: Vec<Value> = (0..11)
        .map(|index| json!({ "itemId": format!("item-{index}") }))
        .collect();
    let eleven_events: Vec<Value> = (0..11)
        .map(|index| event("click", index as f64, json!({})))
        .collect();

    // Each row breaks ONE modelled constraint: list length 1..10, id length 1..256,
    // the `datasetArn` pattern, a `@required` member, or `properties` length 1..N.
    let cases: Vec<(String, &str, Value)> = vec![
        (
            "items over the modelled maximum of 10".to_string(),
            "/items",
            json!({ "datasetArn": ITEMS_DATASET, "items": eleven_items }),
        ),
        (
            "an empty items list".to_string(),
            "/items",
            json!({ "datasetArn": ITEMS_DATASET, "items": [] }),
        ),
        (
            "an empty itemId".to_string(),
            "/items",
            json!({ "datasetArn": ITEMS_DATASET, "items": [{ "itemId": "" }] }),
        ),
        (
            "an itemId over 256 characters".to_string(),
            "/items",
            json!({ "datasetArn": ITEMS_DATASET, "items": [{ "itemId": over_long }] }),
        ),
        (
            "a datasetArn that is not an ARN".to_string(),
            "/items",
            json!({ "datasetArn": "not-an-arn", "items": [{ "itemId": "item-1" }] }),
        ),
        (
            "an empty datasetArn".to_string(),
            "/items",
            json!({ "datasetArn": "", "items": [{ "itemId": "item-1" }] }),
        ),
        (
            "an empty item properties string".to_string(),
            "/items",
            json!({
                "datasetArn": ITEMS_DATASET,
                "items": [{ "itemId": "item-1", "properties": "" }],
            }),
        ),
        (
            "events over the modelled maximum of 10".to_string(),
            "/events",
            put_events_body("tracker-1", "session-1", eleven_events),
        ),
        (
            "an event without its required eventType".to_string(),
            "/events",
            json!({
                "trackingId": "tracker-1",
                "sessionId": "session-1",
                "eventList": [{ "sentAt": 1_764_000_000 }],
            }),
        ),
        (
            "an empty sessionId".to_string(),
            "/events",
            put_events_body("tracker-1", "", vec![event("click", 1.0, json!({}))]),
        ),
        (
            "a trackingId over 256 characters".to_string(),
            "/events",
            put_events_body(
                &"t".repeat(257),
                "session-1",
                vec![event("click", 1.0, json!({}))],
            ),
        ),
        (
            "an action interaction without its required actionId".to_string(),
            "/action-interactions",
            json!({
                "trackingId": "tracker-1",
                "actionInteractions": [{
                    "sessionId": "session-1",
                    "timestamp": 1_764_000_000,
                    "eventType": "Taken",
                }],
            }),
        ),
    ];

    for (case, route, body) in cases {
        let reply = emulator.post(route, &body).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected the modelled constraint to be refused with HTTP 400, \
             got {} / {:?} {:?}",
            reply.status, reply.error_type, reply.body
        );
    }

    // Not one of them reached the store.
    assert!(
        emulator.stored_events("tracker-1").is_empty()
            && emulator.stored_interactions("tracker-1").is_empty()
            && emulator
                .stored_records(ITEMS_DATASET, MetadataKind::Items)
                .is_empty(),
        "a refused request must persist nothing, got {:?} / {:?} / {:?}",
        event_ids(&emulator.stored_events("tracker-1")),
        emulator.stored_interactions("tracker-1").len(),
        emulator.stored_records(ITEMS_DATASET, MetadataKind::Items)
    );
}

/// The modelled maximum batch size, shared by `eventList`, `actionInteractions`,
/// `items`, `users` and `actions` (all `len 1..10`).
const MAX_BATCH: usize = 10;

/// Ingest `count` events with ids `{prefix}-{n}` into `tracking_id`, in batches of the
/// modelled maximum, requiring every call to be accepted.
async fn ingest_events(emulator: &Emulator, tracking_id: &str, prefix: &str, count: usize) {
    for batch in 0..count / MAX_BATCH {
        let events: Vec<Value> = (0..MAX_BATCH)
            .map(|offset| {
                let index = batch * MAX_BATCH + offset;
                event(
                    "click",
                    index as f64,
                    json!({ "eventId": format!("{prefix}-{index}") }),
                )
            })
            .collect();
        let case = format!("batch {batch} of {prefix}");
        assert_accepted(
            &case,
            &emulator
                .post("/events", &put_events_body(tracking_id, "session-1", events))
                .await,
        );
    }
}

#[tokio::test]
async fn an_event_stream_retains_its_most_recent_records_and_forgets_what_it_dropped() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    ingest_events(&emulator, "tracker-1", "e", MAX_EVENTS_PER_TRACKER).await;
    let full = emulator.stored_events("tracker-1");
    assert_eq!(
        full.len(),
        MAX_EVENTS_PER_TRACKER,
        "case \"at the cap\": expected the stream to hold its cap, got {}",
        full.len()
    );
    assert_eq!(
        emulator.remembered_event_ids("tracker-1"),
        MAX_EVENTS_PER_TRACKER,
        "case \"at the cap\": the ids held must match the stream, got {}",
        emulator.remembered_event_ids("tracker-1")
    );

    // One batch past the cap drops exactly that many of the oldest records.
    let overflow: Vec<Value> = (0..MAX_BATCH)
        .map(|offset| {
            event(
                "click",
                offset as f64,
                json!({ "eventId": format!("overflow-{offset}") }),
            )
        })
        .collect();
    assert_accepted(
        "one batch past the cap",
        &emulator
            .post(
                "/events",
                &put_events_body("tracker-1", "session-1", overflow),
            )
            .await,
    );
    let after = emulator.stored_events("tracker-1");
    assert_eq!(
        after.len(),
        MAX_EVENTS_PER_TRACKER,
        "case \"one batch past the cap\": expected the stream to stay at its cap, got {}",
        after.len()
    );
    assert_eq!(
        after.first().map(|event| event.event_id.clone()),
        Some(format!("e-{MAX_BATCH}")),
        "case \"one batch past the cap\": expected the oldest {MAX_BATCH} records to be dropped, \
         got {:?}",
        after.first()
    );
    assert_eq!(
        after.last().map(|event| event.event_id.clone()),
        Some(format!("overflow-{}", MAX_BATCH - 1)),
        "case \"one batch past the cap\": expected the newest record last, got {:?}",
        after.last()
    );
    assert_eq!(
        emulator.remembered_event_ids("tracker-1"),
        MAX_EVENTS_PER_TRACKER,
        "case \"one batch past the cap\": the ids held must not outgrow the stream, got {}",
        emulator.remembered_event_ids("tracker-1")
    );

    // An id whose record fell out of retention is unseen again: the tracker does not hold
    // that event any more, so the next event sent under it is the first with that id.
    assert_accepted(
        "re-sending a dropped id",
        &emulator
            .post(
                "/events",
                &put_events_body(
                    "tracker-1",
                    "session-1",
                    vec![event("click", 1.0, json!({ "eventId": "e-0" }))],
                ),
            )
            .await,
    );
    let revived = emulator.stored_events("tracker-1");
    assert_eq!(
        revived.last().map(|event| event.event_id.clone()),
        Some("e-0".to_string()),
        "case \"re-sending a dropped id\": expected it ingested as a new event, got {:?}",
        revived.last()
    );
    assert_eq!(
        revived.len(),
        MAX_EVENTS_PER_TRACKER,
        "case \"re-sending a dropped id\": expected the stream to stay at its cap, got {}",
        revived.len()
    );
    assert!(
        revived
            .last()
            .is_some_and(|event| event.used_in_model_training),
        "case \"re-sending a dropped id\": the first event under an id is used in model \
         training, got {:?}",
        revived.last()
    );
    // And an id still in retention takes a SECOND record, which model training does not
    // use.
    assert_accepted(
        "re-sending a retained id",
        &emulator
            .post(
                "/events",
                &put_events_body(
                    "tracker-1",
                    "session-1",
                    vec![event("click", 1.0, json!({ "eventId": "overflow-0" }))],
                ),
            )
            .await,
    );
    let repeated: Vec<bool> = emulator
        .stored_events("tracker-1")
        .iter()
        .filter(|event| event.event_id == "overflow-0")
        .map(|event| event.used_in_model_training)
        .collect();
    assert_eq!(
        repeated,
        vec![true, false],
        "case \"re-sending a retained id\": expected both records under it, only the first \
         used in model training, got {repeated:?}"
    );
}

/// The push that ingests a record is also the push that evicts the oldest one, and which
/// records the stream holds under the arriving id is read AFTER that eviction: a record
/// whose own arrival drops the last record held under its id is the FIRST with that id, so
/// model training uses it. The suite in `src/state/event_stream` tables that rule over
/// both streams and over the positions a record under the arriving id can take.
#[tokio::test]
async fn a_record_that_evicts_the_last_record_under_its_id_is_the_first_with_that_id() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    // Distinct ids up to the cap, so the FRONT record is the only one held under "e-0".
    ingest_events(&emulator, "tracker-1", "e", MAX_EVENTS_PER_TRACKER).await;
    let full = emulator.stored_events("tracker-1");
    assert_training_eligibility("at the cap", &full, MAX_EVENTS_PER_TRACKER);

    // This very push drops that front record, which leaves the arriving one the only
    // record the stream holds under "e-0".
    assert_accepted(
        "the id of the record this push drops",
        &emulator
            .post(
                "/events",
                &put_events_body(
                    "tracker-1",
                    "session-1",
                    vec![event("click", 1.0, json!({ "eventId": "e-0" }))],
                ),
            )
            .await,
    );
    let after = emulator.stored_events("tracker-1");
    let held_under_the_dropped_id: Vec<bool> = after
        .iter()
        .filter(|event| event.event_id == "e-0")
        .map(|event| event.used_in_model_training)
        .collect();
    assert_eq!(
        held_under_the_dropped_id,
        vec![true],
        "case \"the id of the record this push drops\": the stream holds exactly one record \
         under that id — the arriving one — so it is the first with it and model training \
         uses it, got {held_under_the_dropped_id:?}"
    );
    assert_training_eligibility(
        "the id of the record this push drops",
        &after,
        MAX_EVENTS_PER_TRACKER,
    );
    assert_eq!(
        emulator.remembered_event_ids("tracker-1"),
        MAX_EVENTS_PER_TRACKER,
        "case \"the id of the record this push drops\": the ids held must not outgrow the \
         records retained, got {}",
        emulator.remembered_event_ids("tracker-1")
    );
}

#[tokio::test]
async fn an_action_interaction_stream_retains_its_most_recent_records() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    let batches = MAX_ACTION_INTERACTIONS_PER_TRACKER / MAX_BATCH + 1;
    for batch in 0..batches {
        let interactions: Vec<Value> = (0..MAX_BATCH)
            .map(|offset| {
                let index = batch * MAX_BATCH + offset;
                interaction(
                    "action-1",
                    index as f64,
                    json!({ "eventId": format!("i-{index}") }),
                )
            })
            .collect();
        let case = format!("interaction batch {batch}");
        assert_accepted(
            &case,
            &emulator
                .post(
                    "/action-interactions",
                    &put_interactions_body("tracker-1", interactions),
                )
                .await,
        );
    }

    let stored = emulator.stored_interactions("tracker-1");
    assert_eq!(
        stored.len(),
        MAX_ACTION_INTERACTIONS_PER_TRACKER,
        "expected the stream to stay at its cap, got {}",
        stored.len()
    );
    assert_eq!(
        stored.first().map(|held| held.event_id.clone()),
        Some(format!("i-{MAX_BATCH}")),
        "expected the oldest {MAX_BATCH} records to be dropped, got {:?}",
        stored.first()
    );
    assert_eq!(
        emulator.remembered_interaction_event_ids("tracker-1"),
        MAX_ACTION_INTERACTIONS_PER_TRACKER,
        "the ids held must not outgrow the stream, got {}",
        emulator.remembered_interaction_event_ids("tracker-1")
    );
}

#[tokio::test]
async fn the_registry_refuses_a_tracker_past_its_capacity_and_keeps_serving_the_known_ones() {
    let emulator = Emulator::new();

    // No modelled operation creates a tracker, so the capacity bounds the registry seam
    // itself: fill it, then the next unknown id is refused.
    for index in 0..MAX_EVENT_TRACKERS {
        emulator.seed_tracker(&format!("tracker-{index}"));
    }
    assert!(
        emulator
            .engine
            .state::<PersonalizeEventsState>()
            .lock()
            .register_event_tracker("one-too-many", None)
            .is_none(),
        "case \"one tracker too many\": the registry must refuse past its capacity"
    );
    assert!(
        emulator
            .engine
            .state::<PersonalizeEventsState>()
            .lock()
            .register_dataset(ITEMS_DATASET)
            .is_some(),
        "case \"one tracker too many\": the dataset registry is bounded separately"
    );

    // An unknown tracking id is refused at the wire, and nothing is minted for it.
    let past_capacity = emulator
        .post(
            "/events",
            &put_events_body(
                "one-too-many",
                "session-1",
                vec![event("click", 1.0, json!({ "eventId": "e-1" }))],
            ),
        )
        .await;
    assert_refused(
        "one tracker too many",
        &past_capacity,
        400,
        "InvalidInputException",
    );
    assert!(
        emulator.stored_events("one-too-many").is_empty(),
        "case \"one tracker too many\": nothing may be persisted, got {:?}",
        emulator.stored_events("one-too-many")
    );

    // Every tracker the store already knows keeps ingesting.
    for tracking_id in ["tracker-0", &format!("tracker-{}", MAX_EVENT_TRACKERS - 1)] {
        assert_accepted(
            tracking_id,
            &emulator
                .post(
                    "/events",
                    &put_events_body(
                        tracking_id,
                        "session-1",
                        vec![event("click", 2.0, json!({ "eventId": "e-2" }))],
                    ),
                )
                .await,
        );
        assert_eq!(
            event_ids(&emulator.stored_events(tracking_id)),
            vec!["e-2".to_string()],
            "case {tracking_id:?}: expected its own event, got {:?}",
            event_ids(&emulator.stored_events(tracking_id))
        );
    }
}

#[tokio::test]
async fn a_dataset_collection_refuses_records_past_its_capacity() {
    let emulator = Emulator::new();
    emulator.seed_dataset(ITEMS_DATASET);

    // Fill it to one short of the cap: whole batches first, then the remainder.
    let short_of_cap = MAX_RECORDS_PER_DATASET_COLLECTION - 1;
    let mut stored_count = 0;
    while stored_count < short_of_cap {
        let size = MAX_BATCH.min(short_of_cap - stored_count);
        let items: Vec<Value> = (0..size)
            .map(|offset| json!({ "itemId": format!("item-{}", stored_count + offset) }))
            .collect();
        let case = format!("items {stored_count}..{}", stored_count + size);
        assert_accepted(
            &case,
            &emulator
                .post(
                    "/items",
                    &json!({ "datasetArn": ITEMS_DATASET, "items": items }),
                )
                .await,
        );
        stored_count += size;
    }
    assert_eq!(
        emulator
            .stored_records(ITEMS_DATASET, MetadataKind::Items)
            .len(),
        short_of_cap,
        "expected the collection one short of its cap"
    );

    // A batch that repeats ONE new id grows the collection by one, not by its length,
    // so it fits in the single free slot.
    let repeated: Vec<Value> = (0..MAX_BATCH)
        .map(|offset| {
            json!({ "itemId": "repeated", "properties": format!("{{\"n\":{offset}}}") })
        })
        .collect();
    assert_accepted(
        "a batch repeating one new id in the last free slot",
        &emulator
            .post(
                "/items",
                &json!({ "datasetArn": ITEMS_DATASET, "items": repeated }),
            )
            .await,
    );
    let stored = emulator.stored_records(ITEMS_DATASET, MetadataKind::Items);
    assert_eq!(
        stored.len(),
        MAX_RECORDS_PER_DATASET_COLLECTION,
        "case \"a batch repeating one new id in the last free slot\": expected exactly one new \
         record, got {}",
        stored.len()
    );
    assert_eq!(
        stored
            .get("repeated")
            .and_then(|record| record.properties.clone()),
        Some(json!({ "n": MAX_BATCH - 1 })),
        "case \"a batch repeating one new id in the last free slot\": expected the last \
         occurrence to be the record, got {:?}",
        stored.get("repeated")
    );

    let past_capacity = emulator
        .post(
            "/items",
            &json!({ "datasetArn": ITEMS_DATASET, "items": [{ "itemId": "one-too-many" }] }),
        )
        .await;
    assert_refused(
        "one record too many",
        &past_capacity,
        400,
        "InvalidInputException",
    );
    let stored = emulator.stored_records(ITEMS_DATASET, MetadataKind::Items);
    assert!(
        !stored.contains_key("one-too-many"),
        "case \"one record too many\": the refused record must not be stored"
    );
    assert_eq!(
        stored.len(),
        MAX_RECORDS_PER_DATASET_COLLECTION,
        "case \"one record too many\": the collection must not grow, got {}",
        stored.len()
    );

    // Replacing a record the collection already holds does not grow it, so it is
    // accepted at the cap.
    assert_accepted(
        "replacing a record at the cap",
        &emulator
            .post(
                "/items",
                &json!({
                    "datasetArn": ITEMS_DATASET,
                    "items": [{ "itemId": "item-0", "properties": r#"{"genre":"Comedy"}"# }],
                }),
            )
            .await,
    );
    let stored = emulator.stored_records(ITEMS_DATASET, MetadataKind::Items);
    assert_eq!(
        stored.len(),
        MAX_RECORDS_PER_DATASET_COLLECTION,
        "case \"replacing a record at the cap\": the collection must not grow, got {}",
        stored.len()
    );
    assert_eq!(
        stored.get("item-0").and_then(|record| record.properties.clone()),
        Some(json!({ "genre": "Comedy" })),
        "case \"replacing a record at the cap\": expected the new properties, got {:?}",
        stored.get("item-0")
    );
}

/// A generated `eventId` is unique across the WHOLE store, not merely within the stream
/// it lands in: `Event$eventId` / `ActionInteraction$eventId` say Personalize
/// "generates a unique ID for the event", and nothing scopes that to one tracker.
///
/// The rows differ along the axes a generated id has to stay unique over: which tracker
/// ingests, which of the two streams it lands in, how many ids one call generates, and
/// how many calls there are. Every id is also checked against the member's one modelled
/// constraint, length 1..256.
#[tokio::test]
async fn a_generated_event_id_is_unique_across_trackers_and_both_streams() {
    /// (tracker, route, how many ids this call leaves to the service).
    const CALLS: [(&str, &str, usize); 8] = [
        ("tracker-1", "/events", 1),
        ("tracker-1", "/events", 3),
        ("tracker-1", "/action-interactions", 1),
        ("tracker-1", "/action-interactions", 10),
        ("tracker-2", "/events", 10),
        ("tracker-2", "/action-interactions", 2),
        ("tracker-3", "/events", 2),
        ("tracker-3", "/action-interactions", 1),
    ];

    let emulator = Emulator::new();
    for tracking_id in ["tracker-1", "tracker-2", "tracker-3"] {
        emulator.seed_tracker(tracking_id);
    }

    let mut expected_generated: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for (tracking_id, route, count) in CALLS {
        let case = format!("{count} generated ids on {route} of {tracking_id}");
        let body = match route {
            "/events" => put_events_body(
                tracking_id,
                "session-1",
                (0..count)
                    .map(|index| event("click", 1_764_000_000.0 + index as f64, json!({})))
                    .collect(),
            ),
            _ => put_interactions_body(
                tracking_id,
                (0..count)
                    .map(|index| {
                        interaction("action-1", 1_764_000_000.0 + index as f64, json!({}))
                    })
                    .collect(),
            ),
        };
        assert_accepted(&case, &emulator.post(route, &body).await);

        let counts = expected_generated.entry(tracking_id).or_insert((0, 0));
        if route == "/events" {
            counts.0 += count;
        } else {
            counts.1 += count;
        }
    }

    // Collect every id the service minted, across both streams of all three trackers.
    let mut minted: Vec<String> = Vec::new();
    for (tracking_id, (events, interactions)) in &expected_generated {
        let stored = emulator.stored_events(tracking_id);
        assert_eq!(
            stored.len(),
            *events,
            "case {tracking_id:?}: expected {events} stored events, got {:?}",
            event_ids(&stored)
        );
        minted.extend(event_ids(&stored));

        let held = emulator.stored_interactions(tracking_id);
        assert_eq!(
            held.len(),
            *interactions,
            "case {tracking_id:?}: expected {interactions} stored interactions, got {:?}",
            held.iter()
                .map(|interaction| interaction.event_id.clone())
                .collect::<Vec<_>>()
        );
        minted.extend(held.iter().map(|interaction| interaction.event_id.clone()));
    }

    let expected_total: usize = CALLS.iter().map(|(_, _, count)| count).sum();
    assert_eq!(
        minted.len(),
        expected_total,
        "case \"every call\": expected {expected_total} generated ids in all, got {}",
        minted.len()
    );
    assert!(
        minted.iter().all(|id| !id.is_empty() && id.len() <= 256),
        "case \"every call\": a generated event id must satisfy length 1..256, got {minted:?}"
    );
    let mut distinct = minted.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        minted.len(),
        "case \"every call\": every generated event id must differ from every other, \
         across trackers and across both streams, got {minted:?}"
    );
}

// ---------------------------------------------------------------------------
// A dataset's TYPE decides which metadata put it serves.
// ---------------------------------------------------------------------------

/// A dataset ARN naming the type `segment`, in the dataset group `group`: the resource of
/// a Personalize dataset ARN is `dataset/<dataset group name>/<DATASET_TYPE>`, so the
/// type is the last segment.
fn dataset_arn_of_type(group: &str, segment: &str) -> String {
    format!("arn:aws:personalize:us-east-1:123456789012:dataset/{group}/{segment}")
}

/// A one-record metadata put for `case`, with the record named the way that operation
/// names its records.
fn metadata_body(case: &MetadataCase, dataset_arn: &str, id: &str) -> Value {
    json!({ "datasetArn": dataset_arn, case.collection: [{ case.id_member: id }] })
}

/// Every ARN type segment the table below addresses each metadata put with, and the type
/// the derivation must read out of it.
///
/// The published values come from `DatasetType::ALL`, whose doc comment cites the Amazon
/// Personalize control plane's `CreateDatasetRequest$datasetType` documentation ("One of
/// the following (case insensitive) values: Interactions, Items, Users, Actions,
/// Action_Interactions"); an ARN renders them upper-cased. The extra rows are the casings
/// that documentation makes equivalent, and segments that name no published type at all —
/// including `INTERACTIONS` and `ACTION_INTERACTIONS`, which the bootstrap issue never
/// cited.
fn type_segments() -> Vec<(String, Option<DatasetType>)> {
    let mut segments: Vec<(String, Option<DatasetType>)> = DatasetType::ALL
        .into_iter()
        .map(|dataset_type| {
            (
                dataset_type.as_str().to_ascii_uppercase(),
                Some(dataset_type),
            )
        })
        .collect();
    segments.extend([
        // The documented spelling itself, plus a lower-cased and a mixed-case one: the
        // match is case insensitive.
        (
            "Action_Interactions".to_string(),
            Some(DatasetType::ActionInteractions),
        ),
        ("users".to_string(), Some(DatasetType::Users)),
        ("iTeMs".to_string(), Some(DatasetType::Items)),
        // Segments naming no published type: a near miss in either direction, the
        // compound value without its underscore, a name, and an empty segment.
        ("ITEM".to_string(), None),
        ("INTERACTION".to_string(), None),
        ("ACTIONINTERACTIONS".to_string(), None),
        ("my-dataset".to_string(), None),
        (String::new(), None),
    ]);
    segments
}

/// `PutItems`, `PutUsers` and `PutActions` each serve only a dataset of the type their
/// records ARE — the type the dataset ARN's last segment names. A put against a dataset
/// of any other published type, or of no published type at all, is refused with the
/// modelled `InvalidInputException` (400) and stores nothing.
#[tokio::test]
async fn a_metadata_put_serves_only_a_dataset_whose_type_matches_its_records() {
    let emulator = Emulator::new();

    for (index, (segment, expected_type)) in type_segments().into_iter().enumerate() {
        for case in &METADATA_CASES {
            // One dataset per (segment, operation) pair, so no row can be satisfied by
            // what another row stored.
            let group = format!("type-table-{index}-{}", case.collection);
            let dataset_arn = dataset_arn_of_type(&group, &segment);
            emulator.seed_dataset(&dataset_arn);
            assert_eq!(
                emulator.dataset_type(&dataset_arn),
                expected_type,
                "case {dataset_arn:?}: expected the registry to derive {expected_type:?} from \
                 the ARN, got {:?}",
                emulator.dataset_type(&dataset_arn)
            );

            let records_type = case.kind.dataset_type();
            let case_label = format!("{} into a {segment:?} dataset", case.route);
            let reply = emulator
                .post(case.route, &metadata_body(case, &dataset_arn, "record-1"))
                .await;
            let stored = emulator.stored_records(&dataset_arn, case.kind);

            if expected_type == Some(records_type) {
                assert_accepted(&case_label, &reply);
                assert_eq!(
                    stored.keys().cloned().collect::<Vec<_>>(),
                    vec!["record-1".to_string()],
                    "case {case_label:?}: expected exactly the record it carried, got {:?}",
                    stored.keys().collect::<Vec<_>>()
                );
            } else {
                assert_refused(&case_label, &reply, 400, "InvalidInputException");
                assert!(
                    stored.is_empty(),
                    "case {case_label:?}: a refused put must store nothing, got {:?}",
                    stored.keys().collect::<Vec<_>>()
                );
                // The refusal is worded by the operation that carries the records,
                // whatever type (or non-type) the ARN names.
                let expected = type_mismatch_message(case.kind, &dataset_arn);
                assert_eq!(
                    refusal_message(&reply),
                    expected,
                    "case {case_label:?}: expected the message {expected:?}, got {:?}",
                    refusal_message(&reply)
                );
            }
        }
    }
}

/// RULE: the refusals a metadata put states as the field-level refusal of its input
/// member — a `datasetArn` resolving to no dataset, for any of the three puts, and a
/// `datasetArn` resolving to a dataset of another type for the items and users puts — are
/// refused with the modelled `InvalidInputException` (400) and the fixed message
/// `Invalid datasetArn`: the offending input member's name and nothing else, with no part
/// of the request or of the store interpolated into it.
///
/// Those rows are one refusal class, so every one of them answers the SAME bytes. The
/// rows differ along what the rule generalises over: which fault it is (unresolved,
/// another published type, a segment naming no published type at all), the operation, and
/// the ARN's own shape — partition, region, account, dataset-group name and the casing of
/// the type segment. The actions put's own wording for the type mismatch is the table in
/// [`the_actions_put_refuses_a_dataset_of_another_type_by_naming_it_and_the_type_it_needs`].
#[tokio::test]
async fn a_dataset_arn_a_metadata_put_cannot_serve_is_refused_with_the_member_name_only() {
    let emulator = Emulator::new();

    // The ARN shapes every fault is addressed through: the pattern the model declares on
    // `datasetArn` (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`) admits each of these, and
    // none of them may reach the message.
    let shapes: [(&str, &str, &str); 3] = [
        ("aws", "us-east-1", "123456789012"),
        ("aws-cn", "cn-north-1", "210987654321"),
        ("aws-us-gov", "us-gov-west-1", ""),
    ];

    // (case, route, the ARN sent, whether the dataset is registered at all)
    let mut rows: Vec<(String, &'static str, String, bool)> = Vec::new();
    for (index, (partition, region, account)) in shapes.into_iter().enumerate() {
        for case in &METADATA_CASES {
            let records_type = case.kind.dataset_type();
            // The type segments the put cannot serve: every other published type (in the
            // casing an ARN renders it), one of them in the lower case the control plane
            // documents as equivalent, and segments naming no published type at all. The
            // actions put states the mismatch in its own words, so its mismatch rows are
            // graded by the table that owns that wording; its unresolved row is here.
            let mut segments: Vec<String> = Vec::new();
            if case.kind != MetadataKind::Actions {
                for other in METADATA_CASES.iter().filter(|other| other.kind != case.kind) {
                    segments.push(other.kind.dataset_type().as_str().to_ascii_uppercase());
                    segments.push(other.kind.dataset_type().as_str().to_ascii_lowercase());
                }
                // Published types no metadata put serves at all, then segments naming no
                // published type: a near miss and a name.
                for unserved in [DatasetType::Interactions, DatasetType::ActionInteractions] {
                    segments.push(unserved.as_str().to_ascii_uppercase());
                }
                for nameless in ["ITEM", "my-dataset"] {
                    segments.push(nameless.to_string());
                }
            }

            for segment in segments {
                let group = format!("fixed-message-{index}-{}", case.collection);
                let dataset_arn = format!(
                    "arn:{partition}:personalize:{region}:{account}:dataset/{group}/{segment}"
                );
                rows.push((
                    format!("{} into a {segment:?} dataset", case.route),
                    case.route,
                    dataset_arn,
                    true,
                ));
            }

            // The same refusal for an ARN that resolves to nothing: a dataset of the very
            // type this operation serves, which was never registered.
            let unknown = format!(
                "arn:{partition}:personalize:{region}:{account}:dataset/never-registered-{index}/{}",
                records_type.as_str().to_ascii_uppercase()
            );
            rows.push((
                format!("{} into an unregistered dataset", case.route),
                case.route,
                unknown,
                false,
            ));
        }
    }

    let mut messages: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for (case, route, dataset_arn, registered) in &rows {
        if *registered {
            emulator.seed_dataset(dataset_arn);
        }
        let metadata_case = METADATA_CASES
            .iter()
            .find(|candidate| candidate.route == *route)
            .expect("every row names a metadata route");
        let reply = emulator
            .post(route, &metadata_body(metadata_case, dataset_arn, "record-1"))
            .await;
        assert_refused(case, &reply, 400, "InvalidInputException");

        let message = refusal_message(&reply);
        assert_eq!(
            message, INVALID_DATASET_ARN_MESSAGE,
            "case {case:?}: expected the message {INVALID_DATASET_ARN_MESSAGE:?}, got {message:?}"
        );
        assert!(
            !message.contains(dataset_arn.as_str()),
            "case {case:?}: the refusal must not echo the submitted ARN, got {message:?}"
        );
        // Nothing the refusal could have taken from the request or the store: the type
        // the operation serves, in either spelling, and any fragment of an ARN.
        let served = metadata_case.kind.dataset_type().as_str();
        let served_upper = served.to_ascii_uppercase();
        for part in [served, served_upper.as_str(), "personalize:", "dataset/"] {
            assert!(
                !message.contains(part),
                "case {case:?}: the refusal must not state {part:?}, got {message:?}"
            );
        }
        for kind in [
            MetadataKind::Items,
            MetadataKind::Users,
            MetadataKind::Actions,
        ] {
            let stored = emulator.stored_records(dataset_arn, kind);
            assert!(
                stored.is_empty(),
                "case {case:?}: a refused put must store nothing in {kind:?}, got {:?}",
                stored.keys().collect::<Vec<_>>()
            );
        }
        messages.insert(message);
    }

    // One refusal class, so one message across every row — and it is graded against the
    // recorded text written out here, not against the crate's own constant, so a drift in
    // that constant fails this test.
    assert_eq!(
        messages.iter().map(String::as_str).collect::<Vec<_>>(),
        vec!["Invalid datasetArn"],
        "case \"every datasetArn refused by member name\": these faults are one refusal \
         class and must answer the same fixed bytes, got {messages:?}"
    );
}

/// The message a metadata put answers for a `datasetArn` that RESOLVES but names a
/// dataset whose type is not the one the operation ingests — written out here
/// independently of the service's own helper, so a drift in that helper fails these
/// tests.
///
/// Recorded behaviour: the actions put identifies the offending dataset and the dataset
/// type it requires — the submitted ARN, then the clause `is not a valid ACTIONS dataset`,
/// whose `ACTIONS` is the upper-cased type that operation ingests — while the items and
/// users puts state the field-level refusal of the input member for this fault too.
fn type_mismatch_message(kind: MetadataKind, dataset_arn: &str) -> String {
    match kind {
        MetadataKind::Actions => format!("{dataset_arn} is not a valid ACTIONS dataset."),
        MetadataKind::Items | MetadataKind::Users => INVALID_DATASET_ARN_MESSAGE.to_string(),
    }
}

/// RULE: `PutActions` against a `datasetArn` that resolves to a dataset whose type is not
/// Actions is refused with the modelled `InvalidInputException` (400) and a message that
/// identifies the dataset the caller named and the dataset type the operation requires —
/// the submitted ARN followed by the fixed clause `is not a valid ACTIONS dataset` —
/// rather than the field-level refusal of the input member an unresolvable `datasetArn`
/// earns, which is the only thing that tells the two faults apart.
///
/// The rows differ along what the rule generalises over: the type the target dataset IS
/// (every other published type, in the casing an ARN renders it and in the lower case the
/// control plane documents as equivalent, plus segments naming no published type at all),
/// and the ARN's shape — partition, region, account and dataset-group name — every part of
/// which belongs in the message because the message identifies that dataset. The two
/// controls are in the table too: the unresolved ARN, which keeps the member-name message
/// for this operation, and the matching ACTIONS dataset, which is served.
#[tokio::test]
async fn the_actions_put_refuses_a_dataset_of_another_type_by_naming_it_and_the_type_it_needs() {
    let emulator = Emulator::new();
    let case = METADATA_CASES
        .iter()
        .find(|case| case.kind == MetadataKind::Actions)
        .expect("the actions metadata case");

    // The ARN shapes the fault is addressed through: the pattern the model declares on
    // `datasetArn` (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`) admits each of these.
    let shapes: [(&str, &str, &str); 3] = [
        ("aws", "us-east-1", "123456789012"),
        ("aws-cn", "cn-north-1", "210987654321"),
        ("aws-us-gov", "us-gov-west-1", ""),
    ];

    // The type segments an Actions put cannot serve: every other published type upper- and
    // lower-cased (`DatasetType::ALL`, whose doc cites the control plane's documented
    // list), then segments naming no published type at all — a near miss and a name.
    let mut segments: Vec<String> = Vec::new();
    for other in DatasetType::ALL
        .into_iter()
        .filter(|other| *other != DatasetType::Actions)
    {
        segments.push(other.as_str().to_ascii_uppercase());
        segments.push(other.as_str().to_ascii_lowercase());
    }
    segments.push("ACTION".to_string());
    segments.push("my-dataset".to_string());

    for (index, (partition, region, account)) in shapes.into_iter().enumerate() {
        for segment in &segments {
            let dataset_arn = format!(
                "arn:{partition}:personalize:{region}:{account}:dataset/wrong-type-{index}/{segment}"
            );
            emulator.seed_dataset(&dataset_arn);
            let case_label = format!("/actions into a {segment:?} dataset {dataset_arn:?}");
            let reply = emulator
                .post(case.route, &metadata_body(case, &dataset_arn, "action-1"))
                .await;
            assert_refused(&case_label, &reply, 400, "InvalidInputException");

            let message = refusal_message(&reply);
            let expected = type_mismatch_message(MetadataKind::Actions, &dataset_arn);
            assert_eq!(
                message, expected,
                "case {case_label:?}: expected the message {expected:?}, got {message:?}"
            );
            assert!(
                message.contains("not a valid ACTIONS dataset"),
                "case {case_label:?}: expected the dataset-type-mismatch clause, got \
                 {message:?}"
            );
            assert!(
                message.contains(dataset_arn.as_str()),
                "case {case_label:?}: expected the submitted ARN in the message, got \
                 {message:?}"
            );
            assert_ne!(
                message, INVALID_DATASET_ARN_MESSAGE,
                "case {case_label:?}: the mismatch must not answer the member-name refusal \
                 an unresolvable ARN earns, got {message:?}"
            );
            for kind in [
                MetadataKind::Items,
                MetadataKind::Users,
                MetadataKind::Actions,
            ] {
                let stored = emulator.stored_records(&dataset_arn, kind);
                assert!(
                    stored.is_empty(),
                    "case {case_label:?}: a refused put must store nothing in {kind:?}, got {:?}",
                    stored.keys().collect::<Vec<_>>()
                );
            }
        }

        // Control: an ARN of the very type this operation serves that resolves to no
        // dataset is the field-level refusal of the member, not the mismatch sentence.
        let unresolved = format!(
            "arn:{partition}:personalize:{region}:{account}:dataset/never-registered-{index}/ACTIONS"
        );
        let case_label = format!("/actions into the unregistered dataset {unresolved:?}");
        let reply = emulator
            .post(case.route, &metadata_body(case, &unresolved, "action-1"))
            .await;
        assert_refused(&case_label, &reply, 400, "InvalidInputException");
        let message = refusal_message(&reply);
        assert_eq!(
            message, INVALID_DATASET_ARN_MESSAGE,
            "case {case_label:?}: expected the message {INVALID_DATASET_ARN_MESSAGE:?}, got \
             {message:?}"
        );

        // Control: the matching ACTIONS dataset takes the same records — HTTP 200, an
        // empty body, and the record persisted.
        let served = format!(
            "arn:{partition}:personalize:{region}:{account}:dataset/right-type-{index}/ACTIONS"
        );
        emulator.seed_dataset(&served);
        let case_label = format!("/actions into the ACTIONS dataset {served:?}");
        let reply = emulator
            .post(case.route, &metadata_body(case, &served, "action-1"))
            .await;
        assert_accepted(&case_label, &reply);
        assert_eq!(
            emulator
                .stored_records(&served, MetadataKind::Actions)
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
            vec!["action-1".to_string()],
            "case {case_label:?}: expected exactly the record it carried, got {:?}",
            emulator
                .stored_records(&served, MetadataKind::Actions)
                .keys()
                .collect::<Vec<_>>()
        );
    }
}

/// RULE, from the other side: the items and users puts keep stating the type mismatch as
/// the field-level refusal of their input member, so the actions put's own wording never
/// leaks onto them.
///
/// The rows are each of those two operations against a dataset of every type it does not
/// serve, including an Actions dataset — the case whose mirror image the actions wording
/// covers.
#[tokio::test]
async fn the_items_and_users_puts_state_the_type_mismatch_as_the_member_name_refusal() {
    let emulator = Emulator::new();

    for case in METADATA_CASES
        .iter()
        .filter(|case| case.kind != MetadataKind::Actions)
    {
        for other in DatasetType::ALL
            .into_iter()
            .filter(|other| *other != case.kind.dataset_type())
        {
            let dataset_arn = dataset_arn_of_type(
                &format!("member-name-{}", case.collection),
                &other.as_str().to_ascii_uppercase(),
            );
            emulator.seed_dataset(&dataset_arn);
            let case_label = format!("{} into a {:?} dataset", case.route, other);
            let reply = emulator
                .post(case.route, &metadata_body(case, &dataset_arn, "record-1"))
                .await;
            assert_refused(&case_label, &reply, 400, "InvalidInputException");
            let message = refusal_message(&reply);
            assert_eq!(
                message, INVALID_DATASET_ARN_MESSAGE,
                "case {case_label:?}: expected the message {INVALID_DATASET_ARN_MESSAGE:?}, \
                 got {message:?}"
            );
            assert!(
                !message.contains(dataset_arn.as_str()) && !message.contains("not a valid"),
                "case {case_label:?}: this refusal names the member only, got {message:?}"
            );
        }
    }
}

/// The issue's own step, and the put that IS served: a users put addressed at the
/// bootstrap issue's `.../demo/ITEMS` dataset is refused and stores nothing, while the
/// same records go in through `.../demo/USERS` — so the refusal is about the dataset's
/// type and not about the records.
#[tokio::test]
async fn a_users_put_against_the_items_dataset_is_refused_and_the_users_dataset_takes_it() {
    let emulator = Emulator::new();
    emulator.seed_dataset(ITEMS_DATASET);
    emulator.seed_dataset(USERS_DATASET);

    let users = json!([{ "userId": "user-1" }]);
    let refused = emulator
        .post(
            "/users",
            &json!({ "datasetArn": ITEMS_DATASET, "users": users }),
        )
        .await;
    assert_refused(
        "PutUsers into the demo ITEMS dataset",
        &refused,
        400,
        "InvalidInputException",
    );
    for (dataset_arn, kind) in [
        (ITEMS_DATASET, MetadataKind::Users),
        (ITEMS_DATASET, MetadataKind::Items),
    ] {
        assert!(
            emulator.stored_records(dataset_arn, kind).is_empty(),
            "case \"PutUsers into the demo ITEMS dataset\": nothing may be stored in {kind:?}, \
             got {:?}",
            emulator.stored_records(dataset_arn, kind)
        );
    }

    let accepted = emulator
        .post(
            "/users",
            &json!({ "datasetArn": USERS_DATASET, "users": users }),
        )
        .await;
    assert_accepted("PutUsers into the demo USERS dataset", &accepted);
    assert_eq!(
        emulator
            .stored_records(USERS_DATASET, MetadataKind::Users)
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        vec!["user-1".to_string()],
        "case \"PutUsers into the demo USERS dataset\": expected the user it carried, got {:?}",
        emulator.stored_records(USERS_DATASET, MetadataKind::Users)
    );
}

// ---------------------------------------------------------------------------
// The WORDING of the reserved-keyword refusal
// ---------------------------------------------------------------------------

/// The two routes the reserved-keyword rule is documented on: `Event$properties` and
/// `ActionInteraction$properties`.
const EVENT_STREAM_ROUTES: [&str; 2] = ["/events", "/action-interactions"];

/// A request for `route` whose one record carries `properties`.
fn body_carrying_properties(route: &str, properties: &Value) -> Value {
    let properties = properties.to_string();
    match route {
        "/events" => put_events_body(
            "tracker-1",
            "session-1",
            vec![event(
                "click",
                1_764_000_000.0,
                json!({ "itemId": "item-1", "properties": properties }),
            )],
        ),
        "/action-interactions" => put_interactions_body(
            "tracker-1",
            vec![interaction(
                "action-1",
                1_764_000_000.0,
                json!({ "properties": properties }),
            )],
        ),
        other => panic!("no body builder for {other}"),
    }
}

/// The `message` member of a refusal body.
fn refusal_message(reply: &Reply) -> String {
    serde_json::from_str::<Value>(&reply.body)
        .ok()
        .as_ref()
        .and_then(|body| body.get("message").or_else(|| body.get("Message")).cloned())
        .and_then(|message| message.as_str().map(str::to_string))
        .unwrap_or_else(|| format!("<no message in {:?}>", reply.body))
}

/// The sentence a reserved keyword earns: fixed text with the keyword lower-cased and
/// interpolated twice. Stated here independently of the service's own helper, so the
/// wording cannot drift in one place only.
fn reserved_keyword_message(key: &str) -> String {
    let key = key.to_lowercase();
    format!("{key} is not allowed in properties. Please refer to documentation to include {key}")
}

/// Every casing of a reserved keyword a request can spell it in: the camel case the model
/// lists, all upper, all lower, and the camel case with its first letter capitalised.
fn casings(reserved: &str) -> Vec<String> {
    let mut capitalised: Vec<char> = reserved.chars().collect();
    if let Some(first) = capitalised.first_mut() {
        *first = first.to_ascii_uppercase();
    }
    vec![
        reserved.to_string(),
        reserved.to_uppercase(),
        reserved.to_lowercase(),
        capitalised.into_iter().collect(),
    ]
}

/// The shapes of `properties` map one offending key can arrive in: alone, before an
/// ordinary key, after one, and among several — so the refusal cannot be a function of
/// where the offending key sits in the map.
fn maps_carrying(key: &str) -> Vec<(String, Value)> {
    vec![
        ("alone".to_string(), json!({ key: "x" })),
        (
            "before an ordinary key".to_string(),
            json!({ key: "x", "zzz": "1" }),
        ),
        (
            "after an ordinary key".to_string(),
            json!({ "aaa": "1", key: "x" }),
        ),
        (
            "among several ordinary keys".to_string(),
            json!({ "aaa": "1", key: "x", "numberOfRatings": "12", "zzz": "2" }),
        ),
    ]
}

/// RULE: a `properties` map keyed by a reserved keyword is refused with the service's own
/// sentence, whose one variable part is that keyword, LOWER-CASED however the request
/// spelled it and interpolated twice. The rows span every reserved keyword (from
/// `RESERVED_PROPERTY_KEYS`, which cites the model doc), four casings of each, four
/// placements in the map and both event streams; the issue cited one of them.
#[tokio::test]
async fn a_reserved_properties_keyword_is_refused_with_the_documented_sentence() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    for route in EVENT_STREAM_ROUTES {
        for reserved in RESERVED_PROPERTY_KEYS {
            for key in casings(reserved) {
                for (placement, properties) in maps_carrying(&key) {
                    let case = format!("{route} properties keyed {key:?} {placement}");
                    let reply = emulator
                        .post(route, &body_carrying_properties(route, &properties))
                        .await;
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    let message = refusal_message(&reply);
                    assert_eq!(
                        message,
                        reserved_keyword_message(&key),
                        "case {case:?}: unexpected refusal wording, got {message:?}"
                    );
                    // One normal form: neither the casing the caller used nor the input
                    // member it was submitted in is part of the sentence.
                    assert!(
                        key == key.to_lowercase() || !message.contains(&key),
                        "case {case:?}: expected the keyword lower-cased, got {message:?}"
                    );
                    assert!(
                        !message.contains("Event.properties")
                            && !message.contains("ActionInteraction.properties"),
                        "case {case:?}: the sentence names no input member, got {message:?}"
                    );
                }
            }
        }
    }

    // Nothing of a refused batch is ingested, so the stream is still empty.
    assert!(
        emulator.stored_events("tracker-1").is_empty()
            && emulator.stored_interactions("tracker-1").is_empty(),
        "a refused batch ingests nothing, got {:?} / {:?}",
        emulator.stored_events("tracker-1"),
        emulator.stored_interactions("tracker-1")
    );
}

/// The contrast: a key that merely CONTAINS a reserved name, or extends one, is not a
/// reserved keyword, so the same call is accepted.
#[tokio::test]
async fn a_properties_key_that_only_contains_a_reserved_name_is_accepted() {
    let emulator = Emulator::new();
    emulator.seed_tracker("tracker-1");

    let accepted = [
        json!({ "numberOfRatings": "12" }),
        json!({ "sessionIdentifier": "s", "impressionCount": 3 }),
        json!({ "userIds": ["a", "b"], "my_timestamp": 1 }),
        json!({}),
    ];
    for route in EVENT_STREAM_ROUTES {
        for properties in &accepted {
            let case = format!("{route} properties {properties}");
            let reply = emulator
                .post(route, &body_carrying_properties(route, properties))
                .await;
            assert_accepted(&case, &reply);
        }
    }
}

// ---------------------------------------------------------------------------
// The reserved-keyword refusal over a BATCH, and what the sentence varies with
// ---------------------------------------------------------------------------

/// The keys an event's `properties` map may not be written with, as the model's own
/// documentation lists them ("The following can't be included as a keyword for properties
/// (case insensitive)": `smithy_query(query="doc", shape="Event", member="properties")`,
/// and the same list on `ActionInteraction$properties`).
///
/// Written out here rather than read off the crate so a table that drifted from the
/// documented one is caught; the first row of the table test below pins the two against
/// each other.
const DOCUMENTED_RESERVED_KEYS: [&str; 6] = [
    "userId",
    "sessionId",
    "eventType",
    "timestamp",
    "recommendationId",
    "impression",
];

/// The batch shapes one offending record can arrive in, as `(record count, index of the
/// record carrying the offending map)`: a single record, either record of a pair, the
/// middle of three, and the first, a middle and the last record of a batch at the modelled
/// maximum (`smithy_query(operation="PutEvents,PutActionInteractions")`: `eventList` and
/// `actionInteractions` are both `@length(1, 10)`).
const BATCH_SHAPES: [(usize, usize); 7] = [
    (1, 0),
    (2, 0),
    (2, 1),
    (3, 1),
    (10, 0),
    (10, 4),
    (10, 9),
];

/// A `properties` map an event may be written with: the example the member's own
/// documentation gives.
const ORDINARY_PROPERTIES: &str = r#"{"numberOfRatings":"12"}"#;

/// A request for `route` carrying `size` records, the one at index `offending` carrying
/// `properties` and every other an ordinary map.
///
/// Each record carries its own `eventId`, so an accepted batch of `size` records persists
/// `size` records, each the first the stream holds under its id.
fn batch_carrying_properties(
    route: &str,
    size: usize,
    offending: usize,
    properties: &Value,
) -> Value {
    let records: Vec<Value> = (0..size)
        .map(|index| {
            let map = if index == offending {
                properties.to_string()
            } else {
                ORDINARY_PROPERTIES.to_string()
            };
            match route {
                "/events" => event(
                    "click",
                    1_764_000_000.0,
                    json!({
                        "eventId": format!("event-{index}"),
                        "itemId": format!("item-{index}"),
                        "properties": map,
                    }),
                ),
                "/action-interactions" => interaction(
                    &format!("action-{index}"),
                    1_764_000_000.0,
                    json!({
                        "eventId": format!("interaction-{index}"),
                        "properties": map,
                    }),
                ),
                other => panic!("no record builder for {other}"),
            }
        })
        .collect();
    match route {
        "/events" => put_events_body("tracker-1", "session-1", records),
        "/action-interactions" => put_interactions_body("tracker-1", records),
        other => panic!("no body builder for {other}"),
    }
}

/// How many records `route`'s stream holds for `tracking_id`.
fn stored_record_count(emulator: &Emulator, route: &str, tracking_id: &str) -> usize {
    match route {
        "/events" => emulator.stored_events(tracking_id).len(),
        "/action-interactions" => emulator.stored_interactions(tracking_id).len(),
        other => panic!("no stream reader for {other}"),
    }
}

/// RULE: a reserved keyword in the `properties` map of ANY record of an ingestion batch
/// refuses the whole call — 400 `InvalidInputException` with the one sentence AWS words
/// that refusal with, filled by that keyword lower-cased — and ingests none of the batch,
/// whatever the batch holds besides.
///
/// The rows span what the rule generalises over: the stream (both the routes the keyword
/// list is documented on), which keyword, the casing it is spelled in, the number of
/// records in the batch and which of them carries the offending map. The recorded case —
/// one `sessionId`-keyed map in a one-record `/events` batch — is one row.
#[tokio::test]
async fn a_reserved_keyword_in_any_record_of_a_batch_refuses_the_whole_batch() {
    // The table above and the catalog the service matches against are the same list, so
    // neither can drift from the documented one alone.
    let mut documented = DOCUMENTED_RESERVED_KEYS.to_vec();
    let mut served = RESERVED_PROPERTY_KEYS.to_vec();
    documented.sort_unstable();
    served.sort_unstable();
    assert_eq!(
        documented, served,
        "case \"the reserved-key catalog\": expected the service to reserve the documented \
         keys {documented:?}, got {served:?}"
    );

    for route in EVENT_STREAM_ROUTES {
        for reserved in DOCUMENTED_RESERVED_KEYS {
            for key in casings(reserved) {
                for (size, offending) in BATCH_SHAPES {
                    let case = format!(
                        "{route} batch of {size} whose record {offending} is keyed {key:?}"
                    );
                    // A fresh emulator per row, so what the row's own call persisted is
                    // all its store holds.
                    let emulator = Emulator::new();
                    emulator.seed_tracker("tracker-1");

                    let reply = emulator
                        .post(
                            route,
                            &batch_carrying_properties(
                                route,
                                size,
                                offending,
                                &json!({ key.as_str(): "x" }),
                            ),
                        )
                        .await;
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    let message = refusal_message(&reply);
                    assert_eq!(
                        message,
                        reserved_keyword_message(&key),
                        "case {case:?}: unexpected refusal wording, got {message:?}"
                    );
                    assert_eq!(
                        stored_record_count(&emulator, route, "tracker-1"),
                        0,
                        "case {case:?}: a refused batch ingests nothing, got {} record(s)",
                        stored_record_count(&emulator, route, "tracker-1")
                    );
                }
            }
        }
    }
}

/// The positive control for the table above: the SAME batch shapes, with the offending map
/// replaced by an ordinary one, are served and every record of the batch is persisted — so
/// the refusals above are earned by the keyword and not by the batch.
#[tokio::test]
async fn the_same_batch_without_a_reserved_keyword_is_served_in_full() {
    for route in EVENT_STREAM_ROUTES {
        for (size, offending) in BATCH_SHAPES {
            let case = format!("{route} batch of {size} with no reserved keyword");
            let emulator = Emulator::new();
            emulator.seed_tracker("tracker-1");

            let reply = emulator
                .post(
                    route,
                    &batch_carrying_properties(
                        route,
                        size,
                        offending,
                        &json!({ "numberOfRatings": "12" }),
                    ),
                )
                .await;
            assert_accepted(&case, &reply);
            assert_eq!(
                stored_record_count(&emulator, route, "tracker-1"),
                size,
                "case {case:?}: expected every record of the batch to be ingested, got {}",
                stored_record_count(&emulator, route, "tracker-1")
            );
        }
    }
}

/// RULE: the keyword is the sentence's ONLY variable part — nothing else the request
/// carries reaches it. The rows differ in every member the sentence could wrongly be
/// derived from: the tracking id, the session, the user, the event type, the record count,
/// the offending record's position, the property's value and the route — and one and the
/// same keyword earns one and the same sentence across all of them.
#[tokio::test]
async fn the_sentence_varies_with_nothing_but_the_keyword() {
    let keyword = "timestamp";
    let expected = reserved_keyword_message(keyword);

    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "/events",
            "a one-record batch",
            json!({
                "trackingId": "tracker-1",
                "sessionId": "session-one",
                "userId": "user-one",
                "eventList": [{
                    "eventType": "click",
                    "sentAt": 1_764_000_000.0,
                    "properties": json!({ keyword: "x" }).to_string(),
                }],
            }),
        ),
        (
            "/events",
            "another session, user, event type and property value",
            json!({
                "trackingId": "tracker-1",
                "sessionId": "a-much-longer-session-identifier",
                "userId": "another-user",
                "eventList": [
                    {
                        "eventType": "watch",
                        "sentAt": 0.0,
                        "properties": ORDINARY_PROPERTIES,
                    },
                    {
                        "eventType": "rate",
                        "sentAt": 1.0,
                        "properties": json!({ "aaa": "1", keyword: 12, "zzz": true })
                            .to_string(),
                    },
                ],
            }),
        ),
        (
            "/action-interactions",
            "the other stream",
            json!({
                "trackingId": "tracker-1",
                "actionInteractions": [{
                    "actionId": "action-9",
                    "sessionId": "session-nine",
                    "timestamp": 1_764_000_001.0,
                    "eventType": "Taken",
                    "properties": json!({ keyword: ["a", "b"] }).to_string(),
                }],
            }),
        ),
    ];

    for (route, case, body) in rows {
        let emulator = Emulator::new();
        emulator.seed_tracker("tracker-1");
        let reply = emulator.post(route, &body).await;
        assert_refused(case, &reply, 400, "InvalidInputException");
        let message = refusal_message(&reply);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE: a record whose map is keyed by SEVERAL reserved keywords is refused with the one
/// sentence, filled by one of the keywords it carried — the refusal states a keyword the
/// request really used, lower-cased, and nothing else.
#[tokio::test]
async fn a_map_keyed_by_several_reserved_keywords_is_refused_for_one_of_them() {
    let pairs = [
        ("userId", "sessionId"),
        ("EVENTTYPE", "impression"),
        ("Timestamp", "recommendationId"),
    ];

    for route in EVENT_STREAM_ROUTES {
        for (first, second) in pairs {
            let case = format!("{route} properties keyed {first:?} and {second:?}");
            let emulator = Emulator::new();
            emulator.seed_tracker("tracker-1");

            let reply = emulator
                .post(
                    route,
                    &batch_carrying_properties(
                        route,
                        2,
                        1,
                        &json!({ first: "x", second: "y" }),
                    ),
                )
                .await;
            assert_refused(&case, &reply, 400, "InvalidInputException");
            let message = refusal_message(&reply);
            let admissible = [
                reserved_keyword_message(first),
                reserved_keyword_message(second),
            ];
            assert!(
                admissible.contains(&message),
                "case {case:?}: expected one of {admissible:?}, got {message:?}"
            );
            assert_eq!(
                stored_record_count(&emulator, route, "tracker-1"),
                0,
                "case {case:?}: a refused batch ingests nothing, got {} record(s)",
                stored_record_count(&emulator, route, "tracker-1")
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A reserved keyword is reserved as the FIELD it names, in every spelling of it
// ---------------------------------------------------------------------------

/// The interactions-schema FIELD name a camel-case `properties` key names.
///
/// Both `Event$properties` and `ActionInteraction$properties` state the correspondence:
/// "The keys use camel case names that match the fields in the Item interactions dataset's
/// schema. In the above example, the `numberOfRatings` would match the 'NUMBER_OF_RATINGS'
/// field defined in the Item interactions dataset's schema"
/// (`smithy_query(query="doc", shape="Event", member="properties")`). So one field has two
/// spellings of its name — the camel-case key and the upper-snake field a schema declares,
/// which is also the spelling a filter expression over an interaction dataset uses — and
/// they differ only in case and in the underscores between the words.
fn field_name(camel_case_key: &str) -> String {
    let mut field = String::new();
    for character in camel_case_key.chars() {
        if character.is_ascii_uppercase() && !field.is_empty() {
            field.push('_');
        }
        field.push(character.to_ascii_uppercase());
    }
    field
}

/// Every spelling of ONE field name a request can write a `properties` key in: the four
/// casings of the camel-case key the model lists ([`casings`]), the upper-snake field name
/// a schema declares, that field name lower-cased, and the field name with each word
/// capitalised — all naming the same field.
fn spellings_of(reserved: &str) -> Vec<String> {
    let field = field_name(reserved);
    let title_case: Vec<String> = field
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => format!(
                    "{first}{}",
                    characters.as_str().to_lowercase()
                ),
                None => String::new(),
            }
        })
        .collect();
    let mut spellings = casings(reserved);
    spellings.push(field.to_lowercase());
    spellings.push(title_case.join("_"));
    spellings.push(field);
    spellings.sort();
    spellings.dedup();
    spellings
}

/// RULE: Amazon Personalize reserves a `properties` keyword as the interaction FIELD it
/// names, so a key naming a reserved field is refused with the service's own sentence —
/// 400 `InvalidInputException`, the keyword in its one normal form — whichever of that
/// field's spellings the request wrote, and nothing of the call is ingested.
///
/// The rows span what the rule generalises over: both streams the keyword list is
/// documented on, every reserved keyword, and every spelling of each keyword's field name
/// (camel case, upper snake, lower snake, capitalised words). The `RECOMMENDATION_ID`
/// spelling the issue cited is one row.
#[tokio::test]
async fn a_reserved_properties_keyword_is_reserved_in_every_spelling_of_its_field() {
    for route in EVENT_STREAM_ROUTES {
        for reserved in RESERVED_PROPERTY_KEYS {
            for key in spellings_of(reserved) {
                let case = format!("{route} properties keyed {key:?}");
                let emulator = Emulator::new();
                emulator.seed_tracker("tracker-1");

                let reply = emulator
                    .post(
                        route,
                        &body_carrying_properties(
                            route,
                            &json!({ key.as_str(): "x", "numberOfRatings": "12" }),
                        ),
                    )
                    .await;
                assert_refused(&case, &reply, 400, "InvalidInputException");
                let message = refusal_message(&reply);
                assert_eq!(
                    message,
                    reserved_keyword_message(reserved),
                    "case {case:?}: unexpected refusal wording, got {message:?}"
                );
                // One normal form: the sentence states the keyword the service reserves,
                // so it carries no separator the request happened to spell it with.
                assert!(
                    !message.contains('_'),
                    "case {case:?}: expected the keyword in one normal form, got {message:?}"
                );
                assert_eq!(
                    stored_record_count(&emulator, route, "tracker-1"),
                    0,
                    "case {case:?}: a refused call ingests nothing, got {} record(s)",
                    stored_record_count(&emulator, route, "tracker-1")
                );
            }
        }
    }
}

/// The contrast, which bounds the rule: a key naming ANOTHER field is accepted in either
/// spelling — including the upper-snake name of an interaction column that is NOT one of
/// the six keywords the model reserves (`ITEM_ID`, `ACTION_ID`, `EVENT_VALUE`), and a key
/// that merely extends a reserved name.
#[tokio::test]
async fn a_properties_key_naming_another_field_is_accepted_in_either_spelling() {
    let accepted = [
        "numberOfRatings",
        "NUMBER_OF_RATINGS",
        "number_of_ratings",
        "Number_Of_Ratings",
        "itemId",
        "ITEM_ID",
        "ACTION_ID",
        "eventValue",
        "EVENT_VALUE",
        "userIds",
        "my_timestamp",
        "impressionCount",
        "sessionIdentifier",
    ];

    for route in EVENT_STREAM_ROUTES {
        for key in accepted {
            let case = format!("{route} properties keyed {key:?}");
            let emulator = Emulator::new();
            emulator.seed_tracker("tracker-1");
            let reply = emulator
                .post(route, &body_carrying_properties(route, &json!({ key: "x" })))
                .await;
            assert_accepted(&case, &reply);
            assert_eq!(
                stored_record_count(&emulator, route, "tracker-1"),
                1,
                "case {case:?}: an accepted call ingests its one record"
            );
        }
    }
}

/// The schema of a dataset whose records carry one required column of a string type, one
/// of an integer type and one optional column, written as the Avro record `CreateSchema`
/// stores. The key column (`USER_ID` / `ITEM_ID` / `ACTION_ID`) is the identifier the
/// record carries in its own member, so no `properties` map is asked for it.
const USERS_SCHEMA: &str = r#"{"type":"record","name":"Users",
    "namespace":"com.amazonaws.personalize.schema","fields":[
    {"name":"USER_ID","type":"string"},
    {"name":"TIER","type":"string"},
    {"name":"MEMBER_SINCE","type":"long"},
    {"name":"HOME_REGION","type":["null","string"]}],"version":"1.0"}"#;

const ITEMS_SCHEMA: &str = r#"{"type":"record","name":"Items",
    "namespace":"com.amazonaws.personalize.schema","fields":[
    {"name":"ITEM_ID","type":"string"},
    {"name":"GENRE","type":"string"},
    {"name":"PRICE","type":["null","double"]}],"version":"1.0"}"#;

const ACTIONS_SCHEMA: &str = r#"{"type":"record","name":"Actions",
    "namespace":"com.amazonaws.personalize.schema","fields":[
    {"name":"ACTION_ID","type":"string"},
    {"name":"ACTION_VALUE","type":"long"},
    {"name":"NOTES","type":["null","string"]}],"version":"1.0"}"#;

/// What a metadata put must answer for one row's `properties`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SchemaOutcome {
    /// The record fits every column of its dataset: HTTP 200 and the record is stored.
    Accepted,
    /// A column the schema requires has no value in the record, named as the refusal
    /// states it.
    MissingRequired(&'static str),
    /// A value the column's declared Avro type does not hold: a value of another JSON
    /// type, or a string spelling no value of that type.
    TypeMismatch(&'static str),
}

impl SchemaOutcome {
    /// The `message` of the 400 this outcome is answered with, or `None` for an accepted
    /// record. The fixed text is Amazon Personalize's own wording for the class; the
    /// variable part is the column the record did not fit.
    fn message(self) -> Option<String> {
        match self {
            SchemaOutcome::Accepted => None,
            SchemaOutcome::MissingRequired(column) => Some(format!(
                "Schema validation failed with {column}: missing required attribute"
            )),
            SchemaOutcome::TypeMismatch(column) => {
                Some(format!("Schema validation failed with {column}: type mismatch"))
            }
        }
    }
}

/// One row of the schema-validation table: a metadata route, the schema its dataset was
/// created with, the record's `properties` and the answer the rule requires.
struct SchemaCase {
    route: &'static str,
    schema: &'static str,
    properties: &'static str,
    outcome: SchemaOutcome,
}

/// The rows, spanning the metadata kind, the declared Avro type of the column the record
/// does or does not fit (string, long, double, and a union with `"null"`), the JSON type
/// the record sends, both forms a value of a numeric column is written in (the JSON number
/// and the quoted string the member documentation uses — `{"value": "100"}`), and the form
/// an unset column takes (an omitted key, an explicit `null`).
const SCHEMA_CASES: &[SchemaCase] = &[
    SchemaCase {
        route: "/users",
        schema: USERS_SCHEMA,
        properties: r#"{"tier":"gold","memberSince":1700000000}"#,
        outcome: SchemaOutcome::Accepted,
    },
    SchemaCase {
        route: "/users",
        schema: USERS_SCHEMA,
        properties: r#"{"tier":"gold","memberSince":"1700000000"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    SchemaCase {
        route: "/users",
        schema: USERS_SCHEMA,
        properties: r#"{"tier":"gold","memberSince":1700000000,"homeRegion":null}"#,
        outcome: SchemaOutcome::Accepted,
    },
    SchemaCase {
        route: "/users",
        schema: USERS_SCHEMA,
        properties: r#"{"homeRegion":"north"}"#,
        outcome: SchemaOutcome::MissingRequired("tier"),
    },
    SchemaCase {
        route: "/users",
        schema: USERS_SCHEMA,
        properties: r#"{"tier":"gold"}"#,
        outcome: SchemaOutcome::MissingRequired("membersince"),
    },
    SchemaCase {
        route: "/users",
        schema: USERS_SCHEMA,
        properties: r#"{"tier":"gold","memberSince":"last spring"}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
    SchemaCase {
        route: "/items",
        schema: ITEMS_SCHEMA,
        properties: r#"{"genre":"drama","price":9.99}"#,
        outcome: SchemaOutcome::Accepted,
    },
    SchemaCase {
        route: "/items",
        schema: ITEMS_SCHEMA,
        properties: r#"{"genre":"drama","price":"9.99"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    SchemaCase {
        route: "/items",
        schema: ITEMS_SCHEMA,
        properties: r#"{"genre":"drama","price":"free"}"#,
        outcome: SchemaOutcome::TypeMismatch("price"),
    },
    SchemaCase {
        route: "/items",
        schema: ITEMS_SCHEMA,
        properties: r#"{"price":9.99}"#,
        outcome: SchemaOutcome::MissingRequired("genre"),
    },
    SchemaCase {
        route: "/items",
        schema: ITEMS_SCHEMA,
        properties: r#"{"genre":7}"#,
        outcome: SchemaOutcome::TypeMismatch("genre"),
    },
    SchemaCase {
        route: "/actions",
        schema: ACTIONS_SCHEMA,
        properties: r#"{"actionValue":12,"notes":"watched"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    SchemaCase {
        route: "/actions",
        schema: ACTIONS_SCHEMA,
        properties: r#"{"actionValue":"100","notes":"watched"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    SchemaCase {
        route: "/actions",
        schema: ACTIONS_SCHEMA,
        properties: r#"{"actionValue":"12.5"}"#,
        outcome: SchemaOutcome::TypeMismatch("actionvalue"),
    },
    SchemaCase {
        route: "/actions",
        schema: ACTIONS_SCHEMA,
        properties: r#"{"notes":"watched"}"#,
        outcome: SchemaOutcome::MissingRequired("actionvalue"),
    },
    SchemaCase {
        route: "/actions",
        schema: ACTIONS_SCHEMA,
        properties: r#"{"actionValue":"twelve"}"#,
        outcome: SchemaOutcome::TypeMismatch("actionvalue"),
    },
];

/// The dataset a metadata route writes into, and the collection it writes.
fn metadata_target(route: &str) -> (&'static str, MetadataKind) {
    match route {
        "/items" => (ITEMS_DATASET, MetadataKind::Items),
        "/users" => (USERS_DATASET, MetadataKind::Users),
        "/actions" => (ACTIONS_DATASET, MetadataKind::Actions),
        other => panic!("{other} is not a metadata route"),
    }
}

/// Register a dataset carrying its schema document, as `CreateDataset` in the Personalize
/// control plane does: it associates the schema with the dataset, and the ingestion API
/// carries no dataset definition of its own.
fn seed_dataset_with_schema(emulator: &Emulator, dataset_arn: &str, schema: &str) {
    emulator
        .engine
        .state::<PersonalizeEventsState>()
        .lock()
        .register_dataset(dataset_arn)
        .expect("the store accepts the dataset")
        .schema = Some(schema.to_string());
}

/// A record's `properties` ARE the columns of its dataset's schema, written in camel case:
/// a column the schema requires and the record leaves unset, or a value the column's
/// declared Avro type does not hold, is refused `InvalidInputException` (400) and nothing is
/// stored; a record that fits every column answers 200 and is. A column declared with a
/// typed Avro primitive holds both forms a value of it is written in — the bare JSON value
/// and the quoted string the member documentation uses.
#[tokio::test]
async fn a_metadata_record_is_validated_against_the_columns_of_its_datasets_schema() {
    for case in SCHEMA_CASES {
        let (dataset, kind) = metadata_target(case.route);
        let label = format!("{} {}", case.route, case.properties);
        let emulator = Emulator::new();
        seed_dataset_with_schema(&emulator, dataset, case.schema);
        let reply = emulator
            .post(case.route, &body_with_properties(case.route, case.properties))
            .await;

        match case.outcome.message() {
            None => {
                assert_accepted(&label, &reply);
                assert_eq!(
                    emulator.stored_records(dataset, kind).len(),
                    1,
                    "case {label:?}: an accepted record is the whole result of the call"
                );
            }
            Some(expected) => {
                assert_refused(&label, &reply, 400, "InvalidInputException");
                assert_eq!(
                    refusal_message(&reply),
                    expected,
                    "case {label:?}: expected the message {expected:?}, got {:?}",
                    reply.body
                );
                assert!(
                    emulator.stored_records(dataset, kind).is_empty(),
                    "case {label:?}: a refused batch stores nothing, got {:?}",
                    emulator.stored_records(dataset, kind)
                );
            }
        }
    }
}

/// The accepted string form is stored exactly as it was submitted: validation reads what a
/// string spells, it does not rewrite the record, so a later reader of the dataset's
/// records sees the value the caller wrote.
#[tokio::test]
async fn the_string_form_of_a_typed_column_is_stored_as_the_record_wrote_it() {
    let cases = [
        (
            "/users",
            USERS_SCHEMA,
            r#"{"tier":"gold","memberSince":"1700000000"}"#,
            "user-1",
        ),
        (
            "/items",
            ITEMS_SCHEMA,
            r#"{"genre":"drama","price":"9.99"}"#,
            "item-1",
        ),
        (
            "/actions",
            ACTIONS_SCHEMA,
            r#"{"actionValue":"100","notes":"watched"}"#,
            "action-1",
        ),
    ];

    for (route, schema, properties, id) in cases {
        let (dataset, kind) = metadata_target(route);
        let case = format!("{route} {properties}");
        let emulator = Emulator::new();
        seed_dataset_with_schema(&emulator, dataset, schema);
        let reply = emulator
            .post(route, &body_with_properties(route, properties))
            .await;
        assert_accepted(&case, &reply);

        let stored = emulator.stored_records(dataset, kind);
        let record = stored
            .get(id)
            .unwrap_or_else(|| panic!("case {case:?}: expected the record stored, got {stored:?}"));
        let submitted: Value =
            serde_json::from_str(properties).expect("the submitted properties parse");
        assert_eq!(
            record.properties.as_ref(),
            Some(&submitted),
            "case {case:?}: expected the properties stored as submitted, got {:?}",
            record.properties
        );
    }
}

/// The bound of the rule: the columns come from the schema the control plane recorded with
/// the dataset, so a dataset registered without one is validated against no columns and
/// the same records are accepted.
#[tokio::test]
async fn a_dataset_registered_without_a_schema_is_validated_against_no_columns() {
    for case in SCHEMA_CASES {
        let (dataset, kind) = metadata_target(case.route);
        let label = format!("no schema: {} {}", case.route, case.properties);
        let emulator = Emulator::new();
        emulator.seed_dataset(dataset);
        let reply = emulator
            .post(case.route, &body_with_properties(case.route, case.properties))
            .await;
        assert_accepted(&label, &reply);
        assert_eq!(
            emulator.stored_records(dataset, kind).len(),
            1,
            "case {label:?}: the record is stored"
        );
    }
}

/// And the rule stays where it is documented: a metadata put reserves NO keyword, so the
/// field spelling of a reserved one is an ordinary property there.
#[tokio::test]
async fn a_metadata_put_accepts_the_field_spelling_of_a_reserved_keyword() {
    for (route, dataset) in [
        ("/items", ITEMS_DATASET),
        ("/users", USERS_DATASET),
        ("/actions", ACTIONS_DATASET),
    ] {
        for reserved in RESERVED_PROPERTY_KEYS {
            for key in spellings_of(reserved) {
                let case = format!("{route} properties keyed {key:?}");
                let emulator = Emulator::new();
                emulator.seed_dataset(dataset);
                let properties = json!({ key.as_str(): "x" }).to_string();
                let reply = emulator
                    .post(route, &body_with_properties(route, &properties))
                    .await;
                assert_accepted(&case, &reply);
            }
        }
    }
}

/// The three metadata routes, which share one schema-validation path.
const METADATA_ROUTES: [&str; 3] = ["/items", "/users", "/actions"];

/// A dataset schema declaring the record's key column and `extra_field` verbatim, so a row
/// can state exactly the `type` member it wants a column declared with. The key column
/// (`ITEM_ID` / `USER_ID` / `ACTION_ID`) is the one the service fills from the record's own
/// member, so no `properties` map is asked for it and `extra_field` is the only column a
/// record is judged against.
fn schema_declaring(route: &str, extra_field: &str) -> String {
    let (record, key_column) = match route {
        "/items" => ("Items", "ITEM_ID"),
        "/users" => ("Users", "USER_ID"),
        "/actions" => ("Actions", "ACTION_ID"),
        other => panic!("{other} is not a metadata route"),
    };
    format!(
        r#"{{"type":"record","name":"{record}",
        "namespace":"com.amazonaws.personalize.schema","fields":[
        {{"name":"{key_column}","type":"string"}},
        {extra_field}],"version":"1.0"}}"#
    )
}

/// A one-record metadata request for `route`: the record carries `properties` as written,
/// or carries no `properties` member at all for `None`.
fn metadata_body_carrying(route: &str, properties: Option<&str>) -> Value {
    let (dataset, member, id_member, id) = match route {
        "/items" => (ITEMS_DATASET, "items", "itemId", "item-1"),
        "/users" => (USERS_DATASET, "users", "userId", "user-1"),
        "/actions" => (ACTIONS_DATASET, "actions", "actionId", "action-1"),
        other => panic!("{other} is not a metadata route"),
    };
    let mut record = json!({ id_member: id });
    if let Some(properties) = properties {
        record["properties"] = json!(properties);
    }
    json!({ "datasetArn": dataset, member: [record] })
}

/// Field declarations whose `type` member states no Avro type name this emulator can read:
/// a nested type object carrying no `type` of its own, no `type` member at all, a `type`
/// that is not a type at all (a number, a boolean, a null), an empty union, a nested object
/// whose own `type` is unreadable in turn, and a union with one unreadable branch. The
/// forms are the ones a `type` member can take in an Avro record document — a name, a union
/// of them, or a nested type object (`smithy_query(query="doc", shape="User",
/// member="properties")` ties a record's properties to its dataset's schema fields).
const UNREADABLE_TYPE_DECLARATIONS: [&str; 8] = [
    r#"{"name":"TAGS","type":{"items":"string"}}"#,
    r#"{"name":"TAGS"}"#,
    r#"{"name":"TAGS","type":7}"#,
    r#"{"name":"TAGS","type":true}"#,
    r#"{"name":"TAGS","type":null}"#,
    r#"{"name":"TAGS","type":[]}"#,
    r#"{"name":"TAGS","type":{"type":{"items":"string"}}}"#,
    r#"{"name":"TAGS","type":["string",{"items":"string"}]}"#,
];

/// The `properties` a record can send for that column: a value of each JSON type, an
/// explicit `null`, an absent key, an empty map, and no `properties` member at all.
const RECORD_PROPERTIES: [Option<&str>; 8] = [
    Some(r#"{"tags":"a|b"}"#),
    Some(r#"{"TAGS":"a|b"}"#),
    Some(r#"{"tags":7}"#),
    Some(r#"{"tags":true}"#),
    Some(r#"{"tags":null}"#),
    Some(r#"{"genre":"drama"}"#),
    Some("{}"),
    None,
];

/// A column whose declared type the validator cannot read states no rule, so it judges no
/// record: whatever JSON type a record sends for such a column — and whether it sends one
/// at all — the put is served and the record stored. Refusing here would invent both a
/// required column and a type constraint the schema document never stated.
#[tokio::test]
async fn a_column_whose_declared_type_cannot_be_read_judges_no_record() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for declaration in UNREADABLE_TYPE_DECLARATIONS {
            for properties in RECORD_PROPERTIES {
                let case = format!("{route} schema field {declaration} record {properties:?}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, declaration));
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties))
                    .await;

                assert_accepted(&case, &reply);
                assert_eq!(
                    emulator.stored_records(dataset, kind).len(),
                    1,
                    "case {case:?}: the unjudged column stores the record, got {:?}",
                    emulator.stored_records(dataset, kind)
                );
            }
        }
    }
}

/// The bound of that rule, so it does not swallow the one thing a type NAME always states:
/// a name the validator does not match on is still a name, and a non-union column of one
/// does not admit `null`, so a record leaving it unset is refused while any value it does
/// send fits. The names are Avro's own complex-type names (`array`, `map`, `enum`, `fixed`,
/// `bytes`), none of which this emulator judges a value by.
#[tokio::test]
async fn an_unrecognised_type_name_still_requires_a_value_and_accepts_any() {
    let required_columns = [
        r#"{"name":"TAGS","type":"bytes"}"#,
        r#"{"name":"TAGS","type":"enum"}"#,
        r#"{"name":"TAGS","type":{"type":"array","items":"string"}}"#,
        r#"{"name":"TAGS","type":{"type":"map","values":"long"}}"#,
        r#"{"name":"TAGS","type":"fixed"}"#,
    ];
    let carried = [
        r#"{"tags":"a|b"}"#,
        r#"{"tags":7}"#,
        r#"{"tags":true}"#,
        r#"{"tags":["a","b"]}"#,
    ];
    let unset: [Option<&str>; 4] = [
        Some(r#"{"tags":null}"#),
        Some(r#"{"genre":"drama"}"#),
        Some("{}"),
        None,
    ];

    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for declaration in required_columns {
            for properties in carried {
                let case = format!("{route} schema field {declaration} carries {properties}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, declaration));
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, Some(properties)))
                    .await;
                assert_accepted(&case, &reply);
                assert_eq!(
                    emulator.stored_records(dataset, kind).len(),
                    1,
                    "case {case:?}: a value of an unjudged type fits, got {:?}",
                    emulator.stored_records(dataset, kind)
                );
            }

            for properties in unset {
                let case = format!("{route} schema field {declaration} unset {properties:?}");
                let expected = "Schema validation failed with tags: missing required attribute";
                let emulator = Emulator::new();
                seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, declaration));
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties))
                    .await;
                assert_refused(&case, &reply, 400, "InvalidInputException");
                assert_eq!(
                    refusal_message(&reply),
                    expected,
                    "case {case:?}: expected the message {expected:?}, got {:?}",
                    reply.body
                );
                assert!(
                    emulator.stored_records(dataset, kind).is_empty(),
                    "case {case:?}: a refused batch stores nothing, got {:?}",
                    emulator.stored_records(dataset, kind)
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// ONE ingestion pass, shared by both event streams
// ---------------------------------------------------------------------------

/// One submitted event-stream record as the ingestion pass itself sees it: the caller's
/// `eventId` (`None` when the caller omitted one) and the raw `properties` string (`None`
/// when the record carries none).
#[derive(Debug, Clone, Copy)]
struct StreamRecord {
    event_id: Option<&'static str>,
    properties: Option<&'static str>,
}

fn record(event_id: Option<&'static str>, properties: Option<&'static str>) -> StreamRecord {
    StreamRecord {
        event_id,
        properties,
    }
}

/// The `properties` member of the record each stream holds, as the model spells the shape
/// and the member: a value that is not a JSON object is refused against the member it was
/// submitted in, and that member is the one thing about the refusal that is per stream.
fn properties_member(route: &str) -> &'static str {
    match route {
        "/events" => "Event.properties",
        "/action-interactions" => "ActionInteraction.properties",
        other => panic!("no properties member for {other}"),
    }
}

/// A request for `route` carrying `batch`, written in the record shape of that route's
/// stream.
fn stream_batch_body(route: &str, batch: &[StreamRecord]) -> Value {
    let records: Vec<Value> = batch
        .iter()
        .enumerate()
        .map(|(index, held)| {
            let mut extra = serde_json::Map::new();
            if let Some(event_id) = held.event_id {
                extra.insert("eventId".to_string(), json!(event_id));
            }
            if let Some(properties) = held.properties {
                extra.insert("properties".to_string(), json!(properties));
            }
            let extra = Value::Object(extra);
            let at = 1_764_000_000.0 + index as f64;
            match route {
                "/events" => event("click", at, extra),
                "/action-interactions" => interaction(&format!("action-{index}"), at, extra),
                other => panic!("no record builder for {other}"),
            }
        })
        .collect();
    match route {
        "/events" => put_events_body("tracker-1", "session-1", records),
        "/action-interactions" => put_interactions_body("tracker-1", records),
        other => panic!("no body builder for {other}"),
    }
}

/// The event ids the `route` stream of `tracking_id` holds, in ingestion order.
fn stream_event_ids(emulator: &Emulator, route: &str, tracking_id: &str) -> Vec<String> {
    match route {
        "/events" => event_ids(&emulator.stored_events(tracking_id)),
        "/action-interactions" => emulator
            .stored_interactions(tracking_id)
            .iter()
            .map(|held| held.event_id.clone())
            .collect(),
        other => panic!("no stream for {other}"),
    }
}

/// Whether model training uses each record the `route` stream of `tracking_id` holds, in
/// ingestion order — the same order [`stream_event_ids`] reports.
fn stream_training_flags(emulator: &Emulator, route: &str, tracking_id: &str) -> Vec<bool> {
    match route {
        "/events" => emulator
            .stored_events(tracking_id)
            .iter()
            .map(|held| held.used_in_model_training)
            .collect(),
        "/action-interactions" => emulator
            .stored_interactions(tracking_id)
            .iter()
            .map(|held| held.used_in_model_training)
            .collect(),
        other => panic!("no stream for {other}"),
    }
}

/// What one batch earns from the pass.
#[derive(Debug)]
enum Outcome {
    /// Accepted: the caller's ids, every one of them in arrival order, plus this many
    /// records that were stamped with a generated id.
    Ingested {
        supplied: Vec<&'static str>,
        generated: usize,
    },
    /// Refused with the service's reserved-keyword sentence for this keyword.
    ReservedKey(&'static str),
    /// Refused as a `properties` value that is not a JSON object, named against the
    /// stream's own member.
    NotAnObject,
}

/// RULE: both event streams ingest a batch by ONE pass — the batch is validated whole
/// before any of it is stored, a record whose caller omitted `eventId` is stamped with a
/// generated one, and every record of the batch is stored, a record repeating an id the
/// stream already holds included — so the same batch earns the same outcome on either
/// stream, differing only in the `properties` member a refusal names.
///
/// The rows differ along batch size, where an omitted and a repeated id sit, and where in
/// the batch an unusable `properties` value sits (including in a record repeating an id,
/// which is refused like any other because validation precedes every store).
#[tokio::test]
async fn both_event_streams_ingest_a_batch_by_one_pass() {
    let cases: [(&str, Vec<StreamRecord>, Outcome); 8] = [
        (
            "one id, sent once",
            vec![record(Some("e-1"), None)],
            Outcome::Ingested {
                supplied: vec!["e-1"],
                generated: 0,
            },
        ),
        (
            "omitted ids around a repeated one",
            vec![
                record(Some("e-1"), None),
                record(None, None),
                record(Some("e-1"), None),
                record(None, None),
            ],
            Outcome::Ingested {
                supplied: vec!["e-1", "e-1"],
                generated: 2,
            },
        ),
        (
            "every id omitted, one record carrying properties",
            vec![
                record(None, None),
                record(None, Some(r#"{"numberOfRatings":"12"}"#)),
                record(None, None),
            ],
            Outcome::Ingested {
                supplied: vec![],
                generated: 3,
            },
        ),
        (
            "a full batch of ten, half of them repeats",
            vec![
                record(Some("a"), None),
                record(Some("b"), None),
                record(Some("c"), None),
                record(Some("d"), None),
                record(Some("e"), None),
                record(Some("a"), None),
                record(Some("b"), None),
                record(Some("c"), None),
                record(Some("d"), None),
                record(Some("e"), None),
            ],
            Outcome::Ingested {
                supplied: vec!["a", "b", "c", "d", "e", "a", "b", "c", "d", "e"],
                generated: 0,
            },
        ),
        (
            "a reserved keyword in the FIRST record of the batch",
            vec![
                record(Some("e-1"), Some(r#"{"sessionId":"x"}"#)),
                record(Some("e-2"), None),
            ],
            Outcome::ReservedKey("sessionId"),
        ),
        (
            "a reserved keyword in the LAST record of the batch",
            vec![
                record(Some("e-1"), None),
                record(None, None),
                record(Some("e-2"), Some(r#"{"IMPRESSION":"x"}"#)),
            ],
            Outcome::ReservedKey("impression"),
        ),
        (
            "a reserved keyword in a record repeating an id of the batch",
            vec![
                record(Some("e-1"), None),
                record(Some("e-1"), Some(r#"{"timestamp":"x"}"#)),
            ],
            Outcome::ReservedKey("timestamp"),
        ),
        (
            "properties that are not a JSON object",
            vec![
                record(None, None),
                record(Some("e-1"), Some(r#"["numberOfRatings"]"#)),
            ],
            Outcome::NotAnObject,
        ),
    ];

    for route in EVENT_STREAM_ROUTES {
        for (label, batch, outcome) in &cases {
            let case = format!("{route} {label}");
            // A fresh emulator per row, so the stream holds only this row's batch.
            let emulator = Emulator::new();
            emulator.seed_tracker("tracker-1");

            let reply = emulator
                .post(route, &stream_batch_body(route, batch))
                .await;
            let stored = stream_event_ids(&emulator, route, "tracker-1");

            match outcome {
                Outcome::Ingested {
                    supplied,
                    generated,
                } => {
                    assert_accepted(&case, &reply);
                    assert_eq!(
                        stored.len(),
                        supplied.len() + generated,
                        "case {case:?}: expected {} stored records, got {stored:?}",
                        supplied.len() + generated
                    );
                    let held_supplied: Vec<String> = stored
                        .iter()
                        .filter(|id| supplied.contains(&id.as_str()))
                        .cloned()
                        .collect();
                    assert_eq!(
                        held_supplied,
                        supplied
                            .iter()
                            .map(|id| (*id).to_string())
                            .collect::<Vec<_>>(),
                        "case {case:?}: expected every id the caller sent, in arrival \
                         order, got {stored:?}"
                    );
                    let minted: Vec<String> = stored
                        .iter()
                        .filter(|id| !supplied.contains(&id.as_str()))
                        .cloned()
                        .collect();
                    assert_eq!(
                        minted.len(),
                        *generated,
                        "case {case:?}: expected {generated} generated ids, got {minted:?}"
                    );
                    let mut distinct = minted.clone();
                    distinct.sort();
                    distinct.dedup();
                    assert_eq!(
                        distinct.len(),
                        minted.len(),
                        "case {case:?}: a generated event id must be unique, got {minted:?}"
                    );
                    assert!(
                        minted.iter().all(|id| !id.is_empty() && id.len() <= 256),
                        "case {case:?}: a generated id must satisfy length 1..256, got \
                         {minted:?}"
                    );
                }
                Outcome::ReservedKey(reserved) => {
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    let message = refusal_message(&reply);
                    assert_eq!(
                        message,
                        reserved_keyword_message(reserved),
                        "case {case:?}: both streams state one sentence for a reserved \
                         keyword, got {message:?}"
                    );
                    assert!(
                        stored.is_empty(),
                        "case {case:?}: a refused batch stores none of itself, got {stored:?}"
                    );
                }
                Outcome::NotAnObject => {
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    let message = refusal_message(&reply);
                    assert!(
                        message.starts_with(properties_member(route)),
                        "case {case:?}: expected the refusal to name {:?}, got {message:?}",
                        properties_member(route)
                    );
                    assert!(
                        stored.is_empty(),
                        "case {case:?}: a refused batch stores none of itself, got {stored:?}"
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// A dataset column is judged by its DECLARATION, never by what it is called
// ---------------------------------------------------------------------------

/// The reserved event keywords a metadata record of `kind` carries NO member for: the six
/// keywords `Event$properties` / `ActionInteraction$properties` list
/// ([`RESERVED_PROPERTY_KEYS`], which cites the model doc), minus the ONE that names this
/// record's own identifier member ([`MetadataKind::record_id_member`]), which the service
/// does fill from the record itself and which
/// [`the_record_identifier_column_is_the_only_exempt_column`] covers.
///
/// It is one keyword per kind, not the three identifier members together: `userId` is a
/// keyword an item or action record carries no member for, because only a user record has
/// a `userId`.
fn keywords_a_metadata_record_carries_no_member_for(kind: MetadataKind) -> Vec<&'static str> {
    RESERVED_PROPERTY_KEYS
        .into_iter()
        .filter(|keyword| *keyword != kind.record_id_member())
        .collect()
}

/// What the rule requires for one column declaration and one record, stated without the
/// column's name so a row can be run for any column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColumnOutcome {
    /// The record fits the column: HTTP 200 and the record is stored.
    Accepted,
    /// The column admits no null and the record has no value for it.
    MissingRequired,
    /// The record's value is of a JSON type the declared Avro type does not hold.
    TypeMismatch,
}

impl ColumnOutcome {
    /// The `message` of the 400 this outcome is answered with, for the column named
    /// `column` in the one normal form both of its spellings fold to, or `None` for an
    /// accepted record.
    fn message(self, column: &str) -> Option<String> {
        match self {
            ColumnOutcome::Accepted => None,
            ColumnOutcome::MissingRequired => Some(format!(
                "Schema validation failed with {column}: missing required attribute"
            )),
            ColumnOutcome::TypeMismatch => Some(format!(
                "Schema validation failed with {column}: type mismatch"
            )),
        }
    }
}

/// One row of the column table: the Avro `type` the column is declared with, what the
/// record sends for it, and the answer the rule requires. `{key}` in `properties` stands
/// for the column's camel-case properties key and `{field}` for the upper-snake spelling a
/// schema declares, so one row runs for any column name.
struct ColumnCase {
    declared_type: &'static str,
    /// The record's `properties`, or `None` for a record carrying no `properties` member.
    properties: Option<&'static str>,
    outcome: ColumnOutcome,
}

/// The rows, spanning the declared Avro type (a string type, an integer type, and a union
/// with `"null"` — the optional column), the JSON type the record sends for it, the
/// spelling the record writes the key in, and the form an unset column takes (an omitted
/// key, an explicit `null`, no `properties` member at all).
const COLUMN_CASES: &[ColumnCase] = &[
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":"x"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":"x"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":true}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::MissingRequired,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":null}"#),
        outcome: ColumnOutcome::MissingRequired,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: None,
        outcome: ColumnOutcome::MissingRequired,
    },
    ColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":1700000000}"#),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":"last spring"}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    ColumnCase {
        declared_type: r#""long""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::MissingRequired,
    },
    ColumnCase {
        declared_type: r#"["null","string"]"#,
        properties: Some("{}"),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#"["null","string"]"#,
        properties: None,
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#"["null","string"]"#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
];

/// A metadata record carries nothing but its identifier and its `properties`, so every
/// column of its dataset's schema other than that identifier can only be filled from the
/// properties map — WHATEVER the column is called. A column named like one of the keywords
/// an event's properties map reserves is therefore judged by the two schema rules exactly
/// as an ordinarily named column is: required when its declared type admits no null, and
/// type-checked against the value the record does send.
#[tokio::test]
async fn a_column_named_like_an_event_keyword_is_judged_like_any_other_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for keyword in keywords_a_metadata_record_carries_no_member_for(kind) {
            let field = field_name(keyword);
            // The column as a refusal states it: one normal form, lower-cased and without
            // the word separators.
            let column = field.replace('_', "").to_lowercase();
            for case in COLUMN_CASES {
                let declaration =
                    format!(r#"{{"name":"{field}","type":{}}}"#, case.declared_type);
                let properties = case.properties.map(|properties| {
                    properties.replace("{key}", keyword).replace("{field}", &field)
                });
                let label = format!("{route} column {declaration} record {properties:?}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, &declaration));
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties.as_deref()))
                    .await;

                match case.outcome.message(&column) {
                    None => {
                        assert_accepted(&label, &reply);
                        assert_eq!(
                            emulator.stored_records(dataset, kind).len(),
                            1,
                            "case {label:?}: a record that fits the column is stored, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                    Some(expected) => {
                        assert_refused(&label, &reply, 400, "InvalidInputException");
                        assert_eq!(
                            refusal_message(&reply),
                            expected,
                            "case {label:?}: expected the message {expected:?}, got {:?}",
                            reply.body
                        );
                        assert!(
                            emulator.stored_records(dataset, kind).is_empty(),
                            "case {label:?}: a refused batch stores nothing, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                }
            }
        }
    }
}

/// The bound of that rule: the ONE column a metadata record does carry a member for stays
/// exempt. The identifier column (`ITEM_ID` / `USER_ID` / `ACTION_ID`, declared required by
/// [`schema_declaring`]) is named by no properties key here and the put is still served —
/// including `USER_ID`, which is also one of the event keywords: what exempts it is the
/// record's own `userId` member, not the name.
#[tokio::test]
async fn the_record_identifier_column_is_the_only_exempt_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for properties in [Some(r#"{"tags":"a|b"}"#), Some("{}"), None] {
            let label = format!("{route} identifier column, record {properties:?}");
            let emulator = Emulator::new();
            // The other column is optional, so the identifier is the only one the record
            // could be refused for.
            seed_dataset_with_schema(
                &emulator,
                dataset,
                &schema_declaring(route, r#"{"name":"TAGS","type":["null","string"]}"#),
            );
            let reply = emulator
                .post(route, &metadata_body_carrying(route, properties))
                .await;

            assert_accepted(&label, &reply);
            assert_eq!(
                emulator.stored_records(dataset, kind).len(),
                1,
                "case {label:?}: the identifier is filled from the record's own member, got {:?}",
                emulator.stored_records(dataset, kind)
            );
        }
    }
}

/// And a union pairing `"null"` with such a name is the optional column it declares: the
/// `null` branch is readable, so the column is not required, and the other branch judges
/// no value.
#[tokio::test]
async fn a_union_of_null_and_an_unrecognised_type_name_is_an_optional_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for declaration in [
            r#"{"name":"TAGS","type":["null","bytes"]}"#,
            r#"{"name":"TAGS","type":["null",{"type":"array","items":"string"}]}"#,
        ] {
            for properties in RECORD_PROPERTIES {
                let case = format!("{route} schema field {declaration} record {properties:?}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, declaration));
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties))
                    .await;
                assert_accepted(&case, &reply);
                assert_eq!(
                    emulator.stored_records(dataset, kind).len(),
                    1,
                    "case {case:?}: an optional column stores the record, got {:?}",
                    emulator.stored_records(dataset, kind)
                );
            }
        }
    }
}

/// One row of the repeated-spelling table: the column the record's dataset declares, the
/// `properties` the record sends for it, and the answer the rule requires.
struct RepeatedSpellingCase {
    /// The one judged column, declared verbatim as a field of the record's schema.
    column: &'static str,
    /// The record's `properties`, naming that column in more than one spelling (the last
    /// rows name it once, as the bound of the rule).
    properties: &'static str,
    outcome: SchemaOutcome,
}

/// The rows, spanning what the rule generalises over: how many spellings of one column a
/// record writes (one, two, three), which of them carries the value that does not fit
/// (the first the map holds, the last, one in the middle), which of the two rules it
/// breaks (a JSON type the column does not hold, an explicit `null` on a column that
/// requires a value), and the column's declared Avro type (`string`, `long`, a union with
/// `"null"`, and a type name this emulator judges no value by).
///
/// The spellings are the ones the correspondence between a `properties` key and a schema
/// field admits — the same name with its case folded and its word separators dropped — so
/// `MEMBER_SINCE`, `memberSince` and `member_since` are one column, and `memberSinceDate`
/// is another column entirely.
const REPEATED_SPELLING_CASES: &[RepeatedSpellingCase] = &[
    // Two spellings of a `long` column, the value that does not fit written in the second
    // one the map holds, then in the first: neither position hides it.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":"last spring"}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":"last spring","memberSince":1700000000}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
    // Three spellings, every one of them a value the column holds.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":17,"member_since":1}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // Three spellings, the one in the middle of the map's order carrying a value the
    // column does not hold.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":true,"member_since":1}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
    // The required-value rule, with the explicit `null` behind a spelling that does carry
    // a value, and ahead of it.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":null}"#,
        outcome: SchemaOutcome::MissingRequired("membersince"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":null,"memberSince":1700000000}"#,
        outcome: SchemaOutcome::MissingRequired("membersince"),
    },
    // A `string` column, both of its rules, with the spellings of a one-word name.
    RepeatedSpellingCase {
        column: r#"{"name":"TIER","type":"string"}"#,
        properties: r#"{"TIER":"gold","tier":7}"#,
        outcome: SchemaOutcome::TypeMismatch("tier"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"TIER","type":"string"}"#,
        properties: r#"{"TIER":"gold","tier":null}"#,
        outcome: SchemaOutcome::MissingRequired("tier"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"TIER","type":"string"}"#,
        properties: r#"{"TIER":"gold","tier":"silver"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // An optional column: `null` is a value the union admits in every spelling, while a
    // number is one neither branch holds.
    RepeatedSpellingCase {
        column: r#"{"name":"HOME_REGION","type":["null","string"]}"#,
        properties: r#"{"HOME_REGION":null,"homeRegion":"north"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    RepeatedSpellingCase {
        column: r#"{"name":"HOME_REGION","type":["null","string"]}"#,
        properties: r#"{"HOME_REGION":"north","homeRegion":7}"#,
        outcome: SchemaOutcome::TypeMismatch("homeregion"),
    },
    // The bound of the rule in the other direction: a column whose declared type this
    // validator judges no VALUE by holds every one of its spellings. (Such a column still
    // requires a value — a non-union type name admits no null — so each spelling carries
    // one here.)
    RepeatedSpellingCase {
        column: r#"{"name":"TAGS","type":"bytes"}"#,
        properties: r#"{"TAGS":7,"tags":"a|b"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // …while the rule it DOES state — a non-union type name admits no null, so the column
    // requires a value — is still asked of every spelling.
    RepeatedSpellingCase {
        column: r#"{"name":"TAGS","type":"bytes"}"#,
        properties: r#"{"TAGS":7,"tags":null}"#,
        outcome: SchemaOutcome::MissingRequired("tags"),
    },
    // And a key that is NOT a spelling of the column is not judged against it: the fold
    // is over case and word separators only, so a longer name is a different field, left
    // to the column it names (here, none).
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSinceDate":"last spring"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // One spelling, the two outcomes the single-key record already has: the rule is the
    // same rule, applied once.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"memberSince":1700000000}"#,
        outcome: SchemaOutcome::Accepted,
    },
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"memberSince":"last spring"}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
];

/// A `properties` key and the schema field it names are two spellings of ONE column, and a
/// free-form JSON map may write that one name several times — so EVERY key naming a column
/// is a value OF it and is judged against it. A record whose second spelling of a column
/// carries a value the column does not hold, or an explicit `null` where the column
/// requires a value, is refused `InvalidInputException` (400) and stores nothing, whichever
/// position that key takes in the map; a record whose every spelling fits is accepted and
/// stored with all of them, so a later read of any of those keys reads a judged value.
#[tokio::test]
async fn every_properties_key_naming_a_column_is_judged_against_that_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for row in REPEATED_SPELLING_CASES {
            let case = format!("{route} column {} record {}", row.column, row.properties);
            let emulator = Emulator::new();
            seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, row.column));
            let reply = emulator
                .post(route, &metadata_body_carrying(route, Some(row.properties)))
                .await;

            match row.outcome.message() {
                None => {
                    assert_accepted(&case, &reply);
                    let stored = emulator.stored_records(dataset, kind);
                    let record = stored
                        .values()
                        .next()
                        .unwrap_or_else(|| panic!("case {case:?}: the record is stored"));
                    let submitted: Value = serde_json::from_str(row.properties)
                        .expect("the row's properties are a JSON object");
                    assert_eq!(
                        record.properties.as_ref(),
                        Some(&submitted),
                        "case {case:?}: an accepted record keeps every key it sent, got {:?}",
                        record.properties
                    );
                }
                Some(expected) => {
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    assert_eq!(
                        refusal_message(&reply),
                        expected,
                        "case {case:?}: expected the message {expected:?}, got {:?}",
                        reply.body
                    );
                    assert!(
                        emulator.stored_records(dataset, kind).is_empty(),
                        "case {case:?}: a refused batch stores nothing, got {:?}",
                        emulator.stored_records(dataset, kind)
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The exempt column is the record's OWN identifier column, and only the
// required-value rule spares it
// ---------------------------------------------------------------------------

/// The three metadata kinds, so a row can be run for the identifier member of a kind OTHER
/// than the one being put.
const METADATA_KINDS: [MetadataKind; 3] = [
    MetadataKind::Items,
    MetadataKind::Users,
    MetadataKind::Actions,
];

/// A dataset schema whose ONLY column is `field`, declared verbatim, so a row states
/// exactly the `type` member it wants the record's identifier column declared with.
fn schema_of_one_column(route: &str, field: &str) -> String {
    let record = match route {
        "/items" => "Items",
        "/users" => "Users",
        "/actions" => "Actions",
        other => panic!("{other} is not a metadata route"),
    };
    format!(
        r#"{{"type":"record","name":"{record}",
        "namespace":"com.amazonaws.personalize.schema","fields":[
        {field}],"version":"1.0"}}"#
    )
}

/// A metadata record carries exactly ONE identifier member — `Item$itemId`, `User$userId`,
/// `Action$actionId` (`smithy_query(query="shape", shape="Item,User,Action")`) — so a
/// column named after a DIFFERENT kind's identifier has no member the service could fill it
/// from and is judged by both schema rules like any ordinarily named column: required when
/// its declared type admits no null, and type-checked against the value the record sends.
///
/// The rows are the whole column table ([`COLUMN_CASES`]: the declared Avro type, the JSON
/// type the record sends, the spelling it writes the key in, and the forms an unset column
/// takes), run on each route for the two identifier members a record of that route's kind
/// does not carry.
#[tokio::test]
async fn a_column_named_after_another_kinds_identifier_is_judged_like_any_other_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        let foreign_members = METADATA_KINDS
            .into_iter()
            .filter(|other| *other != kind)
            .map(MetadataKind::record_id_member);
        for member in foreign_members {
            let field = field_name(member);
            // The column as a refusal states it: one normal form, lower-cased and without
            // the word separators.
            let column = field.replace('_', "").to_lowercase();
            for case in COLUMN_CASES {
                let declaration = format!(r#"{{"name":"{field}","type":{}}}"#, case.declared_type);
                let properties = case.properties.map(|properties| {
                    properties.replace("{key}", member).replace("{field}", &field)
                });
                let label = format!("{route} column {declaration} record {properties:?}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(
                    &emulator,
                    dataset,
                    &schema_declaring(route, &declaration),
                );
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties.as_deref()))
                    .await;

                match case.outcome.message(&column) {
                    None => {
                        assert_accepted(&label, &reply);
                        assert_eq!(
                            emulator.stored_records(dataset, kind).len(),
                            1,
                            "case {label:?}: a record that fits the column is stored, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                    Some(expected) => {
                        assert_refused(&label, &reply, 400, "InvalidInputException");
                        assert_eq!(
                            refusal_message(&reply),
                            expected,
                            "case {label:?}: expected the message {expected:?}, got {:?}",
                            reply.body
                        );
                        assert!(
                            emulator.stored_records(dataset, kind).is_empty(),
                            "case {label:?}: a refused batch stores nothing, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                }
            }
        }
    }
}

/// One row of the identifier-column table: the Avro `type` the record's OWN identifier
/// column is declared with, what the record's `properties` write for that column (`{key}`
/// stands for the identifier member's camel-case name and `{field}` for the upper-snake
/// spelling a schema declares), and the answer the rule requires.
struct IdentifierColumnCase {
    declared_type: &'static str,
    /// The record's `properties`, or `None` for a record carrying no `properties` member.
    properties: Option<&'static str>,
    outcome: ColumnOutcome,
}

/// The rows, spanning both rules asked of that one column: the forms an unset column takes
/// (an omitted key, an explicit `null`, an empty map, no `properties` member at all), which
/// the exemption admits whatever the declared type is; and the JSON type of a value the
/// record DOES write for it, which the exemption does not touch — spanning the declared
/// type (a string type, an integer type, a union with `"null"`) and the spelling the key is
/// written in.
const IDENTIFIER_COLUMN_CASES: &[IdentifierColumnCase] = &[
    // The exemption: the service fills this column from the record's own member, so the
    // properties map is never asked for it.
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: None,
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":null}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{field}":null}"#),
        outcome: ColumnOutcome::Accepted,
    },
    // Its bound: a value the record does write for the column is a value OF that column,
    // so the type rule is asked of it like any other.
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":"other"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":"other"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":true}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":1700000000}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":"other"}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    IdentifierColumnCase {
        declared_type: r#"["null","string"]"#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
];

/// The ONE column a metadata record states outside its properties map — the column its own
/// identifier member names — is exempt from the required-value rule only: leaving it out of
/// the properties map is not leaving it unset, but a value the record does write for it is
/// a value of that column and is type-checked like any other, so a JSON type the column's
/// declared Avro type does not hold is `InvalidInputException` (400) and stores nothing.
#[tokio::test]
async fn the_exempt_identifier_column_is_still_type_checked_against_a_value_the_record_sends() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        let member = kind.record_id_member();
        let field = field_name(member);
        let column = field.replace('_', "").to_lowercase();
        for case in IDENTIFIER_COLUMN_CASES {
            let declaration = format!(r#"{{"name":"{field}","type":{}}}"#, case.declared_type);
            let properties = case.properties.map(|properties| {
                properties.replace("{key}", member).replace("{field}", &field)
            });
            let label = format!("{route} column {declaration} record {properties:?}");
            let emulator = Emulator::new();
            seed_dataset_with_schema(&emulator, dataset, &schema_of_one_column(route, &declaration));
            let reply = emulator
                .post(route, &metadata_body_carrying(route, properties.as_deref()))
                .await;

            match case.outcome.message(&column) {
                None => {
                    assert_accepted(&label, &reply);
                    assert_eq!(
                        emulator.stored_records(dataset, kind).len(),
                        1,
                        "case {label:?}: a record that fits the column is stored, got {:?}",
                        emulator.stored_records(dataset, kind)
                    );
                }
                Some(expected) => {
                    assert_refused(&label, &reply, 400, "InvalidInputException");
                    assert_eq!(
                        refusal_message(&reply),
                        expected,
                        "case {label:?}: expected the message {expected:?}, got {:?}",
                        reply.body
                    );
                    assert!(
                        emulator.stored_records(dataset, kind).is_empty(),
                        "case {label:?}: a refused batch stores nothing, got {:?}",
                        emulator.stored_records(dataset, kind)
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The retention rule both event streams are pushed under
// ---------------------------------------------------------------------------

/// How many records the `route` stream retains, as the crate publishes the cap.
fn stream_retention(route: &str) -> usize {
    match route {
        "/events" => MAX_EVENTS_PER_TRACKER,
        "/action-interactions" => MAX_ACTION_INTERACTIONS_PER_TRACKER,
        other => panic!("no retention for {other}"),
    }
}

/// How many DISTINCT event ids the `route` stream of `tracking_id` holds records under.
fn remembered_stream_event_ids(emulator: &Emulator, route: &str, tracking_id: &str) -> usize {
    match route {
        "/events" => emulator.remembered_event_ids(tracking_id),
        "/action-interactions" => emulator.remembered_interaction_event_ids(tracking_id),
        other => panic!("no stream for {other}"),
    }
}

/// A request for `route` carrying one record per id of `ids`, in that order, written in
/// the record shape of that route's stream.
fn stream_body_with_ids(route: &str, tracking_id: &str, ids: &[String]) -> Value {
    let records: Vec<Value> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| {
            let extra = json!({ "eventId": id });
            let at = 1_764_000_000.0 + index as f64;
            match route {
                "/events" => event("click", at, extra),
                "/action-interactions" => interaction(&format!("action-{index}"), at, extra),
                other => panic!("no record builder for {other}"),
            }
        })
        .collect();
    match route {
        "/events" => put_events_body(tracking_id, "session-1", records),
        "/action-interactions" => put_interactions_body(tracking_id, records),
        other => panic!("no body builder for {other}"),
    }
}

/// Ingest one record per id of `ids` into the `route` stream of `tracking_id`, in batches
/// of the modelled maximum, requiring every call to be accepted.
async fn ingest_stream_ids(emulator: &Emulator, route: &str, tracking_id: &str, ids: &[String]) {
    for (batch, chunk) in ids.chunks(MAX_BATCH).enumerate() {
        let case = format!("{route} batch {batch}");
        assert_accepted(
            &case,
            &emulator
                .post(route, &stream_body_with_ids(route, tracking_id, chunk))
                .await,
        );
    }
}

/// How many records of the `route` stream carry `event_id`.
fn times_held(emulator: &Emulator, route: &str, tracking_id: &str, event_id: &str) -> usize {
    stream_event_ids(emulator, route, tracking_id)
        .iter()
        .filter(|held| *held == event_id)
        .count()
}

/// RULE: a record is appended to an event stream of a tracker under ONE retention rule —
/// a stream already at its cap drops its OLDEST record and forgets that record's hold on
/// its event id before appending the new one — so a stream never outgrows its cap, the
/// ids it holds records under never outgrow the records themselves, and an event id whose
/// last record fell out of retention is unseen again, so the next record sent under it is
/// the first with that id.
///
/// The rows are the two streams and the two operations that reach that rule
/// (`PutEvents` into the item-interaction stream, `PutActionInteractions` into the
/// action-interaction stream), each driven over the wire past its own cap: the rule is
/// stated once, so both streams must answer the same way.
#[tokio::test]
async fn both_event_streams_push_under_one_retention_rule() {
    for route in EVENT_STREAM_ROUTES {
        let emulator = Emulator::new();
        emulator.seed_tracker("tracker-1");
        let retained = stream_retention(route);

        // Filled exactly to the cap, a stream has dropped nothing.
        let held: Vec<String> = (0..retained).map(|index| format!("held-{index}")).collect();
        ingest_stream_ids(&emulator, route, "tracker-1", &held).await;
        let at_cap = stream_event_ids(&emulator, route, "tracker-1");
        assert_eq!(
            (at_cap.len(), at_cap.first(), at_cap.last()),
            (retained, held.first(), held.last()),
            "case {route:?} at the cap: expected the stream to hold all {retained} records \
             in ingestion order, got {} record(s) {:?}..{:?}",
            at_cap.len(),
            at_cap.first(),
            at_cap.last()
        );
        assert_eq!(
            remembered_stream_event_ids(&emulator, route, "tracker-1"),
            retained,
            "case {route:?} at the cap: the ids held must match the stream, got {}",
            remembered_stream_event_ids(&emulator, route, "tracker-1")
        );

        // One batch past the cap drops exactly that many of the OLDEST records.
        let fresh: Vec<String> = (0..MAX_BATCH)
            .map(|index| format!("fresh-{index}"))
            .collect();
        ingest_stream_ids(&emulator, route, "tracker-1", &fresh).await;
        let past_cap = stream_event_ids(&emulator, route, "tracker-1");
        assert_eq!(
            (past_cap.len(), past_cap.first(), past_cap.last()),
            (retained, held.get(MAX_BATCH), fresh.last()),
            "case {route:?} one batch past the cap: expected the oldest {MAX_BATCH} records \
             dropped and the stream still at {retained}, got {} record(s) {:?}..{:?}",
            past_cap.len(),
            past_cap.first(),
            past_cap.last()
        );
        assert_eq!(
            remembered_stream_event_ids(&emulator, route, "tracker-1"),
            retained,
            "case {route:?} one batch past the cap: the ids held must not outgrow \
             the stream, got {}",
            remembered_stream_event_ids(&emulator, route, "tracker-1")
        );

        // An id the stream dropped is forgotten with its record, so sending it again is a
        // new record rather than a repeat.
        let dropped = held[0].clone();
        ingest_stream_ids(
            &emulator,
            route,
            "tracker-1",
            std::slice::from_ref(&dropped),
        )
        .await;
        let revived = stream_event_ids(&emulator, route, "tracker-1");
        assert_eq!(
            (revived.len(), revived.last()),
            (retained, Some(&dropped)),
            "case {route:?} re-sending a dropped id: expected it ingested as a new record \
             with the stream still at {retained}, got {} record(s) ending {:?}",
            revived.len(),
            revived.last()
        );
        assert_eq!(
            times_held(&emulator, route, "tracker-1", &dropped),
            1,
            "case {route:?} re-sending a dropped id: expected it held once, got {}",
            times_held(&emulator, route, "tracker-1", &dropped)
        );

        // An id still in retention is held by its own record, so sending it again appends
        // a SECOND record under it — the stream keeps every record it ingests — and the
        // stream stays at its cap by dropping its oldest.
        let kept = fresh[0].clone();
        ingest_stream_ids(&emulator, route, "tracker-1", std::slice::from_ref(&kept)).await;
        let after = stream_event_ids(&emulator, route, "tracker-1");
        assert_eq!(
            (after.len(), after.last()),
            (retained, Some(&kept)),
            "case {route:?} re-sending a retained id: expected it appended with the stream \
             still at {retained}, got {} record(s) ending {:?}",
            after.len(),
            after.last()
        );
        assert_eq!(
            times_held(&emulator, route, "tracker-1", &kept),
            2,
            "case {route:?} re-sending a retained id: expected the stream to hold both \
             records sent under it, got {}",
            times_held(&emulator, route, "tracker-1", &kept)
        );
        assert_eq!(
            stream_training_flags(&emulator, route, "tracker-1")
                .into_iter()
                .zip(after.iter())
                .filter(|(_, id)| *id == &kept)
                .map(|(used, _)| used)
                .collect::<Vec<bool>>(),
            vec![true, false],
            "case {route:?} re-sending a retained id: expected only the FIRST record under \
             it to be used in model training"
        );
        assert_eq!(
            remembered_stream_event_ids(&emulator, route, "tracker-1"),
            retained - 1,
            "case {route:?} after both re-sends: the ids held must stay inside the size \
             of the stream, one of them now naming two records, got {}",
            remembered_stream_event_ids(&emulator, route, "tracker-1")
        );
    }
}
