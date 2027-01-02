// SPDX-License-Identifier: CC0-1.0

//! A `cloudhsm` ARN named by `TagResources` or `UntagResources` is resolved — and written —
//! against AWS CLOUDHSM'S OWN state.
//!
//! THE RULE: this API tags resources that are not its own, so the tag set a batch write edits
//! is the OWNING service's own tag set for the named resource, and an ARN absent from
//! `FailedResourcesMap` really carries the submitted pairs. The other half of the same rule is
//! the error channel: `FailureInfo` carries "any valid error code returned by the Amazon Web
//! Services service that hosts the resource that the ARN key represents" beside "the HTTP
//! status code of the common error" and "the error message that accompanies the failure"
//! (`smithy_query(query="shape",shape="FailureInfo")`), so a well-formed ARN the hosting
//! service holds no resource for is an entry keyed by THAT ARN alone — carrying that service's
//! own status, code and sentence — while every other ARN of the same request is written and
//! the call still answers HTTP 200.
//!
//! For AWS CloudHSM the refusal is the one its own `TagResource`, `UntagResource` and
//! `ListTags` answer an identifier they cannot resolve with: HTTP 400 under the code
//! `CloudHsmResourceNotFoundException`, stating that service's one sentence for the class with
//! the identifier the request named in it. Every absent row below is compared against what
//! CloudHSM's own `ListTags` answers for the same identifier, so the two paths cannot word one
//! fact differently.
//!
//! The rows span the resource kinds a `cloudhsm` ARN addresses a tag set of (`ResourceId`,
//! `^(?:cluster|backup)-[2-7a-zA-Z]{11,16}$`) and both of this API's batch writes, because the
//! rule is about the ARN rather than about the call.
//!
//! The clusters are created through CloudHSM's OWN `CreateCluster`, which resolves `SubnetIds`
//! against the subnets Amazon EC2 holds for the account, so all three services are mounted on
//! one engine — the arrangement `core/router` builds.
//!
//! The tagging wire and the `GetResources` readers are the sibling suite's
//! ([`crate::elb_tagged_resource_index`]), reused rather than copied.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_cloudhsmv2_baldrapiservice as owner_cloudhsm;
use service_com_amazonaws_ec2_amazonec2 as owner_ec2;
use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126::EmulatedService as TaggingService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::elb_tagged_resource_index::{
    account, expected, page_arns, page_tags, resources_for, tagging, REGION,
};

/// The `X-Amz-Target` prefix of the CloudHSM V2 service shape, as that model names it — the
/// value that tells it apart from CloudHSM Classic behind the one `cloudhsm` signing name.
const CLOUDHSM_TARGET_PREFIX: &str = "BaldrApiService";

/// The SigV4 signing name AWS CloudHSM is routed on (`aws.auth#sigv4$name`).
const CLOUDHSM: &str = "cloudhsm";

/// The one HSM type CloudHSM still provisions a cluster with, as `CreateCluster$HsmType`'s own
/// documentation publishes it.
const HSM_TYPE: &str = "hsm2m.medium";

/// The tag every cluster below is CREATED with, so a write through this API is shown to merge
/// into the set CloudHSM already held rather than to replace it.
const BASELINE: (&str, &str) = ("sim2real", "tag-dispatch");

/// The first pair every batch below writes.
const WRITTEN: (&str, &str) = ("sim2real-stage", "shadow");

/// The second pair, so a removal is shown to drop ONE key and leave the others alone.
const SECOND: (&str, &str) = ("team", "crypto");

/// A router carrying this API, AWS CloudHSM and Amazon EC2 over ONE engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The tests exercise handler behaviour, not SigV4: the `Authorization` header below is
    // present because it is what routes a request to a signing name, not to be verified.
    router.set_request_authentication(false);
    router.register_service(TaggingService::new(Arc::clone(&engine)));
    router.register_service(owner_cloudhsm::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(owner_ec2::EmulatedService::new(engine));
    router
}

/// The subnet ids the ACCOUNT holds in [`REGION`] — asked of Amazon EC2 itself, because those
/// are the ids CloudHSM resolves `SubnetIds` against, one per Availability Zone of that Region.
async fn subnets_in(router: &MultiServiceRouter) -> Vec<String> {
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(REGION))
        .endpoint_url(format!("https://ec2.{REGION}.amazonaws.com"))
        .http_client(EmbeddedEmulator::from_router(router.clone()).http_client())
        .credentials_provider(
            EmbeddedEmulator::from_router(router.clone()).aws_credentials_provider(),
        )
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    let described = ::aws_sdk_ec2::Client::from_conf(config)
        .describe_subnets()
        .send()
        .await
        .expect("EC2 must report the account's subnets");
    let mut reported: Vec<(String, String)> = described
        .subnets()
        .iter()
        .filter_map(|subnet| {
            Some((
                subnet.availability_zone()?.to_string(),
                subnet.subnet_id()?.to_string(),
            ))
        })
        .filter(|(zone, _)| zone.len() == REGION.len() + 1 && zone.starts_with(REGION))
        .collect();
    reported.sort();
    assert!(
        !reported.is_empty(),
        "the account must have subnets in {REGION}, got none"
    );
    reported.into_iter().map(|(_, id)| id).collect()
}

/// One AWS CloudHSM operation, over the `awsJson1_1` wire that model publishes.
async fn hsm(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{CLOUDHSM_TARGET_PREFIX}.{operation}"),
        )
        .header("host", format!("cloudhsmv2.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{CLOUDHSM}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "CloudHSM {operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// One AWS CloudHSM operation that must answer 200.
async fn hsm_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = hsm(router, operation, body).await;
    assert_eq!(
        status, 200,
        "CloudHSM {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// Create one cluster through CloudHSM's own `CreateCluster`, carrying `tags`, and answer the
/// `ClusterId` it minted — so the resource this API is asked to tag is one that service holds.
async fn created_cluster(
    router: &MultiServiceRouter,
    subnet_id: &str,
    tags: &[(&str, &str)],
) -> String {
    let tag_list: Vec<Value> = tags
        .iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect();
    let mut body = json!({ "HsmType": HSM_TYPE, "SubnetIds": [subnet_id] });
    if !tag_list.is_empty() {
        body["TagList"] = json!(tag_list);
    }
    let answered = hsm_ok(router, "CreateCluster", body).await;
    answered["Cluster"]["ClusterId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateCluster reported no ClusterId: {answered}"))
        .to_string()
}

/// The tag map CloudHSM's OWN `ListTags` reports for one resource identifier.
async fn hsm_tags(router: &MultiServiceRouter, resource_id: &str) -> BTreeMap<String, String> {
    let listed = hsm_ok(router, "ListTags", json!({ "ResourceId": resource_id })).await;
    listed["TagList"]
        .as_array()
        .unwrap_or_else(|| panic!("a ListTags body with no TagList: {listed}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().expect("Tag.Key").to_string(),
                tag["Value"].as_str().expect("Tag.Value").to_string(),
            )
        })
        .collect()
}

/// What CloudHSM's own `ListTags` answers for an identifier it holds no resource for: the HTTP
/// status, the wire error code and the sentence — the three fields a `FailureInfo` carries.
async fn hsm_tag_refusal(router: &MultiServiceRouter, resource_id: &str) -> (u16, String, String) {
    let (status, body) = hsm(router, "ListTags", json!({ "ResourceId": resource_id })).await;
    // The awsJson error envelope names the shape in `__type`, which may carry a namespace.
    let code = body["__type"]
        .as_str()
        .unwrap_or_else(|| panic!("a ListTags error body with no __type: {body}"))
        .rsplit('#')
        .next()
        .expect("a non-empty __type")
        .to_string();
    let message = body
        .get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a ListTags error body with no Message: {body}"))
        .to_string();
    (status, code, message)
}

/// The ARN CloudHSM addresses the resource `resource_id` names by, in the serving Region and
/// account: the modelled `CloudHsmArn` writes the resource field as `<kind>/<identifier>`, and
/// it is spelled out here rather than built by the code under test so a change to that form
/// fails here.
fn cloudhsm_arn(resource_id: &str) -> String {
    let kind = resource_id
        .split_once('-')
        .map_or("cluster", |(kind, _)| kind);
    format!(
        "arn:aws:cloudhsm:{REGION}:{}:{kind}/{resource_id}",
        account()
    )
}

/// The `FailedResourcesMap` of a batch answer, as `ARN -> (StatusCode, ErrorCode,
/// ErrorMessage)`.
fn failures(body: &Value) -> BTreeMap<String, (i64, Option<String>, Option<String>)> {
    body["FailedResourcesMap"]
        .as_object()
        .unwrap_or_else(|| panic!("a batch body with no FailedResourcesMap: {body}"))
        .iter()
        .map(|(arn, failure)| {
            (
                arn.clone(),
                (
                    failure["StatusCode"].as_i64().unwrap_or_default(),
                    failure
                        .get("ErrorCode")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    failure
                        .get("ErrorMessage")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                ),
            )
        })
        .collect()
}

/// One batch write of this API that must answer HTTP 200, and the body it answered.
async fn batch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    arns: &[String],
    request: Value,
) -> Value {
    let mut request = request;
    request["ResourceARNList"] = json!(arns);
    let (status, body) = tagging(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a per-resource failure is still HTTP 200 from {operation}, got {status} \
         with body {body}"
    );
    body
}

/// A `TagResources` batch writing `pairs`.
async fn tag_batch(
    router: &MultiServiceRouter,
    case: &str,
    arns: &[String],
    pairs: &[(&str, &str)],
) -> Value {
    let tags: serde_json::Map<String, Value> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), json!(value)))
        .collect();
    batch(
        router,
        case,
        "TagResources",
        arns,
        json!({ "Tags": Value::Object(tags) }),
    )
    .await
}

/// An `UntagResources` batch removing `keys`.
async fn untag_batch(
    router: &MultiServiceRouter,
    case: &str,
    arns: &[String],
    keys: &[&str],
) -> Value {
    batch(
        router,
        case,
        "UntagResources",
        arns,
        json!({ "TagKeys": keys }),
    )
    .await
}

/// Assert that `body` names exactly the ARNs of `refused`, each entry carrying that ARN's own
/// status, code and sentence.
fn only_refused(case: &str, body: &Value, refused: &[(String, (i64, &str, String))]) {
    let got = failures(body);
    let named: BTreeSet<&str> = got.keys().map(String::as_str).collect();
    let want: BTreeSet<&str> = refused.iter().map(|(arn, _)| arn.as_str()).collect();
    assert_eq!(
        named, want,
        "case {case:?}: expected exactly {want:?} in FailedResourcesMap, got {named:?}"
    );
    for (arn, (status_code, error_code, message)) in refused {
        let entry = got
            .get(arn)
            .unwrap_or_else(|| panic!("case {case:?}: no FailedResourcesMap entry for {arn}"));
        assert_eq!(
            (entry.0, entry.1.as_deref(), entry.2.as_deref()),
            (*status_code, Some(*error_code), Some(message.as_str())),
            "case {case:?}: expected ({status_code}, {error_code:?}, {message:?}) for {arn}, got \
             {entry:?}"
        );
    }
}

/// The ARNs `GetResources` reports for ONE tag key/value pair.
async fn discovered(router: &MultiServiceRouter, pair: (&str, &str)) -> Vec<String> {
    let (status, body) = tagging(
        router,
        "GetResources",
        json!({ "TagFilters": [{ "Key": pair.0, "Values": [pair.1] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetResources filtered on {pair:?} must answer 200, got {status} with {body}"
    );
    page_arns(&body)
}

/// What a per-resource failure of this owner carries beside its sentence: the status and the
/// wire code its own tag operations refuse an identifier they cannot resolve with.
const REFUSED: (i64, &str) = (400, "CloudHsmResourceNotFoundException");

/// The identifiers of resources CloudHSM never held, one per KIND a `cloudhsm` ARN addresses a
/// tag set of, each of the form that service issues one in (`^(?:cluster|backup)-[a-z2-7]{11}$`)
/// so a synthetic identifier and a real one are indistinguishable in shape.
fn absent_resource_ids() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a cluster that was never created", "cluster-t4cqsnxygya"),
        ("a backup that was never created", "backup-2wfvkkbh6ud"),
    ]
}

/// The sentence CloudHSM refuses an identifier it cannot resolve with: its one fixed text for
/// the class, carrying the identifier the request named. Written out rather than taken from the
/// service, so a change to either side fails here.
fn not_found_sentence(resource_id: &str) -> String {
    format!("The resource '{resource_id}' was not found.")
}

/// RULE: there is ONE tag set per resource — the hosting service's own — so a tag this API
/// writes onto a CloudHSM cluster is the tag its `ListTags` reports, the tag a cluster was
/// CREATED with is what `GetResources` discovers, and a key removed here is gone from both while
/// the keys the call did not name are untouched.
#[tokio::test]
async fn a_cloudhsm_clusters_tags_are_one_set_whichever_api_reads_them() {
    let router = emulator();
    let subnets = subnets_in(&router).await;
    // Two clusters, each placed in a different subnet of the Region, so the rule is asserted
    // over a SET of resources rather than over the one the report was filed about.
    let mut rows: Vec<(String, String)> = Vec::new();
    for (index, subnet) in subnets.iter().take(2).enumerate() {
        let cluster_id = created_cluster(&router, subnet, &[BASELINE]).await;
        rows.push((format!("the cluster in subnet #{index}"), cluster_id));
    }
    let arns: Vec<String> = rows
        .iter()
        .map(|(_, cluster_id)| cloudhsm_arn(cluster_id))
        .collect();

    // The create's own tag is already discoverable through this API: the projection is that
    // service's records rather than a second copy.
    let found = discovered(&router, BASELINE).await;
    for ((case, cluster_id), arn) in rows.iter().zip(&arns) {
        let held = hsm_tags(&router, cluster_id).await;
        assert_eq!(
            held,
            expected(&[BASELINE]),
            "case {case:?}: expected CloudHSM to hold the create-time tag for {cluster_id}, got \
             {held:?}"
        );
        assert!(
            found.contains(arn),
            "case {case:?}: expected GetResources on the create-time tag to list {arn}, got \
             {found:?}"
        );
    }

    // ONE batch over both clusters: each one's own tag set takes both pairs, merged into the tag
    // its create recorded.
    let case = "a write through this API";
    let body = tag_batch(&router, case, &arns, &[WRITTEN, SECOND]).await;
    only_refused(case, &body, &[]);
    for ((row, cluster_id), arn) in rows.iter().zip(&arns) {
        let held = hsm_tags(&router, cluster_id).await;
        assert_eq!(
            held,
            expected(&[BASELINE, WRITTEN, SECOND]),
            "case {case:?} / {row}: expected CloudHSM's own reader to report both written pairs \
             for {cluster_id}, got {held:?}"
        );
        // And this API reports the same set for the ARN, read off that service's records.
        let page = resources_for(&router, arn).await;
        let reported = page_tags(&page, arn);
        assert_eq!(
            reported,
            expected(&[BASELINE, WRITTEN, SECOND]),
            "case {case:?} / {row}: expected GetResources to report the same set for {arn}, got \
             {reported:?}"
        );
    }

    // Removing ONE key drops that key from the owning service's set and leaves the others.
    let case = "a removal through this API";
    let body = untag_batch(&router, case, &arns, &[WRITTEN.0]).await;
    only_refused(case, &body, &[]);
    let gone = discovered(&router, WRITTEN).await;
    let kept = discovered(&router, SECOND).await;
    for ((row, cluster_id), arn) in rows.iter().zip(&arns) {
        let held = hsm_tags(&router, cluster_id).await;
        assert_eq!(
            held,
            expected(&[BASELINE, SECOND]),
            "case {case:?} / {row}: expected only the named key to be gone from CloudHSM's own \
             set for {cluster_id}, got {held:?}"
        );
        assert!(
            !gone.contains(arn),
            "case {case:?} / {row}: expected GetResources on the removed pair not to list {arn}, \
             got {gone:?}"
        );
        assert!(
            kept.contains(arn),
            "case {case:?} / {row}: expected GetResources on the kept pair to list {arn}, got \
             {kept:?}"
        );
    }

    // A cluster CloudHSM no longer holds is out of this API's answers with no untag: the
    // projection is that service's own records, so its delete is what removes the row.
    let (row, deleted) = rows.first().expect("two clusters were created").clone();
    hsm_ok(&router, "DeleteCluster", json!({ "ClusterId": deleted })).await;
    let still = discovered(&router, SECOND).await;
    let deleted_arn = cloudhsm_arn(&deleted);
    assert!(
        !still.contains(&deleted_arn),
        "case {row:?}: expected GetResources not to list the deleted {deleted_arn}, got {still:?}"
    );
    assert!(
        still.contains(&cloudhsm_arn(&rows[1].1)),
        "case {row:?}: expected the cluster that was NOT deleted to stay listed, got {still:?}"
    );
}

/// RULE: a well-formed `cloudhsm` ARN naming a resource that service holds nothing for is that
/// ARN's OWN `FailedResourcesMap` entry — HTTP 400, the code `CloudHsmResourceNotFoundException`
/// and that service's sentence for the class, the same one its own tag reader answers — while
/// the live ARNs of the same batch are tagged, the call answers 200, and nothing comes into
/// being under the absent name.
#[tokio::test]
async fn an_arn_cloudhsm_holds_no_resource_for_fails_for_that_arn_alone() {
    let router = emulator();
    let subnets = subnets_in(&router).await;
    let live = created_cluster(&router, &subnets[0], &[BASELINE]).await;
    let live_arn = cloudhsm_arn(&live);
    let rows = absent_resource_ids();

    // Each row's sentence is the one CloudHSM's OWN tag reader states for the same identifier,
    // so the tagging path reports the hosting service's wording rather than prose of its own.
    for (case, resource_id) in &rows {
        let refusal = hsm_tag_refusal(&router, resource_id).await;
        assert_eq!(
            (refusal.0, refusal.1.as_str(), refusal.2.as_str()),
            (
                REFUSED.0 as u16,
                REFUSED.1,
                not_found_sentence(resource_id).as_str()
            ),
            "case {case:?}: expected CloudHSM's own ListTags to refuse {resource_id} with its \
             sentence for the class, got {refusal:?}"
        );
    }

    let mut arns: Vec<String> = vec![live_arn.clone()];
    arns.extend(rows.iter().map(|(_, id)| cloudhsm_arn(id)));
    let case = "every absent kind beside one live cluster";
    let body = tag_batch(&router, case, &arns, &[WRITTEN]).await;

    let refused: Vec<(String, (i64, &str, String))> = rows
        .iter()
        .map(|(_, id)| {
            (
                cloudhsm_arn(id),
                (REFUSED.0, REFUSED.1, not_found_sentence(id)),
            )
        })
        .collect();
    only_refused(case, &body, &refused);

    // The live cluster of that same batch was tagged, in CloudHSM's own tag set.
    let held = hsm_tags(&router, &live).await;
    assert_eq!(
        held,
        expected(&[BASELINE, WRITTEN]),
        "case {case:?}: expected the create-time tag and the written one for {live}, got {held:?}"
    );

    // A per-resource failure brings nothing into being: no row of this API's own projection for
    // the absent ARNs.
    for (row, id) in &rows {
        let arn = cloudhsm_arn(id);
        let page = resources_for(&router, &arn).await;
        let reported = page_arns(&page);
        assert!(
            reported.is_empty(),
            "case {row:?}: expected GetResources to report nothing for {arn}, got {reported:?}"
        );
    }
}

/// RULE: the entry is composed per RESOURCE, so `UntagResources` answers an unresolvable ARN
/// with the same refusal `TagResources` does, and removes the named key from the live
/// resource's own tag set in the same call.
#[tokio::test]
async fn an_untag_batch_reports_the_same_per_resource_refusal() {
    let router = emulator();
    let subnets = subnets_in(&router).await;
    let live = created_cluster(&router, &subnets[0], &[BASELINE, WRITTEN]).await;
    let live_arn = cloudhsm_arn(&live);
    let (_, ghost_id) = absent_resource_ids()
        .into_iter()
        .next()
        .expect("the absent table names at least one identifier");
    let ghost = cloudhsm_arn(ghost_id);

    let case = "an untag batch naming an absent cluster";
    let body = untag_batch(
        &router,
        case,
        &[live_arn.clone(), ghost.clone()],
        &[WRITTEN.0],
    )
    .await;
    only_refused(
        case,
        &body,
        &[(
            ghost.clone(),
            (REFUSED.0, REFUSED.1, not_found_sentence(ghost_id)),
        )],
    );

    let held = hsm_tags(&router, &live).await;
    assert_eq!(
        held,
        expected(&[BASELINE]),
        "case {case:?}: expected the named key to be removed from CloudHSM's own set for {live}, \
         got {held:?}"
    );
}
