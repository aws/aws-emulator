// SPDX-License-Identifier: CC0-1.0

//! Whether an authority this registry PUBLISHED is a socket of this emulator, read by the ONE
//! reading of that question.
//!
//! The rule under test: **an authority this service publishes for a repository is a `host:port`
//! whose host names the interface this emulator's listeners are bound on and whose port is a
//! port a socket of this process answers on, and that question is decided by a single reading
//! wherever it is asked — by this service, by its own suites, and by a consumer in another crate
//! that follows the published value.** The reading is
//! `service_common::data_plane_addressing::authority_names_a_bound_socket`, re-exported by this
//! crate as `state::authority_names_a_bound_socket` because the crate publishing such an address
//! is the one a reader of it already holds; a second implementation of the same question drifts
//! the moment the core binds, or stops binding, a spelling only one copy was taught, and then a
//! consumer accepts an address the services would refuse or refuses one they publish.
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for container
//! image `push` and `pull` operations"
//! (`smithy_query(query="doc",shape="Repository",member="repositoryUri")`), so what stands ahead
//! of its first `/` is an address a client DIALS — which is why the question "is this a socket
//! this emulator answers on" is asked of it at all, by this service when it publishes one and by
//! every consumer that reads one back.
//!
//! The first test drives that reading through the operations the value is published and read
//! back by (`CreateRepository`, `DescribeRepositories`), over rows that differ along what the
//! rule generalises over: the address the emulator's own API is served at, the Region whose
//! registry holds the repository, and the forms `RepositoryName` admits. The second holds the
//! reading itself against the forms a published authority may and may not take, so a value of
//! neither form is refused rather than admitted by a reading that says yes to everything.

use serde_json::{json, Value};

use service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::state::authority_names_a_bound_socket;

use crate::wire::{
    at, dialled_repository_reference, emulator_served_at_with_engine, ok_in_region,
    published_registry_authority, registry_host_in,
};

/// The addresses the rows serve this emulator's own API at: an IPv4 loopback socket, and a name
/// of an operator's own. What is published for a registry is the socket the core bound for it,
/// so neither address may change the verdict the reading reaches.
const SERVED_BASES: [(&str, &str); 2] = [
    ("an IPv4 loopback socket", "https://127.0.0.1:9297"),
    ("a name of an operator's own", "https://registry.emulator.test:8443"),
];

/// The Regions the rows hold repositories in: one commercial Region and one of GovCloud, whose
/// registries are served at sockets of their own.
const HOLDING_REGIONS: [&str; 2] = ["us-east-1", "us-gov-west-1"];

/// The repository names the rows span — the shortest `RepositoryName` admits and a namespaced
/// one, whose `/` is the delimiter a consumer splits the published value on:
///
/// ```text
/// smithy_query(query="shape",shape="RepositoryName")
/// ```
const REPOSITORY_NAMES: [&str; 2] = ["ab", "org/team/app"];

/// The port a URL in a zone AWS serves is dialled on, which the refused rows below write on such
/// a host so that the verdict turns on the HOST rather than on a missing port (RFC 9110 fixes
/// the `https` default at 443).
const IMPLICIT_HTTPS_PORT: u16 = 443;

/// The string at `pointer`, or a panic naming the case and the body that carried none.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    at(body, pointer)
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The authority of the `Repository` at `pointer`, held to the one reading of whether it is a
/// socket this emulator answers on, and to the socket the engine recorded for the registry of
/// `region`.
fn published_authority(
    case: &str,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    body: &Value,
    pointer: &str,
    region: &str,
    name: &str,
) -> String {
    let uri = text(case, body, &format!("{pointer}/repositoryUri"));
    let (authority, path) = dialled_repository_reference(case, &uri);
    assert_eq!(
        path, name,
        "case {case:?}: expected the path of {uri:?} to be the repository name {name:?}, got \
         {path:?}"
    );
    assert!(
        authority_names_a_bound_socket(&authority),
        "case {case:?}: expected the authority of {uri:?} to be a host:port of the interface \
         this emulator binds its listeners on, got {authority:?}"
    );
    assert_eq!(
        authority,
        published_registry_authority(engine, region),
        "case {case:?}: expected {uri:?} to carry the address recorded for the registry of \
         {region:?}, got {authority:?}"
    );
    authority
}

/// RULE: every authority this service publishes for a repository — on the create and on the read
/// that follows it — is admitted by the one reading of whether an authority is a `host:port` of
/// the interface this emulator's listeners are bound on, while the name AWS publishes for the
/// same registry is not.
#[tokio::test]
async fn a_published_repository_authority_is_a_socket_of_this_emulator() {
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
                let published =
                    published_authority(&case, &engine, &created, "/repository", region, name);

                let described = ok_in_region(
                    &router,
                    &case,
                    region,
                    "DescribeRepositories",
                    &json!({"repositoryNames": [name]}),
                )
                .await;
                let read =
                    published_authority(&case, &engine, &described, "/repositories/0", region, name);
                assert_eq!(
                    read, published,
                    "case {case:?}: expected the read to publish the authority the create did, \
                     got {read:?}"
                );

                // The reading is not vacuous: the name AWS serves this registry at, written with
                // the port an `https` client dials it on, is no socket of this process — which is
                // exactly why what is published is an address instead.
                let on_aws = format!("{}:{IMPLICIT_HTTPS_PORT}", registry_host_in(region));
                assert!(
                    !authority_names_a_bound_socket(&on_aws),
                    "case {case:?}: expected the name AWS serves this registry at to be no \
                     socket of this emulator, got {on_aws:?} admitted"
                );
            }
        }
    }
}

/// RULE: the one reading admits an authority exactly when it carries a port and a host naming the
/// interface this emulator's listeners are bound on.
#[test]
fn the_one_reading_admits_a_port_on_the_bound_interface_and_nothing_else() {
    // The rows span what the reading generalises over, on the loopback bind these suites run
    // under: the host's spelling (the loopback literal, another address of that block, the name
    // RFC 6761 reserves for it, a bracketed IPv6 loopback literal), the port (present, absent,
    // outside the range a TCP port is numbered in, not a number), and a host this emulator
    // answers nothing for — a routable address, a name of an operator's own, and the registry
    // host AWS publishes.
    let rows: &[(&str, bool)] = &[
        ("127.0.0.1:34567", true),
        ("127.9.9.9:1", true),
        ("localhost:34567", true),
        ("[::1]:34567", true),
        ("127.0.0.1", false),
        ("localhost", false),
        ("127.0.0.1:0", false),
        ("127.0.0.1:65536", false),
        ("127.0.0.1:registry", false),
        ("10.0.0.7:34567", false),
        ("registry.emulator.test:8443", false),
        ("000000000000.dkr.ecr.us-east-1.amazonaws.com:443", false),
        ("", false),
    ];
    for (authority, expected) in rows {
        let read = authority_names_a_bound_socket(authority);
        assert_eq!(
            read, *expected,
            "case {authority:?}: expected the reading to answer {expected}, got {read}"
        );
    }
}
