// SPDX-License-Identifier: CC0-1.0

//! The ORDER a constraint-violation refusal of this service states things in, and the one
//! clause that states no value at all, end to end over the wire.
//!
//! Every case builds the production `MultiServiceRouter`, mounts this service on one shared
//! engine and dispatches real `restJson1` requests — the same path a socket-served SDK
//! request takes — so what is pinned is the HTTP behaviour, not a handler called directly.
//!
//! `tests/all/boundary_refusal_wording.rs` owns the clause itself (the member path, the
//! requirement, the `@pattern` quoted without its whole-value anchors, and the value left
//! out). The rules here are about what that suite's clauses do not decide, each asserted over
//! a SET of inputs rather than one request:
//!
//! * an enumerated type's admissible values are listed in the order the front door's own table
//!   over those values is walked — a property of the TYPE, so one type is listed alike in every
//!   operation and whichever binding carried the value — and not in the order the generated
//!   schema presents them in, which is ascending;
//! * a member whose value broke BOTH the expression it had to match and a bound on its length
//!   is stated with the CEILING first and the FLOOR last: a value past its ceiling is stated
//!   as too long before it is read against the expression, while a value under its floor
//!   carries too little for the expression to measure, so the expression is stated ahead of
//!   the floor;
//! * a `@required` member the request did not carry has no value to leave out, so its clause
//!   carries no value segment at all — in particular it never writes the word `null` where a
//!   value would go, which a reader taking what follows `Value ` as the offending value would
//!   read as a value the caller never sent.
//!
//! Nothing here waits: the emulator's clock is STOPPED by the harness.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_backupexternal_backupexternal::ops::types::{
    AGENT_PLATFORM_VALUES, DISK_TYPE_VALUES, RESOURCE_TARGET_TYPE_VALUES,
};
use service_com_amazonaws_backupexternal_backupexternal::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::validation_envelope::refusal;

/// The Region the caller's SigV4 credential scope names.
const REGION: &str = "us-east-2";

/// `NextToken`'s published maximum length (`@length(1, 5000)`,
/// `smithy_query(query="operation",operation="ListAppliances")`).
const NEXT_TOKEN_MAX_LENGTH: usize = 5000;

/// `ResourceName`'s published maximum length (`@length(0, 64)`,
/// `smithy_query(query="operation",operation="UpdateResourceTarget")`).
const RESOURCE_NAME_MAX_LENGTH: usize = 64;

/// `ResourceProviderArn`'s published maximum length (`@length(max: 256)`,
/// `smithy_query(query="operation",operation="ListResourceTargets")`).
const RESOURCE_PROVIDER_ARN_MAX_LENGTH: usize = 256;

/// `ApplianceArn`'s published maximum length (`@length(max: 256)`,
/// `smithy_query(query="operation",operation="ListResourceProviders")`).
const APPLIANCE_ARN_MAX_LENGTH: usize = 256;

/// `SecretConfigurationArn`'s published maximum length (`@length(1, 1024)`,
/// `smithy_query(query="operation",operation="UpdateResourceProvider")`).
const SECRET_CONFIGURATION_ARN_MAX_LENGTH: usize = 1024;

/// The order this service lists `AgentPlatform`'s admissible values in.
///
/// Neither the order the model declares them in — `WINDOWS, LINUX_RPM, LINUX_SUSE_RPM,
/// LINUX_DEB, LINUX_SCRIPT` (`smithy_query(query="shape",shape="AgentPlatform")`) — nor the
/// ascending one: the last two values share a bucket of the table the front door holds the
/// set in, and a shared bucket is read from the value pushed onto it last, so `LINUX_SCRIPT`
/// is listed before `LINUX_DEB`.
const AGENT_PLATFORM_LISTED: &[&str] = &[
    "WINDOWS",
    "LINUX_RPM",
    "LINUX_SUSE_RPM",
    "LINUX_SCRIPT",
    "LINUX_DEB",
];

/// The order this service lists `DiskType`'s admissible values in
/// (`smithy_query(query="shape",shape="DiskType")` declares `DATA | METADATA`).
const DISK_TYPE_LISTED: &[&str] = &["DATA", "METADATA"];

/// The order this service lists `ResourceTargetType`'s admissible values in
/// (`smithy_query(query="shape",shape="ResourceTargetType")` declares them ascending).
const RESOURCE_TARGET_TYPE_LISTED: &[&str] = &[
    "VMWARE_VM",
    "SERVER_FILESYSTEM",
    "NAS_FILESYSTEM",
    "MSSQL_DATABASE",
    "ORACLEDB_DATABASE",
];

/// An appliance ARN of the modelled form. Every case below is refused for the VALUE of
/// another member, so no appliance is ever looked up.
fn appliance_arn() -> String {
    format!(
        "arn:aws:backup-external:{REGION}:{}:appliance:00000000-0000-4000-8000-000000000000",
        ::engine::emulator_account_id()
    )
}

/// A node ARN of the modelled form, for the same reason.
fn node_arn() -> String {
    format!(
        "arn:aws:backup-external:{REGION}:{}:appliance-node:11111111-0000-4000-8000-111111111111",
        ::engine::emulator_account_id()
    )
}

/// A resource-target ARN of the modelled form (`…:resource-target:[a-z0-9-]{1,30}/[a-z0-9]{1,36}`).
fn resource_target_arn() -> String {
    format!(
        "arn:aws:backup-external:{REGION}:{}:resource-target:vmware-vm/abc123",
        ::engine::emulator_account_id()
    )
}

/// A resource-provider ARN of the modelled form
/// (`…:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}`).
fn resource_provider_arn() -> String {
    format!(
        "arn:aws:backup-external:{REGION}:{}:resource-provider:vmware-vm/abc123",
        ::engine::emulator_account_id()
    )
}

/// Percent-encode the reserved characters an ARN bound to a URI label carries.
fn encoded(arn: &str) -> String {
    arn.replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
}

/// A backup-external emulator and the one wire path into it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise the modelled behaviour, not signature verification.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // With the clock stopped no transition falls due, so nothing a case asserts can
        // depend on how fast the host ran the case before it.
        ::service_common::clock::stop(&*engine).expect("the in-memory engine holds a clock");
        Self { router }
    }

    /// Dispatch one request, answering its status, the error class it names and its message.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, String) {
        let payload = body
            .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
            .unwrap_or_default();
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!(
                "https://backup-external.{REGION}.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDEXAMPLE/20260112/{REGION}/backup-external/aws4_request, \
                     SignedHeaders=host, Signature=deadbeef"
                ),
            )
            .header("content-type", "application/json")
            .body(::bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.body().clone();
        let document: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        let code = if error_type.is_empty() {
            document["__type"].as_str().unwrap_or_default().to_string()
        } else {
            error_type
        };
        let code = code
            .rsplit(['#', '/', ':'])
            .next()
            .unwrap_or_default()
            .to_string();
        let message = ["Message", "message"]
            .iter()
            .find_map(|key| document[*key].as_str())
            .unwrap_or_default()
            .to_string();
        (status, code, message)
    }

    /// Dispatch one request that must be refused `400 ValidationException`, answering the
    /// message it carried.
    async fn refused(&self, case: &str, method: &str, path: &str, body: Option<Value>) -> String {
        let (status, code, message) = self.call(method, path, body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {message:?}"
        );
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: got {code:?} with {message:?}"
        );
        message
    }
}

/// One request refused for a value outside an enumerated type, and the listing of that
/// type's values its refusal must carry.
struct EnumCase {
    /// What this row is about, named in every assertion.
    case: &'static str,
    /// The request: its method, its path (query string included) and its body.
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The member the refusal is about, as the wire spells it.
    member: &'static str,
    /// The values the refusal lists, in the order it lists them.
    stated: Vec<&'static str>,
    /// The values the model declares for that type, as the generated slice carries them.
    declared: &'static [&'static str],
}

/// One request refused for a member that broke more than one of its own requirements, and
/// the clauses its refusal must carry, in order.
struct ClauseOrderCase {
    /// What this row is about, named in every assertion.
    case: &'static str,
    /// The request: its method, its path (query string included) and its body.
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// The clauses the refusal states, in the order it states them.
    clauses: Vec<String>,
}

/// The clause a refusal of the enumerated member `member` states, listing `stated`.
fn enum_clause(member: &str, stated: &[&str]) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy enum value set: \
         [{}]",
        stated.join(", ")
    )
}

#[tokio::test]
async fn an_enumerated_types_value_set_is_listed_in_the_order_this_service_lists_it() {
    let emulator = Emulator::new();
    let arn = appliance_arn();
    let node = node_arn();

    // Each row is a request whose ONLY offending member carries a value outside an enumerated
    // type, and the values that type's set is listed with. The rows differ along what the rule
    // generalises over: how many values the type declares (two and five), where the member
    // travels (a JSON body member and a query parameter), and whether two of the type's values
    // share a bucket of the table the front door holds them in — `AgentPlatform` is listed
    // `LINUX_SCRIPT` before `LINUX_DEB`, which is neither the model's declaration order
    // (`…, LINUX_DEB, LINUX_SCRIPT`) nor the ascending one.
    //
    // The listings are written out rather than derived, so a change in the derivation fails
    // here. SOURCE for the values each type declares:
    // `smithy_query(query="shape",shape="DiskType,ResourceTargetType,AgentPlatform")`.
    let rows: Vec<EnumCase> = vec![
        EnumCase {
            // The recorded instance this issue was filed for.
            case: "a resource-target type outside the modelled value set (five values, a query \
                   parameter)",
            method: "GET",
            path: "/resources/targets?resourceTargetType=TAPE_LIBRARY".to_string(),
            body: None,
            member: "resourceTargetType",
            stated: RESOURCE_TARGET_TYPE_LISTED.to_vec(),
            declared: RESOURCE_TARGET_TYPE_VALUES,
        },
        EnumCase {
            case: "a disk type outside the modelled value set (two values, a body member)",
            method: "POST",
            path: format!(
                "/appliances/appliance/{}/node/{}/associate-disk",
                encoded(&arn),
                encoded(&node)
            ),
            body: Some(json!({ "DiskIdentifier": "disk-1", "DiskType": "CACHE" })),
            member: "diskType",
            stated: DISK_TYPE_LISTED.to_vec(),
            declared: DISK_TYPE_VALUES,
        },
        EnumCase {
            case: "an agent platform outside the modelled value set (five values, two of them \
                   sharing a bucket)",
            method: "GET",
            path: format!("/appliances/appliance/{}/agent?platform=MACOS", encoded(&arn)),
            body: None,
            member: "platform",
            stated: AGENT_PLATFORM_LISTED.to_vec(),
            declared: AGENT_PLATFORM_VALUES,
        },
    ];

    for EnumCase {
        case,
        method,
        path,
        body,
        member,
        stated,
        declared,
    } in rows
    {
        let message = emulator.refused(case, method, &path, body).await;
        let expected = refusal(&[enum_clause(member, &stated)]);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        // The listing is a re-ORDERING and nothing else: it holds exactly the values the
        // model declares, so no value is dropped, added or renamed on the way out.
        let mut listed = stated.clone();
        listed.sort_unstable();
        assert_eq!(
            listed,
            declared.to_vec(),
            "case {case:?}: the listing must hold exactly the declared values, got {stated:?}"
        );
        // And it is the service's order rather than the one the generated schema carries,
        // which is ascending — for a set of more than two values the two differ.
        if stated.len() > 2 {
            assert_ne!(
                stated, listed,
                "case {case:?}: the listing must not be the ascending one, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_listed_value_set_belongs_to_the_type_and_not_to_the_rejected_value() {
    let emulator = Emulator::new();
    let arn = appliance_arn();
    let node = node_arn();
    let disk_path = format!(
        "/appliances/appliance/{}/node/{}/associate-disk",
        encoded(&arn),
        encoded(&node)
    );

    // The listing is a property of the enumerated TYPE, so every request refused for one
    // member carries the SAME message whatever value it sent — and the value it sent appears
    // nowhere in that message. The values below are the forms a value outside the set takes:
    // one naming something the type does not publish, a declared value in the wrong case, a
    // declared value with a character appended, one with two characters transposed, and a value
    // ANOTHER member's type publishes. Two members are driven, one carried in the query string
    // and one in a request body, so neither binding decides the listing either.
    //
    // Nothing in the store is reached: the value is refused at the boundary, so no appliance
    // and no node of these requests exists.
    let platforms = ["MACOS", "linux_rpm", "LINUX_DEB_", "LINUX_SCRPIT", "DATA"];
    let disk_types = ["CACHE", "data", "METADTAA", "WINDOWS"];

    for rejected in platforms {
        let case = format!("platform {rejected:?}");
        let message = emulator
            .refused(
                &case,
                "GET",
                &format!(
                    "/appliances/appliance/{}/agent?platform={rejected}",
                    encoded(&arn)
                ),
                None,
            )
            .await;
        assert_listing(&case, &message, "platform", AGENT_PLATFORM_LISTED, rejected);
    }

    for rejected in disk_types {
        let case = format!("disk type {rejected:?}");
        let message = emulator
            .refused(
                &case,
                "POST",
                &disk_path,
                Some(json!({ "DiskIdentifier": "disk-1", "DiskType": rejected })),
            )
            .await;
        assert_listing(&case, &message, "diskType", DISK_TYPE_LISTED, rejected);
    }
}

/// `message` is the whole refusal of `member` listing `listed`, and it carries nothing of the
/// `rejected` value the request sent.
fn assert_listing(case: &str, message: &str, member: &str, listed: &[&str], rejected: &str) {
    let expected = refusal(&[enum_clause(member, listed)]);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains(rejected),
        "case {case:?}: the refusal must not echo {rejected:?}, got {message:?}"
    );
}

#[tokio::test]
async fn a_member_past_its_ceiling_states_the_ceiling_before_its_expression() {
    let emulator = Emulator::new();

    // Each row is a request whose one offending member broke its `@pattern` AND a `@length`
    // bound at once. The rows differ along what the rule generalises over: WHICH bound was
    // broken (the floor, where the expression is stated first, and the ceiling, where the
    // ceiling is), the ceiling's published size (64, 256, 1024 and 5000), the member and its
    // shape, where the member travels (a query parameter and a JSON body member), and the
    // operation.
    //
    // A token of 5000 printable characters plus a space is past `NextToken`'s ceiling and
    // outside `^[!-~]+$`, which admits no space; an empty token is below its floor and outside
    // the same expression, which admits no empty value. Each over-long ARN is a run of
    // characters that is no ARN at all, so it is past its ceiling and outside its expression
    // both. SOURCE for every bound and expression below:
    // `smithy_query(query="operation",operation="ListAppliances,ListResourceTargets,ListResourceProviders,UpdateResourceTarget,UpdateResourceProvider")`.
    let overlong_token = format!("{}%20", "a".repeat(NEXT_TOKEN_MAX_LENGTH));
    let overlong_name = "#".repeat(RESOURCE_NAME_MAX_LENGTH + 1);
    let overlong_provider_arn = "a".repeat(RESOURCE_PROVIDER_ARN_MAX_LENGTH + 1);
    let overlong_appliance_arn = "b".repeat(APPLIANCE_ARN_MAX_LENGTH + 44);
    let overlong_secret_arn = "z".repeat(SECRET_CONFIGURATION_ARN_MAX_LENGTH + 1);
    let pattern_clause = |member: &str, pattern: &str| {
        format!(
            "Value at '{member}' failed to satisfy constraint: Member must satisfy regular \
             expression pattern: {pattern}"
        )
    };
    let bound_clause = |member: &str, bound: &str| {
        format!("Value at '{member}' failed to satisfy constraint: Member must have length {bound}")
    };
    let provider_expression = "arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:\
                              resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}";
    let appliance_expression = "arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:\
                               appliance:[a-zA-Z0-9-]{36}";
    let secret_expression = "arn:aws[a-z0-9-]{0,30}:secretsmanager:[a-z0-9-]{1,30}:[0-9]{12}:\
                            secret:[a-zA-Z0-9/_+=.@-]{1,512}";

    let rows: Vec<ClauseOrderCase> = vec![
        ClauseOrderCase {
            case: "a page token below its floor and outside its expression",
            method: "GET",
            path: "/appliances/appliance?nextToken=".to_string(),
            body: None,
            clauses: vec![
                pattern_clause("nextToken", "[!-~]+"),
                bound_clause("nextToken", "greater than or equal to 1"),
            ],
        },
        ClauseOrderCase {
            case: "the same token on another listing",
            method: "GET",
            path: "/resources/targets?nextToken=".to_string(),
            body: None,
            clauses: vec![
                pattern_clause("nextToken", "[!-~]+"),
                bound_clause("nextToken", "greater than or equal to 1"),
            ],
        },
        ClauseOrderCase {
            case: "a page token past its ceiling and outside its expression",
            method: "GET",
            path: format!("/appliances/appliance?nextToken={overlong_token}"),
            body: None,
            clauses: vec![
                bound_clause("nextToken", "less than or equal to 5000"),
                pattern_clause("nextToken", "[!-~]+"),
            ],
        },
        ClauseOrderCase {
            case: "a name past its ceiling and outside its expression, in a request body",
            method: "PATCH",
            path: format!("/resources/targets/{}", encoded(&resource_target_arn())),
            body: Some(json!({ "Name": overlong_name })),
            clauses: vec![
                bound_clause("name", "less than or equal to 64"),
                pattern_clause("name", "[\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*"),
            ],
        },
        ClauseOrderCase {
            // The recorded instance this issue was filed for.
            case: "a resource-provider ARN past its ceiling and outside its expression, in a \
                   query parameter",
            method: "GET",
            path: format!("/resources/targets?resourceProviderArn={overlong_provider_arn}"),
            body: None,
            clauses: vec![
                bound_clause("resourceProviderArn", "less than or equal to 256"),
                pattern_clause("resourceProviderArn", provider_expression),
            ],
        },
        ClauseOrderCase {
            case: "an appliance ARN past the same ceiling and outside another expression, on \
                   another listing",
            method: "GET",
            path: format!("/resources/providers?applianceArn={overlong_appliance_arn}"),
            body: None,
            clauses: vec![
                bound_clause("applianceArn", "less than or equal to 256"),
                pattern_clause("applianceArn", appliance_expression),
            ],
        },
        ClauseOrderCase {
            case: "a secret ARN past its ceiling and outside its expression, in a request body",
            method: "PATCH",
            path: format!("/resources/providers/{}", encoded(&resource_provider_arn())),
            body: Some(json!({ "SecretConfigurationArn": overlong_secret_arn })),
            clauses: vec![
                bound_clause("secretConfigurationArn", "less than or equal to 1024"),
                pattern_clause("secretConfigurationArn", secret_expression),
            ],
        },
    ];

    for ClauseOrderCase {
        case,
        method,
        path,
        body,
        clauses,
    } in rows
    {
        let message = emulator.refused(case, method, &path, body).await;
        let expected = refusal(&clauses);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn an_absent_required_member_is_refused_with_no_value_segment() {
    let emulator = Emulator::new();
    let arn = appliance_arn();
    let node = node_arn();
    let disk_path = format!(
        "/appliances/appliance/{}/node/{}/associate-disk",
        encoded(&arn),
        encoded(&node)
    );

    // Each row leaves out ONE `@required` member and carries every other member inside its
    // constraints, so the absent one is the only thing refused. The rows differ along the
    // TYPE of the absent member (a string, an enumerated type, a boolean, a list, a
    // structure), where it would have travelled (a JSON body member and a URI-addressed
    // operation's body), and the operation. SOURCE for which members are required:
    // `smithy_query(query="operation",operation="AssociateDisk,GetApplianceSizingRecommendation,PutAgentUpgradeSettings,CreateAppliance")`.
    let rows: Vec<(&str, &str, String, Option<Value>, &str)> = vec![
        (
            "a string identifier (AssociateDisk.DiskIdentifier)",
            "POST",
            disk_path.clone(),
            Some(json!({ "DiskType": "DATA" })),
            "diskIdentifier",
        ),
        (
            "an enumerated type (AssociateDisk.DiskType)",
            "POST",
            disk_path,
            Some(json!({ "DiskIdentifier": "disk-1" })),
            "diskType",
        ),
        (
            "a list (GetApplianceSizingRecommendation.Workloads)",
            "POST",
            "/appliances/sizing-recommendation".to_string(),
            Some(json!({ "ProjectionYears": 1, "NodeType": "EC2" })),
            "workloads",
        ),
        (
            "a boolean (PutAgentUpgradeSettings.EnableAutoUpgrade)",
            "PUT",
            format!(
                "/appliances/appliance/{}/agent-upgrade-settings",
                encoded(&arn)
            ),
            Some(json!({ "StartHourUtc": 1, "EndHourUtc": 2 })),
            "enableAutoUpgrade",
        ),
        (
            "a structure (CreateAppliance.NetworkConfiguration)",
            "POST",
            "/appliances/appliance".to_string(),
            Some(json!({
                "ApplianceName": "appliance-one",
                "EnvironmentType": "EC2",
                "ApplianceIamRoleArn": format!(
                    "arn:aws:iam::{}:role/BackupExternalRole",
                    ::engine::emulator_account_id()
                ),
                "NodeFaultTolerance": 1,
            })),
            "networkConfiguration",
        ),
    ];

    for (case, method, path, body, member) in rows {
        let message = emulator.refused(case, method, &path, body).await;
        let expected = refusal(&[format!(
            "Value at '{member}' failed to satisfy constraint: Member must not be null"
        )]);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains("Value null"),
            "case {case:?}: a clause about an absent member carries no value segment, got \
             {message:?}"
        );
    }
}
