// SPDX-License-Identifier: CC0-1.0

//! Every requirement a refused value broke, stated as its own clause, and every member named
//! by the validator that refused it — on the wire.
//!
//! A `ValidationException` message is built from the request: it names the member that failed
//! and the requirements it failed, counted and joined. Four properties of that message are
//! pinned here, each over a TABLE of inputs rather than one call:
//!
//! * a value that breaks SEVERAL of its member's requirements is stated against every one of
//!   them — the bounds the model declares, the characters a region name is written with, and
//!   an expression the framework's constraint walk declares and cannot apply — and the
//!   envelope counts them all;
//! * a member the protocol boundary refuses is named by the request path it sits at,
//!   lowerCamel and dotted from the input's own member, however deep in the request that is;
//! * a member of an input Config validates in its own code is named by the name the model
//!   declares for it;
//! * a constraint one of a LIST's elements broke is stated once at the list member, quoting
//!   the list the request carried and nesting the whole set an element has to satisfy.
//!
//! Every case drives the emulator the way a client does, through the same `MultiServiceRouter`
//! the production router builds, reusing the `Emulator` harness
//! `config_setup_and_rule_loop` provides.

use serde_json::{json, Value};

use crate::config_setup_and_rule_loop::Emulator;

/// The characters the wire holds a value naming an AWS region to, as a clause advertises the
/// class.
const REGION_EXPRESSION: &str = "[a-z0-9-]+";

/// The longest a value naming an AWS region may be
/// (`smithy_query(query="shape", shape="AwsRegion")` gives `@length(1, 64)`).
const REGION_MAX_CHARS: usize = 64;

/// The value set `MaximumExecutionFrequency` admits, in the order this service lists one
/// (`smithy_query(query="shape", shape="MaximumExecutionFrequency")` gives the five values;
/// the listing order is the front door's and is pinned in the crate's own unit tests).
const STATED_FREQUENCIES: &str = "TwentyFour_Hours, Twelve_Hours, Three_Hours, Six_Hours, One_Hour";

/// The ARN form a stored query's `QueryArn` has to satisfy
/// (`smithy_query(query="shape", shape="QueryArn")`), as a clause quotes it: the model's own
/// expression, anchors included.
const QUERY_ARN_EXPRESSION: &str =
    r"^arn:aws[a-z\-]*:config:[a-z\-\d]+:\d+:stored-query/[a-zA-Z0-9-_]+/query-[a-zA-Z\d-_/]+$";

/// Call `operation`, require a 400 `ValidationException`, and return the message.
async fn refusal(emulator: &Emulator, operation: &str, body: &Value) -> String {
    let (status, parsed) = emulator.call(operation, body).await;
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(|wire| wire.rsplit('#').next().unwrap_or(wire))
        .unwrap_or("<none>");
    assert_eq!(
        (status, code),
        (400, "ValidationException"),
        "{operation}: expected HTTP 400 ValidationException, got {status} with {parsed}"
    );
    parsed
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{operation}: expected a message in {parsed}"))
        .to_string()
}

/// The envelope over `clauses`, as every refusal of this service counts and joins them.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// One clause: the value the request carried, the member it sat at, and the requirement.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// A request of `operation` carrying `region` at the member that operation names a region
/// with, with every other member of it well formed.
fn carrying_region(operation: &str, region: &str) -> Value {
    match operation {
        "GetAggregateResourceConfig" => json!({
            "ConfigurationAggregatorName": "aggregated",
            "ResourceIdentifier": {
                "SourceAccountId": "000000000000",
                "SourceRegion": region,
                "ResourceId": "i-0123456789abcdef0",
                "ResourceType": "AWS::EC2::Instance",
            },
        }),
        "PutAggregationAuthorization" => json!({
            "AuthorizedAccountId": "000000000000",
            "AuthorizedAwsRegion": region,
        }),
        "DeletePendingAggregationRequest" => json!({
            "RequesterAccountId": "000000000000",
            "RequesterAwsRegion": region,
        }),
        "GetAggregateComplianceDetailsByConfigRule" => json!({
            "ConfigurationAggregatorName": "aggregated",
            "ConfigRuleName": "a-rule",
            "AccountId": "000000000000",
            "AwsRegion": region,
        }),
        other => panic!("no region body for {other}"),
    }
}

#[tokio::test]
async fn a_region_outside_its_class_is_stated_beside_the_bound_it_broke() {
    // Rows differ along which operation carries the region and at which member (directly on
    // the input, and inside the structure a read nests), and along what is wrong with the
    // value: empty, too long and outside the class, too long and inside it — and a value the
    // class admits, which breaks nothing.
    let too_long_outside = "A".repeat(REGION_MAX_CHARS + 1);
    let too_long_inside = "a".repeat(REGION_MAX_CHARS + 1);
    let too_short = String::new();
    let at_the_bound = "u".repeat(REGION_MAX_CHARS);
    let shortest = "r".to_string();
    let bound_requirement = format!("Member must have length less than or equal to {REGION_MAX_CHARS}");
    let expression_requirement =
        format!("Member must satisfy regular expression pattern: {REGION_EXPRESSION}");
    let floor_requirement = "Member must have length greater than or equal to 1".to_string();

    let members = [
        ("GetAggregateResourceConfig", "resourceIdentifier.sourceRegion"),
        ("PutAggregationAuthorization", "authorizedAwsRegion"),
        ("DeletePendingAggregationRequest", "requesterAwsRegion"),
        ("GetAggregateComplianceDetailsByConfigRule", "awsRegion"),
    ];

    for (operation, member) in members {
        let emulator = Emulator::new();
        let rows: [(&str, &str, Vec<String>); 3] = [
            (
                "an empty region breaks the floor and the class",
                too_short.as_str(),
                vec![
                    clause(&too_short, member, &floor_requirement),
                    clause(&too_short, member, &expression_requirement),
                ],
            ),
            (
                "a region past the maximum and outside the class breaks both",
                too_long_outside.as_str(),
                vec![
                    clause(&too_long_outside, member, &bound_requirement),
                    clause(&too_long_outside, member, &expression_requirement),
                ],
            ),
            (
                "a region past the maximum and inside the class breaks the bound alone",
                too_long_inside.as_str(),
                vec![clause(&too_long_inside, member, &bound_requirement)],
            ),
        ];

        for (case, region, clauses) in rows {
            let body = carrying_region(operation, region);
            let message = refusal(&emulator, operation, &body).await;
            let expected = envelope(&clauses);
            assert_eq!(
                message, expected,
                "case {case:?} at {member:?} of {operation}: expected {expected:?}, got \
                 {message:?}"
            );
        }

        // A value the class admits breaks no requirement of that member, whatever its
        // length: the request is answered about something else, never about the region.
        for (case, region) in [
            ("a well-formed region", "us-west-2"),
            ("a region at the length bound", at_the_bound.as_str()),
            ("the shortest region the bounds admit", shortest.as_str()),
        ] {
            let body = carrying_region(operation, region);
            let (_, parsed) = emulator.call(operation, &body).await;
            let message = parsed
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !message.contains(member) && !message.contains(REGION_EXPRESSION),
                "case {case:?} at {member:?} of {operation}: expected no clause about the \
                 region, got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_expression_the_walk_cannot_apply_is_stated_all_the_same() {
    // The stored-query ARN's expression is one the framework's constraint walk declares and
    // its engine will not compile, so the walk admits every value at that member. The rows
    // differ along what the submitted ARN is wrong about: empty (the expression and the
    // length floor), a value inside the length bounds that is no ARN at all, an ARN of
    // another service, and one of this service's ARNs whose resource segment is wrong.
    let emulator = Emulator::new();
    let expression_requirement =
        format!("Member must satisfy regular expression pattern: {QUERY_ARN_EXPRESSION}");
    let floor_requirement = "Member must have length greater than or equal to 1";
    let rows: [(&str, &str, Vec<String>); 4] = [
        (
            "an empty ARN breaks the expression and the floor",
            "",
            vec![
                clause("", "QueryArn", &expression_requirement),
                clause("", "QueryArn", floor_requirement),
            ],
        ),
        (
            "text that is no ARN at all",
            "not-an-arn",
            vec![clause("not-an-arn", "QueryArn", &expression_requirement)],
        ),
        (
            "an ARN of another service",
            "arn:aws:s3:::a-bucket",
            vec![clause(
                "arn:aws:s3:::a-bucket",
                "QueryArn",
                &expression_requirement,
            )],
        ),
        (
            "a Config ARN naming another resource type",
            "arn:aws:config:us-west-2:000000000000:config-rule/a-rule",
            vec![clause(
                "arn:aws:config:us-west-2:000000000000:config-rule/a-rule",
                "QueryArn",
                &expression_requirement,
            )],
        ),
    ];

    for (case, arn, clauses) in rows {
        let body = json!({
            "StoredQuery": {
                "QueryName": "a-query",
                "QueryArn": arn,
                "Expression": "SELECT resourceId",
            },
        });
        let message = refusal(&emulator, "PutStoredQuery", &body).await;
        let expected = envelope(&clauses);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A value the expression admits is refused for nothing: the write is served and the
    // query it stored reads back.
    let account = emulator_server::emulator_account_id().to_string();
    let well_formed = format!(
        "arn:aws:config:{}:{account}:stored-query/a-query/query-abc",
        emulator.region
    );
    let body = json!({
        "StoredQuery": {
            "QueryName": "a-query",
            "QueryArn": well_formed,
            "Expression": "SELECT resourceId",
        },
    });
    emulator.ok("PutStoredQuery", &body).await;
    let read = emulator
        .ok("GetStoredQuery", &json!({ "QueryName": "a-query" }))
        .await;
    assert_eq!(
        read["StoredQuery"]["QueryName"], json!("a-query"),
        "case \"a well-formed ARN\": expected the write to be served and read back, got {read}"
    );
}

#[tokio::test]
async fn a_nested_member_is_named_by_the_request_path_it_sits_at() {
    // The input of this write is ONE nested structure, so the path is the only thing naming
    // which of its fields was rejected. Rows differ along which member of that structure
    // broke a requirement, how deep it sits, and which class of requirement it was: an
    // enumerated value set, a character rule, a length maximum at the top level of the
    // structure and one a further structure down.
    let emulator = Emulator::new();
    let over_long = "s".repeat(257);
    let rows: [(&str, Value, String); 4] = [
        (
            "a value outside an enumerated set",
            json!({
                "ConfigRule": {
                    "ConfigRuleName": "a-rule",
                    "MaximumExecutionFrequency": "Hourly",
                    "Source": { "Owner": "AWS", "SourceIdentifier": "S3_BUCKET_VERSIONING_ENABLED" },
                }
            }),
            clause(
                "Hourly",
                "configRule.maximumExecutionFrequency",
                &format!("Member must satisfy enum value set: [{STATED_FREQUENCIES}]"),
            ),
        ),
        (
            "another value outside the same set",
            json!({
                "ConfigRule": {
                    "ConfigRuleName": "a-rule",
                    "MaximumExecutionFrequency": "one_hour",
                    "Source": { "Owner": "AWS", "SourceIdentifier": "S3_BUCKET_VERSIONING_ENABLED" },
                }
            }),
            clause(
                "one_hour",
                "configRule.maximumExecutionFrequency",
                &format!("Member must satisfy enum value set: [{STATED_FREQUENCIES}]"),
            ),
        ),
        (
            "a length maximum on a member of the structure",
            json!({
                "ConfigRule": {
                    "ConfigRuleName": "a-rule",
                    "Description": "d".repeat(257),
                    "Source": { "Owner": "AWS", "SourceIdentifier": "S3_BUCKET_VERSIONING_ENABLED" },
                }
            }),
            clause(
                &"d".repeat(257),
                "configRule.description",
                "Member must have length less than or equal to 256",
            ),
        ),
        (
            "a length maximum one structure further down",
            json!({
                "ConfigRule": {
                    "ConfigRuleName": "a-rule",
                    "Source": { "Owner": "AWS", "SourceIdentifier": over_long },
                }
            }),
            clause(
                &over_long,
                "configRule.source.sourceIdentifier",
                "Member must have length less than or equal to 256",
            ),
        ),
    ];

    for (case, body, expected_clause) in rows {
        let message = refusal(&emulator, "PutConfigRule", &body).await;
        let expected = envelope(std::slice::from_ref(&expected_clause));
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn an_element_of_a_nested_list_is_stated_at_the_list_member() {
    // The list sits inside the FILTER structure this read nests, so the clause names the
    // whole position the walk reports that list at. Rows differ along how many of the
    // elements offended, what was wrong with each (too long, empty), and whether a
    // well-formed element sat beside them — which is where the quoted list has to carry
    // every element the request sent.
    let emulator = Emulator::new();
    // The set an element of that filter has to satisfy: the bounds the element shape
    // declares (`smithy_query(query="shape", shape="ConformancePackComplianceResourceIds")`
    // gives a member targeting `StringWithCharLimit256`, `@length(1, 256)`), closed by the
    // requirement that an element be present.
    let element_set = "Member must satisfy constraint: [Member must have length less than or \
                       equal to 256, Member must have length greater than or equal to 1, \
                       Member must not be null]";
    let over_long = "r".repeat(300);
    let also_over_long = "s".repeat(257);
    let rows: [(&str, Vec<String>, String); 4] = [
        (
            "one element past the maximum",
            vec![over_long.clone()],
            format!("[{over_long}]"),
        ),
        (
            "two elements past the maximum, one clause",
            vec![over_long.clone(), also_over_long.clone()],
            format!("[{over_long}, {also_over_long}]"),
        ),
        (
            "one offending element beside a well-formed one",
            vec![over_long.clone(), "i-0123456789abcdef0".to_string()],
            format!("[{over_long}, i-0123456789abcdef0]"),
        ),
        (
            "an empty element, under the minimum",
            vec![String::new(), "i-0123456789abcdef0".to_string()],
            "[, i-0123456789abcdef0]".to_string(),
        ),
    ];

    for (case, resource_ids, quoted) in rows {
        let body = json!({
            "ConformancePackName": "a-pack",
            "Filters": {
                "ResourceType": "AWS::EC2::Instance",
                "ResourceIds": resource_ids,
            },
        });
        let message = refusal(&emulator, "GetConformancePackComplianceDetails", &body).await;
        let expected = envelope(&[clause(&quoted, "filters.resourceIds", element_set)]);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A constraint the list ITSELF broke keeps its own clause at the same member, with no
    // nested set: the filter admits at most five resource ids
    // (`smithy_query(query="shape", shape="ConformancePackComplianceResourceIds")` gives
    // `@length(0, 5)`).
    let six: Vec<String> = (0..6).map(|index| format!("i-{index}")).collect();
    let body = json!({
        "ConformancePackName": "a-pack",
        "Filters": { "ResourceType": "AWS::EC2::Instance", "ResourceIds": six.clone() },
    });
    let message = refusal(&emulator, "GetConformancePackComplianceDetails", &body).await;
    let expected = envelope(&[clause(
        &format!("[{}]", six.join(", ")),
        "filters.resourceIds",
        "Member must have length less than or equal to 5",
    )]);
    assert_eq!(
        message, expected,
        "case \"one id past the list's own maximum\": expected {expected:?}, got {message:?}"
    );
}
