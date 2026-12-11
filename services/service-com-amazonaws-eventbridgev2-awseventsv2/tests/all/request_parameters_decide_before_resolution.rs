// SPDX-License-Identifier: CC0-1.0

//! What this service decides from the REQUEST before it looks at the resources the request
//! names, read where a client reads it: off the `rpcv2Cbor` wire.
//!
//! RULE 1 — a request parameter that is not valid is decided from the request ALONE, so it
//! is answered before the store is consulted: a request that is both malformed and
//! addressed at a resource that is not there is refused `400` `InvalidInputException` for
//! the parameter, never `404` for the resource, and nothing of it is written. The
//! complement holds too: the same request with valid parameters is refused for the resource
//! it names, so re-ordering the parameter readings takes nothing away from the not-found
//! path. `InvalidInputException` is the error this service's model declares for "A request
//! parameter is missing or not valid." (`smithy_query(query="operation",
//! operation="CreateEventSource,CreateSubscriber,UpdateSubscriber")` lists it on each of
//! them, `@httpError` 400, beside `ResourceNotFoundException`'s 404).
//!
//! RULE 2 — the idempotency token each create models (`ClientToken`, `@idempotencyToken`
//! with `@length` 1..64 and `@pattern` `^[\u0021-\u007E]+$`:
//! `smithy_query(query="shape", shape="ClientToken")`) must carry a value the member can hold:
//! a request stating a value outside the member's own constraints is refused `400`
//! `InvalidInputException` in AWS's constraint envelope, while one stating the member not at
//! all is SERVED, the model leaving it optional.
//! Because the value is read from the REQUEST alone it is decided before the bus the request
//! names is resolved — which is RULE 1 again, now over the parameter every create takes
//! (`crate::a_call_omitting_the_idempotency_token_is_served` and
//! `crate::idempotency_token_value_boundary` span the rule over every call taking the
//! member). A create refused under this rule mints nothing, whichever create it is.
//!
//! The rows span what each rule generalises over: every operation of this service that both
//! validates a parameter of its own and resolves a resource the request names; the parameter
//! classes each of them reads (a pattern that is not a document, a pattern setting a
//! service-owned key, a filter configuration stating no filters); and, for the token, each of
//! the three creates, each class of stated value (empty, outside the grammar, past the length
//! maximum, usable) and the absence of the member.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`,
//! polled under a generous deadline by the shared harness.

use engine::InMemoryEngine;
use smithy_server_runtime::Operation;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::create_event_source::CreateEventSource;
use eventsv2::ops::create_subscriber::CreateSubscriber;
use eventsv2::ops::types::{
    AwsServiceEventsSourceConfiguration, CreateEventBusInput, CreateEventSourceInput,
    CreateSubscriberInput, EventSourceConfiguration, FilterConfiguration, InvokeConfiguration,
    UpdateSubscriberInput,
};
use eventsv2::ops::update_subscriber::UpdateSubscriber;

use crate::modelled_input_refusal::{
    assert_refused, bus_names, clause, constraint_envelope, encoded, must_match, refusal, rendered,
    source_names, subscriber_names, unminted_arn, Wire, CLIENT_TOKEN_MAX, CLIENT_TOKEN_PATTERN,
    INVALID_INPUT_EXCEPTION, REGION, RESOURCE_NOT_FOUND_EXCEPTION,
};

/// The account the emulator mints ARNs under.
const ACCOUNT: &str = "000000000000";

/// The role a subscriber's `InvokeConfiguration` names, of the modelled `RoleArn` shape.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/event-delivery";

/// The target a subscriber's `InvokeConfiguration` delivers to, of the modelled `TargetArn`
/// shape.
const TARGET_ARN: &str = "arn:aws:sqs:us-west-2:000000000000:ordering-target";

/// The member each create models as its idempotency token.
///
/// Source: `smithy_query(query="operation",
/// operation="CreateEventBus,CreateEventSource,CreateSubscriber")` — every create's input
/// declares `ClientToken`, and the clauses a refusal of a value it cannot carry states name
/// it by the dotted path below.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// The dotted member path a constraint clause about that member names it by.
const CLIENT_TOKEN_PATH: &str = "clientToken";

/// The whole `Message` of the refusal of a forwarding `Pattern` that is not a JSON document.
/// Source: `smithy_query(query="doc", shape="AwsServiceEventsSourceConfiguration",
/// member="Pattern")` — "A filter pattern, as a JSON string".
const PATTERN_NOT_JSON: &str = "Pattern is not valid JSON";

/// The whole `Message` of the refusal of a filter configuration that states no filters.
/// Source: `smithy_query(query="shape", shape="FilterConfiguration")` — "On
/// CreateSubscriber, Filters is required and must contain at least one Filter with a
/// non-empty Pattern."
const FILTERS_REQUIRED: &str = "Filters is required";

/// The one language a `FilterConfiguration` may name.
/// Source: `smithy_query(query="shape", shape="FilterLanguage")`.
const FILTER_LANGUAGE: &str = "EVENT_BRIDGE_PATTERN";

// ---------------------------------------------------------------------------
// The requests the rows are built from
// ---------------------------------------------------------------------------

/// A `CreateEventBusInput` naming `name`, with `client_token` exactly as the row states it.
fn bus_create(name: &str, client_token: Option<&str>) -> CreateEventBusInput {
    CreateEventBusInput {
        name: name.to_string(),
        client_token: client_token.map(str::to_string),
        ..Default::default()
    }
}

/// A `CreateEventSourceInput` on `event_bus_arn` forwarding under `pattern`, with
/// `client_token` exactly as the row states it.
fn source_create(
    name: &str,
    event_bus_arn: &str,
    pattern: Option<&str>,
    client_token: Option<&str>,
) -> CreateEventSourceInput {
    CreateEventSourceInput {
        name: name.to_string(),
        event_bus_arn: event_bus_arn.to_string(),
        configuration: EventSourceConfiguration::AwsServiceEventsConfiguration(
            AwsServiceEventsSourceConfiguration {
                aws_service: "aws.s3".to_string(),
                pattern: pattern.map(str::to_string),
                on_failure_configuration: None,
            },
        ),
        description: None,
        tags: None,
        client_token: client_token.map(str::to_string),
    }
}

/// A `CreateSubscriberInput` on `event_bus_arn` carrying `filter_configuration`, with
/// `client_token` exactly as the row states it.
fn subscriber_create(
    name: &str,
    event_bus_arn: &str,
    filter_configuration: Option<FilterConfiguration>,
    client_token: Option<&str>,
) -> CreateSubscriberInput {
    CreateSubscriberInput {
        name: name.to_string(),
        event_bus_arn: event_bus_arn.to_string(),
        invoke_configuration: InvokeConfiguration {
            role_arn: ROLE_ARN.to_string(),
            target_arn: TARGET_ARN.to_string(),
            ..Default::default()
        },
        filter_configuration,
        client_token: client_token.map(str::to_string),
        ..Default::default()
    }
}

/// A `FilterConfiguration` that is NOT the empty shape — it names the language — and states
/// no filters, which is the one thing the shape's own documentation refuses.
fn filterless_configuration() -> FilterConfiguration {
    FilterConfiguration {
        language: Some(FILTER_LANGUAGE.to_string()),
        filters: None,
    }
}

/// A well-formed `SubscriberArn` this service never minted: the identifier segment is the 25
/// characters the modelled pattern pins.
/// Source: `smithy_query(query="shape", shape="SubscriberArn")`.
fn unminted_subscriber(name: &str) -> String {
    format!("arn:aws:events:{REGION}:{ACCOUNT}:subscriber/{name}/aaaaaaaaaaaaaaaaaaaaaaaaa")
}

// ---------------------------------------------------------------------------
// Reading the store back
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// RULE 1: a bad parameter is decided before the resource the request names
// ---------------------------------------------------------------------------

/// RULE 1 over the operations that both read a parameter of their own and resolve a resource
/// the request names, and over the parameter classes each of them reads: a request that is
/// malformed AND addressed at a resource that is not there is refused for the PARAMETER.
#[tokio::test]
async fn a_bad_parameter_is_refused_before_the_resource_the_request_names_is_resolved() {
    let wire = Wire::new();
    let live = wire.active_bus("the bus the complements address", "ordering-bus").await;
    let absent_bus = unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz");
    let absent_subscriber = unminted_subscriber("no-such-subscriber");

    // (case, operation, the request body, the whole Message expected)
    let rows: Vec<(&str, &str, Vec<u8>, &str)> = vec![
        (
            "a forwarding pattern that is not a document, on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&source_create(
                "unparseable-pattern-source",
                &absent_bus,
                Some("not a document"),
                Some("a-token"),
            )),
            PATTERN_NOT_JSON,
        ),
        (
            // A second parameter class of the same operation, so the rule is not keyed to
            // one reading: the key this source's forwarding rule sets itself.
            "a forwarding pattern setting a service-owned key, on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&source_create(
                "reserved-key-source",
                &absent_bus,
                Some(r#"{"source":["demo.app"]}"#),
                Some("a-token"),
            )),
            "Pattern must not set the key 'source'; the forwarding rule sets it from the \
             requested AwsService and the source account and region",
        ),
        (
            "a filter configuration stating no filters, on a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&subscriber_create(
                "filterless-subscriber",
                &absent_bus,
                Some(filterless_configuration()),
                Some("a-token"),
            )),
            FILTERS_REQUIRED,
        ),
        (
            "a filter configuration stating no filters, on a subscriber that does not exist",
            UpdateSubscriber::<InMemoryEngine>::NAME,
            encoded::<UpdateSubscriber<InMemoryEngine>>(&UpdateSubscriberInput {
                subscriber_arn: absent_subscriber.clone(),
                filter_configuration: Some(filterless_configuration()),
                ..Default::default()
            }),
            FILTERS_REQUIRED,
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, body) = wire.send(operation, body).await;
        assert_refused(
            case,
            status,
            &body,
            400,
            INVALID_INPUT_EXCEPTION,
            Some(expected),
        );
    }

    // The complement: with its parameters valid, the SAME request is refused for the
    // resource it names, and that refusal names it.
    let complements: Vec<(&str, &str, Vec<u8>, &str)> = vec![
        (
            "a well-formed create naming a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&source_create(
                "orphan-source",
                &absent_bus,
                Some(r#"{"detail-type":["OrderPlaced"]}"#),
                Some("another-token"),
            )),
            "no-such-bus",
        ),
        (
            "a well-formed subscriber create naming a bus that does not exist",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&subscriber_create(
                "orphan-subscriber",
                &absent_bus,
                None,
                Some("another-token"),
            )),
            "no-such-bus",
        ),
        (
            "a well-formed update naming a subscriber that does not exist",
            UpdateSubscriber::<InMemoryEngine>::NAME,
            encoded::<UpdateSubscriber<InMemoryEngine>>(&UpdateSubscriberInput {
                subscriber_arn: absent_subscriber.clone(),
                description: Some("a description the update never applies".to_string()),
                ..Default::default()
            }),
            &absent_subscriber,
        ),
    ];

    for (case, operation, body, names) in complements {
        let (status, body) = wire.send(operation, body).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a request valid in every respect but the resource it names must \
             answer 404, got {status} with {:?}",
            rendered(&body)
        );
        let (code, message) = refusal(case, &body);
        assert_eq!(
            code, RESOURCE_NOT_FOUND_EXCEPTION,
            "case {case:?}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} with \
             {message:?}"
        );
        assert!(
            message.contains(names),
            "case {case:?}: the refusal must name the resource the request addressed \
             ({names:?}), got {message:?}"
        );
    }

    // Nothing any refused request named was written: the live bus holds no source and no
    // subscriber of the refused names.
    let case = "what the refused requests left behind";
    let sources = source_names(&wire, case, &live).await;
    assert!(
        sources.is_empty(),
        "case {case:?}: a refused create must mint no event source, got {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &live).await;
    assert!(
        subscribers.is_empty(),
        "case {case:?}: a refused create must mint no subscriber, got {subscribers:?}"
    );
}

/// RULE 1 where the resource the request names DOES resolve but is not yet usable: a
/// malformed request is still refused for its parameter, so the ordering is about the
/// request being read first and not about one not-found path.
#[tokio::test]
async fn a_bad_parameter_is_refused_whether_or_not_the_bus_it_names_resolves() {
    let wire = Wire::new();
    // A bus the create below addresses while it is still provisioning: whichever state it
    // has reached by then, the answer is the parameter refusal.
    let created = wire
        .ok::<CreateEventBus<InMemoryEngine>>(
            "the bus the create addresses",
            &bus_create("still-provisioning-bus", Some("a-bus-token")),
        )
        .await;
    let bus = created
        .event_bus_arn
        .expect("CreateEventBus must report an EventBusArn");

    let case = "a forwarding pattern that is not a document, on a bus that does resolve";
    let (status, body) = wire
        .call::<CreateEventSource<InMemoryEngine>>(&source_create(
            "unparseable-on-live-bus",
            &bus,
            Some("{"),
            Some("a-source-token"),
        ))
        .await;
    assert_refused(
        case,
        status,
        &body,
        400,
        INVALID_INPUT_EXCEPTION,
        Some(PATTERN_NOT_JSON),
    );

    wire.await_active(case, &bus).await;
    let sources = source_names(&wire, case, &bus).await;
    assert!(
        sources.is_empty(),
        "case {case:?}: a refused create must mint no event source, got {sources:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE 2: the idempotency token, and every class of value a request can state
// for it, decided from the request alone
// ---------------------------------------------------------------------------

/// RULE 2 over every create of this service and over each class of value a request can state
/// for the token: the member omitted (refused for the member itself), a value of zero length,
/// a value outside the member's grammar and one past its length maximum (refused in the
/// constraint envelope), each of them before the bus the request names is resolved, and a
/// usable value (served).
#[tokio::test]
async fn a_token_the_member_cannot_carry_is_refused_before_the_bus_is_resolved() {
    let wire = Wire::new();
    let bus = wire.active_bus("the host bus", "token-rule-bus").await;
    let too_long = "t".repeat(CLIENT_TOKEN_MAX + 1);
    let grammar = must_match(CLIENT_TOKEN_PATTERN);
    // A stated value of zero length breaks both constraints the member declares, so the
    // envelope states a clause for each.
    let empty = constraint_envelope(&[
        clause(
            "",
            CLIENT_TOKEN_PATH,
            "Member must have length greater than or equal to 1",
        ),
        clause("", CLIENT_TOKEN_PATH, &grammar),
    ]);

    // (case, operation, the request body, the whole Message expected — empty for a request
    // this service SERVES)
    let rows: Vec<(&str, &str, Vec<u8>, String)> = vec![
        (
            "a bus create stating an empty token",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&bus_create("empty-token-bus", Some(""))),
            empty.clone(),
        ),
        (
            "an event-source create stating an empty token",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&source_create(
                "empty-token-source",
                &bus,
                None,
                Some(""),
            )),
            empty.clone(),
        ),
        (
            "a subscriber create stating an empty token",
            CreateSubscriber::<InMemoryEngine>::NAME,
            encoded::<CreateSubscriber<InMemoryEngine>>(&subscriber_create(
                "empty-token-subscriber",
                &bus,
                None,
                Some(""),
            )),
            empty.clone(),
        ),
        (
            // The value is read from the request alone, so it is refused before the bus the
            // request names is resolved: a request wrong in both ways is refused for the
            // parameter.
            "an event-source create stating an empty token on a bus that does not exist",
            CreateEventSource::<InMemoryEngine>::NAME,
            encoded::<CreateEventSource<InMemoryEngine>>(&source_create(
                "empty-token-orphan-source",
                &unminted_arn(REGION, "no-such-bus", "zzzzzzzzzzzzzzzzzzzzzzzzz"),
                None,
                Some(""),
            )),
            empty,
        ),
        (
            "a bus create stating a token outside the member's grammar",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&bus_create("spaced-token-bus", Some(" "))),
            constraint_envelope(&[clause(" ", CLIENT_TOKEN_PATH, &grammar)]),
        ),
        (
            "a bus create stating a token past the member's length maximum",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&bus_create(
                "long-token-bus",
                Some(&too_long),
            )),
            constraint_envelope(&[clause(
                &too_long,
                CLIENT_TOKEN_PATH,
                &format!("Member must have length less than or equal to {CLIENT_TOKEN_MAX}"),
            )]),
        ),
        (
            "a bus create stating a usable token",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&bus_create(
                "usable-token-bus",
                Some("a-usable-token"),
            )),
            String::new(),
        ),
        (
            // The member stated NOT AT ALL is SERVED: the model leaves it optional, so there
            // is no requirement of this service's own for the request to break — the whole
            // rule is `crate::a_call_omitting_the_idempotency_token_is_served`.
            "a bus create omitting the member altogether",
            CreateEventBus::<InMemoryEngine>::NAME,
            encoded::<CreateEventBus<InMemoryEngine>>(&bus_create("tokenless-bus", None)),
            String::new(),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let (status, body) = wire.send(operation, body).await;
        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: {operation} must serve this request, got {status} with {:?}",
                rendered(&body)
            );
            continue;
        }
        assert_refused(
            case,
            status,
            &body,
            400,
            INVALID_INPUT_EXCEPTION,
            Some(&expected),
        );
    }

    // Every refused create minted nothing, while the served ones did: the names the
    // refusals carried are not in the store and the served ones are.
    let case = "what the refused creates left behind";
    let buses = bus_names(&wire, case).await;
    for refused in ["empty-token-bus", "spaced-token-bus", "long-token-bus"] {
        assert!(
            !buses.contains(&refused.to_string()),
            "case {case:?}: the refused create of {refused:?} must mint no bus, got {buses:?}"
        );
    }
    for served in ["usable-token-bus", "tokenless-bus"] {
        assert!(
            buses.contains(&served.to_string()),
            "case {case:?}: the served create of {served:?} must mint its bus, got {buses:?}"
        );
    }
    let sources = source_names(&wire, case, &bus).await;
    assert!(
        sources.is_empty(),
        "case {case:?}: a create refused for its token must mint no event source, got \
         {sources:?}"
    );
    let subscribers = subscriber_names(&wire, case, &bus).await;
    assert!(
        subscribers.is_empty(),
        "case {case:?}: a create refused for its token must mint no subscriber, got \
         {subscribers:?}"
    );

    // And the member every clause states is the one the model declares, spelled as the dotted
    // path the validating walk reports it at: the member name with its first letter lowered.
    let mut lowered = CLIENT_TOKEN_MEMBER.to_string();
    lowered[..1].make_ascii_lowercase();
    assert_eq!(
        CLIENT_TOKEN_PATH, lowered,
        "a clause names the member the model declares"
    );
}
