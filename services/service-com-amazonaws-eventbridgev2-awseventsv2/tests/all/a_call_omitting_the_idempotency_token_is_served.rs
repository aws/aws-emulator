// SPDX-License-Identifier: CC0-1.0

//! What a call of this service that CAN be idempotent on a token does when the request states
//! that member not at all — read where a client reads it: off the `rpcv2Cbor` wire, and in the
//! store afterwards.
//!
//! The rule under test: **a call whose input declares the idempotency token is SERVED when the
//! request states that member not at all: the member is the model's own optional
//! `@idempotencyToken`, so a call that states none is simply idempotent on nothing and does
//! exactly what it was asked. What the member is held to is its OWN constraints — a value its
//! `@length` 1..64 and `@pattern` exclude earns AWS's constraint envelope
//! (`crate::idempotency_token_value_boundary`) — and nothing else. Because the absence of the
//! member refuses nothing, every resource the request names still decides the call: a create
//! stating no token on a bus that does not exist is answered about the BUS.**
//!
//! Where the rule comes from: `smithy_query(query="shape",
//! shape="CreateEventBusRequest,CreateEventSourceRequest,CreateSubscriberRequest,RotateWebhookCredentialsRequest")`
//! shows `ClientToken` on exactly those four inputs — `@idempotencyToken`, `@length` 1..64,
//! `@pattern` `^[\u0021-\u007E]+$` — marks NONE of them `@required` and documents the member
//! as "The SDK generates one automatically when the field is omitted". An optional member the
//! request omits is not a request parameter that "is missing or not valid", so there is nothing
//! for `InvalidInputException` to be stated about, and the call is answered.
//!
//! The rows span what the rule generalises over:
//!
//! * every call whose input declares the member — the creates of a bus, of an EventSource and
//!   of a subscriber, and the rotation of a webhook credential — so the rule is keyed to the
//!   member rather than to one operation or to creates alone;
//! * what the request carries BESIDE the member: nothing but the members the model requires,
//!   each optional member the shape declares (a description, tags, a storage configuration at
//!   each published bound of its retention period) and the published bounds of the resource
//!   name (the shortest the grammar admits, one of exactly the length maximum, and one
//!   carrying every punctuation character it allows);
//! * whether the resource the request names is there: with the member left out, a create on a
//!   live bus is served and one on a bus that does not exist is answered about that bus, which
//!   is the same answer the request stating a token earns;
//! * what the served call left behind: the resource it minted reads back through its own
//!   Describe, and the rotation that was served replaced the credential that was there;
//! * the operations the member does not appear on: a listing, a read, an update and a delete,
//!   each driven with no token anywhere in the request.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled
//! for that CONDITION under a generous deadline by the shared harness.

use std::collections::HashMap;

use engine::InMemoryEngine;
use smithy_server_runtime::Operation;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::delete_event_bus::DeleteEventBus;
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::describe_event_source::DescribeEventSource;
use eventsv2::ops::describe_subscriber::DescribeSubscriber;
use eventsv2::ops::list_event_buses::ListEventBuses;
use eventsv2::ops::rotate_webhook_credentials::RotateWebhookCredentials;
use eventsv2::ops::types::{
    CreateEventBusInput, DeleteEventBusInput, DescribeEventBusInput, DescribeEventSourceInput,
    DescribeSubscriberInput, ListEventBusesInput, RotateWebhookCredentialsInput,
    StorageConfiguration, UpdateEventBusInput,
};
use eventsv2::ops::update_event_bus::UpdateEventBus;

use crate::modelled_input_refusal::{
    bus_names, create_bus, create_source, create_subscriber, encoded, fresh_client_token, refusal,
    rendered, source_names, subscriber_names, unminted_arn, with_client_token, Wire, REGION,
    RESOURCE_NOT_FOUND_EXCEPTION, WHOLE_PAGE,
};
use crate::webhook_event_source::{static_token, webhook, Webhooks};

/// The status a call answered about a resource that is not there carries:
/// `ResourceNotFoundException`'s own `@httpError(404)`.
const NOT_FOUND_STATUS: u16 = 404;

/// The published `@length` maximum of `EventBusName`.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` — `Name` is
/// `@length` 1..256 with `@pattern` `^[A-Za-z0-9][\.\-_A-Za-z0-9]*$`.
const EVENT_BUS_NAME_MAX: usize = 256;

/// The published `@range` of `RetentionPeriodInDays`.
/// Source: `smithy_query(query="shape", shape="StorageConfiguration")` — 1..365.
const RETENTION_FLOOR: i32 = 1;
const RETENTION_CEILING: i32 = 365;

/// The member every call that is idempotent on a token takes it in, as the model spells it on
/// the wire.
/// Source: `smithy_query(query="shape", shape="CreateEventBusRequest")`.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// The calls whose input the model declares that member on, which are the ones the rows below
/// drive: every other operation of this service never sees it
/// ([`an_operation_that_takes_no_idempotency_token_is_served_without_one`]).
/// Source: `smithy_query(query="digest")` read against each input shape, which is what
/// [`the_calls_that_take_the_member_are_the_ones_the_model_declares_it_on`] asserts.
const CALLS_TAKING_THE_MEMBER: [&str; 4] = [
    "CreateEventBus",
    "CreateEventSource",
    "CreateSubscriber",
    "RotateWebhookCredentials",
];

/// An `EventBusArn` of the modelled grammar that this service never minted, for the rows
/// about a request naming a bus that is not there.
fn absent_bus() -> String {
    unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz")
}

// ---------------------------------------------------------------------------
// Which calls the rule reaches
// ---------------------------------------------------------------------------

/// The calls the rule is about are exactly the ones whose INPUT SHAPE declares the member —
/// read off each operation's own input schema, over every operation this service's model binds,
/// so a call that gains or loses the member is not left to review.
#[tokio::test]
async fn the_calls_that_take_the_member_are_the_ones_the_model_declares_it_on() {
    macro_rules! declaring_the_member {
        ($($module:ident :: $operation:ident),+ $(,)?) => {{
            let mut declaring: Vec<&'static str> = Vec::new();
            $({
                type Op = eventsv2::ops::$module::$operation<InMemoryEngine>;
                let declares = <Op as Operation>::INPUT_SCHEMA
                    .members()
                    .iter()
                    .any(|member| member.member_name() == Some(CLIENT_TOKEN_MEMBER));
                if declares {
                    declaring.push(<Op as Operation>::NAME);
                }
            })+
            declaring
        }};
    }

    // Every operation the model binds.
    // Source: `smithy_query(query="digest")` — the 26 operations bound to `AWSEventsV2`.
    let declaring = declaring_the_member!(
        create_event_bus::CreateEventBus,
        create_event_source::CreateEventSource,
        create_subscriber::CreateSubscriber,
        delete_event_bus::DeleteEventBus,
        delete_event_source::DeleteEventSource,
        delete_resource_policy::DeleteResourcePolicy,
        delete_subscriber::DeleteSubscriber,
        describe_event_bus::DescribeEventBus,
        describe_event_source::DescribeEventSource,
        describe_subscriber::DescribeSubscriber,
        get_resource_policy::GetResourcePolicy,
        list_event_buses::ListEventBuses,
        list_event_sources::ListEventSources,
        list_resource_policies::ListResourcePolicies,
        list_subscribers::ListSubscribers,
        list_tags_for_resource::ListTagsForResource,
        put_events::PutEvents,
        put_raw_events::PutRawEvents,
        put_resource_policy::PutResourcePolicy,
        revoke_resource::RevokeResource,
        rotate_webhook_credentials::RotateWebhookCredentials,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_event_bus::UpdateEventBus,
        update_event_source::UpdateEventSource,
        update_subscriber::UpdateSubscriber,
    );

    let case = "the calls whose input declares the idempotency token";
    assert_eq!(
        declaring,
        CALLS_TAKING_THE_MEMBER.to_vec(),
        "case {case:?}: the rule must reach exactly the calls the model declares the member on, \
         got {declaring:?}"
    );
}

// ---------------------------------------------------------------------------
// The rule, over every create that takes the member
// ---------------------------------------------------------------------------

/// Every create whose input declares the member is SERVED when the request states it not at
/// all, mints its resource — read back through that resource's own Describe — exactly as the
/// same request stating a usable token does.
#[tokio::test]
async fn every_create_that_takes_the_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let host = wire
        .active_bus("the bus the creates address", "token-rule-host-bus")
        .await;

    let case = "a bus create stating the member not at all";
    let minted = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_bus("tokenless-bus", None))
        .await
        .event_bus_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint an EventBusArn"));
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: minted,
            },
        )
        .await;
    assert_eq!(
        read.name.as_deref(),
        Some("tokenless-bus"),
        "case {case:?}: the stored bus must carry the name the create asked for, got {:?}",
        read.name
    );

    let case = "an event-source create stating the member not at all";
    let source_arn = wire
        .ok::<CreateEventSource<InMemoryEngine>>(
            case,
            &create_source("tokenless-source", &host, None),
        )
        .await
        .event_source_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint an EventSourceArn"));
    let read = wire
        .ok::<DescribeEventSource<InMemoryEngine>>(
            case,
            &DescribeEventSourceInput {
                event_source_arn: source_arn,
            },
        )
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(host.as_str()),
        "case {case:?}: the stored source must sit on the bus the create named, got {:?}",
        read.event_bus_arn
    );

    let case = "a subscriber create stating the member not at all";
    let subscriber_arn = wire
        .ok::<CreateSubscriber<InMemoryEngine>>(
            case,
            &create_subscriber("tokenless-subscriber", &host, None),
        )
        .await
        .subscriber_arn
        .unwrap_or_else(|| panic!("case {case:?}: a served create must mint a SubscriberArn"));
    let read = wire
        .ok::<DescribeSubscriber<InMemoryEngine>>(case, &DescribeSubscriberInput { subscriber_arn })
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(host.as_str()),
        "case {case:?}: the stored subscriber must sit on the bus the create named, got {:?}",
        read.event_bus_arn
    );

    // The complement: the same three creates stating a usable token are served too, so the
    // member changes WHAT A RETRY REPLAYS and nothing about whether the call is answered.
    let case = "a bus create stating a usable token";
    wire.ok::<CreateEventBus<InMemoryEngine>>(case, &with_client_token(create_bus("tokened-bus", None)))
        .await;
    let case = "an event-source create stating a usable token";
    wire.ok::<CreateEventSource<InMemoryEngine>>(
        case,
        &with_client_token(create_source("tokened-source", &host, None)),
    )
    .await;
    let case = "a subscriber create stating a usable token";
    wire.ok::<CreateSubscriber<InMemoryEngine>>(
        case,
        &with_client_token(create_subscriber("tokened-subscriber", &host, None)),
    )
    .await;

    let case = "what the served creates left behind";
    let buses = bus_names(&wire, case).await;
    for name in ["tokenless-bus", "tokened-bus"] {
        assert!(
            buses.contains(&name.to_string()),
            "case {case:?}: the served create of {name:?} must mint its bus, got {buses:?}"
        );
    }
    let mut sources = source_names(&wire, case, &host).await;
    sources.sort();
    assert_eq!(
        sources,
        vec!["tokened-source".to_string(), "tokenless-source".to_string()],
        "case {case:?}: the bus must hold both sources the served creates minted"
    );
    let mut subscribers = subscriber_names(&wire, case, &host).await;
    subscribers.sort();
    assert_eq!(
        subscribers,
        vec![
            "tokened-subscriber".to_string(),
            "tokenless-subscriber".to_string()
        ],
        "case {case:?}: the bus must hold both subscribers the served creates minted"
    );
}

/// One row: a bus create that states no token, described by what it carries beside it.
struct BusRow {
    carries: &'static str,
    name: String,
    description: Option<String>,
    tags: Option<HashMap<String, String>>,
    retention: Option<i32>,
}

impl BusRow {
    /// The request this row sends: everything it carries, and no `ClientToken` at all.
    fn request(&self) -> CreateEventBusInput {
        CreateEventBusInput {
            name: self.name.clone(),
            description: self.description.clone(),
            tags: self.tags.clone(),
            storage_configuration: self.retention.map(|days| StorageConfiguration {
                retention_period_in_days: Some(days),
            }),
            client_token: None,
            ..Default::default()
        }
    }
}

/// The rows, spanning the payload a bus create can carry and the published bounds of the name
/// grammar and of the retention period.
fn bus_rows() -> Vec<BusRow> {
    vec![
        BusRow {
            carries: "nothing but the name the model requires",
            name: "plain-create".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a description",
            name: "described-create".to_string(),
            description: Some("a bus the create described".to_string()),
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "tags",
            name: "tagged-create".to_string(),
            description: None,
            tags: Some(HashMap::from([("owner".to_string(), "orders".to_string())])),
            retention: None,
        },
        BusRow {
            carries: "a storage configuration at the published retention floor",
            name: "floor-retention-create".to_string(),
            description: None,
            tags: None,
            retention: Some(RETENTION_FLOOR),
        },
        BusRow {
            carries: "a storage configuration at the published retention ceiling",
            name: "ceiling-retention-create".to_string(),
            description: None,
            tags: None,
            retention: Some(RETENTION_CEILING),
        },
        BusRow {
            carries: "the shortest name the grammar admits",
            name: "a".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a name of exactly the published length maximum",
            name: "n".repeat(EVENT_BUS_NAME_MAX),
            description: None,
            tags: None,
            retention: None,
        },
        BusRow {
            carries: "a name carrying every punctuation character the grammar allows",
            name: "a.b-c_d".to_string(),
            description: None,
            tags: None,
            retention: None,
        },
    ]
}

/// The rule over the PAYLOAD: a bus create stating no token is served whatever else it
/// carries, and the bus it minted is held afterwards.
#[tokio::test]
async fn a_bus_create_is_served_without_the_member_whatever_else_it_carries() {
    let wire = Wire::new();

    for row in bus_rows() {
        let case = format!("a bus create carrying {} and no token", row.carries);
        let created = wire
            .ok::<CreateEventBus<InMemoryEngine>>(&case, &row.request())
            .await;
        assert_eq!(
            created.name.as_ref(),
            Some(&row.name),
            "case {case:?}: a served create must report the name it asked for, got {:?}",
            created.name
        );
    }

    let case = "what the served creates left behind";
    let held = bus_names(&wire, case).await;
    for row in bus_rows() {
        assert!(
            held.contains(&row.name),
            "case {case:?}: the create carrying {} must mint its bus, got {} buses",
            row.carries,
            held.len()
        );
    }
}

// ---------------------------------------------------------------------------
// The resource the request names still decides the call
// ---------------------------------------------------------------------------

/// The member's absence refuses nothing, so a create that states none of it is answered about
/// the BUS it names — exactly as the same request stating a token is.
#[tokio::test]
async fn the_bus_the_request_names_decides_a_create_that_states_no_member() {
    let wire = Wire::new();
    let absent = absent_bus();

    for (case, operation, body) in [
        (
            "an event-source create stating no token, on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&create_source(
                "orphan-source",
                &absent,
                None,
            )),
        ),
        (
            "a subscriber create stating no token, on a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&create_subscriber(
                "orphan-subscriber",
                &absent,
                None,
            )),
        ),
        (
            "an event-source create stating a token, on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&with_client_token(create_source(
                "orphan-source",
                &absent,
                None,
            ))),
        ),
        (
            "a subscriber create stating a token, on a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&with_client_token(create_subscriber(
                "orphan-subscriber",
                &absent,
                None,
            ))),
        ),
    ] {
        let (status, body) = wire.send(operation, body).await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected the bus the request names to decide it, got {status} with \
             {:?}",
            rendered(&body)
        );
        let (code, message) = refusal(case, &body);
        assert_eq!(
            code, RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} with {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The operations the member does not appear on
// ---------------------------------------------------------------------------

/// An operation whose input declares no `ClientToken` is served without one, so the member is
/// read on exactly the calls that take it: a listing, a read, an update and a delete, each
/// driven with no token anywhere in the request.
#[tokio::test]
async fn an_operation_that_takes_no_idempotency_token_is_served_without_one() {
    let wire = Wire::new();
    let case = "the bus the read, the listing, the update and the delete address";
    let bus = wire.active_bus(case, "token-scope-bus").await;

    let case = "ListEventBuses";
    let listed = wire
        .ok::<ListEventBuses<InMemoryEngine>>(
            case,
            &ListEventBusesInput {
                max_results: WHOLE_PAGE,
                ..Default::default()
            },
        )
        .await;
    assert!(
        listed.event_buses.as_ref().is_some_and(|buses| buses
            .iter()
            .any(|held| held.event_bus_arn.as_deref() == Some(bus.as_str()))),
        "case {case:?}: expected the listing to hold the live bus, got {listed:?}"
    );

    let case = "DescribeEventBus";
    let read = wire
        .ok::<DescribeEventBus<InMemoryEngine>>(
            case,
            &DescribeEventBusInput {
                event_bus_arn: bus.clone(),
            },
        )
        .await;
    assert_eq!(
        read.event_bus_arn.as_deref(),
        Some(bus.as_str()),
        "case {case:?}: expected the bus the read addressed, got {:?}",
        read.event_bus_arn
    );

    let case = "UpdateEventBus";
    let updated = wire
        .ok::<UpdateEventBus<InMemoryEngine>>(
            case,
            &UpdateEventBusInput {
                event_bus_arn: bus.clone(),
                description: Some("updated without an idempotency token".to_string()),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        updated.description.as_deref(),
        Some("updated without an idempotency token"),
        "case {case:?}: expected the update to apply what it carried, got {:?}",
        updated.description
    );

    let case = "DeleteEventBus";
    let (status, body) = wire
        .call::<DeleteEventBus<InMemoryEngine>>(&DeleteEventBusInput {
            event_bus_arn: bus.clone(),
        })
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the delete to be served without a token, got {status} with {:?}",
        rendered(&body)
    );
}

// ---------------------------------------------------------------------------
// The call that takes the member and mints no resource
// ---------------------------------------------------------------------------

/// The one call that takes the member and mints no resource — the rotation of a webhook
/// credential — is held to the same rule: a request stating the member not at all ROTATES, and
/// so does the same request stating a token.
#[tokio::test]
async fn a_rotation_that_states_no_token_rotates() {
    let wire = Webhooks::new();
    let case = "the webhook EventSource the rotations address";
    let (source_arn, secret_arn) = wire
        .webhook_source(
            case,
            "token-rule-webhook",
            webhook(static_token(Some("the-first-token"))),
        )
        .await;

    let case = "a rotation stating the member not at all";
    let before = wire.credential(case, &secret_arn).await;
    let rotated = wire
        .ok::<RotateWebhookCredentials<InMemoryEngine>>(
            case,
            &RotateWebhookCredentialsInput {
                event_source_arn: source_arn.clone(),
                credential: None,
                client_token: None,
            },
        )
        .await;
    assert_eq!(
        rotated.secret_arn, secret_arn,
        "case {case:?}: a rotation leaves the SecretArn unchanged, got {:?}",
        rotated.secret_arn
    );
    let tokenless = wire.credential(case, &secret_arn).await;
    assert_ne!(
        tokenless, before,
        "case {case:?}: a served rotation must replace the credential that was there"
    );

    let case = "the same rotation stating a usable token";
    wire.ok::<RotateWebhookCredentials<InMemoryEngine>>(
        case,
        &RotateWebhookCredentialsInput {
            event_source_arn: source_arn,
            credential: None,
            client_token: Some(fresh_client_token()),
        },
    )
    .await;
    assert_ne!(
        wire.credential(case, &secret_arn).await,
        tokenless,
        "case {case:?}: a served rotation must replace the credential that was there"
    );
}

/// The EventSource the rotation names decides it, with the member stated or not: a rotation of
/// an EventSource that does not exist is answered about that EventSource either way.
#[tokio::test]
async fn the_event_source_decides_a_rotation_that_states_no_member() {
    let wire = Webhooks::new();

    // A well-formed `WebhookEventSourceArn` this service never minted: the modelled pattern
    // pins the identifier segment at 25 characters.
    // Source: `smithy_query(query="shape", shape="WebhookEventSourceArn")`.
    let absent = format!(
        "arn:aws:events:{REGION}:000000000000:event-sourcev2/webhook/no-such-source/\
         zzzzzzzzzzzzzzzzzzzzzzzzz"
    );

    for (case, token) in [
        (
            "a rotation stating no token, of an EventSource that does not exist",
            None,
        ),
        (
            "a rotation stating a token, of an EventSource that does not exist",
            Some(fresh_client_token()),
        ),
    ] {
        let (status, body) = wire
            .call::<RotateWebhookCredentials<InMemoryEngine>>(&RotateWebhookCredentialsInput {
                event_source_arn: absent.clone(),
                credential: None,
                client_token: token,
            })
            .await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected the EventSource the request names to decide it, got \
             {status} with {:?}",
            rendered(&body)
        );
        let (code, message) = refusal(case, &body);
        assert_eq!(
            code, RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} with {message:?}"
        );
    }
}
