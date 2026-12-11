// SPDX-License-Identifier: CC0-1.0

//! What a consumer recovers from a published repository URI, and what the registry it recovered
//! answers.
//!
//! The rule under test: **a consumer splits `Repository$repositoryUri` on the first `/` into the
//! authority it DIALS and the repository it asks for, and the registry that authority belongs to
//! is the one holding the repository — the account `Repository$registryId` reports beside the
//! value, in the Region the call was made against — so what it recovered addresses that very
//! registry and is answered by it.** The member states what the value is for:
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! "The URI for the repository. You can use this URI for container image `push` and `pull`
//! operations" — so the authority is both READ and DIALLED as it stands, which on this machine
//! makes it the registry's own documented labels over an address this emulator answers that
//! registry at, and never those labels in AWS's own zone
//! (`https://aws_account_id.dkr.ecr.region.amazonaws.com`): a name there resolves at genuine
//! Amazon ECR, so announcing one would send the next push out of the emulated environment
//! carrying the credential its `docker login` was issued with
//! (`crate::published_authority_names_its_registry_by_its_labels`, which reads that name back on
//! the wire). Each registry answers at a socket of its OWN, so WHICH registry a recovered
//! authority belongs to is a question this emulator answers for it.
//!
//! What this suite adds to its siblings — which assert the value against the authority the
//! engine recorded (`crate::repository_uri_registry_layout`), across the response shapes that
//! carry one (`crate::repository_uri_on_every_repository_shaped_response`), over every operation
//! reporting a repository
//! (`crate::published_authority_names_its_registry_by_its_labels`), with the Region as the
//! dimension (`crate::published_registry_dns_authority`) and the identity reported BESIDE the
//! value spent as a request parameter
//! (`crate::repository_uri_authority_is_an_addressable_registry`) — is the RECOVERY itself, held
//! against NOTHING this suite spelled: the rows take the value apart, hold the registry the
//! authority belongs to against `Repository$registryId` in the SAME body and the Region the call
//! was made against, and spend what they read. So a value whose authority belongs to another
//! registry, or to no registry this emulator serves, fails here. That is the recovery every
//! consumer that derives a task definition's `image`, a function's `ImageUri` or a cross-account
//! check from the published value performs.
//! The crate's own readings are reused where they exist: the split on the first `/`
//! (`crate::wire::dialled_repository_uri`), the registry an address serves
//! (`crate::wire::registry_region_served_at`) and the form of a published authority
//! (`crate::wire::assert_published_registry_authority`).
//!
//! The rows differ along what the rule generalises over: the Region whose registry holds the
//! repository (three partitions, none of them the Region this crate's harness signs for by
//! default) crossed with the name forms `RepositoryName`'s pattern admits, read off the
//! enumerating read — the form a client discovering a registry uses — after a read of a name
//! that registry does not hold has been refused in between. Two consequences close it: the
//! account and Region recovered from the value ADDRESS that same registry, and a client
//! holding nothing but the authority is served that registry's own registry API there.

use serde_json::{json, Value};

use crate::wire::{
    assert_published_registry_authority, at, call_in_region,
    cross_account_refusal, dialled_repository_reference, emulator_with_engine, ok_in_region,
    registry_connect_and_get, registry_region_served_at,
    ACCESS_DENIED, COMMON_ERROR_DETAIL, REGISTRY_ID,
};

/// The Regions the rows hold repositories in: three partitions, none of them the Region this
/// crate's harness signs for by default, so a Region label taken from anywhere but the
/// registry addressed shows up here.
const HOLDING_REGIONS: [&str; 3] = ["us-east-2", "us-gov-west-1", "cn-north-1"];

/// The repository names the rows span, which are the forms `RepositoryName`'s pattern allows —
/// `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$` with
/// `@length(min: 2, max: 256)` — the shortest the pattern admits, a plain name, a namespaced
/// one and one carrying the separators it allows:
///
/// ```text
/// smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
/// ```
const REPOSITORY_NAMES: [&str; 4] = ["ab", "worker", "team/worker", "a.b_c--d"];

/// How many digits an account id — and so `Repository$registryId` — carries, as its pattern
/// `^[0-9]{12}$` states.
const ACCOUNT_ID_DIGITS: usize = 12;

/// An account that is not the one this emulator vends, used as the `registryId` of a read
/// addressed to ANOTHER account's registry.
const ANOTHER_ACCOUNT: &str = "123456789012";

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// What a consumer RECOVERS from a published repository URI: the address it dials, the
/// repository it then asks for, and the registry that address belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Recovered {
    /// The registry id reported beside the value — the account owning the registry.
    registry_id: String,
    /// The Region of the registry the authority belongs to, as this emulator resolves it.
    region: String,
    /// The authority as published, which is what a client dials.
    authority: String,
    /// The repository the path after the first `/` asks for.
    repository: String,
}

/// Assert that the `Repository` at `pointer` of `body` publishes `name` at an address this
/// emulator answers the registry this account owns in `region` at, and answer what a consumer
/// recovers from it.
///
/// Nothing of the expected value is composed from a constant: the account is read off
/// `registryId` in the SAME body, the Region is the one the call was made against, and the
/// registry the authority belongs to is the one this emulator resolves that address to — which is
/// exactly what a consumer holds the recovered value against.
fn assert_recovers_its_registry(
    case: &str,
    engine: &::std::sync::Arc<engine::InMemoryEngine>,
    body: &Value,
    pointer: &str,
    region: &str,
    name: &str,
) -> Recovered {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, repository) = dialled_repository_reference(case, &uri);

    let reported_id = text(case, body, &format!("{pointer}/registryId"));
    assert!(
        reported_id.len() == ACCOUNT_ID_DIGITS
            && reported_id.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected a {ACCOUNT_ID_DIGITS}-digit account id beside {uri:?}, got \
         {reported_id:?}"
    );
    // The recovery the member is consumed by: the authority belongs to the registry holding the
    // repository, which is the one in the Region addressed — one socket per registry, so an
    // address of another registry's, or of no registry this emulator serves, fails here.
    let served = registry_region_served_at(engine, &authority);
    assert_eq!(
        served.as_deref(),
        Some(region),
        "case {case:?}: expected the authority of {uri:?} to be the address of the registry \
         holding {name:?}, which is {region:?}'s, got {served:?}"
    );
    assert_eq!(
        repository, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got \
         {repository:?}"
    );
    // The form of a published authority: an address this emulator answers at, and never one in a
    // zone AWS serves its own registries in.
    assert_published_registry_authority(case, &authority);
    Recovered {
        registry_id: reported_id,
        region: region.to_string(),
        authority,
        repository,
    }
}

/// The `Repository` of `name` in the enumerating read `page`, as the pointer to it — the form a
/// client that discovers a registry rather than naming one repository reads.
fn entry_of(case: &str, page: &Value, name: &str) -> String {
    let entries = at(page, "/repositories");
    let entries = entries
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a repository list, got {page}"))
        .clone();
    let index = entries
        .iter()
        .position(|entry| entry["repositoryName"] == json!(name))
        .unwrap_or_else(|| panic!("case {case:?}: expected {name:?} in the page, got {page}"));
    format!("/repositories/{index}")
}

/// RULE: the authority a repository is published at is the ADDRESS of the registry holding it,
/// so the account reported beside the value and the Region that address serves are the registry
/// the read was made against — and a read ADDRESSED to the registry so recovered answers that
/// same repository at that same URI, while the same read addressed to another account's registry
/// is refused.
#[tokio::test]
async fn the_account_and_region_parsed_out_of_a_published_authority_address_the_holding_registry()
{
    for region in HOLDING_REGIONS {
        let (router, engine) = emulator_with_engine();
        for name in REPOSITORY_NAMES {
            let case = format!("{name} in {region}");
            let created = ok_in_region(
                &router,
                &case,
                region,
                "CreateRepository",
                &json!({"repositoryName": name}),
            )
            .await;
            let published = assert_recovers_its_registry(
                &case, &engine, &created, "/repository", region, name,
            );

            // A read of a name this registry does not hold is refused, and changes nothing
            // about the address the repository it does hold is published at.
            let absent = format!("{name}-absent");
            let refused = call_in_region(
                &router,
                region,
                "DescribeRepositories",
                &json!({"repositoryNames": [absent]}),
            )
            .await;
            assert_eq!(
                (refused.status, refused.error_code()),
                (400, "RepositoryNotFoundException"),
                "case {case:?}: expected 400 RepositoryNotFoundException for {absent:?}, got {} \
                 with {:?}",
                refused.status,
                refused.body
            );
            let expected = format!(
                "The repository with name '{absent}' does not exist in the registry with id \
                 '{REGISTRY_ID}'"
            );
            assert_eq!(
                refused.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.body
            );

            // The read a client discovering the registry makes, which is where the value is
            // parsed from.
            let page =
                ok_in_region(&router, &case, region, "DescribeRepositories", &json!({})).await;
            let pointer = entry_of(&case, &page, name);
            let enumerated =
                assert_recovers_its_registry(&case, &engine, &page, &pointer, region, name);
            assert_eq!(
                enumerated, published,
                "case {case:?}: expected the enumerating read to publish what the create did, \
                 got {enumerated:?}"
            );

            // What the parse is FOR: the account it recovered addresses the registry holding
            // the repository, which answers that same repository at that same URI.
            let addressed = ok_in_region(
                &router,
                &case,
                region,
                "DescribeRepositories",
                &json!({
                    "registryId": enumerated.registry_id,
                    "repositoryNames": [name],
                }),
            )
            .await;
            assert_eq!(
                assert_recovers_its_registry(
                    &case,
                    &engine,
                    &addressed,
                    "/repositories/0",
                    region,
                    name
                ),
                published,
                "case {case:?}: expected the registry the parsed account names to answer for \
                 {name:?}, got {addressed}"
            );

            // And it is that registry alone: the same read addressed to another account's is an
            // authorization refusal naming the resource in the registry addressed.
            let foreign = call_in_region(
                &router,
                region,
                "DescribeRepositories",
                &json!({
                    "registryId": ANOTHER_ACCOUNT,
                    "repositoryNames": [name],
                }),
            )
            .await;
            let (status, code) = ACCESS_DENIED;
            assert_eq!(
                (foreign.status, foreign.error_code()),
                (status, code),
                "case {case:?}: expected {status} {code} for a read of another account's \
                 registry, got {} with {:?}",
                foreign.status,
                foreign.body
            );
            let expected =
                cross_account_refusal(region, "DescribeRepositories", ANOTHER_ACCOUNT, Some(name));
            assert_eq!(
                foreign.body[COMMON_ERROR_DETAIL]
                    .as_str()
                    .unwrap_or_default(),
                expected,
                "case {case:?}: expected the refusal {expected:?} under {COMMON_ERROR_DETAIL}, \
                 got {:?}",
                foreign.body
            );
        }
    }
}

/// RULE: the authority a repository is published at is one this emulator ANSWERS that
/// registry's own registry API at — so a client holding nothing but the recovered value, with the
/// credential `GetAuthorizationToken` issued it, reaches that registry there.
///
/// The connection is OPENED to the recovered authority rather than dispatched through the
/// emulator's front door with that authority as a `Host` header: it is resolved through the
/// register the owning service recorded the plane answering there in, so nothing but the
/// published value decides where the request goes and a name this emulator announces but does
/// not serve fails here.
#[tokio::test]
async fn a_client_holding_only_the_parsed_authority_reaches_the_registry_api() {
    /// The version check a registry client makes first, which a registry answers with the
    /// empty JSON document.
    const VERSION_CHECK: &str = "/v2/";

    for region in HOLDING_REGIONS {
        let (router, engine) = emulator_with_engine();
        let name = "dialled/by-a-client";
        let case = format!("{name} in {region}");
        ok_in_region(
            &router,
            &case,
            region,
            "CreateRepository",
            &json!({"repositoryName": name}),
        )
        .await;
        let page = ok_in_region(&router, &case, region, "DescribeRepositories", &json!({})).await;
        let pointer = entry_of(&case, &page, name);
        let recovered =
            assert_recovers_its_registry(&case, &engine, &page, &pointer, region, name);

        // `docker login` presents the issued token as a Basic credential, which is what the
        // token decodes to (`AWS:<password>`).
        let issued =
            ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await;
        let token = text(&case, &issued, "/authorizationData/0/authorizationToken");
        let (status, answered) = registry_connect_and_get(
            &engine,
            &case,
            &recovered.authority,
            VERSION_CHECK,
            &token,
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registry API at the published authority {:?}, got HTTP \
             {status} with {answered:?}",
            recovered.authority
        );
    }
}
