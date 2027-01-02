// SPDX-License-Identifier: CC0-1.0

//! What a put answers while the DATASET it writes into is marked in use, over the wire.
//!
//! RULE: a put that writes into a registered dataset is refused with the modelled
//! `ResourceInUseException` (409), carrying the one sentence that names that dataset's ARN
//! ([`super::dataset_in_use_message`]), while the dataset is marked in use
//! ([`super::Dataset::in_use`]) — however the request addressed that dataset: by its own
//! ARN for the three metadata puts, and through the tracking id of the stream belonging to
//! it for `PutActionInteractions`, whose action-interaction stream is an Action
//! interactions dataset's ([`super::EventTracker::action_interactions_dataset`]). A refused
//! put persists nothing, and the identical call is served once the flag clears, so it is
//! the dataset's state at the call that decides.
//!
//! The bound of the rule is the dataset a put does NOT write into: a busy dataset of
//! another type in the same dataset group refuses nothing, and `PutEvents` — the one
//! operation of this service whose model declares no `ResourceInUseException` at all
//! (`smithy_query(query="digest")`: only `PutActionInteractions`, `PutItems`, `PutUsers`
//! and `PutActions` declare it) — is served whatever the interaction dataset behind its
//! tracker is marked.
//!
//! The suite drives the puts through the production router, so what it asserts is what a
//! client sees — the status, the `x-amzn-errortype` and the whole `message` — and reads
//! back through the shared engine's store what each call did or did not persist (every
//! operation of this service answers an empty body). The expected sentence is written out
//! here independently of the service's own helper, so a reworded copy fails this suite.
//!
//! The rows are a table. They differ along what the rule generalises over: the put (and so
//! the route, the records member and the way the request reaches the dataset), the casing
//! of the dataset ARN's type segment, and the ARN's partition, region, account and
//! dataset-group name.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::{
    service_state, ComAmazonawsPersonalizeeventsAmazonpersonalizeeventsState, DatasetType,
    MetadataKind,
};

/// The region the request's SigV4 credential scope names; nothing in this service is
/// regional, so the scope only routes the request.
const REGION: &str = "us-east-1";

/// The tracking id every row seeds, which for an Action interactions dataset is what the
/// control plane mints with the dataset itself.
const TRACKING_ID: &str = "tracker-1";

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

    /// Register a dataset, as `CreateDataset` does. The type comes from the ARN, which is
    /// where the control plane records it.
    fn seed_dataset(&self, dataset_arn: &str) {
        self.store()
            .lock()
            .register_dataset(dataset_arn)
            .expect("the store accepts the dataset");
    }

    /// Register an event tracker against its dataset group, as `CreateEventTracker` does —
    /// or, for an Action interactions dataset's tracking id, as `CreateDataset` does.
    fn seed_tracker(&self, dataset_group_arn: &str) {
        self.store()
            .lock()
            .register_event_tracker(TRACKING_ID, Some(dataset_group_arn.to_string()))
            .expect("the store accepts the tracker");
    }

    /// Mark a registered dataset busy, the way an import job holding it would — or free it
    /// again, the way that job finishing does.
    fn mark_dataset_in_use(&self, dataset_arn: &str, in_use: bool) {
        self.store()
            .lock()
            .dataset_mut(dataset_arn)
            .expect("the dataset is registered")
            .in_use = in_use;
    }

    /// How many records the put's target holds: the dataset's own collection for a metadata
    /// put, and the tracker's action-interaction stream for the stream put.
    fn stored(&self, put: &Put, dataset_arn: &str) -> usize {
        let store = self.store();
        let guard = store.lock();
        match put.target {
            Target::Collection(kind) => guard
                .datasets
                .get(dataset_arn)
                .map_or(0, |dataset| dataset.records(kind).len()),
            Target::ActionInteractionStream => guard
                .event_trackers
                .get(TRACKING_ID)
                .map_or(0, |tracker| tracker.action_interactions.len()),
        }
    }
}

/// Where in the dataset a put writes, which is also how the request reaches that dataset.
#[derive(Debug, Clone, Copy)]
enum Target {
    /// One of the dataset's metadata collections, the dataset named by its own ARN.
    Collection(MetadataKind),
    /// The dataset's action-interaction stream, reached through the tracking id minted
    /// with that dataset.
    ActionInteractionStream,
}

/// One put of this service that writes into a dataset and models the in-use error.
struct Put {
    route: &'static str,
    target: Target,
    /// The type of dataset this put writes into.
    dataset_type: DatasetType,
}

/// Every put that writes into a dataset and declares `ResourceInUseException`
/// (`smithy_query(query="digest")`); `PutEvents` declares none, which the bound below
/// covers.
const PUTS: [Put; 4] = [
    Put {
        route: "/items",
        target: Target::Collection(MetadataKind::Items),
        dataset_type: DatasetType::Items,
    },
    Put {
        route: "/users",
        target: Target::Collection(MetadataKind::Users),
        dataset_type: DatasetType::Users,
    },
    Put {
        route: "/actions",
        target: Target::Collection(MetadataKind::Actions),
        dataset_type: DatasetType::Actions,
    },
    Put {
        route: "/action-interactions",
        target: Target::ActionInteractionStream,
        dataset_type: DatasetType::ActionInteractions,
    },
];

impl Put {
    /// A minimal, otherwise valid one-record body for this put.
    fn body(&self, dataset_arn: &str) -> Value {
        match self.target {
            Target::Collection(MetadataKind::Items) => json!({
                "datasetArn": dataset_arn,
                "items": [{ "itemId": "item-1", "properties": r#"{"genre":"drama"}"# }],
            }),
            Target::Collection(MetadataKind::Users) => json!({
                "datasetArn": dataset_arn,
                "users": [{ "userId": "user-1", "properties": r#"{"gender":"female"}"# }],
            }),
            Target::Collection(MetadataKind::Actions) => json!({
                "datasetArn": dataset_arn,
                "actions": [{ "actionId": "action-1", "properties": r#"{"value":"12"}"# }],
            }),
            Target::ActionInteractionStream => json!({
                "trackingId": TRACKING_ID,
                "actionInteractions": [{
                    "actionId": "action-1",
                    "sessionId": "session-1",
                    "timestamp": 1_764_000_000.0,
                    "eventType": "Taken",
                }],
            }),
        }
    }
}

/// A Personalize dataset group ARN, whose resource is `dataset-group/<name>`.
fn group_arn(partition: &str, region: &str, account: &str, name: &str) -> String {
    format!("arn:{partition}:personalize:{region}:{account}:dataset-group/{name}")
}

/// A Personalize dataset ARN of the group `group`, whose resource is
/// `dataset/<dataset group name>/<DATASET_TYPE>`.
fn dataset_arn(partition: &str, region: &str, account: &str, group: &str, segment: &str) -> String {
    format!("arn:{partition}:personalize:{region}:{account}:dataset/{group}/{segment}")
}

fn assert_refused(case: &str, reply: &Reply, status: u16, error_type: &str, message: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} / {:?} {:?}",
        reply.status, reply.error_type, reply.body
    );
    assert_eq!(
        reply.error_type, error_type,
        "case {case:?}: expected the error type {error_type:?}, got {:?}",
        reply.error_type
    );
    assert_eq!(
        reply.message(),
        message,
        "case {case:?}: expected the message {message:?}, got {:?}",
        reply.message()
    );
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

/// RULE: every put that writes into a dataset is refused with `ResourceInUseException`
/// (409) and the sentence naming that dataset's ARN while the dataset is marked in use,
/// persists nothing, and serves the identical call once the flag clears — whether the
/// request named the dataset or reached it through the tracking id of its stream.
#[tokio::test]
async fn a_busy_dataset_refuses_every_put_that_writes_into_it() {
    // (partition, region, account), as the model's `datasetArn` pattern
    // (`^arn:([a-z\d-]+):personalize:.*:.*:.+$`) admits each.
    let shapes: [(&str, &str, &str); 3] = [
        ("aws", "us-east-1", "123456789012"),
        ("aws-cn", "cn-north-1", "210987654321"),
        ("aws-us-gov", "us-gov-west-1", ""),
    ];

    for (index, (partition, region, account)) in shapes.into_iter().enumerate() {
        for put in &PUTS {
            // The type segment as a dataset ARN renders it, and in the lower case the
            // control plane documents as an equivalent spelling of the same type.
            for segment in [
                put.dataset_type.as_str().to_ascii_uppercase(),
                put.dataset_type.as_str().to_ascii_lowercase(),
            ] {
                // A fresh emulator per row, so the row's own calls are all its store holds.
                let emulator = Emulator::new();
                let name = format!("group-{index}");
                let group = group_arn(partition, region, account, &name);
                let arn = dataset_arn(partition, region, account, &name, &segment);
                emulator.seed_dataset(&arn);
                emulator.seed_tracker(&group);
                let body = put.body(&arn);

                // Written out here rather than read from the service, so a reworded copy
                // fails: the ARN the control plane minted for the dataset, and nothing else.
                let expected = format!("The dataset with the ARN {arn} is in use.");
                let case = format!("{} into the in-use dataset {arn:?}", put.route);

                emulator.mark_dataset_in_use(&arn, true);
                let refused = emulator.post(put.route, &body).await;
                assert_refused(&case, &refused, 409, "ResourceInUseException", &expected);
                assert_eq!(
                    emulator.stored(put, &arn),
                    0,
                    "case {case:?}: a refused put must persist nothing, got {}",
                    emulator.stored(put, &arn)
                );

                // The same call once the dataset is free again: the flag is what decided.
                emulator.mark_dataset_in_use(&arn, false);
                let served = emulator.post(put.route, &body).await;
                let case = format!("{} into the same dataset once it is free", put.route);
                assert_served(&case, &served);
                assert_eq!(
                    emulator.stored(put, &arn),
                    1,
                    "case {case:?}: expected the one record it carried to be persisted, got {}",
                    emulator.stored(put, &arn)
                );
            }
        }
    }
}

/// The BOUND of the rule: a put is refused for the busy state of the dataset IT writes
/// into and of no other — a busy dataset of another type in the same dataset group refuses
/// nothing — and `PutEvents`, whose model declares no `ResourceInUseException`, is served
/// whatever the interaction dataset behind its tracker is marked.
#[tokio::test]
async fn a_dataset_a_put_does_not_write_into_refuses_nothing() {
    let emulator = Emulator::new();
    let group = group_arn("aws", REGION, "123456789012", "demo");
    let of_group =
        |segment: &str| dataset_arn("aws", REGION, "123456789012", "demo", segment);
    emulator.seed_tracker(&group);

    // The whole group, every published type of dataset registered and every one of them
    // busy EXCEPT the Action interactions dataset the stream belongs to.
    for dataset_type in DatasetType::ALL {
        let arn = of_group(&dataset_type.as_str().to_ascii_uppercase());
        emulator.seed_dataset(&arn);
        emulator.mark_dataset_in_use(&arn, dataset_type != DatasetType::ActionInteractions);
    }

    let interactions = &PUTS[3];
    let case = "/action-interactions while every OTHER dataset of its group is busy";
    let reply = emulator
        .post(
            interactions.route,
            &interactions.body(&of_group("ACTION_INTERACTIONS")),
        )
        .await;
    assert_served(case, &reply);
    assert_eq!(
        emulator.stored(interactions, &of_group("ACTION_INTERACTIONS")),
        1,
        "case {case:?}: expected the one record it carried to be persisted, got {}",
        emulator.stored(interactions, &of_group("ACTION_INTERACTIONS"))
    );

    // `PutEvents` writes into the Item interactions dataset of the same group, which is
    // busy here: its model declares no in-use error, so the put is served.
    let case = "/events while the Interactions dataset of its group is busy";
    let reply = emulator
        .post(
            "/events",
            &json!({
                "trackingId": TRACKING_ID,
                "sessionId": "session-1",
                "eventList": [{ "eventType": "click", "sentAt": 1_764_000_000.0 }],
            }),
        )
        .await;
    assert_served(case, &reply);

    // And the busy datasets are still refused for the puts that DO write into them, so the
    // bound takes nothing away from the rule.
    for put in &PUTS[..3] {
        let arn = of_group(&put.dataset_type.as_str().to_ascii_uppercase());
        let case = format!("{} into its own busy dataset", put.route);
        let reply = emulator.post(put.route, &put.body(&arn)).await;
        assert_refused(
            &case,
            &reply,
            409,
            "ResourceInUseException",
            &format!("The dataset with the ARN {arn} is in use."),
        );
    }
}
