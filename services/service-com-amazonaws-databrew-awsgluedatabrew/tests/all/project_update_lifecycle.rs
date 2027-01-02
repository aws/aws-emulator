// SPDX-License-Identifier: CC0-1.0

//! The project lifecycle a client drives through IaC: `CreateProject` -> `UpdateProject` ->
//! `DescribeProject`/`ListProjects`, over the real wire path.
//!
//! THE RULE UNDER TEST: `UpdateProject` is the PUT that carries a project's changeable
//! definition (`smithy_query(query="operation", operation="UpdateProject")` — `PUT
//! /projects/{Name}` answering 200, `RoleArn` required and `Sample` optional, errors
//! `{ResourceNotFoundException 404, ValidationException 400}`), so it applies those members
//! onto the stored project, stamps its `LastModifiedDate`/`LastModifiedBy`, answers the
//! `Name` it updated together with that instant, and leaves every member it carries none of
//! — the dataset acted upon, the recipe developed, the tags, the ARN and the create pair —
//! exactly as the create wrote them. A name this account holds no project under is refused
//! 404 `ResourceNotFoundException` and writes nothing.
//!
//! The table spans what the rule generalises over rather than one recorded request: every
//! shape a `Sample` can take (absent, each `SampleType`, each published `SampleSize` bound
//! and a size inside the range), a role the update re-points the project at, and how many
//! updates the project has had — an update being idempotent in the definition it writes.

use serde_json::{json, Value};

use crate::databrew_harness::{
    create_project, describe_project, label, seed_dataset_and_recipe, Emulator, Reply, ARN_PREFIX,
    CALLER_PRINCIPAL, ROLE_ARN,
};

/// The role an update re-points a project at, distinct from the one the create carried so a
/// read still serving the created value is a lost update.
const UPDATED_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/brew-v2";

/// `UpdateProject`: `PUT /projects/{Name}`, carrying the members the case asks for, so an
/// omitted `Sample` is genuinely absent from the request.
async fn update_project(
    emulator: &Emulator,
    name: &str,
    role_arn: &str,
    sample: Option<&Value>,
) -> Reply {
    let mut body = json!({"RoleArn": role_arn});
    if let Some(sample) = sample {
        body["Sample"] = sample.clone();
    }
    emulator
        .call("PUT", &format!("/projects/{}", label(name)), Some(body))
        .await
}

/// `ListProjects`: `GET /projects`, answering the one project named `name`.
async fn listed_project(emulator: &Emulator, name: &str) -> Value {
    let listed = emulator.call("GET", "/projects", None).await;
    assert_eq!(
        listed.status, 200,
        "ListProjects must be served, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["Projects"]
        .as_array()
        .and_then(|projects| {
            projects
                .iter()
                .find(|project| project["Name"].as_str() == Some(name))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// One row of the update table: the `Sample` the request carries (`None` meaning the member
/// is absent) and the sample the project reads with afterwards.
///
/// `SampleType` is one of `FIRST_N`, `LAST_N` and `RANDOM`, `SampleSize` ranges 1..5000
/// (model: `smithy_query(query="shape", shape="Sample,SampleType,SampleSize")`), and an
/// unspecified sample "consists of the first 500 rows from the dataset" (model:
/// `Project$Sample`) — which is the documented default the first rows expect back.
fn sample_rows() -> Vec<(&'static str, Option<Value>, Value)> {
    vec![
        (
            "FIRST_N inside the published range",
            Some(json!({"Size": 42, "Type": "FIRST_N"})),
            json!({"Size": 42, "Type": "FIRST_N"}),
        ),
        (
            "LAST_N at the smallest published size",
            Some(json!({"Size": 1, "Type": "LAST_N"})),
            json!({"Size": 1, "Type": "LAST_N"}),
        ),
        (
            "RANDOM at the largest published size",
            Some(json!({"Size": 5000, "Type": "RANDOM"})),
            json!({"Size": 5000, "Type": "RANDOM"}),
        ),
        (
            "a Type with no Size: the documented default size",
            Some(json!({"Type": "RANDOM"})),
            json!({"Size": 500, "Type": "RANDOM"}),
        ),
        (
            "no Sample member at all: the documented default sample",
            None,
            json!({"Size": 500, "Type": "FIRST_N"}),
        ),
    ]
}

/// An update applies the `RoleArn` and `Sample` it carries onto the stored project, and a
/// later read — by name and in the listing — serves what it wrote, whatever shape the sample
/// takes and however many updates the project has had.
#[tokio::test]
async fn an_update_replaces_the_projects_role_and_sample() {
    let emulator = Emulator::new();
    let (dataset, recipe) = seed_dataset_and_recipe(&emulator, "updated").await;
    let name = "updated-project";
    let tags = json!({"team": "data"});
    let created = create_project(
        &emulator,
        json!({
            "Name": name,
            "DatasetName": dataset,
            "RecipeName": recipe,
            "RoleArn": ROLE_ARN,
            "Sample": {"Size": 7, "Type": "FIRST_N"},
            "Tags": tags,
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the project under test must be created, got {} {:?}",
        created.status, created.body
    );

    // Successive updates on ONE project: each row is applied on top of the previous one, so
    // the row's definition is what the project holds whatever it held before.
    for (case, sample, expected_sample) in sample_rows() {
        let role = if sample.is_some() {
            UPDATED_ROLE_ARN
        } else {
            ROLE_ARN
        };
        let updated = update_project(&emulator, name, role, sample.as_ref()).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected UpdateProject to answer 200, got {} {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.text("Name"),
            name,
            "case {case:?}: the update must echo the project it updated, got {:?}",
            updated.body
        );
        let answered_instant = updated.body["LastModifiedDate"].as_f64().unwrap_or_default();
        assert!(
            answered_instant > 0.0,
            "case {case:?}: the update must answer the instant it stamped, got {:?}",
            updated.body["LastModifiedDate"]
        );

        let described = describe_project(&emulator, name).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: the updated project must resolve, got {} {:?}",
            described.status, described.body
        );
        assert_eq!(
            described.member("Sample"),
            expected_sample,
            "case {case:?}: expected Sample {expected_sample:?}, got {:?}",
            described.body["Sample"]
        );
        assert_eq!(
            described.text("RoleArn"),
            role,
            "case {case:?}: expected the updated RoleArn back, got {:?}",
            described.body["RoleArn"]
        );
        // The instant the update answered is the modification the read reports, so a client
        // holding the answer and a client reading the project agree about it.
        assert_eq!(
            described.body["LastModifiedDate"].as_f64().unwrap_or_default(),
            answered_instant,
            "case {case:?}: the read must report the instant the update answered, got {:?}",
            described.body["LastModifiedDate"]
        );
        assert_eq!(
            described.text("LastModifiedBy"),
            CALLER_PRINCIPAL,
            "case {case:?}: the project must name the updating principal, got {:?}",
            described.body["LastModifiedBy"]
        );
        // The members this request carries none of are not the update's to change.
        assert_eq!(
            (
                described.text("DatasetName"),
                described.text("RecipeName"),
                described.member("Tags"),
                described.text("ResourceArn"),
                described.text("CreatedBy"),
            ),
            (
                dataset.clone(),
                recipe.clone(),
                json!({"team": "data"}),
                format!("{ARN_PREFIX}project/{name}"),
                CALLER_PRINCIPAL.to_string(),
            ),
            "case {case:?}: the update must leave the created members alone, got {:?}",
            described.body
        );
        assert!(
            described.body["CreateDate"].as_f64().unwrap_or_default() > 0.0,
            "case {case:?}: the project must still carry its create instant, got {:?}",
            described.body["CreateDate"]
        );

        // A listing reports the same project a read by name does.
        let listed = listed_project(&emulator, name).await;
        assert_eq!(
            (
                listed.get("Sample").cloned().unwrap_or(Value::Null),
                listed.get("RoleArn").cloned().unwrap_or(Value::Null),
            ),
            (expected_sample.clone(), json!(role)),
            "case {case:?}: the listing must report what the read does, got {listed:?}"
        );

        // Repeating the same update is idempotent: the definition it writes does not depend
        // on the definition it replaced.
        let repeated = update_project(&emulator, name, role, sample.as_ref()).await;
        assert_eq!(
            repeated.status, 200,
            "case {case:?}: the repeated update must answer 200, got {} {:?}",
            repeated.status, repeated.body
        );
        assert_eq!(
            describe_project(&emulator, name).await.member("Sample"),
            expected_sample,
            "case {case:?}: the repeated update must write the same definition"
        );
    }
}

/// An update of a project this account holds none of is 404 `ResourceNotFoundException`
/// naming the project that was looked up — in DataBrew's project sentence, the one every
/// project lookup states — and writes nothing.
#[tokio::test]
async fn updating_a_project_nobody_created_is_refused() {
    let emulator = Emulator::new();

    // The rows differ along the form of the name the request addressed: every one of them
    // names no stored project, so every one of them is the same miss.
    for (case, name) in [
        ("a plain name", "ghost"),
        ("a name with a space", "a ghost with a space"),
        ("a single-character name", "g"),
        ("a name outside the documented character set", "under_score"),
    ] {
        let refused = update_project(&emulator, name, ROLE_ARN, None).await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (404, Some("ResourceNotFoundException")),
            "case {case:?} ({name:?}): expected 404 ResourceNotFoundException, got {} {:?}",
            refused.status,
            refused.body
        );
        let expected = format!("The project {name} wasn't found.");
        assert_eq!(
            refused.error_message(),
            expected,
            "case {case:?} ({name:?}): expected {expected:?}, got {:?}",
            refused.error_message()
        );
        assert_eq!(
            describe_project(&emulator, name).await.status,
            404,
            "case {case:?} ({name:?}): the refused update must write nothing"
        );
    }

    // An update addresses ONE project: a sibling this account does hold is untouched by the
    // refused calls above and by an update of the other sibling.
    let (dataset, left_recipe) = seed_dataset_and_recipe(&emulator, "left").await;
    let (_, right_recipe) = seed_dataset_and_recipe(&emulator, "right").await;
    for (name, recipe) in [("left", &left_recipe), ("right", &right_recipe)] {
        assert_eq!(
            create_project(
                &emulator,
                json!({
                    "Name": name,
                    "DatasetName": dataset,
                    "RecipeName": recipe,
                    "RoleArn": ROLE_ARN,
                    "Sample": {"Size": 3, "Type": "LAST_N"},
                }),
            )
            .await
            .status,
            200,
            "case \"two siblings\": project {name} must be created"
        );
    }
    assert_eq!(
        update_project(
            &emulator,
            "left",
            UPDATED_ROLE_ARN,
            Some(&json!({"Size": 11, "Type": "RANDOM"})),
        )
        .await
        .status,
        200,
        "case \"two siblings\": the update of project left must answer 200"
    );
    let sibling = describe_project(&emulator, "right").await;
    assert_eq!(
        (sibling.member("Sample"), sibling.text("RoleArn")),
        (json!({"Size": 3, "Type": "LAST_N"}), ROLE_ARN.to_string()),
        "case \"two siblings\": project right keeps its definition, got {:?}",
        sibling.body
    );
    assert!(
        sibling.is_absent("LastModifiedBy"),
        "case \"two siblings\": project right was never updated, so it reports no \
         LastModifiedBy, got {:?}",
        sibling.body["LastModifiedBy"]
    );
}

/// A sample size outside the published range is refused, and the refused update leaves the
/// stored project exactly as it was.
///
/// Source: `SampleSize` ranges 1..5000 (model: `smithy_query(query="shape",
/// shape="SampleSize")`), so each bound is tried one value past it, beside the bounds
/// themselves which [`an_update_replaces_the_projects_role_and_sample`] accepts.
#[tokio::test]
async fn a_sample_size_outside_the_published_range_is_refused_by_the_update() {
    let emulator = Emulator::new();
    let (dataset, recipe) = seed_dataset_and_recipe(&emulator, "bounds").await;
    let name = "bounded-project";
    assert_eq!(
        create_project(
            &emulator,
            json!({
                "Name": name,
                "DatasetName": dataset,
                "RecipeName": recipe,
                "RoleArn": ROLE_ARN,
                "Sample": {"Size": 9, "Type": "FIRST_N"},
            }),
        )
        .await
        .status,
        200,
        "the project under test must be created"
    );

    for (case, size) in [("below the minimum", 0), ("above the maximum", 5001)] {
        let refused = update_project(
            &emulator,
            name,
            UPDATED_ROLE_ARN,
            Some(&json!({"Size": size, "Type": "FIRST_N"})),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?} (Size {size}): expected 400, got {} {:?}",
            refused.status, refused.body
        );
        let described = describe_project(&emulator, name).await;
        assert_eq!(
            (described.member("Sample"), described.text("RoleArn")),
            (json!({"Size": 9, "Type": "FIRST_N"}), ROLE_ARN.to_string()),
            "case {case:?}: the refused update must write nothing, got {:?}",
            described.body
        );
        assert!(
            described.is_absent("LastModifiedDate"),
            "case {case:?}: a refused update stamps no modification, got {:?}",
            described.body["LastModifiedDate"]
        );
    }
}
