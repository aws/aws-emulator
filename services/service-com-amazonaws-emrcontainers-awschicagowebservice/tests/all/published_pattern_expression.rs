// SPDX-License-Identifier: CC0-1.0

//! WHICH EXPRESSION a `@pattern` refusal of this service quotes, end to end.
//!
//! Every call goes through the production path: the service is mounted in the real
//! `MultiServiceRouter` by the harness [`crate::virtual_cluster_job_run_loop::Emr`] and
//! driven with restJson1 HTTP requests, so routing, deserialization, constraint validation
//! and the refusal wording all run exactly as they do for an AWS SDK client.
//!
//! The rule under test, a property of the SERVICE rather than of one operation or one
//! member: the `Member must satisfy regular expression pattern:` clause quotes the
//! expression the service PUBLISHES for the member's shape. For most of this service's
//! shapes that is the model's text WITHOUT the whole-value anchors written around it — the
//! `^` and `$` are how Smithy turns a find into a whole-string match rather than part of the
//! character grammar, so what a client lifting the expression out of the message
//! re-validates with is the expression inside them. For an ARN-valued shape, whose
//! expression pins the whole value on its own, the published text is the model's as
//! declared. The CHECK still runs the model's pattern as written: every row below is refused
//! exactly where the anchored expression refuses it.
//!
//! The rows span what the rule generalises over: which operation and member carries the
//! pattern (a body member, a member nested inside a structure, a URI label), how the model
//! writes the expression (a bare character class, a grouped top-level alternation, an
//! ARN expression with nested groups), and the two boundaries of the rule — an expression the
//! model anchors at NEITHER end, which has no pair to drop, and an ARN-valued shape, which
//! keeps the pair it was declared with.

use serde_json::{json, Value};

use crate::managed_endpoint_listing::endpoint_body;
use crate::virtual_cluster_job_run_loop::{runnable_body, spark_submit_driver, text, Emr};

/// The client error a constraint refusal of this service travels under (smithy_query:
/// digest).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One value refused for its member's `@pattern`, and the expression the clause must quote.
struct Row {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The member the clause is stated at, as the walk spells it.
    member: &'static str,
    /// The value the request carried at that member, which the clause echoes.
    value: &'static str,
    /// The expression the MODEL writes, anchors included.
    declared: &'static str,
    /// The expression the clause must quote.
    quoted: &'static str,
}

/// `ResourceNameString`'s expression (smithy_query: shape `ResourceNameString`), carried by
/// the `name` of every create and of `StartJobRun`.
const RESOURCE_NAME: (&str, &str) = (r"^[\.\-_/#A-Za-z0-9]+$", r"[\.\-_/#A-Za-z0-9]+");

/// `ReleaseLabel`'s expression (smithy_query: shape `ReleaseLabel`).
const RELEASE_LABEL: (&str, &str) = (r"^[\.\-_/A-Za-z0-9]+$", r"[\.\-_/A-Za-z0-9]+");

/// `ResourceIdString`'s expression (smithy_query: shape `ResourceIdString`), carried by the
/// `@httpLabel` identifiers of every addressed operation.
const RESOURCE_ID: (&str, &str) = ("^[0-9a-z]+$", "[0-9a-z]+");

/// `ParametricReleaseLabel`'s expression (smithy_query: shape `ParametricReleaseLabel`): a
/// top-level alternation the model wraps in ONE group, so the pair is all that comes off.
const PARAMETRIC_RELEASE_LABEL: (&str, &str) = (
    r"^([\.\-_/A-Za-z0-9]+|\$\{[a-zA-Z]\w*\})$",
    r"([\.\-_/A-Za-z0-9]+|\$\{[a-zA-Z]\w*\})",
);

/// `IAMRoleArn`'s expression (smithy_query: shape `IAMRoleArn`): an ARN-valued shape, whose
/// expression pins the whole value on its own, so the service publishes it as declared.
const IAM_ROLE_ARN: (&str, &str) = (
    r"^arn:(aws[a-zA-Z0-9-]*):iam::(\d{12})?:(role((\u002F)|(\u002F[\u0021-\u007F]+\u002F))[\w+=,.@-]+)$",
    r"^arn:(aws[a-zA-Z0-9-]*):iam::(\d{12})?:(role((\u002F)|(\u002F[\u0021-\u007F]+\u002F))[\w+=,.@-]+)$",
);

/// `ClientToken`'s expression (smithy_query: shape `ClientToken`): the model anchors NEITHER
/// end, so there is no pair to take off and the clause quotes it as written.
const CLIENT_TOKEN: (&str, &str) = (r"\S", r"\S");

/// An acceptable `CreateJobTemplate` body with `jobTemplateData.releaseLabel` replaced, so
/// the row differs from an accepted request in exactly the member it is about.
fn template_body(token: &str, release_label: &str) -> Value {
    json!({
        "name": "pattern.template",
        "clientToken": token,
        "jobTemplateData": {
            "executionRoleArn": "arn:aws:iam::000000000000:role/EMRJobRole",
            "releaseLabel": release_label,
            "jobDriver": {"sparkSubmitJobDriver": {"entryPoint": "s3://bucket/a.py"}},
        },
    })
}

/// The rows, built against one virtual cluster so the addressed operations have a host.
fn rows(cluster: &str) -> Vec<Row> {
    let mut submission = runnable_body("tok-pattern-name", spark_submit_driver());
    submission["name"] = json!("sim2real probe run");
    let mut endpoint = endpoint_body("pattern-ep", "tok-pattern-ep", "JUPYTER_ENTERPRISE_GATEWAY");
    endpoint["releaseLabel"] = json!("emr 6.10.0-latest");
    let mut unsigned_token = runnable_body("   ", spark_submit_driver());
    unsigned_token["name"] = json!("pattern.token");
    let mut bad_role = runnable_body("tok-pattern-role", spark_submit_driver());
    bad_role["executionRoleArn"] = json!("arn:aws:iam::000000000000:user/not-a-role");

    vec![
        Row {
            case: "StartJobRun's name, a value carrying a space",
            method: "POST",
            path: format!("/virtualclusters/{cluster}/jobruns"),
            body: Some(submission),
            member: "name",
            value: "sim2real probe run",
            declared: RESOURCE_NAME.0,
            quoted: RESOURCE_NAME.1,
        },
        Row {
            case: "CreateVirtualCluster's name, the same expression at another operation",
            method: "POST",
            path: "/virtualclusters".to_string(),
            body: Some(json!({
                "name": "probe cluster",
                "clientToken": "tok-pattern-cluster",
                "containerProvider": {"id": "eks-pattern", "type": "EKS"},
            })),
            member: "name",
            value: "probe cluster",
            declared: RESOURCE_NAME.0,
            quoted: RESOURCE_NAME.1,
        },
        Row {
            case: "CreateManagedEndpoint's releaseLabel",
            method: "POST",
            path: format!("/virtualclusters/{cluster}/endpoints"),
            body: Some(endpoint),
            member: "releaseLabel",
            value: "emr 6.10.0-latest",
            declared: RELEASE_LABEL.0,
            quoted: RELEASE_LABEL.1,
        },
        Row {
            case: "CreateJobTemplate's nested jobTemplateData.releaseLabel, a grouped alternation",
            method: "POST",
            path: "/jobtemplates".to_string(),
            body: Some(template_body("tok-pattern-template", "emr 6.15.0-latest")),
            member: "jobTemplateData.releaseLabel",
            value: "emr 6.15.0-latest",
            declared: PARAMETRIC_RELEASE_LABEL.0,
            quoted: PARAMETRIC_RELEASE_LABEL.1,
        },
        Row {
            case: "StartJobRun's executionRoleArn, an ARN-valued shape published as declared",
            method: "POST",
            path: format!("/virtualclusters/{cluster}/jobruns"),
            body: Some(bad_role),
            member: "executionRoleArn",
            value: "arn:aws:iam::000000000000:user/not-a-role",
            declared: IAM_ROLE_ARN.0,
            quoted: IAM_ROLE_ARN.1,
        },
        Row {
            case: "DescribeJobRun's virtualClusterId, a URI label rather than a body member",
            method: "GET",
            path: "/virtualclusters/NOT-AN-ID/jobruns/abc".to_string(),
            body: None,
            member: "virtualClusterId",
            value: "NOT-AN-ID",
            declared: RESOURCE_ID.0,
            quoted: RESOURCE_ID.1,
        },
        Row {
            case: "StartJobRun's clientToken, an expression the model anchors at neither end",
            method: "POST",
            path: format!("/virtualclusters/{cluster}/jobruns"),
            body: Some(unsigned_token),
            member: "clientToken",
            value: "   ",
            declared: CLIENT_TOKEN.0,
            quoted: CLIENT_TOKEN.1,
        },
    ]
}

/// RULE: the pattern clause quotes the expression the member's shape is published with, and
/// the refusal is the same 400 `ValidationException` the model's own expression earns.
#[tokio::test]
async fn a_pattern_clause_quotes_the_published_expression() {
    let emr = Emr::new();
    let cluster = emr.cluster("pattern-host", "tok-pattern-host").await;

    for row in rows(&cluster) {
        let case = row.case;
        let answer = emr.send(row.method, &row.path, row.body).await;
        answer.refused(case, 400, VALIDATION_EXCEPTION);
        let message = text(&answer.body, "/message", case);
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {}",
            row.value, row.member, row.quoted
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause {expected:?}, got {message:?}"
        );
        // The other half of the rule: a shape published WITHOUT its pair never has the
        // anchored text quoted, so a client re-validating with what it read does not carry
        // anchors the service does not publish.
        assert!(
            !message.contains(row.declared) || row.declared == row.quoted,
            "case {case:?}: expected the published expression, got {message:?}"
        );
    }
}
