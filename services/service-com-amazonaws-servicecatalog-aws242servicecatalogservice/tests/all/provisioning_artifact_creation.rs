// SPDX-License-Identifier: CC0-1.0

//! Creating a VERSION of a product, and reading it back among that product's versions.
//!
//! RULE: `CreateProvisioningArtifact` "creates a provisioning artifact (also known as a
//! version) for the specified product" — the version is stored ON that product, so every
//! read of the product's versions reports it; it is created `Active`, with the `DEFAULT`
//! guidance, carrying the name, description and template source the request supplied and
//! the product's own type where the request names none, and the request is answered in the
//! non-terminal `Status` the clock owes the move out of. Its `IdempotencyToken` is
//! `@idempotencyToken`, so a repeat of the create replays the version it minted instead of
//! minting a second one.
//!
//! The move out of that non-terminal `Status` is owed by the CLOCK, so a later read of the
//! version reports the terminal one without any caller having asked for it, and a product
//! carries no more versions than its bound: the create that would grow it past that bound is
//! refused with the limit error the operation models, and stores nothing.
//!
//! Rows vary what the rules generalise over: which `Info` key names the template source
//! (`ProvisioningArtifactProperties$Info` documents "Keys accepted: [ LoadTemplateFromURL,
//! ImportFromPhysicalId ]"), whether the map carries an entry beside the source key,
//! whether the request names the version's `Type` and `Description` at all, whether the
//! source can be fetched, and how many versions the product ends up carrying — up to the
//! bound, at it, and one past it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_product, emulator, error_code, first_provisioning_artifact_id, is_catalog_id,
    message,
};

/// The `ProvisioningArtifactGuidance` a created version carries, the model's own
/// (`smithy_query query="shape" shape="ProvisioningArtifactGuidance"`: DEFAULT |
/// DEPRECATED).
const GUIDANCE_DEFAULT: &str = "DEFAULT";

/// `Status`'s non-terminal value, which the create of a version is answered in
/// (`smithy_query query="shape" shape="Status"`: AVAILABLE | CREATING | FAILED).
const STATUS_CREATING: &str = "CREATING";

/// `Status`'s terminal value, which a created version reaches once the clock owes it the
/// transition (`smithy_query query="shape" shape="Status"`: AVAILABLE | CREATING |
/// FAILED).
const STATUS_AVAILABLE: &str = "AVAILABLE";

/// The most versions one product may carry, from the service's own constant — the bound a
/// create refuses rather than growing a product past, the same one `CopyProduct` weighs.
const MAX_VERSIONS_PER_PRODUCT: usize =
    service_com_amazonaws_servicecatalog_aws242servicecatalogservice::state::MAX_PROVISIONING_ARTIFACTS_PER_PRODUCT;

/// How long a poll keeps looking for the status the emulator's clock owes before it gives
/// up — generous, so a loaded host only makes the poll look more often, never fail.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// How long a poll waits between two looks.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// The type prefix every provisioning-artifact id carries.
const ARTIFACT_PREFIX: &str = "pa";

/// Send one `CreateProvisioningArtifact` for `product_id`.
async fn create_version(
    router: &MultiServiceRouter,
    product_id: &str,
    parameters: &Value,
    token: &str,
) -> (u16, Value) {
    call(
        router,
        "CreateProvisioningArtifact",
        &json!({
            "ProductId": product_id,
            "Parameters": parameters,
            "IdempotencyToken": token,
        }),
    )
    .await
}

/// The versions `ListProvisioningArtifacts` reports for `product_id`, keyed by the name
/// each carries.
async fn listed_versions(
    router: &MultiServiceRouter,
    case: &str,
    product_id: &str,
) -> Vec<Value> {
    let (status, listed) = call(
        router,
        "ListProvisioningArtifacts",
        &json!({"ProductId": product_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the product's versions to be listed, got {status} with {listed}"
    );
    listed["ProvisioningArtifactDetails"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no ProvisioningArtifactDetails in {listed}"))
        .clone()
}

/// One row of the create table: the version the request describes.
struct VersionCase {
    case: &'static str,
    name: &'static str,
    /// The `Description` the request supplies, or `None` where it names none.
    description: Option<&'static str>,
    /// The `Type` the request supplies, or `None` where it leaves the version to carry
    /// the product's own type.
    artifact_type: Option<&'static str>,
    /// The template source the version names, by one of the two documented keys.
    info: fn() -> Value,
    /// The `Info` the created version must be REPORTED with: Service Catalog holds the
    /// template behind the version and reports where it reads it from, so a source named
    /// by `LoadTemplateFromURL` is answered as `TemplateUrl`.
    reported_info: fn() -> Value,
    /// The `Type` the created version must report: the one the request named, or the
    /// product's.
    expected_type: &'static str,
}

/// A created version is stored on its product: the create answers it, the product's
/// version listing reports it beside the version the product was created with, a repeat
/// under the same idempotency token replays it rather than minting another, and the same
/// token spent on other parameters is refused.
#[tokio::test]
async fn a_created_version_is_answered_listed_and_replayed() {
    let cases = [
        VersionCase {
            case: "a version naming a template URL, its own description and type",
            name: "second",
            description: Some("Added once"),
            artifact_type: Some("CLOUD_FORMATION_TEMPLATE"),
            info: || json!({"LoadTemplateFromURL": "https://example.invalid/second.json"}),
            reported_info: || json!({"TemplateUrl": "https://example.invalid/second.json"}),
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
        VersionCase {
            case: "a version naming a physical id and no type of its own",
            name: "third",
            description: None,
            artifact_type: None,
            info: || {
                json!({
                    "ImportFromPhysicalId":
                        "arn:aws:cloudformation:us-east-1:000000000000:stack/third/1",
                })
            },
            reported_info: || {
                json!({
                    "ImportFromPhysicalId":
                        "arn:aws:cloudformation:us-east-1:000000000000:stack/third/1",
                })
            },
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
        VersionCase {
            case: "a version whose template source no document can be fetched from",
            name: "fourth",
            description: Some("Source read where the launch needs it"),
            artifact_type: None,
            info: || json!({"LoadTemplateFromURL": "fourth.json"}),
            reported_info: || json!({"TemplateUrl": "fourth.json"}),
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
        VersionCase {
            case: "a version carrying an entry beside the documented source key",
            name: "fifth",
            description: None,
            artifact_type: Some("CLOUD_FORMATION_TEMPLATE"),
            info: || {
                json!({
                    "LoadTemplateFromURL": "https://example.invalid/fifth.json",
                    "Extra001": "beside the source",
                })
            },
            reported_info: || {
                json!({
                    "TemplateUrl": "https://example.invalid/fifth.json",
                    "Extra001": "beside the source",
                })
            },
            expected_type: "CLOUD_FORMATION_TEMPLATE",
        },
    ];

    for case in cases {
        let router = emulator();
        let product_id = create_product(&router, "versioned-product", "create-versioned").await;
        // The version the product was created with, which every row's listing reports
        // beside the one it creates.
        let first = first_provisioning_artifact_id(&router, &product_id).await;

        let info = (case.info)();
        let mut parameters = json!({"Name": case.name, "Info": info});
        if let Some(description) = case.description {
            parameters["Description"] = Value::String(description.to_string());
        }
        if let Some(artifact_type) = case.artifact_type {
            parameters["Type"] = Value::String(artifact_type.to_string());
        }
        let token = format!("token-{}", case.name);

        let (status, created) = create_version(&router, &product_id, &parameters, &token).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the version to be created, got {status} with {created}",
            case.case
        );
        let detail = &created["ProvisioningArtifactDetail"];
        let artifact_id = detail["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no version Id in {created}", case.case))
            .to_string();
        assert!(
            is_catalog_id(ARTIFACT_PREFIX, &artifact_id),
            "case {:?}: expected a minted version id, got {artifact_id}",
            case.case
        );
        assert_eq!(
            (
                detail["Name"].as_str(),
                detail["Description"].as_str(),
                detail["Type"].as_str(),
                detail["Active"].as_bool(),
                detail["Guidance"].as_str(),
            ),
            (
                Some(case.name),
                case.description,
                Some(case.expected_type),
                Some(true),
                Some(GUIDANCE_DEFAULT),
            ),
            "case {:?}: unexpected version detail in {created}",
            case.case
        );
        assert!(
            detail["CreatedTime"].as_f64().is_some(),
            "case {:?}: expected the version to report when it was created, got {created}",
            case.case
        );
        // "Creation has started": the create is answered in the non-terminal status, the
        // move out of which the clock owes.
        assert_eq!(
            created["Status"].as_str(),
            Some(STATUS_CREATING),
            "case {:?}: expected the create to answer the non-terminal status, got {created}",
            case.case
        );
        // The template source the version was created with is answered back under the key
        // Service Catalog reports where it reads the template from.
        assert_eq!(
            created["Info"],
            (case.reported_info)(),
            "case {:?}: expected the reported template source, got {created}",
            case.case
        );

        // The version is READABLE among the product's versions: that listing is where a
        // caller picks a version to provision from.
        let listed = listed_versions(&router, case.case, &product_id).await;
        let mut ids: Vec<&str> = listed
            .iter()
            .filter_map(|version| version["Id"].as_str())
            .collect();
        ids.sort_unstable();
        let mut wanted = vec![first.as_str(), artifact_id.as_str()];
        wanted.sort_unstable();
        assert_eq!(
            ids, wanted,
            "case {:?}: expected both versions to be listed, got {listed:?}",
            case.case
        );
        let created_entry = listed
            .iter()
            .find(|version| version["Name"].as_str() == Some(case.name))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected the listing to carry the version named {}, got {listed:?}",
                    case.case, case.name
                )
            });
        assert_eq!(
            created_entry, detail,
            "case {:?}: expected the listing to report the version the create answered, got \
             {created_entry}",
            case.case
        );

        // "If multiple requests differ only by the idempotency token, the same response is
        // returned for each repeated request": the repeat replays the version rather than
        // minting a third one.
        let (status, replayed) = create_version(&router, &product_id, &parameters, &token).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the repeated create to be served, got {status} with {replayed}",
            case.case
        );
        assert_eq!(
            replayed["ProvisioningArtifactDetail"]["Id"].as_str(),
            Some(artifact_id.as_str()),
            "case {:?}: expected the repeat to replay {artifact_id}, got {replayed}",
            case.case
        );
        let listed = listed_versions(&router, case.case, &product_id).await;
        assert_eq!(
            listed.len(),
            2,
            "case {:?}: expected the repeat to mint no further version, got {listed:?}",
            case.case
        );

        // The same token spent on OTHER parameters asks for a different version, which is
        // the refusal every create of this service answers a token already spent that way
        // with.
        let mut other = parameters.clone();
        other["Name"] = Value::String(format!("{}-other", case.name));
        let (status, refused) = create_version(&router, &product_id, &other, &token).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected the token spent on other parameters to be refused, got {status} \
             with {refused}",
            case.case
        );
        assert_eq!(
            (error_code(&refused), message(&refused)),
            (
                "InvalidParametersException".to_string(),
                "Specified client token was used with different request parameters within the \
                 idempotency window"
                    .to_string(),
            ),
            "case {:?}: unexpected refusal of the reused token, got {refused}",
            case.case
        );
        let listed = listed_versions(&router, case.case, &product_id).await;
        assert_eq!(
            listed.len(),
            2,
            "case {:?}: expected the refused create to store nothing, got {listed:?}",
            case.case
        );

        // A DIFFERENT token asks for a version of its own, which the listing then carries
        // beside the first two.
        let (status, another) = create_version(
            &router,
            &product_id,
            &parameters,
            &format!("{token}-again"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected a create under a fresh token to be served, got {status} with \
             {another}",
            case.case
        );
        assert_ne!(
            another["ProvisioningArtifactDetail"]["Id"].as_str(),
            Some(artifact_id.as_str()),
            "case {:?}: expected a fresh token to mint a version of its own, got {another}",
            case.case
        );
        let listed = listed_versions(&router, case.case, &product_id).await;
        assert_eq!(
            listed.len(),
            3,
            "case {:?}: expected the product to carry three versions, got {listed:?}",
            case.case
        );
    }
}

/// A create that names no product this account holds, and one whose `Parameters` name no
/// template source at all, are refused — and nothing is stored for either.
#[tokio::test]
async fn a_version_is_refused_for_a_product_or_a_source_that_is_not_there() {
    let router = emulator();
    let product_id = create_product(&router, "refusing-product", "create-refusing").await;
    let source = json!({"LoadTemplateFromURL": "https://example.invalid/refused.json"});

    // Rows differ along WHAT the request gets wrong: the product (an id nothing minted, an
    // id of another shape entirely) and the template source (no `Info` member, and
    // `Parameters` carrying only the other properties).
    let refusals: [(&str, &str, Value, &str, &str); 4] = [
        (
            "a product id nothing stored carries",
            "prod-000000000000",
            json!({"Name": "v2", "Info": source.clone()}),
            "ResourceNotFoundException",
            "Product prod-000000000000 not found.",
        ),
        (
            "an identifier of no product shape at all",
            "not-a-product",
            json!({"Name": "v2", "Info": source.clone()}),
            "ResourceNotFoundException",
            "Product not-a-product not found.",
        ),
        (
            "parameters naming no Info",
            product_id.as_str(),
            json!({"Name": "v2"}),
            "InvalidParametersException",
            "Parameters.Info cannot be null",
        ),
        (
            "parameters naming a description and a type but no Info",
            product_id.as_str(),
            json!({"Name": "v2", "Description": "no source", "Type": "CLOUD_FORMATION_TEMPLATE"}),
            "InvalidParametersException",
            "Parameters.Info cannot be null",
        ),
    ];

    for (case, product, parameters, code, sentence) in refusals {
        let (status, refused) =
            create_version(&router, product, &parameters, &format!("token-{}", case.len())).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the create to be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            code,
            "case {case:?}: expected {code}, got {refused}"
        );
        assert_eq!(
            message(&refused),
            sentence,
            "case {case:?}: unexpected refusal wording, got {refused}"
        );
    }

    // Nothing was stored by any refused create: the product still carries the one version
    // it was created with.
    let listed = listed_versions(&router, "after the refusals", &product_id).await;
    assert_eq!(
        listed.len(),
        1,
        "case \"after the refusals\": expected the product to carry only its first version, got \
         {listed:?}"
    );
}

/// One version a case created, and the token it was created under.
struct Settling {
    case: &'static str,
    token: String,
    parameters: Value,
    artifact_id: String,
}

/// A created version is answered in the non-terminal `Status`, and the move to the terminal
/// one is owed by the CLOCK: a later read reports `AVAILABLE` without any caller having
/// asked for the transition, and nothing else about the version changes with it.
///
/// The status is read back through the answer the version's own idempotency token replays —
/// the reading of a spent token, which reports the version as it stands when the repeat is
/// served rather than as the first call answered it. The loop waits for the CONDITION, so a
/// slower host only makes it look more often.
#[tokio::test]
async fn a_created_version_settles_to_available_by_the_clock() {
    let router = emulator();
    let product_id = create_product(&router, "settling-product", "create-settling").await;
    // The version the product was created with, which the listing reports beside the ones
    // created here.
    let first = first_provisioning_artifact_id(&router, &product_id).await;

    // Rows differ along which documented key names the template source: the status a
    // version reports is derived from its own due instant, so it is blind to that.
    let rows: [(&str, &str, Value); 2] = [
        (
            "a version naming a template URL",
            "url-version",
            json!({"LoadTemplateFromURL": "https://example.invalid/settling.json"}),
        ),
        (
            "a version naming a physical id",
            "import-version",
            json!({
                "ImportFromPhysicalId":
                    "arn:aws:cloudformation:us-east-1:000000000000:stack/settling/1",
            }),
        ),
    ];

    let mut settling: Vec<Settling> = Vec::new();
    for (case, name, info) in rows {
        let parameters = json!({"Name": name, "Info": info});
        let token = format!("token-{name}");
        let (status, created) = create_version(&router, &product_id, &parameters, &token).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the version to be created, got {status} with {created}"
        );
        // "Creation has started; the version is not ready for use": a caller acting straight
        // after the create still sees the transient status.
        assert_eq!(
            created["Status"].as_str(),
            Some(STATUS_CREATING),
            "case {case:?}: expected the create to answer the non-terminal status, got {created}"
        );
        let artifact_id = created["ProvisioningArtifactDetail"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no version Id in {created}"))
            .to_string();
        settling.push(Settling {
            case,
            token,
            parameters,
            artifact_id,
        });
    }

    for version in &settling {
        let case = version.case;
        let deadline = std::time::Instant::now() + POLL_DEADLINE;
        let reported = loop {
            let (status, replayed) =
                create_version(&router, &product_id, &version.parameters, &version.token).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the version to be readable, got {status} with {replayed}"
            );
            // The repeat replays the SAME version throughout: the status moves, the version
            // does not.
            assert_eq!(
                replayed["ProvisioningArtifactDetail"]["Id"].as_str(),
                Some(version.artifact_id.as_str()),
                "case {case:?}: expected the replay of {}, got {replayed}",
                version.artifact_id
            );
            let reported = replayed["Status"].as_str().unwrap_or_default().to_string();
            if reported == STATUS_AVAILABLE {
                break replayed;
            }
            assert_eq!(
                reported, STATUS_CREATING,
                "case {case:?}: a version is in one of the two statuses a create leads \
                 through, got {replayed}"
            );
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: expected the version to reach {STATUS_AVAILABLE}, last reported \
                 {reported:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        // The transition changed the status and nothing else: the version is still the one
        // the create stored.
        assert_eq!(
            reported["ProvisioningArtifactDetail"]["Active"].as_bool(),
            Some(true),
            "case {case:?}: expected the settled version to still be active, got {reported}"
        );
        assert_eq!(
            reported["ProvisioningArtifactDetail"]["Guidance"].as_str(),
            Some(GUIDANCE_DEFAULT),
            "case {case:?}: expected the settled version to keep its guidance, got {reported}"
        );
    }

    // Neither the transition nor the reads that observed it minted a version: the product
    // carries its first one and the two the rows created.
    let listed = listed_versions(&router, "after the transitions", &product_id).await;
    let mut ids: Vec<&str> = listed
        .iter()
        .filter_map(|version| version["Id"].as_str())
        .collect();
    ids.sort_unstable();
    let mut wanted: Vec<&str> = std::iter::once(first.as_str())
        .chain(settling.iter().map(|version| version.artifact_id.as_str()))
        .collect();
    wanted.sort_unstable();
    assert_eq!(
        ids, wanted,
        "case \"after the transitions\": expected the product to carry exactly the versions \
         created, got {listed:?}"
    );
}

/// A product carries no more versions than its bound: creates are served up to it, the one
/// that would grow the product past it is refused with the limit error the operation models,
/// and that refusal stores nothing.
#[tokio::test]
async fn a_product_carries_no_more_versions_than_its_bound() {
    let router = emulator();
    let product_id = create_product(&router, "bounded-product", "create-bounded").await;

    // Create up to the bound: the product already carries the version it was created with,
    // so the last create here is the one that FILLS the bound.
    let mut carried = listed_versions(&router, "before the bound", &product_id).await.len();
    while carried < MAX_VERSIONS_PER_PRODUCT {
        carried += 1;
        let parameters = json!({
            "Name": format!("v{carried}"),
            "Info": {"LoadTemplateFromURL": format!("https://example.invalid/v{carried}.json")},
        });
        let (status, created) =
            create_version(&router, &product_id, &parameters, &format!("token-v{carried}")).await;
        assert_eq!(
            status, 200,
            "case \"version {carried}\": expected a create up to the bound to be served, got \
             {status} with {created}"
        );
    }
    let at_the_bound = listed_versions(&router, "at the bound", &product_id).await;
    assert_eq!(
        at_the_bound.len(),
        MAX_VERSIONS_PER_PRODUCT,
        "case \"at the bound\": expected the product to carry every version it may, got {}",
        at_the_bound.len()
    );

    // One past the bound: refused, with the error this operation models for it.
    let case = "one version past the bound";
    let parameters = json!({
        "Name": "past-the-bound",
        "Info": {"LoadTemplateFromURL": "https://example.invalid/past-the-bound.json"},
    });
    let (status, refused) =
        create_version(&router, &product_id, &parameters, "token-past-the-bound").await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the create to be refused, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "LimitExceededException",
        "case {case:?}: expected the modelled limit error, got {refused}"
    );
    let after = listed_versions(&router, case, &product_id).await;
    assert_eq!(
        after.len(),
        MAX_VERSIONS_PER_PRODUCT,
        "case {case:?}: expected the refused create to store nothing, got {} versions",
        after.len()
    );
    // And the refusal did not spend the token either: it is the BOUND that refuses the
    // create, so the same token names no version to replay.
    let names: Vec<&str> = after
        .iter()
        .filter_map(|version| version["Name"].as_str())
        .collect();
    assert!(
        !names.contains(&"past-the-bound"),
        "case {case:?}: expected no version past the bound to be stored, got {names:?}"
    );
}
