// SPDX-License-Identifier: CC0-1.0

//! What this API does with the S3 BUCKET a request names.
//!
//! RULE: every member of this model that names an S3 bucket declares the bucket-name
//! expression, and a value outside it is a refusal of the REQUEST: the 400
//! `ValidationException` this API states an invalid input parameter in, with reason
//! `FIELD_VALIDATION_FAILED`, one `fieldList` entry naming the `bucket` parameter and
//! restating its constraint, and the sentence that states that entry's clause — answered
//! before any resource the request addresses is looked up, so a request that is BOTH
//! malformed and addressed at a resource the store does not hold is a 400 and not a 404.
//!
//! The rows differ along what the rule generalises over: the operation and the member path
//! the bucket sits at (a union member of a result configuration, a structure member of
//! another, a membership's stored default, and the artifact location of an analysis
//! template), and the way a value leaves the expression (an IPv4-shaped name, an upper-case
//! letter, an underscore, a hyphen at a label's edge, an empty label). Every request goes
//! over the wire through the same `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{account_id, error_code, error_message, Emulator};

/// The expression every bucket member of this model declares, as
/// `smithy_query(query="shape", shape="ProtectedQueryS3OutputConfiguration")` and
/// `…="S3Location"` report it.
const BUCKET_PATTERN: &str = r"(?!^(\d+\.)+\d+$)(^(([a-z0-9]|[a-z0-9][a-z0-9\-]*[a-z0-9])\.)*([a-z0-9]|[a-z0-9][a-z0-9\-]*[a-z0-9])$)";

/// A membership identifier in the form `MembershipIdentifier` declares, which no create here
/// mints: every request below addresses a resource the store does not hold, so a request the
/// expression admits is answered by the resource refusal and one it does not by the
/// input refusal.
const ABSENT_MEMBERSHIP: &str = "ffffffff-0000-4000-8000-5c4ada79a080";

/// A collaboration identifier in the form `CollaborationIdentifier` declares, likewise never
/// minted here.
const ABSENT_COLLABORATION: &str = "ffffffff-0000-4000-8000-5c4ada79a081";

/// A bucket name the expression admits: lowercase labels with a hyphen inside one.
const ADMITTED_BUCKET: &str = "clean-rooms-results";

/// Bucket names outside the expression, one per way of leaving it.
const REFUSED_BUCKETS: [(&str, &str); 5] = [
    ("an IPv4-shaped name", "192.0.2.44"),
    ("an upper-case letter", "Clean-Rooms-Results"),
    ("an underscore", "clean_rooms_results"),
    ("a hyphen at a label's edge", "-clean-rooms"),
    ("an empty label", "logs..results"),
];

/// The clause this API states a value outside a `@pattern` with: the value, the member it
/// sat at, and the expression the WHOLE value must satisfy — the declared text with each end
/// the model leaves open spelled as the run it admits.
fn pattern_clause(value: &str, member: &str) -> String {
    format!(
        "Value '{value}' at '{member}' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: .*{BUCKET_PATTERN}.*"
    )
}

/// The sentence this API states ONE invalid request parameter in.
fn invalid_parameter_sentence(clause: &str) -> String {
    format!("The following request parameter is invalid: {clause}.")
}

/// One request shape under test: the call, the member path its bucket sits at, and the
/// answer the request earns once the expression admits its bucket.
struct BucketCase {
    case: &'static str,
    method: &'static str,
    path: String,
    /// The request body, with `bucket` filled in.
    body: fn(&str) -> Value,
    member: &'static str,
    /// The status and error code the addressed resource earns for a well-formed request:
    /// every row addresses a resource this store does not hold.
    admitted_status: u16,
    admitted_code: &'static str,
}

/// A `StartProtectedQuery` body whose result configuration writes to `bucket`.
fn protected_query_body(bucket: &str) -> Value {
    json!({
        "type": "SQL",
        "sqlParameters": { "queryString": "SELECT 1" },
        "resultConfiguration": {
            "outputConfiguration": {
                "s3": { "resultFormat": "CSV", "bucket": bucket, "keyPrefix": "results" }
            }
        },
    })
}

/// A `StartAnalysisLogExport` body whose result configuration writes to `bucket`.
fn analysis_log_export_body(bucket: &str) -> Value {
    json!({
        "analysisId": "5c0ffee0-0000-4000-8000-00000000000b",
        "analysisType": "PROTECTED_QUERY",
        "resultConfiguration": {
            "outputConfiguration": { "s3": { "bucket": bucket, "keyPrefix": "logs" } }
        },
    })
}

/// A `CreateMembership` body whose stored default result configuration writes to `bucket`.
fn membership_body(bucket: &str) -> Value {
    json!({
        "collaborationIdentifier": ABSENT_COLLABORATION,
        "queryLogStatus": "DISABLED",
        "defaultResultConfiguration": {
            "outputConfiguration": {
                "s3": { "resultFormat": "PARQUET", "bucket": bucket }
            }
        },
    })
}

/// A `CreateAnalysisTemplate` body whose artifacts are read from `bucket`.
fn analysis_template_body(bucket: &str) -> Value {
    json!({
        "name": "artifact_template",
        "format": "PYSPARK_1_0",
        "source": {
            "artifacts": {
                "entryPoint": { "location": { "bucket": bucket, "key": "entry.py" } },
                "roleArn": format!("arn:aws:iam::{}:role/analysis-runner", account_id()),
            }
        },
    })
}

/// Every request shape the rule is asserted over.
fn bucket_cases() -> Vec<BucketCase> {
    vec![
        BucketCase {
            case: "StartProtectedQuery's result configuration",
            method: "POST",
            path: format!("/memberships/{ABSENT_MEMBERSHIP}/protectedQueries"),
            body: protected_query_body,
            member: "resultConfiguration.outputConfiguration.s3.bucket",
            admitted_status: 404,
            admitted_code: "ResourceNotFoundException",
        },
        BucketCase {
            case: "StartAnalysisLogExport's result configuration",
            method: "POST",
            path: format!("/memberships/{ABSENT_MEMBERSHIP}/analysislogexports"),
            body: analysis_log_export_body,
            member: "resultConfiguration.outputConfiguration.s3.bucket",
            admitted_status: 404,
            admitted_code: "ResourceNotFoundException",
        },
        BucketCase {
            case: "CreateMembership's default result configuration",
            method: "POST",
            path: "/memberships".to_string(),
            body: membership_body,
            member: "defaultResultConfiguration.outputConfiguration.s3.bucket",
            // `CreateMembership` binds no resource in its URI: an id no collaboration of the
            // caller's is stored under is the authorization refusal that operation states.
            admitted_status: 403,
            admitted_code: "AccessDeniedException",
        },
        BucketCase {
            case: "CreateAnalysisTemplate's artifact location",
            method: "POST",
            path: format!("/memberships/{ABSENT_MEMBERSHIP}/analysistemplates"),
            body: analysis_template_body,
            member: "source.artifacts.entryPoint.location.bucket",
            admitted_status: 404,
            admitted_code: "ResourceNotFoundException",
        },
    ]
}

/// The `fieldList` of a refusal body as the `(name, message)` pairs a client reads it as.
fn reported_fields(case: &str, body: &Value) -> Vec<(String, String)> {
    body.get("fieldList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList, got {body}"))
        .iter()
        .map(|entry| {
            let member = |name: &str| {
                entry
                    .get(name)
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a fieldList entry must carry {name}, got {entry}")
                    })
                    .to_string()
            };
            (member("name"), member("message"))
        })
        .collect()
}

/// RULE: a bucket outside the declared expression is refused as invalid input, whatever
/// operation carried it and however deep the member sits — and the refusal is answered before
/// the resource the request addresses is resolved.
#[tokio::test]
async fn a_bucket_outside_the_declared_expression_is_refused_as_invalid_input() {
    let emulator = Emulator::new();

    for shape in bucket_cases() {
        for (why, bucket) in REFUSED_BUCKETS {
            let case = format!("{} with {why}", shape.case);
            let (status, answer) = emulator
                .call(shape.method, &shape.path, Some((shape.body)(bucket)))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 for the bucket {bucket:?}, got {status} with {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {answer}"
            );
            assert_eq!(
                answer.get("reason").and_then(Value::as_str),
                Some("FIELD_VALIDATION_FAILED"),
                "case {case:?}: expected the field-validation reason, got {answer}"
            );
            let clause = pattern_clause(bucket, shape.member);
            assert_eq!(
                reported_fields(&case, &answer),
                vec![("bucket".to_string(), clause.clone())],
                "case {case:?}: expected one entry naming the bucket parameter, got {answer}"
            );
            assert_eq!(
                error_message(&answer),
                invalid_parameter_sentence(&clause),
                "case {case:?}: expected that clause inside this API's envelope, got {answer}"
            );
        }
    }
}

/// RULE: a bucket the expression admits leaves the request well formed, so the answer is the
/// one the addressed resource earns — the refusal this store states for a resource it does
/// not hold, rather than an input refusal.
#[tokio::test]
async fn a_bucket_the_expression_admits_reaches_the_resource_lookup() {
    let emulator = Emulator::new();

    for shape in bucket_cases() {
        let case = format!("{} with an admitted bucket", shape.case);
        let (status, answer) = emulator
            .call(shape.method, &shape.path, Some((shape.body)(ADMITTED_BUCKET)))
            .await;
        assert_eq!(
            status, shape.admitted_status,
            "case {case:?}: expected the resource refusal, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            shape.admitted_code,
            "case {case:?}: expected {}, got {answer}",
            shape.admitted_code
        );
    }
}
