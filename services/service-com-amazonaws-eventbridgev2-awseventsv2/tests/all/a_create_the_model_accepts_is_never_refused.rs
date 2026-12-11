// SPDX-License-Identifier: CC0-1.0

//! Which answer a create of an event bus earns, by CLASS: read where a client reads it, off
//! the `rpcv2Cbor` wire.
//!
//! The rule under test: **a create this service's model accepts, stating the idempotency token
//! this service requires, is SERVED — 200 carrying the whole minted bus — whatever other
//! optional members the request states or omits; the 400 class of this operation is reserved
//! for an input the MODEL itself refuses, for a request stating no value the idempotency-token
//! member could carry (both `InvalidInputException`) and for a breach of the account's quota
//! (`LimitExceededException`), and every other refusal it serves carries its own modelled
//! status.**
//!
//! Where the rule comes from: `smithy_query(query="operation", operation="CreateEventBus")`
//! declares exactly ONE `@required` input member, `Name` (`EventBusName`, `@length` 1..256,
//! `@pattern` `^[A-Za-z0-9][\.\-_A-Za-z0-9]*$`); `ClientToken`, `Description`,
//! `EncryptionConfiguration`, `StorageConfiguration` and `Tags` are all optional, and
//! `ClientToken` is `@idempotencyToken`, documented as "The SDK generates one automatically
//! when the field is omitted". The operation's only 400-class errors are the service-common
//! `InvalidInputException` ("A request parameter is missing or not valid.") and
//! `LimitExceededException`; `ResourceAlreadyExistsException` and
//! `IdempotentParameterMismatchException` are `@httpError` 409.
//!
//! The rows span what the rule generalises over:
//!
//! * which optional members a served create states — only the members the model requires and
//!   the token this service requires, each of the others, and the token at each published bound
//!   of its `@length` and at both ends of its `@pattern`'s character range;
//! * the published bounds of the name grammar and of the retention period;
//! * which CONSTRAINT a refused create breaks, over three different members and both
//!   constraint kinds (`@length`/`@range` and `@pattern`), so the 400 is keyed to the model
//!   rather than to one member, beside the one 400 no constraint states (the token member left
//!   out, whose whole rule is `crate::a_call_states_its_idempotency_token`);
//! * which refusals are NOT 400: a name already taken and a token reused with other
//!   parameters, each on its own modelled status.
//!
//! The quota half of the 400 class is pinned by `crate::event_bus_lifecycle`, which drives a
//! region up to `MAX_EVENT_BUSES`; the constraint envelope's WORDING is pinned by
//! `crate::modelled_input_refusal` and `crate::idempotency_token_value_boundary`. What is
//! pinned here is the division itself: which class of request lands on which status.
//!
//! Nothing here waits on the wall clock: the one wait is for a bus to REPORT `ACTIVE`, polled
//! for that CONDITION under a generous deadline by the shared harness.

use std::collections::HashMap;

use engine::InMemoryEngine;

use service_com_amazonaws_eventbridgev2_awseventsv2 as eventsv2;

use eventsv2::ops::create_event_bus::CreateEventBus;
use eventsv2::ops::describe_event_bus::DescribeEventBus;
use eventsv2::ops::types::{CreateEventBusInput, DescribeEventBusInput, StorageConfiguration};

use crate::modelled_input_refusal::{
    assert_refused, bus_names, fresh_client_token, Wire, CLIENT_TOKEN_MAX,
    INVALID_INPUT_EXCEPTION, REGION,
};

/// The published `@length` maximum of `EventBusName`.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")` — `Name`.
const EVENT_BUS_NAME_MAX: usize = 256;

/// The published `@range` of `RetentionPeriodInDays`.
/// Source: `smithy_query(query="shape", shape="StorageConfiguration")` — 1..365.
const RETENTION_FLOOR: i32 = 1;
const RETENTION_CEILING: i32 = 365;

/// The retention period a bus whose create named no `StorageConfiguration` holds, which every
/// read of it then reports.
const DEFAULT_RETENTION: i32 = eventsv2::state::DEFAULT_RETENTION_PERIOD_IN_DAYS;

/// The lifecycle state a fresh create reports: provisioning is asynchronous, and the operation
/// documents that "the bus is returned in the CREATING state".
/// Source: `smithy_query(query="shape", shape="BusState")`.
const CREATING: &str = "CREATING";

/// The width of the identifier segment of an `EventBusArn`: its `@pattern` pins it at exactly
/// `[a-z0-9]{25}`.
const BUS_ID_LEN: usize = eventsv2::state::BUS_ID_LEN;

/// The status an input the model refuses is served on: `InvalidInputException`'s own
/// `@httpError(400)`.
const INVALID_INPUT_STATUS: u16 = 400;

/// The refusals of this operation that are NOT 400, and the status both shapes declare.
/// Source: `smithy_query(query="operation", operation="CreateEventBus")`.
const RESOURCE_ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";
const IDEMPOTENT_PARAMETER_MISMATCH_EXCEPTION: &str = "IdempotentParameterMismatchException";
const CONFLICT_STATUS: u16 = 409;

/// A create naming `name` and stating a fresh idempotency token — the member the model
/// declares for a retry to replay on — and nothing else: no storage
/// configuration, no description and no tags.
fn create(name: &str) -> CreateEventBusInput {
    CreateEventBusInput {
        name: name.to_string(),
        client_token: Some(fresh_client_token()),
        ..Default::default()
    }
}

/// A create naming `name` and stating no idempotency token at all.
fn create_stating_no_token(name: &str) -> CreateEventBusInput {
    CreateEventBusInput {
        name: name.to_string(),
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// The served half: every create the model accepts
// ---------------------------------------------------------------------------

/// One accepted row: the request, and the retention period the bus it mints must report.
struct Accepted {
    case: &'static str,
    request: CreateEventBusInput,
    /// The bus's EFFECTIVE retention period: what the row asked for, or the service default
    /// where it asked for nothing.
    retention: i32,
}

/// The accepted rows, spanning the optional members, the idempotency-token forms and the
/// published bounds of the name grammar and of the retention period.
fn accepted_rows() -> Vec<Accepted> {
    vec![
        Accepted {
            // The request of the members the model requires and the one this service does.
            case: "naming only the members the create must state",
            request: create("only-the-required-member"),
            retention: DEFAULT_RETENTION,
        },
        Accepted {
            case: "stating an idempotency token of the published length minimum",
            request: CreateEventBusInput {
                client_token: Some("t".to_string()),
                ..create("token-at-the-length-floor")
            },
            retention: DEFAULT_RETENTION,
        },
        Accepted {
            case: "stating an idempotency token of the published length maximum",
            request: CreateEventBusInput {
                client_token: Some("t".repeat(CLIENT_TOKEN_MAX)),
                ..create("token-at-the-length-ceiling")
            },
            retention: DEFAULT_RETENTION,
        },
        Accepted {
            // The two ends of `ClientToken`'s `@pattern` character range: `!` is U+0021 and
            // `~` is U+007E. Source: `smithy_query(query="shape", shape="ClientToken")`.
            case: "stating an idempotency token at both ends of its grammar",
            request: CreateEventBusInput {
                client_token: Some("!~".to_string()),
                ..create("token-at-the-grammar-ends")
            },
            retention: DEFAULT_RETENTION,
        },
        Accepted {
            case: "stating every other optional member",
            request: CreateEventBusInput {
                description: Some("a bus described by its create".to_string()),
                tags: Some(HashMap::from([("owner".to_string(), "orders".to_string())])),
                storage_configuration: Some(StorageConfiguration {
                    retention_period_in_days: Some(30),
                }),
                ..create("every-optional-member")
            },
            retention: 30,
        },
        Accepted {
            case: "a retention period at the published floor",
            request: CreateEventBusInput {
                storage_configuration: Some(StorageConfiguration {
                    retention_period_in_days: Some(RETENTION_FLOOR),
                }),
                ..create("retention-at-the-floor")
            },
            retention: RETENTION_FLOOR,
        },
        Accepted {
            case: "a retention period at the published ceiling",
            request: CreateEventBusInput {
                storage_configuration: Some(StorageConfiguration {
                    retention_period_in_days: Some(RETENTION_CEILING),
                }),
                ..create("retention-at-the-ceiling")
            },
            retention: RETENTION_CEILING,
        },
        Accepted {
            case: "the shortest name the grammar admits",
            request: create("A"),
            retention: DEFAULT_RETENTION,
        },
        Accepted {
            case: "a name of exactly the published length maximum",
            request: create(&longest_name()),
            retention: DEFAULT_RETENTION,
        },
        Accepted {
            case: "a name carrying every punctuation character the grammar allows",
            request: create("A.b-c_9"),
            retention: DEFAULT_RETENTION,
        },
    ]
}

/// A name of exactly the published length maximum, built from the grammar the pattern admits.
fn longest_name() -> String {
    let mut name = String::from("A");
    while name.len() < EVENT_BUS_NAME_MAX {
        name.push('b');
    }
    name
}

/// Assert `arn` is the ARN of a bus called `name`: the prefix this service mints under, the
/// name as its own segment, and an identifier segment of the width and alphabet the member's
/// `@pattern` pins.
fn assert_bus_arn(case: &str, arn: &str, name: &str) {
    let prefix = format!(
        "arn:aws:events:{REGION}:{}:event-busv2/{name}/",
        ::engine::emulator_account_id()
    );
    let bus_id = arn.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected an EventBusArn starting {prefix:?}, got {arn:?}")
    });
    assert_eq!(
        bus_id.chars().count(),
        BUS_ID_LEN,
        "case {case:?}: the ARN's identifier segment must be {BUS_ID_LEN} characters, got \
         {bus_id:?} in {arn:?}"
    );
    assert!(
        bus_id
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
        "case {case:?}: the ARN's identifier segment must be lower-case alphanumeric, got \
         {bus_id:?} in {arn:?}"
    );
}

/// Every create the model accepts is served with the whole minted bus — the ARN, the name,
/// `CREATING`, the effective storage configuration and the creation time — backed by a bus its
/// own read reports.
#[tokio::test]
async fn a_create_the_model_accepts_is_served_with_the_whole_minted_bus() {
    let wire = Wire::new();
    let mut minted: Vec<(&'static str, String)> = Vec::new();

    for row in accepted_rows() {
        let case = row.case;
        let name = row.request.name.clone();
        // `Wire::ok` holds the answer to 200: a create the model accepts earns no refusal.
        let created = wire
            .ok::<CreateEventBus<InMemoryEngine>>(case, &row.request)
            .await;

        let arn = created.event_bus_arn.clone().unwrap_or_else(|| {
            panic!("case {case:?}: a served create must mint an EventBusArn, got {created:?}")
        });
        assert_bus_arn(case, &arn, &name);
        assert_eq!(
            created.name.as_deref(),
            Some(name.as_str()),
            "case {case:?}: expected the requested Name {name:?}, got {:?}",
            created.name
        );
        assert_eq!(
            created.state.as_deref(),
            Some(CREATING),
            "case {case:?}: a fresh create must report State {CREATING}, got {:?}",
            created.state
        );
        assert!(
            created.creation_time.is_some(),
            "case {case:?}: a served create must report a CreationTime, got {created:?}"
        );
        let storage = created.storage_configuration.clone().unwrap_or_else(|| {
            panic!("case {case:?}: a served create must report a StorageConfiguration, got \
                    {created:?}")
        });
        assert_eq!(
            storage.retention_period_in_days,
            Some(row.retention),
            "case {case:?}: expected RetentionPeriodInDays {:?}, got {:?}",
            row.retention,
            storage.retention_period_in_days
        );
        assert!(
            storage.retention_window_start_time.is_some(),
            "case {case:?}: a served create must report a RetentionWindowStartTime, got \
             {storage:?}"
        );

        // The answer is backed by a stored bus rather than assembled from the request.
        let read = wire
            .ok::<DescribeEventBus<InMemoryEngine>>(
                case,
                &DescribeEventBusInput {
                    event_bus_arn: arn.clone(),
                },
            )
            .await;
        assert_eq!(
            read.name.as_deref(),
            Some(name.as_str()),
            "case {case:?}: the stored bus must carry the requested Name, got {:?}",
            read.name
        );
        assert_eq!(
            read.storage_configuration
                .as_ref()
                .and_then(|stored| stored.retention_period_in_days),
            Some(row.retention),
            "case {case:?}: the stored bus must carry the effective retention period, got {:?}",
            read.storage_configuration
        );
        minted.push((case, arn));
    }

    // Each row minted a bus of its own, and every one of them goes on to REPORT `ACTIVE` —
    // the transition the operation documents — which is what says a create minted a resource
    // with a lifecycle rather than only a response.
    for (index, (case, arn)) in minted.iter().enumerate() {
        for (other_case, other) in minted.iter().skip(index + 1) {
            assert_ne!(
                arn, other,
                "case {case:?}: each create must mint its own bus, but it shares {arn:?} with \
                 case {other_case:?}"
            );
        }
        wire.await_active(case, arn).await;
    }
}

// ---------------------------------------------------------------------------
// The refused half: which class lands on which status
// ---------------------------------------------------------------------------

/// A create is answered 400 only for an input the MODEL refuses, and a refusal that is not
/// about the input carries its own modelled status instead.
#[tokio::test]
async fn a_create_answers_400_only_for_an_input_the_model_refuses() {
    let wire = Wire::new();

    // Each row breaks ONE constraint the model declares, across three members and both
    // constraint kinds. (case, the request, the well-formed name it asked for, if any)
    let rows: Vec<(&str, CreateEventBusInput, Option<&str>)> = vec![
        (
            "a name opening with a character the grammar does not admit",
            create("-leading-hyphen"),
            None,
        ),
        ("a name of zero length", create(""), None),
        (
            "a name one character past the published length maximum",
            create(&"L".repeat(EVENT_BUS_NAME_MAX + 1)),
            None,
        ),
        (
            "a retention period one below the published floor",
            CreateEventBusInput {
                storage_configuration: Some(StorageConfiguration {
                    retention_period_in_days: Some(RETENTION_FLOOR - 1),
                }),
                ..create("below-the-retention-floor")
            },
            Some("below-the-retention-floor"),
        ),
        (
            "a retention period one past the published ceiling",
            CreateEventBusInput {
                storage_configuration: Some(StorageConfiguration {
                    retention_period_in_days: Some(RETENTION_CEILING + 1),
                }),
                ..create("past-the-retention-ceiling")
            },
            Some("past-the-retention-ceiling"),
        ),
        (
            "an idempotency token carrying a character outside its grammar",
            CreateEventBusInput {
                client_token: Some(" ".to_string()),
                ..create("token-outside-the-grammar")
            },
            Some("token-outside-the-grammar"),
        ),
        (
            "an idempotency token one character past its published length maximum",
            CreateEventBusInput {
                client_token: Some("t".repeat(CLIENT_TOKEN_MAX + 1)),
                ..create("token-past-the-length-ceiling")
            },
            Some("token-past-the-length-ceiling"),
        ),
    ];

    let mut asked_for: Vec<String> = Vec::new();
    for (case, request, name) in rows {
        let (status, body) = wire.call::<CreateEventBus<InMemoryEngine>>(&request).await;
        assert_refused(
            case,
            status,
            &body,
            INVALID_INPUT_STATUS,
            INVALID_INPUT_EXCEPTION,
            None,
        );
        if let Some(name) = name {
            asked_for.push(name.to_string());
        }
    }

    // The member the model leaves OPTIONAL: a create stating no idempotency token at all is
    // SERVED, as every request the model accepts is — it is simply idempotent on nothing.
    let case = "a create stating no idempotency token at all";
    let name = "no-token-at-all";
    let served = wire
        .ok::<CreateEventBus<InMemoryEngine>>(case, &create_stating_no_token(name))
        .await;
    let tokenless_arn = served
        .event_bus_arn
        .clone()
        .unwrap_or_else(|| panic!("case {case:?}: expected the minted bus's ARN, got {served:?}"));
    assert_eq!(
        served.name.as_deref(),
        Some(name),
        "case {case:?}: the minted bus carries the requested Name, got {served:?}"
    );

    // A refused create mints nothing, so every well-formed name a refused row asked for is
    // still free afterwards — while the tokenless create above DID mint its bus.
    let case = "what the refused creates left behind";
    let held = bus_names(&wire, case).await;
    for name in &asked_for {
        assert!(
            !held.contains(name),
            "case {case:?}: the refused create of {name:?} must mint no bus, got {held:?}"
        );
    }
    assert!(
        held.contains(&"no-token-at-all".to_string()),
        "case {case:?}: the create the model accepts without a token must mint its bus \
         ({tokenless_arn:?}), got {held:?}"
    );

    // The refusals that are NOT about the input keep their own modelled status: a name already
    // taken and a token reused with other parameters are both 409, not folded into the 400.
    let token = fresh_client_token();
    let case = "the create the conflicts are measured against";
    let taken = "the-name-already-taken";
    let first = wire
        .ok::<CreateEventBus<InMemoryEngine>>(
            case,
            &CreateEventBusInput {
                client_token: Some(token.clone()),
                ..create(taken)
            },
        )
        .await;
    assert!(
        first.event_bus_arn.is_some(),
        "case {case:?}: the create must mint a bus for the conflicts to be about, got {first:?}"
    );

    let case = "a create of a name already taken";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&CreateEventBusInput {
            client_token: Some(fresh_client_token()),
            ..create(taken)
        })
        .await;
    assert_refused(
        case,
        status,
        &body,
        CONFLICT_STATUS,
        RESOURCE_ALREADY_EXISTS_EXCEPTION,
        None,
    );

    let case = "a create reusing a token with other parameters";
    let (status, body) = wire
        .call::<CreateEventBus<InMemoryEngine>>(&CreateEventBusInput {
            client_token: Some(token),
            description: Some("other parameters under the same token".to_string()),
            ..create(taken)
        })
        .await;
    assert_refused(
        case,
        status,
        &body,
        CONFLICT_STATUS,
        IDEMPOTENT_PARAMETER_MISMATCH_EXCEPTION,
        None,
    );
}
