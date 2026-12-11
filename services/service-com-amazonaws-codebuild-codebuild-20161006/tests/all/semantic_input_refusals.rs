// SPDX-License-Identifier: CC0-1.0

//! Cover for the input checks CodeBuild applies BEYOND the constraints its model states,
//! driven over the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! The rule under test, for each kind of value: where the model constrains only how LONG a
//! value may be — `NonEmptyString` and the lists of it — what the value may BE is still
//! decided before anything is looked up or stored, and a value outside what the service can
//! hold is refused with 400 `InvalidInputException` in CodeBuild's own words. The refusal and
//! the store's answer are different classes and must stay distinguishable: a client that sent
//! a value no resource could ever answer to has to be told to repair it, rather than told the
//! resource is merely absent.
//!
//! One consequence is asserted throughout: the sentence does not depend on WHICH layer saw
//! the value first. A value the model's own non-empty bound refuses (the empty string) is
//! stated by the same rule as every other value that rule rejects, so padding the value is
//! never presented to a client as the repair.
//!
//! Each table spans its class rather than one value: every way a compute type can fail to be
//! one, every way a value can fail to address a report group, every way a report id can fail
//! to be a report id, and both ends of the floor a project name is held to — against the
//! control values that must still be answered from the store.

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::ops::types::COMPUTE_TYPE_VALUES;
use service_com_amazonaws_codebuild_codebuild_20161006::state;
use smithy_server_runtime::MultiServiceRouter;

use super::identifier_shape_refusals::message;
use super::project_build_lifecycle::{
    call, create_project, create_project_body, emulator, error_type, REGION,
};

/// Call `operation` with `body`, assert it was refused with 400 `InvalidInputException`
/// stating `expected`, and that the sentence quotes nothing of the request.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
    expected: &str,
) {
    let (status, answer) = call(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 from {operation}, got {status} with {answer}"
    );
    assert_eq!(
        error_type(&answer),
        "InvalidInputException",
        "case {case:?}: expected InvalidInputException from {operation}, got {answer}"
    );
    assert_eq!(
        message(&answer),
        expected,
        "case {case:?}: expected {expected:?} from {operation}, got {:?}",
        message(&answer)
    );
}

/// Values that are no compute type of this service, each in a way of its own.
///
/// The compute types that DO exist are the model's own `ComputeType` value set
/// (`COMPUTE_TYPE_VALUES`, asserted as the accepted side below), so these rows span how a
/// value misses it: a size that was never declared, a modelled value in the wrong case or
/// carrying whitespace, a value of another enumerated type of this service, and the empty
/// string — which the model's own `@length(min: 1)` on the list's member refuses, and which
/// is therefore the value that arrives through the constraint walk rather than the handler.
const UNKNOWN_COMPUTE_TYPES: [(&str, &str); 6] = [
    ("a size that was never declared", "BUILD_GENERAL1_HUGE"),
    ("a modelled value in lower case", "build_general1_small"),
    ("a modelled value with a trailing space", "BUILD_GENERAL1_SMALL "),
    ("a lambda size that does not exist", "BUILD_LAMBDA_16GB"),
    ("an environment type rather than a compute type", "LINUX_CONTAINER"),
    ("the empty value", ""),
];

/// A `buildBatchConfig` whose restrictions allow exactly `compute_types`.
fn restricted_to(compute_types: &[&str]) -> Value {
    json!({
        "buildBatchConfig": {
            "serviceRole": "arn:aws:iam::000000000000:role/service-role/codebuild",
            "timeoutInMins": 60,
            "restrictions": {"computeTypesAllowed": compute_types},
        }
    })
}

/// RULE: a batch build may be restricted only to compute types this service HAS — the
/// model's own `ComputeType` value set — so `CreateProject` refuses a restriction naming
/// anything else with 400 `InvalidInputException` and CodeBuild's fixed sentence, and stores
/// no project for it. The sentence is the same whichever layer saw the value: the empty
/// element the model's `@length(min: 1)` refuses is an invalid compute type too, not a
/// length to pad.
#[tokio::test]
async fn create_project_refuses_a_compute_type_the_service_does_not_have() {
    let router = emulator();

    for (row, (case, compute_type)) in UNKNOWN_COMPUTE_TYPES.into_iter().enumerate() {
        let name = format!("ctype-{row}");
        // Mixed with a value that IS a compute type, so the refusal is about the element
        // and not about the list being unrecognisable as a whole.
        let body = create_project_body(
            &name,
            restricted_to(&["BUILD_GENERAL1_SMALL", compute_type]),
        );
        assert_refused(
            &router,
            case,
            "CreateProject",
            body,
            state::INVALID_BATCH_COMPUTE_TYPE_MESSAGE,
        )
        .await;

        // A refused create stores nothing: the project is reported absent by the
        // implemented reader.
        let (status, read) = call(&router, "BatchGetProjects", json!({"names": [name.clone()]})).await;
        assert_eq!(
            status, 200,
            "case {case:?}: BatchGetProjects expected 200, got {status} with {read}"
        );
        assert_eq!(
            read["projectsNotFound"],
            json!([name]),
            "case {case:?}: a refused create must store no project, got {read}"
        );
    }

    // The control, over the model's WHOLE catalogue: a restriction naming every compute type
    // the model declares is stored, and read back as stored.
    let created = create_project(&router, "ctype-ok", restricted_to(COMPUTE_TYPE_VALUES)).await;
    assert_eq!(
        created["buildBatchConfig"]["restrictions"]["computeTypesAllowed"],
        json!(COMPUTE_TYPE_VALUES),
        "every modelled compute type must be an allowed restriction, got {created}"
    );
    let (status, read) = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["ctype-ok"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["projects"][0]["buildBatchConfig"]["restrictions"]["computeTypesAllowed"],
        json!(COMPUTE_TYPE_VALUES),
        "the stored restriction must read back as stored, got {read}"
    );
}

/// RULE: the same rule holds wherever a batch build configuration is ACCEPTED, because the
/// value it restricts a batch to is the same value — so `UpdateProject`'s `buildBatchConfig`
/// and `StartBuildBatch`'s `buildBatchConfigOverride` refuse an unknown compute type with the
/// same sentence, and the project's stored configuration is left as it was.
#[tokio::test]
async fn every_operation_taking_batch_restrictions_applies_the_same_rule() {
    let router = emulator();
    let created = create_project(
        &router,
        "ctype-shared",
        restricted_to(&["BUILD_GENERAL1_SMALL"]),
    )
    .await;
    let stored_restrictions = created["buildBatchConfig"]["restrictions"].clone();

    for (case, compute_type) in UNKNOWN_COMPUTE_TYPES {
        let mut update = restricted_to(&["BUILD_GENERAL1_SMALL", compute_type]);
        if let Value::Object(members) = &mut update {
            members.insert("name".to_string(), json!("ctype-shared"));
        }
        assert_refused(
            &router,
            &format!("UpdateProject with {case}"),
            "UpdateProject",
            update,
            state::INVALID_BATCH_COMPUTE_TYPE_MESSAGE,
        )
        .await;

        let override_body = json!({
            "projectName": "ctype-shared",
            "buildBatchConfigOverride": {
                "timeoutInMins": 60,
                "restrictions": {
                    "computeTypesAllowed": ["BUILD_GENERAL1_SMALL", compute_type],
                },
            },
        });
        assert_refused(
            &router,
            &format!("StartBuildBatch with {case}"),
            "StartBuildBatch",
            override_body,
            state::INVALID_BATCH_COMPUTE_TYPE_MESSAGE,
        )
        .await;
    }

    // Nothing was changed and nothing was started: the stored project still carries the
    // restriction it was created with.
    let (status, read) = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["ctype-shared"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["projects"][0]["buildBatchConfig"]["restrictions"],
        stored_restrictions,
        "a refused update or start must leave the stored restriction as it was, got {read}"
    );
}

/// RULE: a batch read reports on the resources the request NAMES, so a request that names
/// none asks about nothing and is refused with 400 `InvalidInputException` in the words
/// CodeBuild states for that kind of identifier list — even where the model permits the empty
/// list (`BuildBatchIds` is `@length(min: 0, max: 100)`). A request that names ids this
/// account holds no batch build under is the other class entirely: a successful answer from
/// the store.
#[tokio::test]
async fn batch_get_build_batches_refuses_a_request_that_names_no_batch_build() {
    let router = emulator();

    assert_refused(
        &router,
        "an empty id list",
        "BatchGetBuildBatches",
        json!({"ids": []}),
        state::EMPTY_BUILD_BATCH_ID_LIST_MESSAGE,
    )
    .await;

    // The other class: ids that name no batch build of this account are answered, in the ARN
    // form a batch build is named by.
    let absent = "no-such-project:3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11";
    let (status, read) = call(&router, "BatchGetBuildBatches", json!({"ids": [absent]})).await;
    assert_eq!(
        status, 200,
        "an id nothing was started under: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["buildBatches"],
        json!([]),
        "nothing resolves, so buildBatches must be [], got {read}"
    );
    assert_eq!(
        read["buildBatchesNotFound"],
        json!([state::build_batch_arn(REGION, absent)]),
        "the id asked for must be reported absent, got {read}"
    );
}

/// RULE: an EMPTY value where a batch build's id belongs addresses no batch build in any
/// form, so it is refused with CodeBuild's own sentence for that value — wherever a request
/// carries one, and whichever layer sees it: the model's `@length(min: 1)` on those members is
/// what refuses it, and the sentence names the kind of id rather than the bound.
#[tokio::test]
async fn an_empty_batch_build_id_states_codebuilds_own_sentence() {
    let router = emulator();

    // Every member of this service's inputs that carries one batch build's id, with the
    // request that carries the empty value on it: the batch read's list element, and the
    // operations that act on ONE batch build
    // (`smithy_query(query="operation",operation="BatchGetBuildBatches,DeleteBuildBatch,\
    // StopBuildBatch,RetryBuildBatch")`).
    let members: [(&str, Value); 4] = [
        ("BatchGetBuildBatches", json!({"ids": ["", "held"]})),
        ("DeleteBuildBatch", json!({"id": ""})),
        ("StopBuildBatch", json!({"id": ""})),
        ("RetryBuildBatch", json!({"id": ""})),
    ];
    for (operation, body) in members {
        assert_refused(
            &router,
            &format!("{operation} with the empty id"),
            operation,
            body,
            state::EMPTY_BUILD_BATCH_ID_MESSAGE,
        )
        .await;
    }
}

/// Values that address no report group of this service, each in a way of its own.
///
/// A report group is addressed by its own ARN and by nothing else, so the rows span how a
/// value misses that form: a bare name, an ARN of another resource kind of this service, an
/// ARN of another service, a resource segment with no name behind it, a truncated ARN, and
/// the empty string — which the model's own `@length(min: 1)` on the list's member refuses.
fn values_addressing_no_report_group() -> Vec<(&'static str, String)> {
    vec![
        ("a bare report group name", "held-group".to_string()),
        (
            "a project ARN of this service",
            state::project_arn(REGION, "held-group"),
        ),
        (
            "a report ARN of this service",
            state::report_arn(REGION, "held-group", "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11"),
        ),
        (
            "another service's ARN",
            "arn:aws:codepipeline:us-west-2:000000000000:report-group/held-group".to_string(),
        ),
        (
            "a report group resource with no name",
            state::report_group_arn(REGION, ""),
        ),
        (
            "a truncated ARN",
            "arn:aws:codebuild:us-west-2:000000000000".to_string(),
        ),
        ("the resource segment alone", "report-group/held-group".to_string()),
        ("the empty value", String::new()),
    ]
}

/// RULE: `BatchGetReportGroups` takes "the ARNs that identify the report groups to return",
/// so a value that is not a report group ARN of this service addresses no report group in any
/// account or Region: the call is refused with 400 `InvalidInputException` and CodeBuild's
/// fixed sentence, rather than answered with the value in `reportGroupsNotFound` — which a
/// caller could not tell from "this account holds no such report group". A report group ARN
/// this account holds nothing under keeps that answer.
#[tokio::test]
async fn batch_get_report_groups_refuses_a_value_that_addresses_no_report_group() {
    let router = emulator();

    for (case, value) in values_addressing_no_report_group() {
        assert_refused(
            &router,
            case,
            "BatchGetReportGroups",
            json!({"reportGroupArns": [value.clone()]}),
            state::INVALID_REPORT_GROUP_ARN_MESSAGE,
        )
        .await;

        // One value refuses the whole batch, whatever it is mixed with: the answer is
        // positional, so a value that addresses nothing cannot be placed in either half.
        assert_refused(
            &router,
            &format!("{case}, mixed into a batch"),
            "BatchGetReportGroups",
            json!({
                "reportGroupArns": [
                    state::report_group_arn(REGION, "held-group"),
                    value,
                ]
            }),
            state::INVALID_REPORT_GROUP_ARN_MESSAGE,
        )
        .await;
    }

    // The other class: a report group ARN nothing was created under is answered from the
    // store, reported absent exactly as sent.
    let absent = state::report_group_arn(REGION, "never-created");
    let (status, read) = call(
        &router,
        "BatchGetReportGroups",
        json!({"reportGroupArns": [absent.clone()]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "an ARN nothing was created under: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["reportGroupsNotFound"],
        json!([absent]),
        "the ARN asked for must be reported absent as sent, got {read}"
    );
}

/// Report ids that are not report ids, each in a way of its own.
///
/// Every report run this service mints is identified by a UUID (`state::report_uuid`), so the
/// rows span how a value misses that form: a short hex token, a word, a UUID missing a group
/// or carrying one too many, a non-hex digit, and groups of the wrong length.
const IDS_THAT_ARE_NOT_REPORT_IDS: [(&str, &str); 6] = [
    ("a short hex token", "0abc1234"),
    ("a word", "no-such-run"),
    ("a uuid missing its last group", "3f3ec2b3-57b1-4a16-9a6a"),
    (
        "a uuid carrying an extra group",
        "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11-0000",
    ),
    (
        "a uuid with a non-hex digit",
        "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9axx",
    ),
    (
        "groups of the wrong length",
        "3f3ec2b-357b1-4a16-9a6a-4a4d2b9c9a11",
    ),
];

/// RULE: a report ARN identifies a report only when the id behind its report group is the
/// UUID a report run is identified by, so every operation that takes a report ARN refuses a
/// value carrying anything else with 400 `InvalidInputException` and CodeBuild's fixed
/// sentence for that part of the value — ahead of any lookup, and distinct from the sentence
/// for a value that is no report ARN at all. A UUID this account holds no run under keeps
/// each operation's own absent answer.
#[tokio::test]
async fn a_report_arn_whose_id_is_not_a_uuid_is_refused_before_any_lookup() {
    let router = emulator();

    for (case, report_id) in IDS_THAT_ARE_NOT_REPORT_IDS {
        let arn = state::report_arn(REGION, "held-group", report_id);
        assert_refused(
            &router,
            &format!("BatchGetReports with {case}"),
            "BatchGetReports",
            json!({"reportArns": [arn.clone()]}),
            state::INVALID_REPORT_ID_MESSAGE,
        )
        .await;
        assert_refused(
            &router,
            &format!("DescribeTestCases with {case}"),
            "DescribeTestCases",
            json!({"reportArn": arn}),
            state::INVALID_REPORT_ID_MESSAGE,
        )
        .await;
    }

    // A value that is no report ARN at all is the OTHER sentence: the two parts of the value
    // are judged in order, so a caller is told which part to repair.
    assert_refused(
        &router,
        "a bare report group name",
        "BatchGetReports",
        json!({"reportArns": ["held-group"]}),
        state::INVALID_REPORT_ARN_MESSAGE,
    )
    .await;
    assert_refused(
        &router,
        "the empty value",
        "BatchGetReports",
        json!({"reportArns": [""]}),
        state::INVALID_REPORT_ARN_MESSAGE,
    )
    .await;

    // The other class: a report ARN whose id IS a UUID is answered from the store, reported
    // absent exactly as sent.
    let absent = state::report_arn(REGION, "held-group", "3f3ec2b3-57b1-4a16-9a6a-4a4d2b9c9a11");
    let (status, read) = call(
        &router,
        "BatchGetReports",
        json!({"reportArns": [absent.clone()]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "a uuid nothing was minted for: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["reportsNotFound"],
        json!([absent]),
        "the ARN asked for must be reported absent as sent, got {read}"
    );
}

/// Values that are not the ARN of an IAM role, so they name no role this service could run a
/// project as.
///
/// `serviceRole` is "The ARN of the IAM role that enables CodeBuild to interact with
/// dependent Amazon Web Services services on behalf of the Amazon Web Services account", so
/// the rows span how a value misses that: a bare word, a role NAME rather than its ARN, an
/// ARN of another IAM entity type, an ARN of another service entirely, and a value with fewer
/// than an ARN's fields.
fn values_naming_no_role() -> Vec<(&'static str, String)> {
    vec![
        ("a bare word", "a".to_string()),
        ("a role name rather than its ARN", "codebuild-role".to_string()),
        (
            "an IAM user rather than a role",
            "arn:aws:iam::000000000000:user/build".to_string(),
        ),
        (
            "an IAM policy rather than a role",
            "arn:aws:iam::000000000000:policy/build".to_string(),
        ),
        (
            "an ARN of another service",
            "arn:aws:codebuild:us-west-2:000000000000:project/held".to_string(),
        ),
        (
            "a value with too few fields",
            "arn:aws:iam::000000000000".to_string(),
        ),
    ]
}

/// RULE: a project RUNS AS the service role it is stored with, so a value that is not the ARN
/// of an IAM role names no role that could ever be assumed and is refused with the sentence
/// CodeBuild states for a role it cannot assume — the same answer a role that does not exist
/// gets — before any project is stored. An empty value is the same rule's other end, with
/// CodeBuild's own sentence for it, stated by the model's `@length(min: 1)` on the member.
/// `UpdateProject`, which REPLACES that role, applies the same rule. A value that IS a role
/// ARN stays as refused as what IAM answered about it, which for a role of another account is
/// nothing.
#[tokio::test]
async fn a_service_role_that_names_no_role_is_refused() {
    let router = emulator();
    create_project(&router, "role-held", json!({})).await;

    for (row, role) in values_naming_no_role() {
        let mut body = create_project_body("role-refused", json!({}));
        if let Value::Object(members) = &mut body {
            members.insert("serviceRole".to_string(), json!(role));
        }
        assert_refused(
            &router,
            &format!("CreateProject with {row}"),
            "CreateProject",
            body,
            state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
        )
        .await;

        assert_refused(
            &router,
            &format!("UpdateProject with {row}"),
            "UpdateProject",
            json!({"name": "role-held", "serviceRole": role}),
            state::UNASSUMABLE_SERVICE_ROLE_MESSAGE,
        )
        .await;
    }

    // The empty value: the member's own sentence rather than a length clause.
    let mut body = create_project_body("role-empty", json!({}));
    if let Value::Object(members) = &mut body {
        members.insert("serviceRole".to_string(), json!(""));
    }
    assert_refused(
        &router,
        "CreateProject with the empty service role",
        "CreateProject",
        body,
        state::EMPTY_SERVICE_ROLE_MESSAGE,
    )
    .await;

    // A refused create stored nothing, and a refused update left the project's role as it
    // was: both are read back through the implemented reader.
    let (status, read) = call(
        &router,
        "BatchGetProjects",
        json!({"names": ["role-refused", "role-held"]}),
    )
    .await;
    assert_eq!(
        status, 200,
        "BatchGetProjects: expected 200, got {status} with {read}"
    );
    assert_eq!(
        read["projectsNotFound"],
        json!(["role-refused"]),
        "a refused create must store no project, got {read}"
    );
    assert_eq!(
        read["projects"][0]["serviceRole"],
        json!("arn:aws:iam::000000000000:role/service-role/codebuild"),
        "a refused update must leave the stored role as it was, got {read}"
    );

    // The other class: a value that IS a role ARN is not refused for its form — a role of
    // another account is one this emulator's IAM cannot be asked about, so nothing is
    // established and nothing is refused.
    let mut body = create_project_body("role-other-account", json!({}));
    if let Value::Object(members) = &mut body {
        members.insert(
            "serviceRole".to_string(),
            json!("arn:aws:iam::111122223333:role/service-role/codebuild"),
        );
    }
    let (status, created) = call(&router, "CreateProject", body).await;
    assert_eq!(
        status, 200,
        "another account's role ARN: expected 200, got {status} with {created}"
    );
}

/// One operation that addresses a project by a plain-string identifier: its name, and the
/// request that carries `name` on the member it takes the project by.
type ProjectAddressed = (&'static str, fn(&str) -> Value);

/// Every operation of this service that takes a project by a member the model types as a
/// plain string (`NonEmptyString`), with the request that addresses `name` through it.
///
/// Those are the members the model leaves the project-name rules to the service on
/// (`smithy_query(query="operation",operation="DeleteProject,BatchGetProjects,\
/// InvalidateProjectCache,UpdateProject,StartBuild,StartBuildBatch,StartSandbox,\
/// ListBuildsForProject,ListBuildBatchesForProject,ListSandboxesForProject")`). The webhook
/// operations are NOT among them: their `projectName` targets `ProjectName`, which carries the
/// model's own `@length` and `@pattern`, so the constraint walk refuses a name those bounds
/// reject before any handler runs.
const PROJECT_ADDRESSING_OPERATIONS: [ProjectAddressed; 10] = [
    ("DeleteProject", |name| json!({"name": name})),
    ("BatchGetProjects", |name| json!({"names": [name]})),
    ("InvalidateProjectCache", |name| {
        json!({"projectName": name})
    }),
    ("UpdateProject", |name| json!({"name": name})),
    ("StartBuild", |name| json!({"projectName": name})),
    ("StartBuildBatch", |name| json!({"projectName": name})),
    ("StartSandbox", |name| json!({"projectName": name})),
    ("ListBuildsForProject", |name| {
        json!({"projectName": name})
    }),
    ("ListBuildBatchesForProject", |name| {
        json!({"projectName": name})
    }),
    ("ListSandboxesForProject", |name| {
        json!({"projectName": name})
    }),
];

/// RULE: a project name is held to the floor the model states for the name a project is
/// CREATED under (`ProjectName`, `@length(min: 2)`) wherever a request names a project — so a
/// value shorter than that names no project this account could ever hold, and every operation
/// that takes one refuses it with 400 `InvalidInputException` and CodeBuild's fixed sentence,
/// BEFORE any lookup. That is what keeps the two classes apart: a bad-input refusal tells a
/// client to repair the value, where a not-found answer would tell it to create the resource.
///
/// The rows span the class twice over: every way a name can be shorter than the floor — one
/// letter, one digit, and either in the ARN form those members also accept — against every
/// operation that addresses a project by a plain-string identifier.
#[tokio::test]
async fn every_project_addressing_operation_refuses_a_name_under_the_floor() {
    let router = emulator();

    let under_the_floor = [
        ("one letter", "a".to_string()),
        ("one digit", "9".to_string()),
        ("one letter in ARN form", state::project_arn(REGION, "a")),
    ];

    for (operation, request) in PROJECT_ADDRESSING_OPERATIONS {
        for (row, name) in &under_the_floor {
            let case = format!("{operation} with {row}");
            let (status, answer) = call(&router, operation, request(name)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {answer}"
            );
            assert_eq!(
                error_type(&answer),
                "InvalidInputException",
                "case {case:?}: expected InvalidInputException, got {answer}"
            );
            assert_eq!(
                message(&answer),
                state::project_name_too_short_message(),
                "case {case:?}: expected CodeBuild's too-short sentence, got {:?}",
                message(&answer)
            );
        }
    }
}

/// RULE: the character clause of the same rule — a name the model's `ProjectName` pattern
/// says is written with characters a project name is not, whether a character outside the set
/// it allows or a leading character outside the narrower set it allows first — is no project
/// name, so every operation that takes a project by a plain-string identifier refuses it with
/// CodeBuild's character sentence, ahead of any lookup. The rows span the classes of
/// character the pattern excludes, and both of its clauses.
#[tokio::test]
async fn every_project_addressing_operation_refuses_an_unwritable_name() {
    let router = emulator();

    let unwritable = [
        ("a dot", "-z."),
        ("a dot after one letter", "a."),
        ("a slash", "a/b"),
        ("a space", "not a name"),
        ("a colon", "name:one"),
        ("a leading dash", "-z"),
        ("a leading underscore", "_z"),
    ];

    for (operation, request) in PROJECT_ADDRESSING_OPERATIONS {
        for (row, name) in unwritable {
            assert_refused(
                &router,
                &format!("{operation} with {row}"),
                operation,
                request(name),
                state::INVALID_PROJECT_NAME_MESSAGE,
            )
            .await;
        }
    }
}

/// RULE: the other side of the same floor — a name AT the floor or above it is a name a
/// project could hold, so each operation answers it as it answers a project this account does
/// not hold rather than refusing it for its length. The rows take the floor itself, one above
/// it, and a name far longer than a project name may be (another clause's question, not this
/// one's).
#[tokio::test]
async fn a_name_at_or_above_the_floor_keeps_each_operations_absent_answer() {
    let router = emulator();

    let long_enough = [
        ("at the floor", "ab".to_string()),
        ("one above the floor", "abc".to_string()),
        ("longer than a project name may be", "p".repeat(300)),
    ];

    for (operation, request) in PROJECT_ADDRESSING_OPERATIONS {
        for (row, name) in &long_enough {
            let case = format!("{operation} with {row}");
            let (status, answer) = call(&router, operation, request(name)).await;
            assert_ne!(
                message(&answer),
                state::project_name_too_short_message(),
                "case {case:?}: a name at or above the floor must not be refused for its \
                 length, got {status} with {answer}"
            );
            assert_ne!(
                message(&answer),
                state::EMPTY_PROJECT_NAME_MESSAGE,
                "case {case:?}: a name that is not empty must not be refused as empty, got \
                 {status} with {answer}"
            );
        }
    }
}

/// RULE: the empty value is the same rule's other end: a member that carries a project name
/// states CodeBuild's own sentence for an empty one, whichever layer saw it — the model's
/// `@length(min: 1)` on those members is what refuses it, and the sentence is the project
/// name's rather than a length clause naming the member.
#[tokio::test]
async fn an_empty_project_name_states_codebuilds_own_sentence() {
    let router = emulator();

    for (operation, request) in PROJECT_ADDRESSING_OPERATIONS {
        let case = format!("{operation} with the empty name");
        assert_refused(
            &router,
            &case,
            operation,
            request(""),
            state::EMPTY_PROJECT_NAME_MESSAGE,
        )
        .await;
    }
}
