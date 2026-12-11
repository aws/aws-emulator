// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what an `Update*` call of this service LEAVES STORED.
//!
//! The rule under test, over the four resources whose update is addressed at one resource of
//! a farm:
//!
//! * an update is a PATCH of the stored resource — every member the request carries replaces
//!   what the resource held for it, every member it leaves out keeps the resource's own
//!   value, and a list member is replaced by what the patch leaves it holding rather than
//!   merged into the old one;
//! * applying it stamps the resource: the read that follows reports `updatedAt` (modeled
//!   `@timestampFormat("date-time")`) as the moment the change was made and `updatedBy` as
//!   the principal that made it;
//! * a request refused for a value the resource may not carry changes nothing at all, and
//!   the resource reports no update.
//!
//! The harness (`Emulator`) is the one every other suite in this target drives the service
//! with, so these tests go through routing, deserialization, constraint validation, the
//! handler and serialization, exactly as the router does in production.

use serde_json::{json, Value};

use crate::farm_queue_job::{assert_update_recorded, caller, error_code, string_at, Emulator};

/// Every value of the modeled `StorageProfileOperatingSystemFamily`, from
/// `smithy_query(query="shape", shape="StorageProfileOperatingSystemFamily")`:
/// `WINDOWS`, `LINUX`, `MACOS`.
const OS_FAMILIES: [&str; 3] = ["WINDOWS", "LINUX", "MACOS"];

/// Modeled `@range` bounds of `MaxCount`, the target of a limit's `maxCount`
/// (`range -1..2147483647`), and the one value in that range a limit may not carry.
const MIN_MAX_COUNT: i64 = -1;
const MAX_MAX_COUNT: i64 = 2_147_483_647;
const FORBIDDEN_MAX_COUNT: i64 = 0;

/// Modeled `@range` bounds of `Priority`, the target of a queue environment's `priority`
/// (`range 0..10000`), from
/// `smithy_query(query="operation", operation="UpdateQueueEnvironment")`.
const MIN_PRIORITY: i64 = 0;
const MAX_PRIORITY: i64 = 10_000;

/// Assert that `document` dates an update and names the calling principal as its author.
///
/// The assertion itself is the one every suite of this target shares
/// ([`assert_update_recorded`]); here the principal is always the caller, because every
/// change these tests make is one a call asked for.
fn assert_stamped(case: &str, what: &str, document: &Value) {
    assert_update_recorded(case, what, document, &caller());
}

/// Assert that `document` reports no update at all, as a resource nothing has changed does.
fn assert_unstamped(case: &str, document: &Value) {
    assert!(
        document.get("updatedAt").is_none() && document.get("updatedBy").is_none(),
        "case {case:?}: expected no update members before an update, got {document}"
    );
}

/// What a read reports for `member` after a patch that may or may not have carried it.
///
/// A member the patch carried is expected at the patch's own value; one it left out is
/// expected at the value the create stored.
fn expected(patch: &Value, created: &Value, member: &str) -> Option<Value> {
    patch
        .get(member)
        .or_else(|| created.get(member))
        .cloned()
}

#[tokio::test]
async fn update_farm_persists_the_members_it_carries_and_stamps_the_farm() {
    let emulator = Emulator::new();

    // The rule's rows differ along which member the patch moves and along the value it moves
    // to: an emptied and a filled description, the cost scale factor at both published ends
    // of its modeled `range 0..100` and inside it, every member at once, and a patch that
    // carries no member at all.
    let cases: Vec<(&str, Value)> = vec![
        ("no member at all", json!({})),
        ("displayName", json!({"displayName": "Renamed render farm"})),
        ("description", json!({"description": "renamed render farm"})),
        ("description emptied", json!({"description": ""})),
        (
            "costScaleFactor at the bottom of the range",
            json!({"costScaleFactor": 0.0}),
        ),
        (
            "costScaleFactor mid range",
            json!({"costScaleFactor": 1.5}),
        ),
        (
            "costScaleFactor at the top of the range",
            json!({"costScaleFactor": 100.0}),
        ),
        (
            "every member at once",
            json!({
                "displayName": "All at once",
                "description": "all at once",
                "costScaleFactor": 2.0,
            }),
        ),
    ];

    // What every row's farm is created with, so what a row asserts about the members it did
    // NOT name is about this operation and not about an earlier row.
    let created = json!({
        "displayName": "Render farm under test",
        "description": "render farm under test",
        "costScaleFactor": 1.0,
    });

    for (case, patch) in &cases {
        let (status, body) = emulator.post("/2023-10-12/farms", created.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateFarm to answer 200, got {status} with {body}"
        );
        let farm_id = string_at(&body, "farmId");
        let path = format!("/2023-10-12/farms/{farm_id}");

        let (status, before) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetFarm to answer 200, got {status} with {before}"
        );
        assert_unstamped(case, &before);

        let (status, body) = emulator
            .call("PATCH", &path, Some(patch.clone()), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateFarm to answer 200, got {status} with {body}"
        );

        let (status, farm) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetFarm to answer 200, got {status} with {farm}"
        );
        for member in ["displayName", "description", "costScaleFactor"] {
            assert_eq!(
                farm.get(member).cloned(),
                expected(patch, &created, member),
                "case {case:?}: expected {member} to be the patched or the created value, \
                 got {farm}"
            );
        }
        // Every accepted update is dated and attributed, including one that carried no
        // member: the call was made on the farm, so the farm records that it was.
        assert_stamped(case, "the farm", &farm);
    }
}

#[tokio::test]
async fn update_limit_persists_the_members_it_carries_and_refuses_the_forbidden_max_count() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Limit farm").await;

    // The rows differ along which member the patch moves and along the value of `maxCount`:
    // both published ends of its modeled range, the documented `-1` ("no restriction on the
    // number of resources that can be acquired for this limit"), the first count above the
    // forbidden one, every member at once, and a patch carrying no member.
    let cases: Vec<(&str, Value)> = vec![
        ("no member at all", json!({})),
        ("displayName", json!({"displayName": "Renamed limit"})),
        ("description", json!({"description": "uncapped"})),
        ("description emptied", json!({"description": ""})),
        (
            "maxCount at the modeled minimum, which means uncapped",
            json!({"maxCount": MIN_MAX_COUNT}),
        ),
        (
            "maxCount just above the forbidden value",
            json!({"maxCount": 1}),
        ),
        (
            "maxCount at the modeled maximum",
            json!({"maxCount": MAX_MAX_COUNT}),
        ),
        (
            "every member at once",
            json!({
                "displayName": "All at once",
                "description": "all at once",
                "maxCount": 7,
            }),
        ),
    ];

    let created = json!({
        "displayName": "Two seats",
        "description": "two seats",
        "amountRequirementName": "amount.maya",
        "maxCount": 2,
    });

    for (case, patch) in &cases {
        let (status, body) = emulator
            .post(
                &format!("/2023-10-12/farms/{farm_id}/limits"),
                created.clone(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateLimit to answer 200, got {status} with {body}"
        );
        let limit_id = string_at(&body, "limitId");
        let path = format!("/2023-10-12/farms/{farm_id}/limits/{limit_id}");

        let (status, before) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLimit to answer 200, got {status} with {before}"
        );
        assert_unstamped(case, &before);

        let (status, body) = emulator
            .call("PATCH", &path, Some(patch.clone()), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateLimit to answer 200, got {status} with {body}"
        );

        let (status, limit) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLimit to answer 200, got {status} with {limit}"
        );
        for member in ["displayName", "description", "maxCount"] {
            assert_eq!(
                limit.get(member).cloned(),
                expected(patch, &created, member),
                "case {case:?}: expected {member} to be the patched or the created value, \
                 got {limit}"
            );
        }
        // The members no update of a limit carries are the ones the create fixed.
        assert_eq!(
            limit.get("amountRequirementName").cloned(),
            created.get("amountRequirementName").cloned(),
            "case {case:?}: expected the created amountRequirementName to survive, got \
             {limit}"
        );
        assert_stamped(case, "the limit", &limit);

        // The one value of the modeled range a limit may not carry is refused wherever it
        // arrives, and the refused update leaves the limit exactly as the accepted one did.
        let (status, refused) = emulator
            .call(
                "PATCH",
                &path,
                Some(json!({"displayName": "Refused", "maxCount": FORBIDDEN_MAX_COUNT})),
                None,
            )
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected the forbidden maxCount to be refused, got {status} \
             with {refused}"
        );
        assert_eq!(
            refused.get("message").and_then(Value::as_str),
            Some(
                format!(
                    "The maxCount {FORBIDDEN_MAX_COUNT} is not -1 or an integer between 1 \
                     and {MAX_MAX_COUNT}"
                )
                .as_str()
            ),
            "case {case:?}: expected the service's own sentence for the class, got {refused}"
        );
        let (status, after) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLimit to answer 200, got {status} with {after}"
        );
        assert_eq!(
            after, limit,
            "case {case:?}: expected the refused update to have changed nothing, got {after}"
        );
    }
}

#[tokio::test]
async fn update_storage_profile_replaces_the_locations_the_patch_leaves_it_holding() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Storage profile farm").await;

    // The rows differ along which member the patch moves, along the operating-system family
    // it moves to (every value the model names), and along what it does to the location
    // list: nothing, an addition, a removal, a removal and an addition together (the
    // replacement of the whole list), an addition under a name the profile already holds,
    // and the removal of the only location it had.
    let projects = json!({"name": "Projects", "path": "/mnt/projects", "type": "SHARED"});
    let scratch = json!({"name": "Scratch", "path": "/var/scratch", "type": "LOCAL"});
    let projects_moved = json!({"name": "Projects", "path": "/mnt/elsewhere", "type": "LOCAL"});
    let cases: Vec<(&str, Value, Value)> = vec![
        ("no member at all", json!({}), json!([projects])),
        (
            "displayName alone",
            json!({"displayName": "Renamed profile"}),
            json!([projects]),
        ),
        (
            "osFamily to the first family the model names",
            json!({"osFamily": OS_FAMILIES[0]}),
            json!([projects]),
        ),
        (
            "osFamily to the last family the model names",
            json!({"osFamily": OS_FAMILIES[2]}),
            json!([projects]),
        ),
        (
            "a location added",
            json!({"fileSystemLocationsToAdd": [scratch]}),
            json!([projects, scratch]),
        ),
        (
            "the held location replaced wholesale",
            json!({
                "displayName": "Scratch only",
                "fileSystemLocationsToAdd": [scratch],
                "fileSystemLocationsToRemove": [projects],
            }),
            json!([scratch]),
        ),
        (
            "a location added under a name the profile already holds",
            json!({"fileSystemLocationsToAdd": [projects_moved]}),
            json!([projects_moved]),
        ),
        (
            "the only location removed",
            json!({"fileSystemLocationsToRemove": [projects]}),
            json!([]),
        ),
        (
            "every member at once",
            json!({
                "displayName": "All at once",
                "osFamily": OS_FAMILIES[1],
                "fileSystemLocationsToAdd": [scratch],
                "fileSystemLocationsToRemove": [projects],
            }),
            json!([scratch]),
        ),
    ];

    let created = json!({
        "displayName": "Project storage",
        "osFamily": OS_FAMILIES[1],
        "fileSystemLocations": [projects],
    });

    for (case, patch, locations) in &cases {
        let (status, body) = emulator
            .post(
                &format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
                created.clone(),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateStorageProfile to answer 200, got {status} with \
             {body}"
        );
        let profile_id = string_at(&body, "storageProfileId");
        let path = format!("/2023-10-12/farms/{farm_id}/storage-profiles/{profile_id}");

        let (status, before) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStorageProfile to answer 200, got {status} with \
             {before}"
        );
        assert_unstamped(case, &before);

        let (status, body) = emulator
            .call("PATCH", &path, Some(patch.clone()), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateStorageProfile to answer 200, got {status} with \
             {body}"
        );

        let (status, profile) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStorageProfile to answer 200, got {status} with \
             {profile}"
        );
        for member in ["displayName", "osFamily"] {
            assert_eq!(
                profile.get(member).cloned(),
                expected(patch, &created, member),
                "case {case:?}: expected {member} to be the patched or the created value, \
                 got {profile}"
            );
        }
        // The list the patch leaves the profile holding is what the read reports: the
        // entries it removed are gone rather than reported beside the ones it added.
        assert_eq!(
            profile.get("fileSystemLocations").cloned(),
            Some(locations.clone()),
            "case {case:?}: expected the locations the patch leaves held, got {profile}"
        );
        assert_stamped(case, "the storage profile", &profile);
    }
}

/// Modeled `@length` maximum of `FileSystemLocationsList`, which is both what one of this
/// operation's list members may carry and what the profile's own stored list may hold
/// (`smithy_query(query="shape", shape="FileSystemLocationsList")`: `len 0..20`).
const MAX_FILE_SYSTEM_LOCATIONS: usize = 20;

#[tokio::test]
async fn update_storage_profile_refuses_a_patch_that_would_hold_more_locations_than_the_shape() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Bounded locations farm").await;

    // A location list at the modeled maximum: the create stores it, so only a patch can take
    // the profile past that maximum.
    let held: Vec<Value> = (0..MAX_FILE_SYSTEM_LOCATIONS)
        .map(|index| json!({"name": format!("Held{index}"), "path": "/mnt/held", "type": "SHARED"}))
        .collect();
    let (status, body) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
            json!({
                "displayName": "Full profile",
                "osFamily": OS_FAMILIES[1],
                "fileSystemLocations": held,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateStorageProfile: expected 200, got {status} with {body}"
    );
    let profile_id = string_at(&body, "storageProfileId");
    let path = format!("/2023-10-12/farms/{farm_id}/storage-profiles/{profile_id}");
    let (status, stored) = emulator.get(&path).await;
    assert_eq!(
        status, 200,
        "GetStorageProfile: expected 200, got {status} with {stored}"
    );

    // The rule: a patch is refused when the list it would LEAVE the profile holding is longer
    // than the stored shape allows, and the profile is untouched. The rows differ along how
    // far past the maximum the patch would take it and along what else it carries — including
    // one that removes as many as it adds, which stays inside the maximum and is accepted.
    let addition = |index: usize| {
        json!({"name": format!("Added{index}"), "path": "/mnt/added", "type": "LOCAL"})
    };
    let cases: Vec<(&str, Value, u16)> = vec![
        (
            "one location past the maximum",
            json!({"fileSystemLocationsToAdd": [addition(0)]}),
            400,
        ),
        (
            "several locations past the maximum, with a name to store",
            json!({
                "displayName": "Refused rename",
                "fileSystemLocationsToAdd": [addition(1), addition(2), addition(3)],
            }),
            400,
        ),
        (
            "as many added as removed, which stays inside the maximum",
            json!({
                "fileSystemLocationsToAdd": [addition(4)],
                "fileSystemLocationsToRemove": [held[0].clone()],
            }),
            200,
        ),
    ];

    for (case, patch, expected_status) in &cases {
        let (status, body) = emulator
            .call("PATCH", &path, Some(patch.clone()), None)
            .await;
        assert_eq!(
            status, *expected_status,
            "case {case:?}: expected {expected_status}, got {status} with {body}"
        );
        if *expected_status != 400 {
            continue;
        }
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {body}"
        );
        assert_eq!(
            body["fieldList"][0]["name"].as_str(),
            Some("fileSystemLocationsToAdd"),
            "case {case:?}: expected the member at fault to be named, got {body}"
        );
        let (status, after) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStorageProfile to answer 200, got {status} with \
             {after}"
        );
        assert_eq!(
            after, stored,
            "case {case:?}: expected the refused update to have changed nothing, got {after}"
        );
    }
}

/// An Open Job Description environment template written in JSON, declaring the environment's
/// name and the variables it applies.
fn json_environment(name: &str, value: &str) -> String {
    json!({
        "specificationVersion": "environment-2023-09",
        "environment": {"name": name, "variables": {"PLATE_SET": value}},
    })
    .to_string()
}

/// The same environment written in YAML.
fn yaml_environment(name: &str, value: &str) -> String {
    format!(
        "specificationVersion: environment-2023-09\n\
         environment:\n  \
           name: {name}\n  \
           variables:\n    \
             PLATE_SET: '{value}'\n"
    )
}

#[tokio::test]
async fn update_queue_environment_stores_the_template_and_the_name_it_declares() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Queue environment farm").await;
    let queue_id = emulator.queue(&farm_id, "Queue under test").await;
    let environments_path =
        format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/environments");

    // The rows differ along which member the patch moves, along the priority it moves to
    // (both published ends of the modeled range and inside it), and along the LANGUAGE of
    // the template it stores: the one the environment already carried, and the other one —
    // so `templateType` follows the document actually stored and `name` is read out of it.
    let cases: Vec<(&str, Value, &str, &str, &str)> = vec![
        (
            "no member at all",
            json!({}),
            "PlateSetup",
            "JSON",
            "alpha",
        ),
        (
            "priority at the bottom of the range",
            json!({"priority": MIN_PRIORITY}),
            "PlateSetup",
            "JSON",
            "alpha",
        ),
        (
            "priority at the top of the range",
            json!({"priority": MAX_PRIORITY}),
            "PlateSetup",
            "JSON",
            "alpha",
        ),
        (
            "a template of the language it already carried",
            json!({
                "priority": 30,
                "templateType": "JSON",
                "template": json_environment("PlateComp", "beta"),
            }),
            "PlateComp",
            "JSON",
            "beta",
        ),
        (
            "a template of the other language",
            json!({
                "priority": 75,
                "templateType": "YAML",
                "template": yaml_environment("RenderToolsFinal", "gamma"),
            }),
            "RenderToolsFinal",
            "YAML",
            "gamma",
        ),
    ];

    for (case, patch, name, template_type, value) in &cases {
        let (status, body) = emulator
            .post(
                &environments_path,
                json!({
                    "priority": 20,
                    "templateType": "JSON",
                    "template": json_environment("PlateSetup", "alpha"),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateQueueEnvironment to answer 200, got {status} \
             with {body}"
        );
        let environment_id = string_at(&body, "queueEnvironmentId");
        let path = format!("{environments_path}/{environment_id}");

        let (status, before) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetQueueEnvironment to answer 200, got {status} with \
             {before}"
        );
        assert_unstamped(case, &before);

        let (status, body) = emulator
            .call("PATCH", &path, Some(patch.clone()), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateQueueEnvironment to answer 200, got {status} \
             with {body}"
        );

        let (status, environment) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetQueueEnvironment to answer 200, got {status} with \
             {environment}"
        );
        assert_eq!(
            environment.get("priority").and_then(Value::as_i64),
            patch.get("priority").and_then(Value::as_i64).or(Some(20)),
            "case {case:?}: expected the patched or the created priority, got {environment}"
        );
        // The name a read reports is the one the STORED document declares, and the type is
        // the language that document is written in.
        assert_eq!(
            (
                environment.get("name").and_then(Value::as_str),
                environment.get("templateType").and_then(Value::as_str),
            ),
            (Some(*name), Some(*template_type)),
            "case {case:?}: expected the stored template's own name and type, got \
             {environment}"
        );
        let stored = string_at(&environment, "template");
        assert!(
            stored.contains(value) && stored.contains(name),
            "case {case:?}: expected the stored template to be the patched document, got \
             {environment}"
        );
        assert_stamped(case, "the queue environment", &environment);
    }
}

#[tokio::test]
async fn update_queue_environment_refuses_a_template_it_cannot_decode() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Undecodable template farm").await;
    let queue_id = emulator.queue(&farm_id, "Queue under test").await;
    let environments_path =
        format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/environments");

    let (status, body) = emulator
        .post(
            &environments_path,
            json!({
                "priority": 20,
                "templateType": "JSON",
                "template": json_environment("PlateSetup", "alpha"),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateQueueEnvironment: expected 200, got {status} with {body}"
    );
    let environment_id = string_at(&body, "queueEnvironmentId");
    let path = format!("{environments_path}/{environment_id}");
    let (status, stored) = emulator.get(&path).await;
    assert_eq!(
        status, 200,
        "GetQueueEnvironment: expected 200, got {status} with {stored}"
    );

    // The rule: a document that is not a valid Open Job Description environment template is
    // refused, and the environment is left exactly as it was. The rows differ along what is
    // wrong with the document — it is not the language it said it was, it declares no
    // environment, it names none, or it declares nothing for a session to apply (neither a
    // script nor variables) — and along the language each is written in.
    let no_name = json!({
        "specificationVersion": "environment-2023-09",
        "environment": {"variables": {"PLATE_SET": "beta"}},
    })
    .to_string();
    let nothing_applied = json!({
        "specificationVersion": "environment-2023-09",
        "environment": {"name": "PlateComp", "description": "applies nothing"},
    })
    .to_string();
    let cases: Vec<(&str, Value)> = vec![
        (
            "a JSON template that isn't JSON",
            json!({"templateType": "JSON", "template": "{\"environment\": {\"name\":"}),
        ),
        (
            "a YAML template that isn't YAML",
            json!({
                "templateType": "YAML",
                "template": "environment:\n  name: 'unterminated\n",
            }),
        ),
        (
            "a JSON template declaring no environment",
            json!({
                "templateType": "JSON",
                "template": json!({"specificationVersion": "environment-2023-09"}).to_string(),
            }),
        ),
        (
            "a JSON template whose environment declares no name",
            json!({"templateType": "JSON", "template": no_name}),
        ),
        (
            "a JSON template whose environment applies nothing",
            json!({"templateType": "JSON", "template": nothing_applied}),
        ),
        (
            "a YAML template whose environment applies nothing",
            json!({
                "templateType": "YAML",
                "template": "specificationVersion: environment-2023-09\nenvironment:\n  \
                             name: PlateComp\n",
            }),
        ),
        (
            "a priority to store beside an undecodable template",
            json!({
                "priority": 30,
                "templateType": "JSON",
                "template": nothing_applied,
            }),
        ),
    ];

    for (case, patch) in &cases {
        let (status, refused) = emulator
            .call("PATCH", &path, Some(patch.clone()), None)
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected a 400 ValidationException, got {status} with {refused}"
        );
        assert_eq!(
            (
                refused.get("message").and_then(Value::as_str),
                refused.get("reason").and_then(Value::as_str),
            ),
            (
                Some(
                    "Could not decode environment template. Please ensure that it is a \
                     valid Open Job Description Environment Template."
                ),
                Some("CANNOT_PARSE"),
            ),
            "case {case:?}: expected the service's own sentence for the class, got {refused}"
        );
        let (status, after) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetQueueEnvironment to answer 200, got {status} with \
             {after}"
        );
        assert_eq!(
            after, stored,
            "case {case:?}: expected the refused update to have changed nothing, got {after}"
        );
    }
}
