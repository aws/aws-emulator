// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a tag set over the per-resource USER-TAG QUOTA, end to end.
//!
//! Every call goes through the production path: the service is mounted in the real
//! `MultiServiceRouter` by the harness [`crate::virtual_cluster_job_run_loop::Emr`] and
//! driven with restJson1 HTTP requests, so routing, deserialization, constraint validation,
//! the handler and serialization all run exactly as they do for an AWS SDK client.
//!
//! The rule under test, a property of the SERVICE rather than of one operation: a request
//! whose RESULTANT tag set would hold more than the per-resource user-tag quota is refused
//! as a tag-quota overflow — HTTP 400 `ValidationException` carrying the one fixed sentence
//! AWS words a tag-set overflow with, which names the QUOTA and nothing else: not the member
//! the tags arrived at, not the resource, not the pairs the request carried, and not how far
//! over the quota the set would have gone. It is NOT the generic member-constraint clause
//! the tag map's own `@length` ceiling would otherwise earn, and one overflow reads the same
//! way whether the request carried it outright or a `TagResource` merge would have produced
//! it.
//!
//! The tables span what the rule generalises over: which operation carries the tag set (all
//! six whose input declares one), whether the overflow is in the request alone or in the
//! merge with what the resource already holds, and how far over the quota the resultant set
//! would go. Two boundaries are pinned beside it: a set AT the quota is accepted and reads
//! back, and a map the request carries for something other than the resource's tag set keeps
//! the generic collection clause its own ceiling earns.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_emrcontainers_awschicagowebservice::state;

use crate::managed_endpoint_listing::endpoint_body;
use crate::resource_tag_removal::{cluster_tags, encoded, tag_object, tagged_cluster};
use crate::virtual_cluster_job_run_loop::{
    runnable_body, spark_submit_driver, text, Answer, Emr,
};

/// The client error a value-class refusal of this service travels under (smithy_query:
/// digest).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The per-resource user-tag quota, as `TagMap`'s own `@length` maximum declares it
/// (smithy_query: shape `TagMap`, `@length` 0..50).
const TAG_QUOTA: usize = 50;

/// AWS's sentence for a resultant tag set over that quota, written out as the service must
/// emit it: fixed text apart from the quota it names.
const TAG_QUOTA_REFUSAL: &str = "The resultant tag set must not have more than 50 user tags.";

/// The clause a map the call carries for something OTHER than the resource's tag set still
/// earns from its own ceiling: `jobTemplateParameters` is `@length` 0..100 (smithy_query:
/// operation `StartJobRun`).
const PARAMETER_MAP_CLAUSE: &str = "1 validation error detected: Value at \
                                    'jobTemplateParameters' failed to satisfy constraint: \
                                    Member must have length less than or equal to 100";

/// A map of `count` entries, which is what a `@length` bound over a map counts.
fn entries(count: usize) -> Value {
    let pairs: serde_json::Map<String, Value> = (0..count)
        .map(|index| (format!("key-{index}"), json!(format!("value-{index}"))))
        .collect();
    Value::Object(pairs)
}

/// One operation's acceptable body, given the `clientToken` it should carry (ignored where
/// the operation takes none) and the tag map under test.
type TaggedBody = Box<dyn Fn(&str, Value) -> Value>;

/// One operation that carries the tag set of the resource it acts on.
struct Carrier {
    case: &'static str,
    path: String,
    /// That operation's own acceptable body, with `tags` set to the map handed over and a
    /// `clientToken` of the caller's choosing where the operation takes one.
    body: TaggedBody,
}

/// The six operations whose input declares a `tags` map (smithy_query: digest), built
/// against one host cluster and one resource ARN so each row is one call away.
fn carriers(cluster: &str, resource_arn: &str) -> Vec<Carrier> {
    vec![
        Carrier {
            case: "StartJobRun",
            path: format!("/virtualclusters/{cluster}/jobruns"),
            body: Box::new(|token, tags| {
                let mut body = runnable_body(token, spark_submit_driver());
                body["name"] = json!("quota.run");
                body["tags"] = tags;
                body
            }),
        },
        Carrier {
            case: "CreateVirtualCluster",
            path: "/virtualclusters".to_string(),
            body: Box::new(|token, tags| {
                json!({
                    "name": "quota.cluster",
                    "clientToken": token,
                    "containerProvider": {"id": format!("eks-{token}"), "type": "EKS"},
                    "tags": tags,
                })
            }),
        },
        Carrier {
            case: "CreateManagedEndpoint",
            path: format!("/virtualclusters/{cluster}/endpoints"),
            body: Box::new(|token, tags| {
                let mut body = endpoint_body(
                    "quota-endpoint",
                    token,
                    "JUPYTER_ENTERPRISE_GATEWAY",
                );
                body["tags"] = tags;
                body
            }),
        },
        Carrier {
            case: "CreateJobTemplate",
            path: "/jobtemplates".to_string(),
            body: Box::new(|token, tags| {
                json!({
                    "name": "quota.template",
                    "clientToken": token,
                    "jobTemplateData": {
                        "executionRoleArn": "arn:aws:iam::000000000000:role/EMRJobRole",
                        "releaseLabel": "emr-6.15.0-latest",
                        "jobDriver": {"sparkSubmitJobDriver": {
                            "entryPoint": "s3://bucket/a.py",
                        }},
                    },
                    "tags": tags,
                })
            }),
        },
        Carrier {
            case: "CreateSecurityConfiguration",
            path: "/securityconfigurations".to_string(),
            body: Box::new(|token, tags| {
                json!({
                    "name": "quota.configuration",
                    "clientToken": token,
                    "securityConfigurationData": {
                        "authorizationConfiguration": {
                            "lakeFormationConfiguration": {
                                "authorizedSessionTagValue": "Emr Session Tag",
                                "secureNamespaceInfo": {
                                    "clusterId": "eks-quota-secure",
                                    "namespace": "emr-secure",
                                },
                            },
                        },
                    },
                    "tags": tags,
                })
            }),
        },
        Carrier {
            case: "TagResource",
            path: format!("/tags/{}", encoded(resource_arn)),
            // The tagging route takes no `clientToken`: the tag set is the whole body.
            body: Box::new(|_token, tags| json!({"tags": tags})),
        },
    ]
}

/// RULE: a tag set over the quota is refused with the quota's own sentence, at every
/// operation that carries one and however far over the quota the set goes.
#[tokio::test]
async fn a_tag_set_over_the_quota_is_refused_with_the_quota_sentence() {
    let emr = Emr::new();
    let cluster = emr.cluster("quota-host", "tok-quota-host").await;
    let (_, arn) = tagged_cluster(&emr, "quota-target", &BTreeMap::new()).await;

    for carrier in carriers(&cluster, &arn) {
        // One past the quota, and well past it: the sentence reports that the resultant set
        // would be over the quota, which is the same fact either way.
        for over in [TAG_QUOTA + 1, TAG_QUOTA + 17] {
            let case = format!("{}, {over} tags", carrier.case);
            let token = format!("tok-quota-{}-{over}", carrier.case.to_lowercase());
            let answer: Answer = emr
                .send("POST", &carrier.path, Some((carrier.body)(&token, entries(over))))
                .await;
            answer.refused(&case, 400, VALIDATION_EXCEPTION);
            let message = text(&answer.body, "/message", &case);
            assert_eq!(
                message, TAG_QUOTA_REFUSAL,
                "case {case:?}: expected the tag-quota sentence {TAG_QUOTA_REFUSAL:?}, got \
                 {message:?}"
            );
            // The other half of "fixed text": the sentence states the quota alone, so it
            // names neither the member the tags arrived at, nor a pair the request carried,
            // nor the size the resultant set would have reached.
            for echoed in ["'tags'", "key-0", "failed to satisfy constraint", &over.to_string()] {
                assert!(
                    !message.contains(echoed),
                    "case {case:?}: expected a sentence carrying nothing of the request, but it \
                     carries {echoed:?}: {message:?}"
                );
            }
        }
    }
}

/// RULE at the published bound: a tag set AT the quota is inside it, so the call is accepted
/// and every pair reads back out of the stored record.
#[tokio::test]
async fn a_tag_set_at_the_quota_is_accepted_and_reads_back() {
    let emr = Emr::new();
    let cluster = emr.cluster("quota-bound-host", "tok-quota-bound-host").await;
    let (target, arn) = tagged_cluster(&emr, "quota-bound-target", &BTreeMap::new()).await;
    let full = entries(TAG_QUOTA);

    for carrier in carriers(&cluster, &arn) {
        let case = format!("{}, {TAG_QUOTA} tags", carrier.case);
        let token = format!("tok-bound-{}", carrier.case.to_lowercase());
        let answer = emr
            .send("POST", &carrier.path, Some((carrier.body)(&token, full.clone())))
            .await;
        answer.ok(&case);
    }

    // The tag set the accepted `TagResource` wrote reads back through the tagging layer's
    // own reader, so the acceptance is backed by stored state rather than by a 200 alone.
    let case = "the tagged cluster after the accepted merge";
    assert_eq!(
        cluster_tags(&emr, &target, case).await,
        full,
        "case {case:?}: the resource must hold exactly the tag set at the quota"
    );
}

/// RULE through the other direction the quota is reached from: the resultant set of a
/// `TagResource` MERGE. The refusal is the same sentence and writes nothing.
#[tokio::test]
async fn a_merge_whose_resultant_set_passes_the_quota_is_refused_with_the_same_sentence() {
    let emr = Emr::new();
    let held: BTreeMap<String, String> = (0..TAG_QUOTA - 1)
        .map(|index| (format!("held-{index}"), format!("value-{index}")))
        .collect();
    let (id, arn) = tagged_cluster(&emr, "quota-merge", &held).await;

    for (case, pairs) in [
        (
            "one new key on a resource one under the quota is accepted",
            vec![("fits", "1")],
        ),
        (
            "two new keys on a resource one under the quota overflow",
            vec![("fits", "1"), ("overflows", "2")],
        ),
    ] {
        let request: BTreeMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        let answer = emr
            .send(
                "POST",
                &format!("/tags/{}", encoded(&arn)),
                Some(json!({"tags": tag_object(&request)})),
            )
            .await;
        if pairs.len() == 1 {
            answer.ok(case);
            continue;
        }
        answer.refused(case, 400, VALIDATION_EXCEPTION);
        let message = text(&answer.body, "/message", case);
        assert_eq!(
            message, TAG_QUOTA_REFUSAL,
            "case {case:?}: expected the tag-quota sentence, got {message:?}"
        );
    }

    // The refused merge wrote none of its pairs: the resource holds what it held plus the
    // one key the accepted call added.
    let case = "the resource after the refused merge";
    let mut expected = held.clone();
    expected.insert("fits".to_string(), "1".to_string());
    assert_eq!(
        cluster_tags(&emr, &id, case).await,
        tag_object(&expected),
        "case {case:?}: a refused merge must write none of its pairs"
    );
}

/// THE BOUNDARY of the rule: a map the request carries for something other than the
/// resource's tag set is no resultant tag set, so its own `@length` ceiling keeps the
/// generic collection clause.
#[tokio::test]
async fn a_map_that_is_not_the_resources_tag_set_keeps_its_collection_clause() {
    let emr = Emr::new();
    let cluster = emr.cluster("quota-other-map", "tok-quota-other").await;

    let case = "StartJobRun, 101 jobTemplateParameters";
    let mut body = runnable_body("tok-quota-parameters", spark_submit_driver());
    body["name"] = json!("quota.parameters");
    body["jobTemplateParameters"] = entries(101);
    let answer = emr
        .send(
            "POST",
            &format!("/virtualclusters/{cluster}/jobruns"),
            Some(body),
        )
        .await;
    answer.refused(case, 400, VALIDATION_EXCEPTION);
    let message = text(&answer.body, "/message", case);
    assert_eq!(
        message, PARAMETER_MAP_CLAUSE,
        "case {case:?}: expected the generic collection clause, got {message:?}"
    );
}

/// The quota the service enforces is `TagMap`'s own published maximum, so the sentence above
/// names the number the model declares rather than one this suite chose.
#[test]
fn the_enforced_quota_is_the_models_own_tag_map_maximum() {
    assert_eq!(
        state::MAX_RESOURCE_TAGS, TAG_QUOTA,
        "the enforced quota must be TagMap's own maximum, got {}",
        state::MAX_RESOURCE_TAGS
    );
    assert_eq!(
        state::resultant_tag_set_message(),
        TAG_QUOTA_REFUSAL,
        "the sentence must name that quota"
    );
}
