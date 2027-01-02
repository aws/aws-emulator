// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller of a `CreateSubscriber` request make the subscriber
//! it asks for, read where a client reads it: off the `rpcv2Cbor` wire, with IAM
//! and the token service mounted beside this service on ONE engine — the
//! arrangement `core/router/src/lib.rs` assembles them in.
//!
//! RULE: a call on a subscriber is authorized against the ARN THIS SERVICE holds
//! that subscriber under — `…:subscriber/<name>/<id>`, the service-minted id
//! segment included — so an identity-based statement whose `Resource` stops at the
//! subscriber's name covers no call on that subscriber, and the create is refused
//! `AccessDeniedException` (403) with this service's permission refusal, while one
//! whose pattern also spans the id segment admits it. A refused create mints
//! nothing.
//!
//! The rows span that class rather than the one recorded grant: they differ along
//! what the statement's `Resource` element covers (the bare name, the name with
//! any id, a name PREFIX with any id, every resource, another subscriber's name),
//! what its `Action` covers (this operation, every action of this service, another
//! operation of it, the same operation of another service), its `Effect` (an
//! explicit deny beside a wildcard grant) and whether the principal holds a
//! document at all — and, in [`every_kind_of_principal_is_judged_on_its_own_policies`],
//! along the KIND of principal the request speaks for (an assumed-role session, an
//! IAM user signing with a long-term key, the account's own published credential).
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to report
//! `ACTIVE`, polled for that CONDITION under a generous deadline.

use std::sync::Arc;
use std::time::Instant;

use aws_smithy_schema::codec::Codec;
use aws_smithy_schema_server::CborCodec;
use engine::InMemoryEngine;
use serde_json::{json, Value};
use smithy_server_runtime::{DeserializableStruct, MultiServiceRouter, Operation};

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::list_subscribers::ListSubscribers;
use eventsv2::ops::types::{
    CreateEventBusInput, CreateSubscriberInput, DescribeEventBusInput, DescribeSubscriberInput,
    InvokeConfiguration, ListSubscribersInput,
};

use crate::modelled_input_refusal::{
    encoded, fresh_client_token, refusal, rendered, unminted_arn, POLL_DEADLINE, POLL_INTERVAL,
    REGION, WHOLE_PAGE,
};
// The awsQuery form encoder and the XML element reader this suite needs for its
// IAM and token-service calls are the ones `tests/all/sns_subscriber_delivery.rs`
// owns for this test binary, so a request is built and read exactly one way
// across the crate.
use crate::sns_subscriber_delivery::{form_encode, xml_text};

/// The access key id the account's own administrative calls present: neither the
/// token service nor IAM holds a record of it, so it resolves to the account's own
/// published credential — the position AWS account root credentials are in.
pub(crate) const ACCOUNT_KEY: &str = "AKIDTESTONLY";

/// The error shape a caller the policies in force do not permit reads back, and
/// the whole `Message` of that class — fixed text, naming nothing of the request.
/// Source: `smithy_query(query="shape",shape="AccessDeniedException")`, and the
/// wording this service refuses every permission failure with.
pub(crate) const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";
pub(crate) const ACCESS_DENIED_MESSAGE: &str = "Access denied.";

/// The role a subscriber's `InvokeConfiguration` names, and the queue it targets.
/// Nothing is delivered here: both only have to be well-formed values of the
/// calling account.
const DELIVERY_ROLE_ARN: &str = "arn:aws:iam::000000000000:role/event-delivery";
const TARGET_ARN: &str = "arn:aws:sqs:us-west-2:000000000000:authorization-target";

/// Width of the id segment of a `SubscriberArn`: the modelled pattern pins it at
/// exactly `[a-z0-9]{25}`.
/// Source: `smithy_query(query="operation",operation="CreateSubscriber")` —
/// `SubscriberArn`.
const SUBSCRIBER_ID_LEN: usize = 25;

/// Width of the identifier segment of an `EventBusArn`, which the ARN this suite
/// builds for a bus the service never minted has to carry: the modelled pattern
/// pins it at exactly `[a-z0-9]{25}`.
/// Source: `smithy_query(query="operation",operation="CreateEventBus")` —
/// `EventBusArn`.
const BUS_ID_LEN: usize = 25;

/// The name of the one inline policy a row's principal carries, so exactly one
/// document decides each row.
const POLICY_NAME: &str = "scoped";

/// EventBridge V2, IAM and the token service over ONE shared engine.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

pub(crate) fn emulator() -> Emulator {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite signs nothing: the `Authorization` header carries only the
    // credential scope, which is where a service reads the Region and the
    // caller's access key id.
    router.set_request_authentication(false);
    router.register_service(eventsv2::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    Emulator { router }
}

/// The account every ARN below carries.
pub(crate) fn account() -> String {
    ::engine::emulator_account_id().to_string()
}

impl Emulator {
    /// One `rpcv2Cbor` call against this service presenting `access_key_id`, as
    /// its status and body. The access key id is what selects the principal the
    /// request speaks for.
    pub(crate) async fn call<O: Operation>(
        &self,
        access_key_id: &str,
        input: &O::Input,
    ) -> (u16, bytes::Bytes) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/AWSEventsV2/operation/{}", O::NAME))
            .header("host", format!("eventsv2.{REGION}.amazonaws.com"))
            .header("content-type", "application/cbor")
            .header("smithy-protocol", "rpc-v2-cbor")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/events/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(encoded::<O>(input)))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.into_body())
    }

    /// The same call, requiring a 200 and decoding the modelled output.
    pub(crate) async fn ok<O: Operation>(
        &self,
        case: &str,
        access_key_id: &str,
        input: &O::Input,
    ) -> O::Output
    where
        O::Output: DeserializableStruct,
    {
        let (status, body) = self.call::<O>(access_key_id, input).await;
        assert_eq!(
            status,
            200,
            "case {case:?}: {} must answer 200, got {status} with {:?}",
            O::NAME,
            rendered(&body)
        );
        let codec = CborCodec::default();
        let mut deserializer = codec.create_deserializer(&body);
        O::Output::deserialize(&mut deserializer).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: {}'s body must decode as its modelled output, got {error:?}",
                O::NAME
            )
        })
    }

    /// One awsQuery call against IAM or the token service, signed by the account's
    /// own credential, as its status and raw body.
    async fn query(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        parameters: &[(&str, String)],
    ) -> (u16, String) {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in parameters {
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
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=0"
                ),
            )
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// An awsQuery call that must be served.
    async fn query_ok(
        &self,
        case: &str,
        signing_name: &str,
        version: &str,
        action: &str,
        parameters: &[(&str, String)],
    ) -> String {
        let (status, body) = self.query(signing_name, version, action, parameters).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {action} must answer 200, got {status} with {body}"
        );
        body
    }

    /// A bus called `name`, created by the account's own credential and polled
    /// until it REPORTS `ACTIVE` — the state `CreateSubscriber` requires of it.
    pub(crate) async fn active_bus(&self, case: &str, name: &str) -> String {
        let arn = self
            .ok::<CreateEventBus<InMemoryEngine>>(
                case,
                ACCOUNT_KEY,
                &CreateEventBusInput {
                    name: name.to_string(),
                    client_token: Some(fresh_client_token()),
                    ..Default::default()
                },
            )
            .await
            .event_bus_arn
            .unwrap_or_else(|| panic!("case {case:?}: CreateEventBus must report an EventBusArn"));
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let reported = self
                .ok::<DescribeEventBus<InMemoryEngine>>(
                    case,
                    ACCOUNT_KEY,
                    &DescribeEventBusInput {
                        event_bus_arn: arn.clone(),
                    },
                )
                .await
                .state;
            if reported.as_deref() == Some("ACTIVE") {
                return arn;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the bus {arn} never reported ACTIVE, last reported {reported:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// A role called `name` the account may assume, carrying `policy` as its one
    /// inline policy when a row states one; answers the access key id of a session
    /// of it, which is what a request signs as to speak for that principal.
    pub(crate) async fn role_session(
        &self,
        case: &str,
        name: &str,
        policy: Option<&Value>,
    ) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "AWS": format!("arn:aws:iam::{}:root", account()) },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        self.query_ok(
            case,
            "iam",
            "2010-05-08",
            "CreateRole",
            &[
                ("RoleName", name.to_string()),
                ("AssumeRolePolicyDocument", trust),
            ],
        )
        .await;
        if let Some(policy) = policy {
            self.query_ok(
                case,
                "iam",
                "2010-05-08",
                "PutRolePolicy",
                &[
                    ("RoleName", name.to_string()),
                    ("PolicyName", POLICY_NAME.to_string()),
                    ("PolicyDocument", policy.to_string()),
                ],
            )
            .await;
        }
        let assumed = self
            .query_ok(
                case,
                "sts",
                "2011-06-15",
                "AssumeRole",
                &[
                    (
                        "RoleArn",
                        format!("arn:aws:iam::{}:role/{name}", account()),
                    ),
                    ("RoleSessionName", "probe".to_string()),
                ],
            )
            .await;
        xml_text(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("case {case:?}: AssumeRole answered no AccessKeyId: {assumed}"))
    }

    /// An IAM user called `name` carrying `policy` as its one inline policy;
    /// answers the access key id of a LONG-TERM key minted for it.
    pub(crate) async fn user_key(&self, case: &str, name: &str, policy: Option<&Value>) -> String {
        self.query_ok(
            case,
            "iam",
            "2010-05-08",
            "CreateUser",
            &[("UserName", name.to_string())],
        )
        .await;
        if let Some(policy) = policy {
            self.query_ok(
                case,
                "iam",
                "2010-05-08",
                "PutUserPolicy",
                &[
                    ("UserName", name.to_string()),
                    ("PolicyName", POLICY_NAME.to_string()),
                    ("PolicyDocument", policy.to_string()),
                ],
            )
            .await;
        }
        let minted = self
            .query_ok(
                case,
                "iam",
                "2010-05-08",
                "CreateAccessKey",
                &[("UserName", name.to_string())],
            )
            .await;
        xml_text(&minted, "AccessKeyId")
            .unwrap_or_else(|| panic!("case {case:?}: CreateAccessKey answered no AccessKeyId: {minted}"))
    }

    /// The names of every subscriber the account holds on `bus`.
    async fn subscriber_names(&self, case: &str, bus: &str) -> Vec<String> {
        self.ok::<ListSubscribers<InMemoryEngine>>(
            case,
            ACCOUNT_KEY,
            &ListSubscribersInput {
                event_bus_arn: Some(bus.to_string()),
                max_results: WHOLE_PAGE,
                ..Default::default()
            },
        )
        .await
        .subscribers
        .unwrap_or_default()
        .into_iter()
        .filter_map(|held| held.name)
        .collect()
    }
}

/// An identity-based document holding one statement: `effect` on `action` over
/// `resource`.
fn document(effect: &str, action: &str, resource: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": effect, "Action": action, "Resource": resource }],
    })
}

/// The ARN form a policy names a subscriber resource by, for the `resource` part
/// a row states: this service holds a subscriber under
/// `arn:aws:events:<region>:<account>:subscriber/<name>/<id>`.
fn subscriber_resource(resource: &str) -> String {
    format!("arn:aws:events:{REGION}:{}:subscriber/{resource}", account())
}

/// The create one row drives: a subscriber called `name` on `bus`.
fn create(name: &str, bus: &str) -> CreateSubscriberInput {
    CreateSubscriberInput {
        name: name.to_string(),
        event_bus_arn: bus.to_string(),
        invoke_configuration: InvokeConfiguration {
            role_arn: DELIVERY_ROLE_ARN.to_string(),
            target_arn: TARGET_ARN.to_string(),
            ..Default::default()
        },
        client_token: Some(fresh_client_token()),
        ..Default::default()
    }
}

/// Assert the create `access_key_id` drives for `name` on `bus` ends as `allowed`
/// says, and that what it left behind matches: an allowed create mints the
/// subscriber its ARN names and a read of that ARN reports it, while a refused one
/// mints nothing at all.
async fn assert_create(
    emulator: &Emulator,
    case: &str,
    access_key_id: &str,
    name: &str,
    bus: &str,
    allowed: bool,
) {
    let (status, body) = emulator
        .call::<CreateSubscriber<InMemoryEngine>>(access_key_id, &create(name, bus))
        .await;
    if !allowed {
        let (code, message) = refusal(case, &body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (403, ACCESS_DENIED_EXCEPTION, ACCESS_DENIED_MESSAGE),
            "case {case:?}: a create the policies in force do not permit must be refused \
             AccessDeniedException (403) with this service's permission refusal, got {status} \
             with {:?}",
            rendered(&body)
        );
        let held = emulator.subscriber_names(case, bus).await;
        assert!(
            !held.iter().any(|reported| reported == name),
            "case {case:?}: a refused create must mint nothing, but {name:?} is held: {held:?}"
        );
        return;
    }
    assert_eq!(
        status,
        200,
        "case {case:?}: a create the policies in force permit must be served, got {status} with \
         {:?}",
        rendered(&body)
    );
    let codec = CborCodec::default();
    let mut deserializer = codec.create_deserializer(&body);
    let created = <CreateSubscriber<InMemoryEngine> as Operation>::Output::deserialize(
        &mut deserializer,
    )
    .unwrap_or_else(|error| panic!("case {case:?}: the create's body must decode: {error:?}"));
    let arn = created
        .subscriber_arn
        .unwrap_or_else(|| panic!("case {case:?}: the create must report a SubscriberArn"));
    assert_minted(case, &arn, name);
    // ROUND TRIP: the ARN the create reported names a subscriber this service
    // holds, which a read of it reports.
    let described = emulator
        .ok::<DescribeSubscriber<InMemoryEngine>>(
            case,
            ACCOUNT_KEY,
            &DescribeSubscriberInput {
                subscriber_arn: arn.clone(),
            },
        )
        .await;
    assert_eq!(
        (described.subscriber_arn.as_deref(), described.name.as_deref()),
        (Some(arn.as_str()), Some(name)),
        "case {case:?}: the read of {arn} must report the subscriber the create minted, got \
         {described:?}"
    );
}

/// Assert `arn` is the ARN this service holds a subscriber called `name` under:
/// `…:subscriber/<name>/<id>`, with an id segment of the modelled width — the
/// segment a grant stopping at the name never covers.
fn assert_minted(case: &str, arn: &str, name: &str) {
    let prefix = subscriber_resource(&format!("{name}/"));
    let id = arn.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected a minted ARN opening {prefix:?}, got {arn:?}")
    });
    assert!(
        id.len() == SUBSCRIBER_ID_LEN
            && id
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case {case:?}: expected a [a-z0-9]{{{SUBSCRIBER_ID_LEN}}} id segment, got {id:?}"
    );
}

/// RULE: the create is judged against the ARN this service will hold the subscriber
/// under — `subscriber/<name>/<id>` — so a statement whose `Resource` stops at the
/// name covers it not at all, while one whose pattern also spans the id segment
/// does.
#[tokio::test(flavor = "current_thread")]
async fn a_grant_stopping_at_the_subscriber_name_admits_no_create() {
    let emulator = emulator();
    let bus = emulator.active_bus("setup", "authorization-bus").await;

    // Each row: the name the create asks for, what the one statement in force
    // says about it, and whether the create is then served. Each row asks for a
    // name of its own — differing in length and in the punctuation
    // `SubscriberName` allows — so no row's outcome depends on another's, and
    // each is decided on its own document alone.
    let rows: [(&str, &str, Option<Value>, bool); 9] = [
        (
            "a grant stopping at the subscriber's name",
            "orders-feed",
            Some(document(
                "Allow",
                "events:CreateSubscriber",
                &subscriber_resource("orders-feed"),
            )),
            false,
        ),
        (
            "a grant on that name with any id",
            "orders.feed.2026",
            Some(document(
                "Allow",
                "events:CreateSubscriber",
                &subscriber_resource("orders.feed.2026/*"),
            )),
            true,
        ),
        (
            "a prefix grant spanning the name and the id",
            "orders_feed_eu",
            Some(document(
                "Allow",
                "events:CreateSubscriber",
                &subscriber_resource("orders_*/*"),
            )),
            true,
        ),
        (
            "a grant on every resource",
            "a",
            Some(document("Allow", "events:CreateSubscriber", "*")),
            true,
        ),
        (
            "a grant on every action of this service",
            "every-action",
            Some(document(
                "Allow",
                "events:*",
                &subscriber_resource("every-action/*"),
            )),
            true,
        ),
        (
            "a grant stopping at ANOTHER subscriber's name",
            "elsewhere-feed",
            Some(document(
                "Allow",
                "events:CreateSubscriber",
                &subscriber_resource("elsewhere"),
            )),
            false,
        ),
        (
            "a grant for another operation of this service",
            "other-action",
            Some(document("Allow", "events:DeleteSubscriber", "*")),
            false,
        ),
        (
            "an explicit deny beside a grant on every resource",
            "denied-feed",
            Some(json!({
                "Version": "2012-10-17",
                "Statement": [
                    { "Effect": "Allow", "Action": "events:*", "Resource": "*" },
                    {
                        "Effect": "Deny",
                        "Action": "events:CreateSubscriber",
                        "Resource": subscriber_resource("denied-feed/*"),
                    },
                ],
            })),
            false,
        ),
        ("no document at all", "no-grant-feed", None, false),
    ];

    for (index, (case, name, policy, allowed)) in rows.into_iter().enumerate() {
        let key = emulator
            .role_session(case, &format!("caller-{index}"), policy.as_ref())
            .await;
        assert_create(&emulator, case, &key, name, &bus, allowed).await;
    }
}

/// RULE, the other half of where the decision is taken: authorization is decided
/// ahead of the bus the request names being resolved, so a caller the policies in
/// force do not permit reads the SAME refusal whether or not that bus exists —
/// it learns nothing about this account's buses, not even whether one is there.
#[tokio::test(flavor = "current_thread")]
async fn a_caller_holding_no_grant_is_refused_before_the_bus_is_resolved() {
    let emulator = emulator();
    let bus = emulator.active_bus("setup", "ordering-bus").await;
    // The one grant in force stops at the subscriber's name, so no create below
    // is permitted whatever bus it names.
    let key = emulator
        .role_session(
            "setup",
            "ordering-caller",
            Some(&document(
                "Allow",
                "events:CreateSubscriber",
                &subscriber_resource("ordering-feed"),
            )),
        )
        .await;

    // Each row: the bus the create names, and whether this emulator holds it. The
    // second is a well-formed `EventBusArn` carrying an identifier this service
    // never minted, which a permitted create would be refused
    // `ResourceNotFoundException` (404) for.
    let rows: [(&str, String); 2] = [
        ("the bus the account holds", bus),
        (
            "a well-formed bus ARN this service never minted",
            unminted_arn(REGION, "ordering-bus", &"z".repeat(BUS_ID_LEN)),
        ),
    ];
    for (case, event_bus_arn) in rows {
        let (status, body) = emulator
            .call::<CreateSubscriber<InMemoryEngine>>(&key, &create("ordering-feed", &event_bus_arn))
            .await;
        let (code, message) = refusal(case, &body);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (403, ACCESS_DENIED_EXCEPTION, ACCESS_DENIED_MESSAGE),
            "case {case:?}: a caller the policies in force do not permit must read the same \
             permission refusal whether or not the bus it named exists, got {status} with {:?}",
            rendered(&body)
        );
    }
}

/// RULE: the decision is taken on the policies in force on the principal the
/// request's access key id speaks for, whichever kind of principal that is — and
/// the account's own published credential, which holds no IAM policies, is not
/// bounded by it.
#[tokio::test(flavor = "current_thread")]
async fn every_kind_of_principal_is_judged_on_its_own_policies() {
    let emulator = emulator();
    let bus = emulator.active_bus("setup", "principal-kinds-bus").await;

    // One grant stopping at the name and one spanning the id, over the name the
    // row that holds it asks for.
    let name_grant = |name: &str| {
        document(
            "Allow",
            "events:CreateSubscriber",
            &subscriber_resource(name),
        )
    };
    let id_grant = |name: &str| {
        document(
            "Allow",
            "events:CreateSubscriber",
            &subscriber_resource(&format!("{name}/*")),
        )
    };

    let session_denied = emulator
        .role_session(
            "a role session under a name-scoped grant",
            "session-denied",
            Some(&name_grant("session-name-scoped")),
        )
        .await;
    let session_allowed = emulator
        .role_session(
            "a role session under an id-spanning grant",
            "session-allowed",
            Some(&id_grant("session-id-spanning")),
        )
        .await;
    let user_denied = emulator
        .user_key(
            "a user under a name-scoped grant",
            "user-denied",
            Some(&name_grant("user-name-scoped")),
        )
        .await;
    let user_allowed = emulator
        .user_key(
            "a user under an id-spanning grant",
            "user-allowed",
            Some(&id_grant("user-id-spanning")),
        )
        .await;

    let rows: [(&str, String, &str, bool); 5] = [
        (
            "a role session under a grant stopping at the name",
            session_denied,
            "session-name-scoped",
            false,
        ),
        (
            "a role session under a grant spanning the id",
            session_allowed,
            "session-id-spanning",
            true,
        ),
        (
            "an IAM user under a grant stopping at the name",
            user_denied,
            "user-name-scoped",
            false,
        ),
        (
            "an IAM user under a grant spanning the id",
            user_allowed,
            "user-id-spanning",
            true,
        ),
        (
            "the account's own published credential",
            ACCOUNT_KEY.to_string(),
            "account-credential",
            true,
        ),
    ];

    for (case, key, name, allowed) in rows {
        assert_create(&emulator, case, &key, name, &bus, allowed).await;
    }
}
