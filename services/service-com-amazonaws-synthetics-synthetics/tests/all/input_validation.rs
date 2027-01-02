// SPDX-License-Identifier: CC0-1.0

//! What this service answers for a request it refuses as invalid, end to end over the
//! wire (the same `MultiServiceRouter` the emulator boots, through the harness in
//! `canary_lifecycle`).
//!
//! Four rules are pinned here.
//!
//! 1. A request that breaks a rule the MODEL declares — a value outside a `@length`,
//!    `@range` or `@pattern` constraint, or a required member left out — is refused with
//!    this service's own modelled `ValidationException`: HTTP 400,
//!    `x-amzn-errortype: ValidationException`, and the shape's one modelled member,
//!    `Message`, carrying the constraint-violation envelope built from the member path,
//!    the offending value and the violated constraint. The rows below therefore span the
//!    classes the rule generalises over — constraint kind, member, binding (body, URI
//!    label, query string), operation, and violation count — and the recorded
//!    `CreateCanary` name is only one of them.
//!
//! 2. `ArtifactS3Location` must be a well-formed Amazon S3 location; a value that is not
//!    is refused with the same modelled `ValidationException` and leaves no canary
//!    behind, while a well-formed one round-trips through `GetCanary`.
//!
//! 3. The VALUE a clause quotes is the one the caller submitted: a string is echoed in full
//!    however long it is, and a clause stated at a COLLECTION member quotes that collection
//!    rendered as its members (`[<element>, <element>, …]`) — never a count of them, and
//!    never a prefix of a string with a byte count after it.
//!
//! 4. A constraint broken by one of a LIST's ELEMENTS is stated at the list member, with the
//!    element shape's WHOLE declared constraint set nested inside
//!    `Member must satisfy constraint: [ … ]` — so two offending elements of one list, and
//!    two constraints of one element, are one validation error about one member — and the
//!    expressions inside that set are the model's own, exactly as a MEMBER's own `@pattern`
//!    requirement states the model's own
//!    (`tests/all/pattern_requirement_wording.rs` owns that half).
//!
//! Every constraint quoted below is the model's own, read with
//! `smithy_query(query="operation",operation="…",model_path="services/service-com-amazonaws-synthetics-synthetics/smithy-model/com-amazonaws-synthetics-synthetics.json")`;
//! nothing here restates a rule the model does not carry.

use serde_json::{json, Value};
use service_common::validation::{rendered_record, UNSET_MEMBER};

use super::canary_lifecycle::{
    create_body, declared_pattern, pattern_requirement as pattern_clause, poll_until, Synthetics,
};
use crate::group_membership::CANARY_NOT_FOUND;

/// `CanaryName`'s `@pattern` (`CreateCanary$Name`, `GetCanary$Name`), as the model
/// DECLARES it — which is also what every refusal below quotes, anchors included; see
/// `tests/all/pattern_requirement_wording.rs`, which owns that rule.
const CANARY_NAME_PATTERN: &str = r"^[0-9a-z_\-]+$";

/// `RoleArn`'s `@pattern` (`CreateCanary$ExecutionRoleArn`), likewise as declared.
const ROLE_ARN_PATTERN: &str = r"^arn:(aws[a-zA-Z-]*)?:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$";

/// `UUID`'s `@pattern` (`GetCanary$DryRunId`), likewise as declared.
const UUID_PATTERN: &str = r"^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$";

/// `ResourceArn`'s `@pattern` (`TagResource$ResourceArn`), likewise as declared.
const RESOURCE_ARN_PATTERN: &str = r"^arn:(aws[a-zA-Z-]*)?:synthetics:[a-z]{2,4}(-[a-z]{2,4})?-[a-z]+-\d{1}:\d{12}:(canary|group):[0-9a-z_\-]+$";

/// How Synthetics words a malformed artifact location (`src/state.rs`).
const ARTIFACT_LOCATION_MALFORMED: &str = "ArtifactS3Location: The location is malformed.";

/// One clause of the constraint envelope: the value as echoed (`None` for an absent
/// member), the member's path, and the requirement it failed.
fn clause(value: Option<&str>, path: &str, requirement: &str) -> String {
    match value {
        Some(shown) => format!(
            "Value '{shown}' at '{path}' failed to satisfy constraint: {requirement}"
        ),
        None => format!("Value null at '{path}' failed to satisfy constraint: {requirement}"),
    }
}

/// The envelope AWS wraps constraint clauses in: `1 validation error detected: …` for one,
/// `N validation errors detected: …; …` for several.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        n => format!("{n} validation errors detected: {}", clauses.join("; ")),
    }
}

/// The requirement clause this service's request validator states for a member's own
/// `@pattern`: the expression the MODEL declares, character for character.
fn pattern_requirement(declared: &str) -> String {
    pattern_clause(declared)
}

fn min_length_requirement(min: u32) -> String {
    format!("Member must have length greater than or equal to {min}")
}

fn min_value_requirement(min: u32) -> String {
    format!("Member must have value greater than or equal to {min}")
}

fn max_value_requirement(max: u32) -> String {
    format!("Member must have value less than or equal to {max}")
}

/// One refused request: how it is sent, and the `Message` the modelled
/// `ValidationException` must carry.
struct Refused {
    case: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    message: String,
}

/// A `CreateCanary` body that satisfies every modelled constraint, with `member` replaced
/// by `value` — so each row differs from a valid request in exactly the one way it names.
fn create_with(name: &str, member: &str, value: Value) -> Value {
    let mut body = create_body(name);
    body[member] = value;
    body
}

#[tokio::test]
async fn a_refused_request_carries_the_modelled_validation_exception_message() {
    let aws = Synthetics::new("us-east-1");

    let mut cases = vec![
        // The recorded instance: a name outside `CanaryName`'s pattern, in the body.
        Refused {
            case: "create-name-pattern",
            method: "POST",
            path: "/canary".to_string(),
            body: Some(create_with(
                "placeholder",
                "Name",
                json!("Invalid_Canary_NAME!"),
            )),
            message: envelope(&[clause(
                Some("Invalid_Canary_NAME!"),
                "name",
                &pattern_requirement(CANARY_NAME_PATTERN),
            )]),
        },
        // A different member of the same operation, with a different pattern.
        Refused {
            case: "create-execution-role-arn-pattern",
            method: "POST",
            path: "/canary".to_string(),
            body: Some(create_with(
                "role-arn-case",
                "ExecutionRoleArn",
                json!("not-an-arn"),
            )),
            message: envelope(&[clause(
                Some("not-an-arn"),
                "executionRoleArn",
                &pattern_requirement(ROLE_ARN_PATTERN),
            )]),
        },
        // A different constraint KIND: `@length` on a string.
        Refused {
            case: "create-runtime-version-min-length",
            method: "POST",
            path: "/canary".to_string(),
            body: Some(create_with("runtime-case", "RuntimeVersion", json!(""))),
            message: envelope(&[clause(
                Some(""),
                "runtimeVersion",
                &min_length_requirement(1),
            )]),
        },
        // `@range` on an integer, below the published minimum (`MaxSize1024`, 1..1024).
        Refused {
            case: "create-success-retention-below-range",
            method: "POST",
            path: "/canary".to_string(),
            body: Some(create_with(
                "retention-low",
                "SuccessRetentionPeriodInDays",
                json!(0),
            )),
            message: envelope(&[clause(
                Some("0"),
                "successRetentionPeriodInDays",
                &min_value_requirement(1),
            )]),
        },
        // And one past the published maximum, on the other retention member.
        Refused {
            case: "create-failure-retention-above-range",
            method: "POST",
            path: "/canary".to_string(),
            body: Some(create_with(
                "retention-high",
                "FailureRetentionPeriodInDays",
                json!(1025),
            )),
            message: envelope(&[clause(
                Some("1025"),
                "failureRetentionPeriodInDays",
                &max_value_requirement(1024),
            )]),
        },
        // A required member left out: the other refusal class, found while READING the
        // request rather than while walking the value that was read.
        Refused {
            case: "create-missing-required-code",
            method: "POST",
            path: "/canary".to_string(),
            body: Some({
                let mut body = create_body("missing-code");
                body.as_object_mut()
                    .expect("the create body is a JSON object")
                    .remove("Code");
                body
            }),
            message: envelope(&[clause(None, "code", "Member must not be null")]),
        },
        // Two violations in one request: the plural envelope, clauses in schema order.
        Refused {
            case: "create-two-violations",
            method: "POST",
            path: "/canary".to_string(),
            body: Some({
                let mut body = create_with("placeholder", "Name", json!("BAD NAME"));
                body["ExecutionRoleArn"] = json!("nope");
                body
            }),
            message: envelope(&[
                clause(
                    Some("BAD NAME"),
                    "name",
                    &pattern_requirement(CANARY_NAME_PATTERN),
                ),
                clause(
                    Some("nope"),
                    "executionRoleArn",
                    &pattern_requirement(ROLE_ARN_PATTERN),
                ),
            ]),
        },
        // A URI-LABEL-bound member, on a read operation.
        Refused {
            case: "get-name-pattern-uri-label",
            method: "GET",
            path: "/canary/BADNAME".to_string(),
            body: None,
            message: envelope(&[clause(
                Some("BADNAME"),
                "name",
                &pattern_requirement(CANARY_NAME_PATTERN),
            )]),
        },
        // A QUERY-STRING-bound member.
        Refused {
            case: "get-dry-run-id-pattern-query",
            method: "GET",
            path: "/canary/probe-canary?dryRunId=not-a-uuid".to_string(),
            body: None,
            message: envelope(&[clause(
                Some("not-a-uuid"),
                "dryRunId",
                &pattern_requirement(UUID_PATTERN),
            )]),
        },
        // A paging member on a different operation, past the ceiling the SERVICE applies
        // (1000) rather than the modelled `MaxCanaryResults` maximum of 20, which the
        // recorded service does not enforce — see `tests/all/server_side_validation.rs`.
        Refused {
            case: "describe-max-results-above-ceiling",
            method: "POST",
            path: "/canaries".to_string(),
            body: Some(json!({ "MaxResults": 1001 })),
            message: envelope(&[clause(
                Some("1001"),
                "maxResults",
                &max_value_requirement(1000),
            )]),
        },
        // A tag operation's ARN: a constraint belongs to the INPUT SHAPE, so the refusal
        // comes before the handler and before any lookup in the store, whichever error
        // family the operation's own contract declares.
        Refused {
            case: "tag-resource-arn-pattern",
            method: "POST",
            path: "/tags/not-an-arn".to_string(),
            body: Some(json!({ "Tags": { "team": "synthetics" } })),
            message: envelope(&[clause(
                Some("not-an-arn"),
                "resourceArn",
                &pattern_requirement(RESOURCE_ARN_PATTERN),
            )]),
        },
    ];

    // A value one past `CanaryName`'s published maximum length (255), built here so the
    // echoed value stays the value itself.
    let too_long = "a".repeat(256);
    cases.push(Refused {
        case: "create-name-above-max-length",
        method: "POST",
        path: "/canary".to_string(),
        body: Some(create_with("placeholder", "Name", json!(too_long.clone()))),
        message: envelope(&[clause(
            Some(&too_long),
            "name",
            "Member must have length less than or equal to 255",
        )]),
    });

    for Refused {
        case,
        method,
        path,
        body,
        message,
    } in cases
    {
        let answer = aws.call(method, &path, body).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected 400, got {} ({:?})",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code.as_deref(),
            Some("ValidationException"),
            "case {case}: expected x-amzn-errortype: ValidationException, got {:?}",
            answer.error_code
        );
        assert_eq!(
            answer.at("__type").as_str(),
            Some("ValidationException"),
            "case {case}: expected the modelled error shape in __type, got {:?}",
            answer.body
        );
        // The modelled member is `Message`; a client reads the failure through it, so a
        // body carrying the text anywhere else is the divergence this suite exists for.
        assert_eq!(
            answer.at("Message").as_str(),
            Some(message.as_str()),
            "case {case}: expected Message {message:?}, got {:?}",
            answer.body
        );
    }
}

/// The gate in front of every operation is transparent to a request the model accepts:
/// an implemented operation serves it and a scaffolded one still answers its 501.
#[tokio::test]
async fn a_request_the_model_accepts_reaches_its_operation() {
    let aws = Synthetics::new("us-east-1");

    let created = aws.create(create_body("gate-transparent")).await;
    assert_eq!(
        created.status, 200,
        "case valid-create: expected 200, got {} ({:?})",
        created.status, created.body
    );

    // A model-valid request to an operation that has no implementation yet must still
    // reach the scaffold channel rather than being refused as invalid.
    // `DescribeCanariesLastRun` is one of the operations still carrying the scaffold marker.
    let stub = aws
        .call("POST", "/canaries/last-run", Some(json!({})))
        .await;
    assert_eq!(
        stub.status, 501,
        "case valid-request-to-a-stub: expected the scaffold's 501, got {} ({:?})",
        stub.status, stub.body
    );
}

/// `ArtifactS3Location` is "The location in Amazon S3 where Synthetics stores artifacts
/// … The name of the Amazon S3 bucket can't include a period (.)", so a value that is not
/// a well-formed S3 location is refused — and nothing is stored for it.
///
/// The bucket-name rows follow Amazon S3's published general-purpose bucket naming rules
/// (3–63 characters, lowercase letters, numbers, periods and hyphens, beginning and
/// ending with a letter or number, no reserved prefix or suffix), each bound tested at
/// the bound and one past it.
#[tokio::test]
async fn a_malformed_artifact_location_is_refused_and_a_well_formed_one_round_trips() {
    let aws = Synthetics::new("us-east-1");

    let sixty_three = "b".repeat(63);
    let sixty_four = "b".repeat(64);
    let malformed: Vec<(&str, String)> = vec![
        ("no-scheme", "artifacts/canary".to_string()),
        ("wrong-scheme", "https://artifacts/canary".to_string()),
        ("scheme-only", "s3://".to_string()),
        // The member's own rule: the bucket name can't include a period.
        ("bucket-with-a-period", "s3://my.artifacts/canary".to_string()),
        // One short of S3's three-character minimum.
        ("bucket-too-short", "s3://ab/canary".to_string()),
        // One past S3's sixty-three-character maximum.
        ("bucket-too-long", format!("s3://{sixty_four}/canary")),
        ("bucket-uppercase", "s3://Artifacts/canary".to_string()),
        ("bucket-underscore", "s3://my_artifacts/canary".to_string()),
        ("bucket-leading-hyphen", "s3://-artifacts/canary".to_string()),
        ("bucket-trailing-hyphen", "s3://artifacts-/canary".to_string()),
        // Reserved prefix and suffix, neither of which the issue cited.
        ("bucket-reserved-prefix", "s3://xn--artifacts/canary".to_string()),
        ("bucket-reserved-suffix", "s3://artifacts-s3alias/canary".to_string()),
    ];

    for (case, location) in malformed {
        let name = format!("bad-{case}");
        let answer = aws
            .create(create_with(&name, "ArtifactS3Location", json!(location)))
            .await;
        assert_eq!(
            answer.status, 400,
            "case {case} ({location:?}): expected 400, got {} ({:?})",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code.as_deref(),
            Some("ValidationException"),
            "case {case} ({location:?}): expected x-amzn-errortype: ValidationException, got {:?}",
            answer.error_code
        );
        assert_eq!(
            answer.at("Message").as_str(),
            Some(ARTIFACT_LOCATION_MALFORMED),
            "case {case} ({location:?}): expected Message {ARTIFACT_LOCATION_MALFORMED:?}, got {:?}",
            answer.body
        );
        // A refused create leaves no record behind.
        let read = aws.get(&name).await;
        assert_eq!(
            read.status, 404,
            "case {case} ({location:?}): a refused create must store nothing, got {} ({:?})",
            read.status, read.body
        );
    }

    let well_formed: Vec<(&str, String)> = vec![
        ("bucket-and-prefix", "s3://artifacts/canary".to_string()),
        // At S3's three-character minimum, with no key prefix at all.
        ("bucket-at-min-length", "s3://abc".to_string()),
        // At S3's sixty-three-character maximum, with a deep prefix.
        ("bucket-at-max-length", format!("s3://{sixty_three}/deep/prefix/2026")),
        (
            "bucket-with-digits-and-hyphens",
            "s3://cw-syn-results-123456789012-us-east-1/canary/2026".to_string(),
        ),
        ("bucket-ending-in-a-digit", "s3://artifacts1".to_string()),
    ];

    for (case, location) in well_formed {
        let name = format!("good-{case}");
        let created = aws
            .create(create_with(&name, "ArtifactS3Location", json!(location.clone())))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case} ({location:?}): expected 200, got {} ({:?})",
            created.status, created.body
        );
        // Read it back through the implemented reader: the location the create accepted
        // is the location the store holds.
        let read = aws.get(&name).await;
        assert_eq!(
            read.status, 200,
            "case {case} ({location:?}): expected the canary to be readable, got {} ({:?})",
            read.status, read.body
        );
        assert_eq!(
            read.at("Canary.ArtifactS3Location").as_str(),
            Some(location.as_str()),
            "case {case}: expected the stored artifact location {location:?}, got {:?}",
            read.at("Canary.ArtifactS3Location")
        );
    }
}

/// Subnet ids that differ only in their last characters, so a rendered list is long enough to
/// show that nothing of it was summarised or cut.
fn subnet_ids(count: usize) -> Vec<String> {
    (0..count)
        .map(|position| format!("subnet-{position:017x}"))
        .collect()
}

/// `ids` as a list renders in a clause: the members in order, comma-separated, in brackets.
fn rendered(ids: &[String]) -> String {
    format!("[{}]", ids.join(", "))
}

/// A `VisualReferenceInput` as a clause quotes one: every member `VisualReferenceInput`
/// declares, in declaration order (`smithy_query(query="shape",shape="VisualReferenceInput")`),
/// with one the request left unset stated as `service_common::validation::UNSET_MEMBER` — the
/// form the tree renders a structure in, called rather than re-spelled here.
fn visual_reference_record(base_canary_run_id: &str, browser_type: &str) -> String {
    rendered_record(
        "VisualReferenceInput",
        &[
            ("baseScreenshots", UNSET_MEMBER),
            ("baseCanaryRunId", base_canary_run_id),
            ("browserType", browser_type),
        ],
    )
}

/// The requirement a clause stated at `RemoveReplicaLocations` nests: `Location`'s whole
/// declared constraint set (`@length 1..20` and its `@pattern`, read with
/// `smithy_query(query="shape",shape="Location")`), with the expression as the MODEL writes
/// it — the same way a member's own requirement states one.
fn location_element_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to 20, \
         Member must have length greater than or equal to 1, {}]",
        pattern_clause(&declared_pattern("Location"))
    )
}

/// Rule 3 and rule 4 over the shapes they generalise over.
///
/// The rows differ along what each rule covers: the value's KIND (a long string, a list of
/// scalars, a list of STRUCTURES) and SIZE (well past the framework's own echo ceiling, and
/// past each collection's own maximum), the member's DEPTH (a top-level member, a member of a
/// nested structure, a member of a structure inside a list), the OPERATION, and — for rule 4
/// — how many elements of one list offend and how many constraints each breaks.
#[tokio::test]
async fn a_clause_quotes_the_whole_submitted_value_and_states_an_element_constraint_at_its_list() {
    let aws = Synthetics::new("us-east-1");

    // Past `SubnetIds`' modelled maximum of 16, and past `SecurityGroupIds`' of 5.
    let seventeen = subnet_ids(17);
    let six = subnet_ids(6);
    // Past `VisualReferenceInput$BaseCanaryRunId`'s modelled maximum of 1024, and far past
    // the 256-byte ceiling the framework's own walk elides a value at.
    let long_run_id = "r".repeat(1025);
    // Past `CanaryName`'s modelled maximum of 255, and past that same ceiling.
    let long_name = "n".repeat(300);

    let cases = vec![
        // The recorded instance: a list bound inside a structure that is itself an element
        // of a list, quoted as its members.
        Refused {
            case: "replica-subnet-ids-over-the-maximum",
            method: "POST",
            path: "/canary".to_string(),
            body: Some({
                let mut body = create_body("replica-subnets");
                body["AddReplicaLocations"] = json!([{
                    "Location": "us-west-2",
                    "VpcConfig": { "SubnetIds": seventeen },
                }]);
                body
            }),
            message: envelope(&[clause(
                Some(&rendered(&seventeen)),
                "addReplicaLocations.1.member.vpcConfig.subnetIds",
                "Member must have length less than or equal to 16",
            )]),
        },
        // The same list one level up, on the operation's own `VpcConfig`.
        Refused {
            case: "subnet-ids-over-the-maximum",
            method: "POST",
            path: "/canary".to_string(),
            body: Some({
                let mut body = create_body("vpc-subnets");
                body["VpcConfig"] = json!({ "SubnetIds": seventeen });
                body
            }),
            message: envelope(&[clause(
                Some(&rendered(&seventeen)),
                "vpcConfig.subnetIds",
                "Member must have length less than or equal to 16",
            )]),
        },
        // A different collection with a different maximum, so the rule is not the one list's.
        Refused {
            case: "security-group-ids-over-the-maximum",
            method: "POST",
            path: "/canary".to_string(),
            body: Some({
                let mut body = create_body("vpc-groups");
                body["VpcConfig"] = json!({ "SecurityGroupIds": six });
                body
            }),
            message: envelope(&[clause(
                Some(&rendered(&six)),
                "vpcConfig.securityGroupIds",
                "Member must have length less than or equal to 5",
            )]),
        },
        // A long STRING, echoed in full: a member of a nested structure, on another
        // operation.
        Refused {
            case: "base-canary-run-id-over-the-maximum",
            method: "POST",
            path: "/canary/probe-canary/dry-run/start".to_string(),
            body: Some(json!({ "VisualReference": { "BaseCanaryRunId": long_run_id } })),
            message: envelope(&[clause(
                Some(&long_run_id),
                "visualReference.baseCanaryRunId",
                "Member must have length less than or equal to 1024",
            )]),
        },
        // The same, for a top-level member with a different maximum.
        Refused {
            case: "name-over-the-maximum",
            method: "POST",
            path: "/canary".to_string(),
            body: Some(create_with("placeholder", "Name", json!(long_name.clone()))),
            message: envelope(&[clause(
                Some(&long_name),
                "name",
                "Member must have length less than or equal to 255",
            )]),
        },
        // Rule 4: one element over the element shape's `@length` maximum, stated at the LIST
        // with that shape's whole set.
        Refused {
            case: "one-replica-location-over-the-element-maximum",
            method: "PATCH",
            path: "/canary/probe-canary".to_string(),
            body: Some(json!({ "RemoveReplicaLocations": ["us-abcdefghijklmnopqr"] })),
            message: envelope(&[clause(
                Some("[us-abcdefghijklmnopqr]"),
                "removeReplicaLocations",
                &location_element_set(),
            )]),
        },
        // An element that breaks the element shape's `@pattern` instead: the same clause,
        // because the set is the shape's and not the constraint that failed.
        Refused {
            case: "one-replica-location-outside-the-element-pattern",
            method: "PATCH",
            path: "/canary/probe-canary".to_string(),
            body: Some(json!({ "RemoveReplicaLocations": ["us-west-2", "US-WEST-2"] })),
            message: envelope(&[clause(
                Some("[us-west-2, US-WEST-2]"),
                "removeReplicaLocations",
                &location_element_set(),
            )]),
        },
        // Two offending elements, breaking two different constraints: still ONE validation
        // error about one member.
        Refused {
            case: "two-offending-replica-locations",
            method: "PATCH",
            path: "/canary/probe-canary".to_string(),
            body: Some(json!({
                "RemoveReplicaLocations": ["us-abcdefghijklmnopqr", "UP-1"]
            })),
            message: envelope(&[clause(
                Some("[us-abcdefghijklmnopqr, UP-1]"),
                "removeReplicaLocations",
                &location_element_set(),
            )]),
        },
        // A list of STRUCTURES, quoted as the form AWS prints a modelled structure in: one
        // past `VisualReferences`' modelled maximum of 2.
        Refused {
            case: "visual-references-over-the-maximum",
            method: "POST",
            path: "/canary/probe-canary/dry-run/start".to_string(),
            body: Some(json!({
                "VisualReferences": [
                    { "BaseCanaryRunId": "nextrun", "BrowserType": "CHROME" },
                    { "BaseCanaryRunId": "nextrun", "BrowserType": "FIREFOX" },
                    { "BaseCanaryRunId": "lastrun", "BrowserType": "CHROME" },
                ]
            })),
            message: envelope(&[clause(
                Some(&format!(
                    "[{}, {}, {}]",
                    visual_reference_record("nextrun", "CHROME"),
                    visual_reference_record("nextrun", "FIREFOX"),
                    visual_reference_record("lastrun", "CHROME"),
                )),
                "visualReferences",
                "Member must have length less than or equal to 2",
            )]),
        },
        // Another list of structures, on another operation, whose element shape declares a
        // single member — so the rendering is the shape's and not one list's.
        Refused {
            case: "browser-configs-over-the-maximum",
            method: "PATCH",
            path: "/canary/probe-canary".to_string(),
            body: Some(json!({
                "BrowserConfigs": [
                    { "BrowserType": "CHROME" },
                    { "BrowserType": "FIREFOX" },
                    { "BrowserType": "CHROME" },
                ]
            })),
            message: envelope(&[clause(
                Some(&format!(
                    "[{}, {}, {}]",
                    rendered_record("BrowserConfig", &[("browserType", "CHROME")]),
                    rendered_record("BrowserConfig", &[("browserType", "FIREFOX")]),
                    rendered_record("BrowserConfig", &[("browserType", "CHROME")]),
                )),
                "browserConfigs",
                "Member must have length less than or equal to 2",
            )]),
        },
    ];

    for Refused {
        case,
        method,
        path,
        body,
        message,
    } in cases
    {
        let answer = aws.call(method, &path, body).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected 400, got {} ({:?})",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code.as_deref(),
            Some("ValidationException"),
            "case {case}: expected x-amzn-errortype: ValidationException, got {:?}",
            answer.error_code
        );
        assert_eq!(
            answer.at("Message").as_str(),
            Some(message.as_str()),
            "case {case}: expected Message {message:?}, got {:?}",
            answer.body
        );
    }
}

/// RULE: the canary an operation's `{Name}` label addresses is resolved BEFORE the optional
/// members of the request body are looked at, so a request naming a canary that does not
/// exist is answered `ResourceNotFoundException` (404) whichever members it carries — exactly
/// as one carrying none is — and for a canary that DOES exist every member the model declares
/// as accepted input is accepted rather than refused.
#[tokio::test]
async fn a_missing_canary_is_reported_before_the_optional_body_members() {
    let aws = Synthetics::new("us-east-1");

    // Each row is a request the model ACCEPTS — every value inside its declared bounds — so
    // whatever answers it answers from behind the constraint gate. The rows differ along the
    // member, what that member carries and the operation it is sent to.
    let rows: Vec<(&str, &str, &str, Value)> = vec![
        (
            "update-remove-replica-locations",
            "PATCH",
            "/canary/{name}",
            json!({ "RemoveReplicaLocations": ["us-west-2"] }),
        ),
        (
            "update-add-replica-locations",
            "PATCH",
            "/canary/{name}",
            json!({ "AddReplicaLocations": [{ "Location": "us-west-2" }] }),
        ),
        (
            "update-visual-reference",
            "PATCH",
            "/canary/{name}",
            json!({ "VisualReference": { "BaseCanaryRunId": "lastrun" } }),
        ),
        (
            "update-visual-references",
            "PATCH",
            "/canary/{name}",
            json!({ "VisualReferences": [{ "BaseCanaryRunId": "lastrun" }] }),
        ),
        (
            "dry-run-visual-reference",
            "POST",
            "/canary/{name}/dry-run/start",
            json!({ "VisualReference": { "BaseCanaryRunId": "lastrun" } }),
        ),
        (
            "dry-run-visual-references",
            "POST",
            "/canary/{name}/dry-run/start",
            json!({ "VisualReferences": [{ "BaseCanaryRunId": "lastrun" }] }),
        ),
    ];

    // The canary each row's second half names. Every row gets its OWN canary, named for the
    // case, so no row meets a lifecycle another row started; the wait is for the CONDITION
    // the clock owes — the canary out of `CREATING`, which an update would otherwise answer
    // with the conflict that state earns — rather than for a span of its own.
    for (case, method, template, body) in rows {
        let absent = template.replace("{name}", "no-such-canary");
        let answer = aws.call(method, &absent, Some(body.clone())).await;
        assert_eq!(
            answer.status, 404,
            "case {case}/absent-canary: expected the 404 a missing canary earns, got {} ({:?})",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case}/absent-canary: expected x-amzn-errortype: ResourceNotFoundException, \
             got {:?}",
            answer.error_code
        );
        assert_eq!(
            answer.at("Message").as_str(),
            Some(CANARY_NOT_FOUND),
            "case {case}/absent-canary: expected Message {CANARY_NOT_FOUND:?}, got {:?}",
            answer.body
        );

        let present = case;
        let created = aws.create(create_body(present)).await;
        assert_eq!(
            created.status, 200,
            "case {case}/setup: expected the canary to be created, got {} ({:?})",
            created.status, created.body
        );
        poll_until(
            &format!("{case}/provisioned"),
            || aws.get(present),
            |answer| answer.string_at("Canary.Status.State") != "CREATING",
        )
        .await;

        // The canary exists, so the member the request carries is applied rather than
        // refused: the model declares it as accepted input, and nothing about it is a
        // capability this emulator withholds.
        let existing = template.replace("{name}", present);
        let answer = aws.call(method, &existing, Some(body)).await;
        assert_eq!(
            answer.status, 200,
            "case {case}/existing-canary: expected the modelled member to be accepted, got {} \
             ({:?})",
            answer.status, answer.body
        );
    }
}
