// SPDX-License-Identifier: CC0-1.0

//! Which registered ARNs this service reads as a dataset, asked of both halves of the crate
//! over the wire.
//!
//! RULE: a dataset's TYPE is read only from a value that is the ARN of a dataset — one whose
//! resource field names the `dataset` resource type and carries a dataset group name and a
//! type segment under it — so an ARN whose resource names any other type names no dataset,
//! and therefore no dataset of any type, to every reading of it. The two readings are the
//! same question: a metadata put asks which type the submitted ARN names
//! (`crate::state::dataset_type_segment`), and an event stream asks whether the dataset
//! behind a tracking id's dataset group is of the type its records are
//! (`crate::state::in_dataset_group`), and one registry entry cannot be a typed dataset to
//! one and no dataset at all to the other.
//!
//! The rows are a table over the resource field's own form — the form the control plane
//! mints, the same form written with the other separator AWS renders a resource with, four
//! other resource types (one of them a near miss on the token `dataset`), a dataset resource
//! naming no group, one whose group name is empty, and one carrying a further segment under
//! its type — across two ARN localities and, for the metadata half, each of the three puts
//! and the dataset type it serves.
//!
//! The suite drives the puts through the production router, so what it asserts is what a
//! client sees — the status, the `x-amzn-errortype` and the `message` — and reads back
//! through the shared engine's store what each call persisted (every operation of this
//! service answers an empty body).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{
    service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState, DatasetType,
    MetadataKind,
};

/// The region the request's SigV4 credential scope names. Nothing in this service is
/// regional; the scope is what routes the request.
const REGION: &str = "us-east-1";

/// What a metadata put answers for a `datasetArn` that resolves to no dataset, and what the
/// items and users puts answer for one naming a dataset they do not serve: the input
/// member's name prefixed with `Invalid `, written out here independently of the service's
/// own constant so a drift in that constant fails this suite.
const INVALID_DATASET_ARN: &str = "Invalid datasetArn";

/// What `PutActionInteractions` answers for a tracking id it can ingest no action-interaction
/// stream through, written out here independently of the service's own constant for the same
/// reason.
const ACTION_INTERACTIONS_NOT_SUPPORTED: &str = "ActionInteractions is not supported.";

/// A `properties` map that is a JSON object and names no column of a dataset registered
/// without a schema, so a record carrying it is judged only by the question a row is about.
const ORDINARY_PROPERTIES: &str = r#"{"numberOfRatings":"12"}"#;

/// One wire answer, reduced to what a client can branch on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_type: String,
    body: String,
}

impl Reply {
    /// The `message` of a refusal, or the empty string for an answer carrying none.
    fn message(&self) -> String {
        serde_json::from_str::<Value>(&self.body)
            .ok()
            .and_then(|body| {
                body.get("message")
                    .or_else(|| body.get("Message"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }
}

/// This service alone on a fresh engine, driven in-process through the production router.
/// The engine is kept so the suite can seed the registry the control plane fills
/// (`CreateDataset` / `CreateEventTracker` live in the `personalize` service) and read back
/// what a put persisted.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<::engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so nothing is verified. The header is still what routes the request.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn post(&self, uri: &str, body: &Value) -> Reply {
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/personalize/aws4_request, \
             SignedHeaders=host, Signature=deadbeef"
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", format!("personalize-events.{REGION}.amazonaws.com"))
            .header("authorization", authorization)
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");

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

    fn store(
        &self,
    ) -> ::engine::ServiceState<ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState> {
        service_state(&*self.engine).expect("the shared engine holds this service's store")
    }

    /// Register a dataset through the registry seam, as `CreateDataset` does. The type comes
    /// from the ARN, which is where the control plane records it.
    fn seed_dataset(&self, dataset_arn: &str) {
        self.store()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset");
    }

    /// Register an event tracker against the dataset group whoever minted the tracking id
    /// recorded for it, as `CreateEventTracker` does.
    fn seed_tracker(&self, tracking_id: &str, dataset_group_arn: &str) {
        self.store()
            .lock()
            .register_event_tracker(tracking_id, Some(dataset_group_arn.to_string()))
            .expect("the store accepts the tracker");
    }

    /// The type the registry recorded for a registered ARN.
    fn recorded_type(&self, dataset_arn: &str) -> Option<DatasetType> {
        let store = self.store();
        let guard = store.lock();
        guard
            .datasets
            .get(dataset_arn)
            .and_then(|dataset| dataset.dataset_type)
    }

    /// How many records the registered ARN holds in its `kind` collection.
    fn stored_records(&self, dataset_arn: &str, kind: MetadataKind) -> usize {
        let store = self.store();
        let guard = store.lock();
        guard
            .datasets
            .get(dataset_arn)
            .map_or(0, |dataset| dataset.records(kind).len())
    }

    /// How many records the tracker's action-interaction stream holds.
    fn stored_interactions(&self, tracking_id: &str) -> usize {
        let store = self.store();
        let guard = store.lock();
        guard
            .event_trackers
            .get(tracking_id)
            .map_or(0, |tracker| tracker.action_interactions.len())
    }
}

/// One metadata put, as a row addresses it: the route, the records member and the member a
/// record of it carries its own id in (`smithy_query(query="shape", shape="Item,User,
/// Action")`).
struct Put {
    route: &'static str,
    kind: MetadataKind,
    collection: &'static str,
    id_member: &'static str,
}

const PUTS: [Put; 3] = [
    Put {
        route: "/items",
        kind: MetadataKind::Items,
        collection: "items",
        id_member: "itemId",
    },
    Put {
        route: "/users",
        kind: MetadataKind::Users,
        collection: "users",
        id_member: "userId",
    },
    Put {
        route: "/actions",
        kind: MetadataKind::Actions,
        collection: "actions",
        id_member: "actionId",
    },
];

impl Put {
    /// A minimal one-record body for this put, carrying the `properties` map every metadata
    /// record must carry, so the call reaches the question about its TARGET.
    fn body(&self, dataset_arn: &str, id: &str) -> Value {
        json!({
            "datasetArn": dataset_arn,
            self.collection: [{ self.id_member: id, "properties": ORDINARY_PROPERTIES }],
        })
    }

    /// The type of dataset this put serves, upper-cased the way a dataset ARN's type segment
    /// renders it.
    fn own_segment(&self) -> String {
        self.kind.dataset_type().as_str().to_ascii_uppercase()
    }

    /// What this put answers for a `datasetArn` that names no dataset of the type it serves,
    /// written out here independently of the service's own helper: the actions put names the
    /// offending ARN and the type it ingests, while the items and users puts state the
    /// field-level refusal of the input member.
    fn type_mismatch_message(&self, dataset_arn: &str) -> String {
        match self.kind {
            MetadataKind::Actions => format!("{dataset_arn} is not a valid ACTIONS dataset."),
            MetadataKind::Items | MetadataKind::Users => INVALID_DATASET_ARN.to_string(),
        }
    }
}

/// One form of an ARN's resource field, and whether a value written that way is the ARN of a
/// dataset.
struct Shape {
    label: &'static str,
    /// The resource field, given the dataset group's name and the type segment.
    resource: fn(&str, &str) -> String,
    is_dataset: bool,
}

/// The forms, differing along what makes each one a dataset ARN or not: the resource type
/// token, the separator after it, and whether a group name and a single type segment stand
/// under it.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            label: "the resource the control plane mints, dataset/<group>/<TYPE>",
            resource: |group, segment| format!("dataset/{group}/{segment}"),
            is_dataset: true,
        },
        Shape {
            label: "a dataset resource written with the other separator AWS renders a \
                    resource with, dataset:<group>/<TYPE>",
            resource: |group, segment| format!("dataset:{group}/{segment}"),
            is_dataset: true,
        },
        Shape {
            label: "an event-tracker resource",
            resource: |group, segment| format!("event-tracker/{group}/{segment}"),
            is_dataset: false,
        },
        Shape {
            label: "a dataset-group resource",
            resource: |group, segment| format!("dataset-group/{group}/{segment}"),
            is_dataset: false,
        },
        Shape {
            label: "a solution resource",
            resource: |group, segment| format!("solution/{group}/{segment}"),
            is_dataset: false,
        },
        Shape {
            label: "a resource type that merely begins with the dataset token",
            resource: |group, segment| format!("datasets/{group}/{segment}"),
            is_dataset: false,
        },
        Shape {
            label: "a dataset resource naming no group",
            resource: |_group, segment| format!("dataset/{segment}"),
            is_dataset: false,
        },
        Shape {
            label: "a dataset resource whose group name is empty",
            resource: |_group, segment| format!("dataset//{segment}"),
            is_dataset: false,
        },
        Shape {
            label: "a dataset resource carrying a further segment under its type",
            resource: |group, segment| format!("dataset/{group}/{segment}/v2"),
            is_dataset: false,
        },
    ]
}

/// The ARN localities a row is written in: (partition, region, account), as `datasetArn`'s
/// pattern (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`) admits each.
const LOCALITIES: [(&str, &str, &str); 2] = [
    ("aws", "us-east-1", "123456789012"),
    ("aws-cn", "cn-north-1", "210987654321"),
];

/// A Personalize ARN of `resource` in one locality.
fn arn_of(locality: (&str, &str, &str), resource: &str) -> String {
    let (partition, region, account) = locality;
    format!("arn:{partition}:personalize:{region}:{account}:{resource}")
}

/// A Personalize dataset group ARN, whose resource is `dataset-group/<name>`.
fn group_arn(locality: (&str, &str, &str), name: &str) -> String {
    arn_of(locality, &format!("dataset-group/{name}"))
}

/// A minimal, otherwise valid one-record `PutActionInteractions` body.
fn put_action_interactions_body(tracking_id: &str) -> Value {
    json!({
        "trackingId": tracking_id,
        "actionInteractions": [{
            "actionId": "action-1",
            "sessionId": "session-1",
            "timestamp": 1_764_000_000.0,
            "eventType": "Taken",
        }],
    })
}

fn assert_served(case: &str, reply: &Reply) {
    assert_eq!(
        (reply.status, reply.body.as_str()),
        (200, ""),
        "case {case:?}: expected HTTP 200 with an empty body, got {} / {:?} {:?}",
        reply.status,
        reply.error_type,
        reply.body
    );
}

fn assert_input_fault(case: &str, reply: &Reply, expected_message: &str) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert_eq!(
        reply.error_type, "InvalidInputException",
        "case {case:?}: expected the error type \"InvalidInputException\", got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.message(),
        expected_message,
        "case {case:?}: expected the message {expected_message:?}, got {:?}",
        reply.message()
    );
}

/// RULE: a metadata put stores its batch only into an ARN that names a dataset of the type
/// its records are — a value whose resource field names another type, or names a dataset
/// without a group and a single type segment under it, names no dataset of any type, so the
/// put is refused `InvalidInputException` (400) with the operation's own wording and stores
/// nothing.
#[tokio::test]
async fn a_metadata_put_stores_only_into_an_arn_that_names_a_dataset_of_its_type() {
    for locality in LOCALITIES {
        for shape in shapes() {
            for put in &PUTS {
                // A fresh emulator per row, so the row's own call is all its store holds.
                let emulator = Emulator::new();
                let arn = arn_of(locality, &(shape.resource)("demo", &put.own_segment()));
                emulator.seed_dataset(&arn);
                let case = format!("{} with {} ({arn})", put.route, shape.label);

                let recorded = emulator.recorded_type(&arn);
                let expected_type = shape.is_dataset.then(|| put.kind.dataset_type());
                assert_eq!(
                    recorded, expected_type,
                    "case {case:?}: expected the registry to record {expected_type:?} as the \
                     dataset's type, got {recorded:?}"
                );

                let reply = emulator.post(put.route, &put.body(&arn, "record-1")).await;
                if shape.is_dataset {
                    assert_served(&case, &reply);
                    assert_eq!(
                        emulator.stored_records(&arn, put.kind),
                        1,
                        "case {case:?}: expected the one record it carried to be persisted, got {}",
                        emulator.stored_records(&arn, put.kind)
                    );
                } else {
                    assert_input_fault(&case, &reply, &put.type_mismatch_message(&arn));
                    assert_eq!(
                        emulator.stored_records(&arn, put.kind),
                        0,
                        "case {case:?}: a refused put must persist nothing, got {}",
                        emulator.stored_records(&arn, put.kind)
                    );
                }
            }
        }
    }
}

/// RULE, from the other side of the crate: the same reading decides whether a registered ARN
/// is the dataset standing behind a tracking id's dataset group, so the two halves answer one
/// registered entry the same way — an entry a metadata put will not serve stands behind no
/// event stream either, and one it serves does.
#[tokio::test]
async fn both_readings_of_a_registered_arn_agree_on_whether_it_is_a_dataset() {
    for locality in LOCALITIES {
        for shape in shapes() {
            let group = group_arn(locality, "demo");
            let tracking_id = "tracker-1";

            // The metadata half: an ARN of this shape naming the ACTIONS type, addressed by
            // its own ARN.
            let metadata_emulator = Emulator::new();
            let actions_arn = arn_of(locality, &(shape.resource)("demo", "ACTIONS"));
            metadata_emulator.seed_dataset(&actions_arn);
            let metadata_reply = metadata_emulator
                .post(
                    "/actions",
                    &json!({
                        "datasetArn": actions_arn,
                        "actions": [{ "actionId": "action-1", "properties": ORDINARY_PROPERTIES }],
                    }),
                )
                .await;

            // The event-stream half: an ARN of the same shape naming the ACTION_INTERACTIONS
            // type, reached through the tracking id of the group it would belong to.
            let stream_emulator = Emulator::new();
            let interactions_arn = arn_of(locality, &(shape.resource)("demo", "ACTION_INTERACTIONS"));
            stream_emulator.seed_dataset(&interactions_arn);
            stream_emulator.seed_tracker(tracking_id, &group);
            let stream_reply = stream_emulator
                .post(
                    "/action-interactions",
                    &put_action_interactions_body(tracking_id),
                )
                .await;

            let case = format!("{} in {group}", shape.label);
            let metadata_served = metadata_reply.status == 200;
            let stream_served = stream_reply.status == 200;
            assert_eq!(
                metadata_served, stream_served,
                "case {case:?}: the two readings of one registered ARN must agree on whether it \
                 is a dataset; the metadata put answered {} ({:?}) and the event stream {} ({:?})",
                metadata_reply.status,
                metadata_reply.message(),
                stream_reply.status,
                stream_reply.message()
            );
            assert_eq!(
                metadata_served, shape.is_dataset,
                "case {case:?}: expected the put to be served: {}, got {} ({:?})",
                shape.is_dataset, metadata_reply.status, metadata_reply.message()
            );

            if shape.is_dataset {
                assert_served(&case, &stream_reply);
                assert_eq!(
                    stream_emulator.stored_interactions(tracking_id),
                    1,
                    "case {case:?}: expected the one record it carried to be persisted, got {}",
                    stream_emulator.stored_interactions(tracking_id)
                );
            } else {
                assert_input_fault(&case, &stream_reply, ACTION_INTERACTIONS_NOT_SUPPORTED);
                assert_eq!(
                    stream_emulator.stored_interactions(tracking_id),
                    0,
                    "case {case:?}: a refused call must persist nothing, got {}",
                    stream_emulator.stored_interactions(tracking_id)
                );
            }
        }
    }
}

/// The BOUND of the rule: a value whose resource DOES name a dataset still has to name a
/// PUBLISHED type, and a published type is read whatever case it is written in — so the type
/// segment is judged on its own once the resource type admits it.
#[tokio::test]
async fn a_dataset_resource_still_names_a_published_type_in_either_case() {
    let locality = LOCALITIES[0];
    // Every published type, from the service's own catalog of them (whose doc cites the
    // control plane's documented `datasetType` list), in the upper case a dataset ARN renders
    // it and the lower case the control plane documents as the same value; then segments
    // naming no published type at all — a near miss and a name.
    let mut rows: Vec<(String, Option<DatasetType>)> = Vec::new();
    for published in DatasetType::ALL {
        rows.push((
            published.as_str().to_ascii_uppercase(),
            Some(published),
        ));
        rows.push((
            published.as_str().to_ascii_lowercase(),
            Some(published),
        ));
    }
    for unpublished in ["ACTIONINTERACTIONS", "ITEM", "my-dataset"] {
        rows.push((unpublished.to_string(), None));
    }

    for (segment, expected) in rows {
        let emulator = Emulator::new();
        let arn = arn_of(locality, &format!("dataset/demo/{segment}"));
        emulator.seed_dataset(&arn);
        let recorded = emulator.recorded_type(&arn);
        assert_eq!(
            recorded, expected,
            "case {arn:?}: expected the registry to record {expected:?} as the dataset's type, \
             got {recorded:?}"
        );
    }
}
