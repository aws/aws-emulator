// SPDX-License-Identifier: CC0-1.0

//! How this service STATES a request its modelled constraints refused.
//!
//! The framework hands a service that refusal STRUCTURALLY — one
//! [`Violation`] per constraint the request broke — and lets the service choose the words,
//! because no model records them (`Service::override_refusal`). This module is the ONE
//! renderer behind every operation of this service, so no two operations can word the same
//! refusal differently.
//!
//! What this service's refusals state, and what the framework's default rendering states
//! instead:
//!
//! * the counted preamble is FIXED TEXT with the parenthesised plural written out
//!   ([`PREAMBLE`]) — only the leading count varies — where the framework inflects the noun
//!   itself (`error` for one clause, `errors` for several);
//! * several clauses are joined by [`CLAUSE_JOINER`], a bare comma, where the framework
//!   joins with `"; "`;
//! * a clause names only the member and the requirement: the value the caller submitted is
//!   NOT quoted back ([`SUBMITTED_SUBJECT`]), and the `null` half stays only for a member the
//!   request did not carry at all ([`ABSENT_SUBJECT`]), because absence IS what that clause
//!   states — where the framework interpolates the rejected value into every clause;
//! * a `@pattern` requirement quotes the expression WITHOUT the anchors a whole-value
//!   pattern is written with (`service_common::validation::unanchored`): the `^` and `$` are
//!   how Smithy turns a find into a whole-string match, not part of the expression a value
//!   has to satisfy, so a client that lifts the expression out of the message and
//!   re-validates locally gets the one the service advertises. The CHECK still runs the
//!   model's pattern as written; only this rendering drops the pair.
//!
//! Everything else is the framework's and is reached rather than respelled: the member
//! paths, the clause marker and every requirement sentence
//! (`service_common::validation_message::requirement`), so a constraint class the framework
//! learns to check is stated here without this module being touched.
//!
//! The same two renderings serve a `@pattern` the boundary validator cannot check itself —
//! one written with look-around, which the validator's regex engine does not compile — so a
//! handler enforcing such a pattern states its refusal in the same words
//! ([`pattern_clause`] over [`stated_message`]) rather than in a sentence of its own.

use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::service_common::validation::unanchored;
use ::service_common::validation_message::requirement as stated_requirement;
use ::smithy_server_runtime::{Refusal, Refused};

/// The error code this service answers a constraint refusal with, and the one the
/// framework's own default picks on this protocol — named here so a chosen message always
/// travels with its matching code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The counted preamble a refusal opens with, after the number of clauses that follow.
///
/// FIXED text: the parenthesised plural is written out whatever the count, so the only
/// variable part of the preamble is the leading number.
const PREAMBLE: &str = " validation error(s) detected: ";

/// What this service joins several clauses with: a bare comma, no space.
const CLAUSE_JOINER: &str = ",";

/// The fixed text between a clause's member half and the requirement it failed.
const CONSTRAINT_MARKER: &str = " failed to satisfy constraint: ";

/// The subject half of a clause about a member the request CARRIED: the member is named and
/// the value it held is not quoted back.
const SUBMITTED_SUBJECT: &str = "Value at";

/// The subject half of a clause about a member the request did NOT carry: absence is the
/// fact the clause states, so the `null` stays.
const ABSENT_SUBJECT: &str = "Value null at";

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording.
///
/// This is the whole `Service::override_refusal` body: a constraint refusal — a `@required`
/// member absent, or a value outside a declared `@length`, `@range`, `@pattern` or
/// enumerated set — becomes the counted envelope over one clause per violation, in the order
/// the validating walk found them. `None` for anything that is not a constraint refusal (an
/// unauthenticated caller keeps the framework's 403 code and wording) and for a refusal with
/// nothing to state.
#[must_use]
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if violations.is_empty() {
        return None;
    }
    let clauses: Vec<String> = violations.iter().map(clause).collect();
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: stated_message(&clauses),
    })
}

/// The whole message this service states over `clauses`: how many there are, the fixed
/// preamble, then the clauses joined by [`CLAUSE_JOINER`].
#[must_use]
pub fn stated_message(clauses: &[String]) -> String {
    format!(
        "{count}{PREAMBLE}{joined}",
        count = clauses.len(),
        joined = clauses.join(CLAUSE_JOINER)
    )
}

/// The clause this service states for a value of `member` that did not satisfy the
/// `@pattern` the model declares on it.
///
/// `pattern` is the MODEL's text; the rendering drops the anchors it wraps a whole-value
/// expression in. `pub` because the constraints written with look-around are checked by the
/// handler rather than by the boundary validator, and the two must not word one refusal two
/// ways.
#[must_use]
pub fn pattern_clause(member: &str, pattern: &str) -> String {
    format!(
        "{SUBMITTED_SUBJECT} '{member}'{CONSTRAINT_MARKER}{}",
        pattern_requirement(pattern)
    )
}

/// One violation as this service states it.
fn clause(violation: &Violation) -> String {
    let requirement = match &violation.kind {
        ViolationKind::Pattern(pattern) => pattern_requirement(pattern),
        kind => stated_requirement(kind.clone()),
    };
    // A member that was CARRIED states no value — including one the walk withheld, which
    // was still sent; only a member the request left out keeps the `null` half.
    let subject = if violation.value.is_some() || violation.sensitive {
        SUBMITTED_SUBJECT
    } else {
        ABSENT_SUBJECT
    };
    format!(
        "{subject} '{path}'{CONSTRAINT_MARKER}{requirement}",
        path = violation.path
    )
}

/// The requirement half of a `@pattern` clause: the framework's own sentence, over the
/// expression requoted without its whole-value anchors.
fn pattern_requirement(pattern: &str) -> String {
    stated_requirement(ViolationKind::Pattern(unanchored(pattern)))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::Arc;

    use ::serde_json::{json, Value};
    use ::smithy_server_runtime::MultiServiceRouter;

    /// The `ResourceIdOrArn` `@pattern`, as the model declares it — the target of every
    /// resource identifier these cases send
    /// (`smithy_query(query="shape", shape="ResourceIdOrArn",
    /// model_path="services/service-com-amazonaws-odb-odb/smithy-model/com-amazonaws-odb-odb.json")`).
    const RESOURCE_ID_OR_ARN_PATTERN: &str = "^(arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]+/[a-zA-Z0-9_~.-]{6,64}|[a-zA-Z0-9_~.-]{6,64})$";

    /// The same expression as the refusal has to QUOTE it: the leading `^` and trailing `$`
    /// gone, everything between them byte for byte. Written out rather than derived, so a
    /// case fails if the renderer changes its mind about either end.
    const RESOURCE_ID_OR_ARN_QUOTED: &str = "(arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]+/[a-zA-Z0-9_~.-]{6,64}|[a-zA-Z0-9_~.-]{6,64})";

    /// The `RoleArn` `@pattern` as the model declares it, and as a refusal quotes it
    /// (`smithy_query(query="shape", shape="RoleArn")`).
    const ROLE_ARN_QUOTED: &str =
        "arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{12}:role/.+";

    /// The `ResourceId` `@pattern` as a refusal quotes it
    /// (`smithy_query(query="shape", shape="ResourceId")`: `^[a-zA-Z0-9_~.-]+$`, length
    /// 6..64).
    const RESOURCE_ID_QUOTED: &str = "[a-zA-Z0-9_~.-]+";

    /// One violation of `kind` at `path`, holding `value` — a framework refusal as the
    /// validating walk reports one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a clause states the member and the requirement it failed, and quotes the value
    /// the caller sent only where there was none to send — so every constraint class but an
    /// absent member is stated value-free, and a `@pattern` quotes the modelled expression
    /// with the anchors that make it a whole-value match removed.
    #[test]
    fn a_clause_states_the_requirement_and_withholds_the_submitted_value() {
        // (case, the violation the walk reports, the clause this service states)
        let rows: Vec<(&str, Violation, String)> = vec![
            (
                "a pattern the value missed",
                violation(
                    "autonomousDatabaseId",
                    ViolationKind::Pattern(RESOURCE_ID_OR_ARN_PATTERN.to_string()),
                    Some("adb:db:01"),
                ),
                format!(
                    "Value at 'autonomousDatabaseId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                ),
            ),
            (
                "a length floor",
                violation("odbNetworkId", ViolationKind::MinLength(6), Some("abcde")),
                "Value at 'odbNetworkId' failed to satisfy constraint: Member must have length \
                 greater than or equal to 6"
                    .to_string(),
            ),
            (
                "a length ceiling",
                violation("dbServerId", ViolationKind::MaxLength(64), Some("ssssss")),
                "Value at 'dbServerId' failed to satisfy constraint: Member must have length less \
                 than or equal to 64"
                    .to_string(),
            ),
            (
                "a range floor",
                violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                ),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 greater than or equal to 1"
                    .to_string(),
            ),
            (
                "a range ceiling",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("1000".to_string()),
                    Some("1001"),
                ),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value less \
                 than or equal to 1000"
                    .to_string(),
            ),
            (
                "a value outside an enumerated set",
                violation(
                    "status",
                    ViolationKind::EnumValue(vec!["ACTIVE".to_string(), "FAILED".to_string()]),
                    Some("AVAILABLE"),
                ),
                "Value at 'status' failed to satisfy constraint: Member must satisfy enum value \
                 set: [ACTIVE, FAILED]"
                    .to_string(),
            ),
            (
                "a repeated element",
                violation("dbServers", ViolationKind::UniqueItems, Some("2 items")),
                "Value at 'dbServers' failed to satisfy constraint: Member must have unique values"
                    .to_string(),
            ),
            (
                "a member the request did not carry",
                violation("dbNodeId", ViolationKind::MissingRequiredMember, None),
                "Value null at 'dbNodeId' failed to satisfy constraint: Member must not be null"
                    .to_string(),
            ),
        ];

        for (case, reported, expected) in rows {
            let stated = constraint_refusal(&Refusal::Invalid(vec![reported]))
                .expect("a constraint refusal is stated");
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: expected the modelled client-input error code, got {:?}",
                stated.code
            );
            assert_eq!(
                stated.message,
                format!("1 validation error(s) detected: {expected}"),
                "case {case:?}: expected the counted envelope over the value-free clause, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a member modelled `@sensitive` is one the refusal never discloses, and it is
    /// stated as a member the request CARRIED — the `null` half belongs to absence alone.
    #[test]
    fn a_withheld_value_is_still_a_value_the_request_carried() {
        let withheld = Violation {
            path: "kmsPolicyDocument".to_string(),
            kind: ViolationKind::MinLength(3),
            value: None,
            sensitive: true,
        };
        let stated =
            constraint_refusal(&Refusal::Invalid(vec![withheld])).expect("a refusal is stated");
        assert_eq!(
            stated.message,
            "1 validation error(s) detected: Value at 'kmsPolicyDocument' failed to satisfy \
             constraint: Member must have length greater than or equal to 3",
            "expected a withheld value to be stated as one the request carried, got {:?}",
            stated.message
        );
    }

    /// RULE: the anchors are dropped POSITIONALLY and only as a PAIR — an expression
    /// anchored at one end only, or whose trailing `$` is escaped into a literal dollar, is
    /// a different expression and is quoted as the model wrote it.
    #[test]
    fn only_a_pair_of_whole_value_anchors_is_dropped() {
        // (case, the model's pattern, the expression the clause quotes)
        let rows: [(&str, &str, &str); 6] = [
            ("both ends anchored", "^[a-z]+$", "[a-z]+"),
            ("no anchor at all", "[a-z]+", "[a-z]+"),
            ("anchored at the open only", "^[a-z]+", "^[a-z]+"),
            ("anchored at the close only", "[a-z]+$", "[a-z]+$"),
            (
                "a trailing literal dollar",
                r"^[a-z]+\$",
                r"^[a-z]+\$",
            ),
            (
                "an escaped backslash before the anchor",
                r"^[a-z]+\\$",
                r"[a-z]+\\",
            ),
        ];

        for (case, declared, quoted) in rows {
            let stated = constraint_refusal(&Refusal::Invalid(vec![violation(
                "displayName",
                ViolationKind::Pattern(declared.to_string()),
                Some("a value"),
            )]))
            .expect("a constraint refusal is stated");
            assert_eq!(
                stated.message,
                format!(
                    "1 validation error(s) detected: Value at 'displayName' failed to satisfy \
                     constraint: Member must satisfy regular expression pattern: {quoted}"
                ),
                "case {case:?}: expected the clause to quote {quoted:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a request breaking several constraints is stated as one clause per violation,
    /// counted in the preamble and joined by a bare comma, in the order the walk found them.
    #[test]
    fn several_clauses_are_counted_and_joined_with_a_comma() {
        let refusal = Refusal::Invalid(vec![
            violation("iamRoleArn", ViolationKind::MinLength(20), Some("arn:aws")),
            violation(
                "iamRoleArn",
                ViolationKind::Pattern(
                    "^arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):iam::[0-9]{12}:role/.+$"
                        .to_string(),
                ),
                Some("arn:aws"),
            ),
        ]);
        let stated = constraint_refusal(&refusal).expect("a constraint refusal is stated");
        assert_eq!(
            stated.message,
            format!(
                "2 validation error(s) detected: Value at 'iamRoleArn' failed to satisfy \
                 constraint: Member must have length greater than or equal to 20,Value at \
                 'iamRoleArn' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern: {ROLE_ARN_QUOTED}"
            ),
            "expected two clauses joined by a bare comma, got {:?}",
            stated.message
        );
    }

    /// Nothing to state: an authentication refusal keeps the framework's own code and
    /// wording, and so does a refusal holding no violation at all.
    #[test]
    fn a_refusal_this_renderer_does_not_own_is_left_alone() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "expected an authentication refusal to keep the framework's wording"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "expected a refusal with no violation to keep the framework's wording"
        );
    }

    /// One emulator, one shared store — what the production router builds.
    fn emulator() -> MultiServiceRouter {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not the subject of these cases; the routing key still comes from
        // the `Authorization` header below.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(engine));
        router
    }

    /// Call one operation over the wire and return `(status, parsed body)`.
    async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("https://odb.us-west-2.amazonaws.com/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("Odb.{operation}"))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-west-2/odb/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0123456789abcdef",
            )
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            ::serde_json::from_slice(bytes).unwrap_or_else(|e| {
                panic!(
                    "{operation}: response body is not JSON ({e}): {}",
                    String::from_utf8_lossy(bytes)
                )
            })
        };
        (status, parsed)
    }

    /// RULE, end to end: a request outside a modelled constraint is refused HTTP 400
    /// `ValidationException` whose message is this service's counted envelope over one
    /// value-free clause per violation — on every operation, for every constraint class.
    #[tokio::test]
    async fn the_wire_refusal_states_this_service_s_envelope() {
        let long_id = "s".repeat(65);
        // (case, operation, request, the clauses the refusal states)
        let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
            (
                "an identifier a colon keeps out of ResourceIdOrArn",
                "GetAutonomousDatabase",
                json!({"autonomousDatabaseId": "adb:db:01"}),
                vec![format!(
                    "Value at 'autonomousDatabaseId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier a space keeps out of ResourceIdOrArn",
                "GetExadbVmCluster",
                json!({"exadbVmClusterId": "exadb vm"}),
                vec![format!(
                    "Value at 'exadbVmClusterId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier a slash keeps out of the bare-id branch",
                "GetExascaleDbStorageVault",
                json!({"exascaleDbStorageVaultId": "vault/01"}),
                vec![format!(
                    "Value at 'exascaleDbStorageVaultId' failed to satisfy constraint: Member \
                     must satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier a dollar keeps out of ResourceIdOrArn",
                "GetOdbPeeringConnection",
                json!({"odbPeeringConnectionId": "peer$conn"}),
                vec![format!(
                    "Value at 'odbPeeringConnectionId' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "a delete whose identifier fails the pattern",
                "DeleteCloudExadataInfrastructure",
                json!({"cloudExadataInfrastructureId": "exa infra"}),
                vec![format!(
                    "Value at 'cloudExadataInfrastructureId' failed to satisfy constraint: Member \
                     must satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "a sub-resource read whose parent identifier fails the pattern",
                "GetCloudExadataInfrastructureUnallocatedResources",
                json!({"cloudExadataInfrastructureId": "exa:infra:1"}),
                vec![format!(
                    "Value at 'cloudExadataInfrastructureId' failed to satisfy constraint: Member \
                     must satisfy regular expression pattern: {RESOURCE_ID_OR_ARN_QUOTED}"
                )],
            ),
            (
                "an identifier under the length floor, which its pattern also refuses",
                "GetExascaleDbStorageVault",
                json!({"exascaleDbStorageVaultId": "abcde"}),
                vec![
                    "Value at 'exascaleDbStorageVaultId' failed to satisfy constraint: Member \
                     must have length greater than or equal to 6"
                        .to_string(),
                    format!(
                        "Value at 'exascaleDbStorageVaultId' failed to satisfy constraint: \
                         Member must satisfy regular expression pattern: \
                         {RESOURCE_ID_OR_ARN_QUOTED}"
                    ),
                ],
            ),
            (
                "an identifier over the length ceiling",
                "GetDbServer",
                json!({"cloudExadataInfrastructureId": "exainfra001", "dbServerId": long_id}),
                vec![
                    "Value at 'dbServerId' failed to satisfy constraint: Member must have length \
                     less than or equal to 64"
                        .to_string(),
                ],
            ),
            (
                "a page size over the range ceiling",
                "ListAutonomousDatabaseVersions",
                json!({"maxResults": 1001}),
                vec![
                    "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                     less than or equal to 1000"
                        .to_string(),
                ],
            ),
            (
                "a page size under the range floor",
                "ListAutonomousDatabaseVersions",
                json!({"maxResults": 0}),
                vec![
                    "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                     greater than or equal to 1"
                        .to_string(),
                ],
            ),
            (
                "a required member the request left out",
                "StopDbNode",
                json!({}),
                vec![
                    "Value null at 'dbNodeId' failed to satisfy constraint: Member must not be \
                     null"
                        .to_string(),
                ],
            ),
            (
                "a role ARN under its length floor, which its pattern also refuses",
                "AssociateIamRoleToResource",
                json!({
                    "iamRoleArn": "arn:aws:iam::1:role",
                    "awsIntegration": "KmsTde",
                    "resourceArn": "arn:aws:odb:us-west-2:000000000000:cloud-vm-cluster/vmc-001",
                }),
                vec![
                    "Value at 'iamRoleArn' failed to satisfy constraint: Member must have length \
                     greater than or equal to 20"
                        .to_string(),
                    format!(
                        "Value at 'iamRoleArn' failed to satisfy constraint: Member must satisfy \
                         regular expression pattern: {ROLE_ARN_QUOTED}"
                    ),
                ],
            ),
            (
                "a node identifier the ResourceId pattern refuses",
                "StopDbNode",
                json!({"dbNodeId": "db node 1"}),
                vec![format!(
                    "Value at 'dbNodeId' failed to satisfy constraint: Member must satisfy \
                     regular expression pattern: {RESOURCE_ID_QUOTED}"
                )],
            ),
        ];

        for (case, operation, request, clauses) in rows {
            let router = emulator();
            let (status, body) = call(&router, operation, &request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected {operation} to be refused HTTP 400, got {status} and \
                 {body}"
            );
            let code = body.get("__type").and_then(Value::as_str).unwrap_or_default();
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected the modelled ValidationException, got {body}"
            );
            assert_eq!(
                body.get("message").and_then(Value::as_str).unwrap_or_default(),
                stated_message(&clauses),
                "case {case:?}: expected this service's envelope over {} clause(s), got {body}",
                clauses.len()
            );
        }
    }
}
