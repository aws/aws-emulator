// SPDX-License-Identifier: CC0-1.0

//! How a constraint refusal of this service RENDERS its clauses: what stands where the value
//! would, and in which order two clauses about one member are stated.
//!
//! Two rules, both about the refusal CLASS rather than about any one request:
//!
//! * a clause names the MEMBER and the requirement and NO value — neither one the request
//!   sent nor a token standing in for one an absent member never carried — so every clause
//!   opens `Value at '<member path>' failed to satisfy constraint: `, whichever constraint
//!   class failed and whether or not the member carried a value at all;
//! * when one value breaks a `@length` bound and the `@pattern` beside it, both clauses are
//!   stated in one counted envelope joined by `; `, with the BOUND on the value's length ahead
//!   of the expression it had to match — whichever of the member's two bounds that was, and
//!   whatever member carries it, since this front door states every member the same way.
//!
//! The rows differ along what the rules generalise over: which operation carried the member,
//! how deep in the request it sat, which constraint class failed, how many clauses one message
//! carries, and — for the order — which of the two length bounds the value broke and which
//! member and shape carried it. The last test is the other side of both rules: a value inside
//! every constraint earns no clause at all.
//!
//! The harness (the engine, the router, the awsJson1_1 call) is
//! [`crate::private_ca_lifecycle::Emulator`].

use serde_json::{json, Value};

use crate::private_ca_lifecycle::{root_ca_request, Emulator, ACCOUNT, REGION};
use crate::resource_policy::error_message;

/// The error code every constraint refusal of this service carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// One clause: the member that failed and the requirement it failed, with no value stated.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The message over `clauses`: how many values failed, then the clauses in order.
fn envelope(clauses: &[String]) -> String {
    let errors = if clauses.len() == 1 { "error" } else { "errors" };
    format!(
        "{} validation {errors} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// A well-formed CA ARN of this emulator's account and region, so a row about another member
/// carries no clause about the ARN.
fn ca_arn() -> String {
    format!(
        "arn:aws:acm-pca:{REGION}:{ACCOUNT}:certificate-authority/\
         d0904488-127f-411c-a2d0-b289cadd9abc"
    )
}

/// The requirement a member the request carried no value for failed, as the framework words
/// it for a `@required` member.
const MUST_NOT_BE_NULL: &str = "Member must not be null";

/// A member the request omits is reported with NO value token, whichever operation and
/// whichever member — and so is a member whose value WAS sent, in the same message.
#[tokio::test]
async fn a_clause_states_no_value_for_a_member_the_request_omitted() {
    let emulator = Emulator::new();

    // (case, operation, request, the whole message). Each request omits one or more
    // `@required` members; the ARN-bearing rows carry a well-formed ARN so the only clauses
    // are the ones the row is about.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "the resource an association names, omitted",
            "CreateCertificateAuthorityAssociation",
            json!({"CertificateAuthorityArn": ca_arn()}),
            envelope(&[clause("associatedResourceArn", MUST_NOT_BE_NULL)]),
        ),
        (
            "the CA an association names, omitted",
            "CreateCertificateAuthorityAssociation",
            json!({
                "AssociatedResourceArn":
                    format!("arn:aws:acm:{REGION}:{ACCOUNT}:certificate/\
                             d0904488-127f-411c-a2d0-b289cadd9abc"),
            }),
            envelope(&[clause("certificateAuthorityArn", MUST_NOT_BE_NULL)]),
        ),
        (
            "the CA a tag listing names, omitted",
            "ListTags",
            json!({"MaxResults": 10}),
            envelope(&[clause("certificateAuthorityArn", MUST_NOT_BE_NULL)]),
        ),
        (
            "the audit report an audit-report read names, omitted",
            "DescribeCertificateAuthorityAuditReport",
            json!({"CertificateAuthorityArn": ca_arn()}),
            envelope(&[clause("auditReportId", MUST_NOT_BE_NULL)]),
        ),
        (
            "the certificate a certificate read names, omitted",
            "GetCertificate",
            json!({"CertificateAuthorityArn": ca_arn()}),
            envelope(&[clause("certificateArn", MUST_NOT_BE_NULL)]),
        ),
        (
            "the tag list a tagging call names, omitted",
            "TagCertificateAuthority",
            json!({"CertificateAuthorityArn": ca_arn()}),
            envelope(&[clause("tags", MUST_NOT_BE_NULL)]),
        ),
    ];

    for (case, operation, body, expected) in &rows {
        let answer = emulator
            .refused(case, operation, body, VALIDATION_EXCEPTION)
            .await;
        let message = error_message(&answer, case);
        assert_eq!(
            message, *expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains("Value null"),
            "case {case:?}: no clause names a value, got {message:?}"
        );
    }
}

/// An audit report id of `length` characters that satisfies no part of the published
/// expression, so the value breaks a length bound and the expression together.
///
/// The characters are drawn from the set the expression admits (`[a-z0-9]`) and carry none of
/// its separators, so the clause the row is about is the LENGTH bound and the expression —
/// nothing else.
fn audit_report_id(length: usize) -> String {
    "a".repeat(length)
}

/// A `CreatePermission` request carrying `members` beside the grant's own, so one row can
/// place a bad value at a member of an operation that takes three of them.
fn permission_request(members: &[(&str, Value)]) -> Value {
    let mut body = json!({
        "CertificateAuthorityArn": ca_arn(),
        "Principal": "acm.amazonaws.com",
        "Actions": ["IssueCertificate"],
    });
    for (member, value) in members {
        body[*member] = value.clone();
    }
    body
}

/// Two clauses about one member, every member stated in the one order this front door states
/// them in: the bound on the value's length ahead of the expression.
#[tokio::test]
async fn two_clauses_about_one_member_state_the_length_bound_first() {
    let emulator = Emulator::new();

    // The expressions the model declares for the members below, quoted as this front door
    // quotes them: unanchored
    // (`smithy_query(query="shape",shape="com.amazonaws.acmpca#AuditReportId,\
    // com.amazonaws.acmpca#CountryCodeString,com.amazonaws.acmpca#Arn,\
    // com.amazonaws.acmpca#AccountId,com.amazonaws.acmpca#Principal")`).
    let audit_report_pattern =
        r"[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}";
    let country_pattern = r"[A-Za-z]{2}";
    let arn_pattern = r"arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]*:[\w+=,.@-]+(/[\w+=,.@-]+)*";
    let account_pattern = r"[0-9]+";
    let principal_pattern = r"[^*]+";

    // (case, operation, request, the whole message).
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "an audit report id one past its ceiling: the bound, then the expression",
            "DescribeCertificateAuthorityAuditReport",
            json!({"CertificateAuthorityArn": ca_arn(), "AuditReportId": audit_report_id(37)}),
            envelope(&[
                clause(
                    "auditReportId",
                    "Member must have length less than or equal to 36",
                ),
                clause(
                    "auditReportId",
                    &format!("Member must satisfy regular expression pattern: {audit_report_pattern}"),
                ),
            ]),
        ),
        (
            "an audit report id far past its ceiling: the bound leads whatever the \
             overshoot",
            "DescribeCertificateAuthorityAuditReport",
            json!({"CertificateAuthorityArn": ca_arn(), "AuditReportId": audit_report_id(72)}),
            envelope(&[
                clause(
                    "auditReportId",
                    "Member must have length less than or equal to 36",
                ),
                clause(
                    "auditReportId",
                    &format!("Member must satisfy regular expression pattern: {audit_report_pattern}"),
                ),
            ]),
        ),
        (
            "an audit report id under its floor: the bound leads there too",
            "DescribeCertificateAuthorityAuditReport",
            json!({"CertificateAuthorityArn": ca_arn(), "AuditReportId": audit_report_id(35)}),
            envelope(&[
                clause(
                    "auditReportId",
                    "Member must have length greater than or equal to 36",
                ),
                clause(
                    "auditReportId",
                    &format!("Member must satisfy regular expression pattern: {audit_report_pattern}"),
                ),
            ]),
        ),
        (
            "a grant's source account under its floor: the bound, then the expression",
            "CreatePermission",
            permission_request(&[("SourceAccount", json!("abc"))]),
            envelope(&[
                clause(
                    "sourceAccount",
                    "Member must have length greater than or equal to 12",
                ),
                clause(
                    "sourceAccount",
                    &format!("Member must satisfy regular expression pattern: {account_pattern}"),
                ),
            ]),
        ),
        (
            "a grant's principal past its ceiling: the bound, then the expression",
            "CreatePermission",
            permission_request(&[("Principal", json!("*".repeat(129)))]),
            envelope(&[
                clause(
                    "principal",
                    "Member must have length less than or equal to 128",
                ),
                clause(
                    "principal",
                    &format!("Member must satisfy regular expression pattern: {principal_pattern}"),
                ),
            ]),
        ),
        (
            "an audit report id of the right length and the wrong characters: one clause",
            "DescribeCertificateAuthorityAuditReport",
            json!({
                "CertificateAuthorityArn": ca_arn(),
                "AuditReportId": "D0904488-127F-411C-A2D0-B289CADD9ABC",
            }),
            envelope(&[clause(
                "auditReportId",
                &format!("Member must satisfy regular expression pattern: {audit_report_pattern}"),
            )]),
        ),
        (
            "a subject country past its ceiling: the bound, then the expression",
            "CreateCertificateAuthority",
            {
                let mut body = root_ca_request("clause-order-country");
                body["CertificateAuthorityConfiguration"]["Subject"]["Country"] = json!("USA");
                body
            },
            envelope(&[
                clause(
                    "certificateAuthorityConfiguration.subject.country",
                    "Member must have length less than or equal to 2",
                ),
                clause(
                    "certificateAuthorityConfiguration.subject.country",
                    &format!("Member must satisfy regular expression pattern: {country_pattern}"),
                ),
            ]),
        ),
        (
            "a CA ARN under its floor: the bound leads there too",
            "DescribeCertificateAuthority",
            json!({"CertificateAuthorityArn": "arn:"}),
            envelope(&[
                clause(
                    "certificateAuthorityArn",
                    "Member must have length greater than or equal to 5",
                ),
                clause(
                    "certificateAuthorityArn",
                    &format!("Member must satisfy regular expression pattern: {arn_pattern}"),
                ),
            ]),
        ),
        (
            "two members each outside a bound and its expression: each stated bound-first, \
             the members where the walk found them",
            "DescribeCertificateAuthorityAuditReport",
            json!({"CertificateAuthorityArn": "arn:", "AuditReportId": audit_report_id(37)}),
            envelope(&[
                clause(
                    "certificateAuthorityArn",
                    "Member must have length greater than or equal to 5",
                ),
                clause(
                    "certificateAuthorityArn",
                    &format!("Member must satisfy regular expression pattern: {arn_pattern}"),
                ),
                clause(
                    "auditReportId",
                    "Member must have length less than or equal to 36",
                ),
                clause(
                    "auditReportId",
                    &format!("Member must satisfy regular expression pattern: {audit_report_pattern}"),
                ),
            ]),
        ),
    ];

    for (case, operation, body, expected) in &rows {
        let answer = emulator
            .refused(case, operation, body, VALIDATION_EXCEPTION)
            .await;
        let message = error_message(&answer, case);
        assert_eq!(
            message, *expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// The other side of both rules: a value inside every constraint its member declares earns no
/// clause at all, so the request is judged on what it names rather than on how it is written.
#[tokio::test]
async fn a_value_inside_every_constraint_earns_no_clause() {
    let emulator = Emulator::new();
    let case = "a well-formed audit report id of an absent CA";

    // 36 characters in the published form, which the expression admits and both length bounds
    // allow: the stage has nothing to report, so the CA lookup answers instead.
    let answer = emulator
        .refused(
            case,
            "DescribeCertificateAuthorityAuditReport",
            &json!({
                "CertificateAuthorityArn": ca_arn(),
                "AuditReportId": "d0904488-127f-411c-a2d0-b289cadd9abc",
            }),
            "ResourceNotFoundException",
        )
        .await;
    let message = error_message(&answer, case);
    assert!(
        !message.contains("failed to satisfy constraint"),
        "case {case:?}: expected no constraint clause, got {message:?}"
    );
}
