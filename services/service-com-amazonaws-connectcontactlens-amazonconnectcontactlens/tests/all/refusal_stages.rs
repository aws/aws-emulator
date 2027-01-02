// SPDX-License-Identifier: CC0-1.0

//! Which refusal `ListRealtimeContactAnalysisSegments` answers with, and in which order the
//! stages ahead of its handler decide.
//!
//! THE RULES UNDER TEST, each driven end to end over the real wire path (a restJson1 request
//! through the `MultiServiceRouter` into the mounted service), so what is asserted is what a
//! client sees:
//!
//! 1. the `InstanceId` a request names is resolved to an Amazon Connect instance, and its
//!    `ContactId` to a contact under it, BEFORE the body's own `@length` / `@pattern` clauses
//!    are applied to either; an identifier that is not one a resource of its type is addressed
//!    by (a GUID, bare or as the resource of that instance's ARN — the form Amazon Connect's
//!    own model declares for `InstanceId`; a value of 1 to 256 characters — the bound that
//!    model declares for `ContactId`) resolves to nothing and the call is refused
//!    `UnauthorizedException` with the fixed text `Unauthorized`;
//! 2. identity-based IAM policy is evaluated next, independently of whether the contact has a
//!    session, so a caller the policies do not allow gets the modelled `AccessDeniedException`
//!    (HTTP 403) and a privileged caller issuing the identical request reaches the lookup;
//! 3. a request that fails a MODELLED input constraint is refused with the operation's own
//!    `InvalidRequestException` (HTTP 400) carrying the body validator's finding list —
//!    `Invalid request body: [<finding>, <finding>]`, what is WRONG with the request ahead of
//!    what the validator does not implement about the members nothing is wrong with — and
//!    never a `ValidationException`, which this service's model does not declare;
//! 4. the MAXIMUM number of entries a condition list of a `CategoriesAttributeFilter` carries
//!    is NOT one of those constraints: it is a documentation bound, so a request breaking only
//!    it reaches the contact lookup, and a request breaking it beside a requirement this
//!    service does apply is refused for that requirement alone — while relaxing it MOVES the
//!    clamp to this service's own ceiling on how many conditions one request carries into
//!    evaluation, past which a filter is refused — whether or not it breaks a modelled maximum
//!    as well;
//! 5. a tag condition of that filter states the comparison it is — the tag it reads and the
//!    value that tag is compared against — and a filter carrying one that does not is refused
//!    `InvalidRequestException` (HTTP 400) with the fixed sentence `Bad request.` ahead of the
//!    lookup;
//! 6. every error answer of this service states the status it is carried on and the error
//!    shape's own name beside the sentence, and a not-found answer names the instance and
//!    contact the request addressed in addition.
//!
//! The tables span what each rule generalises over: the form, case and length of the
//! identifier; which member breaks which clause class; whether the request carries
//! `MaxResults` and which value; which policy is in force on which kind of principal; and
//! which condition list of the filter is over its maximum, at which depth and by how much.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_connectcontactlens_amazonconnectcontactlens as contact_lens;

use contact_lens::state::{service_state, AnalysisSession};

/// The operation's modelled route (`smithy_query(query="operation")`: `POST
/// /realtime-contact-analysis/analysis-segments`).
const URI: &str = "/realtime-contact-analysis/analysis-segments";

/// The Region every call here is signed for, which is the Region the judged resource's ARN
/// carries.
const REGION: &str = "us-east-1";

/// The IAM action namespace Contact Lens publishes its actions under: this service's
/// `arnNamespace`, which is also its `sigv4Name` (`smithy_query(query="service_info")`).
const ACTION_PREFIX: &str = "connect";

/// The action this operation is judged by.
const ACTION: &str = "connect:ListRealtimeContactAnalysisSegments";

/// The access key id of the account's own published credential: a key neither STS nor IAM
/// holds a record for, which is the position AWS account root credentials are in.
const ACCOUNT_KEY: &str = "AKIAIOSFODNN7EXAMPLE";

/// A GUID-shaped Amazon Connect instance identifier, and a contact of it.
const INSTANCE: &str = "4cd1aa0d-1f2e-4b3c-8d4e-5f60718293a4";
const CONTACT: &str = "b5f87632-2a3b-4c5d-9e8f-0a1b2c3d4e5f";

/// The fixed sentence the lookup stage refuses a contact with no stored session with.
const NOT_FOUND_MESSAGE: &str = "Real-time contact analysis not found.";

/// This service's own ceiling on how many condition entries one request's filter carries into
/// evaluation (`src/service/unapplied_condition_list_cap.rs`), which is not a figure the model
/// declares anywhere.
const MAX_EVALUATED_CONDITIONS: usize = 256;

/// What one call answered: its status, the restJson1 error discriminator and the parsed body.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: String,
    body: Value,
}

impl Reply {
    /// The message the answer carries, under either spelling: a modelled error of this
    /// service declares `Message`, while the front door's own refusal — a shape no model
    /// declares — carries `message`.
    fn message(&self) -> String {
        self.body
            .get("Message")
            .or_else(|| self.body.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator these tests drive: one shared engine carrying this service beside the IAM and
/// STS services the principals and their policies are made with.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite signs nothing: the `Authorization` header carries only the credential
        // scope, which is where a service reads the caller's access key id from.
        router.set_request_authentication(false);
        router.register_service(contact_lens::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// The seeding path: register an analysis session on the shared engine the way the
    /// producing side (Amazon Connect's voice analysis) would.
    fn seed(&self, instance: &str, contact: &str) {
        service_state(&*self.engine)
            .expect("the in-memory engine must expose this service's state")
            .lock()
            .put_session(AnalysisSession::new(instance, contact).completed(true));
    }

    /// One call to this operation, with `access_key_id` in the SigV4 credential scope.
    async fn list(&self, access_key_id: &str, body: &Value) -> Reply {
        let request = http::Request::builder()
            .method("POST")
            .uri(URI)
            .header("host", format!("contact-lens.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/\
                     {ACTION_PREFIX}/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body: parsed,
        }
    }

    /// One awsQuery call to IAM or STS, signed with the account's own credential.
    async fn query(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        params: &[(&str, String)],
    ) -> String {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing_name}.amazonaws.com/"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/\
                     {signing_name}/aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "case {action:?}: the setup call must succeed, got {status} with {text}"
        );
        text
    }

    /// Create an IAM user carrying `policy` as its inline policy (when one is given), mint a
    /// long-term access key for it, and answer that key id with the user's own ARN.
    async fn user(&self, user_name: &str, policy: Option<&str>) -> Principal {
        let created = self
            .query(
                "iam",
                "2010-05-08",
                "CreateUser",
                &[("UserName", user_name.to_string())],
            )
            .await;
        let arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("CreateUser answers the user's Arn, got {created}"));
        if let Some(policy) = policy {
            self.query(
                "iam",
                "2010-05-08",
                "PutUserPolicy",
                &[
                    ("UserName", user_name.to_string()),
                    ("PolicyName", "inline".to_string()),
                    ("PolicyDocument", policy.to_string()),
                ],
            )
            .await;
        }
        let minted = self
            .query(
                "iam",
                "2010-05-08",
                "CreateAccessKey",
                &[("UserName", user_name.to_string())],
            )
            .await;
        Principal {
            access_key_id: xml_element(&minted, "AccessKeyId")
                .unwrap_or_else(|| panic!("CreateAccessKey answers an AccessKeyId, got {minted}")),
            arn,
        }
    }

    /// Create an IAM role carrying `policy` as its inline policy (when one is given), assume
    /// it through STS, and answer the session's access key id with the session ARN.
    async fn assumed_role(&self, role_name: &str, policy: Option<&str>) -> Principal {
        let trust = format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":{{\"AWS\":\"arn:aws:iam::{}:root\"}},\
             \"Action\":\"sts:AssumeRole\"}}]}}",
            ::engine::emulator_account_id()
        );
        self.query(
            "iam",
            "2010-05-08",
            "CreateRole",
            &[
                ("RoleName", role_name.to_string()),
                ("AssumeRolePolicyDocument", trust),
            ],
        )
        .await;
        if let Some(policy) = policy {
            self.query(
                "iam",
                "2010-05-08",
                "PutRolePolicy",
                &[
                    ("RoleName", role_name.to_string()),
                    ("PolicyName", "inline".to_string()),
                    ("PolicyDocument", policy.to_string()),
                ],
            )
            .await;
        }
        let assumed = self
            .query(
                "sts",
                "2011-06-15",
                "AssumeRole",
                &[
                    (
                        "RoleArn",
                        format!(
                            "arn:aws:iam::{}:role/{role_name}",
                            ::engine::emulator_account_id()
                        ),
                    ),
                    ("RoleSessionName", "probe".to_string()),
                ],
            )
            .await;
        Principal {
            access_key_id: xml_element(&assumed, "AccessKeyId")
                .unwrap_or_else(|| panic!("AssumeRole answers an AccessKeyId, got {assumed}")),
            arn: xml_element(&assumed, "Arn")
                .unwrap_or_else(|| panic!("AssumeRole answers the session's Arn, got {assumed}")),
        }
    }
}

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal must
/// blame it by — what `sts:GetCallerIdentity` reports for that key.
struct Principal {
    access_key_id: String,
    arn: String,
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC 3986's
/// unreserved characters literal — so a policy document's braces and quotes survive the round
/// trip.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The text of the first `<name>…</name>` element of an awsQuery response.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// The request body, with only the members it is given.
fn request(instance: &str, contact: Option<&str>, max_results: Option<i32>) -> Value {
    let mut body = json!({ "InstanceId": instance });
    if let Some(contact) = contact {
        body["ContactId"] = json!(contact);
    }
    if let Some(max_results) = max_results {
        body["MaxResults"] = json!(max_results);
    }
    body
}

/// The ARN the action is judged against: the contact the request addresses, under the instance
/// it names.
fn judged_resource(instance: &str, contact: &str) -> String {
    ::engine::emulator_arn(
        ACTION_PREFIX,
        REGION,
        &format!("instance/{instance}/contact/{contact}"),
    )
}

/// A policy document allowing every action of this service, and explicitly denying `denied`.
fn allow_all_but(denied: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[\
         {{\"Effect\":\"Allow\",\"Action\":\"{ACTION_PREFIX}:*\",\"Resource\":\"*\"}},\
         {{\"Effect\":\"Deny\",\"Action\":\"{denied}\",\"Resource\":\"*\"}}]}}"
    )
}

/// A policy document allowing `action` on exactly `resource` and on nothing else.
fn allow_on(action: &str, resource: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":\"{action}\",\"Resource\":\"{resource}\"}}]}}"
    )
}

/// A policy document allowing `action` on every resource.
fn allow(action: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Action\":\"{action}\",\"Resource\":\"*\"}}]}}"
    )
}

/// Assert the answer carries no `Segments` key: a refusal reports nothing of the contact.
fn assert_no_segments(case: &str, reply: &Reply) {
    assert!(
        reply.body.get("Segments").is_none(),
        "case {case:?}: a refusal must carry no Segments key, got {:?}",
        reply.body
    );
}

// ---------------------------------------------------------------------------
// Stage 1 — resolving the InstanceId
// ---------------------------------------------------------------------------

/// RULE: an `InstanceId` that is not an Amazon Connect instance identifier resolves to no
/// instance and the call is refused `UnauthorizedException` / "Unauthorized" — before the
/// body's own clauses are applied to it, and whatever the request's other members say.
#[tokio::test]
async fn an_unresolvable_instance_id_is_unauthorized() {
    let emulator = Emulator::new();
    let padded = format!("{INSTANCE}{}", "a".repeat(256));
    let rows: [(&str, String); 10] = [
        ("whitespace only", "\t\t".to_string()),
        ("spaces only", "   ".to_string()),
        ("a single space", " ".to_string()),
        ("a non-guid name", "inst-1".to_string()),
        (
            "exactly 256 characters and not a guid",
            padded[..256].to_string(),
        ),
        ("an uppercase guid", INSTANCE.to_uppercase()),
        ("a guid with a group too short", INSTANCE[1..].to_string()),
        (
            "another service's instance arn",
            format!("arn:aws:connectcases:{REGION}:000000000000:instance/{INSTANCE}"),
        ),
        (
            "an arn naming another resource type",
            format!("arn:aws:connect:{REGION}:000000000000:queue/{INSTANCE}"),
        ),
        ("a single character", "i".to_string()),
    ];

    for (case, instance) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &request(&instance, Some(CONTACT), None))
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (401, "UnauthorizedException"),
            "case {case:?}: expected 401 UnauthorizedException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message(),
            "Unauthorized",
            "case {case:?}: expected the fixed text, got {:?}",
            reply.message()
        );
        assert_no_segments(case, &reply);
    }
}

/// RULE: an `InstanceId` that IS an instance identifier clears that stage and is answered by
/// the stage behind it — the session lookup — whether or not the account ever created that
/// instance. The rows span the two forms the identifier takes.
#[tokio::test]
async fn a_resolvable_instance_id_reaches_the_lookup() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let unknown = "7d9e1c3a-4b5c-4d6e-8f90-1a2b3c4d5e6f";
    // (case, the instance named, the contact named, the status the lookup answers)
    let rows: [(&str, String, &str, u16); 4] = [
        ("the seeded pair", INSTANCE.to_string(), CONTACT, 200),
        (
            "a stored instance with no session for the contact",
            INSTANCE.to_string(),
            "no-such-contact",
            404,
        ),
        (
            "a guid the account never created",
            unknown.to_string(),
            CONTACT,
            404,
        ),
        (
            "the instance's own arn",
            format!("arn:aws:connect:{REGION}:000000000000:instance/{unknown}"),
            CONTACT,
            404,
        ),
    ];

    for (case, instance, contact, expected) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &request(&instance, Some(contact), None))
            .await;
        assert_eq!(
            reply.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} {:?} with {:?}",
            reply.status, reply.error_code, reply.body
        );
        if expected == 404 {
            assert_eq!(
                (reply.error_code.as_str(), reply.message().as_str()),
                ("ResourceNotFoundException", NOT_FOUND_MESSAGE),
                "case {case:?}: expected the lookup's own refusal, got {:?} {:?}",
                reply.error_code,
                reply.message()
            );
        }
    }
}

/// RULE: the instance stage decides BEFORE the body is judged, so a request whose
/// `InstanceId` and `ContactId` are both unusable collapses to exactly one refusal — the
/// instance's.
#[tokio::test]
async fn the_instance_stage_answers_before_the_body_is_judged() {
    let emulator = Emulator::new();
    // (case, the instance named, the contact named)
    let rows: [(&str, &str, Option<&str>); 4] = [
        ("both members whitespace", "   ", Some("\t\t\t")),
        ("both members one space", " ", Some(" ")),
        ("an unresolvable instance and no contact at all", "\t", None),
        (
            "an unresolvable instance and an over-long contact",
            "nope",
            Some("c"),
        ),
    ];

    for (case, instance, contact) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &request(instance, contact, Some(100)))
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_str(), reply.message()),
            (401, "UnauthorizedException", "Unauthorized".to_string()),
            "case {case:?}: expected the one instance-stage refusal, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
    }
}

/// RULE: the instance stage is about an identifier the request NAMES, so a request that
/// names none has nothing to resolve and is answered by the body stage: the absent
/// `@required` member, stated as the modelled `InvalidRequestException`.
#[tokio::test]
async fn naming_no_instance_at_all_is_the_body_stages_refusal() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // (case, the request body, the whole message expected)
    let rows: [(&str, Value, String); 2] = [
        (
            "no instance id at all",
            json!({ "ContactId": CONTACT }),
            r#"Invalid request body: [object has missing required properties (["InstanceId"])]"#
                .to_string(),
        ),
        (
            // The deserializer stops at the first required member it does not find, so the
            // list states that one; the rest are the caller's next answer.
            "neither identifier at all",
            json!({}),
            r#"Invalid request body: [object has missing required properties (["InstanceId"])]"#
                .to_string(),
        ),
    ];

    for (case, body, expected) in rows {
        let reply = emulator.list(ACCOUNT_KEY, &body).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected 400 InvalidRequestException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
        assert_no_segments(case, &reply);
    }
}

/// RULE: a `ContactId` that no contact can be addressed by — a value outside the length a
/// contact identifier has, the bound Amazon Connect's own model declares for `ContactId` —
/// resolves to no contact and the call is refused `UnauthorizedException` / "Unauthorized",
/// BEFORE the body's own clauses are applied to it and whatever else the body carries.
///
/// The rows span what the rule generalises over: how far outside that length the value is (each
/// published bound and one past it), the alphabet it is written in, and whether the request
/// carries anything else the body stage would complain about.
#[tokio::test]
async fn a_contact_id_that_addresses_no_contact_is_unauthorized() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // (case, the ContactId named, the page size carried, whether it addresses a contact)
    let rows: [(&str, String, Option<i32>, bool); 8] = [
        ("one character past the longest", "c".repeat(257), None, false),
        ("far past the longest", "c".repeat(4096), None, false),
        ("no characters at all", String::new(), None, false),
        (
            // The body stage would state both the broken `@range` clause and the length: the
            // address is resolved first, so neither is reported.
            "past the longest beside a page size outside its range",
            "c".repeat(257),
            Some(0),
            false,
        ),
        // The control rows: a value of a contact identifier's length addresses a contact,
        // whatever it is written with, and is answered by the stage behind this one.
        ("the longest identifier", "c".repeat(256), None, true),
        ("the shortest identifier", "c".to_string(), None, true),
        // Characters, not bytes: 256 two-byte characters are 512 bytes and still an identifier
        // of the longest admitted length.
        (
            "the longest identifier in two-byte characters",
            "é".repeat(256),
            None,
            true,
        ),
        ("a guid", CONTACT.to_string(), Some(100), true),
    ];

    for (case, contact, max_results, addresses) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &request(INSTANCE, Some(&contact), max_results))
            .await;
        if !addresses {
            assert_eq!(
                (reply.status, reply.error_code.as_str(), reply.message()),
                (401, "UnauthorizedException", "Unauthorized".to_string()),
                "case {case:?}: expected the address stage's one refusal, got {} {:?} with {:?}",
                reply.status,
                reply.error_code,
                reply.body
            );
            assert_no_segments(case, &reply);
            continue;
        }
        // The seeded contact is reported; every other addressable contact reaches the lookup
        // and is answered by what it finds.
        let expected = if contact == CONTACT { 200 } else { 404 };
        assert_eq!(
            reply.status, expected,
            "case {case:?}: expected HTTP {expected} from the stage behind the address, got {} \
             {:?} with {:?}",
            reply.status, reply.error_code, reply.body
        );
    }
}

// ---------------------------------------------------------------------------
// Stage 3 — the modelled input constraints
// ---------------------------------------------------------------------------

/// RULE: a request that breaks a MODELLED input constraint is refused with the operation's own
/// `InvalidRequestException` on HTTP 400, carrying the body validator's finding list inside
/// the fixed `Invalid request body: [...]` text — one finding per broken clause, in the order
/// the input shape declares its members, each with the statement the validator makes about an
/// `int32` member the request carries.
///
/// The rows span the clause classes a member of this input can break AT THIS STAGE (pattern,
/// absent required member, range minimum/maximum), WHICH member breaks it (`ContactId`,
/// `NextToken`, `MaxResults`), and whether the request also carries `MaxResults`. The `@length`
/// clauses of the two identifier members are never reached — an identifier outside the length
/// one has addresses no resource, which the stage AHEAD of this one answers (see
/// [`a_contact_id_that_addresses_no_contact_is_unauthorized`]) — so the length classes are
/// pinned on the members whose clauses this stage does reach:
/// [`a_value_breaking_several_clauses_states_each_one`] for a minimum and
/// [`a_refusal_beside_an_over_long_condition_list_states_the_applied_requirement_alone`] for a
/// maximum.
#[tokio::test]
async fn a_broken_input_constraint_is_the_modelled_invalid_request() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // (case, the request body, the whole message expected)
    let rows: [(&str, Value, String); 8] = [
        (
            "a whitespace-only contact id",
            request(INSTANCE, Some("     "), None),
            r#"Invalid request body: [ECMA 262 regex ".*\S.*" does not match input string "     "]"#
                .to_string(),
        ),
        (
            "a tab-only contact id",
            request(INSTANCE, Some("\t\t"), None),
            "Invalid request body: [ECMA 262 regex \".*\\S.*\" does not match input string \
             \"\t\t\"]"
                .to_string(),
        ),
        (
            "a one-space contact id",
            request(INSTANCE, Some(" "), None),
            r#"Invalid request body: [ECMA 262 regex ".*\S.*" does not match input string " "]"#
                .to_string(),
        ),
        (
            "a whitespace-only contact id with the largest page size",
            request(INSTANCE, Some("     "), Some(100)),
            concat!(
                r#"Invalid request body: [ECMA 262 regex ".*\S.*" does not match input string "#,
                r#""     ", format attribute "int32" not supported]"#
            )
            .to_string(),
        ),
        (
            "a whitespace-only contact id with the smallest page size",
            request(INSTANCE, Some("   "), Some(1)),
            concat!(
                r#"Invalid request body: [ECMA 262 regex ".*\S.*" does not match input string "#,
                r#""   ", format attribute "int32" not supported]"#
            )
            .to_string(),
        ),
        (
            "no contact id at all",
            request(INSTANCE, None, None),
            r#"Invalid request body: [object has missing required properties (["ContactId"])]"#
                .to_string(),
        ),
        (
            "a page size below the declared minimum",
            request(INSTANCE, Some(CONTACT), Some(0)),
            concat!(
                "Invalid request body: [numeric instance is lower than the required minimum ",
                "(minimum: 1, found: 0), format attribute \"int32\" not supported]"
            )
            .to_string(),
        ),
        (
            "a page size above the declared maximum",
            request(INSTANCE, Some(CONTACT), Some(101)),
            concat!(
                "Invalid request body: [numeric instance is greater than the required maximum ",
                "(maximum: 100, found: 101), format attribute \"int32\" not supported]"
            )
            .to_string(),
        ),
    ];

    for (case, body, expected) in rows {
        let reply = emulator.list(ACCOUNT_KEY, &body).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected 400 InvalidRequestException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
        assert_no_segments(case, &reply);
    }
}

/// RULE: a `NextToken` outside its own `@pattern` is refused the same way — the rule is about
/// the modelled constraint, not about one member.
#[tokio::test]
async fn a_broken_next_token_clause_is_stated_the_same_way() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let mut body = request(INSTANCE, Some(CONTACT), None);
    body["NextToken"] = json!("  ");
    let reply = emulator.list(ACCOUNT_KEY, &body).await;
    assert_eq!(
        (reply.status, reply.error_code.as_str()),
        (400, "InvalidRequestException"),
        "case \"a whitespace-only next token\": expected 400 InvalidRequestException, got {} \
         {:?} with {:?}",
        reply.status,
        reply.error_code,
        reply.body
    );
    assert_eq!(
        reply.message(),
        r#"Invalid request body: [ECMA 262 regex ".*\S.*" does not match input string "  "]"#,
        "case \"a whitespace-only next token\": got {:?}",
        reply.message()
    );
}

/// RULE: the statement the validator makes about ITSELF for a carried member nothing is wrong
/// with is stated after every finding about what IS wrong with the request — so the finding the
/// list opens with is always a problem the caller has to fix, whatever position the violated
/// member holds among the declared members and however many members the request breaks. Where
/// that member IS violated, the statement stays beside its own findings.
///
/// The rows span where the violated member sits relative to the `int32` member whose statement
/// the list also carries (`ContactId` ahead of `MaxResults`, `NextToken` behind it), how many
/// members the request breaks, which clause class breaks, whether the `int32` member is itself
/// violated, and whether the request carries an `int32` member at all.
#[tokio::test]
async fn the_statement_for_an_unviolated_member_is_stated_last() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // The findings, as the validator words each (`service_common::validation_message`).
    let pattern = |value: &str| {
        format!(r#"ECMA 262 regex ".*\S.*" does not match input string "{value}""#)
    };
    let int32 = "format attribute \"int32\" not supported".to_string();
    let over_maximum =
        "numeric instance is greater than the required maximum (maximum: 100, found: 101)"
            .to_string();
    // (case, the request body, the findings expected in this order)
    let rows: [(&str, Value, Vec<String>); 6] = [
        (
            // `NextToken` is declared AFTER `MaxResults`, so a walk that stated each member's
            // findings in declared order would open with the validator's own statement.
            "a one-space next token beside a page size",
            json!({
                "InstanceId": INSTANCE,
                "ContactId": CONTACT,
                "MaxResults": 10,
                "NextToken": " ",
            }),
            vec![pattern(" "), int32.clone()],
        ),
        (
            "a tab-only next token beside the largest page size",
            json!({
                "InstanceId": INSTANCE,
                "ContactId": CONTACT,
                "MaxResults": 100,
                "NextToken": "\t",
            }),
            vec![pattern("\t"), int32.clone()],
        ),
        (
            // `ContactId` is declared BEFORE `MaxResults`: the same list, the same order.
            "a whitespace-only contact id beside the smallest page size",
            json!({ "InstanceId": INSTANCE, "ContactId": "  ", "MaxResults": 1 }),
            vec![pattern("  "), int32.clone()],
        ),
        (
            "a broken contact id and a broken token beside a page size",
            json!({
                "InstanceId": INSTANCE,
                "ContactId": " ",
                "MaxResults": 50,
                "NextToken": "   ",
            }),
            vec![pattern(" "), pattern("   "), int32.clone()],
        ),
        (
            "a broken token with no page size carried at all",
            json!({ "InstanceId": INSTANCE, "ContactId": CONTACT, "NextToken": " " }),
            vec![pattern(" ")],
        ),
        (
            // Here the `int32` member is itself violated, so the statement about it is a
            // statement about a member something IS wrong with: it stays beside that member's
            // own finding instead of moving to the end.
            "a page size past its maximum beside a broken token",
            json!({
                "InstanceId": INSTANCE,
                "ContactId": CONTACT,
                "MaxResults": 101,
                "NextToken": " ",
            }),
            vec![over_maximum, int32.clone(), pattern(" ")],
        ),
    ];

    for (case, body, expected) in rows {
        let reply = emulator.list(ACCOUNT_KEY, &body).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected 400 InvalidRequestException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        let whole = format!("Invalid request body: [{}]", expected.join(", "));
        assert_eq!(
            reply.message(),
            whole,
            "case {case:?}: expected {whole:?}, got {:?}",
            reply.message()
        );
        assert_no_segments(case, &reply);
    }
}

/// RULE: the `int32` finding is a statement about the validator rather than about the value,
/// so it refuses nothing on its own: a request whose every value satisfies the model is served
/// whatever page size it carries.
#[tokio::test]
async fn carrying_a_page_size_alone_refuses_nothing() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    for max_results in [None, Some(1), Some(50), Some(100)] {
        let reply = emulator
            .list(ACCOUNT_KEY, &request(INSTANCE, Some(CONTACT), max_results))
            .await;
        assert_eq!(
            reply.status, 200,
            "case MaxResults={max_results:?}: expected the session to be reported, got {} {:?} \
             with {:?}",
            reply.status, reply.error_code, reply.body
        );
        assert!(
            reply.body.get("Segments").is_some(),
            "case MaxResults={max_results:?}: expected a Segments key, got {:?}",
            reply.body
        );
    }
}

/// RULE: a value breaking SEVERAL clauses states one finding per clause, so nothing a caller
/// has to fix is dropped from the message.
///
/// Stated on `NextToken`, whose `@length` minimum and `@pattern` the empty string breaks at
/// once: the identifier members' own clauses are never reached for such a value, because a
/// value of no length addresses no resource and the stage ahead of this one answers it (see
/// [`a_contact_id_that_addresses_no_contact_is_unauthorized`]).
#[tokio::test]
async fn a_value_breaking_several_clauses_states_each_one() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let mut body = request(INSTANCE, Some(CONTACT), None);
    body["NextToken"] = json!("");
    let reply = emulator.list(ACCOUNT_KEY, &body).await;
    assert_eq!(
        (reply.status, reply.error_code.as_str()),
        (400, "InvalidRequestException"),
        "case \"an empty next token\": expected 400 InvalidRequestException, got {} {:?} with \
         {:?}",
        reply.status,
        reply.error_code,
        reply.body
    );
    let message = reply.message();
    for finding in [
        r#"string "" is too short (length: 0, required minimum: 1)"#,
        r#"ECMA 262 regex ".*\S.*" does not match input string """#,
    ] {
        assert!(
            message.contains(finding),
            "case \"an empty next token\": expected the finding {finding:?} in the list, got \
             {message:?}"
        );
    }
    assert!(
        message.starts_with("Invalid request body: [") && message.ends_with(']'),
        "case \"an empty next token\": expected the bracketed finding list, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// Stage 2 — IAM
// ---------------------------------------------------------------------------

/// RULE: identity-based IAM policy is evaluated before the contact is looked up, so a caller
/// the policies refuse gets `AccessDeniedException` (HTTP 403) with IAM's own sentence and
/// learns nothing about the contact — and a caller the policies allow reaches the lookup.
///
/// The rows span the kind of principal (an IAM user, an assumed-role session) and the document
/// in force on it (an explicit deny beside a service-wide allow, no document at all, an allow
/// of exactly this action).
#[tokio::test]
async fn a_refused_caller_is_told_it_is_not_authorized() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let resource = judged_resource(INSTANCE, CONTACT);
    let denied = allow_all_but(ACTION);

    // (case, the principal, the reason clause IAM states)
    let refused: [(&str, Principal, String); 4] = [
        (
            "a user an explicit deny covers",
            emulator.user("denied_user", Some(&denied)).await,
            "with an explicit deny in an identity-based policy".to_string(),
        ),
        (
            "an assumed-role session an explicit deny covers",
            emulator.assumed_role("denied_role", Some(&denied)).await,
            "with an explicit deny in an identity-based policy".to_string(),
        ),
        (
            "a user no document grants",
            emulator.user("ungranted_user", None).await,
            format!("because no identity-based policy allows the {ACTION} action"),
        ),
        (
            "an assumed-role session no document grants",
            emulator.assumed_role("ungranted_role", None).await,
            format!("because no identity-based policy allows the {ACTION} action"),
        ),
    ];

    for (case, principal, reason) in refused {
        let reply = emulator
            .list(
                &principal.access_key_id,
                &request(INSTANCE, Some(CONTACT), None),
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected 403 AccessDeniedException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message(),
            format!(
                "User: {} is not authorized to perform: {ACTION} on resource: {resource} {reason}",
                principal.arn
            ),
            "case {case:?}: expected IAM's wording, got {:?}",
            reply.message()
        );
        assert_no_segments(case, &reply);
    }
}

/// RULE: a privileged caller issuing the identical request clears authorization and reaches
/// the lookup — the same two answers an unauthorized caller never sees.
#[tokio::test]
async fn an_allowed_caller_reaches_the_lookup() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let granted = emulator.user("reader", Some(&allow(ACTION))).await;
    // (case, the principal's key, the contact named, the status the lookup answers)
    let rows: [(&str, &str, &str, u16); 4] = [
        (
            "the account's own credential on the seeded pair",
            ACCOUNT_KEY,
            CONTACT,
            200,
        ),
        (
            "the account's own credential on an unknown contact",
            ACCOUNT_KEY,
            "no-such-contact",
            404,
        ),
        (
            "a user the policy allows on the seeded pair",
            &granted.access_key_id,
            CONTACT,
            200,
        ),
        (
            "a user the policy allows on an unknown contact",
            &granted.access_key_id,
            "no-such-contact",
            404,
        ),
    ];

    for (case, key, contact, expected) in rows {
        let reply = emulator
            .list(key, &request(INSTANCE, Some(contact), None))
            .await;
        assert_eq!(
            reply.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} {:?} with {:?}",
            reply.status, reply.error_code, reply.body
        );
    }
}

/// RULE: authorization is decided from the request alone, so a denied caller naming a contact
/// that HAS a session and one that does not are answered identically — the refusal leaks
/// nothing about which.
#[tokio::test]
async fn the_refusal_does_not_report_whether_the_session_exists() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let principal = emulator
        .user("probe_user", Some(&allow_all_but(ACTION)))
        .await;

    for (case, contact) in [("a stored contact", CONTACT), ("no such contact", "absent")] {
        let reply = emulator
            .list(
                &principal.access_key_id,
                &request(INSTANCE, Some(contact), None),
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected 403 AccessDeniedException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message(),
            format!(
                "User: {} is not authorized to perform: {ACTION} on resource: {} with an \
                 explicit deny in an identity-based policy",
                principal.arn,
                judged_resource(INSTANCE, contact)
            ),
            "case {case:?}: expected the refusal to name the contact the REQUEST addressed, \
             got {:?}",
            reply.message()
        );
    }
}

/// The forms one Amazon Connect instance is addressed by, for the instance `instance`: the
/// identifier it is known by, and that identifier as the resource of the instance's ARN in
/// either partition, whatever Region and account that ARN carries (Amazon Connect's own
/// `InstanceId` expression, run in `src/service/instance_id.rs`).
///
/// The ONE table of those forms for this crate's suites: the sibling suite over the reported
/// page reads it from here, so the two cannot come to span different forms.
pub(crate) fn instance_addresses(instance: &str) -> [(&'static str, String); 5] {
    [
        ("the identifier itself", instance.to_string()),
        (
            "the instance's own arn",
            format!(
                "arn:aws:connect:{REGION}:{}:instance/{instance}",
                ::engine::emulator_account_id()
            ),
        ),
        (
            "an arn naming another account",
            format!("arn:aws:connect:{REGION}:000000000000:instance/{instance}"),
        ),
        (
            "an arn naming another region",
            format!(
                "arn:aws:connect:eu-west-1:{}:instance/{instance}",
                ::engine::emulator_account_id()
            ),
        ),
        (
            "a govcloud instance arn",
            format!("arn:aws-us-gov:connect:us-gov-1:000000000000:instance/{instance}"),
        ),
    ]
}

/// RULE: the resource IAM is asked about is the contact ARN Amazon Connect gives a contact —
/// `instance/<instance>/contact/<contact>` under this service's namespace, the Region the
/// caller signed for and this account — built from the INSTANCE the request's `InstanceId`
/// addresses, so every form that identifier takes for one instance is judged as one resource
/// and a statement scoped to that contact's ARN covers them all.
///
/// The rows span what the rule generalises over: the form of the identifier, and the
/// partition, Region and account an ARN form carries — none of which is part of the instance
/// it addresses.
#[tokio::test]
async fn the_judged_resource_names_the_contact_under_the_instance_addressed() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let contact_arn = judged_resource(INSTANCE, CONTACT);
    // One principal scoped to exactly that contact's ARN, one scoped to another contact of the
    // same instance, and one an explicit deny covers — which is what quotes the judged
    // resource back.
    let scoped = emulator
        .user("scoped_reader", Some(&allow_on(ACTION, &contact_arn)))
        .await;
    let other_contact = "0d1b2c3d-4e5f-4a6b-8c7d-8e9f0a1b2c3d";
    let elsewhere = emulator
        .user(
            "elsewhere_reader",
            Some(&allow_on(ACTION, &judged_resource(INSTANCE, other_contact))),
        )
        .await;
    let denied = emulator
        .user("denied_reader", Some(&allow_all_but(ACTION)))
        .await;

    for (case, instance) in instance_addresses(INSTANCE) {
        // The statement scoped to the contact's own ARN covers the request, whichever form it
        // addressed the instance by.
        let served = emulator
            .list(&scoped.access_key_id, &request(&instance, Some(CONTACT), None))
            .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the statement scoped to {contact_arn} to cover the \
             request, got {} {:?} with {:?}",
            served.status, served.error_code, served.body
        );

        // And it covers that contact ALONE: the same policy scoped to another contact of the
        // instance grants nothing here.
        let refused = emulator
            .list(
                &elsewhere.access_key_id,
                &request(&instance, Some(CONTACT), None),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected a statement scoped to another contact to grant nothing, \
             got {} {:?} with {:?}",
            refused.status,
            refused.error_code,
            refused.body
        );

        // The refusal names the resource that was judged, so it states the contact's ARN
        // itself — with no instance ARN nested inside it.
        let blamed = emulator
            .list(&denied.access_key_id, &request(&instance, Some(CONTACT), None))
            .await;
        assert_eq!(
            blamed.message(),
            format!(
                "User: {} is not authorized to perform: {ACTION} on resource: {contact_arn} \
                 with an explicit deny in an identity-based policy",
                denied.arn
            ),
            "case {case:?}: expected the judged resource to be {contact_arn}, got {:?}",
            blamed.message()
        );
        assert_no_segments(case, &blamed);
    }
}

/// A `TagCondition` naming `key` with `value`, as a request carries one.
fn tag_condition(key: &str, value: &str) -> Value {
    json!({ "TagKey": key, "TagValue": value })
}

/// `count` tag conditions, each naming a distinct key.
fn tag_conditions(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| tag_condition(&format!("team-{index}"), "support"))
            .collect(),
    )
}

/// `count` or-conditions, each carrying one tag condition of its own.
fn or_conditions(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| {
                json!({
                    "TagConditions": [tag_condition(&format!("team-{index}"), "support")]
                })
            })
            .collect(),
    )
}

/// `count` or-conditions, each carrying `each` tag conditions of its own — so the filter
/// carries `count * (1 + each)` condition entries while every one of its lists stays inside
/// the modelled maximum as long as neither number exceeds it.
fn nested_or_conditions(count: usize, each: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|_| json!({ "TagConditions": tag_conditions(each) }))
            .collect(),
    )
}

/// The request of [`request`] carrying `filter` as its `ListFilter`.
fn filtered(instance: &str, contact: &str, filter: Value) -> Value {
    let mut body = request(instance, Some(contact), None);
    body["ListFilter"] = filter;
    body
}

/// A `ListFilter` whose `CategoriesAttributeFilter` is `condition`.
fn categories_filter(condition: Value) -> Value {
    json!({ "CategoriesAttributeFilter": condition })
}

/// RULE: a not-found answer of this service is a FOUR-member document — the sentence, the
/// numeric HTTP status the answer is carried on, the error shape's own name, and the resource
/// the request addressed, named `InstanceId: <InstanceId> and ContactId: <ContactId>` from the
/// identifiers the request itself carried.
///
/// The rows span what the rule interpolates: the FORM and the length of each identifier.
#[tokio::test]
async fn a_not_found_answer_states_the_services_whole_error_envelope() {
    let emulator = Emulator::new();
    // The one session this instance holds, so the pairs below are every OTHER pair.
    emulator.seed(INSTANCE, CONTACT);
    // (case, the InstanceId named, the ContactId named)
    let rows: [(&str, String, String); 4] = [
        (
            "two guids",
            INSTANCE.to_string(),
            "0d1b2c3d-4e5f-4a6b-8c7d-8e9f0a1b2c3d".to_string(),
        ),
        (
            // The instance's own ARN addresses the SAME instance as the identifier above, so
            // this row names a contact of it that has no session — the instance's one session
            // is read under either form (`realtime_contact_analysis_segments.rs` pins that).
            "the instance's own arn",
            format!(
                "arn:aws:connect:{REGION}:{}:instance/{INSTANCE}",
                ::engine::emulator_account_id()
            ),
            "1e2d3c4b-5a69-4788-9900-a1b2c3d4e5f6".to_string(),
        ),
        (
            "a one-character contact id",
            INSTANCE.to_string(),
            "c".to_string(),
        ),
        (
            // `ContactId` is `@length(min: 1, max: 256)`, so this is the longest one a
            // request may carry.
            "a contact id at the modelled maximum length",
            INSTANCE.to_string(),
            "c".repeat(256),
        ),
    ];

    for (case, instance, contact) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &request(&instance, Some(&contact), None))
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message(),
            NOT_FOUND_MESSAGE,
            "case {case:?}: expected the fixed sentence, got {:?}",
            reply.message()
        );
        assert_eq!(
            reply.body.get("statusCode"),
            Some(&json!(404)),
            "case {case:?}: expected the status as a number, got {:?}",
            reply.body
        );
        assert_eq!(
            reply.body.get("type").and_then(Value::as_str),
            Some("ResourceNotFoundException"),
            "case {case:?}: expected the error shape's own name, got {:?}",
            reply.body
        );
        assert_eq!(
            reply.body.get("resourceId").and_then(Value::as_str),
            Some(format!("InstanceId: {instance} and ContactId: {contact}").as_str()),
            "case {case:?}: expected the addressed resource, got {:?}",
            reply.body
        );
    }
}

/// RULE: the MAXIMUM number of entries a condition list of a `CategoriesAttributeFilter` may
/// carry is a documentation bound and not a server-side check — a request that breaks only that
/// bound reaches the contact lookup, and is answered by what the lookup finds rather than
/// refused.
///
/// The rows span what the rule generalises over: WHICH condition list is over its maximum, how
/// deeply it is nested, how far over the maximum it is, and how many of them are over at once.
/// Each is driven twice: against the contact that HAS a session, and against one that does not.
#[tokio::test]
async fn a_condition_list_over_its_modelled_maximum_reaches_the_lookup() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // (case, the `ListFilter` the request carries)
    let rows: [(&str, Value); 5] = [
        (
            "one past the maximum number of or-conditions",
            categories_filter(json!({ "OrConditions": or_conditions(26) })),
        ),
        (
            "four times the maximum number of or-conditions",
            categories_filter(json!({ "OrConditions": or_conditions(100) })),
        ),
        (
            "an and-condition over the maximum number of tag conditions",
            categories_filter(json!({ "AndCondition": { "TagConditions": tag_conditions(26) } })),
        ),
        (
            "an or-condition element over the maximum number of tag conditions",
            categories_filter(
                json!({ "OrConditions": [{ "TagConditions": tag_conditions(26) }] }),
            ),
        ),
        (
            "several condition lists of the filter over their maximum at once",
            categories_filter(json!({
                "OrConditions": Value::Array(
                    (0..26)
                        .map(|index| {
                            // The first three elements carry a tag-condition list over its own
                            // maximum as well, so four lists are over at once.
                            json!({ "TagConditions": tag_conditions(if index < 3 { 26 } else { 1 }) })
                        })
                        .collect(),
                )
            })),
        ),
    ];

    for (case, filter) in rows {
        let served = emulator
            .list(ACCOUNT_KEY, &filtered(INSTANCE, CONTACT, filter.clone()))
            .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the session to be reported, got {} {:?} with {:?}",
            served.status, served.error_code, served.body
        );
        assert!(
            served.body.get("Segments").is_some(),
            "case {case:?}: expected the reported page, got {:?}",
            served.body
        );

        // The same filter against a contact with no session: the lookup's own refusal, which
        // is only reachable once the request has passed the body stage.
        let unknown = "7a6b5c4d-3e2f-4a1b-8c9d-0e1f2a3b4c5d";
        let refused = emulator
            .list(ACCOUNT_KEY, &filtered(INSTANCE, unknown, filter))
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the lookup's own refusal, got {} {:?} with {:?}",
            refused.status,
            refused.error_code,
            refused.body
        );
        assert_eq!(
            refused.message(),
            NOT_FOUND_MESSAGE,
            "case {case:?}: expected the fixed sentence, got {:?}",
            refused.message()
        );
    }
}

/// RULE: a request that breaks a requirement this service DOES apply beside an over-long
/// condition list is refused for the applied requirement ALONE — the finding list states no
/// complaint about the list's length.
///
/// The rows span the clause classes a condition can break — a length minimum, a length maximum
/// and an enumerated value set — each stated at a different depth of the filter.
#[tokio::test]
async fn a_refusal_beside_an_over_long_condition_list_states_the_applied_requirement_alone() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let over_long_key = "k".repeat(129);
    // (case, the `ListFilter` the request carries, the whole finding list expected)
    let rows: [(&str, Value, String); 3] = [
        (
            "an empty tag key beside an over-long or-conditions list",
            categories_filter(json!({
                "OrConditions": Value::Array(
                    std::iter::once(json!({ "TagConditions": [tag_condition("", "support")] }))
                        .chain((1..26).map(|_| json!({ "TagConditions": tag_conditions(1) })))
                        .collect(),
                )
            })),
            r#"Invalid request body: [string "" is too short (length: 0, required minimum: 1)]"#
                .to_string(),
        ),
        (
            "a tag key over its maximum beside an over-long tag-condition list",
            categories_filter(json!({
                "AndCondition": {
                    "TagConditions": Value::Array(
                        std::iter::once(tag_condition(&over_long_key, "support"))
                            .chain((1..26).map(|index| {
                                tag_condition(&format!("team-{index}"), "support")
                            }))
                            .collect(),
                    )
                }
            })),
            format!(
                r#"Invalid request body: [string "{over_long_key}" is too long (length: 129, maximum allowed: 128)]"#
            ),
        ),
        (
            "a comparison type outside its value set beside an over-long or-conditions list",
            categories_filter(json!({
                "OrConditions": Value::Array(
                    std::iter::once(json!({
                        "TagConditions": [{
                            "TagKey": "team-0",
                            "TagValue": "support",
                            "ComparisonType": "CONTAINS",
                        }]
                    }))
                    .chain((1..26).map(|_| json!({ "TagConditions": tag_conditions(1) })))
                    .collect(),
                )
            })),
            concat!(
                r#"Invalid request body: [instance value ("CONTAINS") not found in enum "#,
                r#"(possible values: ["EQUALS","NOT_EQUALS"])]"#
            )
            .to_string(),
        ),
    ];

    for (case, filter, expected) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &filtered(INSTANCE, CONTACT, filter))
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected 400 InvalidRequestException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
        assert_no_segments(case, &reply);
    }
}

/// RULE: a `TagComparisonType` outside the value set the model declares is refused with the
/// finding that names the submitted value and every value the type admits, while each declared
/// value is served.
///
/// The declared set is `EQUALS` and `NOT_EQUALS`
/// (`smithy_query(query="shape",shape="TagComparisonType")`); the rows span a value outside it,
/// a declared value in the wrong case, the empty string, and both declared values.
#[tokio::test]
async fn a_comparison_type_outside_the_declared_set_is_refused_with_the_whole_set() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // (case, the ComparisonType the condition names, whether the model declares it)
    let rows: [(&str, &str, bool); 5] = [
        ("a comparison the type does not declare", "CONTAINS", false),
        ("a declared value in lower case", "equals", false),
        ("the empty string", "", false),
        ("the equality comparison", "EQUALS", true),
        ("the negated comparison", "NOT_EQUALS", true),
    ];

    for (case, comparison, declared) in rows {
        let filter = categories_filter(json!({
            "TagCondition": {
                "TagKey": "team-0",
                "TagValue": "support",
                "ComparisonType": comparison,
            }
        }));
        let reply = emulator
            .list(ACCOUNT_KEY, &filtered(INSTANCE, CONTACT, filter))
            .await;
        if declared {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected the session to be reported, got {} {:?} with {:?}",
                reply.status, reply.error_code, reply.body
            );
            continue;
        }
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected 400 InvalidRequestException, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        let expected = format!(
            r#"Invalid request body: [instance value ("{comparison}") not found in enum (possible values: ["EQUALS","NOT_EQUALS"])]"#
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// RULE: relaxing the modelled condition-list maximum MOVES the clamp rather than removing it —
/// a filter past this service's own ceiling on how many conditions one request carries into
/// evaluation is refused, so the work a filter drives stays bounded.
///
/// The rows span each side of that ceiling and how the entries are spread over the filter's
/// lists. The ceiling itself is `crate::service`'s, so the rows are expressed as "far past" and
/// "comfortably within" rather than as its exact value.
#[tokio::test]
async fn a_filter_past_the_services_own_ceiling_is_refused() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // (case, the `ListFilter`, whether the filter is evaluated at all)
    let rows: [(&str, Value, bool); 4] = [
        (
            "a filter comfortably within the ceiling",
            categories_filter(json!({ "OrConditions": or_conditions(26) })),
            true,
        ),
        (
            "or-conditions far past the ceiling",
            categories_filter(json!({ "OrConditions": or_conditions(4096) })),
            false,
        ),
        (
            "the nested tag conditions of one or-condition far past it",
            categories_filter(
                json!({ "OrConditions": [{ "TagConditions": tag_conditions(4096) }] }),
            ),
            false,
        ),
        (
            "an and-condition's tag conditions far past it",
            categories_filter(json!({ "AndCondition": { "TagConditions": tag_conditions(4096) } })),
            false,
        ),
    ];

    for (case, filter, evaluated) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &filtered(INSTANCE, CONTACT, filter))
            .await;
        let expected = if evaluated { 200 } else { 400 };
        assert_eq!(
            reply.status, expected,
            "case {case:?}: expected HTTP {expected}, got {} {:?}",
            reply.status, reply.error_code
        );
        if !evaluated {
            assert_eq!(
                reply.error_code, "InvalidRequestException",
                "case {case:?}: expected the modelled refusal, got {:?} with {:?}",
                reply.error_code, reply.body
            );
            // The refusal states the bound the request was measured against — this service's
            // own ceiling — and not the modelled maximum it was not.
            assert_eq!(
                reply.message(),
                r#"Invalid request body: [string "4096 items" is too long (length: 10, maximum allowed: 256)]"#,
                "case {case:?}: expected the clause to state the ceiling that refused it, got \
                 {:?}",
                reply.message()
            );
            assert_no_segments(case, &reply);
        }
    }
}

/// RULE: the ceiling is this service's OWN requirement, so a filter satisfying every modelled
/// maximum is refused all the same once it carries more condition entries than the service
/// evaluates — the refusal states that ceiling and reports nothing of the contact.
///
/// Every row stays inside each condition list's modelled `@length(max: 25)`
/// (`smithy_query(query="shape",shape="CategoriesAttributeFilter,CategoriesAttributeAndCondition")`),
/// so the model's own walk finds nothing to complain about; the rows span each side of the
/// ceiling — at it, one entry past it, and the largest filter those maxima admit (25
/// or-conditions of 25 tag conditions each) — and which of the filter's lists the entries sit
/// in.
#[tokio::test]
async fn a_filter_within_every_modelled_maximum_is_refused_past_the_ceiling() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    // (case, the `ListFilter`, the condition entries it carries, whether it is evaluated)
    let rows: [(&str, Value, usize, bool); 5] = [
        (
            "an and-condition's tag conditions at their modelled maximum",
            categories_filter(json!({ "AndCondition": { "TagConditions": tag_conditions(25) } })),
            26,
            true,
        ),
        (
            "a model-valid filter at the ceiling",
            categories_filter(json!({ "OrConditions": nested_or_conditions(16, 15) })),
            MAX_EVALUATED_CONDITIONS,
            true,
        ),
        (
            "a model-valid filter one entry past the ceiling",
            categories_filter(json!({
                "OrConditions": Value::Array(
                    nested_or_conditions(16, 15)
                        .as_array()
                        .expect("the or-conditions are a list")
                        .iter()
                        .cloned()
                        .chain(std::iter::once(json!({ "TagConditions": [] })))
                        .collect(),
                )
            })),
            MAX_EVALUATED_CONDITIONS + 1,
            false,
        ),
        (
            "the largest filter every modelled maximum admits",
            categories_filter(json!({ "OrConditions": nested_or_conditions(25, 25) })),
            650,
            false,
        ),
        (
            "25 or-conditions of 24 tag conditions each",
            categories_filter(json!({ "OrConditions": nested_or_conditions(25, 24) })),
            625,
            false,
        ),
    ];

    for (case, filter, entries, evaluated) in rows {
        let reply = emulator
            .list(ACCOUNT_KEY, &filtered(INSTANCE, CONTACT, filter))
            .await;
        if evaluated {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: {entries} entries are within the ceiling, so the session must \
                 be reported, got {} {:?} with {:?}",
                reply.status, reply.error_code, reply.body
            );
            assert!(
                reply.body.get("Segments").is_some(),
                "case {case:?}: expected the reported page, got {:?}",
                reply.body
            );
            continue;
        }
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: {entries} entries are past the ceiling, so the modelled refusal is \
             owed, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        // The clause states the bound the request was measured against — this service's own
        // ceiling — and echoes the entries counted over the whole filter.
        let echoed = format!("{entries} items");
        let expected = format!(
            r#"Invalid request body: [string "{echoed}" is too long (length: {}, maximum allowed: {MAX_EVALUATED_CONDITIONS})]"#,
            echoed.chars().count()
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
        assert_no_segments(case, &reply);
    }
}

// ---------------------------------------------------------------------------
// What every answer carries beside the sentence
// ---------------------------------------------------------------------------

/// RULE: every error answer of this service states the status it is carried on — as a NUMBER —
/// and the name of the error shape it is of, beside the sentence, whichever class answered;
/// while a failure of a class this model does NOT declare keeps the body its renderer wrote.
///
/// The rows span what the rule generalises over: the answering class and the status it is
/// carried on, from the lookup's own 404 through a body refused for a modelled clause and a
/// caller the policies refuse, to the front door's own refusal — which no shape of this model
/// declares.
#[tokio::test]
async fn every_modelled_refusal_states_the_services_error_envelope() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let denied = emulator
        .user("envelope_denied_user", Some(&allow_all_but(ACTION)))
        .await;
    let unknown = "0b1c2d3e-4f50-4617-8829-9a0b1c2d3e4f";
    let over_long = "c".repeat(257);
    // (case, the key the call is signed with, the request body, the status, the class, whether
    //  this model declares that class)
    let rows: [(&str, String, Value, u16, &str, bool); 4] = [
        (
            "a contact with no session",
            ACCOUNT_KEY.to_string(),
            request(INSTANCE, Some(unknown), None),
            404,
            "ResourceNotFoundException",
            true,
        ),
        (
            "a body outside a modelled clause",
            ACCOUNT_KEY.to_string(),
            request(INSTANCE, Some("   "), None),
            400,
            "InvalidRequestException",
            true,
        ),
        (
            "a caller the policies refuse",
            denied.access_key_id.clone(),
            request(INSTANCE, Some(CONTACT), None),
            403,
            "AccessDeniedException",
            true,
        ),
        (
            "an address that resolves to no resource",
            ACCOUNT_KEY.to_string(),
            request(INSTANCE, Some(&over_long), None),
            401,
            "UnauthorizedException",
            false,
        ),
    ];

    for (case, key, body, status, class, modelled) in rows {
        let reply = emulator.list(&key, &body).await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (status, class),
            "case {case:?}: expected HTTP {status} {class}, got {} {:?} with {:?}",
            reply.status,
            reply.error_code,
            reply.body
        );
        if !modelled {
            assert_eq!(
                (reply.body.get("statusCode"), reply.body.get("type")),
                (None, None),
                "case {case:?}: a class this model does not declare carries neither member, got \
                 {:?}",
                reply.body
            );
            continue;
        }
        assert_eq!(
            reply.body.get("statusCode"),
            Some(&json!(status)),
            "case {case:?}: expected the status as a number, got {:?}",
            reply.body
        );
        assert_eq!(
            reply.body.get("type").and_then(Value::as_str),
            Some(class),
            "case {case:?}: expected the answering shape's own name, got {:?}",
            reply.body
        );
        assert!(
            !reply.message().is_empty(),
            "case {case:?}: the sentence must be kept beside them, got {:?}",
            reply.body
        );
    }
}

/// RULE: a tag condition of the request's filter states the comparison it is — the tag it reads
/// and the value that tag is compared against — and a filter carrying one that does not is
/// refused `InvalidRequestException` (HTTP 400) with the fixed sentence `Bad request.`, before
/// the contact is looked up.
///
/// The rows span what the rule generalises over: WHICH half of the comparison is left out,
/// WHERE in the filter the condition sits (the single condition, an and-condition's list, a
/// nested or-condition's list), and how many conditions the filter carries beside it. Each row
/// is driven twice — against the contact that HAS a session and against one that does not — so
/// what is pinned is that the filter is judged ahead of the lookup.
#[tokio::test]
async fn a_tag_condition_that_states_no_comparison_is_a_bad_request() {
    let emulator = Emulator::new();
    emulator.seed(INSTANCE, CONTACT);
    let no_session = "0b1c2d3e-4f50-4617-8829-9a0b1c2d3e4f";
    // (case, the `CategoriesAttributeFilter` the request carries, whether it is applicable)
    let rows: [(&str, Value, bool); 8] = [
        (
            "a single condition naming no value",
            json!({ "TagCondition": { "TagKey": "team-0" } }),
            false,
        ),
        (
            "a single condition naming no tag",
            json!({ "TagCondition": { "TagValue": "support" } }),
            false,
        ),
        (
            "a single condition naming neither, with a comparison",
            json!({ "TagCondition": { "ComparisonType": "NOT_EQUALS" } }),
            false,
        ),
        (
            "one of an and-condition's tag conditions naming no value",
            json!({
                "AndCondition": {
                    "TagConditions": [
                        tag_condition("team-0", "support"),
                        json!({ "TagKey": "team-1" }),
                    ]
                }
            }),
            false,
        ),
        (
            "a nested or-condition's tag condition naming no value",
            json!({
                "OrConditions": [
                    { "TagConditions": [tag_condition("team-0", "support")] },
                    { "TagConditions": [{ "TagKey": "team-1" }] },
                ]
            }),
            false,
        ),
        // The control rows: a condition naming both halves is applicable, and the EMPTY STRING
        // is one of the values a tag may be compared against (`TagValue` is `@length(min: 0)`).
        (
            "a single condition naming both halves",
            json!({ "TagCondition": tag_condition("team-0", "support") }),
            true,
        ),
        (
            "a single condition comparing a tag with the empty value",
            json!({ "TagCondition": tag_condition("team-0", "") }),
            true,
        ),
        (
            "every tag condition of a nested or-condition naming both halves",
            json!({ "OrConditions": or_conditions(3) }),
            true,
        ),
    ];

    for (case, filter, applicable) in rows {
        for (seeded, contact) in [("with a session", CONTACT), ("with none", no_session)] {
            let reply = emulator
                .list(
                    ACCOUNT_KEY,
                    &filtered(INSTANCE, contact, categories_filter(filter.clone())),
                )
                .await;
            if applicable {
                // An applicable filter is evaluated, so the answer is the lookup's.
                let expected = if contact == CONTACT { 200 } else { 404 };
                assert_eq!(
                    reply.status, expected,
                    "case {case:?} ({seeded}): expected HTTP {expected}, got {} {:?} with {:?}",
                    reply.status, reply.error_code, reply.body
                );
                continue;
            }
            assert_eq!(
                (reply.status, reply.error_code.as_str(), reply.message()),
                (400, "InvalidRequestException", "Bad request.".to_string()),
                "case {case:?} ({seeded}): expected the fixed refusal of an inapplicable \
                 filter, got {} {:?} with {:?}",
                reply.status,
                reply.error_code,
                reply.body
            );
            // The refusal carries this service's error envelope, like every other modelled
            // failure.
            assert_eq!(
                (
                    reply.body.get("statusCode"),
                    reply.body.get("type").and_then(Value::as_str)
                ),
                (Some(&json!(400)), Some("InvalidRequestException")),
                "case {case:?} ({seeded}): expected the envelope beside the sentence, got {:?}",
                reply.body
            );
            assert_no_segments(case, &reply);
        }
    }
}
