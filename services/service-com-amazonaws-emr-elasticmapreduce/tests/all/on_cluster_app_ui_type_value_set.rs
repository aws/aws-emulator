// SPDX-License-Identifier: CC0-1.0

//! The value set of the on-cluster application UI a presigned URL is asked for, end to end
//! over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends.
//!
//! THE RULE: `GetOnClusterAppUIPresignedURL` serves the interfaces of the
//! `OnClusterAppUIType` value set and REFUSES every value outside it — HTTP 400,
//! `ValidationException`, with the member named as the model spells it and the rejected
//! value quoted back from the request (`OnClusterAppUIType '<value>' is not valid.`) and
//! nothing else in the sentence: no member path, no admissible-value list and no SDK
//! trailer. The refusal is a verdict on the MEMBER, so it does not depend on the rest of
//! the request, and it leaves the operation serving: a listed value asked for afterwards
//! is answered as before.
//!
//! The rows span what the rule generalises over: the forms a value outside the set takes
//! (a listed value with a suffix, a listed value in another casing, another spelling
//! convention, a value of the SIBLING persistent-UI type enum, a value of another shape
//! entirely and nothing at all), each asked with and without the operation's other
//! members; and the admitted half is every value the model does declare.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{assert_refused, at, await_cluster_state, kept_alive_request, Emr};
use crate::refusal_messages::message;

/// The operation under test.
const OPERATION: &str = "GetOnClusterAppUIPresignedURL";

/// Every value `com.amazonaws.emr#OnClusterAppUIType` declares
/// (`smithy_query(query="shape", shape="OnClusterAppUIType")`): `SparkHistoryServer |
/// YarnTimelineService | TezUI | ApplicationMaster | JobHistoryServer | ResourceManager`.
const LISTED: [&str; 6] = [
    "SparkHistoryServer",
    "YarnTimelineService",
    "TezUI",
    "ApplicationMaster",
    "JobHistoryServer",
    "ResourceManager",
];

/// Values outside that set, spanning the forms a caller sends: a listed value with a
/// suffix, a listed value in another casing, another spelling convention, a value of the
/// sibling `PersistentAppUIType` enum (`SHS | TEZ | YTS`), a value of another shape
/// altogether, and nothing at all.
const OUTSIDE: [&str; 6] = [
    "ResourceManagerUI",
    "resourcemanager",
    "SPARK_HISTORY_SERVER",
    "SHS",
    "an-interface-of-my-own",
    "",
];

/// The SDK-side trailer a refusal's message never carries: the status code, error code and
/// request id belong to the response, not inside the sentence.
const SDK_TRAILER: &str = "(Service:";

/// A kept-alive cluster that runs the applications serving every interface in the set, so
/// no row below is refused for the cluster or answered "not ready" for its applications.
async fn serving_cluster(emr: &Emr) -> String {
    let mut request = kept_alive_request("app-ui-value-set");
    request["ReleaseLabel"] = json!("emr-7.10.0");
    request["Applications"] = json!([{ "Name": "Hadoop" }, { "Name": "Spark" }, { "Name": "Tez" }]);
    let cluster_id = emr.run_job_flow(request).await;
    await_cluster_state(emr, &cluster_id, "app-ui-value-set", "WAITING").await;
    cluster_id
}

/// The other members of this operation's input, as a row varies them: a request that names
/// only the cluster and the interface, one that also names an application, and each form of
/// dry run.
fn beside_the_type() -> [(&'static str, Value); 4] {
    [
        ("nothing else", json!({})),
        (
            "an application too",
            json!({ "ApplicationId": "application_1700000000000_0001" }),
        ),
        ("a dry run", json!({ "DryRun": true })),
        ("no dry run", json!({ "DryRun": false })),
    ]
}

/// One request: the cluster, the UI type, and whatever else the row names.
fn request(cluster_id: &str, ui_type: &str, extra: &Value) -> Value {
    let mut body = json!({ "ClusterId": cluster_id, "OnClusterAppUIType": ui_type });
    if let Some(members) = extra.as_object() {
        for (name, value) in members {
            body[name] = value.clone();
        }
    }
    body
}

/// THE RULE's refusing half, over the whole table: a value outside the value set is refused
/// HTTP 400 `ValidationException` with the member named and the value quoted, whatever else
/// the request carries.
#[tokio::test]
async fn a_ui_type_outside_the_value_set_is_refused_naming_the_member_and_the_value() {
    let emr = Emr::new();
    let cluster_id = serving_cluster(&emr).await;

    for ui_type in OUTSIDE {
        for (label, extra) in beside_the_type() {
            let case = format!("{OPERATION} with OnClusterAppUIType {ui_type:?} and {label}");
            let (status, payload) = emr
                .call(OPERATION, request(&cluster_id, ui_type, &extra))
                .await;
            assert_refused(&case, status, &payload, "ValidationException");
            let said = message(&case, &payload);
            assert_eq!(
                said,
                format!("OnClusterAppUIType '{ui_type}' is not valid."),
                "case {case:?}: the refusal names the member and quotes the value sent, got \
                 {payload}"
            );
            assert!(
                !said.contains(SDK_TRAILER),
                "case {case:?}: a refusal's message carries no SDK trailer, got {said:?}"
            );
        }
    }
}

/// THE RULE's admitted half: every value the model DOES declare is served rather than
/// refused — asked for after the refusals above, so the operation is shown still serving.
#[tokio::test]
async fn every_listed_ui_type_is_served_after_an_unlisted_one_was_refused() {
    let emr = Emr::new();
    let cluster_id = serving_cluster(&emr).await;

    let (status, payload) = emr
        .call(
            OPERATION,
            request(&cluster_id, OUTSIDE[0], &json!({})),
        )
        .await;
    assert_refused("the unlisted value first", status, &payload, "ValidationException");

    for ui_type in LISTED {
        let case = format!("{OPERATION} with OnClusterAppUIType {ui_type:?}");
        let out = emr.ok(OPERATION, request(&cluster_id, ui_type, &json!({}))).await;
        assert_eq!(
            at(&out, &["PresignedURLReady"]).as_bool(),
            Some(true),
            "case {case:?}: a cluster running the application that serves this interface is \
             ready to open it, got {out}"
        );
        let url = at(&out, &["PresignedURL"])
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a ready interface is answered a URL, got {out}"))
            .to_string();
        let host = url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or_default();
        assert!(
            !host.is_empty(),
            "case {case:?}: the URL is an https address with a host, got {url}"
        );
    }
}
