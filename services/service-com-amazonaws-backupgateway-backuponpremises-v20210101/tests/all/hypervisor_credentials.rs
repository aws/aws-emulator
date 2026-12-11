// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a hypervisor's CREDENTIALS: the `Username` and `Password` an
//! import states for a configuration, an update replaces, and a configuration test is
//! resolved against.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour
//! and the only way a request can see what an earlier one wrote is the shared store.
//!
//! The rule under test: a member an operation's model documents as metadata of the
//! resource is persisted by the write that states it and left alone by a write that does
//! not, so a later operation that resolves the resource answers from the last write — and
//! a member no response reports is persisted all the same, because what observes it is a
//! later request and not a read. Here that member is a credential:
//! `ImportHypervisorConfiguration` states the pair a configuration is imported with,
//! `UpdateHypervisor` "updates a hypervisor metadata, including its host, username, and
//! password", and `TestHypervisorConfiguration` — which validates "that backup gateway
//! can connect with the hypervisor and its resources" — resolves the pair a request states
//! against the configurations this service holds for the host, so a pair that is not one of
//! theirs is refused as the invalid request it is instead of reporting a connection that
//! was never made. A credential neither the request nor the record states is a credential
//! that contradicts nothing.
//!
//! The tables below span that class — pairs differing in form and in length (each
//! published bound of the modelled members), updates stating both members, one member and
//! neither, requests stating both, one and neither, records holding a pair and holding
//! none, and a host several records carry — rather than one recorded request.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{INVALID_PARAMETER, INVALID_PARAMETER_MESSAGE};

use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply};
use crate::hypervisor_configuration_test::{message_of, store_snapshot};

/// One `TestHypervisorConfiguration` request, stating each credential member on its own:
/// both are optional
/// (`smithy_query(query="operation",operation="TestHypervisorConfiguration")`), so a case
/// may state one, the other, both or neither. The sibling suites reach their own requests
/// through this one helper.
pub(crate) async fn test_with(
    router: &MultiServiceRouter,
    gateway_arn: &str,
    host: &str,
    username: Option<&str>,
    password: Option<&str>,
) -> Reply {
    let mut body = json!({ "GatewayArn": gateway_arn, "Host": host });
    if let Some(username) = username {
        body["Username"] = json!(username);
    }
    if let Some(password) = password {
        body["Password"] = json!(password);
    }
    call(router, "TestHypervisorConfiguration", &body).await
}

/// One `ImportHypervisorConfiguration` request, with the credentials it states, and the
/// ARN of the record it minted.
pub(crate) async fn import_with(
    router: &MultiServiceRouter,
    name: &str,
    host: &str,
    username: Option<&str>,
    password: Option<&str>,
) -> String {
    let mut body = json!({ "Name": name, "Host": host });
    if let Some(username) = username {
        body["Username"] = json!(username);
    }
    if let Some(password) = password {
        body["Password"] = json!(password);
    }
    let reply = call(router, "ImportHypervisorConfiguration", &body).await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: ImportHypervisorConfiguration must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .str_at("/HypervisorArn")
        .unwrap_or_else(|| panic!("no HypervisorArn in {:?}", reply.body))
        .to_string()
}

/// One `UpdateHypervisor` request carrying `members` beside the ARN.
async fn update(
    router: &MultiServiceRouter,
    hypervisor_arn: &str,
    members: &[(&str, String)],
) -> Reply {
    let mut body = json!({ "HypervisorArn": hypervisor_arn });
    for (member, value) in members {
        body[*member] = json!(value);
    }
    call(router, "UpdateHypervisor", &body).await
}

/// Credential pairs spanning the modelled members: `Username` is `@length(min: 1, max:
/// 100)` with pattern `^[ -\.0-\[\]-~]*[!-\.0-\[\]-~][ -\.0-\[\]-~]*$` and `Password` is
/// `@length(min: 1, max: 100)` with pattern `^[ -~]+$`
/// (`smithy_query(query="shape",shape="Username,Password")`).
///
/// The rows differ in form and in length, the extremes being each member's published
/// bounds, and none of them is the pair the issue that filed this rule cited.
pub(crate) fn credential_pairs() -> Vec<(&'static str, String, String)> {
    vec![
        (
            "a vSphere-style pair",
            "Administrator@vsphere.local".to_string(),
            "Pa55word!".to_string(),
        ),
        (
            "both at the 1-character minimum",
            "u".to_string(),
            "p".to_string(),
        ),
        (
            "both at the 100-character maximum",
            "u".repeat(100),
            "p".repeat(100),
        ),
        (
            "a username and a password carrying spaces",
            "domain admin".to_string(),
            "a pass phrase".to_string(),
        ),
        (
            "a password of every printable character the pattern accepts",
            "operator".to_string(),
            // `^[ -~]+$` is the printable ASCII range: 95 characters, inside the
            // member's 100-character maximum.
            (0x20u8..=0x7eu8).map(char::from).collect::<String>(),
        ),
    ]
}

/// `value` with its last character replaced by one both modelled patterns accept and that
/// the value does not already end with: a DIFFERENT credential of the same length, so it
/// stays inside the member's bounds even where `value` sits at the maximum.
pub(crate) fn a_different_credential(value: &str) -> String {
    let mut characters: Vec<char> = value.chars().collect();
    let last = characters
        .pop()
        .expect("a credential carries at least one character");
    characters.push(if last == 'z' { 'y' } else { 'z' });
    characters.into_iter().collect()
}

/// The credentials a request may state that are NOT the pair a record holds, each row
/// differing from it in one way: the username, the password, both, or one of them stated
/// alone.
pub(crate) fn credentials_that_are_not(
    username: &str,
    password: &str,
) -> Vec<(String, Option<String>, Option<String>)> {
    let other_username = a_different_credential(username);
    let other_password = a_different_credential(password);
    vec![
        (
            "another password".to_string(),
            Some(username.to_string()),
            Some(other_password.clone()),
        ),
        (
            "another username".to_string(),
            Some(other_username.clone()),
            Some(password.to_string()),
        ),
        (
            "neither the stored username nor the stored password".to_string(),
            Some(other_username.clone()),
            Some(other_password.clone()),
        ),
        (
            "another username alone, the password unstated".to_string(),
            Some(other_username),
            None,
        ),
        (
            "another password alone, the username unstated".to_string(),
            None,
            Some(other_password),
        ),
    ]
}

/// The refusal a configuration test takes for credentials that are not the ones the
/// configuration holds: the whole REQUEST is what the caller asked this service to judge,
/// so it is the common `ValidationException` at the 400 its `@httpError` declares with
/// `ErrorCode` `InvalidParameter` and the fixed sentence of that condition — the same
/// answer a `GatewayArn` with no gateway behind it takes.
fn assert_refused_as_an_invalid_request(case: &str, refused: &Reply) {
    assert_eq!(
        (
            refused.status,
            refused.code.as_deref(),
            refused.str_at("/ErrorCode"),
            message_of(refused).as_str(),
        ),
        (
            400,
            Some("ValidationException"),
            Some(INVALID_PARAMETER),
            INVALID_PARAMETER_MESSAGE,
        ),
        "case {case:?}: credentials the configuration does not hold must be refused with \
         400 ValidationException / ErrorCode {INVALID_PARAMETER}, got {} {:?}",
        refused.status,
        refused.body
    );
}

/// RULE: an import persists the credentials it states, so a configuration test passes for
/// that pair and is refused for any other — whatever the pair's form or length.
#[tokio::test]
async fn an_import_persists_the_credentials_it_states() {
    for (case, username, password) in credential_pairs() {
        // One store per row, so what a case asserts over is exactly what it wrote.
        let engine = build_engine();
        let router = build_router(&engine);
        let gateway = create(&router, "gw-credentials").await;
        let host = "198.51.100.21";
        import_with(
            &router,
            "hv-credentials",
            host,
            Some(&username),
            Some(&password),
        )
        .await;

        let before = store_snapshot(&engine);

        let passed = test_with(
            &router,
            &gateway,
            host,
            Some(&username),
            Some(&password),
        )
        .await;
        assert_eq!(
            passed.status, 200,
            "case {case:?}: the pair the import stated must connect, got {} {:?}",
            passed.status, passed.body
        );

        for (variant, stated_username, stated_password) in
            credentials_that_are_not(&username, &password)
        {
            let case = format!("{case} / {variant}");
            let refused = test_with(
                &router,
                &gateway,
                host,
                stated_username.as_deref(),
                stated_password.as_deref(),
            )
            .await;
            assert_refused_as_an_invalid_request(&case, &refused);
            assert_eq!(
                store_snapshot(&engine),
                before,
                "case {case:?}: a refused test must write nothing"
            );
        }
    }
}

/// One row of the update table: the members an update states beside the ARN, the pair a
/// configuration test must then connect with, and the pairs it must then refuse.
struct UpdateRow {
    case: &'static str,
    members: Vec<(&'static str, String)>,
    accepted: (String, String),
    refused: Vec<(String, String)>,
}

/// RULE: an update replaces the credentials it states and leaves the one it does not, so
/// the pair a later configuration test has to state is the one the last write left.
#[tokio::test]
async fn an_update_replaces_the_credentials_it_states_and_leaves_the_rest() {
    for (pair_case, username, password) in credential_pairs() {
        let new_username = a_different_credential(&username);
        let new_password = a_different_credential(&password);

        // The rows differ in WHICH credential members the update states — both, one,
        // neither — which is what the rule generalises over.
        let rows = vec![
            UpdateRow {
                case: "both credentials replaced",
                members: vec![
                    ("Username", new_username.clone()),
                    ("Password", new_password.clone()),
                ],
                accepted: (new_username.clone(), new_password.clone()),
                refused: vec![
                    (username.clone(), password.clone()),
                    (username.clone(), new_password.clone()),
                    (new_username.clone(), password.clone()),
                ],
            },
            UpdateRow {
                case: "the username alone replaced",
                members: vec![("Username", new_username.clone())],
                accepted: (new_username.clone(), password.clone()),
                refused: vec![
                    (username.clone(), password.clone()),
                    (new_username.clone(), new_password.clone()),
                ],
            },
            UpdateRow {
                case: "the password alone replaced",
                members: vec![("Password", new_password.clone())],
                accepted: (username.clone(), new_password.clone()),
                refused: vec![
                    (username.clone(), password.clone()),
                    (new_username.clone(), new_password.clone()),
                ],
            },
            UpdateRow {
                case: "an update that states no credential at all",
                members: vec![("Name", "hv-renamed".to_string())],
                accepted: (username.clone(), password.clone()),
                refused: vec![(new_username.clone(), new_password.clone())],
            },
        ];

        for UpdateRow {
            case: update_case,
            members,
            accepted,
            refused: refused_pairs,
        } in rows
        {
            let case = format!("{pair_case} / {update_case}");
            // One store per case, so each update is applied to a record carrying exactly
            // the pair the import stated.
            let engine = build_engine();
            let router = build_router(&engine);
            let gateway = create(&router, "gw-update-credentials").await;
            let host = "198.51.100.22";
            let arn = import_with(
                &router,
                "hv-update-credentials",
                host,
                Some(&username),
                Some(&password),
            )
            .await;

            let updated = update(&router, &arn, &members).await;
            assert_eq!(
                (updated.status, updated.str_at("/HypervisorArn")),
                (200, Some(arn.as_str())),
                "case {case:?}: the update must answer 200 with the record's ARN, got {} \
                 {:?}",
                updated.status,
                updated.body
            );

            let (accepted_username, accepted_password) = &accepted;
            let passed = test_with(
                &router,
                &gateway,
                host,
                Some(accepted_username),
                Some(accepted_password),
            )
            .await;
            assert_eq!(
                passed.status, 200,
                "case {case:?}: the pair the record now holds must connect, got {} {:?}",
                passed.status, passed.body
            );

            for (refused_username, refused_password) in &refused_pairs {
                let refused = test_with(
                    &router,
                    &gateway,
                    host,
                    Some(refused_username),
                    Some(refused_password),
                )
                .await;
                assert_refused_as_an_invalid_request(&case, &refused);
            }

            // The record is read back through the implemented reader: an update writes the
            // credentials beside the rest of the metadata and moves nothing else.
            let read = call(&router, "GetHypervisor", &json!({ "HypervisorArn": arn })).await;
            let expected_name = members
                .iter()
                .find(|(member, _)| *member == "Name")
                .map(|(_, value)| value.clone())
                .unwrap_or_else(|| "hv-update-credentials".to_string());
            assert_eq!(
                (
                    read.status,
                    read.str_at("/Hypervisor/Name"),
                    read.str_at("/Hypervisor/Host"),
                ),
                (200, Some(expected_name.as_str()), Some(host)),
                "case {case:?}: the record must report the metadata the update left, got {} \
                 {:?}",
                read.status,
                read.body
            );
        }
    }
}

/// One row of the unstated-credential table: a host whose configurations hold a known set
/// of members, the members a configuration test states for it, and whether it connects.
struct StatedRow {
    case: &'static str,
    host: &'static str,
    username: Option<&'static str>,
    password: Option<&'static str>,
    must_connect: bool,
}

/// RULE (its other half): a credential that is not STATED — by the request or by the
/// record — contradicts nothing, so a configuration test resolves only the members both
/// sides carry.
#[tokio::test]
async fn an_unstated_credential_contradicts_nothing() {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway = create(&router, "gw-unstated").await;

    // A configuration that holds a pair, and one that holds none: an import states the
    // credentials or it does not, and both are configurations this service holds.
    let (username, password) = ("vcenter-operator", "Tr0ub4dor&3");
    let with_credentials = "198.51.100.31";
    import_with(
        &router,
        "hv-with-credentials",
        with_credentials,
        Some(username),
        Some(password),
    )
    .await;
    let without_credentials = "198.51.100.32";
    import_with(
        &router,
        "hv-without-credentials",
        without_credentials,
        None,
        None,
    )
    .await;

    // A record holding only ONE of the two, which is what the members being independently
    // optional allows: an update states the password alone for a record imported with
    // neither.
    let password_only = "198.51.100.33";
    let password_only_arn =
        import_with(&router, "hv-password-only", password_only, None, None).await;
    let updated = update(
        &router,
        &password_only_arn,
        &[("Password", password.to_string())],
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "the update that states the password alone must answer 200, got {} {:?}",
        updated.status, updated.body
    );

    // The rows differ in which members the RECORD holds and which the REQUEST states, the
    // two sides the rule is about.
    let rows = vec![
        StatedRow {
            case: "a record holding a pair, tested with neither member",
            host: with_credentials,
            username: None,
            password: None,
            must_connect: true,
        },
        StatedRow {
            case: "a record holding a pair, tested with the stored username alone",
            host: with_credentials,
            username: Some(username),
            password: None,
            must_connect: true,
        },
        StatedRow {
            case: "a record holding a pair, tested with the stored password alone",
            host: with_credentials,
            username: None,
            password: Some(password),
            must_connect: true,
        },
        StatedRow {
            case: "a record holding a pair, tested with another username alone",
            host: with_credentials,
            username: Some("someone-else"),
            password: None,
            must_connect: false,
        },
        StatedRow {
            case: "a record holding no credential, tested with a pair",
            host: without_credentials,
            username: Some(username),
            password: Some(password),
            must_connect: true,
        },
        StatedRow {
            case: "a record holding no credential, tested with any other pair",
            host: without_credentials,
            username: Some("someone-else"),
            password: Some("another secret"),
            must_connect: true,
        },
        StatedRow {
            case: "a record holding no credential, tested with neither member",
            host: without_credentials,
            username: None,
            password: None,
            must_connect: true,
        },
        StatedRow {
            case: "a record holding only the password, tested with that password and any \
                   username",
            host: password_only,
            username: Some("someone-else"),
            password: Some(password),
            must_connect: true,
        },
        StatedRow {
            case: "a record holding only the password, tested with another password",
            host: password_only,
            username: None,
            password: Some("another secret"),
            must_connect: false,
        },
    ];

    for StatedRow {
        case,
        host,
        username: stated_username,
        password: stated_password,
        must_connect,
    } in rows
    {
        let reply = test_with(&router, &gateway, host, stated_username, stated_password).await;
        if must_connect {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a credential neither side states contradicts nothing, so \
                 the test must answer 200, got {} {:?}",
                reply.status, reply.body
            );
        } else {
            assert_refused_as_an_invalid_request(case, &reply);
        }
    }
}

/// RULE (its scope): a host is not a key, so a test passes when ANY configuration this
/// endpoint holds for the host accepts the pair the request states.
#[tokio::test]
async fn a_host_passes_when_any_configuration_it_holds_accepts_the_stated_pair() {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway = create(&router, "gw-several-records").await;
    let host = "198.51.100.41";

    let (first_username, first_password) = ("first-operator", "first secret!");
    let (second_username, second_password) = ("second-operator", "second secret!");
    import_with(
        &router,
        "hv-first",
        host,
        Some(first_username),
        Some(first_password),
    )
    .await;
    import_with(
        &router,
        "hv-second",
        host,
        Some(second_username),
        Some(second_password),
    )
    .await;

    for (case, username, password) in [
        ("the first record's pair", first_username, first_password),
        ("the second record's pair", second_username, second_password),
    ] {
        let passed = test_with(&router, &gateway, host, Some(username), Some(password)).await;
        assert_eq!(
            passed.status, 200,
            "case {case:?}: a pair one of the host's configurations holds must connect, got \
             {} {:?}",
            passed.status, passed.body
        );
    }

    // A pair that crosses the two records is no configuration either of them holds.
    for (case, username, password) in [
        (
            "the first username with the second password",
            first_username,
            second_password,
        ),
        (
            "the second username with the first password",
            second_username,
            first_password,
        ),
        ("neither record's pair", "third-operator", "third secret!"),
    ] {
        let refused = test_with(&router, &gateway, host, Some(username), Some(password)).await;
        assert_refused_as_an_invalid_request(case, &refused);
    }
}

/// RULE (what persisting a `@sensitive` member may NOT do): the credentials a write states
/// reach no response and no rendering of the store, because what observes them is a later
/// request and not a read.
#[tokio::test]
async fn a_stored_credential_is_reported_by_nothing() {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway = create(&router, "gw-no-leak").await;
    let host = "198.51.100.51";

    // Values distinctive enough that finding them in any rendering is finding the
    // credential itself, and not a substring of something else.
    let imported_username = "imported-username-7q3xk";
    let imported_password = "imported-password-9z8kv";
    let updated_username = "updated-username-4m1rt";
    let updated_password = "updated-password-6b5nd";

    let arn = import_with(
        &router,
        "hv-no-leak",
        host,
        Some(imported_username),
        Some(imported_password),
    )
    .await;
    let updated = update(
        &router,
        &arn,
        &[
            ("Username", updated_username.to_string()),
            ("Password", updated_password.to_string()),
        ],
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "the update must answer 200, got {} {:?}",
        updated.status, updated.body
    );

    // The update really took effect — otherwise the absence below would be the absence of
    // a credential nothing stored.
    let passed = test_with(
        &router,
        &gateway,
        host,
        Some(updated_username),
        Some(updated_password),
    )
    .await;
    assert_eq!(
        passed.status, 200,
        "the pair the update stated must connect, got {} {:?}",
        passed.status, passed.body
    );
    let refused = test_with(
        &router,
        &gateway,
        host,
        Some(imported_username),
        Some(imported_password),
    )
    .await;
    assert_refused_as_an_invalid_request("the superseded pair", &refused);

    // Every rendering a caller or a dump can reach: the update's own answer, each read of
    // the record, the refusal above, and the whole store.
    let read = call(&router, "GetHypervisor", &json!({ "HypervisorArn": arn })).await;
    let listed = call(&router, "ListHypervisors", &json!({})).await;
    let tags = call(
        &router,
        "ListTagsForResource",
        &json!({ "ResourceARN": arn }),
    )
    .await;
    let renderings: Vec<(&str, String)> = vec![
        ("the update's answer", render(&updated.body)),
        ("GetHypervisor", render(&read.body)),
        ("ListHypervisors", render(&listed.body)),
        ("ListTagsForResource", render(&tags.body)),
        ("the refusal", message_of(&refused)),
        ("the whole store", store_snapshot(&engine)),
    ];
    for (where_, rendering) in renderings {
        for credential in [
            imported_username,
            imported_password,
            updated_username,
            updated_password,
        ] {
            assert!(
                !rendering.contains(credential),
                "case {where_:?}: a credential must reach no rendering, found {credential:?} \
                 in {rendering:?}"
            );
        }
    }

    // And the reads still report the record, so the absence above is of the credentials
    // alone and not of the record.
    assert_eq!(
        (read.status, read.str_at("/Hypervisor/Host")),
        (200, Some(host)),
        "GetHypervisor must still report the record, got {} {:?}",
        read.status,
        read.body
    );
}

/// One JSON document as text, so a case can ask whether any value occurs anywhere in it.
fn render(body: &Value) -> String {
    serde_json::to_string(body).expect("a reply body re-serializes")
}
