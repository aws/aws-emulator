// SPDX-License-Identifier: CC0-1.0

//! Whether what `Repository$repositoryUri` announces is an address this emulator answers on.
//!
//! The rule under test: **the authority a repository is announced at stands over an address this
//! emulator's own listeners are BOUND at — the registry's own documented host over the zone of the
//! SOCKET this emulator serves
//! that registry's registry API on, carrying that socket's own port — and never the zone AWS serves
//! its own registries in, which
//! resolves at genuine Amazon ECR. The socket's own bare address is
//! SERVED beside that name.**
//!
//! ```text
//! smithy_query(query="doc",shape="Repository",member="repositoryUri",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations": a container client splits the value on the first `/`,
//! reads the registry off what is ahead of that `/`, OPENS A CONNECTION to it and asks it for the
//! repository the path names.
//! On AWS that authority is the registry's own DNS name (`AuthorizationData$proxyEndpoint`: "The
//! Amazon ECR registry URL format is `https://aws_account_id.dkr.ecr.region.amazonaws.com`"),
//! which AWS's own resolvers answer. Here those same labels stand over the zone of the socket
//! serving that registry, which the client reaches with nothing of this emulator's to look up: RFC
//! 6761 reserves `localhost` AND every name under it for the loopback interface the core binds its
//! listeners on, so a stock resolver answers such a name with that interface. The socket's own bare
//! address is served beside it,
//! and which registry holds the repository is reported beside
//! the value by `Repository$registryId` and `Repository$repositoryArn` as well.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at,
//! the Region — and so the partition — whose registry holds the repository, the repository-name
//! forms `RepositoryName`'s pattern admits, and the operation reporting the repository.
//!
//! ```text
//! smithy_query(query="shape",shape="RepositoryName",model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")
//! ```

use serde_json::{json, Value};
use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921 as ecr;

use crate::wire::{
    assert_published_registry_authority, at, dialled_repository_reference,
    emulator_served_at_with_engine, ok_in_region, registry_connect_and_get, registry_host_in,
    registry_region_served_at, registry_socket_address,
};

/// The addresses the rows serve this emulator's own API at: two addresses of the loopback
/// interface and a name an operator serves the process under.
const SERVED_BASES: [(&str, &str); 3] = [
    ("a loopback literal", "https://127.0.0.1:9297"),
    ("another port of the loopback interface", "https://127.0.0.1:34567"),
    (
        "a name an operator serves the process under",
        "https://registry.emulator.test:8443",
    ),
];

/// The Regions the rows hold repositories in, of three partitions.
const HOLDING_REGIONS: [&str; 3] = ["us-west-2", "ap-southeast-2", "cn-north-1"];

/// The repository names the rows span — the forms `RepositoryName`'s pattern admits.
const REPOSITORY_NAMES: [&str; 3] = ["ab", "team/app", "a.b_c--d"];

/// The name RFC 6761 reserves for the loopback interface, which a stock resolver answers out of the
/// machine's own hosts file — together with every name under it, which that RFC reserves for the
/// same interface. Spelled out here rather than imported, so an announced host drifting into any
/// OTHER zone — which no resolver answers with this interface — fails these rows.
const LOOPBACK_NAME: &str = "localhost";

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// Assert that the `repositoryUri` of the `Repository` at `pointer` announces an address this
/// emulator answers on, followed by exactly `name`, and answer the
/// authority a client would dial.
fn assert_announces_a_served_registry_address(
    case: &str,
    body: &Value,
    pointer: &str,
    name: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_reference(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the repository's own name as the path of {uri:?}, got {path:?}"
    );
    assert_published_registry_authority(case, &authority);
    // Nothing of this emulator's own for a resolver to answer: an address literal, the name a
    // stock resolver answers from the machine's own hosts file, or a name under that zone, which
    // RFC 6761 reserves for the same interface — never a name in a zone somebody else's resolver
    // decides.
    let host = ::service_common::data_plane_addressing::host_only(&authority)
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let lowered = host.to_ascii_lowercase();
    assert!(
        host.parse::<std::net::IpAddr>().is_ok()
            || lowered == LOOPBACK_NAME
            || lowered.ends_with(&format!(".{LOOPBACK_NAME}")),
        "case {case:?}: expected an address a client dials with nothing of this emulator's own to \
         look up in {uri:?}, got the host {host:?}"
    );
    // And it NAMES the registry holding the repository, which is what a consumer recovers the
    // owning account and the Region from.
    assert!(
        ecr::state::registry_host_parts(&authority).is_some(),
        "case {case:?}: expected the registry holding the repository to be named by the labels of \
         the authority in {uri:?}, got {authority:?}"
    );
    authority
}

/// RULE: every `Repository`-shaped response announces its `repositoryUri` on the socket serving
/// the registry holding it — whatever Region holds the repository, whatever
/// the repository is named and whatever address this emulator is served at.
#[tokio::test]
async fn a_published_repository_uri_announces_the_port_serving_its_registry() {
    for (served_case, served_base) in SERVED_BASES {
        let (router, engine) = emulator_served_at_with_engine(served_base);
        for region in HOLDING_REGIONS {
            for name in REPOSITORY_NAMES {
                let case = format!("{served_case}, {region}, repository {name}");

                let created = ok_in_region(
                    &router,
                    &case,
                    region,
                    "CreateRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let announced = assert_announces_a_served_registry_address(
                    &case,
                    &created,
                    "/repository",
                    name,
                );

                // The PORT is the socket's own, as the core reports it. Read out of the
                // engine's record rather than composed, so an announcement made over any other
                // socket fails this row; the host AWS publishes for the registry, in AWS's own
                // zone, is never it.
                let aws_host = registry_host_in(region);
                assert_ne!(
                    announced, aws_host,
                    "case {case:?}: expected the socket serving this registry \
                     rather than the host AWS publishes, got {announced:?}"
                );
                let socket = registry_socket_address(&engine, region);
                assert_eq!(
                    ::service_common::data_plane_addressing::addressed_port(Some(&announced)),
                    ::service_common::data_plane_addressing::addressed_port(Some(&socket)),
                    "case {case:?}: expected the port of the socket the core bound for this \
                     registry, got {announced:?} against {socket:?}"
                );

                // WHICH registry that address serves is the registry holding the repository.
                let served = registry_region_served_at(&engine, &announced);
                assert_eq!(
                    served.as_deref(),
                    Some(region),
                    "case {case:?}: expected {announced:?} to serve this account's registry in \
                     {region:?}, got {served:?}"
                );

                // A client holding NOTHING BUT the announced value opens a connection to it and is
                // served this registry's own version check — which is what makes the value usable
                // rather than merely well shaped.
                let token = text(
                    &case,
                    &ok_in_region(&router, &case, region, "GetAuthorizationToken", &json!({})).await,
                    "/authorizationData/0/authorizationToken",
                );
                let (status, answered) =
                    registry_connect_and_get(&engine, &case, &announced, "/v2/", &token, None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the registry API to answer a connection opened to the \
                     announced {announced:?}, got HTTP {status} with {answered:?}"
                );

                // The socket's own bare address is SERVED beside that name:
                // a client holding the address reaches the same registry, which is
                // read here through the service's own resolution of an address rather than from
                // the composer alone.
                let served_address = registry_socket_address(&engine, region);
                let named = registry_region_served_at(&engine, &served_address);
                assert_eq!(
                    named.as_deref(),
                    Some(region),
                    "case {case:?}: expected the socket's own address {served_address:?} to be \
                     served beside {announced:?} for the registry in {region:?}, got {named:?}"
                );
                let (named_status, named_answer) =
                    registry_connect_and_get(&engine, &case, &served_address, "/v2/", &token, None)
                        .await;
                assert_eq!(
                    named_status, 200,
                    "case {case:?}: expected the registry API to answer a connection opened to \
                     {served_address:?}, got HTTP {named_status} with {named_answer:?}"
                );

                // The read-back and the delete announce the very same address.
                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read = assert_announces_a_served_registry_address(
                    &case,
                    &described,
                    "/repositories/0",
                    name,
                );
                assert_eq!(
                    read, announced,
                    "case {case:?}: expected the read to announce the address the create did, \
                     got {read:?} after {announced:?}"
                );

                let deleted = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DeleteRepository",
                    &json!({"repositoryName": name}),
                )
                .await;
                let echoed = assert_announces_a_served_registry_address(
                    &case,
                    &deleted,
                    "/repository",
                    name,
                );
                assert_eq!(
                    echoed, announced,
                    "case {case:?}: expected the delete to echo the address the create \
                     announced, got {echoed:?}"
                );
            }
        }
    }
}
