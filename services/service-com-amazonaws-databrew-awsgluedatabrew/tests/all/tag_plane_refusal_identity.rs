// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a refusal the shared TAGGING front door answers carries THAT stack's
//! own not-found identity rather than the error shape this service's model declares. The
//! operations addressed by a resource ARN — the three this model binds at
//! `/tags/{ResourceArn}` (`smithy_query(query="operation",
//! operation="ListTagsForResource,TagResource,UntagResource")`) — answer an ARN this account
//! holds no resource under with HTTP 404 naming `NotFoundException` in both places a
//! `restJson1` failure names the shape: the `x-amzn-errortype` response header a client
//! resolves it from, and the body's `__type` discriminator. Every operation addressed by a
//! resource NAME keeps the modelled `ResourceNotFoundException` its own handler raised.
//!
//! That is the other half of the fact the tag plane's SENTENCE already states: its refusal is
//! one fixed sentence naming neither the kind nor the name the ARN carries, where a
//! name-addressed lookup states its kind and identifier.
//!
//! The table spans what the rule generalises over: every kind of resource a DataBrew ARN
//! addresses (dataset, job, project, recipe, ruleset, schedule) crossed with each of the three
//! operations that front door answers for, and both ways an ARN holds no resource (a name
//! nothing was created under, and a name held by a resource of another kind). The neighbours
//! that must NOT be restated are asserted beside it: the same missing resources read by NAME,
//! which keep the modelled shape, and the tag plane's OTHER refusal classes — a value that is
//! no DataBrew resource ARN, and a tag map past its modelled bound — which keep the validation
//! shape their renderer chose.

use serde_json::{json, Value};

use crate::databrew_harness::{job_outputs, s3_input, Emulator, Reply, ARN_PREFIX, ROLE_ARN};

/// The identity the tagging front door names, and the modelled shape it replaces — written
/// here as the literals this suite asserts, not read off the service, so a service that went
/// back to announcing the modelled shape fails these cases.
///
/// `NotFoundException` is the recorded identity of the shared tagging surface (no operation of
/// this model declares it: `smithy_query(query="operation",
/// operation="ListTagsForResource,TagResource,UntagResource")` lists `ResourceNotFoundException`
/// alone, with `httpError` 404), and `ResourceNotFoundException` is the shape that model
/// declares and that every NAME-addressed lookup of this service keeps.
const TAG_PLANE_NOT_FOUND: &str = "NotFoundException";

/// The modelled 404 shape — see [`TAG_PLANE_NOT_FOUND`].
const MODELLED_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The fixed sentence the tag plane refuses an ARN addressing no held resource with.
const ADDRESSED_RESOURCE_MISSING: &str = "Resource was not found";

/// Every kind of resource a DataBrew ARN addresses, as the resource-TYPE token its ARN
/// carries, paired with the path its own NAME-addressed read is bound at.
const KINDS: [(&str, &str); 6] = [
    ("dataset", "datasets"),
    ("job", "jobs"),
    ("project", "projects"),
    ("recipe", "recipes"),
    ("ruleset", "rulesets"),
    ("schedule", "schedules"),
];

/// The ARN of a DataBrew resource of `kind` named `name`, in this account and Region.
fn resource_arn(kind: &str, name: &str) -> String {
    format!("{ARN_PREFIX}{kind}/{name}")
}

/// The request path the tagging operations bind: `/tags/{ResourceArn}`, whose label is
/// non-greedy, so the ARN travels as one percent-encoded path segment.
fn tags_path(arn: &str) -> String {
    format!("/tags/{}", arn.replace('/', "%2F"))
}

/// One call of each operation the tag plane fronts, against `arn`.
async fn tag_plane_calls(emulator: &Emulator, arn: &str) -> Vec<(&'static str, Reply)> {
    let listed = emulator.call("GET", &tags_path(arn), None).await;
    let tagged = emulator
        .call(
            "POST",
            &tags_path(arn),
            Some(json!({ "Tags": {"stage": "released"} })),
        )
        .await;
    let untagged = emulator
        .call("DELETE", &format!("{}?tagKeys=stage", tags_path(arn)), None)
        .await;
    vec![
        ("ListTagsForResource", listed),
        ("TagResource", tagged),
        ("UntagResource", untagged),
    ]
}

/// The shape a reply names in its body's `__type` discriminator, or `""` when it names none.
fn body_shape(reply: &Reply) -> String {
    reply.text("__type")
}

/// Create one resource through its own create, asserting it was served.
async fn created(emulator: &Emulator, case: &str, path: &str, body: Value) {
    let answered = emulator.call("POST", path, Some(body)).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: the resource must be created, got {} {:?}",
        answered.status, answered.body
    );
}

/// The `Name` of a plain dataset created for `name`, which the kinds that resolve a dataset
/// address.
async fn given_dataset(emulator: &Emulator, name: &str) -> String {
    let dataset = format!("{name}-ds");
    created(
        emulator,
        &dataset,
        "/datasets",
        json!({"Name": dataset, "Input": s3_input("orders.csv"), "Format": "CSV"}),
    )
    .await;
    dataset
}

/// The `Name` of a plain recipe created for `name`.
async fn given_recipe(emulator: &Emulator, name: &str) -> String {
    let recipe = format!("{name}-rc");
    created(
        emulator,
        &recipe,
        "/recipes",
        json!({
            "Name": recipe,
            "Steps": [{"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "name"}}}],
        }),
    )
    .await;
    recipe
}

/// The `Name` of a plain recipe job created for `name`, which a schedule addresses.
async fn given_job(emulator: &Emulator, name: &str) -> String {
    let job = format!("{name}-job");
    created(
        emulator,
        &job,
        "/recipeJobs",
        json!({"Name": job, "RoleArn": ROLE_ARN, "Outputs": job_outputs("out/")}),
    )
    .await;
    job
}

/// Create one resource of `kind` under `name`, together with whatever that kind resolves, so
/// a row can address a name the account really holds — of the wrong kind.
async fn given_resource(emulator: &Emulator, kind: &str, name: &str) {
    match kind {
        "dataset" => {
            created(
                emulator,
                name,
                "/datasets",
                json!({"Name": name, "Input": s3_input("orders.csv"), "Format": "CSV"}),
            )
            .await;
        }
        "job" => {
            created(
                emulator,
                name,
                "/recipeJobs",
                json!({"Name": name, "RoleArn": ROLE_ARN, "Outputs": job_outputs("out/")}),
            )
            .await;
        }
        "project" => {
            let dataset = given_dataset(emulator, name).await;
            let recipe = given_recipe(emulator, name).await;
            created(
                emulator,
                name,
                "/projects",
                json!({
                    "Name": name,
                    "DatasetName": dataset,
                    "RecipeName": recipe,
                    "RoleArn": ROLE_ARN,
                }),
            )
            .await;
        }
        "recipe" => {
            created(
                emulator,
                name,
                "/recipes",
                json!({
                    "Name": name,
                    "Steps": [{"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "name"}}}],
                }),
            )
            .await;
        }
        "ruleset" => {
            let dataset = given_dataset(emulator, name).await;
            created(
                emulator,
                name,
                "/rulesets",
                json!({
                    "Name": name,
                    "TargetArn": resource_arn("dataset", &dataset),
                    "Rules": [{
                        "Name": "not null",
                        "CheckExpression": ":col1 is not null",
                        "SubstitutionMap": {":col1": "`orders`"},
                    }],
                }),
            )
            .await;
        }
        "schedule" => {
            let job = given_job(emulator, name).await;
            created(
                emulator,
                name,
                "/schedules",
                json!({"Name": name, "CronExpression": "cron(0 12 * * ? *)", "JobNames": [job]}),
            )
            .await;
        }
        other => panic!("no such DataBrew kind: {other}"),
    }
}

/// Every operation the tag plane fronts answers an ARN this account holds no resource under
/// with the front door's own identity — in the header a client resolves the shape from and in
/// the body alike — while the sentence and the status stay the tag plane's own.
#[tokio::test]
async fn a_tag_plane_miss_names_the_front_doors_own_identity() {
    let emulator = Emulator::new();
    // The two identities are different names, or this suite would assert nothing.
    assert_ne!(
        TAG_PLANE_NOT_FOUND, MODELLED_RESOURCE_NOT_FOUND,
        "the front door's identity must differ from the modelled shape"
    );
    // One stored resource per kind, so the "another kind holds this name" rows address a name
    // the account really holds.
    let held = "shared-name";
    for (kind, _) in KINDS {
        given_resource(&emulator, kind, &format!("{kind}-{held}")).await;
    }

    for (kind, _) in KINDS {
        let absent = format!("{kind}-nothing-here");
        let (other_kind, _) = KINDS
            .iter()
            .copied()
            .find(|(candidate, _)| *candidate != kind)
            .expect("the table holds more than one kind");
        let wrong_kind = format!("{other_kind}-{held}");

        for name in [&absent, &wrong_kind] {
            let arn = resource_arn(kind, name);
            for (operation, refused) in tag_plane_calls(&emulator, &arn).await {
                let case = format!("{operation} / {kind} / {name}");
                assert_eq!(
                    (refused.status, refused.error_type.as_deref()),
                    (404, Some(TAG_PLANE_NOT_FOUND)),
                    "case {case:?}: expected 404 {TAG_PLANE_NOT_FOUND} for {arn}, got {} {:?}",
                    refused.status,
                    refused.body
                );
                assert_eq!(
                    body_shape(&refused),
                    TAG_PLANE_NOT_FOUND,
                    "case {case:?}: the body must name the same shape as the header, got {:?}",
                    refused.body
                );
                assert_eq!(
                    refused.error_message(),
                    ADDRESSED_RESOURCE_MISSING,
                    "case {case:?}: the sentence must survive the restatement, got {:?}",
                    refused.body
                );
            }
        }
    }
}

/// The same missing resources read by NAME keep the MODELLED shape: the front door's identity
/// reaches the ARN-addressed operations and nothing else.
#[tokio::test]
async fn a_name_addressed_miss_keeps_the_modelled_shape() {
    let emulator = Emulator::new();

    for (kind, collection) in KINDS {
        let name = format!("{kind}-nothing-here");
        // A recipe is addressed by a (name, version) pair, so its read carries the version the
        // other kinds' reads have no counterpart for.
        let uri = match kind {
            "recipe" => format!("/{collection}/{name}?recipeVersion=LATEST_WORKING"),
            _ => format!("/{collection}/{name}"),
        };
        let refused = emulator.call("GET", &uri, None).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (404, Some(MODELLED_RESOURCE_NOT_FOUND)),
            "case {kind:?}: a name-addressed read keeps the modelled shape, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            body_shape(&refused),
            MODELLED_RESOURCE_NOT_FOUND,
            "case {kind:?}: the body must name the modelled shape too, got {:?}",
            refused.body
        );
        assert_ne!(
            refused.error_message(),
            ADDRESSED_RESOURCE_MISSING,
            "case {kind:?}: a name-addressed miss states its own sentence, got {:?}",
            refused.error_message()
        );
    }
}

/// The tag plane's OTHER refusal classes are untouched: a value that addresses no DataBrew
/// resource at all is still the validation shape, and so is a tag map past its modelled bound.
#[tokio::test]
async fn the_other_tag_plane_refusals_keep_the_shape_their_renderer_chose() {
    let emulator = Emulator::new();

    for (case, value) in [
        ("another vendor's ARN", "arn:aws:s3:::brew-bucket"),
        (
            "a resource type DataBrew mints none of",
            "arn:aws:databrew:us-east-1:000000000000:workspace/anything",
        ),
        ("a value that is no ARN at all", "not-an-arn-at-all-padding"),
    ] {
        for (operation, refused) in tag_plane_calls(&emulator, value).await {
            assert_eq!(
                (refused.status, refused.error_type.as_deref()),
                (400, Some("ValidationException")),
                "case {operation} / {case:?}: expected the member refused, got {} {:?}",
                refused.status,
                refused.body
            );
        }
    }

    // A write past the resultant-set bound is refused on the member, not by the front door.
    let dataset = "bounded-tags";
    given_resource(&emulator, "dataset", dataset).await;
    let arn = resource_arn("dataset", dataset);
    let written: serde_json::Map<String, Value> = (0..=service_com_amazonaws_databrew_awsgluedatabrew::state::MAX_TAGS_PER_RESOURCE)
        .map(|index| (format!("key-{index}"), Value::String("value".to_string())))
        .collect();
    let refused = emulator
        .call(
            "POST",
            &tags_path(&arn),
            Some(json!({ "Tags": Value::Object(written) })),
        )
        .await;
    assert_eq!(
        (refused.status, refused.error_type.as_deref()),
        (400, Some("ValidationException")),
        "case \"a tag map past the bound\": expected the member refused, got {} {:?}",
        refused.status,
        refused.body
    );
}
