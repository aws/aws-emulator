// SPDX-License-Identifier: CC0-1.0

//! Which VERDICT this service reaches for a request at the edges of what it accepts, end to
//! end over the awsQuery wire.
//!
//! One rule per case, each about what the service ANSWERS rather than about one recorded
//! value:
//!
//! * **`DescribeChangeSet` refuses no `NextToken`.** A token this read issued resumes the
//!   walk it was minted for, and a value that names no position of that walk — whatever
//!   makes it unplaceable, including one past the member's own modelled maximum — is
//!   answered with the FIRST page of the change set's changes rather than failing the read.
//! * **A service role has to be one some IAM role could carry.** Every operation that takes
//!   a `RoleARN` refuses a value no role of any account could be named by — the resource
//!   type, the account segment and IAM's own bound on a role NAME all decide that — with
//!   HTTP 400 `ValidationError` and the sentence that quotes the submitted ARN, writing
//!   nothing; a well-formed role ARN is resolved against the account's records as before.
//! * **A registry ARN addresses one Region.** `DescribeType` reads the Region out of the ARN
//!   it is handed before any lookup and refuses an ARN that does not address the Region the
//!   request was served in with the registry's own `CFNRegistryException` (400), naming the
//!   ARN and the two Regions, instead of reporting the extension as missing.
//! * **A refusal about a VERSION names the version.** A request that identifies an extension
//!   the registry holds and names a version it does not hold is refused `404
//!   TypeNotFoundException` naming the version and the extension separately, over both
//!   operations that select a version of a registration.
//! * **A handler progress report is resolved by its `BearerToken` first.** A report under a
//!   token that names no invocation is refused about the token whatever else the report
//!   carries — a `StatusMessage` past its own declared bound included — and a report whose
//!   token names an invocation is held to every member's bound as before.
//! * **A stop of a stack-set operation already stopped is a stop already made.** It is
//!   answered and leaves the record alone; only an operation that concluded its own work is
//!   refused `InvalidOperationException`.
//! * **The administration role a stack-set deployment runs as is the one IN FORCE.** The
//!   default role this service fills in is not reported missing however the request stated
//!   it; a role of the caller's own that the account holds no record of fails every target
//!   of the deployment, naming the role that account should hold.
//!
//! Each table spans the class its rule generalises over rather than the one recorded input,
//! and no case waits on the wall clock: what the clock owes is made due in the store and
//! materialised by an ordinary read (`change_set_lifecycle::settle_the_store`), or seeded as
//! the status the case is about.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_cloudformation_cloudformation::state::handler_progress::{
    operation_status as handler_status, StoredHandlerInvocation,
};
use service_com_amazonaws_cloudformation_cloudformation::state::registry::{
    arn_does_not_match_region, public_type_arn, registry_type, type_arn, type_version_arn,
    StoredExtension, StoredTypeVersion,
};
use service_com_amazonaws_cloudformation_cloudformation::state::stack_sets::{
    operation_action, operation_status, PendingOperationOutcome, StoredStackSet,
    StoredStackSetOperation,
};
use service_com_amazonaws_cloudformation_cloudformation::state::{encode_next_token, PageOf};
use service_com_amazonaws_cloudformation_cloudformation::state::{unassumable_role, PAGE_SIZE};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_creating_change_set, settle_the_store};
use crate::harness::{
    call, member, refusal, router_with_engine, store, xml_text, xml_texts, REGION,
    SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};

/// This emulator's own account, which the stack-set rows deploy into.
const ACCOUNT_ID: &str = "000000000000";

/// This service's wire code for a request it refuses on input grounds.
const VALIDATION_ERROR: &str = "ValidationError";

/// Another Region, for the ARNs that address a registry this request does not read.
const OTHER_REGION: &str = "us-west-2";

/// The modelled maximum of `DescribeChangeSetInput$NextToken`
/// (`smithy_query(query="operation", operation="DescribeChangeSet")`: `NextToken` is
/// `@length(1..1024)`): a value AT a bound satisfies it, so such a value reaches the read.
const NEXT_TOKEN_MAX: usize = 1024;

/// A template declaring `count` `AWS::CloudFormation::WaitConditionHandle`s — the type
/// CloudFormation serves itself, so a change set over it needs no other service.
fn handles(count: usize) -> String {
    let declared: Vec<String> = (0..count)
        .map(|index| format!(r#""Handle{index}":{{"Type":"AWS::CloudFormation::WaitConditionHandle"}}"#))
        .collect();
    format!(r#"{{"Resources":{{{}}}}}"#, declared.join(","))
}

/// One `DescribeChangeSet` call, with the `NextToken` a case presents.
async fn describe_changes(
    router: &MultiServiceRouter,
    stack: &str,
    change_set: &str,
    token: Option<&str>,
) -> (u16, String) {
    let mut members = vec![
        member("ChangeSetName", change_set),
        member("StackName", stack),
    ];
    if let Some(token) = token {
        members.push(member("NextToken", token));
    }
    call(router, "DescribeChangeSet", &members).await
}

#[tokio::test]
async fn a_change_set_read_resumes_its_own_token_and_starts_over_for_any_other_value() {
    let (router, engine) = router_with_engine();
    let stack = "paged-plan";
    let change_set = "paged-set";
    // One change more than a page carries, so the read really hands out a token.
    let changes = PAGE_SIZE + 1;
    let (code, body) =
        create_creating_change_set(&router, stack, change_set, &handles(changes)).await;
    assert_eq!(
        code, 200,
        "the change set the pages are read from must be created, got {code} {body}"
    );
    settle_the_store(&router, &engine).await;

    // The first page, and the token it hands out.
    let (code, first) = describe_changes(&router, stack, change_set, None).await;
    assert_eq!(code, 200, "the first page must be served, got {code} {first}");
    assert_eq!(
        xml_texts(&first, "LogicalResourceId").len(),
        PAGE_SIZE,
        "case \"no token\": expected a whole page of {PAGE_SIZE} changes, got {}",
        xml_texts(&first, "LogicalResourceId").len()
    );
    let issued = xml_text(&first, "NextToken")
        .expect("a change set with more changes than one page carries hands out a token");

    // The token this read issued resumes the walk it was minted for: the one change past the
    // first page.
    let (code, resumed) = describe_changes(&router, stack, change_set, Some(&issued)).await;
    assert_eq!(code, 200, "the resumed page must be served, got {code} {resumed}");
    assert_eq!(
        xml_texts(&resumed, "LogicalResourceId").len(),
        changes - PAGE_SIZE,
        "case \"the read's own token\": expected the changes past the first page, got {resumed}"
    );

    // Every way a value can name no position of this walk: as long as the bound allows, one
    // character, a value that is not a cursor at all, a cursor of another collection, and —
    // because this read does not hold the member to its declared bound either — values past
    // that bound. Each is answered with the first page rather than refused.
    let at_the_bound = "q".repeat(NEXT_TOKEN_MAX);
    let past_the_bound = "q".repeat(NEXT_TOKEN_MAX + 1);
    let far_past_the_bound = "q".repeat(NEXT_TOKEN_MAX * 4);
    let another_collection = encode_next_token(PageOf::ChangeSetHooks, 0);
    for (case, presented) in [
        ("a value as long as the bound allows", at_the_bound.as_str()),
        ("a value of one character", "q"),
        ("a value that is no cursor", "not-a-token-we-issued"),
        ("a cursor of another collection", another_collection.as_str()),
        (
            "a value one character past the bound",
            past_the_bound.as_str(),
        ),
        (
            "a value far past the bound",
            far_past_the_bound.as_str(),
        ),
    ] {
        let (code, body) = describe_changes(&router, stack, change_set, Some(presented)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the read to be served, got {code} {body}"
        );
        let reported = xml_texts(&body, "LogicalResourceId");
        assert_eq!(
            reported.len(),
            PAGE_SIZE,
            "case {case:?}: expected the first page of {PAGE_SIZE} changes, got {} in {body}",
            reported.len()
        );
        assert_eq!(
            reported.first().map(String::as_str),
            xml_texts(&first, "LogicalResourceId")
                .first()
                .map(String::as_str),
            "case {case:?}: expected the page the read starts at, got {reported:?}"
        );
    }
}

/// How many characters IAM admits in a role NAME (`roleNameType` is `@length(1..64)`), which
/// is what makes a longer one a name no role could carry.
const ROLE_NAME_MAX: usize = 64;

/// One `role/` ARN of this emulator's own account carrying `name`.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::000000000000:role/{name}")
}

/// The template the role rows deploy, which never reaches a deployment: the role is resolved
/// before anything is written.
const PLAIN_TEMPLATE: &str =
    r#"{"Resources":{"Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

#[tokio::test]
async fn every_operation_taking_a_service_role_refuses_an_arn_no_role_could_carry() {
    let (router, _engine) = router_with_engine();
    let (code, body) = call(
        &router,
        "CreateStack",
        &[
            member("StackName", "role-judged"),
            member("TemplateBody", PLAIN_TEMPLATE),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "the stack the later operations name must be created, got {code} {body}"
    );

    // The rows differ along what makes the value one no role carries: the resource type it
    // names, the envelope, and the width and characters of the role name.
    let past_the_name_bound = role_arn(&"r".repeat(ROLE_NAME_MAX + 1));
    let padded_far_past_the_bound = role_arn(&"p".repeat(2_000));
    let refused: Vec<(&str, String)> = vec![
        (
            "no ARN at all, within the member's own bound",
            "not-an-arn-of-any-kind-at-all".to_string(),
        ),
        (
            "an ARN of another service",
            "arn:aws:sts::000000000000:role/a-role".to_string(),
        ),
        (
            "an ARN carrying a Region",
            "arn:aws:iam:us-east-1:000000000000:role/a-role".to_string(),
        ),
        (
            "an ARN naming a user rather than a role",
            "arn:aws:iam::000000000000:user/a-user".to_string(),
        ),
        ("a name one character past IAM's bound", past_the_name_bound),
        ("a name padded far past IAM's bound", padded_far_past_the_bound),
        (
            "a name carrying a character IAM does not admit",
            role_arn("a role"),
        ),
    ];

    for (case, arn) in &refused {
        // Every operation that takes a `RoleARN` answers the same way.
        let calls: Vec<(&str, Vec<(String, String)>)> = vec![
            (
                "CreateStack",
                vec![
                    member("StackName", "role-refused"),
                    member("TemplateBody", PLAIN_TEMPLATE),
                    member("RoleARN", arn),
                ],
            ),
            (
                "UpdateStack",
                vec![
                    member("StackName", "role-judged"),
                    member("TemplateBody", PLAIN_TEMPLATE),
                    member("RoleARN", arn),
                ],
            ),
            (
                "CreateChangeSet",
                vec![
                    member("StackName", "role-judged"),
                    member("ChangeSetName", "role-refused-set"),
                    member("TemplateBody", PLAIN_TEMPLATE),
                    member("RoleARN", arn),
                ],
            ),
            (
                "DeleteStack",
                vec![
                    member("StackName", "role-judged"),
                    member("RoleARN", arn),
                ],
            ),
        ];
        for (action, members) in calls {
            let (code, body) = call(&router, action, &members).await;
            assert_eq!(
                code, 400,
                "case {case:?} at {action}: expected the call refused with 400, got {code} \
                 {body}"
            );
            let answered = refusal(&body);
            let expected = (VALIDATION_ERROR.to_string(), unassumable_role(arn));
            assert_eq!(
                answered, expected,
                "case {case:?} at {action}: expected {expected:?}, got {answered:?}"
            );
        }
        // Nothing was written: the stack the refused calls named is still there, and the
        // name a refused create used holds no stack.
        let (code, body) = call(
            &router,
            "DescribeStacks",
            &[member("StackName", "role-refused")],
        )
        .await;
        assert_eq!(
            code, 400,
            "case {case:?}: a refused create must leave no stack, got {code} {body}"
        );
    }

    // The complement: a value some role could carry reaches the account's records, and this
    // account holds no record of it, so the call goes ahead.
    let admitted = role_arn(&"r".repeat(ROLE_NAME_MAX));
    let (code, body) = call(
        &router,
        "CreateStack",
        &[
            member("StackName", "role-admitted"),
            member("TemplateBody", PLAIN_TEMPLATE),
            member("RoleARN", &admitted),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case \"a name at IAM's bound\": expected the call served, got {code} {body}"
    );
}

/// The private registration the registry rows are read against, and the version it holds.
const SEEDED_RESOURCE: &str = "Boundary::Sample::Resource";
const SEEDED_MODULE: &str = "Boundary::Sample::Thing::MODULE";
const SEEDED_VERSION: &str = "00000001";

/// The version id no seeded record holds.
const UNHELD_VERSION: &str = "99999999";

/// One private registration of `region` holding one version in active use.
fn registration(region: &str, type_kind: &str, type_name: &str) -> StoredExtension {
    let mut extension = StoredExtension::new(region, type_kind, type_name);
    let arn = extension.arn.clone();
    extension.default_version_id = Some(SEEDED_VERSION.to_string());
    extension.versions = vec![StoredTypeVersion::new(
        &arn,
        SEEDED_VERSION,
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000),
    )];
    extension
}

/// A router over a registry holding the two seeded registrations, in this Region and in
/// another.
fn router_with_registry() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (router, engine) = router_with_engine();
    {
        let state = store(&engine);
        state.lock().extensions = vec![
            registration(REGION, registry_type::RESOURCE, SEEDED_RESOURCE),
            registration(REGION, registry_type::MODULE, SEEDED_MODULE),
            registration(OTHER_REGION, registry_type::RESOURCE, SEEDED_RESOURCE),
        ];
    }
    (router, engine)
}

#[tokio::test]
async fn a_registry_arn_that_does_not_address_this_region_is_refused_by_the_registry() {
    let (router, _engine) = router_with_registry();

    // The rows differ along which Region the ARN carries and which namespace it is in: a
    // record another Region really holds, a record this Region holds under another Region's
    // ARN, a Region no partition serves, and a public extension's account-less ARN.
    let padded_name = format!("Exampleco::Edge::{}", "w".repeat(60));
    let rows: Vec<(&str, String)> = vec![
        (
            "the ARN of a record another Region's registry holds",
            type_arn(OTHER_REGION, registry_type::RESOURCE, SEEDED_RESOURCE),
        ),
        (
            "another Region's ARN of a module",
            type_arn(OTHER_REGION, registry_type::MODULE, SEEDED_MODULE),
        ),
        (
            "an ARN carrying a Region no partition serves",
            type_arn("nowhere", registry_type::RESOURCE, &padded_name),
        ),
        (
            "a public extension's ARN of another Region",
            public_type_arn(OTHER_REGION, registry_type::RESOURCE, "AWS::S3::Bucket"),
        ),
    ];
    for (case, arn) in &rows {
        let (code, body) = call(&router, "DescribeType", &[member("Arn", arn)]).await;
        assert_eq!(
            code, 400,
            "case {case:?}: expected the registry's own refusal with 400, got {code} {body}"
        );
        let answered = refusal(&body);
        let expected = (
            "CFNRegistryException".to_string(),
            arn_does_not_match_region(arn, REGION, REGION),
        );
        assert_eq!(
            answered, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
    }

    // The complement: the same read, with the ARN of this Region's own record, resolves it.
    let here = type_arn(REGION, registry_type::RESOURCE, SEEDED_RESOURCE);
    let (code, body) = call(&router, "DescribeType", &[member("Arn", &here)]).await;
    assert_eq!(
        code, 200,
        "case \"this Region's own ARN\": expected the extension described, got {code} {body}"
    );
    assert_eq!(
        xml_text(&body, "TypeName").as_deref(),
        Some(SEEDED_RESOURCE),
        "case \"this Region's own ARN\": expected the seeded record, got {body}"
    );
}

/// The sentence a refusal about a VERSION of an extension the registry holds states.
fn version_not_found(version_id: &str, type_name: &str) -> String {
    format!("The version '{version_id}' of Resource Type {type_name} cannot be found.")
}

/// One row of the version table: the request, the operation that makes it, and the extension
/// the refusal has to name.
struct VersionRow {
    case: &'static str,
    action: &'static str,
    members: Vec<(String, String)>,
    type_name: &'static str,
}

#[tokio::test]
async fn a_version_a_registration_does_not_hold_is_refused_about_the_version() {
    let (router, _engine) = router_with_registry();

    // The rows differ along the operation that selects the version, the kind of the
    // registration and the way the request addresses it.
    let resource_arn = type_arn(REGION, registry_type::RESOURCE, SEEDED_RESOURCE);
    let rows: Vec<VersionRow> = vec![
        VersionRow {
            case: "a module addressed by kind and name",
            action: "SetTypeDefaultVersion",
            members: vec![
                member("Type", registry_type::MODULE),
                member("TypeName", SEEDED_MODULE),
                member("VersionId", UNHELD_VERSION),
            ],
            type_name: SEEDED_MODULE,
        },
        VersionRow {
            case: "a resource addressed by kind and name",
            action: "SetTypeDefaultVersion",
            members: vec![
                member("Type", registry_type::RESOURCE),
                member("TypeName", SEEDED_RESOURCE),
                member("VersionId", UNHELD_VERSION),
            ],
            type_name: SEEDED_RESOURCE,
        },
        VersionRow {
            case: "a resource addressed by an extension-version ARN",
            action: "SetTypeDefaultVersion",
            members: vec![member(
                "Arn",
                &type_version_arn(&resource_arn, UNHELD_VERSION),
            )],
            type_name: SEEDED_RESOURCE,
        },
        VersionRow {
            case: "a deregistration of a version the record does not hold",
            action: "DeregisterType",
            members: vec![
                member("Type", registry_type::RESOURCE),
                member("TypeName", SEEDED_RESOURCE),
                member("VersionId", UNHELD_VERSION),
            ],
            type_name: SEEDED_RESOURCE,
        },
    ];
    for row in rows {
        let (case, action) = (row.case, row.action);
        let (code, body) = call(&router, action, &row.members).await;
        assert_eq!(
            code, 404,
            "case {case:?} at {action}: expected the modelled 404, got {code} {body}"
        );
        let answered = refusal(&body);
        let expected = (
            "TypeNotFoundException".to_string(),
            version_not_found(UNHELD_VERSION, row.type_name),
        );
        assert_eq!(
            answered, expected,
            "case {case:?} at {action}: expected {expected:?}, got {answered:?}"
        );
    }
}

/// The modelled maximum of `RecordHandlerProgressInput$StatusMessage`
/// (`smithy_query(query="operation", operation="RecordHandlerProgress")`: `@length(0..1024)`).
const STATUS_MESSAGE_MAX: usize = 1024;

/// The modelled maximum of `RecordHandlerProgressInput$BearerToken`, which targets
/// `ClientToken` (`@length(1..128)`).
const BEARER_TOKEN_MAX: usize = 128;

/// One `RecordHandlerProgress` call under `token`, carrying `status_message` where a case
/// states one.
async fn report(
    router: &MultiServiceRouter,
    token: &str,
    status_message: Option<&str>,
) -> (u16, String) {
    let mut members = vec![
        member("BearerToken", token),
        member("OperationStatus", handler_status::IN_PROGRESS),
    ];
    if let Some(status_message) = status_message {
        members.push(member("StatusMessage", status_message));
    }
    call(router, "RecordHandlerProgress", &members).await
}

#[tokio::test]
async fn a_report_under_a_token_that_names_no_invocation_is_refused_about_the_token() {
    let (router, engine) = router_with_engine();
    // The one invocation this store holds, for the complement below.
    let held_token = "a-held-invocation-token";
    store(&engine)
        .lock()
        .record_handler_invocation(StoredHandlerInvocation::new(
            REGION,
            held_token,
            handler_status::PENDING,
        ));

    // A token no invocation of this Region is addressed by — the recorded shape of one is a
    // hex string at the member's own bound, and a report arrives under whatever its caller
    // was issued, so the rows differ in the token's own width too.
    let long_token = "a4".repeat(64);
    let at_the_bound = "t".repeat(BEARER_TOKEN_MAX);
    let past_the_message_bound = "s".repeat(STATUS_MESSAGE_MAX + 1);
    let far_past_the_message_bound = "s".repeat(STATUS_MESSAGE_MAX * 4);
    let at_the_message_bound = "s".repeat(STATUS_MESSAGE_MAX);
    for (case, token) in [
        ("a token of one character", "t"),
        ("a token no invocation carries", "not-a-token-we-issued"),
        ("a token as wide as a recorded one", long_token.as_str()),
        ("a token at the member's bound", at_the_bound.as_str()),
    ] {
        // Whatever the report says about itself, the refusal is about the token: a status
        // message past its own declared bound, one far past it, one at it, and none at all.
        for (message_case, status_message) in [
            ("no status message", None),
            ("a status message at its bound", Some(at_the_message_bound.as_str())),
            (
                "a status message one character past its bound",
                Some(past_the_message_bound.as_str()),
            ),
            (
                "a status message far past its bound",
                Some(far_past_the_message_bound.as_str()),
            ),
        ] {
            let (code, body) = report(&router, token, status_message).await;
            assert_eq!(
                code, 400,
                "case {case:?} with {message_case:?}: expected the report refused with 400, \
                 got {code} {body}"
            );
            let answered = refusal(&body);
            let expected = (
                VALIDATION_ERROR.to_string(),
                format!("BearerToken '{token}' is invalid"),
            );
            assert_eq!(
                answered, expected,
                "case {case:?} with {message_case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    // The complement: a report whose token DOES name an invocation is held to every member's
    // own bound, so the status message past that bound is what refuses it there.
    let (code, body) = report(&router, held_token, Some(&past_the_message_bound)).await;
    assert_eq!(
        code, 400,
        "case \"a held token, with an over-long status message\": expected 400, got {code} \
         {body}"
    );
    let message = xml_text(&body, "Message").unwrap_or_default();
    assert!(
        message.contains("statusMessage")
            && message.contains(&format!("less than or equal to {STATUS_MESSAGE_MAX}")),
        "case \"a held token, with an over-long status message\": expected the member's own \
         bound stated, got {message:?}"
    );
    // ...and one within every bound is accepted.
    let (code, body) = report(&router, held_token, Some(&at_the_message_bound)).await;
    assert_eq!(
        code, 200,
        "case \"a held token, within every bound\": expected the report accepted, got {code} \
         {body}"
    );

    // The token's OWN declared bound comes first of all: a value the member does not admit is
    // no token to resolve, so the clause about THAT member is what refuses the report —
    // whatever else it carries.
    let past_the_token_bound = "t".repeat(BEARER_TOKEN_MAX + 1);
    for (case, status_message) in [
        ("with no status message", None),
        (
            "with a status message past its own bound too",
            Some(past_the_message_bound.as_str()),
        ),
    ] {
        let (code, body) = report(&router, &past_the_token_bound, status_message).await;
        assert_eq!(
            code, 400,
            "case \"a token past its own bound\" {case:?}: expected 400, got {code} {body}"
        );
        let message = xml_text(&body, "Message").unwrap_or_default();
        assert!(
            message.contains("bearerToken")
                && message.contains(&format!("less than or equal to {BEARER_TOKEN_MAX}")),
            "case \"a token past its own bound\" {case:?}: expected the member's own bound \
             stated, got {message:?}"
        );
    }
}

/// The administration role a self-managed stack set runs as when the request names none,
/// which this service fills in: `AWSCloudFormationStackSetAdministrationRole` in this
/// account.
const DEFAULT_ADMINISTRATION_ROLE_ARN: &str =
    "arn:aws:iam::000000000000:role/AWSCloudFormationStackSetAdministrationRole";

/// A role of the caller's OWN, in this account, that nothing creates: the complement the
/// administration-role rule is about.
const UNHELD_ADMINISTRATION_ROLE_ARN: &str =
    "arn:aws:iam::000000000000:role/FleetAdministratorNothingCreated";

/// The `StackInstanceStatus` of one stack instance, polled until the deployment the rollout
/// started has concluded or `SETTLE_DEADLINE` has passed.
///
/// The conclusion is owed by the clock, so what this waits for is the CONDITION — a status
/// that is not the one a target carries while its deployment is still in flight.
async fn settled_instance(
    router: &MultiServiceRouter,
    case: &str,
    stack_set: &str,
    account: &str,
    region: &str,
) -> (String, Option<String>) {
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = call(
            router,
            "DescribeStackInstance",
            &[
                member("StackSetName", stack_set),
                member("StackInstanceAccount", account),
                member("StackInstanceRegion", region),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the instance to be described, got {code} {body}"
        );
        let detailed = xml_text(&body, "DetailedStatus").unwrap_or_default();
        if detailed != "PENDING" && detailed != "RUNNING" {
            return (detailed, xml_text(&body, "StatusReason"));
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the deployment of {account}/{region} to conclude, last \
             reported {body}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn the_administration_role_a_deployment_runs_as_is_the_one_in_force() {
    let (router, _engine) = router_with_engine();
    // The rows differ along how the request states the administration role in force: not at
    // all (this service fills in the documented default), as the default's own ARN, and as a
    // role of the caller's own that this account holds no record of. The role in force is the
    // same role in the first two, so the deployment answers the same way for both; only a
    // role the caller asserted and the account does not hold fails its targets.
    let rows: Vec<(&str, &str, Option<&str>, bool)> = vec![
        ("no administration role named", "fleet-default", None, true),
        (
            "the default administration role named by its own ARN",
            "fleet-named-default",
            Some(DEFAULT_ADMINISTRATION_ROLE_ARN),
            true,
        ),
        (
            "a role of the caller's own this account does not hold",
            "fleet-unheld",
            Some(UNHELD_ADMINISTRATION_ROLE_ARN),
            false,
        ),
    ];
    for (case, stack_set, administration_role_arn, deploys) in rows {
        let mut members = vec![
            member("StackSetName", stack_set),
            member("TemplateBody", PLAIN_TEMPLATE),
        ];
        if let Some(arn) = administration_role_arn {
            members.push(member("AdministrationRoleARN", arn));
        }
        let (code, body) = call(&router, "CreateStackSet", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the StackSet to be created, got {code} {body}"
        );
        let (code, body) = call(
            &router,
            "CreateStackInstances",
            &[
                member("StackSetName", stack_set),
                member("Accounts.member.1", ACCOUNT_ID),
                member("Regions.member.1", REGION),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the deployment to be accepted, got {code} {body}"
        );

        let (detailed, reason) =
            settled_instance(&router, case, stack_set, ACCOUNT_ID, REGION).await;
        if deploys {
            assert_eq!(
                detailed, "SUCCEEDED",
                "case {case:?}: expected the deployment to succeed, got {detailed} {reason:?}"
            );
            continue;
        }
        assert_eq!(
            detailed, "FAILED",
            "case {case:?}: expected the deployment to fail for the role, got {detailed}"
        );
        assert_eq!(
            reason.as_deref(),
            Some(
                "Account 000000000000 should have 'FleetAdministratorNothingCreated' role with \
                 trust relationship to CloudFormation service."
            ),
            "case {case:?}: expected the role the account should hold to be named, got {reason:?}"
        );
    }
}

/// One `StopStackSetOperation` call.
async fn stop(
    router: &MultiServiceRouter,
    stack_set: &str,
    operation_id: &str,
) -> (u16, String) {
    call(
        router,
        "StopStackSetOperation",
        &[
            member("StackSetName", stack_set),
            member("OperationId", operation_id),
        ],
    )
    .await
}

/// The `Status` `DescribeStackSetOperation` reports for one operation.
async fn operation_status_of(
    router: &MultiServiceRouter,
    stack_set: &str,
    operation_id: &str,
) -> Option<String> {
    let (code, body) = call(
        router,
        "DescribeStackSetOperation",
        &[
            member("StackSetName", stack_set),
            member("OperationId", operation_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "the operation {operation_id} of {stack_set} must be describable, got {code} {body}"
    );
    xml_text(&body, "Status")
}

#[tokio::test]
async fn a_stop_of_an_operation_already_stopped_is_answered_and_changes_nothing() {
    let (router, engine) = router_with_engine();
    let now = SystemTime::now();
    // Three operations, one per answer a stop can reach: one the caller has already stopped,
    // one still running, and one that concluded its own work.
    let stack_set = "stopped-fleet";
    {
        let state = store(&engine);
        let mut held = state.lock();
        let mut record = StoredStackSet::new(stack_set, REGION);
        for (operation_id, status) in [
            ("operation-stopped", operation_status::STOPPED),
            ("operation-succeeded", operation_status::SUCCEEDED),
        ] {
            let mut operation =
                StoredStackSetOperation::running(operation_id, operation_action::CREATE, now);
            operation.status = status.to_string();
            operation.pending = None;
            operation.end = Some(now);
            record.record_operation(operation);
        }
        let mut running =
            StoredStackSetOperation::running("operation-running", operation_action::CREATE, now);
        running.pending = Some(PendingOperationOutcome {
            status: operation_status::SUCCEEDED.to_string(),
            status_reason: None,
            failed_stack_instances_count: Some(0),
            // Far enough out that nothing this case does reaches it.
            due_at: now + Duration::from_secs(600),
        });
        record.record_operation(running);
        held.record_stack_set(record);
    }

    // The operation the caller already stopped: the stop asks for the status it already
    // holds, so it is answered and the record keeps that status.
    let (code, body) = stop(&router, stack_set, "operation-stopped").await;
    assert_eq!(
        code, 200,
        "case \"an operation already stopped\": expected the stop answered, got {code} {body}"
    );
    assert!(
        xml_text(&body, "Code").is_none(),
        "case \"an operation already stopped\": expected no error code, got {body}"
    );
    let reported = operation_status_of(&router, stack_set, "operation-stopped").await;
    assert_eq!(
        reported.as_deref(),
        Some(operation_status::STOPPED),
        "case \"an operation already stopped\": expected the status left alone, got {reported:?}"
    );

    // An operation that concluded its own work cannot be stopped.
    let (code, body) = stop(&router, stack_set, "operation-succeeded").await;
    assert_eq!(
        code, 400,
        "case \"an operation that completed\": expected the stop refused, got {code} {body}"
    );
    let answered = refusal(&body);
    let expected = (
        "InvalidOperationException".to_string(),
        format!(
            "Cannot Stop since Operation is in {}",
            operation_status::SUCCEEDED
        ),
    );
    assert_eq!(
        answered, expected,
        "case \"an operation that completed\": expected {expected:?}, got {answered:?}"
    );

    // A running operation is stopped, and the same call repeated is answered again: stopping
    // what is already being stopped is the stop already made.
    for case in ["the first stop", "the stop repeated"] {
        let (code, body) = stop(&router, stack_set, "operation-running").await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the stop answered, got {code} {body}"
        );
        let reported = operation_status_of(&router, stack_set, "operation-running").await;
        assert_eq!(
            reported.as_deref(),
            Some(operation_status::STOPPING),
            "case {case:?}: expected the operation stopping, got {reported:?}"
        );
    }
}
