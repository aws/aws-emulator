// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the value MEMBER a posted `FeatureValue` has to state its
//! value in, held in BOTH directions against the `CollectionType` the feature group
//! declared that feature with.
//!
//! "The value in string format associated with a feature. Used when your `CollectionType`
//! is `None`" (`FeatureValue$ValueAsString`) against "The list of values in string format
//! associated with a feature. Used when your `CollectionType` is a `List`, `Set`, or
//! `Vector`" (`FeatureValue$ValueAsStringList`): the group's declared `CollectionType` for
//! a feature picks exactly ONE of the two members, so a value stated in the other member —
//! beside the right one, instead of it, or in neither — is refused, whichever of the two the
//! feature holds its value in.
//!
//! The table below spans that class: each `CollectionType` the model names, each
//! `FeatureType` a collection can hold, and each wrong way to state the value (the other
//! member alone, the other member BESIDE the right one, or neither), through every write of
//! this data plane — `PutRecord`,
//! `BatchWriteRecord` and the partial `UpdateRecord`. The accepted control alongside it
//! reads the collection features back, so the refusals are keyed to the member and not to
//! the feature.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::feature_store_groups::{
    FeatureDefinitionRecord, FeatureGroupDirectory, FeatureGroupRecord,
};
use smithy_server_runtime::{http, MultiServiceRouter};

use service_com_amazonaws_sagemakerfeaturestoreruntime_amazonsagemakerfeaturestoreruntime::EmulatedService;

/// The feature group every case writes to, with the two feature names its definition fixes.
const GROUP: &str = "orders";
const IDENTIFIER_FEATURE: &str = "sku";
const EVENT_TIME_FEATURE: &str = "placed";

/// The event time every record below states, well in the future so no stored record expires
/// while a case reads it back.
const EVENT_TIME: &str = "2035-01-01T00:00:00Z";

/// A booted emulator holding this service, with [`GROUP`] created.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<FeatureGroupDirectory>()
            .lock()
            .register(FeatureGroupRecord {
                name: GROUP.to_owned(),
                arn: format!("arn:aws:sagemaker:us-east-1:123456789012:feature-group/{GROUP}"),
                record_identifier_feature_name: IDENTIFIER_FEATURE.to_owned(),
                event_time_feature_name: EVENT_TIME_FEATURE.to_owned(),
                feature_definitions: vec![
                    scalar(IDENTIFIER_FEATURE, "String"),
                    scalar(EVENT_TIME_FEATURE, "String"),
                    // One scalar feature of each `FeatureType` the model declares…
                    scalar("units", "Integral"),
                    scalar("ratio", "Fractional"),
                    scalar("label", "String"),
                    // …and one feature of each `CollectionType` it declares, each holding a
                    // different `FeatureType`.
                    collection("tags", "String", "List"),
                    collection("counts", "Integral", "Set"),
                    collection("embedding", "Fractional", "Vector"),
                ],
                online_store_enabled: true,
                offline_store: None,
                default_ttl_seconds: None,
                creation_failed: false,
            });
        Self { router }
    }

    async fn send(&self, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY/20240101/us-east-1/sagemaker/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "featurestore-runtime.sagemaker.us-east-1.amazonaws.com")
            .header("content-type", "application/json")
            .body(
                body.map(|value| bytes::Bytes::from(value.to_string()))
                    .unwrap_or_default(),
            )
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = serde_json::from_slice::<Value>(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    async fn put_record(&self, record: &Value) -> (u16, Value) {
        self.send(
            "PUT",
            &format!("/FeatureGroup/{GROUP}"),
            Some(json!({ "Record": record })),
        )
        .await
    }

    async fn batch_write_record(&self, record: &Value) -> (u16, Value) {
        self.send(
            "POST",
            "/BatchWriteRecord",
            Some(json!({ "Entries": [entry(record)] })),
        )
        .await
    }

    async fn update_record(&self, identifier: &str, features: &Value) -> (u16, Value) {
        self.send(
            "POST",
            &format!("/FeatureGroup/{GROUP}/Record"),
            Some(json!({
                "RecordIdentifierValueAsString": identifier,
                "Features": features
            })),
        )
        .await
    }

    /// The `FeatureValue`s `GetRecord` serves for `identifier`, empty for a record the
    /// store does not hold.
    async fn served_record(&self, identifier: &str) -> Vec<Value> {
        let (status, body) = self
            .send(
                "GET",
                &format!("/FeatureGroup/{GROUP}?RecordIdentifierValueAsString={identifier}"),
                None,
            )
            .await;
        if status != 200 {
            return Vec::new();
        }
        body.get("Record")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The `FeatureValue` the served record holds for `name`, or `Value::Null`.
    async fn served_feature(&self, identifier: &str, name: &str) -> Value {
        self.served_record(identifier)
            .await
            .into_iter()
            .find(|held| held["FeatureName"] == json!(name))
            .unwrap_or(Value::Null)
    }
}

/// One `FeatureDefinition` of the group's schema holding ONE value of `feature_type`.
fn scalar(name: &str, feature_type: &str) -> FeatureDefinitionRecord {
    FeatureDefinitionRecord {
        feature_name: name.to_owned(),
        feature_type: feature_type.to_owned(),
        collection_type: None,
    }
}

/// One `FeatureDefinition` holding a COLLECTION of `feature_type` values — the `List`,
/// `Set` and `Vector` the model's `CollectionType` names.
fn collection(name: &str, feature_type: &str, collection_type: &str) -> FeatureDefinitionRecord {
    FeatureDefinitionRecord {
        feature_name: name.to_owned(),
        feature_type: feature_type.to_owned(),
        collection_type: Some(collection_type.to_owned()),
    }
}

/// One `FeatureValue` whose value is in `ValueAsString`.
fn feature(name: &str, value: &str) -> Value {
    json!({ "FeatureName": name, "ValueAsString": value })
}

/// One `FeatureValue` whose value is in `ValueAsStringList`.
fn list_feature(name: &str, values: &[&str]) -> Value {
    json!({ "FeatureName": name, "ValueAsStringList": values })
}

/// One `FeatureValue` carrying neither value member.
fn feature_without_value(name: &str) -> Value {
    json!({ "FeatureName": name })
}

/// One `FeatureValue` stating its value in BOTH value members at once — the two are
/// independent optional members of the shape, so a request can carry them together.
fn both_members(name: &str, value: &str, values: &[&str]) -> Value {
    json!({ "FeatureName": name, "ValueAsString": value, "ValueAsStringList": values })
}

/// One `BatchWriteRecordEntry` writing `record` to [`GROUP`].
fn entry(record: &Value) -> Value {
    json!({ "FeatureGroupName": GROUP, "Record": record })
}

/// A record of [`GROUP`] carrying the two features its definition fixes and `extra`.
fn record_with(identifier: &str, extra: Value) -> Value {
    json!([
        feature(IDENTIFIER_FEATURE, identifier),
        feature(EVENT_TIME_FEATURE, EVENT_TIME),
        extra
    ])
}

/// The wire error code of an error response: restJson1 carries it as the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The message an error response carries.
fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The `(ErrorCode, ErrorMessage)` rows a `BatchWriteRecord` response reports.
fn reported_errors(body: &Value) -> Vec<(String, String)> {
    body.get("Errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .map(|error| {
                    (
                        error["ErrorCode"].as_str().unwrap_or_default().to_owned(),
                        error["ErrorMessage"].as_str().unwrap_or_default().to_owned(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The statement a value stated anywhere but in the member a feature holds its value in
/// earns, naming that member and that feature.
fn member_required(member: &str, feature_name: &str) -> String {
    format!("Validation Error: {member} required for feature [{feature_name}].")
}

/// One row of the member table: the case, the defective `FeatureValue`, and the statement
/// every write has to answer it with.
type MemberCase<'a> = (&'a str, Value, String);

/// Every way a `FeatureValue` can state its value outside the member its feature holds it
/// in, in both directions of the rule.
fn wrong_member_rows() -> Vec<MemberCase<'static>> {
    vec![
        // A feature the group declares WITH a `CollectionType` holds its values in
        // `ValueAsStringList` — for each of the three the model names, and whatever
        // `FeatureType` the collection holds.
        (
            "a List collection feature given one string",
            feature("tags", "solo"),
            member_required("ValueAsStringList", "tags"),
        ),
        (
            "a Set collection feature given one string",
            feature("counts", "1"),
            member_required("ValueAsStringList", "counts"),
        ),
        (
            "a Vector collection feature given one string",
            feature("embedding", "0.5"),
            member_required("ValueAsStringList", "embedding"),
        ),
        (
            "a List collection feature given the empty string",
            feature("tags", ""),
            member_required("ValueAsStringList", "tags"),
        ),
        (
            "a List collection feature given neither value member",
            feature_without_value("tags"),
            member_required("ValueAsStringList", "tags"),
        ),
        (
            "a Set collection feature given neither value member",
            feature_without_value("counts"),
            member_required("ValueAsStringList", "counts"),
        ),
        (
            "a Vector collection feature given neither value member",
            feature_without_value("embedding"),
            member_required("ValueAsStringList", "embedding"),
        ),
        // …and the converse: a feature the group declares with no `CollectionType` holds
        // its one value in `ValueAsString`.
        (
            "an Integral scalar feature given a list",
            list_feature("units", &["3"]),
            member_required("ValueAsString", "units"),
        ),
        (
            "a String scalar feature given a list of three",
            list_feature("label", &["gold", "beta", "eu"]),
            member_required("ValueAsString", "label"),
        ),
        (
            "a Fractional scalar feature given an empty list",
            list_feature("ratio", &[]),
            member_required("ValueAsString", "ratio"),
        ),
        (
            "a String scalar feature given neither value member",
            feature_without_value("label"),
            member_required("ValueAsString", "label"),
        ),
        // …and the member a feature does NOT hold its value in stated BESIDE the one it
        // does: the two are independent optional members of `FeatureValue`, so a value in
        // the wrong member is stated whether it arrives instead of the right one or with
        // it. Every value below is one its feature's declared `FeatureType` can hold, so
        // the member rule is the one rule each row is refused by.
        (
            "a List collection feature given a string beside its list",
            both_members("tags", "solo", &["a", "b"]),
            member_required("ValueAsStringList", "tags"),
        ),
        (
            "a Set collection feature given a string beside its list",
            both_members("counts", "1", &["1", "2"]),
            member_required("ValueAsStringList", "counts"),
        ),
        (
            "a Vector collection feature given a string beside its list",
            both_members("embedding", "0.5", &["0.25", "-0.5"]),
            member_required("ValueAsStringList", "embedding"),
        ),
        (
            "a List collection feature given the empty string beside its list",
            both_members("tags", "", &["a"]),
            member_required("ValueAsStringList", "tags"),
        ),
        (
            "a List collection feature given a string beside an empty list",
            both_members("tags", "solo", &[]),
            member_required("ValueAsStringList", "tags"),
        ),
        (
            "an Integral scalar feature given a list beside its string",
            both_members("units", "3", &["3"]),
            member_required("ValueAsString", "units"),
        ),
        (
            "a String scalar feature given a list of three beside its string",
            both_members("label", "gold", &["gold", "beta", "eu"]),
            member_required("ValueAsString", "label"),
        ),
        (
            "a Fractional scalar feature given an empty list beside its string",
            both_members("ratio", "0.5", &[]),
            member_required("ValueAsString", "ratio"),
        ),
        // The two features the group's definition FIXES hold one value whatever the schema
        // says, so they are held by the same rule: the record's identity is one value and
        // its event time one timestamp.
        (
            "the record-identifier feature given a list beside its string",
            both_members(IDENTIFIER_FEATURE, "W1", &["W1"]),
            member_required("ValueAsString", IDENTIFIER_FEATURE),
        ),
        (
            "the event-time feature given a list beside its string",
            both_members(EVENT_TIME_FEATURE, EVENT_TIME, &[EVENT_TIME]),
            member_required("ValueAsString", EVENT_TIME_FEATURE),
        ),
    ]
}

#[tokio::test]
async fn a_value_outside_the_member_its_feature_holds_it_in_is_refused_by_every_whole_record_write()
{
    for (case, defective, expected_message) in wrong_member_rows() {
        let emulator = Emulator::new();
        let record = record_with("W1", defective);

        // `PutRecord` states ONE record, so the refusal is its modelled ValidationError.
        let (status, body) = emulator.put_record(&record).await;
        let code = error_code(&body);
        let text = error_message(&body);
        assert_eq!(
            (status, code.as_str(), text.as_str()),
            (400, "ValidationError", expected_message.as_str()),
            "case {case:?}: expected PutRecord to answer HTTP 400 ValidationError stating \
             the member the value belongs in, got {status} {code:?} with message {text:?}"
        );
        let served = emulator.served_record("W1").await;
        assert!(
            served.is_empty(),
            "case {case:?}: expected the refused PutRecord to store no record, got {served:?}"
        );

        // One ENTRY of the batched write earns the same statement, reported as that entry's
        // own failure.
        let emulator = Emulator::new();
        let (status, reply) = emulator.batch_write_record(&record).await;
        let errors = reported_errors(&reply);
        assert_eq!(
            (status, errors.as_slice()),
            (
                200,
                [("ValidationError".to_owned(), expected_message.clone())].as_slice()
            ),
            "case {case:?}: expected BatchWriteRecord to report the entry's own failure \
             stating the same rule, got {status} with body {reply:?}"
        );
        let served = emulator.served_record("W1").await;
        assert!(
            served.is_empty(),
            "case {case:?}: expected the refused entry to store no record, got {served:?}"
        );
    }
}

#[tokio::test]
async fn a_value_outside_the_member_its_feature_holds_it_in_is_refused_by_a_partial_update() {
    // The member a value belongs in is a property of the FEATURE, so the partial write of
    // this data plane refuses each of the same values, and leaves the record it would have
    // been merged into exactly as it was.
    for (case, defective, expected_message) in wrong_member_rows() {
        let emulator = Emulator::new();
        let (status, body) = emulator.put_record(&sound_record("U1")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the seeding PutRecord to be stored, got {status} with \
             body {body:?}"
        );
        let before = emulator.served_record("U1").await;

        let (status, body) = emulator.update_record("U1", &json!([defective])).await;
        let code = error_code(&body);
        let text = error_message(&body);
        assert_eq!(
            (status, code.as_str(), text.as_str()),
            (400, "ValidationError", expected_message.as_str()),
            "case {case:?}: expected UpdateRecord to answer HTTP 400 ValidationError \
             stating the same rule, got {status} {code:?} with message {text:?}"
        );
        let after = emulator.served_record("U1").await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused update to leave the record as it was \
             ({before:?}), got {after:?}"
        );
    }
}

/// A record stating every declared feature in the member its `CollectionType` names.
fn sound_record(identifier: &str) -> Value {
    json!([
        feature(IDENTIFIER_FEATURE, identifier),
        feature(EVENT_TIME_FEATURE, EVENT_TIME),
        feature("units", "3"),
        feature("ratio", "0.5"),
        feature("label", "gold"),
        list_feature("tags", &["new", "eu"]),
        list_feature("counts", &["1", "2"]),
        list_feature("embedding", &["0.25", "-0.5"])
    ])
}

#[tokio::test]
async fn a_value_in_the_member_its_feature_holds_it_in_is_accepted_and_served_back_in_it() {
    // The control for the rule above: every declared feature stated in the member its
    // declaration names is written, and served back in THAT member — so one declared column
    // is never served in two incompatible shapes depending on how it was written.
    //
    // (case, the collection feature, the values it is written with, the values one partial
    // update then states for it)
    let rows: Vec<(&str, &str, Vec<&str>, Vec<&str>)> = vec![
        ("a List of two", "tags", vec!["new", "eu"], vec!["beta"]),
        ("a List of one", "tags", vec!["solo"], vec!["solo", "eu"]),
        ("a List of none", "tags", vec![], vec!["first"]),
        (
            "a Set of two Integrals",
            "counts",
            vec!["1", "2"],
            vec!["7"],
        ),
        ("a Set of none", "counts", vec![], vec!["0", "-3"]),
        (
            "a Vector of two Fractionals",
            "embedding",
            vec!["0.25", "-0.5"],
            vec!["1.5"],
        ),
    ];

    for (case, feature_name, values, updated) in rows {
        let emulator = Emulator::new();
        let record = record_with("A1", list_feature(feature_name, &values));
        let (status, body) = emulator.put_record(&record).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({feature_name}): expected the write to be accepted, got \
             {status} with body {body:?}"
        );

        let served = emulator.served_feature("A1", feature_name).await;
        assert_eq!(
            served,
            json!({ "FeatureName": feature_name, "ValueAsStringList": values }),
            "case {case:?}: expected {feature_name} to be served in ValueAsStringList \
             holding every value it was written with, got {served:?}"
        );

        // The partial write states the same value for the same feature, and the record
        // holds it in the same member afterwards.
        let (status, body) = emulator
            .update_record("A1", &json!([list_feature(feature_name, &updated)]))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({feature_name}): expected the update to be applied, got \
             {status} with body {body:?}"
        );
        let served = emulator.served_feature("A1", feature_name).await;
        assert_eq!(
            served,
            json!({ "FeatureName": feature_name, "ValueAsStringList": updated }),
            "case {case:?}: expected the updated {feature_name} to be served in \
             ValueAsStringList, got {served:?}"
        );
    }

    // The scalar features of the same record are served in `ValueAsString`, the member
    // their declaration names.
    let emulator = Emulator::new();
    let (status, body) = emulator.put_record(&sound_record("A2")).await;
    assert_eq!(
        status, 200,
        "case \"every declared feature in its own member\": expected the write to be \
         accepted, got {status} with body {body:?}"
    );
    for (feature_name, value) in [("units", "3"), ("ratio", "0.5"), ("label", "gold")] {
        let served = emulator.served_feature("A2", feature_name).await;
        assert_eq!(
            served,
            json!({ "FeatureName": feature_name, "ValueAsString": value }),
            "case \"every declared feature in its own member\": expected {feature_name} to \
             be served in ValueAsString, got {served:?}"
        );
    }
}

#[tokio::test]
async fn the_member_rule_is_read_on_the_value_a_repeated_feature_name_settles_on() {
    // A `Record` has no `uniqueItems`, so a write may name one feature twice and the value
    // the record HOLDS for it is the last named: the member rule is read on that value, so
    // the same two statements in the other order are the accepted write.
    //
    // (case, the two values posted for the collection feature, the statement the write
    // earns — `None` for the order the record holds a list for)
    let rows: Vec<(&str, Vec<Value>, Option<String>)> = vec![
        (
            "a list superseded by a string",
            vec![
                list_feature("tags", &["listfirst"]),
                feature("tags", "scalarlast"),
            ],
            Some(member_required("ValueAsStringList", "tags")),
        ),
        (
            "a string superseded by a list",
            vec![
                feature("tags", "scalarfirst"),
                list_feature("tags", &["listlast"]),
            ],
            None,
        ),
        (
            "a list superseded by neither value member",
            vec![
                list_feature("tags", &["listfirst"]),
                feature_without_value("tags"),
            ],
            Some(member_required("ValueAsStringList", "tags")),
        ),
    ];

    for (case, posted, expected_message) in rows {
        let emulator = Emulator::new();
        let mut record = vec![
            feature(IDENTIFIER_FEATURE, "R1"),
            feature(EVENT_TIME_FEATURE, EVENT_TIME),
        ];
        record.extend(posted);
        let (status, body) = emulator.put_record(&Value::Array(record)).await;
        match expected_message {
            Some(expected_message) => {
                let code = error_code(&body);
                let text = error_message(&body);
                assert_eq!(
                    (status, code.as_str(), text.as_str()),
                    (400, "ValidationError", expected_message.as_str()),
                    "case {case:?}: expected HTTP 400 ValidationError stating the member \
                     the held value belongs in, got {status} {code:?} with message {text:?}"
                );
                let served = emulator.served_record("R1").await;
                assert!(
                    served.is_empty(),
                    "case {case:?}: expected the refused write to store no record, got \
                     {served:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the write to be accepted, got {status} with \
                     body {body:?}"
                );
                let served = emulator.served_feature("R1", "tags").await;
                assert_eq!(
                    served,
                    json!({ "FeatureName": "tags", "ValueAsStringList": ["listlast"] }),
                    "case {case:?}: expected tags to hold the last list named, got \
                     {served:?}"
                );
            }
        }
    }
}
