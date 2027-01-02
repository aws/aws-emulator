// SPDX-License-Identifier: CC0-1.0

//! THE RULE UNDER TEST: a recipe STEP answers its `ConditionExpressions` on every read, and
//! a step written with no conditions answers the EMPTY list rather than omitting the member.
//!
//! `RecipeStep$ConditionExpressions` is "one or more conditions that must be met for the
//! recipe step to succeed" (`smithy_query(query="shape", shape="RecipeStep")`), a
//! `ConditionExpressionList` that is optional on a WRITE — `CreateRecipe`, `UpdateRecipe` and
//! a session action may all state a step without it — while the conditions a stored step
//! carries are a list, whose value for such a step is the empty one. So every read of that
//! step reports the member: `DescribeRecipe`, `ListRecipes` and `ListRecipeVersions` each
//! serve the stored step as it stands, which is what keeps them from drifting apart.
//!
//! The rows span what the rule generalises over: how the step came to be stored (a create, a
//! whole-definition update, a session action's append, and the copy a publish freezes), how
//! many steps the definition holds, whether the step's action carries `Parameters`, and
//! whether the step states no conditions, one, or several — the last of which must come back
//! as it was written rather than as an empty list.

use serde_json::{json, Value};

use crate::databrew_harness::{answered_steps, label, Emulator, Reply, ROLE_ARN};

/// The alias naming the version development continues on (model: `Recipe$RecipeVersion`).
const LATEST_WORKING: &str = "LATEST_WORKING";

/// `CreateRecipe`: `POST /recipes`.
async fn create_recipe(emulator: &Emulator, name: &str, steps: &Value) -> Reply {
    emulator
        .call(
            "POST",
            "/recipes",
            Some(json!({"Name": name, "Steps": steps.clone()})),
        )
        .await
}

/// `UpdateRecipe`: `PUT /recipes/{Name}`, replacing the draft's whole definition.
async fn update_recipe(emulator: &Emulator, name: &str, steps: &Value) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/recipes/{}", label(name)),
            Some(json!({"Steps": steps.clone()})),
        )
        .await
}

/// `DescribeRecipe` of one version: `GET /recipes/{Name}?recipeVersion=…`.
async fn describe_recipe(emulator: &Emulator, name: &str, version: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/recipes/{}?recipeVersion={version}", label(name)),
            None,
        )
        .await
}

/// The `Steps` `ListRecipes` reports for `name` at the version `query` addresses.
async fn listed_steps(emulator: &Emulator, query: &str, name: &str) -> Value {
    let listed = emulator.call("GET", &format!("/recipes{query}"), None).await;
    assert_eq!(
        listed.status, 200,
        "ListRecipes must be served, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["Recipes"]
        .as_array()
        .and_then(|recipes| {
            recipes
                .iter()
                .find(|recipe| recipe["Name"].as_str() == Some(name))
                .map(|recipe| recipe["Steps"].clone())
        })
        .unwrap_or(Value::Null)
}

/// The `Steps` `ListRecipeVersions` reports for the version `version` of `name`.
async fn listed_version_steps(emulator: &Emulator, name: &str, version: &str) -> Value {
    let listed = emulator
        .call(
            "GET",
            &format!("/recipeVersions?name={}", label(name)),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "ListRecipeVersions must be served, got {} {:?}",
        listed.status, listed.body
    );
    listed.body["Recipes"]
        .as_array()
        .and_then(|recipes| {
            recipes
                .iter()
                .find(|recipe| recipe["RecipeVersion"].as_str() == Some(version))
                .map(|recipe| recipe["Steps"].clone())
        })
        .unwrap_or(Value::Null)
}

/// Every shape a step list takes, as the WRITE states it: the member absent on one step, on
/// every step, present and empty, and carrying one and several conditions. The `Operation`
/// and `Condition` values satisfy the modelled `^[A-Z\_]+$` pattern.
fn step_shapes() -> Vec<(&'static str, Value)> {
    vec![
        (
            "one step stating no conditions",
            json!([{"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "col1"}}}]),
        ),
        (
            "one step whose action carries no parameters and no conditions",
            json!([{"Action": {"Operation": "DELETE"}}]),
        ),
        (
            "several steps, none of them stating conditions",
            json!([
                {"Action": {"Operation": "RENAME", "Parameters": {"sourceColumn": "id", "targetColumn": "orderId"}}},
                {"Action": {"Operation": "LOWER_CASE", "Parameters": {"sourceColumn": "city"}}}
            ]),
        ),
        (
            "a step stating the member as the empty list",
            json!([{
                "Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "col1"}},
                "ConditionExpressions": []
            }]),
        ),
        (
            "a step stating one condition",
            json!([{
                "Action": {"Operation": "REMOVE_VALUES", "Parameters": {"sourceColumn": "status"}},
                "ConditionExpressions": [{"Condition": "IS", "Value": "cancelled", "TargetColumn": "status"}]
            }]),
        ),
        (
            "a step stating several conditions",
            json!([{
                "Action": {"Operation": "REMOVE_VALUES", "Parameters": {"sourceColumn": "status"}},
                "ConditionExpressions": [
                    {"Condition": "IS", "Value": "cancelled", "TargetColumn": "status"},
                    {"Condition": "IS_NOT", "TargetColumn": "status"}
                ]
            }]),
        ),
        (
            "a definition mixing steps with and without conditions",
            json!([
                {"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "col1"}}},
                {
                    "Action": {"Operation": "REMOVE_VALUES", "Parameters": {"sourceColumn": "status"}},
                    "ConditionExpressions": [{"Condition": "IS", "Value": "cancelled", "TargetColumn": "status"}]
                },
                {"Action": {"Operation": "DELETE"}}
            ]),
        ),
        ("no steps at all", json!([])),
    ]
}

/// Every read of a stored step reports its `ConditionExpressions` — the list the write
/// stated, which is the empty list for a step that stated none — whether the step reached
/// the store through a create, an update or a publish, and whichever read serves it.
#[tokio::test]
async fn every_read_of_a_step_reports_its_condition_expressions() {
    let emulator = Emulator::new();

    for (index, (case, written)) in step_shapes().into_iter().enumerate() {
        let name = format!("conditions-{index}");
        let expected = answered_steps(&written);

        // How the step reached the store: the create, then the whole-definition update,
        // which writes the same definition a second way.
        let created = create_recipe(&emulator, &name, &written).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the recipe under test must be created, got {} {:?}",
            created.status, created.body
        );
        for (origin, written_by_update) in [("a create", false), ("an update", true)] {
            if written_by_update {
                let updated = update_recipe(&emulator, &name, &written).await;
                assert_eq!(
                    updated.status, 200,
                    "case {case:?} / {origin}: the update must answer 200, got {} {:?}",
                    updated.status, updated.body
                );
            }

            let described = describe_recipe(&emulator, &name, LATEST_WORKING).await;
            assert_eq!(
                described.status, 200,
                "case {case:?} / {origin}: the draft must resolve, got {} {:?}",
                described.status, described.body
            );
            assert_eq!(
                described.member("Steps"),
                expected,
                "case {case:?} / {origin}: expected DescribeRecipe to answer {expected:?}, \
                 got {:?}",
                described.body["Steps"]
            );
            assert_eq!(
                listed_steps(&emulator, "?recipeVersion=LATEST_WORKING", &name).await,
                expected,
                "case {case:?} / {origin}: ListRecipes must report what the read does"
            );
        }

        // The copy a publish freezes, and the listings of it: a frozen version reports the
        // same steps the draft it was frozen from did.
        let published = emulator
            .call(
                "POST",
                &format!("/recipes/{}/publishRecipe", label(&name)),
                Some(json!({})),
            )
            .await;
        assert_eq!(
            published.status, 200,
            "case {case:?}: the publish must answer 200, got {} {:?}",
            published.status, published.body
        );
        let frozen = describe_recipe(&emulator, &name, "1.0").await;
        assert_eq!(
            frozen.member("Steps"),
            expected,
            "case {case:?}: the frozen version must report {expected:?}, got {:?}",
            frozen.body["Steps"]
        );
        assert_eq!(
            listed_version_steps(&emulator, &name, "1.0").await,
            expected,
            "case {case:?}: ListRecipeVersions must report what the read does"
        );
        assert_eq!(
            listed_steps(&emulator, "", &name).await,
            expected,
            "case {case:?}: the latest-published listing must report what the read does"
        );
    }
}

/// A step a session ACTION appended reads like a step a write carried: the action states no
/// conditions, so the appended step answers the empty list, and the steps already on the
/// draft keep the conditions they were written with.
#[tokio::test]
async fn a_step_appended_by_a_session_action_reports_the_empty_condition_list() {
    let emulator = Emulator::new();

    let dataset = "session-ds";
    assert_eq!(
        emulator
            .call(
                "POST",
                "/datasets",
                Some(json!({
                    "Name": dataset,
                    "Input": {"S3InputDefinition": {"Bucket": "brew-bucket", "Key": "orders.csv"}},
                    "Format": "CSV",
                })),
            )
            .await
            .status,
        200,
        "the dataset the session reads must be created"
    );
    let recipe = "session-recipe";
    let seeded = json!([{
        "Action": {"Operation": "REMOVE_VALUES", "Parameters": {"sourceColumn": "status"}},
        "ConditionExpressions": [{"Condition": "IS", "Value": "cancelled", "TargetColumn": "status"}]
    }]);
    assert_eq!(
        create_recipe(&emulator, recipe, &seeded).await.status,
        200,
        "the recipe the session develops must be created"
    );
    let project = "session-project";
    assert_eq!(
        emulator
            .call(
                "POST",
                "/projects",
                Some(json!({
                    "Name": project,
                    "DatasetName": dataset,
                    "RecipeName": recipe,
                    "RoleArn": ROLE_ARN,
                })),
            )
            .await
            .status,
        200,
        "the project the session is opened on must be created"
    );
    let session = emulator
        .call(
            "PUT",
            &format!("/projects/{}/startProjectSession", label(project)),
            Some(json!({})),
        )
        .await;
    assert_eq!(
        session.status, 200,
        "the session must be started, got {} {:?}",
        session.status, session.body
    );

    let appended = emulator
        .call(
            "PUT",
            &format!("/projects/{}/sendProjectSessionAction", label(project)),
            Some(json!({
                "RecipeStep": {
                    "Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "col1"}},
                },
            })),
        )
        .await;
    assert_eq!(
        appended.status, 200,
        "the session action must be served, got {} {:?}",
        appended.status, appended.body
    );

    let expected = answered_steps(&json!([
        {
            "Action": {"Operation": "REMOVE_VALUES", "Parameters": {"sourceColumn": "status"}},
            "ConditionExpressions": [{"Condition": "IS", "Value": "cancelled", "TargetColumn": "status"}]
        },
        {"Action": {"Operation": "UPPER_CASE", "Parameters": {"sourceColumn": "col1"}}}
    ]));
    let draft = describe_recipe(&emulator, recipe, LATEST_WORKING).await;
    assert_eq!(
        draft.member("Steps"),
        expected,
        "case \"a step appended by a session action\": expected {expected:?}, got {:?}",
        draft.body["Steps"]
    );
}
