// SPDX-License-Identifier: CC0-1.0

//! The tags a DataBrew resource carries, written and removed through the tag plane and read
//! back through `ListTagsForResource`, end to end over HTTP.
//!
//! The rule under test: `ListTagsForResource` reports the tag map stored for the resource
//! its `ResourceArn` addresses — whichever KIND of DataBrew resource that ARN names — so
//! the set a create stored is the set the listing reports, and a resource carrying no tag
//! reports no `Tags` member at all (`TagMap` is `len 1..200`, from
//! `smithy_query(query="operation", operation="ListTagsForResource")` on this crate's
//! `smithy-model/`). The listing is a READ: a second call reports the same set.
//!
//! The WRITE half of that rule: the tag plane writes onto the resource's own map, so a key
//! `TagResource` assigns is reported by that resource's tag listing and by the resource's
//! own read, and a key `UntagResource` removes is gone from both — for every kind that
//! carries an ARN. Tagging ASSIGNS the keys it names and leaves the rest of the set alone;
//! untagging removes the keys it names and leaves the rest of the set alone. Each of those
//! two answers carries no document (`TagResourceResponse` and `UntagResourceResponse`
//! declare no member), so a served write is `204 No Content`. The RESULTANT set is bounded
//! by the same `MAX_TAGS_PER_RESOURCE` the model puts on one request's map, and a write past
//! it is refused on the member and stores nothing.
//!
//! Two refusal classes keep that rule from over-reaching, and are asserted here too:
//!
//! * a `ResourceArn` that addresses no DataBrew resource at all — another vendor's ARN, a
//!   resource type DataBrew mints none of, an ARN with no name, a value that is no ARN —
//!   is a bad INPUT: HTTP 400 `ValidationException` naming the member, since there is no
//!   resource for a not-found to be about;
//! * an ARN that DOES address a DataBrew resource this account does not hold is HTTP 404
//!   carrying the tag plane's own not-found identity (`NotFoundException`, the shared
//!   tagging front door's rather than the shape this model declares, which
//!   `tag_plane_refusal_identity.rs` pins), worded in the tag plane's own FIXED sentence: the
//!   refusal is about the ARN, so it names neither the kind nor the name that ARN carries —
//!   including an ARN naming a stored resource of ANOTHER kind, which this account holds
//!   nothing of the addressed kind under.
//!
//! The tables span what the rule generalises over: every kind of resource a DataBrew ARN
//! addresses (dataset, job, project, recipe, ruleset, schedule), how many tags the
//! resource carries (none, one, several), what a tag's key and value hold (an empty value,
//! which `TagValue` admits at `len 0..256`, a space, non-ASCII text), and both resource
//! forms an ARN writes the `<type>/<name>` pair in.
//!
//! Every case drives the real wire path (`MultiServiceRouter::dispatch` with a restJson1
//! request), so what is asserted is the HTTP status, the error code and the JSON body a
//! client sees.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::databrew_harness::{job_outputs, s3_input, Emulator, Reply, ARN_PREFIX, ROLE_ARN};

/// The request path the tagging operations bind: `/tags/{ResourceArn}`.
///
/// The label is NON-greedy, so the ARN travels as a single path segment and its `/`
/// separator is percent-encoded; the front door decodes the segment before the handler
/// sees it.
fn tags_path(arn: &str) -> String {
    format!("/tags/{}", arn.replace('/', "%2F"))
}

/// `ListTagsForResource`: `GET /tags/{ResourceArn}`, which carries no body.
async fn list_tags(emulator: &Emulator, arn: &str) -> Reply {
    emulator.call("GET", &tags_path(arn), None).await
}

/// `TagResource`: `POST /tags/{ResourceArn}` carrying the map to assign (model:
/// `TagResourceRequest$Tags`, required).
async fn tag_resource(emulator: &Emulator, arn: &str, tags: &Value) -> Reply {
    emulator
        .call("POST", &tags_path(arn), Some(json!({ "Tags": tags })))
        .await
}

/// `UntagResource`: `DELETE /tags/{ResourceArn}?tagKeys=..`, one `tagKeys` parameter per
/// key, because `UntagResourceRequest$TagKeys` is bound `@httpQuery("tagKeys")`.
async fn untag_resource(emulator: &Emulator, arn: &str, keys: &[&str]) -> Reply {
    let query = keys
        .iter()
        .map(|key| format!("tagKeys={}", query_value(key)))
        .collect::<Vec<_>>()
        .join("&");
    emulator
        .call("DELETE", &format!("{}?{query}", tags_path(arn)), None)
        .await
}

/// One value as a URI query parameter: a tag key may hold a space or non-ASCII text, which
/// a query string cannot carry raw.
fn query_value(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The tag set `arn`'s own listing reports, asserted to be served first.
async fn tags_of(emulator: &Emulator, case: &str, arn: &str) -> BTreeMap<String, String> {
    let listed = list_tags(emulator, arn).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: expected the tag listing of {arn} served, got {} {:?}",
        listed.status, listed.body
    );
    reported_tags(&listed)
}

/// The tags a reply reports, as a key-ordered map, so a case compares SETS rather than
/// JSON object order. An absent member is the empty map.
fn reported_tags(reply: &Reply) -> BTreeMap<String, String> {
    reply
        .member("Tags")
        .as_object()
        .map(|members| {
            members
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The tag map a row asks for, as the set the listing must report.
fn expected_tags(tags: Option<&Value>) -> BTreeMap<String, String> {
    tags.and_then(Value::as_object)
        .map(|members| {
            members
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every kind of resource a DataBrew ARN addresses, as the resource-TYPE token its ARN
/// carries (`smithy_query(query="shape", shape="Arn")` and the resource ARNs the creates
/// of this service mint).
const KINDS: [&str; 6] = ["dataset", "job", "project", "recipe", "ruleset", "schedule"];

/// The ARN of a DataBrew resource of `kind` named `name`, in this account and Region.
fn resource_arn(kind: &str, name: &str) -> String {
    format!("{ARN_PREFIX}{kind}/{name}")
}

/// The sentence the tag plane refuses an ARN addressing no held resource with: entirely
/// FIXED text, naming neither the kind nor the name the ARN carried, with no terminating
/// period (`crate::state` `NotFoundForm::AddressedResourceFixed`).
const ADDRESSED_RESOURCE_MISSING_MESSAGE: &str = "Resource was not found";

/// The error-type identity the tag plane's not-found refusal carries: the shared tagging
/// surface's own `NotFoundException`, written out here rather than read off the service, and
/// NOT the `ResourceNotFoundException` this model declares and every name-addressed lookup
/// keeps (`tag_plane_refusal_identity.rs` states the rule and its model evidence).
const TAG_PLANE_NOT_FOUND: &str = "NotFoundException";

/// The status a SERVED tag write or tag removal answers with: `204 No Content`, because
/// `TagResourceResponse` and `UntagResourceResponse` declare no member at all
/// (`smithy_query(query="shape", shape="TagResourceResponse,UntagResourceResponse")`), so
/// there is no document for a 200 to promise.
const TAG_MUTATION_SUCCESS_STATUS: u16 = 204;

/// The body a dataset create carries, with nothing but the members `CreateDataset`
/// requires.
fn dataset_body(name: &str) -> Value {
    json!({"Name": name, "Input": s3_input("orders.csv"), "Format": "CSV"})
}

/// The body a recipe create carries: a name and one step.
fn recipe_body(name: &str) -> Value {
    json!({
        "Name": name,
        "Steps": [{"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "dept"}}}],
    })
}

/// POST one create and assert it was served, so a case that reads tags back reads them off
/// a resource that really exists.
async fn create(emulator: &Emulator, uri: &str, body: Value) {
    let created = emulator.call("POST", uri, Some(body.clone())).await;
    assert_eq!(
        created.status, 200,
        "case {uri} {body}: the resource must be created first, got {} {:?}",
        created.status, created.body
    );
}

/// Create one resource of `kind` named `name`, carrying the tags the row asks for, and
/// answer its ARN.
///
/// A kind whose create resolves another resource gets that resource seeded first (a
/// project names a dataset and a recipe, a ruleset targets a dataset), so each row's
/// resource is genuinely stored rather than asserted about in the abstract.
async fn given_resource(
    emulator: &Emulator,
    kind: &str,
    name: &str,
    tags: Option<&Value>,
) -> String {
    let (uri, mut body) = match kind {
        "dataset" => ("/datasets", dataset_body(name)),
        "job" => (
            "/recipeJobs",
            json!({"Name": name, "RoleArn": ROLE_ARN, "Outputs": job_outputs("out/")}),
        ),
        "project" => {
            let dataset = format!("{name}-ds");
            let recipe = format!("{name}-rc");
            create(emulator, "/datasets", dataset_body(&dataset)).await;
            create(emulator, "/recipes", recipe_body(&recipe)).await;
            (
                "/projects",
                json!({
                    "Name": name,
                    "DatasetName": dataset,
                    "RecipeName": recipe,
                    "RoleArn": ROLE_ARN,
                }),
            )
        }
        "recipe" => ("/recipes", recipe_body(name)),
        "ruleset" => {
            let dataset = format!("{name}-ds");
            create(emulator, "/datasets", dataset_body(&dataset)).await;
            (
                "/rulesets",
                json!({
                    "Name": name,
                    "TargetArn": resource_arn("dataset", &dataset),
                    "Rules": [{
                        "Name": "amount is positive",
                        "CheckExpression": ":col1 > :val1",
                        "SubstitutionMap": {":col1": "`amount`", ":val1": "0"},
                    }],
                }),
            )
        }
        "schedule" => (
            "/schedules",
            json!({"Name": name, "CronExpression": "cron(0 12 * * ? *)"}),
        ),
        other => panic!("the table names no kind {other:?}"),
    };
    if let Some(tags) = tags {
        body["Tags"] = tags.clone();
    }

    create(emulator, uri, body).await;
    resource_arn(kind, name)
}

/// The tag maps a create can carry, as the row's `Tags` member and nothing else: rows
/// differ along how many tags the resource carries and what a key and a value hold.
///
/// An empty value is admitted by `TagValue` (`len 0..256`) and a tag key by `TagKey`
/// (`len 1..128`), from `smithy_query(query="shape", shape="TagMap,TagKey,TagValue")`. An
/// EMPTY map is not a row: `TagMap` is `len 1..200`, so a request carrying one is refused
/// on the member before any handler runs.
fn tag_maps() -> Vec<(&'static str, Option<Value>)> {
    vec![
        ("no Tags member at all", None),
        ("one tag", Some(json!({"owner": "analytics"}))),
        (
            "several tags",
            Some(json!({"owner": "analytics", "env": "test", "cost-center": "4711"})),
        ),
        (
            "a tag whose value is empty, which TagValue admits",
            Some(json!({"draft": ""})),
        ),
        (
            "a key and a value holding a space and non-ASCII text",
            Some(json!({"owner name": "données brutes", "équipe": "données"})),
        ),
    ]
}

/// Every kind of DataBrew resource reports, through `ListTagsForResource`, exactly the tag
/// set its create stored — and a resource carrying no tag reports no `Tags` member at all.
///
/// The read is asked TWICE per row, because a read must not change what a later caller
/// sees.
#[tokio::test]
async fn list_tags_for_resource_reports_the_set_each_kind_was_created_with() {
    let emulator = Emulator::new();

    for kind in KINDS {
        for (index, (case, tags)) in tag_maps().into_iter().enumerate() {
            let name = format!("{kind}-{index}");
            let arn = given_resource(&emulator, kind, &name, tags.as_ref()).await;
            let expected = expected_tags(tags.as_ref());

            let listed = list_tags(&emulator, &arn).await;
            assert_eq!(
                listed.status, 200,
                "case {kind} / {case:?}: expected ListTagsForResource to answer 200 for \
                 {arn}, got {} {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                reported_tags(&listed),
                expected,
                "case {kind} / {case:?}: expected the stored tag set back, got {:?}",
                listed.body["Tags"]
            );
            assert_eq!(
                listed.is_absent("Tags"),
                expected.is_empty(),
                "case {kind} / {case:?}: a resource carrying no tag must report no Tags \
                 member, got {:?}",
                listed.body
            );

            let again = list_tags(&emulator, &arn).await;
            assert_eq!(
                reported_tags(&again),
                expected,
                "case {kind} / {case:?}: a second read must report the same set, got {:?}",
                again.body["Tags"]
            );
        }
    }
}

/// Both resource forms an ARN writes the `<type>/<name>` pair in address the same
/// resource: AWS writes a resource field as `<type>/<id>` and as `<type>:<id>`.
#[tokio::test]
async fn both_arn_resource_forms_address_the_same_resource() {
    let emulator = Emulator::new();
    let tags = json!({"owner": "analytics"});

    for kind in KINDS {
        let name = format!("{kind}-form");
        let slash_form = given_resource(&emulator, kind, &name, Some(&tags)).await;
        let colon_form = format!("{ARN_PREFIX}{kind}:{name}");

        for arn in [&slash_form, &colon_form] {
            let listed = list_tags(&emulator, arn).await;
            assert_eq!(
                listed.status, 200,
                "case {kind} / {arn}: expected ListTagsForResource to answer 200, got {} {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                reported_tags(&listed),
                expected_tags(Some(&tags)),
                "case {kind} / {arn}: expected the stored tag set back, got {:?}",
                listed.body["Tags"]
            );
        }
    }
}

/// An ARN that addresses a DataBrew resource this account does not hold is refused by the
/// tag plane's own refusal: 404, the tagging front door's `NotFoundException` identity, and
/// the FIXED sentence that names neither the kind nor the name the ARN carried.
///
/// Each kind is asked for twice: once for a name nothing was created under, and once for
/// the name of a stored resource of ANOTHER kind, which this account holds nothing of the
/// addressed kind under.
#[tokio::test]
async fn an_arn_addressing_no_stored_resource_is_refused_about_the_arn() {
    let emulator = Emulator::new();
    // One stored resource per kind, so the "another kind holds this name" rows address a
    // name the account really holds — of the wrong kind.
    let held = "shared-name";
    for kind in KINDS {
        given_resource(&emulator, kind, &format!("{kind}-{held}"), None).await;
    }

    for kind in KINDS {
        let absent = format!("{kind}-nothing-here");
        let other_kind = KINDS
            .iter()
            .copied()
            .find(|candidate| *candidate != kind)
            .expect("the table holds more than one kind");
        let wrong_kind = format!("{other_kind}-{held}");

        for name in [&absent, &wrong_kind] {
            let arn = resource_arn(kind, name);
            let listed = list_tags(&emulator, &arn).await;
            assert_eq!(
                listed.status, 404,
                "case {kind} / {name:?}: expected 404 for {arn}, got {} {:?}",
                listed.status, listed.body
            );
            assert_eq!(
                listed.error_type.as_deref(),
                Some("NotFoundException"),
                "case {kind} / {name:?}: expected the tag plane's not-found identity, got {:?}",
                listed.error_type
            );
            assert_eq!(
                listed.error_message(),
                ADDRESSED_RESOURCE_MISSING_MESSAGE,
                "case {kind} / {name:?}: unexpected refusal wording, got {:?}",
                listed.body
            );
            // The sentence carries nothing the request supplied: neither the name the ARN
            // named nor the kind it addressed appears in it.
            assert!(
                !listed.error_message().contains(name.as_str())
                    && !listed.error_message().to_lowercase().contains(kind),
                "case {kind} / {name:?}: the tag plane's refusal names nothing from the \
                 request, got {:?}",
                listed.error_message()
            );
        }
    }
}

/// The sentence a `ResourceArn` that addresses no DataBrew resource is refused with
/// (`resource_arn_not_a_resource_message` in `src/state/tagged_resources.rs`).
const NOT_A_RESOURCE_MESSAGE: &str =
    "ResourceArn must be the Amazon Resource Name of a DataBrew resource.";

/// A `ResourceArn` that addresses no DataBrew resource at all is a bad INPUT: 400,
/// `ValidationException`, and the sentence naming the member.
///
/// Rows differ along WHAT about the value addresses nothing — the vendor, the resource
/// type, the name, the ARN form itself — and each one clears the modelled `len 20..2048`
/// of `Arn`, so what is asserted is this service's own refusal rather than the boundary
/// validator's.
#[tokio::test]
async fn an_arn_that_addresses_no_databrew_resource_is_refused_as_invalid() {
    let cases = [
        (
            "another vendor's resource",
            "arn:aws:s3:::brew-bucket/orders.csv".to_string(),
        ),
        (
            "an IAM role, which is no DataBrew resource",
            ROLE_ARN.to_string(),
        ),
        (
            "a DataBrew ARN of a resource type DataBrew mints none of",
            format!("{ARN_PREFIX}workspace/orders"),
        ),
        (
            "a DataBrew ARN carrying a type but no name",
            format!("{ARN_PREFIX}dataset/"),
        ),
        (
            "a DataBrew ARN whose resource field names no type",
            format!("{ARN_PREFIX}/orders"),
        ),
        (
            "no ARN at all, long enough to clear the length min of 20",
            "totally-not-an-arn-but-long-enough".to_string(),
        ),
        (
            "the vendor field left empty",
            "arn:aws::us-east-1:000000000000:dataset/orders".to_string(),
        ),
    ];

    let emulator = Emulator::new();
    // A stored dataset, so a refusal cannot be read as "the account holds nothing at all".
    given_resource(&emulator, "dataset", "orders", Some(&json!({"owner": "analytics"}))).await;

    let assigned = json!({"stage": "released"});
    for (case, value) in cases {
        // Every operation the model binds at `/tags/{ResourceArn}` refuses the same value
        // the same way: the member is what is wrong, whichever of them reads it.
        for (operation, refused) in [
            ("ListTagsForResource", list_tags(&emulator, &value).await),
            (
                "TagResource",
                tag_resource(&emulator, &value, &assigned).await,
            ),
            (
                "UntagResource",
                untag_resource(&emulator, &value, &["stage"]).await,
            ),
        ] {
            assert_eq!(
                refused.status, 400,
                "case {operation} / {case:?}: expected 400 for {value}, got {} {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_type.as_deref(),
                Some("ValidationException"),
                "case {operation} / {case:?}: expected the validation code, got {:?}",
                refused.error_type
            );
            assert_eq!(
                refused.error_message(),
                NOT_A_RESOURCE_MESSAGE,
                "case {operation} / {case:?}: unexpected refusal wording, got {:?}",
                refused.body
            );
        }
    }
}

/// The tag maps a WRITE assigns, as (the map the create stored, the map `TagResource`
/// assigns): rows differ along how many keys are written, what a key and a value hold, and
/// whether the written key is one the resource already carries.
///
/// `TagKey` is `len 1..128` and `TagValue` is `len 0..256`
/// (`smithy_query(query="shape", shape="TagMap,TagKey,TagValue")`), so both published
/// bounds of each are written, beside an empty value and non-ASCII text. An EMPTY map is no
/// row: `TagMap` is `len 1..200`, so a request carrying one is refused on the member before
/// any handler runs.
fn written_tag_maps() -> Vec<(&'static str, Option<Value>, Value)> {
    vec![
        (
            "one key onto a resource the create stored none for",
            None,
            json!({"stage": "released"}),
        ),
        (
            "several keys at once",
            None,
            json!({"stage": "released", "owner": "analytics", "cost-center": "4711"}),
        ),
        (
            "a key beside the ones the create stored",
            Some(json!({"owner": "analytics"})),
            json!({"stage": "released"}),
        ),
        (
            "a key the create already stored, which takes the written value",
            Some(json!({"stage": "draft", "owner": "analytics"})),
            json!({"stage": "released"}),
        ),
        (
            "a value that is empty, which TagValue admits at len 0..256",
            Some(json!({"owner": "analytics"})),
            json!({"draft": ""}),
        ),
        (
            "a key and a value holding a space and non-ASCII text",
            None,
            json!({"owner name": "données brutes"}),
        ),
        (
            "the modelled key and value bounds",
            None,
            json!({
                "k": "v",
                ("k".repeat(128)): "v".repeat(256),
            }),
        ),
    ]
}

/// The union of the set the create stored and the set the write assigned: the written value
/// wins for a key both carry, which is what "assign these tags" means.
fn union(created_with: Option<&Value>, written: &Value) -> BTreeMap<String, String> {
    let mut union = expected_tags(created_with);
    union.extend(expected_tags(Some(written)));
    union
}

/// A tag written after a resource was created is reported by that resource's tag listing —
/// for every kind of resource a DataBrew ARN addresses, and whatever the written map holds.
///
/// The listing is asked TWICE per row, because a read must not change what a later caller
/// sees.
#[tokio::test]
async fn a_tag_written_after_the_create_is_reported_by_the_listing_for_every_kind() {
    let emulator = Emulator::new();

    for kind in KINDS {
        for (index, (case, created_with, written)) in written_tag_maps().into_iter().enumerate() {
            let case = format!("{kind} / {case}");
            let name = format!("{kind}-written-{index}");
            let arn = given_resource(&emulator, kind, &name, created_with.as_ref()).await;

            let tagged = tag_resource(&emulator, &arn, &written).await;
            assert_eq!(
                tagged.status,
                TAG_MUTATION_SUCCESS_STATUS,
                "case {case:?}: expected TagResource served with no content, got {} {:?}",
                tagged.status,
                tagged.body
            );
            assert!(
                tagged.member("Tags").is_null(),
                "case {case:?}: a tag write answers no document of its own, got {:?}",
                tagged.body
            );

            let expected = union(created_with.as_ref(), &written);
            let reported = tags_of(&emulator, &case, &arn).await;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the written set back, got {reported:?}"
            );
            let again = tags_of(&emulator, &case, &arn).await;
            assert_eq!(
                again, expected,
                "case {case:?}: a second read must report the same set, got {again:?}"
            );
        }
    }
}

/// `UntagResource` removes exactly the keys it names, for every kind: the rest of the set
/// stays, a key the resource does not carry removes nothing, and a resource left with no
/// key at all reports no `Tags` member.
#[tokio::test]
async fn untagging_removes_only_the_keys_it_names() {
    let emulator = Emulator::new();

    for kind in KINDS {
        let case = format!("{kind} / untag");
        let name = format!("{kind}-untagged");
        let arn = given_resource(&emulator, kind, &name, None).await;
        let written = json!({
            "stage": "released",
            "owner": "analytics",
            "owner name": "données brutes",
        });
        let tagged = tag_resource(&emulator, &arn, &written).await;
        assert_eq!(
            tagged.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: the tags to be removed must be written first, got {} {:?}",
            tagged.status,
            tagged.body
        );

        // One key of several: the other two stay.
        let untagged = untag_resource(&emulator, &arn, &["stage"]).await;
        assert_eq!(
            untagged.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: expected UntagResource served with no content, got {} {:?}",
            untagged.status,
            untagged.body
        );
        let reported = tags_of(&emulator, &case, &arn).await;
        assert_eq!(
            reported,
            expected_tags(Some(
                &json!({"owner": "analytics", "owner name": "données brutes"})
            )),
            "case {case:?}: only the named key may be removed, got {reported:?}"
        );

        // A key the resource does not carry: served, and the set is unchanged.
        let absent_key = untag_resource(&emulator, &arn, &["no-such-key"]).await;
        assert_eq!(
            absent_key.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: removing a key the resource does not carry removes nothing, got \
             {} {:?}",
            absent_key.status,
            absent_key.body
        );
        let unchanged = tags_of(&emulator, &case, &arn).await;
        assert_eq!(
            unchanged, reported,
            "case {case:?}: the set must be unchanged, got {unchanged:?}"
        );

        // The remaining keys, named together: the resource carries no tag at all, which is
        // reported by leaving the member out.
        let emptied = untag_resource(&emulator, &arn, &["owner", "owner name"]).await;
        assert_eq!(
            emptied.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: expected UntagResource served with no content, got {} {:?}",
            emptied.status,
            emptied.body
        );
        let listed = list_tags(&emulator, &arn).await;
        assert!(
            listed.is_absent("Tags"),
            "case {case:?}: a resource carrying no tag must report no Tags member, got {:?}",
            listed.body
        );
    }
}

/// The tag plane writes onto the resource's OWN map: a key `TagResource` assigns is reported
/// by the resource's own read as well as by its tag listing, and a key `UntagResource`
/// removes is gone from both.
///
/// Two kinds whose read reports `Tags` are driven, so the assertion is not about one
/// resource's reader: a recipe (whose read reports the map as it stands) and a dataset
/// (whose read leaves an empty map out).
#[tokio::test]
async fn a_written_tag_is_reported_by_the_resources_own_read() {
    let emulator = Emulator::new();

    for (kind, read_uri) in [
        ("recipe", "/recipes/tagged-read?recipeVersion=LATEST_WORKING"),
        ("dataset", "/datasets/tagged-read"),
    ] {
        let case = format!("{kind} / the resource's own read");
        let arn = given_resource(&emulator, kind, "tagged-read", None).await;

        let tagged = tag_resource(&emulator, &arn, &json!({"stage": "released"})).await;
        assert_eq!(
            tagged.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: expected TagResource served with no content, got {} {:?}",
            tagged.status,
            tagged.body
        );
        let described = emulator.call("GET", read_uri, None).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected the resource's own read served, got {} {:?}",
            described.status, described.body
        );
        assert_eq!(
            reported_tags(&described),
            expected_tags(Some(&json!({"stage": "released"}))),
            "case {case:?}: the resource's own read must report the written tag, got {:?}",
            described.member("Tags")
        );

        let untagged = untag_resource(&emulator, &arn, &["stage"]).await;
        assert_eq!(
            untagged.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: expected UntagResource served with no content, got {} {:?}",
            untagged.status,
            untagged.body
        );
        let described = emulator.call("GET", read_uri, None).await;
        assert!(
            reported_tags(&described).is_empty(),
            "case {case:?}: the removed key must be gone from the resource's own read, got {:?}",
            described.member("Tags")
        );
        assert!(
            tags_of(&emulator, &case, &arn).await.is_empty(),
            "case {case:?}: the removed key must be gone from the tag listing too"
        );
    }
}

/// A tag WRITE addressed at an ARN this account holds no resource under is refused exactly
/// as the tag READ is — 404, the tagging front door's `NotFoundException` identity, and the
/// tag plane's own fixed sentence — and it stores nothing: the ARN still holds no resource
/// afterwards.
#[tokio::test]
async fn a_write_addressing_no_stored_resource_is_refused_about_the_arn() {
    let emulator = Emulator::new();

    for kind in KINDS {
        let name = format!("{kind}-never-created");
        let arn = resource_arn(kind, &name);

        for (operation, refused) in [
            (
                "TagResource",
                tag_resource(&emulator, &arn, &json!({"stage": "released"})).await,
            ),
            (
                "UntagResource",
                untag_resource(&emulator, &arn, &["stage"]).await,
            ),
        ] {
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (404, Some("NotFoundException")),
                "case {operation} / {kind}: expected 404 {TAG_PLANE_NOT_FOUND} for {arn}, \
                 got {} {:?}",
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.error_message(),
                ADDRESSED_RESOURCE_MISSING_MESSAGE,
                "case {operation} / {kind}: unexpected refusal wording, got {:?}",
                refused.body
            );
        }

        // Nothing was stored for the ARN a write was refused for: the read still refuses it.
        let listed = list_tags(&emulator, &arn).await;
        assert_eq!(
            listed.status, 404,
            "case {kind}: a refused write must store nothing, got {} {:?}",
            listed.status, listed.body
        );
    }
}

/// The map a resource ends up holding is BOUNDED: the resultant set is held to the same
/// `MAX_TAGS_PER_RESOURCE` the model puts on one request's `TagMap`, so repeated writes of
/// new keys cannot grow it without end. A write that would take the resource past the bound
/// is refused on the member and stores nothing; a write that fills it exactly is served, and
/// re-valuing a key the resource already carries is served at the bound because it adds no
/// key.
#[tokio::test]
async fn the_resultant_tag_set_is_bounded_and_a_write_past_the_bound_stores_nothing() {
    use service_com_amazonaws_databrew_awsgluedatabrew::state::MAX_TAGS_PER_RESOURCE;

    let emulator = Emulator::new();
    let arn = given_resource(&emulator, "dataset", "bounded-tags", None).await;

    /// `count` numbered tag pairs, the key carrying its index so each one is a key of its
    /// own.
    fn numbered(from: usize, count: usize) -> Value {
        Value::Object(
            (from..from + count)
                .map(|index| (format!("key-{index}"), Value::String(format!("value-{index}"))))
                .collect(),
        )
    }

    // Filled to the bound in two writes, so the bound is on the RESULTANT set and not on
    // one request's map.
    let half = MAX_TAGS_PER_RESOURCE / 2;
    for (case, written) in [
        ("the first half", numbered(0, half)),
        (
            "the second half, filling the bound exactly",
            numbered(half, MAX_TAGS_PER_RESOURCE - half),
        ),
    ] {
        let tagged = tag_resource(&emulator, &arn, &written).await;
        assert_eq!(
            tagged.status,
            TAG_MUTATION_SUCCESS_STATUS,
            "case {case:?}: a write within the bound must be served, got {} {:?}",
            tagged.status,
            tagged.body
        );
    }
    let at_the_bound = tags_of(&emulator, "at the bound", &arn).await;
    assert_eq!(
        at_the_bound.len(),
        MAX_TAGS_PER_RESOURCE,
        "case \"at the bound\": expected {MAX_TAGS_PER_RESOURCE} tags, got {}",
        at_the_bound.len()
    );

    // One key past it: refused on the member, and the stored set is exactly what it was.
    for (case, written) in [
        ("one key past the bound", numbered(MAX_TAGS_PER_RESOURCE, 1)),
        (
            "several keys past the bound",
            numbered(MAX_TAGS_PER_RESOURCE, 7),
        ),
    ] {
        let refused = tag_resource(&emulator, &arn, &written).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected the member refused, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.error_message(),
            format!("Tags must not take the resource past {MAX_TAGS_PER_RESOURCE} tags."),
            "case {case:?}: unexpected refusal wording, got {:?}",
            refused.body
        );
        assert_eq!(
            tags_of(&emulator, case, &arn).await,
            at_the_bound,
            "case {case:?}: a refused write must store nothing"
        );
    }

    // Re-valuing keys the resource already carries adds none, so it is served at the bound.
    let revalued = tag_resource(&emulator, &arn, &json!({"key-0": "rewritten"})).await;
    assert_eq!(
        revalued.status,
        TAG_MUTATION_SUCCESS_STATUS,
        "case \"re-valuing a held key at the bound\": expected it served, got {} {:?}",
        revalued.status,
        revalued.body
    );
    let after = tags_of(&emulator, "re-valued at the bound", &arn).await;
    assert_eq!(
        (after.len(), after.get("key-0").map(String::as_str)),
        (MAX_TAGS_PER_RESOURCE, Some("rewritten")),
        "case \"re-valuing a held key at the bound\": expected the same count and the new \
         value, got {} and {:?}",
        after.len(),
        after.get("key-0")
    );

    // Room made by a removal is room a write may use again.
    let untagged = untag_resource(&emulator, &arn, &["key-1"]).await;
    assert_eq!(
        untagged.status,
        TAG_MUTATION_SUCCESS_STATUS,
        "case \"making room\": expected UntagResource served, got {} {:?}",
        untagged.status,
        untagged.body
    );
    let refilled = tag_resource(&emulator, &arn, &numbered(MAX_TAGS_PER_RESOURCE, 1)).await;
    assert_eq!(
        refilled.status,
        TAG_MUTATION_SUCCESS_STATUS,
        "case \"the room a removal made\": expected the write served, got {} {:?}",
        refilled.status,
        refilled.body
    );
    assert_eq!(
        tags_of(&emulator, "refilled", &arn).await.len(),
        MAX_TAGS_PER_RESOURCE,
        "case \"the room a removal made\": expected the set back at the bound"
    );
}
