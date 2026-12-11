// SPDX-License-Identifier: CC0-1.0

//! HOW PCS states a refusal of a value outside a bound the MODEL declares, end to end over
//! the awsJson1_0 wire (`POST /` with `X-Amz-Target: AWSParallelComputingService.<Operation>`)
//! through the same router the emulator serves from, on the harness
//! [`crate::cluster_lifecycle`] builds.
//!
//! RULE under test: a clause about a value's SIZE or MAGNITUDE — a `@length` on a string, a
//! list or a map, and a `@range` on a number — names the member path and the requirement and
//! states NO value: `1 validation error detected: Value at '<member>' failed to satisfy
//! constraint: Member must have length greater than or equal to <min>`, with the member taken
//! from the request and the bound from the model. The requirement already states the bound
//! that was broken, and the refusals this service's own handlers word carry the same clause
//! with no value in it (`crate::refusal_wording`), so one half of the service cannot echo a
//! value back while the other withholds it.
//!
//! Every OTHER constraint class keeps the clause the framework states for it, value half
//! included — the last row below holds that side of the rule with a `@pattern`, whose
//! requirement is the expression a value had to match and which the service publishes
//! without the anchors a whole-value expression is wrapped in.
//!
//! The rows span what the rule generalises over: the KIND of shape the bound is on (a map, a
//! string, an integer), WHICH bound was broken (the floor and the ceiling of each), and the
//! operation and member the request carried it in — the bounds themselves are read off the
//! model
//! (`smithy_query(query="shape",shape="RequestTagMap,SBClientToken,ListComputeNodeGroupsRequest")`:
//! `RequestTagMap` is `@length(min: 1, max: 200)`, `SBClientToken` `@length(min: 8, max: 100)`
//! and `MaxResults` `@range(min: 1, max: 100)`).
//!
//! Each test builds its own engine, so the state one test writes is invisible to the others,
//! and nothing here waits on a clock: every row is refused before any record is written.

use serde_json::{json, Value};
use service_com_amazonaws_pcs_awsparallelcomputingservice::service::wire::CLIENT_ERROR_STATUS;

use crate::cluster_lifecycle::{call, create_cluster, create_compute_node_group, emulator};

/// The envelope every constraint refusal of this service is stated in, over one clause.
fn one_violation(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a member whose value broke a bound is refused with, stating no value.
fn valueless_clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The clause a member whose value broke a requirement of another class is refused with:
/// the value the request carried, quoted, as the framework states it.
fn quoting_clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// A tag map holding `entries` tags, each key distinct.
fn tags(entries: usize) -> Value {
    let mut map = serde_json::Map::new();
    for index in 0..entries {
        map.insert(format!("key-{index}"), json!("v"));
    }
    Value::Object(map)
}

/// A `clientToken` of `characters` characters, which is what its `@length` counts.
fn token_of(characters: usize) -> String {
    "t".repeat(characters)
}

#[tokio::test]
async fn a_size_or_magnitude_bound_is_stated_without_the_value_the_request_carried() {
    // (case, operation, request, the member the clause names, the requirement it states)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "a tag map under the floor its length declares",
            "CreateCluster",
            {
                let mut body = create_cluster("clause-cluster", "SMALL");
                body["tags"] = tags(0);
                body
            },
            "tags",
            "Member must have length greater than or equal to 1".to_string(),
        ),
        (
            "a tag map over the ceiling its length declares",
            "CreateCluster",
            {
                let mut body = create_cluster("clause-cluster", "SMALL");
                body["tags"] = tags(201);
                body
            },
            "tags",
            "Member must have length less than or equal to 200".to_string(),
        ),
        (
            "a client token under the floor its length declares",
            "CreateCluster",
            {
                let mut body = create_cluster("clause-cluster", "SMALL");
                body["clientToken"] = json!(token_of(7));
                body
            },
            "clientToken",
            "Member must have length greater than or equal to 8".to_string(),
        ),
        (
            "a client token over the ceiling its length declares",
            "CreateCluster",
            {
                let mut body = create_cluster("clause-cluster", "SMALL");
                body["clientToken"] = json!(token_of(101));
                body
            },
            "clientToken",
            "Member must have length less than or equal to 100".to_string(),
        ),
        (
            "a page size under the floor its range declares",
            "ListComputeNodeGroups",
            json!({"clusterIdentifier": "clause-cluster", "maxResults": 0}),
            "maxResults",
            "Member must have value greater than or equal to 1".to_string(),
        ),
        (
            "a page size over the ceiling its range declares",
            "ListComputeNodeGroups",
            json!({"clusterIdentifier": "clause-cluster", "maxResults": 101}),
            "maxResults",
            "Member must have value less than or equal to 100".to_string(),
        ),
        (
            "the same page-size floor on another listing",
            "ListQueues",
            json!({"clusterIdentifier": "clause-cluster", "maxResults": 0}),
            "maxResults",
            "Member must have value greater than or equal to 1".to_string(),
        ),
        (
            "a subnet list under the floor its length declares",
            "CreateCluster",
            {
                let mut body = create_cluster("clause-cluster", "SMALL");
                body["networking"] = json!({"subnetIds": []});
                body
            },
            "networking.subnetIds",
            "Member must have length greater than or equal to 1".to_string(),
        ),
    ];

    for (case, operation, request, member, requirement) in rows {
        let router = emulator();
        let (status, refused) = call(&router, operation, &request).await;
        assert_eq!(
            (status, refused["__type"].as_str()),
            (CLIENT_ERROR_STATUS, Some("ValidationException")),
            "case {case}: expected the modelled validation refusal, got {status} with \
             {refused}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(one_violation(&valueless_clause(member, &requirement)).as_str()),
            "case {case}: expected the clause to name the member and the requirement and no \
             value, got {refused}"
        );
    }
}

#[tokio::test]
async fn a_requirement_of_another_class_keeps_the_value_the_request_carried() {
    // The other side of the rule, on the one class a PCS request can break at the boundary
    // whose requirement is not a size or a magnitude: `InstanceProfileArn`'s `@pattern`. The
    // expression is quoted as the service publishes it — without the `^`/`$` pair a model
    // writes around a whole-value expression — and the value the request carried is quoted
    // back, because the requirement alone does not say which value missed it.
    let router = emulator();
    let submitted = "not-an-instance-profile-arn";
    let mut request = create_compute_node_group("clause-cluster", "clause-nodes");
    request["iamInstanceProfileArn"] = json!(submitted);

    let (status, refused) = call(&router, "CreateComputeNodeGroup", &request).await;
    assert_eq!(
        (status, refused["__type"].as_str()),
        (CLIENT_ERROR_STATUS, Some("ValidationException")),
        "expected the modelled validation refusal, got {status} with {refused}"
    );
    let message = refused["message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with(&one_violation(&quoting_clause(
            submitted,
            "iamInstanceProfileArn",
            "Member must satisfy regular expression pattern: "
        ))),
        "expected the clause to quote the value the request carried and the expression it \
         had to satisfy, got {message:?}"
    );
    assert!(
        !message.contains("^arn:"),
        "expected the published expression rather than the anchored one the model writes, \
         got {message:?}"
    );
}
