// SPDX-License-Identifier: CC0-1.0

//! The HOST a custom domain name PUBLISHES for the endpoint that serves it, and that it is a
//! host THIS emulator answers that domain name on.
//!
//! The rule these cases assert, one level above the recorded case (one CloudFormation-deployed
//! domain name whose published host a client then resolved and dialled):
//!
//! > `DomainNameConfiguration$ApiGatewayDomainName` is the endpoint a caller points its own DNS
//! > record at and then DIALS, so what every reader of the record publishes is a host THIS
//! > emulator answers that custom domain name on: the host the request that minted the record
//! > reached this emulator at — as a NAME, so a `CNAME` or a Route 53 ALIAS can target it, and
//! > with no port, which no DNS record carries — or, where that request addressed an address,
//! > the name RFC 6761 reserves for the loopback interface the core binds its listeners on. It
//! > is never a host AWS publishes its OWN endpoints at and never a name of this emulator's own
//! > invention: a client can be given no address for either, so a caller that does exactly what
//! > the member documents reaches nothing at all. A request arriving at that host with the
//! > domain name as its `Host` is served by the `{ApiId, Stage}` the matching api mapping names.
//!
//! The rows span what the rule generalises over: the address the creating request reached this
//! emulator at (a loopback address, the loopback name itself, an IPv6 loopback literal, a host
//! that names a service, and one of AWS's own hosts — which is a caller that resolves them; the
//! last two reach this emulator at no endpoint of its own, so the loopback name is the host its
//! listeners answer), the Region the record was created in, the form of the domain name (a plain
//! name, a wildcard record, a single label), and which reader the value is taken from (the
//! create's own answer, `GetDomainName` and `GetDomainNames`).

use serde_json::{json, Value};
use service_common::data_plane_addressing as addressing;
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call_at_host, emulator_with_engine};
use crate::domain_name_lifecycle::certificate_arn;
use crate::websocket_handshake_data_plane::{send, Answer};

/// The service recorded as answering at the published host: this service's own data-plane
/// signing name, the label every `execute-api` host of either API Gateway surface is written
/// under (`state::EXECUTE_API_LABEL`).
const SERVED_BY: &str = service_com_amazonaws_apigatewayv2_apigatewayv2::state::EXECUTE_API_LABEL;

/// The status `DeleteDomainName` answers: this service's own
/// (`state::ACCEPTED_TEARDOWN_STATUS`), the endpoints it published still being torn down when
/// the call returns.
const TEARDOWN_ACCEPTED: u16 =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::ACCEPTED_TEARDOWN_STATUS;

/// The status an `HTTP_PROXY` route answers with here: the upstream is a URI the CALLER can
/// reach, so the caller is sent there and this emulator makes no request of its own to it.
const SENT_TO_THE_UPSTREAM: u16 = 307;

/// The two upstreams the mapped apis front, one each, so the answer says WHICH api served the
/// request the custom domain name's mapping selected.
const ROOT_UPSTREAM: &str = "https://root-upstream.example.test/";
const KEYED_UPSTREAM: &str = "https://keyed-upstream.example.test/";

/// The status `CreateApiMapping` answers: the status API Gateway sends for a write that answers
/// with the whole resource it wrote, which this service states once
/// (`state::WRITTEN_RESOURCE_OK_STATUS`).
const MAPPING_WRITTEN: u16 =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::WRITTEN_RESOURCE_OK_STATUS;

/// One row: the address the creating request reached this emulator at, what is created, and the
/// host the record must publish.
struct Row {
    case: &'static str,
    /// The `Host` the creating request addresses this emulator at.
    reached: &'static str,
    /// The Region the record is created in — the credential scope, which the address the
    /// request was sent to is independent of.
    region: &'static str,
    /// The custom domain name created.
    domain: &'static str,
    /// The host every reader of the record must publish.
    published: &'static str,
}

/// The table: one record per address a client reaches this emulator at.
const ROWS: &[Row] = &[
    Row {
        case: "a client that reached this emulator at a loopback address",
        reached: "127.0.0.1:9297",
        region: "us-west-2",
        domain: "shop.published.example.com",
        published: "localhost",
    },
    Row {
        case: "a client that reached it at the loopback name itself",
        reached: "localhost:9297",
        region: "us-east-1",
        domain: "api.published.example.net",
        published: "localhost",
    },
    Row {
        case: "a client that reached it at an IPv6 loopback literal",
        reached: "[::1]:9297",
        region: "eu-central-1",
        domain: "*.stores.published.example.com",
        published: "localhost",
    },
    Row {
        case: "a client that reached it at a host naming a service",
        reached: "emulator.example.test:8443",
        region: "ap-south-1",
        domain: "internal",
        published: "localhost",
    },
    Row {
        case: "a client that resolves AWS's own hosts",
        reached: "apigateway.us-west-2.amazonaws.com",
        region: "us-west-2",
        domain: "aws.published.example.org",
        published: "localhost",
    },
];

/// Create the row's record, addressed at the host the row's client reached this emulator at.
async fn created(emulator: &MultiServiceRouter, row: &Row) -> Value {
    let (status, created) = call_at_host(
        emulator,
        row.reached,
        row.region,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": row.domain,
            "domainNameConfigurations": [{
                "certificateArn": certificate_arn("published-host"),
                "endpointType": "REGIONAL",
            }],
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {:?}: expected 201 from CreateDomainName, got {status} {created}",
        row.case
    );
    created
}

/// The one `apiGatewayDomainName` every configuration of `body` reports, which is the record's
/// own published host.
fn published_host(case: &str, body: &Value) -> String {
    let configurations = body
        .get("domainNameConfigurations")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected domainNameConfigurations in {body}"));
    assert!(
        !configurations.is_empty(),
        "case {case:?}: expected at least one configuration, got {body}"
    );
    let hosts: Vec<String> = configurations
        .iter()
        .map(|entry| as_str(entry, "apiGatewayDomainName"))
        .collect();
    let first = hosts[0].clone();
    assert!(
        hosts.iter().all(|host| *host == first),
        "case {case:?}: every configuration of one record publishes its one host, got {hosts:?}"
    );
    first
}

/// Assert `published` is a host this emulator answers on for a request that reached it at
/// `reached`: the name of that host, or the loopback name where it is an address — with no
/// port, no address literal, and never a host AWS publishes its own endpoints at.
fn assert_own_host(case: &str, published: &str, reached: &str) {
    assert!(
        !published.is_empty(),
        "case {case:?}: a record publishes a host for its endpoint, got nothing"
    );
    assert!(
        !published.contains(':'),
        "case {case:?}: a published domain name carries no port, got {published:?}"
    );
    assert!(
        published.parse::<std::net::IpAddr>().is_err(),
        "case {case:?}: a published domain name is no address literal, got {published:?}"
    );
    assert!(
        !addressing::addresses_an_aws_endpoint(published),
        "case {case:?}: a published domain name is never a host AWS publishes its own endpoints \
         at, got {published:?}"
    );
    assert!(
        addressing::names_the_loopback_interface(published)
            || addressing::host_only(reached).eq_ignore_ascii_case(published),
        "case {case:?}: a published domain name is a host this emulator answers on — the host \
         the request reached it at ({reached:?}) or the loopback name — got {published:?}"
    );
}

/// RULE: every reader of a custom domain name publishes the one host this emulator answers that
/// record on, for the request that minted it.
#[tokio::test]
async fn every_reader_publishes_a_host_this_emulator_answers_the_domain_name_on() {
    let (emulator, engine) = emulator_with_engine();

    for row in ROWS {
        let case = row.case;
        let created = created(&emulator, row).await;
        let published = published_host(case, &created);
        assert_eq!(
            published, row.published,
            "case {case:?}: expected the host this emulator was reached at, got {published:?}"
        );
        assert_own_host(case, &published, row.reached);

        // And the host is RECORDED as one this emulator answers at, which is where a resolver
        // of this emulator reads what address an alias or a `CNAME` a caller pointed at the
        // published value resolves to.
        let answering = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced addresses")
            .answering_service(&published);
        assert_eq!(
            answering.as_deref(),
            Some(SERVED_BY),
            "case {case:?}: expected {published:?} to be recorded as a host this emulator \
             answers at, got {answering:?}"
        );

        // The value is settled by the create and STORED, so a read reports it unchanged —
        // whichever address the reading client reaches this emulator at.
        for (reader, uri) in [
            ("GetDomainName", format!("/v2/domainnames/{}", row.domain)),
            ("GetDomainNames", "/v2/domainnames".to_string()),
        ] {
            let (status, body) = call_at_host(
                &emulator,
                "127.0.0.1:9297",
                row.region,
                "GET",
                &uri,
                None,
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from {reader}, got {status} {body}"
            );
            let read = match body.get("items").and_then(Value::as_array) {
                Some(items) => items
                    .iter()
                    .find(|entry| as_str(entry, "domainName") == row.domain)
                    .cloned()
                    .unwrap_or_else(|| panic!("case {case:?}: {reader} omitted the record: {body}")),
                None => body.clone(),
            };
            let reported = published_host(case, &read);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {reader} to report the published host {published:?}, \
                 got {reported:?}"
            );
        }
    }
}

/// Two custom domain names of one account are published on the ONE host this emulator answers
/// them on: the `Host` a request carries is what selects between them, so the host needs no
/// per-record label to place a request. And the record that says this emulator answers at that
/// host is held per domain name and SHARED: deleting one record leaves the host answering for
/// the other, and deleting the last of them withdraws it — so the register holds at most one
/// entry per record and nothing accumulates across create/delete cycles.
#[tokio::test]
async fn two_domain_names_of_one_account_are_published_on_the_one_host() {
    let (emulator, engine) = emulator_with_engine();
    let domains = ["first.shared.example.com", "second.shared.example.com"];
    let mut hosts = Vec::new();
    for domain in domains {
        let row = Row {
            case: "two records of one account",
            reached: "127.0.0.1:9297",
            region: "us-west-2",
            domain,
            published: "localhost",
        };
        let created = created(&emulator, &row).await;
        hosts.push(published_host(row.case, &created));
    }
    assert_eq!(
        hosts[0], hosts[1],
        "case \"two records of one account\": expected the one host this emulator answers them \
         on, got {hosts:?}"
    );

    // The shared hold: the first delete leaves the host answering for the record that is left,
    // and the last delete withdraws it.
    let published = hosts[0].clone();
    for (case, domain, still_answering) in [
        ("the first of two records deleted", domains[0], true),
        ("the last record deleted", domains[1], false),
    ] {
        let (status, body) = call_at_host(
            &emulator,
            "127.0.0.1:9297",
            "us-west-2",
            "DELETE",
            &format!("/v2/domainnames/{domain}"),
            None,
        )
        .await;
        assert_eq!(
            status, TEARDOWN_ACCEPTED,
            "case {case:?}: expected {TEARDOWN_ACCEPTED} from DeleteDomainName, got {status} \
             {body}"
        );
        let answered = ::service_common::published_data_planes::PublishedPlanes::of(&*engine)
            .expect("the engine vends the register of announced addresses")
            .answering_service(&published);
        let expected = still_answering.then_some(SERVED_BY);
        assert_eq!(
            answered.as_deref(),
            expected,
            "case {case:?}: expected {expected:?} for {published:?}, got {answered:?}"
        );
    }
}

/// RULE (the other half): the published host SERVES the record — a request arriving there with
/// the domain name as its `Host` is answered by the `{ApiId, Stage}` the matching api mapping
/// names.
///
/// The rows span the mapping that selects the api: the one carrying no key, which answers every
/// path no other claims, and a keyed one, each over its own api — so the answer says which of
/// them served the request.
#[tokio::test]
async fn the_published_host_serves_the_mapping_of_the_domain_name_in_its_host() {
    let (emulator, _engine) = emulator_with_engine();
    let domain = "mapped.published.example.com";
    let region = "us-west-2";
    let reached = "127.0.0.1:9297";

    let created = call_at_host(
        &emulator,
        reached,
        region,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": domain,
            "domainNameConfigurations": [{ "certificateArn": certificate_arn("mapped") }],
        })),
    )
    .await;
    assert_eq!(
        created.0, 201,
        "setup CreateDomainName: expected 201, got {} {}",
        created.0, created.1
    );
    let published = published_host("the mapped record", &created.1);
    assert_own_host("the mapped record", &published, reached);

    // Two quick-created apis, each fronting its own upstream — the shape a CloudFormation
    // `AWS::ApiGatewayV2::Api` with a `Target` and a `RouteKey` deploys.
    let root_api = quick_created(&emulator, region, "published-root", ROOT_UPSTREAM).await;
    let keyed_api = quick_created(&emulator, region, "published-keyed", KEYED_UPSTREAM).await;
    map(&emulator, region, domain, &root_api, None).await;
    map(&emulator, region, domain, &keyed_api, Some("keyed")).await;

    // (case, the path the client asks the domain name for, the upstream it must be sent to)
    let rows: &[(&str, &str, &str)] = &[
        ("the mapping carrying no key, at the domain's root", "/", ROOT_UPSTREAM),
        ("the keyed mapping, at its own key", "/keyed", KEYED_UPSTREAM),
    ];
    for (case, path, upstream) in rows {
        let answer: Answer = send(&emulator, domain, "GET", path, &[]).await;
        assert_eq!(
            answer.status, SENT_TO_THE_UPSTREAM,
            "case {case:?}: expected {SENT_TO_THE_UPSTREAM} from the mapped stage, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.location.as_deref(),
            Some(*upstream),
            "case {case:?}: expected the mapped api's own upstream {upstream:?}, got {:?}",
            answer.location
        );
    }
}

/// One HTTP api created the way a `Target` and a `RouteKey` create one — "the integration will
/// be HTTP_PROXY" over `upstream`, with the route and the stage that serves the api's root —
/// and its id.
async fn quick_created(
    emulator: &MultiServiceRouter,
    region: &str,
    name: &str,
    upstream: &str,
) -> String {
    let (status, created) = call_at_host(
        emulator,
        "127.0.0.1:9297",
        region,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": name,
            "protocolType": "HTTP",
            "routeKey": "ANY /",
            "target": upstream,
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateApi({name}): expected 201, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Map `api`'s root stage onto `key` of the domain name — `None` for the mapping that carries
/// no key, which answers every path no other mapping claims.
async fn map(
    emulator: &MultiServiceRouter,
    region: &str,
    domain: &str,
    api: &str,
    key: Option<&str>,
) {
    let mut request = json!({ "apiId": api, "stage": "$default" });
    if let Some(key) = key {
        request["apiMappingKey"] = json!(key);
    }
    let (status, created) = call_at_host(
        emulator,
        "127.0.0.1:9297",
        region,
        "POST",
        &format!("/v2/domainnames/{domain}/apimappings"),
        Some(request),
    )
    .await;
    assert_eq!(
        status, MAPPING_WRITTEN,
        "setup CreateApiMapping({key:?}): expected {MAPPING_WRITTEN}, got {status} {created}"
    );
}
