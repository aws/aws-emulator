// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WORDING of this service's refusals: the `CreateConnection`
//! request that names no provider, the `DeleteHost` of a host connections still hold, the
//! repository-link id that resolves to no link, the `ConnectionArn` a repository-link
//! request would associate a link with that resolves to no connection, the connection ARN
//! that is outside the expression this service advertises for one, the connection ARN that
//! resolves to no connection, the `ResourceArn` of a tagging call that resolves to no
//! resource of ANY kind this service holds, the pagination cursor this service cannot
//! interpret, and the value outside one of its enumerated types.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's
//! front door builds (`POST /` + `X-Amz-Target`, awsJson1_0 body), reusing the
//! `connection_lifecycle` suite's harness, so what is asserted here is the service's HTTP
//! behaviour and not a handler called directly.
//!
//! RULE: a refusal's message is the fixed template of the case it refuses — the service's
//! own wording, byte for byte — with only the request's own values (an ARN, an id, the
//! rejected value and the member it sat at), the model's own value sets and expressions and
//! the service framework's own fields filled into it. Nothing else of the emulator's state
//! enters it: a template that carries no count does not grow one because the store holds
//! several records, and a template's fixed labels keep their casing.
//!
//! Each rule below is asserted over a TABLE: the inputs differ along what the rule
//! generalises over (which other members the refused request carries, how many records
//! the refusal is about, which id or ARN resolved to nothing, which constraint a value
//! broke, and which operation refused it), and the message must be the same template in
//! every row.

use serde_json::{json, Value};

use super::connection_lifecycle::{
    error_code, error_message, connection_not_found_message, Emulator, ACCOUNT_ID, PROVIDER_TYPES,
    REGION,
};
// The crate's one reader of a resource's tags, which asserts the read itself succeeded and
// sorts what it reports; the suites below read it from there rather than holding a copy.
use super::repository_link_lifecycle::tags_of as reported_tags;

/// What `CreateConnection` answers a request that names neither `ProviderType` nor
/// `HostArn`, as a LITERAL: the point of asserting it is to pin what a client reads, so it
/// is not read back out of the constant the handler writes. Entirely fixed text — the
/// request contributes nothing to it.
const PROVIDER_REQUIRED_MESSAGE: &str = "Must specify either HostArn or ProviderType";

/// The tail the service framework appends to a refusal its Git-sync component raised; the
/// request id in front of it is the only per-run part of the message, so the assertions
/// below split the message on it rather than matching it.
const FRAMEWORK_TAIL_HEAD: &str =
    " (Service: CodeConnections; Status Code: 404; Error Code: ResourceNotFoundException; \
     Request ID: ";
/// See [`FRAMEWORK_TAIL_HEAD`].
const FRAMEWORK_TAIL_END: &str = "; Proxy: null)";

/// RULE: `CreateConnection` refuses a request that names no provider with one fixed
/// sentence — the same text whatever else the request carries, with nothing of the request
/// interpolated into it.
#[tokio::test]
async fn a_create_connection_naming_no_provider_is_refused_with_one_fixed_sentence() {
    let emulator = Emulator::new();

    // The rows differ in every OTHER member the request may carry: `ConnectionName` is
    // modelled `len 1..32, pattern ^[\s\S]*$`, so both published bounds, a name with
    // spaces and a name that looks like a provider are all in range, and `Tags` is the
    // only other optional member there is.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a plain name",
            json!({ "ConnectionName": "no-provider" }),
        ),
        (
            "the shortest published name (1)",
            json!({ "ConnectionName": "c" }),
        ),
        (
            "the longest published name (32)",
            json!({ "ConnectionName": "n".repeat(32) }),
        ),
        (
            "a name with spaces and punctuation",
            json!({ "ConnectionName": "my connection (dev)" }),
        ),
        (
            // A name that happens to read like a provider is still no provider.
            "a name that spells a provider type",
            json!({ "ConnectionName": "GitHub" }),
        ),
        (
            "tags supplied, still no provider",
            json!({
                "ConnectionName": "no-provider-tagged",
                "Tags": [{ "Key": "env", "Value": "dev" }],
            }),
        ),
    ];

    for (case, body) in rows {
        let (status, response) = emulator.call("CreateConnection", body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the request refused as invalid, got {status} {response:?}"
        );
        assert_eq!(
            error_message(&response),
            PROVIDER_REQUIRED_MESSAGE,
            "case {case:?}: wrong refusal message in {response:?}"
        );
    }

    // The positive control: naming a provider is accepted, so the refusal above is about
    // the missing provider and not about the request as a whole.
    let arn = emulator
        .create(
            "ProviderType alone",
            json!({ "ConnectionName": "direct", "ProviderType": "GitHub" }),
        )
        .await;
    let (status, response) = emulator
        .call("GetConnection", json!({ "ConnectionArn": arn }))
        .await;
    assert_eq!(
        status, 200,
        "the accepted connection must be readable back, got {status} {response:?}"
    );
}

/// RULE: `DeleteHost` refuses a host connections are still associated with by naming that
/// host — the `HostArn` the request supplied — and reports nothing of the emulator's own
/// state: the message is the same whether one connection or many still hold the host.
#[tokio::test]
async fn deleting_a_host_connections_hold_names_the_host_and_counts_nothing() {
    // The rows differ in how many connections hold the host — what a count-carrying
    // message would vary with — and in how many hold another host.
    let rows = [
        ("one connection holds the host", 1usize, 0usize),
        ("two connections hold the host", 2, 1),
        ("five connections hold the host", 5, 2),
    ];

    let mut messages: Vec<(String, String, String)> = Vec::new();
    for (case, attached, elsewhere) in rows {
        let emulator = Emulator::new();
        let host = emulator.create_host("busy-host").await;
        let other_host = emulator.create_host("other-host").await;

        for index in 0..attached {
            emulator
                .create(
                    case,
                    json!({
                        "ConnectionName": format!("attached-{index}"),
                        "HostArn": host,
                    }),
                )
                .await;
        }
        for index in 0..elsewhere {
            emulator
                .create(
                    case,
                    json!({
                        "ConnectionName": format!("elsewhere-{index}"),
                        "HostArn": other_host,
                    }),
                )
                .await;
        }

        let (status, response) = emulator
            .call("DeleteHost", json!({ "HostArn": &host }))
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ResourceUnavailableException"),
            "case {case:?}: expected the delete refused as unavailable, got {status} \
             {response:?}"
        );
        let message = error_message(&response);
        assert_eq!(
            message,
            format!("There exist connections for host {host}, host cannot be deleted"),
            "case {case:?}: wrong refusal message in {response:?}"
        );
        messages.push((case.to_string(), host, message));
    }

    // One template for every row: replacing each row's own host ARN with a placeholder
    // leaves the SAME text, so nothing that varies between the rows (how many connections
    // hold the host) reached the message.
    let templates: Vec<String> = messages
        .iter()
        .map(|(_, host, message)| message.replace(host.as_str(), "<HostArn>"))
        .collect();
    assert!(
        templates.windows(2).all(|pair| pair[0] == pair[1]),
        "every row must word the refusal with one template, got {templates:?} for {:?}",
        messages.iter().map(|(case, ..)| case).collect::<Vec<_>>()
    );
}

/// RULE: a `RepositoryLinkId` that resolves to no link is refused with the repository-link
/// surface's own template — the account the lookup was made in and the id that resolved to
/// nothing, under fixed labels whose casing is part of the text — wherever a request
/// addresses a link by its id, and whatever the id is.
#[tokio::test]
async fn an_absent_repository_link_reads_the_same_template_in_every_operation() {
    let emulator = Emulator::new();
    let connection = emulator
        .create(
            "the backing connection",
            json!({ "ConnectionName": "link-owner", "ProviderType": "GitHub" }),
        )
        .await;

    // One id a link really had and a delete has freed, so the refusal is about a link that
    // is GONE and not only about one that never was.
    let (status, created) = emulator
        .call(
            "CreateRepositoryLink",
            json!({
                "ConnectionArn": connection,
                "OwnerId": "an-owner",
                "RepositoryName": "a-repository",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected CreateRepositoryLink to answer 200, got {status} {created:?}"
    );
    let deleted_id = created["RepositoryLinkInfo"]["RepositoryLinkId"]
        .as_str()
        .unwrap_or_else(|| panic!("no RepositoryLinkId in {created:?}"))
        .to_string();
    let (status, response) = emulator
        .call(
            "DeleteRepositoryLink",
            json!({ "RepositoryLinkId": &deleted_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected DeleteRepositoryLink to answer 200, got {status} {response:?}"
    );

    // The ids: the freed one, and several that were never minted. `RepositoryLinkId` is
    // modelled `pattern ^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`,
    // so the hex may be in either case and every digit may be zero.
    let ids: Vec<(&str, String)> = vec![
        ("an id a delete has freed", deleted_id),
        (
            "an id never minted",
            "8dfee30f-55d2-4e61-8b61-000000000001".to_string(),
        ),
        (
            "an id in upper-case hex",
            "8DFEE30F-55D2-4E61-8B61-00000000ABCD".to_string(),
        ),
        (
            "the all-zero id",
            "00000000-0000-0000-0000-000000000000".to_string(),
        ),
        (
            "the all-f id",
            "ffffffff-ffff-ffff-ffff-ffffffffffff".to_string(),
        ),
    ];

    // Both operations that address a link by its id and answer out of this template; the
    // sync-status reader words it from the same formatter and is asserted in
    // `repository_sync_status.rs`.
    for (id_case, id) in &ids {
        for (operation, body) in [
            (
                "GetRepositoryLink",
                json!({ "RepositoryLinkId": id }),
            ),
            (
                "UpdateRepositoryLink",
                json!({ "RepositoryLinkId": id, "ConnectionArn": &connection }),
            ),
        ] {
            let case = format!("{operation} / {id_case}");
            let (status, response) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: expected the modelled absence, got {status} {response:?}"
            );
            let message = error_message(&response);
            let expected_head = format!(
                "Repository not found for accountId: {ACCOUNT_ID} and uuid: \
                 {id}{FRAMEWORK_TAIL_HEAD}"
            );
            assert!(
                message.starts_with(&expected_head),
                "case {case:?}: expected the refusal to open with {expected_head:?}, got \
                 {message:?}"
            );
            assert!(
                message.ends_with(FRAMEWORK_TAIL_END),
                "case {case:?}: expected the refusal to end with {FRAMEWORK_TAIL_END:?}, \
                 got {message:?}"
            );
            // The label is fixed text: its casing is part of what a client matches on, so
            // no other casing of it may appear.
            assert!(
                !message.contains("and UUID:"),
                "case {case:?}: the fixed label must read lower-case 'and uuid:', got \
                 {message:?}"
            );
            // The request id between the two halves is the only per-run field, and it is
            // there: the tail a client parses is complete.
            let request_id = message
                .strip_prefix(expected_head.as_str())
                .and_then(|rest| rest.strip_suffix(FRAMEWORK_TAIL_END))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the refusal is not this template: {message:?}")
                });
            assert!(
                !request_id.is_empty() && !request_id.contains(';'),
                "case {case:?}: expected one request id in the tail, got {request_id:?} \
                 from {message:?}"
            );
        }
    }
}

/// What a repository-link request that names a connection this account does not hold is
/// refused with, as a LITERAL: the point of asserting it is to pin what a client reads, so
/// it is not read back out of the formatter the handlers write. The only variable part is
/// the ARN the request supplied.
fn dangling_connection_message(connection_arn: &str) -> String {
    format!("Connection {connection_arn} does not exist")
}

/// The dangling `ConnectionArn` rows, differing along everything the modelled value
/// admits: the partition, the service namespace, the region, the account the ARN names,
/// the resource segment and the length. Every one satisfies `ConnectionArn`'s modelled
/// `@length 0..256` and `pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$`
/// (`smithy_query(query="shape", shape="ConnectionArn")`), so what answers is the
/// handler's resolution against the connection store and not the framework's validation.
fn dangling_connection_arns() -> Vec<(&'static str, String)> {
    let this_endpoint = format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:connection/");
    // The published upper bound of the modelled length: the longest value a request may
    // carry at all.
    let longest = format!(
        "{this_endpoint}{}",
        "a".repeat(256 - this_endpoint.chars().count())
    );
    vec![
        (
            "the all-zero connection id",
            format!("{this_endpoint}00000000-0000-0000-0000-000000000000"),
        ),
        (
            "a connection id this emulator never minted",
            format!("{this_endpoint}9f8e7d6c-5b4a-4938-8271-605f4e3d2c1b"),
        ),
        (
            "a connection in another region",
            format!(
                "arn:aws:codestar-connections:eu-central-1:{ACCOUNT_ID}:connection/\
                 11111111-2222-3333-4444-555555555555"
            ),
        ),
        (
            "a connection of another account",
            "arn:aws:codestar-connections:us-west-2:210987654321:connection/\
             11111111-2222-3333-4444-555555555555"
                .to_string(),
        ),
        (
            "a partition the modelled pattern admits",
            format!(
                "arn:aws-us-gov:codestar-connections:us-gov-west-1:{ACCOUNT_ID}:connection/\
                 11111111-2222-3333-4444-555555555555"
            ),
        ),
        (
            "this API's current service namespace",
            format!("arn:aws:codeconnections:{REGION}:{ACCOUNT_ID}:connection/absent"),
        ),
        (
            "a resource segment that is not a connection at all",
            format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:host/not-a-connection"),
        ),
        ("the longest ARN the modelled length admits (256)", longest),
    ]
}

/// RULE: a repository-link request that would associate a link with a `ConnectionArn`
/// resolving to no connection this account holds is refused as invalid input with ONE
/// fixed template — `Connection `, the ARN the request supplied, ` does not exist` — in
/// every operation that resolves such a reference, whatever the ARN looks like. The
/// template carries no documentation preamble, does not name the member the value came
/// from and says nothing about the account.
#[tokio::test]
async fn a_connection_arn_naming_no_connection_reads_one_fixed_template() {
    let emulator = Emulator::new();
    let connection = emulator
        .create(
            "the backing connection",
            json!({ "ConnectionName": "link-owner", "ProviderType": "GitHub" }),
        )
        .await;

    // A link that really exists, so `UpdateRepositoryLink` gets past its own id
    // resolution and refuses on the CONNECTION the request names.
    let (status, created) = emulator
        .call(
            "CreateRepositoryLink",
            json!({
                "ConnectionArn": &connection,
                "OwnerId": "an-owner",
                "RepositoryName": "a-repository",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected CreateRepositoryLink to answer 200, got {status} {created:?}"
    );
    let link_id = created["RepositoryLinkInfo"]["RepositoryLinkId"]
        .as_str()
        .unwrap_or_else(|| panic!("no RepositoryLinkId in {created:?}"))
        .to_string();

    let mut templates: Vec<(String, String)> = Vec::new();
    for (arn_case, connection_arn) in dangling_connection_arns() {
        for (operation, body) in [
            (
                "CreateRepositoryLink",
                json!({
                    "ConnectionArn": &connection_arn,
                    "OwnerId": "an-owner",
                    "RepositoryName": "another-repository",
                }),
            ),
            (
                "UpdateRepositoryLink",
                json!({ "RepositoryLinkId": &link_id, "ConnectionArn": &connection_arn }),
            ),
        ] {
            let case = format!("{operation} / {arn_case}");
            let (status, response) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "InvalidInputException"),
                "case {case:?}: expected the reference refused as invalid input, got \
                 {status} {response:?}"
            );
            let message = error_message(&response);
            assert_eq!(
                message,
                dangling_connection_message(&connection_arn),
                "case {case:?}: wrong refusal message in {response:?}"
            );
            // The three things AWS's template does NOT carry, asserted on their own so a
            // regression names which one came back.
            assert!(
                !message.contains("The input is not valid."),
                "case {case:?}: the refusal must not open with the exception's \
                 documentation sentence, got {message:?}"
            );
            assert!(
                !message.contains("ConnectionArn"),
                "case {case:?}: the refusal must not name the input member, got {message:?}"
            );
            assert!(
                !message.contains("account"),
                "case {case:?}: the refusal must say nothing about the account, got \
                 {message:?}"
            );
            assert!(
                response["RepositoryLinkInfo"].is_null(),
                "case {case:?}: a refusal must carry no record, got {response:?}"
            );
            templates.push((
                case,
                message.replace(connection_arn.as_str(), "<ConnectionArn>"),
            ));
        }
    }

    // One template for every row and both operations: with each row's own ARN replaced by
    // a placeholder the text is identical, so nothing that varies between the rows — the
    // ARN's partition, region, account or length, or which operation refused it — reached
    // the message.
    assert!(
        templates.windows(2).all(|pair| pair[0].1 == pair[1].1),
        "every row must word the refusal with one template, got {templates:?}"
    );

    // The positive controls: the refusals above are about the connection the request
    // names and not about the requests themselves — the same update with a connection
    // this account DOES hold is accepted and is what the reader serves afterwards, and
    // the refused creates registered nothing.
    let second_connection = emulator
        .create(
            "a second real connection",
            json!({ "ConnectionName": "link-owner-2", "ProviderType": "GitHub" }),
        )
        .await;
    let (status, response) = emulator
        .call(
            "UpdateRepositoryLink",
            json!({ "RepositoryLinkId": &link_id, "ConnectionArn": &second_connection }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the update at a real connection to answer 200, got {status} {response:?}"
    );
    let (status, read) = emulator
        .call("GetRepositoryLink", json!({ "RepositoryLinkId": &link_id }))
        .await;
    assert_eq!(
        status, 200,
        "expected GetRepositoryLink to answer 200, got {status} {read:?}"
    );
    assert_eq!(
        read["RepositoryLinkInfo"]["ConnectionArn"].as_str(),
        Some(second_connection.as_str()),
        "expected the reader to serve the association the accepted update wrote, got \
         {read:?}"
    );
    let (status, listed) = emulator.call("ListRepositoryLinks", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListRepositoryLinks to answer 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed["RepositoryLinks"].as_array().map(Vec::len),
        Some(1),
        "expected the refused creates to have registered nothing, got {listed:?}"
    );
}

/// The expression this service advertises for a connection ARN, as a LITERAL: the point of
/// asserting it is to pin what a client that re-applies the advertised expression locally
/// reads, so it is not read back out of the constant the service states it from. It is
/// written unanchored, which is the form a constraint clause quotes.
const ADVERTISED_CONNECTION_ARN_PATTERN: &str = r"arn:aws(-[\w]+)*:(codestar-connections|codeconnections):[a-z0-9\-]+:[0-9]{12}:connection\/[\w\-]+";

/// The whole constraint-refusal envelope for one offending value, as a LITERAL template:
/// the count, the rejected value, the member path the API spells and the requirement.
fn one_validation_error(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// RULE: a request whose connection-ARN member carries a value the service does not accept
/// there is refused as invalid input, and the clause advertises the CONNECTION-SCOPED
/// expression this service holds such a member to — its own namespace, a region, a 12-digit
/// account and a `connection/<id>` resource — rather than the generic any-service ARN
/// expression the published model declares for the member. The rejected value and the
/// member path are the request's own.
#[tokio::test]
async fn a_refused_connection_arn_advertises_the_services_own_expression() {
    let emulator = Emulator::new();
    let good = emulator
        .create(
            "the backing connection",
            json!({ "ConnectionName": "link-owner", "ProviderType": "GitHub" }),
        )
        .await;

    // Each row is outside the member's MODELLED pattern
    // `^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$` (`smithy_query(query="shape",
    // shape="ConnectionArn")`), so the boundary walk is what refuses it; the rows differ in
    // which field of the ARN is wrong — the account field's width in either direction and
    // its alphabet, a missing resource field, and the partition.
    let refused: Vec<(&str, String)> = vec![
        (
            "an account field one digit short",
            format!("arn:aws:codestar-connections:{REGION}:12345678901:connection/absent"),
        ),
        (
            "an account field one digit too long",
            format!("arn:aws:codestar-connections:{REGION}:0000000000000:connection/absent"),
        ),
        (
            "an account field that is not all digits",
            format!("arn:aws:codestar-connections:{REGION}:00000000000a:connection/absent"),
        ),
        (
            "no resource field at all",
            format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}"),
        ),
        (
            "a partition the expression does not admit",
            format!("arn:notaws:codestar-connections:{REGION}:{ACCOUNT_ID}:connection/absent"),
        ),
    ];

    // A real link id, so `UpdateRepositoryLink` is refused on the ARN it carries and not on
    // an id of the wrong shape.
    let (status, created) = emulator
        .call(
            "CreateRepositoryLink",
            json!({
                "ConnectionArn": &good,
                "OwnerId": "an-owner",
                "RepositoryName": "a-repository",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the backing link to be created, got {status} {created:?}"
    );
    let link_id = created["RepositoryLinkInfo"]["RepositoryLinkId"]
        .as_str()
        .unwrap_or_else(|| panic!("no RepositoryLinkId in {created:?}"))
        .to_string();

    for (arn_case, connection_arn) in &refused {
        // Every operation of this service whose input binds a connection ARN
        // (`smithy_query(query="operation")` on each).
        for (operation, body) in [
            (
                "GetConnection",
                json!({ "ConnectionArn": connection_arn }),
            ),
            (
                "DeleteConnection",
                json!({ "ConnectionArn": connection_arn }),
            ),
            (
                "CreateRepositoryLink",
                json!({
                    "ConnectionArn": connection_arn,
                    "OwnerId": "an-owner",
                    "RepositoryName": "another-repository",
                }),
            ),
            (
                "UpdateRepositoryLink",
                json!({ "RepositoryLinkId": &link_id, "ConnectionArn": connection_arn }),
            ),
        ] {
            let case = format!("{operation} / {arn_case}");
            let (status, response) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the value refused as invalid, got {status} \
                 {response:?}"
            );
            let message = error_message(&response);
            assert_eq!(
                message,
                one_validation_error(
                    connection_arn,
                    "connectionArn",
                    &format!(
                        "Member must satisfy regular expression pattern: \
                         {ADVERTISED_CONNECTION_ARN_PATTERN}"
                    ),
                ),
                "case {case:?}: wrong refusal message in {response:?}"
            );
            // The generic expression the model declares for the member is what a client
            // must NOT be told it may satisfy, asserted on its own so a regression names
            // which text came back.
            assert!(
                !message.contains(r"Member must satisfy regular expression pattern: ^arn:aws"),
                "case {case:?}: the clause must not quote the modelled any-service \
                 expression, got {message:?}"
            );
        }
    }

    // The positive control: an ARN the advertised expression admits gets past the boundary
    // and is answered by the handler — the service's absence sentence for one that names no
    // connection, and the stored record for one that does.
    let absent = format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:connection/absent");
    let (status, response) = emulator
        .call("GetConnection", json!({ "ConnectionArn": &absent }))
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, "ResourceNotFoundException"),
        "expected an admitted ARN to reach the lookup, got {status} {response:?}"
    );
    let real = emulator
        .create(
            "a connection the advertised expression admits",
            json!({ "ConnectionName": "advertised", "ProviderType": "GitHub" }),
        )
        .await;
    let (status, response) = emulator
        .call("GetConnection", json!({ "ConnectionArn": &real }))
        .await;
    assert_eq!(
        status, 200,
        "expected the minted ARN to resolve, got {status} {response:?}"
    );
}

/// RULE: a connection ARN that names no connection this account holds is refused as the
/// modelled absence with ONE FIXED sentence, in every operation that resolves a connection
/// by ARN and whatever the ARN looks like — `No connection exists with the ARN`, which
/// interpolates nothing of the request: not the account field, not the region, not the
/// resource id, not the ARN itself.
#[tokio::test]
async fn an_absent_connection_is_refused_with_one_fixed_sentence() {
    let emulator = Emulator::new();
    // One connection that really exists, so the refusals below come from the lookup and not
    // from an empty store, and one its delete has freed.
    emulator
        .create(
            "a connection that stays",
            json!({ "ConnectionName": "kept", "ProviderType": "GitHub" }),
        )
        .await;
    let freed = emulator
        .create(
            "a connection the delete below frees",
            json!({ "ConnectionName": "freed", "ProviderType": "Bitbucket" }),
        )
        .await;
    let (status, response) = emulator
        .call("DeleteConnection", json!({ "ConnectionArn": &freed }))
        .await;
    assert_eq!(
        status, 200,
        "expected the delete to answer 200, got {status} {response:?}"
    );

    // The rows the repository-link surface is asserted over — every partition, namespace,
    // region, account, resource kind and length the modelled member admits — plus the ARN a
    // delete has just freed, which resolves to nothing for the same reason.
    let mut arns = dangling_connection_arns();
    arns.push(("a connection a delete has freed", freed));

    for (arn_case, connection_arn) in &arns {
        // The connection readers address a CONNECTION whatever the ARN names, so every row
        // reaches them; a tag operation addresses a resource of any kind and words the kind
        // the ARN names, so only the rows whose resource segment is a connection's reach it.
        let mut operations: Vec<(&str, Value)> = vec![
            (
                "GetConnection",
                json!({ "ConnectionArn": connection_arn }),
            ),
            (
                "DeleteConnection",
                json!({ "ConnectionArn": connection_arn }),
            ),
        ];
        if connection_arn.contains(":connection/") {
            operations.extend([
                (
                    "TagResource",
                    json!({ "ResourceArn": connection_arn, "Tags": [{ "Key": "env", "Value": "dev" }] }),
                ),
                (
                    "UntagResource",
                    json!({ "ResourceArn": connection_arn, "TagKeys": ["env"] }),
                ),
                (
                    "ListTagsForResource",
                    json!({ "ResourceArn": connection_arn }),
                ),
            ]);
        }
        for (operation, body) in operations {
            let case = format!("{operation} / {arn_case}");
            let (status, response) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: expected the modelled absence, got {status} {response:?}"
            );
            let message = error_message(&response);
            // One sentence for every row and every operation, carrying nothing of the
            // request — the ARN it supplied included.
            assert_eq!(
                message,
                connection_not_found_message(connection_arn),
                "case {case:?}: wrong refusal message in {response:?}"
            );
        }
    }
}

/// RULE (the same one, on the DELETE path): once a connection is gone, every operation
/// that resolves it answers that one fixed sentence, whatever the connection was — its
/// provider and its name contribute nothing to the text, so a repeat delete, a read and a tag
/// of a deleted connection are indistinguishable from an ARN that never named anything.
#[tokio::test]
async fn a_deleted_connection_reads_the_same_sentence_whatever_it_was() {
    let emulator = Emulator::new();

    // One row per value of the model's own `ProviderType` set (`PROVIDER_TYPES`, the
    // generated catalog) crossed with the published `ConnectionName` length bounds, so what
    // the connection WAS varies across every dimension a create may state.
    let mut rows: Vec<(String, String)> = Vec::new();
    for (index, provider) in PROVIDER_TYPES.iter().enumerate() {
        for length in [1usize, 32] {
            let name = format!("{index}{}", "c".repeat(length - 1));
            let case = format!("{provider}/name-len-{length}");
            let arn = emulator
                .create(
                    &case,
                    json!({ "ConnectionName": name, "ProviderType": provider }),
                )
                .await;
            // Tag it, so the tagging surface has a record to lose with the connection.
            let (status, response) = emulator
                .call(
                    "TagResource",
                    json!({ "ResourceArn": &arn, "Tags": [{ "Key": "env", "Value": "dev" }] }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected TagResource to answer 200, got {status} {response:?}"
            );
            rows.push((case, arn));
        }
    }

    for (case, arn) in &rows {
        let (status, response) = emulator
            .call("DeleteConnection", json!({ "ConnectionArn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to answer 200, got {status} {response:?}"
        );

        for (operation, body) in [
            ("GetConnection", json!({ "ConnectionArn": arn })),
            // The repeat delete: the same ARN, now resolving to nothing.
            ("DeleteConnection", json!({ "ConnectionArn": arn })),
            (
                "TagResource",
                json!({ "ResourceArn": arn, "Tags": [{ "Key": "env", "Value": "dev" }] }),
            ),
            (
                "UntagResource",
                json!({ "ResourceArn": arn, "TagKeys": ["env"] }),
            ),
            ("ListTagsForResource", json!({ "ResourceArn": arn })),
        ] {
            let case = format!("{operation} / {case}");
            let (status, response) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: expected the modelled absence, got {status} {response:?}"
            );
            let message = error_message(&response);
            assert_eq!(
                message,
                connection_not_found_message(arn),
                "case {case:?}: wrong refusal message in {response:?}"
            );
            // Nothing of what the connection WAS reaches the sentence: not its provider,
            // not its name, and not the ARN that named it.
            for part in ["GitHub", "Bitbucket", arn.as_str()] {
                assert!(
                    !message.contains(part),
                    "case {case:?}: the refusal must not carry {part:?}, got {message:?}"
                );
            }
        }
    }
}

/// What an unusable pagination cursor reads, as a LITERAL: entirely fixed text, written out
/// here rather than read back out of the constant the service states it from.
const INVALID_TOKEN_MESSAGE: &str =
    "The provided token is not valid. Make sure the value is a valid token.";

/// The published maximum of every ARN member of this service (`ConnectionArn`, `HostArn` and
/// the tag operations' `AmazonResourceName` are each modelled `@length` 0..256 —
/// `smithy_query(query="shape", shape="ConnectionArn,HostArn")`), so a value refused for
/// breaking it is at least one character longer than this.
const ARN_MAX_LENGTH: usize = 256;

/// RULE: a constraint clause quotes the value the request carried AS IT CARRIED IT, however
/// long that value was — never a prefix of it and never a byte count, neither of which any
/// caller sent. The rows differ in how far past the published maximum the value is and in
/// which ARN member of which operation carried it.
#[tokio::test]
async fn a_refused_value_is_quoted_as_the_request_carried_it() {
    let emulator = Emulator::new();

    // Every row is an ARN of the form the member's modelled pattern admits whose RESOURCE
    // segment is padded past the published length maximum, so the length is the one
    // constraint broken and the whole value is what the clause has to quote.
    let over_long = |prefix: &str, over_by: usize| -> String {
        let padding = ARN_MAX_LENGTH + over_by - prefix.chars().count();
        format!("{prefix}{}", "0".repeat(padding))
    };
    let connection = format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:connection/");
    let host = format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:host/");

    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "DeleteConnection, one character past the maximum",
            "DeleteConnection",
            "ConnectionArn",
            over_long(&connection, 1),
        ),
        (
            "GetConnection, far past it",
            "GetConnection",
            "ConnectionArn",
            over_long(&connection, 744),
        ),
        (
            "GetHost, one character past the maximum",
            "GetHost",
            "HostArn",
            over_long(&host, 1),
        ),
        (
            "DeleteHost, far past it",
            "DeleteHost",
            "HostArn",
            over_long(&host, 300),
        ),
    ];

    for (case, operation, member, value) in rows {
        let (status, response) = emulator
            .call(operation, json!({ member: &value }))
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the value refused as invalid, got {status} {response:?}"
        );
        let message = error_message(&response);
        // The member path as the API spells it in lowerCamel, which is what the walk reports.
        let path = format!(
            "{}{}",
            member[..1].to_lowercase(),
            &member[1..]
        );
        assert_eq!(
            message,
            one_validation_error(
                &value,
                &path,
                &format!("Member must have length less than or equal to {ARN_MAX_LENGTH}"),
            ),
            "case {case:?}: wrong refusal message in {response:?}"
        );
        // The two shapes of elided echo a clause must never carry, asserted on their own so a
        // regression names which one came back.
        assert!(
            !message.contains("... ["),
            "case {case:?}: the clause must quote the value, not a prefix of it, got \
             {message:?}"
        );
        assert!(
            !message.contains(&format!("{} bytes", value.len())),
            "case {case:?}: the clause must quote the value, not its byte count, got \
             {message:?}"
        );
    }
}

/// RULE: a pagination cursor this service READ and could not interpret — one past the published
/// ceiling of the member it arrived in, which this service reads a cursor past, or one it
/// admits that names no page this service issued — is refused with ONE fixed sentence, on every
/// paginated listing, and the submitted token is never quoted back. Every constraint of that
/// member the service applies as the model declares it — the length floor, the expression — and
/// a value past the longest cursor it reads at all keep the framework's own constraint clause.
#[tokio::test]
async fn an_unusable_pagination_token_reads_one_fixed_sentence() {
    let emulator = Emulator::new();
    // Records to page over, so the refusals come from the cursor and not from an empty
    // store.
    emulator.create_host("paged-host").await;
    emulator
        .create(
            "a connection to page over",
            json!({ "ConnectionName": "paged", "ProviderType": "GitHub" }),
        )
        .await;

    // `NextToken` is modelled `len 1..1024, pattern ^.*$`
    // (`smithy_query(query="operation", operation="ListConnections,ListHosts")`), so the rows
    // span both sides of that ceiling: values the walk refuses for breaking it, which this
    // service still reads as cursors, and values it admits that name no page this service
    // issued.
    let floor_clause = one_validation_error(
        "",
        "nextToken",
        "Member must have length greater than or equal to 1",
    );
    // A value outside the member's modelled EXPRESSION is a constraint this service applies as
    // the model declares it, so its clause quotes that expression as the model writes it.
    let line_break_token = "0000000000000000\n";
    let expression_clause = one_validation_error(
        line_break_token,
        "nextToken",
        r"Member must satisfy regular expression pattern: ^.*$",
    );
    // The longest cursor this service reads at all is the maximum its own cursor shape
    // declares (`smithy_query(query="shape", shape="SharpNextToken")` gives `@length` 1..2048),
    // so a value past THAT is stated as the length violation it is, naming that maximum.
    let past_the_cursor_maximum = one_validation_error(
        &"A".repeat(2049),
        "nextToken",
        "Member must have length less than or equal to 2048",
    );
    let tokens: Vec<(&str, String, &str)> = vec![
        (
            "one character past the modelled ceiling",
            "A".repeat(1025),
            INVALID_TOKEN_MESSAGE,
        ),
        (
            "far past it, as a recorded token is",
            "A".repeat(2048),
            INVALID_TOKEN_MESSAGE,
        ),
        (
            "not a cursor at all",
            "not-a-token".to_string(),
            INVALID_TOKEN_MESSAGE,
        ),
        (
            "sixteen non-hex characters",
            "zzzzzzzzzzzzzzzz".to_string(),
            INVALID_TOKEN_MESSAGE,
        ),
        (
            "a cursor one character short",
            "000000000000000".to_string(),
            INVALID_TOKEN_MESSAGE,
        ),
        (
            "a cursor with a leading space",
            " 000000000000000".to_string(),
            INVALID_TOKEN_MESSAGE,
        ),
        (
            "a cursor at the published maximum length",
            "t".repeat(1024),
            INVALID_TOKEN_MESSAGE,
        ),
        (
            "empty, below the modelled floor",
            String::new(),
            floor_clause.as_str(),
        ),
        (
            "a line break, which the modelled expression does not admit",
            line_break_token.to_string(),
            expression_clause.as_str(),
        ),
        (
            "one character past the longest cursor this service reads",
            "A".repeat(2049),
            past_the_cursor_maximum.as_str(),
        ),
    ];

    for (token_case, token, expected) in &tokens {
        for operation in ["ListConnections", "ListHosts"] {
            let case = format!("{operation} / {token_case}");
            let (status, response) = emulator
                .call(operation, json!({ "NextToken": token }))
                .await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the cursor refused as invalid, got {status} \
                 {response:?}"
            );
            let message = error_message(&response);
            assert_eq!(
                &message, expected,
                "case {case:?}: wrong refusal message in {response:?}"
            );
            if *expected != INVALID_TOKEN_MESSAGE {
                continue;
            }
            // The two things this sentence does not carry, asserted on their own so a
            // regression names which one came back: the member the cursor arrived in, and
            // the cursor itself.
            assert!(
                !message.contains("nextToken") && !message.contains("NextToken"),
                "case {case:?}: the refusal must not name the member, got {message:?}"
            );
            assert!(
                !message.contains(token.as_str()),
                "case {case:?}: the refusal must not echo the token, got {message:?}"
            );
        }
    }

    // The positive control: the cursor this service ISSUES is accepted and resumes the
    // listing, so the refusals above are about tokens it did not issue.
    for _ in 0..2 {
        emulator
            .create(
                "another connection to page over",
                json!({ "ConnectionName": "another", "ProviderType": "GitHub" }),
            )
            .await;
    }
    let (status, first) = emulator
        .call("ListConnections", json!({ "MaxResults": 1 }))
        .await;
    assert_eq!(
        status, 200,
        "expected the first page to answer 200, got {status} {first:?}"
    );
    let issued = first["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a cursor on the first page, got {first:?}"))
        .to_string();
    let (status, second) = emulator
        .call("ListConnections", json!({ "NextToken": issued }))
        .await;
    assert_eq!(
        status, 200,
        "expected the issued cursor to resume the listing, got {status} {second:?}"
    );
}

/// RULE: a value outside one of this service's enumerated types is refused with a clause
/// naming the rejected value, the member path the request carried it at and the requirement
/// over the values of that type: the PROVIDER type, whose value set this service advertises
/// in a sequence of its own, states the choice (`Member must be one of: [ … ]`), and every
/// other enumerated type the model walk reports states the framework's own enum sentence
/// (`Member must satisfy enum value set: [ … ]`).
#[tokio::test]
async fn a_value_outside_an_enumerated_type_states_that_types_requirement() {
    let emulator = Emulator::new();

    // The requirement each type's clause states, as a LITERAL: `ProviderType` is restated in
    // the order this service states it in, and `SyncConfigurationType` declares the one value
    // (`smithy_query(query="shape", shape="ProviderType,SyncConfigurationType")`).
    let provider_types =
        "Member must be one of: [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, \
         Bitbucket]";
    let sync_types = "Member must satisfy enum value set: [CFN_STACK_SYNC]";

    // Every enumerated member a client can carry into this service, with the value it was
    // sent: a value of another vendor's spelling, one differing only in case from a declared
    // value, and one that is no provider at all.
    let rows: Vec<(&str, Value, &str, &str, &str)> = vec![
        (
            "CreateConnection",
            json!({ "ConnectionName": "enum-case", "ProviderType": "NOT_A_PROVIDER" }),
            "NOT_A_PROVIDER",
            "providerType",
            provider_types,
        ),
        (
            "CreateConnection",
            json!({ "ConnectionName": "enum-case", "ProviderType": "github" }),
            "github",
            "providerType",
            provider_types,
        ),
        (
            "CreateHost",
            json!({
                "Name": "enum-host",
                "ProviderType": "AzureDevOps",
                "ProviderEndpoint": "https://enum-host.example.com",
            }),
            "AzureDevOps",
            "providerType",
            provider_types,
        ),
        (
            "ListConnections",
            json!({ "ProviderTypeFilter": "NOT_A_PROVIDER" }),
            "NOT_A_PROVIDER",
            "providerTypeFilter",
            provider_types,
        ),
        (
            "GetRepositorySyncStatus",
            json!({
                "RepositoryLinkId": "8dfee30f-55d2-4e61-8b61-000000000001",
                "Branch": "main",
                "SyncType": "NOT_A_SYNC_TYPE",
            }),
            "NOT_A_SYNC_TYPE",
            "syncType",
            sync_types,
        ),
        (
            "GetResourceSyncStatus",
            json!({
                "ResourceName": "a-stack",
                "SyncType": "CFN_STACK_SYNC_2",
            }),
            "CFN_STACK_SYNC_2",
            "syncType",
            sync_types,
        ),
    ];

    for (operation, body, value, member, requirement) in rows {
        let case = format!("{operation} / {member} = {value:?}");
        let (status, response) = emulator.call(operation, body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the value refused as invalid, got {status} {response:?}"
        );
        let message = error_message(&response);
        assert_eq!(
            message,
            one_validation_error(value, member, requirement),
            "case {case:?}: wrong refusal message in {response:?}"
        );
    }

    // The positive control: a value the set declares is accepted, so the refusals above are
    // about membership of the set and not about the requests themselves.
    let arn = emulator
        .create(
            "a declared provider",
            json!({ "ConnectionName": "declared", "ProviderType": "GitHub" }),
        )
        .await;
    let (status, response) = emulator
        .call("GetConnection", json!({ "ConnectionArn": arn }))
        .await;
    assert_eq!(
        status, 200,
        "expected the accepted connection to resolve, got {status} {response:?}"
    );
}

/// The whole absent-connection sentence, written out here as a LITERAL so this suite pins
/// what a client reads rather than re-deriving it from the constant the handlers answer from.
const ABSENT_CONNECTION_SENTENCE: &str = "No connection exists with the ARN";

/// RULE: the sentence that refuses a connection ARN resolving to nothing is FIXED text — it
/// identifies no value of the request, so two different absent ARNs read exactly alike and a
/// client matching on the sentence matches every absence.
///
/// Asserted over rows that differ along everything the modelled `ConnectionArn` admits — the
/// account field, the resource id, the region, the partition and
/// the length (`@length 0..256`, pattern `^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$`,
/// `smithy_query(query="shape", shape="ConnectionArn")`) — on both operations that resolve a
/// connection by ARN, each row checked to leave no part of its own ARN in the text.
#[tokio::test]
async fn an_absent_connection_refusal_is_one_fixed_sentence() {
    let emulator = Emulator::new();
    // A connection that really exists, so every refusal below comes from resolving the ARN
    // against a populated store and not from an empty one.
    emulator
        .create(
            "a connection that stays",
            json!({ "ConnectionName": "kept", "ProviderType": "GitHub" }),
        )
        .await;

    let prefix = format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:connection/");
    // The shortest resource segment the pattern admits (`.+`) and the longest ARN the
    // published maximum admits, so the length dimension is covered at both ends.
    let longest = format!("{prefix}{}", "a".repeat(ARN_MAX_LENGTH - prefix.len()));
    let rows: Vec<(&str, String)> = vec![
        (
            "the all-zero account field and the all-zero connection id",
            "arn:aws:codestar-connections:us-west-2:000000000000:connection/\
             00000000-0000-0000-0000-000000000000"
                .to_string(),
        ),
        (
            "a connection id whose tail field is zeroed",
            "arn:aws:codestar-connections:us-west-2:000000000000:connection/\
             6f924ed7-2380-4bdb-807a-000000000000"
                .to_string(),
        ),
        (
            "an account this emulator does not serve",
            format!("arn:aws:codestar-connections:{REGION}:210987654321:connection/absent-here"),
        ),
        (
            "another region of this partition",
            format!("arn:aws:codestar-connections:eu-west-3:{ACCOUNT_ID}:connection/absent-here"),
        ),
        (
            "another partition the pattern admits",
            format!(
                "arn:aws-cn:codestar-connections:cn-north-1:{ACCOUNT_ID}:connection/absent-here"
            ),
        ),
        ("the shortest resource segment", format!("{prefix}a")),
        ("the longest ARN the length admits", longest),
    ];

    let mut seen: Vec<(String, String, String)> = Vec::new();
    for (arn_case, connection_arn) in &rows {
        for operation in ["GetConnection", "DeleteConnection"] {
            let case = format!("{operation} / {arn_case}");
            let (status, response) = emulator
                .call(operation, json!({ "ConnectionArn": connection_arn }))
                .await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: expected the modelled absence, got {status} {response:?}"
            );
            let message = error_message(&response);
            // The whole sentence, and the other half of the rule: no part of the ARN the
            // request carried reaches it — neither the resource id nor the account field.
            assert_eq!(
                message, ABSENT_CONNECTION_SENTENCE,
                "case {case:?}: expected the fixed absence sentence, got {response:?}"
            );
            assert_eq!(
                message,
                connection_not_found_message(connection_arn),
                "case {case:?}: wrong refusal message in {response:?}"
            );
            let resource_id = connection_arn
                .rsplit('/')
                .next()
                .expect("every row's ARN carries a resource segment");
            for part in [connection_arn.as_str(), resource_id] {
                assert!(
                    !message.contains(part),
                    "case {case:?}: the refusal must carry no part of the ARN, got {part:?} \
                     in {message:?}"
                );
            }
            seen.push((case, connection_arn.clone(), message));
        }
    }

    // Every absent ARN reads the same sentence, whichever operation resolved it: the text is
    // the answer to the CLASS and not to one ARN.
    for (left_case, _, left) in &seen {
        for (right_case, _, right) in &seen {
            assert_eq!(
                left, right,
                "cases {left_case:?} and {right_case:?}: expected one sentence for every \
                 absence, got {left:?} and {right:?}"
            );
        }
    }
}

/// The requirement a clause states at a member holding TAG KEYS, as a LITERAL: every
/// constraint the element shape declares, nested in the wrapper AWS nests one in.
///
/// The set is `TagKey`'s own declaration (`smithy_query(query="shape", shape="TagKey")`:
/// `@length 1..128`, `@pattern ".*"`), in the order such a clause states it — the length
/// maximum, its minimum, then the expression. Written out rather than read back off the model
/// the service states it from: the point of asserting it is to pin what a client reads.
const TAG_KEY_ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have length \
     less than or equal to 128, Member must have length greater than or equal to 1, Member \
     must satisfy regular expression pattern: .*]";

/// The requirement a clause states for a value that does not satisfy the open expression a tag's
/// own members carry, as a LITERAL, for the members reported at their own path.
const OPEN_EXPRESSION_REQUIREMENT: &str = "Member must satisfy regular expression pattern: .*";

/// The expression the model declares for a tag operation's `ResourceArn`
/// (`smithy_query(query="shape", shape="AmazonResourceName")`), as a clause of this service
/// quotes it: as the model writes it, anchors included — the connection-scoped expression this
/// service advertises is for a `ConnectionArn` member and for that member alone.
const ARN_PATTERN: &str = r"^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$";

/// A connection carrying `tags`, created and tagged through the API, and its ARN.
async fn tagged_connection(emulator: &Emulator, case: &str, tags: Value) -> String {
    let arn = emulator
        .create(
            case,
            json!({ "ConnectionName": "tagged", "ProviderType": PROVIDER_TYPES[0] }),
        )
        .await;
    let (status, response) = emulator
        .call(
            "TagResource",
            json!({ "ResourceArn": &arn, "Tags": tags }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected TagResource to answer 200, got {status} {response:?}"
    );
    arn
}

/// RULE: a value a member's modelled expression does not account for END TO END is refused as
/// invalid input before the handler runs, and a constraint one of a collection's ELEMENTS broke
/// is stated ONCE at the collection member — quoting the collection the request carried and
/// nesting the element shape's whole declared set. Because the request is refused in full,
/// nothing it asked for is applied: every key that travelled in the rejected batch is still on
/// the resource afterwards.
///
/// The rows span what the rule generalises over: which line terminator the offending key
/// carries (each of the five the grammar names) and where in the key it sits (inside, at the
/// end, at the start), beside a key that is ONLY a terminator — every one of them a value the
/// `@pattern` of a tag key admits under the boundary's own search and does not account for as a
/// whole.
#[tokio::test]
async fn a_tag_key_the_open_expression_cannot_account_for_is_refused_in_full() {
    let emulator = Emulator::new();
    let arn = tagged_connection(
        &emulator,
        "the tagged connection",
        json!([
            { "Key": "retire-me", "Value": "alpha" },
            { "Key": "keep-me", "Value": "beta" },
        ]),
    )
    .await;
    let held = vec![
        ("keep-me".to_string(), "beta".to_string()),
        ("retire-me".to_string(), "alpha".to_string()),
    ];

    // (case, the offending key)
    let rows: [(&str, String); 7] = [
        ("a line feed inside the key", "line\nbreak".to_string()),
        ("a line feed at the end of the key", "trailing\n".to_string()),
        ("a line feed at the start of the key", "\nleading".to_string()),
        ("a key that is only a line feed", "\n".to_string()),
        ("a carriage return", "line\rbreak".to_string()),
        ("the line separator", "line\u{2028}break".to_string()),
        ("the paragraph separator", "line\u{2029}break".to_string()),
    ];

    for (case, offending) in rows {
        let keys = vec!["retire-me".to_string(), offending.clone()];
        let (status, response) = emulator
            .call(
                "UntagResource",
                json!({ "ResourceArn": &arn, "TagKeys": keys }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the batch refused as invalid, got {status} {response:?}"
        );
        assert_eq!(
            error_message(&response),
            one_validation_error(
                &format!("[{}]", keys.join(", ")),
                "tagKeys",
                TAG_KEY_ELEMENT_SET,
            ),
            "case {case:?}: wrong refusal message in {response:?}"
        );
        // The other half of the rule: a refused batch mutated nothing, so the valid key that
        // shared it is still on the resource with its original value.
        assert_eq!(
            reported_tags(&emulator, case, &arn).await,
            held,
            "case {case:?}: expected the refused batch to have removed nothing"
        );
    }

    // The positive control: a batch every key of which the expression accounts for is applied,
    // so the refusals above are about those keys and not about the call.
    let (status, response) = emulator
        .call(
            "UntagResource",
            json!({ "ResourceArn": &arn, "TagKeys": ["retire-me"] }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected a batch of admitted keys to be applied, got {status} {response:?}"
    );
    assert_eq!(
        reported_tags(&emulator, "the applied batch", &arn).await,
        vec![("keep-me".to_string(), "beta".to_string())],
        "expected the admitted batch to have removed exactly its own key"
    );
}

/// RULE: the clause a collection's elements earn is the element shape's WHOLE declared set at
/// the collection member, whichever of that shape's constraints the request broke — so a key
/// outside its declared length reads the same clause as one the expression cannot account for,
/// and that batch mutates nothing either.
///
/// The rows span the element shape's other declared constraint and both of its published
/// bounds: a key under the `@length` minimum, one at it, one at the maximum, and one a single
/// character past it (`smithy_query(query="shape", shape="TagKey")`).
#[tokio::test]
async fn a_tag_key_outside_its_declared_length_reads_the_same_collection_clause() {
    let emulator = Emulator::new();
    let arn = tagged_connection(
        &emulator,
        "the tagged connection",
        json!([{ "Key": "retire-me", "Value": "alpha" }]),
    )
    .await;
    let held = vec![("retire-me".to_string(), "alpha".to_string())];

    // (case, the key, whether the batch is refused)
    let rows: [(&str, String, bool); 4] = [
        ("a key under the published minimum (0)", String::new(), true),
        ("a key one character past the maximum (129)", "k".repeat(129), true),
        ("a key at the published minimum (1)", "k".to_string(), false),
        ("a key at the published maximum (128)", "k".repeat(128), false),
    ];

    for (case, key, refused) in rows {
        let keys = vec!["retire-me".to_string(), key.clone()];
        let (status, response) = emulator
            .call(
                "UntagResource",
                json!({ "ResourceArn": &arn, "TagKeys": keys }),
            )
            .await;
        if !refused {
            // A key the element shape admits but the resource does not carry is not an error:
            // the request's effect is that the key is absent afterwards, and the valid key it
            // travelled with is removed.
            assert_eq!(
                status, 200,
                "case {case:?}: expected an admitted key to be applied, got {status} \
                 {response:?}"
            );
            assert_eq!(
                reported_tags(&emulator, case, &arn).await,
                Vec::new(),
                "case {case:?}: expected the applied batch to have removed the key it named"
            );
            // Put the resource back the way the next row expects it.
            let (status, response) = emulator
                .call(
                    "TagResource",
                    json!({
                        "ResourceArn": &arn,
                        "Tags": [{ "Key": "retire-me", "Value": "alpha" }],
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the tag to be restored, got {status} {response:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the batch refused as invalid, got {status} {response:?}"
        );
        assert_eq!(
            error_message(&response),
            one_validation_error(
                &format!("[{}]", keys.join(", ")),
                "tagKeys",
                TAG_KEY_ELEMENT_SET,
            ),
            "case {case:?}: wrong refusal message in {response:?}"
        );
        assert_eq!(
            reported_tags(&emulator, case, &arn).await,
            held,
            "case {case:?}: expected the refused batch to have removed nothing"
        );
    }
}

/// RULE: the requirement is the MEMBER's, not one operation's — every member of this model
/// carrying the open expression is held to it, at whatever depth the request carries it, and a
/// refused request writes nothing. A value the expression DOES account for, however unusual its
/// characters, is admitted.
///
/// The rows span the surfaces that take such a member: a tag's key and a tag's value, reached
/// inside the structure a tag list holds, on the operation that tags an existing resource and on
/// the one that creates a resource with tags; and a host's name and provider endpoint, reached
/// as members of the input itself (`smithy_query(query="shape",
/// shape="Tag,HostName,Url")`).
#[tokio::test]
async fn every_member_carrying_the_open_expression_is_held_to_it() {
    let emulator = Emulator::new();
    let arn = tagged_connection(
        &emulator,
        "the tagged connection",
        json!([{ "Key": "keep-me", "Value": "beta" }]),
    )
    .await;
    let held = vec![("keep-me".to_string(), "beta".to_string())];
    let host_endpoint = "https://host.example.com";
    // The host the update row addresses: the refusal is taken before the handler, so the host
    // only has to exist for the request to be about its endpoint rather than about an absent
    // resource.
    let host_arn = emulator.create_host("update-target").await;

    // (case, operation, body, the member path the clause is stated at, the refused value)
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a tag key added to an existing resource",
            "TagResource",
            json!({
                "ResourceArn": &arn,
                "Tags": [
                    { "Key": "fine", "Value": "v" },
                    { "Key": "line\nbreak", "Value": "v" },
                ],
            }),
            "tags.2.member.key",
            "line\nbreak",
        ),
        (
            "a tag value added to an existing resource",
            "TagResource",
            json!({
                "ResourceArn": &arn,
                "Tags": [{ "Key": "fine", "Value": "line\nbreak" }],
            }),
            "tags.1.member.value",
            "line\nbreak",
        ),
        (
            "a tag key a connection is created with",
            "CreateConnection",
            json!({
                "ConnectionName": "tagged-at-create",
                "ProviderType": PROVIDER_TYPES[0],
                "Tags": [{ "Key": "line\nbreak", "Value": "v" }],
            }),
            "tags.1.member.key",
            "line\nbreak",
        ),
        (
            "a host's name",
            "CreateHost",
            json!({
                "Name": "line\nbreak",
                "ProviderType": PROVIDER_TYPES[0],
                "ProviderEndpoint": host_endpoint,
            }),
            "name",
            "line\nbreak",
        ),
        (
            "a host's provider endpoint",
            "CreateHost",
            json!({
                "Name": "a-host",
                "ProviderType": PROVIDER_TYPES[0],
                "ProviderEndpoint": "https://host.example.com\n",
            }),
            "providerEndpoint",
            "https://host.example.com\n",
        ),
        (
            "a host's provider endpoint on an update",
            "UpdateHost",
            json!({
                "HostArn": &host_arn,
                "ProviderEndpoint": "https://moved.example.com\n",
            }),
            "providerEndpoint",
            "https://moved.example.com\n",
        ),
        (
            "a tag key a host is created with",
            "CreateHost",
            json!({
                "Name": "tagged-host",
                "ProviderType": PROVIDER_TYPES[0],
                "ProviderEndpoint": host_endpoint,
                "Tags": [{ "Key": "line\nbreak", "Value": "v" }],
            }),
            "tags.1.member.key",
            "line\nbreak",
        ),
        (
            "a tag key a repository link is created with",
            "CreateRepositoryLink",
            json!({
                "ConnectionArn": &arn,
                "OwnerId": "an-owner",
                "RepositoryName": "a-repository",
                "Tags": [{ "Key": "line\nbreak", "Value": "v" }],
            }),
            "tags.1.member.key",
            "line\nbreak",
        ),
    ];

    for (case, operation, body, member, value) in rows {
        let (status, response) = emulator.call(operation, body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the value refused as invalid, got {status} {response:?}"
        );
        assert_eq!(
            error_message(&response),
            one_validation_error(value, member, OPEN_EXPRESSION_REQUIREMENT),
            "case {case:?}: wrong refusal message in {response:?}"
        );
    }

    // Nothing any refused request asked for was written: the resource still carries exactly the
    // tag it was created with, and neither refused create registered a record.
    assert_eq!(
        reported_tags(&emulator, "after every refusal", &arn).await,
        held,
        "expected the refused tag writes to have changed nothing"
    );
    let (status, listed) = emulator.call("ListConnections", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListConnections to answer 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed["Connections"].as_array().map(Vec::len),
        Some(1),
        "expected only the connection this suite created, got {listed:?}"
    );
    let (status, listed) = emulator.call("ListHosts", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListHosts to answer 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed["Hosts"].as_array().map(Vec::len),
        Some(1),
        "expected only the host this test created, got {listed:?}"
    );
    let (status, listed) = emulator.call("ListRepositoryLinks", json!({})).await;
    assert_eq!(
        status, 200,
        "expected ListRepositoryLinks to answer 200, got {status} {listed:?}"
    );
    assert_eq!(
        listed["RepositoryLinks"].as_array().map(Vec::len),
        Some(0),
        "expected the refused link create to have registered nothing, got {listed:?}"
    );
    // The endpoint the refused update named was not written either.
    let host = emulator.get_host("after the refused update", &host_arn).await;
    assert_eq!(
        host["ProviderEndpoint"].as_str(),
        Some("https://update-target.example.com"),
        "expected the refused update to have changed nothing, got {host:?}"
    );

    // The positive control: the class is the line terminators and nothing else, so a value
    // carrying other unusual characters is admitted and the call is served.
    for (case, body) in [
        (
            "a host name carrying a tab",
            json!({
                "Name": "two\tcolumns",
                "ProviderType": PROVIDER_TYPES[0],
                "ProviderEndpoint": host_endpoint,
            }),
        ),
        (
            "a host name outside ASCII",
            json!({
                "Name": "хост",
                "ProviderType": PROVIDER_TYPES[0],
                "ProviderEndpoint": host_endpoint,
            }),
        ),
    ] {
        let (status, response) = emulator.call("CreateHost", body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the admitted value to be served, got {status} {response:?}"
        );
    }
}

/// RULE: a request that breaks a constraint the boundary applies AND one this service's
/// validator applies over the whole value is ONE counted refusal with a clause for each — the
/// members stated in the order the input shape declares them, each clause worded exactly as the
/// same service words it when it is the only clause there is.
///
/// The rows span where the second clause sits: a member the boundary refuses for its expression
/// and one it refuses for its length, each beside a tag key only the whole-value class refuses.
#[tokio::test]
async fn a_request_breaking_both_classes_is_one_counted_refusal() {
    let emulator = Emulator::new();
    let offending = "line\nbreak";
    let tag_keys_clause = format!(
        "Value '[retire-me, {offending}]' at 'tagKeys' failed to satisfy constraint: \
         {TAG_KEY_ELEMENT_SET}"
    );
    // An ARN the member's expression admits and its `@length` maximum (1,011) does not, one
    // character past that maximum — and far past the framework's own echo ceiling, so the clause
    // about it also pins that the value half is still restored in full.
    let prefix = format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:connection/");
    let long_arn = format!("{prefix}{}", "a".repeat(1012 - prefix.len()));

    // (case, the ResourceArn the request carries, the clause it earns)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "an ARN outside the member's expression",
            "not-an-arn".to_string(),
            format!(
                "Value 'not-an-arn' at 'resourceArn' failed to satisfy constraint: Member must \
                 satisfy regular expression pattern: {ARN_PATTERN}"
            ),
        ),
        (
            "an ARN past the member's length maximum",
            long_arn.clone(),
            format!(
                "Value '{long_arn}' at 'resourceArn' failed to satisfy constraint: Member must \
                 have length less than or equal to 1011"
            ),
        ),
    ];

    for (case, resource_arn, first) in rows {
        let (status, response) = emulator
            .call(
                "UntagResource",
                json!({
                    "ResourceArn": resource_arn,
                    "TagKeys": ["retire-me", offending],
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the request refused as invalid, got {status} {response:?}"
        );
        assert_eq!(
            error_message(&response),
            format!("2 validation errors detected: {first}; {tag_keys_clause}"),
            "case {case:?}: wrong refusal message in {response:?}"
        );
    }
}

/// The seed the absent-ARN generator below is driven from: fixed, so a failure names a case
/// that can be drawn again, and 32 bytes, which is what the drawing algorithm takes.
const ABSENT_ARN_SEED: &str = "codestar-connections-absence-001";

/// How many absent connection ARNs are drawn: enough to cross the partitions, namespaces,
/// regions, accounts and resource ids below without making the suite long.
const DRAWN_ABSENT_ARNS: usize = 16;

/// Every operation of this service that resolves a caller-supplied ARN against the
/// CONNECTION store, with the body each one needs around that ARN — the readers address a
/// connection through `ConnectionArn`, the tagging surface through `ResourceArn`.
fn absent_connection_probes(arn: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("GetConnection", json!({ "ConnectionArn": arn })),
        ("DeleteConnection", json!({ "ConnectionArn": arn })),
        (
            "TagResource",
            json!({ "ResourceArn": arn, "Tags": [{ "Key": "env", "Value": "dev" }] }),
        ),
        (
            "UntagResource",
            json!({ "ResourceArn": arn, "TagKeys": ["env"] }),
        ),
        ("ListTagsForResource", json!({ "ResourceArn": arn })),
    ]
}

/// The drawn ARNs: each one is assembled from a drawn partition, service namespace, region,
/// 12-digit account and `connection/<id>` resource, so the generated value spans the whole
/// space the modelled `ConnectionArn` admits (`@length 0..256`, pattern
/// `^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$` —
/// `smithy_query(query="shape", shape="ConnectionArn")`) instead of one recorded form.
/// Nothing is written to disk: failure persistence is off and a case is a plain ARN string.
fn drawn_absent_connection_arns() -> Vec<String> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        ABSENT_ARN_SEED.len(),
        32,
        "seed {ABSENT_ARN_SEED:?}: the generator's seed is 32 bytes, got {}",
        ABSENT_ARN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is the caller's below, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, ABSENT_ARN_SEED.as_bytes()),
    );

    // The partition branch the pattern spells (`aws(-[\w]+)*`), both namespaces this API
    // has been published under, regions of several partitions, and the resource-id
    // alphabet — every drawn combination is a well-formed connection ARN that names no
    // connection this emulator minted.
    let partitions = vec!["aws", "aws-cn", "aws-us-gov", "aws-iso-b"];
    let namespaces = vec!["codestar-connections", "codeconnections"];
    let regions = vec![
        REGION,
        "eu-west-3",
        "cn-north-1",
        "us-gov-west-1",
        "ap-southeast-4",
    ];
    let digits: Vec<char> = ('0'..='9').collect();
    let id_characters: Vec<char> = "0123456789abcdef-_ABCDEF".chars().collect();
    let strategy = (
        proptest::sample::select(partitions),
        proptest::sample::select(namespaces),
        proptest::sample::select(regions),
        proptest::collection::vec(proptest::sample::select(digits), 12),
        proptest::collection::vec(proptest::sample::select(id_characters), 1..=36),
    );

    (0..DRAWN_ABSENT_ARNS)
        .map(|case| {
            let (partition, namespace, region, account, id) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {ABSENT_ARN_SEED:?}: case {case} could not be generated: {error}")
                })
                .current();
            let account: String = account.into_iter().collect();
            let id: String = id.into_iter().collect();
            format!("arn:{partition}:{namespace}:{region}:{account}:connection/{id}")
        })
        .collect()
}

/// RULE (the same fixed sentence, over GENERATED ARNs rather than a table): whatever
/// partition, service namespace, region, account or resource id a connection ARN that
/// resolves to no connection carries, every operation of this service that resolves one
/// refuses it with the one fixed sentence and interpolates nothing of the request into it —
/// so the refusals of two different absent ARNs are byte-identical and a client may treat
/// the sentence as a constant.
#[tokio::test]
async fn a_drawn_absent_connection_arn_reads_the_same_fixed_sentence() {
    let emulator = Emulator::new();
    // A connection that really exists, so every refusal below comes from resolving the drawn
    // ARN against a populated store and not from an empty one.
    let kept = emulator
        .create(
            "a connection that stays",
            json!({ "ConnectionName": "kept", "ProviderType": "GitHub" }),
        )
        .await;

    let mut sentences: Vec<(String, String)> = Vec::new();
    for (index, arn) in drawn_absent_connection_arns().into_iter().enumerate() {
        for (operation, body) in absent_connection_probes(&arn) {
            let case = format!("seed {ABSENT_ARN_SEED:?} case {index} ({operation} / {arn})");
            let (status, response) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case:?}: expected the modelled absence, got {status} {response:?}"
            );
            let message = error_message(&response);
            assert_eq!(
                message, ABSENT_CONNECTION_SENTENCE,
                "case {case:?}: expected the fixed absence sentence, got {message:?}"
            );
            // The other half of the rule: no value the request carried reaches the text —
            // neither the ARN itself nor the account field it named.
            let account: String = arn.split(':').nth(4).unwrap_or_default().to_string();
            for part in [arn.as_str(), account.as_str()] {
                assert!(
                    !message.contains(part),
                    "case {case:?}: the refusal must carry no part of the request, got \
                     {part:?} in {message:?}"
                );
            }
            sentences.push((case, message));
        }
    }

    // One sentence for the whole drawn set, whichever operation resolved the ARN.
    for (left_case, left) in &sentences {
        for (right_case, right) in &sentences {
            assert_eq!(
                left, right,
                "cases {left_case:?} and {right_case:?}: expected one sentence for every \
                 absence, got {left:?} and {right:?}"
            );
        }
    }

    // The refusals resolved nothing away: the connection that exists still reads back, so
    // what answered above is the lookup and not a store the probes emptied.
    let (status, response) = emulator
        .call("GetConnection", json!({ "ConnectionArn": &kept }))
        .await;
    assert_eq!(
        status, 200,
        "expected the surviving connection to still resolve, got {status} {response:?}"
    );
}

/// The status this service answers an ARN resolving to no resource with — HTTP 400, not the
/// `@httpError(404)` the `ResourceNotFoundException` shape declares (see
/// `state::RESOURCE_NOT_FOUND_STATUS` for the recorded wire behind that).
const ABSENT_RESOURCE_STATUS: u16 = 400;

/// The wording an ARN that resolves to no HOST reads, as a LITERAL: the point of asserting
/// it is to pin what a client reads, so it is written out here rather than read back out of
/// the formatter the handlers answer from. Its one variable part is the ARN the request
/// supplied.
fn absent_host_message(host_arn: &str) -> String {
    format!("No host exists with the ARN: {host_arn}")
}

/// The wording an ARN that resolves to no REPOSITORY LINK reads, as a LITERAL (see
/// [`absent_host_message`]); its one variable part is the ARN the request supplied. A link
/// addressed by its ID reads the link surface's own id template
/// ([`an_absent_repository_link_reads_the_same_template_in_every_operation`]); this is what
/// an ARN naming one reads.
fn absent_repository_link_message(repository_link_arn: &str) -> String {
    format!("No repository link exists with the ARN: {repository_link_arn}")
}

/// One row of the absence table: an ARN that satisfies the modelled `AmazonResourceName`
/// pattern ([`ARN_PATTERN`]) and resolves to no resource this service holds, with the
/// refusal the KIND it names reads.
struct AbsentResource {
    case: String,
    arn: String,
    message: String,
}

/// The tags every resource in the table below is created with, as the (key, value) pairs
/// `ListTagsForResource` reports them in.
fn seeded_tags() -> Vec<(String, String)> {
    vec![
        ("env".to_string(), "dev".to_string()),
        ("team".to_string(), "platform".to_string()),
    ]
}

/// [`seeded_tags`] as the modelled `TagList` of a create request.
fn seeded_tag_list() -> Value {
    Value::Array(
        seeded_tags()
            .into_iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// `UntagResource` against a resource that IS there, asserting it succeeds and that exactly
/// the key it named is gone afterwards — the same call the table drives against that ARN
/// once the resource is deleted, so what is refused there is the resource's absence and not
/// the call itself.
async fn untag_a_resource_that_exists(emulator: &Emulator, case: &str, resource_arn: &str) {
    let (status, response) = emulator
        .call(
            "UntagResource",
            json!({ "ResourceArn": resource_arn, "TagKeys": ["env"] }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UntagResource on a resource that exists to answer 200, got \
         {status} {response:?}"
    );
    let remaining: Vec<(String, String)> = seeded_tags()
        .into_iter()
        .filter(|(key, _)| key != "env")
        .collect();
    assert_eq!(
        reported_tags(emulator, case, resource_arn).await,
        remaining,
        "case {case:?}: expected UntagResource to remove exactly the key it named"
    );
}

/// One resource of every kind this service holds, each created with tags, untagged through
/// the live resource and then DELETED — so each returned ARN is one a caller really reached
/// and that now resolves to nothing, the way the tagging surface meets an absent resource.
async fn deleted_resource_arns(emulator: &Emulator) -> Vec<AbsentResource> {
    let mut rows = Vec::new();

    let case = "a connection created, tagged and then deleted";
    let connection = emulator
        .create(
            case,
            json!({
                "ConnectionName": "tagged-doomed",
                "ProviderType": "GitHub",
                "Tags": seeded_tag_list(),
            }),
        )
        .await;
    untag_a_resource_that_exists(emulator, case, &connection).await;
    let (status, response) = emulator
        .call("DeleteConnection", json!({ "ConnectionArn": &connection }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteConnection to answer 200, got {status} {response:?}"
    );
    rows.push(AbsentResource {
        case: case.to_string(),
        arn: connection,
        message: ABSENT_CONNECTION_SENTENCE.to_string(),
    });

    // A host no connection holds, so its delete is allowed.
    let case = "a host created, tagged and then deleted";
    let host = emulator
        .create_host_from(
            case,
            json!({
                "Name": "tagged-doomed-host",
                "ProviderType": "GitHubEnterpriseServer",
                "ProviderEndpoint": "https://tagged-doomed-host.example.com",
                "Tags": seeded_tag_list(),
            }),
        )
        .await;
    untag_a_resource_that_exists(emulator, case, &host).await;
    let (status, response) = emulator.call("DeleteHost", json!({ "HostArn": &host })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteHost to answer 200, got {status} {response:?}"
    );
    rows.push(AbsentResource {
        case: case.to_string(),
        message: absent_host_message(&host),
        arn: host,
    });

    let case = "a repository link created, tagged and then deleted";
    let backing = emulator
        .create(
            case,
            json!({ "ConnectionName": "link-backing", "ProviderType": "GitHub" }),
        )
        .await;
    let (status, response) = emulator
        .call(
            "CreateRepositoryLink",
            json!({
                "ConnectionArn": backing,
                "OwnerId": "owner-absent-tags",
                "RepositoryName": "repo-absent-tags",
                "Tags": seeded_tag_list(),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateRepositoryLink to answer 200, got {status} {response:?}"
    );
    let info = &response["RepositoryLinkInfo"];
    let link_id = info["RepositoryLinkId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RepositoryLinkId in {response:?}"))
        .to_string();
    let link_arn = info["RepositoryLinkArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RepositoryLinkArn in {response:?}"))
        .to_string();
    untag_a_resource_that_exists(emulator, case, &link_arn).await;
    let (status, response) = emulator
        .call(
            "DeleteRepositoryLink",
            json!({ "RepositoryLinkId": link_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteRepositoryLink to answer 200, got {status} {response:?}"
    );
    rows.push(AbsentResource {
        case: case.to_string(),
        message: absent_repository_link_message(&link_arn),
        arn: link_arn,
    });

    rows
}

/// ARNs this emulator never minted at all: each satisfies the modelled `AmazonResourceName`
/// pattern ([`ARN_PATTERN`]) and they differ in partition, region, account field and the
/// resource kind their last field names — including a kind belonging to another service
/// entirely, which is no resource of THIS service and so reads as a connection's absence.
fn never_minted_resource_arns() -> Vec<AbsentResource> {
    let connection_arns = [
        (
            "a connection id this emulator never minted",
            format!(
                "arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:connection/00000000-0000-0000-0000-000000000000"
            ),
        ),
        (
            "a connection in another region",
            format!(
                "arn:aws:codestar-connections:eu-west-1:{ACCOUNT_ID}:connection/11111111-2222-3333-4444-555555555555"
            ),
        ),
        (
            "a connection in another partition",
            format!("arn:aws-cn:codestar-connections:cn-north-1:{ACCOUNT_ID}:connection/deadbeef"),
        ),
        (
            "a connection in another account",
            "arn:aws:codestar-connections:us-east-1:123456789012:connection/33333333-4444-4444-4444-555555555555"
                .to_string(),
        ),
        (
            "a resource kind of another service entirely",
            format!("arn:aws:codebuild:{REGION}:{ACCOUNT_ID}:project/some-project"),
        ),
    ];
    let mut rows: Vec<AbsentResource> = connection_arns
        .into_iter()
        .map(|(case, arn)| AbsentResource {
            case: case.to_string(),
            arn,
            message: ABSENT_CONNECTION_SENTENCE.to_string(),
        })
        .collect();

    let host_arn = format!("arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:host/never-minted");
    rows.push(AbsentResource {
        case: "a host this emulator never minted".to_string(),
        message: absent_host_message(&host_arn),
        arn: host_arn,
    });
    let far_host_arn =
        "arn:aws-us-gov:codestar-connections:us-gov-west-1:123456789012:host/elsewhere".to_string();
    rows.push(AbsentResource {
        case: "a host in another partition and account".to_string(),
        message: absent_host_message(&far_host_arn),
        arn: far_host_arn,
    });

    let link_arn = format!(
        "arn:aws:codestar-connections:{REGION}:{ACCOUNT_ID}:repository-link/66666666-7777-4888-9999-aaaaaaaaaaaa"
    );
    rows.push(AbsentResource {
        case: "a repository link this emulator never minted".to_string(),
        message: absent_repository_link_message(&link_arn),
        arn: link_arn,
    });

    rows
}

/// Every tagging request the table drives against one absent ARN: `TagKeys` is modelled
/// `len 0..200`, so a request naming no key at all is as valid as one naming several, and a
/// key no resource ever held is not what makes the call fail.
fn tagging_requests(resource_arn: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "UntagResource naming no keys at all (the modelled TagKeyList minimum)",
            "UntagResource",
            json!({ "ResourceArn": resource_arn, "TagKeys": [] }),
        ),
        (
            "UntagResource naming one key the resource carried",
            "UntagResource",
            json!({ "ResourceArn": resource_arn, "TagKeys": ["team"] }),
        ),
        (
            "UntagResource naming several keys, some never held",
            "UntagResource",
            json!({
                "ResourceArn": resource_arn,
                "TagKeys": ["env", "team", "never-held", "also-never-held"],
            }),
        ),
        (
            "TagResource with one tag",
            "TagResource",
            json!({ "ResourceArn": resource_arn, "Tags": [{ "Key": "env", "Value": "dev" }] }),
        ),
        (
            "TagResource with several tags",
            "TagResource",
            json!({
                "ResourceArn": resource_arn,
                "Tags": [
                    { "Key": "env", "Value": "prod" },
                    { "Key": "team", "Value": "platform" },
                    { "Key": "cost-centre", "Value": "1234" },
                ],
            }),
        ),
        (
            "ListTagsForResource",
            "ListTagsForResource",
            json!({ "ResourceArn": resource_arn }),
        ),
    ]
}

/// RULE: a tagging operation resolves its `ResourceArn` against EVERY resource kind this
/// service holds, and an ARN that resolves to none of them is the modelled
/// `ResourceNotFoundException` at this service's absent-resource status, worded by the
/// template the operations owning that KIND refuse an absent one with — the same refusal
/// whatever tag payload the request carries, whatever tags the resource held before it went
/// away and however the ARN came to resolve to nothing.
///
/// The table spans what the rule generalises over: the kind the ARN names (connection,
/// host, repository link, and a kind of another service), its partition, region and
/// account, why it resolves to nothing (never minted, or created and tagged and then
/// deleted), and the payload of the refused request (no keys, one key, keys never held, one
/// tag, several tags, none at all).
#[tokio::test]
async fn a_tagging_arn_that_resolves_to_nothing_is_refused_for_the_kind_it_names() {
    let emulator = Emulator::new();

    // Resources that STAY, so every refusal below comes from resolving the ARN against a
    // populated store and not from an empty one.
    let surviving_connection = emulator
        .create(
            "a connection that stays",
            json!({
                "ConnectionName": "surviving",
                "ProviderType": "GitLab",
                "Tags": [{ "Key": "env", "Value": "prod" }],
            }),
        )
        .await;
    let surviving_host = emulator.create_host("surviving-host").await;

    let mut rows = deleted_resource_arns(&emulator).await;
    rows.extend(never_minted_resource_arns());

    for row in &rows {
        for (payload_case, operation, body) in tagging_requests(&row.arn) {
            let case = format!("{} / {payload_case}", row.case);
            let (status, response) = emulator.call(operation, body).await;
            assert_eq!(
                (status, error_code(&response).as_str()),
                (ABSENT_RESOURCE_STATUS, "ResourceNotFoundException"),
                "case {case:?}: expected the modelled absence of {}, got {status} {response:?}",
                row.arn
            );
            assert_eq!(
                error_message(&response),
                row.message,
                "case {case:?}: wrong refusal message in {response:?}"
            );
        }
    }

    // None of the refused calls touched a resource that is there: the surviving connection
    // still reports the tag it was created with, and the surviving host still carries none.
    assert_eq!(
        reported_tags(&emulator, "a connection that stays", &surviving_connection).await,
        vec![("env".to_string(), "prod".to_string())],
        "a refused tagging call changed the surviving connection's tags"
    );
    assert_eq!(
        reported_tags(&emulator, "the host that stays", &surviving_host).await,
        Vec::<(String, String)>::new(),
        "a refused tagging call gave the surviving host tags"
    );
}
