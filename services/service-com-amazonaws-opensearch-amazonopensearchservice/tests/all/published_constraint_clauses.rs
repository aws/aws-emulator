// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a constraint refusal of this service states about one member:
//! the requirement set a collection's clause lists, which value half each clause of one
//! member carries, the order those clauses run in, and the sets and expressions the service
//! publishes where this model declares others.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`], the envelope and clause
//! builders from [`super::constraint_refusal_messages`] and the maintenance helpers from
//! [`super::domain_maintenance`]; this suite adds no second copy of any of them.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one call:
//!
//! 1. a clause about a collection member lists the element shape's WHOLE requirement set —
//!    the bounds the model declares for it AND the bounds the API publishes for a shape the
//!    model declares none for — wherever that collection sits: directly on the input, inside
//!    a structure the input carries, and inside a structure that is itself an element of a
//!    list;
//! 2. the clauses of ONE member carry the value it submitted unless that value has text to
//!    repeat: a member broken on several requirements states them without the value, and one
//!    sent EMPTY states `''` in every clause. The clauses of one member run ceiling,
//!    expression, floor;
//! 3. the maintenance actions a request may name are the ones the service PUBLISHES: the
//!    action this model does not declare is accepted and read back, and a value outside the
//!    published set is refused listing that whole set — on both operations that take one,
//!    before either resolves the domain the request names;
//! 4. a member's own MODELLED expression is a requirement on the whole value, so a value it
//!    cannot account for end to end is refused quoting THAT expression rather than the
//!    stricter shape the service also holds the member to;
//! 5. a member held to SEVERAL published statements of its syntax is refused quoting the
//!    first of them the value is outside of, which is the widest requirement it breaks.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    MAINTAINABLE_DATA_NODES, NODE_TYPE_DATA, PUBLISHED_MAINTENANCE_ACTIONS,
};
use service_common::validation_message::hashed_enum_order;

use super::constraint_refusal_messages::{clause, expression, report, value_set};
use super::domain_lifecycle::{error_code, string_member, Answer, Emulator, PREFIX};
use super::domain_maintenance::{create, list, node_of, start, status};

/// The requirement set `Region` declares, as a collection's clause lists it: `@length(5,
/// 30)` and `@pattern("^[a-z][a-z0-9\-]+$")`
/// (`smithy_query(query="shape",shape="Region")`), the expression quoted without the
/// whole-value pair this service drops.
const REGION_SET: &str = "Member must satisfy constraint: [Member must have length less than or \
                          equal to 30, Member must have length greater than or equal to 5, \
                          Member must satisfy regular expression pattern: [a-z][a-z0-9\\-]+]";

/// The requirement set `PackageID` is published with, as a collection's clause lists it.
///
/// The model declares the `@pattern` alone
/// (`smithy_query(query="shape",shape="PackageID")`) and the API publishes a width for the
/// shape beside it, which is why both bounds are listed; the expression is quoted as the
/// model writes it, because each of its two branches carries the whole-value pair.
const PACKAGE_ID_SET: &str = "Member must satisfy constraint: [Member must have length less than \
                              or equal to 70, Member must have length greater than or equal to 1, \
                              Member must satisfy regular expression pattern: \
                              ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$]";

/// The requirement a filter name's `@pattern` states, quoted as this service quotes one
/// (`Filter$Name` targets `NonEmptyString`, `@length(1, 100)` and
/// `@pattern("^[a-zA-Z0-9\-\_\.]+$")`, `smithy_query(query="shape",shape="Filter")`).
fn filter_name_expression() -> String {
    expression(r"[a-zA-Z0-9\-\_\.]+")
}

/// The clause a member whose value is NOT stated carries: the member path and the
/// requirement alone.
fn valueless(path: &str, requirement: &str) -> String {
    format!("Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// The `message` of an answer that must be a `400 ValidationException`, with the case named
/// on failure.
fn refusal(answer: &Answer, case: &str) -> String {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected 400, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        error_code(answer),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        answer.body
    );
    answer.body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a refusal message, got {:?}", answer.body))
        .to_owned()
}

/// `AuthorizeVpcEndpointAccess`: `POST /2021-01-01/opensearch/domain/{DomainName}
/// /authorizeVpcEndpointAccess`, carrying `regions` as the service options' supported
/// Regions.
async fn authorize(emulator: &Emulator, regions: Value) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain/probe-endpoint-access/authorizeVpcEndpointAccess"),
            Some(json!({
                "Account": "123456789012",
                "ServiceOptions": { "SupportedRegions": regions },
            })),
        )
        .await
}

/// `RevokeVpcEndpointAccess`: the same member on a second operation, so the rule under test
/// is the member's rather than one operation's.
async fn revoke(emulator: &Emulator, regions: Value) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/domain/probe-endpoint-access/revokeVpcEndpointAccess"),
            Some(json!({
                "Account": "123456789012",
                "ServiceOptions": { "SupportedRegions": regions },
            })),
        )
        .await
}

/// RULE 1: a collection member's clause lists the element shape's whole requirement set,
/// wherever the collection sits in the input.
#[tokio::test]
async fn a_collection_clause_lists_the_whole_element_requirement_set() {
    let emulator = Emulator::new();

    // The rows differ along what the rule generalises over: which of the element shape's
    // requirements the value breaks, how many elements offend, whether a valid element sits
    // beside them, and how deep in the input the collection sits.
    let too_long = "a".repeat(31);
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "a Region outside the element shape's expression",
            json!(["9us-west-2"]),
            format!(
                "1 validation error detected: Value '[9us-west-2]' at \
                 'serviceOptions.supportedRegions' failed to satisfy constraint: {REGION_SET}"
            ),
        ),
        (
            "a Region below the element shape's floor",
            json!(["us"]),
            format!(
                "1 validation error detected: Value '[us]' at 'serviceOptions.supportedRegions' \
                 failed to satisfy constraint: {REGION_SET}"
            ),
        ),
        (
            "a Region past its ceiling",
            json!([too_long.clone()]),
            format!(
                "1 validation error detected: Value '[{too_long}]' at \
                 'serviceOptions.supportedRegions' failed to satisfy constraint: {REGION_SET}"
            ),
        ),
        (
            "two offending Regions in one list",
            json!(["9us-west-2", "us"]),
            format!(
                "1 validation error detected: Value '[9us-west-2, us]' at \
                 'serviceOptions.supportedRegions' failed to satisfy constraint: {REGION_SET}"
            ),
        ),
        (
            "an offending Region beside a valid one",
            json!(["us-west-2", "9us-west-2"]),
            format!(
                "1 validation error detected: Value '[9us-west-2]' at \
                 'serviceOptions.supportedRegions' failed to satisfy constraint: {REGION_SET}"
            ),
        ),
    ];

    for (case, regions, expected) in rows {
        for (operation, answer) in [
            ("AuthorizeVpcEndpointAccess", authorize(&emulator, regions.clone()).await),
            ("RevokeVpcEndpointAccess", revoke(&emulator, regions.clone()).await),
        ] {
            let case = format!("{operation}: {case}");
            let stated = refusal(&answer, &case);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // A list every element of which satisfies the element shape states no clause about the
    // member at all — including a Region at each published width bound.
    for (case, regions) in [
        ("a Region at the shortest admitted width", json!(["us-ea"])),
        ("a Region at the longest admitted width", json!(["a".repeat(30)])),
        ("several admitted Regions", json!(["us-west-2", "eu-central-1"])),
        ("no Region at all", json!([])),
    ] {
        let answer = authorize(&emulator, regions).await;
        assert_ne!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: an admitted list must earn no constraint refusal, got {:?}",
            answer.body
        );
    }
}

/// RULE 1, the deeper position and the published width: the prerequisite ids of ONE package
/// of `AssociatePackages`'s list — a collection inside a structure that is itself an element
/// of a list — and the same element shape at the top of another operation's input.
#[tokio::test]
async fn a_nested_collection_clause_lists_the_published_element_set() {
    let emulator = Emulator::new();

    // (case, the request body, the member the clause names, the elements it echoes)
    let rows: Vec<(&str, Value, &str, &str)> = vec![
        (
            "a prerequisite package id in the wrong case",
            json!({
                "DomainName": "probe-package-domain",
                "PackageList": [{
                    "PackageID": "pkg-0123456789abcdef",
                    "PrerequisitePackageIDList": ["pkg-0A1B2C3D"],
                }],
            }),
            "packageList.1.member.prerequisitePackageIDList",
            "pkg-0A1B2C3D",
        ),
        (
            "a prerequisite id of a package further down the list",
            json!({
                "DomainName": "probe-package-domain",
                "PackageList": [
                    { "PackageID": "pkg-0123456789abcdef" },
                    {
                        "PackageID": "pkg-0123456789abcdef",
                        "PrerequisitePackageIDList": ["not-a-package-id"],
                    },
                ],
            }),
            "packageList.2.member.prerequisitePackageIDList",
            "not-a-package-id",
        ),
    ];

    for (case, body, path, elements) in rows {
        let answer = emulator
            .call(
                "POST",
                &format!("{PREFIX}/packages/associateMultiple"),
                Some(body),
            )
            .await;
        let stated = refusal(&answer, case);
        let expected = format!(
            "1 validation error detected: Value '[{elements}]' at '{path}' failed to satisfy \
             constraint: {PACKAGE_ID_SET}"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The width belongs to the SHAPE, so the same set is listed for the top-level list of
    // package ids another operation takes.
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/dissociateMultiple"),
            Some(json!({
                "DomainName": "probe-package-domain",
                "PackageList": ["not-a-package-id"],
            })),
        )
        .await;
    let case = "DissociatePackages with a malformed package id";
    let stated = refusal(&answer, case);
    let expected = format!(
        "1 validation error detected: Value '[not-a-package-id]' at 'packageList' failed to \
         satisfy constraint: {PACKAGE_ID_SET}"
    );
    assert_eq!(
        stated, expected,
        "case {case:?}: expected {expected:?}, got {stated:?}"
    );
}

/// `DescribeInboundConnections` / `DescribeOutboundConnections`: `POST /2021-01-01
/// /opensearch/cc/{direction}Connection/search`, filtering on one filter named `name`.
async fn search_connections(emulator: &Emulator, direction: &str, name: &str) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/opensearch/cc/{direction}Connection/search"),
            Some(json!({
                "Filters": [{ "Name": name, "Values": ["probe"] }],
            })),
        )
        .await
}

/// RULE 2: the value half of each clause of one member, and the order those clauses run in.
#[tokio::test]
async fn a_members_clauses_state_its_value_and_run_ceiling_expression_floor() {
    let emulator = Emulator::new();

    let path = "filters.1.member.name";
    let at_least_one = "Member must have length greater than or equal to 1";
    let at_most_100 = "Member must have length less than or equal to 100";
    // A name past the ceiling AND outside the expression: 101 characters, one of them a
    // space, which no character the expression admits is.
    let long_and_malformed = format!("{} ", "a".repeat(100));

    // (case, the filter name sent, the whole message the refusal states). The rows differ
    // along which requirements one value breaks, how many of them, and whether the value
    // has any text to state.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a name sent empty, outside the expression and below the floor",
            String::new(),
            report(&[
                clause("", path, &filter_name_expression()),
                clause("", path, at_least_one),
            ]),
        ),
        (
            "a name past the ceiling and outside the expression",
            long_and_malformed.clone(),
            report(&[
                valueless(path, at_most_100),
                valueless(path, &filter_name_expression()),
            ]),
        ),
        (
            "a name outside the expression alone",
            "probe name".to_string(),
            report(&[clause("probe name", path, &filter_name_expression())]),
        ),
        (
            "a name past the ceiling alone",
            "a".repeat(101),
            report(&[clause(&"a".repeat(101), path, at_most_100)]),
        ),
    ];

    for (case, name, expected) in rows {
        // The same filter member on both directions of the connection listing, so what is
        // asserted is the member's rule rather than one operation's.
        for direction in ["inbound", "outbound"] {
            let case = format!("{direction}: {case}");
            let answer = search_connections(&emulator, direction, &name).await;
            let stated = refusal(&answer, &case);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE 3: the published maintenance actions are the set a request is held to and the set a
/// refusal lists.
#[tokio::test]
async fn the_published_maintenance_actions_are_accepted_and_listed() {
    let emulator = Emulator::new();
    create(
        &emulator,
        "maintenance-probe",
        super::domain_maintenance::every_role(MAINTAINABLE_DATA_NODES),
    )
    .await;
    let node_id = node_of(&emulator, "maintenance-probe", NODE_TYPE_DATA).await;

    // The action this model does not declare is one the service takes: accepted, recorded,
    // and read back under the action the request named.
    let answer = start(
        &emulator,
        "maintenance-probe",
        "REPLACE_NODE",
        Some(node_id.as_str()),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case StartDomainMaintenance(REPLACE_NODE): expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let maintenance_id = string_member(
        &answer.body,
        "MaintenanceId",
        "StartDomainMaintenance(REPLACE_NODE)",
    );
    let read = status(&emulator, "maintenance-probe", &maintenance_id).await;
    assert_eq!(
        read.status, 200,
        "case GetDomainMaintenanceStatus(REPLACE_NODE): expected 200, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        string_member(&read.body, "Action", "GetDomainMaintenanceStatus(REPLACE_NODE)"),
        "REPLACE_NODE",
        "case GetDomainMaintenanceStatus(REPLACE_NODE): expected the action the request named, \
         got {:?}",
        read.body
    );
    // And the listing narrowed to that action carries it, so the set the listing filters on
    // is the same published set.
    let listed = list(
        &emulator,
        "maintenance-probe",
        "?action=REPLACE_NODE",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case ListDomainMaintenances(REPLACE_NODE): expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    let carried: Vec<String> = listed.body["DomainMaintenances"]
        .as_array()
        .unwrap_or_else(|| panic!("case ListDomainMaintenances(REPLACE_NODE): expected a list"))
        .iter()
        .map(|record| {
            string_member(record, "MaintenanceId", "ListDomainMaintenances(REPLACE_NODE)")
        })
        .collect();
    assert_eq!(
        carried,
        vec![maintenance_id],
        "case ListDomainMaintenances(REPLACE_NODE): expected the action started above, got {:?}",
        listed.body
    );

    // A value outside the published set is refused listing that whole set, on both
    // operations that take an action — and on a domain this account does not hold, which is
    // what pins that the set is applied BEFORE the domain is resolved.
    let requirement = value_set(&hashed_enum_order(PUBLISHED_MAINTENANCE_ACTIONS));
    for outside in [
        "REBOOT_DOMAIN",
        "REBOOT_CLUSTER",
        "replace_node",
        "RESTART_DASHBOARDS",
    ] {
        for domain in ["maintenance-probe", "no-such-domain"] {
            let started = start(&emulator, domain, outside, Some(node_id.as_str())).await;
            let case = format!("StartDomainMaintenance({domain}, {outside})");
            let stated = refusal(&started, &case);
            let expected = report(&[clause(outside, "action", &requirement)]);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );

            let listed = list(&emulator, domain, &format!("?action={outside}")).await;
            let case = format!("ListDomainMaintenances({domain}, {outside})");
            let stated = refusal(&listed, &case);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE 5: the statements of an `applicationId`'s syntax this service publishes are applied
/// widest first, so a clause quotes the first of them the value is outside of.
#[tokio::test]
async fn an_application_ids_clause_quotes_the_widest_requirement_it_breaks() {
    let emulator = Emulator::new();

    let width = expression("[a-z0-9-]{3,30}");
    let class = expression("[a-z0-9]+");
    let at_most_30 = "Member must have length less than or equal to 30";
    let thirty_one = format!("{}-abc", "a".repeat(27));

    // (case, the id sent, the clauses the refusal states). The rows differ along which of
    // the two published requirements the value breaks, and how: a character neither admits,
    // a hyphen only the wider one admits, a width only the wider one bounds, and both at
    // once.
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "an id carrying characters neither requirement admits",
            "Sim2realAppa1993bc4b14".to_string(),
            vec![width.clone()],
        ),
        (
            "an id the hyphen-admitting requirement takes",
            "sim2real-appa751d5c7050".to_string(),
            vec![class.clone()],
        ),
        (
            "an id shorter than the published width",
            "ab".to_string(),
            vec![width.clone()],
        ),
        (
            "an id past that width, which states its bound as well",
            thirty_one.clone(),
            vec![width.clone(), at_most_30.to_string()],
        ),
        (
            "an id outside both, and past the width",
            format!("{}_X", "a".repeat(30)),
            vec![width.clone(), at_most_30.to_string()],
        ),
    ];

    for (case, application_id, requirements) in rows {
        // The member on a URI LABEL and on a QUERY parameter, of two operations: what is
        // asserted is the member's published syntax rather than one operation's.
        let addressed = [
            (
                "DeregisterCapability",
                format!(
                    "{PREFIX}/opensearch/application/{application_id}/capability/deregister/Probe"
                ),
                "DELETE",
            ),
            (
                "ListMigrations",
                format!("{PREFIX}/opensearch/app-migrations?applicationId={application_id}"),
                "GET",
            ),
        ];
        for (operation, uri, method) in addressed {
            let case = format!("{operation}: {case}");
            let answer = emulator.call(method, &uri, None).await;
            let stated = refusal(&answer, &case);
            let expected = report(
                &requirements
                    .iter()
                    .map(|requirement| clause(&application_id, "applicationId", requirement))
                    .collect::<Vec<String>>(),
            );
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// RULE 4: the modelled expression is a requirement on the WHOLE value, and the shape the
/// service holds an application ARN to is a rule of its own behind it.
#[tokio::test]
async fn a_modelled_expression_is_stated_over_the_whole_value() {
    let emulator = Emulator::new();

    // `ARN` is `@pattern(".*")` with `@length(20, 2048)`
    // (`smithy_query(query="operation",operation="PutDefaultApplicationSetting")`): the
    // expression admits every character except a line terminator, so a value carrying one is
    // outside it however well formed the rest is.
    let modelled = expression(".*");
    let well_formed = "arn:aws:opensearch:us-west-2:000000000000:application/probe-app";
    let stated_shape =
        expression(r"arn:aws[a-z\-]*:[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]*/(.+)");

    // (case, the ARN sent, the requirement the one clause states)
    let rows: Vec<(&str, String, &String)> = vec![
        (
            "a line terminator inside the resource",
            format!("{well_formed}\nx"),
            &modelled,
        ),
        (
            "a line terminator at the end",
            format!("{well_formed}\n"),
            &modelled,
        ),
        (
            "a line terminator in a value that is no ARN at all",
            format!("{}\nnothing", "n".repeat(20)),
            &modelled,
        ),
        (
            "no ARN at all, and no line terminator",
            "n".repeat(40),
            &stated_shape,
        ),
        (
            "an ARN missing its resource",
            "arn:aws:opensearch:us-west-2:000000000000:application".to_string(),
            &stated_shape,
        ),
    ];

    for (case, application_arn, requirement) in rows {
        let answer = emulator
            .call(
                "PUT",
                &format!("{PREFIX}/opensearch/defaultApplicationSetting"),
                Some(json!({ "applicationArn": application_arn, "setAsDefault": true })),
            )
            .await;
        let stated = refusal(&answer, case);
        let expected = report(&[clause(&application_arn, "applicationArn", requirement)]);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // A value BOTH rules admit is carried past them, to whatever this account holds under
    // that ARN: the whole-value reading refuses nothing the expression accounts for.
    let answer = emulator
        .call(
            "PUT",
            &format!("{PREFIX}/opensearch/defaultApplicationSetting"),
            Some(json!({ "applicationArn": well_formed, "setAsDefault": true })),
        )
        .await;
    assert_ne!(
        error_code(&answer),
        "ValidationException",
        "case a well-formed ARN: expected no constraint refusal, got {:?}",
        answer.body
    );
}
