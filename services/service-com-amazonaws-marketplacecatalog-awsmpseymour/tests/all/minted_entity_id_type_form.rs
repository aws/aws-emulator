// SPDX-License-Identifier: CC0-1.0

//! The FORM of the entity id a change set mints, end to end over HTTP.
//!
//! Every assertion here goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes. Nothing seeds the store: every id read back is one the catalog minted.
//!
//! The rule under test: an id this catalog MINTS for a resource satisfies every member
//! that reports or takes it back, so an entity id is minted in the form the model states
//! for the ids of that entity's own TYPE — the per-type `EntityId` filter `ListEntities`
//! provides for exactly that type takes back the very id the listing reported and selects
//! the entity with it, and the member of another entity's summary that reports an id of
//! that type carries it too. The model states that form per type on the value list each
//! per-type `EntityId` filter takes, in the documented sentence that filter itself carries,
//! and on the members reporting such an id elsewhere (`smithy_query(query="shape",
//! shape="OfferSetEntityIdFilterValueList,OfferEntityIdFilterValueList,\
//! SubsidiaryAuthorizationEntityIdFilter,OfferSummary")`).
//!
//! Nothing here waits a fixed span or asserts on the wall clock: each wait polls the
//! service until the condition it waits for holds, under a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// How long a poll waits for a condition the clock owes before giving up: far longer than
/// any span this service schedules, so a loaded host waits rather than failing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between looks. Only ever slept INSIDE a poll loop.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The form the model states for the ids of each entity type that has a per-type
/// `EntityId` filter: the prefix such an id carries, and how many characters the stated
/// form COUNTS behind that prefix (`None` where it counts none).
///
/// Read off what the model states about the ids of each type — the `@pattern` of the member
/// of the value list that type's filter takes (`smithy_query(query="shape",
/// shape="<Type>EntityIdFilterValueList")`), the sentence the filter itself documents
/// (`smithy_query(query="shape", shape="<Type>EntityIdFilter")`), and the member of another
/// entity's summary that reports an id of that type. Nine of them bind their member with
/// the bare entity-id pattern `^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$` and document no
/// form in words, so they state no prefix at all; `OfferSetEntityIdString` states
/// `^offerset-[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$`; and
/// `SubsidiaryAuthorizationEntityIdFilter` documents "Each ID begins with `subauthz-`
/// followed by 13 alphanumeric characters", the very form
/// `OfferSummary$SubsidiaryAuthorizationId`'s target declares as a pattern,
/// `^subauthz-[a-zA-Z0-9]{13}$` inside `@length(min: 1, max: 22)`.
///
/// An empty prefix with no count is the bare form: the test asserts only the form the model
/// states, never a whole minted value, so the id each case feeds back is the one the
/// catalog itself answered.
const MODELLED_ID_FORM: &[(&str, &str, Option<usize>)] = &[
    ("AmiProduct", "", None),
    ("ContainerProduct", "", None),
    ("DataProduct", "", None),
    ("ExpressPrivateOfferConfiguration", "", None),
    ("MachineLearningProduct", "", None),
    ("Offer", "", None),
    ("OfferSet", "offerset-", None),
    ("PrincipalOffer", "", None),
    ("ResaleAuthorization", "", None),
    ("SaaSProduct", "", None),
    ("SubsidiaryAuthorization", "subauthz-", Some(13)),
];

/// The entity types whose own id a member of ANOTHER entity's summary reports, each paired
/// with that member: `OfferSummary$OfferSetId` reports "the offer set ID of the offer" and
/// `OfferSummary$SubsidiaryAuthorizationId` "the ID of the subsidiary authorization that
/// the offer was created from" (`smithy_query(query="shape", shape="OfferSummary")`). Each
/// member has a filter of its own on `OfferFilters`, named after it.
const REPORTED_BY_AN_OFFER: &[(&str, &str)] = &[
    ("OfferSet", "OfferSetId"),
    ("SubsidiaryAuthorization", "SubsidiaryAuthorizationId"),
];

/// An entity type the model declares no per-type filter for at all, so the ids of its
/// entities are stated by nothing narrower than the service-wide `EntityId` shape — one of
/// the types `ListEntitiesRequest$EntityType` enumerates in prose
/// (`smithy_query(query="doc", shape="ListEntitiesRequest", member="EntityType")`).
const UNSHAPED_ENTITY_TYPE: &str = "Solution";

/// `ExpressPrivateOfferConfigurationEntityIdString`'s `@length(min: 1, max: 255)`, the
/// bound every per-type entity-id shape declares.
const ENTITY_ID_MAX: usize = 255;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> String {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw).to_string()
    }

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one when the member is absent.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The ids the entity summaries of a page carry, in page order.
    fn listed_ids(&self) -> Vec<String> {
        self.list("/EntitySummaryList")
            .iter()
            .map(|summary| summary["EntityId"].as_str().unwrap_or_default().to_string())
            .collect()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

async fn list_entities(router: &MultiServiceRouter, request: Value) -> Answer {
    call(router, "POST", "/ListEntities", Some(request)).await
}

async fn describe_entity(router: &MultiServiceRouter, entity_id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/DescribeEntity?catalog={CATALOG}&entityId={entity_id}"),
        None,
    )
    .await
}

/// The change type that creates an entity of `entity_type`, as this catalog's change-type
/// catalogue names them.
fn create_change_type(entity_type: &str) -> &'static str {
    match entity_type {
        "Offer" | "OfferSet" | "PrincipalOffer" => "CreateOffer",
        "ResaleAuthorization" => "CreateResaleAuthorization",
        _ => "CreateProduct",
    }
}

/// Start a change set of ONE change that names no entity — so the catalog MINTS the id of
/// the entity it creates — carrying `details`, wait for the run to succeed, and answer the
/// id it minted.
///
/// The wait is for the CONDITION the change set reports, under a deadline generous enough
/// for a loaded host.
async fn created_entity_id(
    router: &MultiServiceRouter,
    case: &str,
    entity_type: &str,
    details: Value,
) -> String {
    let started = call(
        router,
        "POST",
        "/StartChangeSet",
        Some(json!({
            "Catalog": CATALOG,
            "ChangeSet": [{
                "ChangeType": create_change_type(entity_type),
                "Entity": {"Type": format!("{entity_type}@1.0")},
                "DetailsDocument": details,
            }],
        })),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: starting the change set that creates the entity must be accepted, \
         got {} with {:?}",
        started.status, started.body
    );
    let change_set_id = started.text("/ChangeSetId");

    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let listed = call(
            router,
            "POST",
            "/ListChangeSets",
            Some(json!({"Catalog": CATALOG, "MaxResults": 20})),
        )
        .await;
        let summary = listed
            .list("/ChangeSetSummaryList")
            .into_iter()
            .find(|item| item["ChangeSetId"].as_str() == Some(change_set_id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the change set {change_set_id} must be listed, got {:?}",
                    listed.body
                )
            });
        let status = summary["Status"].as_str().unwrap_or_default().to_string();
        if status == "SUCCEEDED" {
            let minted = summary["EntityIdList"][0]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                !minted.is_empty(),
                "case {case:?}: the succeeded change set must name the entity it created, \
                 got {summary:?}"
            );
            return minted;
        }
        if status == "FAILED" || status == "CANCELLED" || Instant::now() >= deadline {
            // What the change set refused, member by member, is in the described change.
            let described = call(
                router,
                "GET",
                &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={change_set_id}"),
                None,
            )
            .await;
            panic!(
                "case {case:?}: the change set {change_set_id} must succeed, last reported \
                 {status:?} with {:?}",
                described.body
            );
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The id the catalog mints for a new entity of `entity_type` whose details name only the
/// entity's own name.
async fn minted_entity_id(router: &MultiServiceRouter, case: &str, entity_type: &str) -> String {
    created_entity_id(
        router,
        case,
        entity_type,
        json!({"Name": format!("{entity_type} under test")}),
    )
    .await
}

/// Whether `value` is inside the service-wide `EntityId` form every per-type entity-id
/// shape is built on: `^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$` inside `@length(1, 255)`.
fn is_entity_id(value: &str) -> bool {
    if !(1..=ENTITY_ID_MAX).contains(&value.chars().count()) {
        return false;
    }
    let mut middle = value.chars();
    let (Some(first), Some(last)) = (middle.next(), middle.next_back()) else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && last.is_ascii_alphanumeric()
        && !middle.as_str().is_empty()
        && middle.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '-'))
}

/// The id a change set mints for a new entity is in the form the model states for the ids
/// of that entity's own type, and the per-type `EntityId` filter of exactly that type
/// takes it back and selects the entity the listing just reported.
///
/// The rows differ along what the rule generalises over: the entity TYPE whose id is
/// minted, including the one type whose ids the model states a bare prefix for, the one it
/// states a prefix and a COUNT for, and nine that state no form of their own.
/// `ExpressPrivateOfferConfiguration` is a type the issues behind this test cited no case
/// for.
#[tokio::test]
async fn a_minted_entity_id_is_taken_back_by_its_own_type_filter() {
    for (entity_type, prefix, counted) in MODELLED_ID_FORM {
        let case = format!(
            "{entity_type} ids, stated by the model as {prefix:?} and {counted:?} characters"
        );
        let router = emulator();
        let minted = minted_entity_id(&router, &case, entity_type).await;

        assert!(
            minted.starts_with(prefix),
            "case {case:?}: the minted id must carry the prefix the model states for this \
             type, got {minted:?}"
        );
        if let Some(count) = counted {
            let code = minted.strip_prefix(prefix).unwrap_or_default();
            assert!(
                code.chars().count() == *count && code.chars().all(|c| c.is_ascii_alphanumeric()),
                "case {case:?}: the minted id must carry exactly {count} alphanumerics behind \
                 the stated prefix, got {minted:?}"
            );
        }
        assert!(
            is_entity_id(&minted),
            "case {case:?}: the minted id must be inside the modelled entity-id form, got \
             {minted:?}"
        );

        // What the listing REPORTS for the entity is that id.
        let listed = list_entities(
            &router,
            json!({"Catalog": CATALOG, "EntityType": entity_type, "MaxResults": 50}),
        )
        .await;
        assert_eq!(
            (listed.status, listed.listed_ids()),
            (200, vec![minted.clone()]),
            "case {case:?}: the listing must report the minted id, got {:?}",
            listed.body
        );

        // And the reader takes the same id back.
        let described = describe_entity(&router, &minted).await;
        let identifier = described.text("/EntityIdentifier");
        assert!(
            described.status == 200 && identifier.starts_with(&format!("{minted}@")),
            "case {case:?}: the entity must be readable by its minted id and report it, got \
             {} with {:?}",
            described.status,
            described.body
        );

        // The per-type filter the model provides for exactly this type takes that id and
        // selects the entity — the member the issue behind this test found dead.
        let per_type = list_entities(
            &router,
            json!({
                "Catalog": CATALOG,
                "EntityType": entity_type,
                "EntityTypeFilters": {
                    format!("{entity_type}Filters"): {"EntityId": {"ValueList": [minted.clone()]}},
                },
            }),
        )
        .await;
        assert_eq!(
            (per_type.status, per_type.listed_ids()),
            (200, vec![minted.clone()]),
            "case {case:?}: the per-type EntityId filter must select the entity the listing \
             reported, got {} ({:?}) with {:?}",
            per_type.status,
            per_type.error_code(),
            per_type.body
        );

        // The generic surface judges the same attribute, and agrees with it.
        let generic = list_entities(
            &router,
            json!({
                "Catalog": CATALOG,
                "EntityType": entity_type,
                "FilterList": [{"Name": "EntityId", "ValueList": [minted.clone()]}],
            }),
        )
        .await;
        assert_eq!(
            (generic.status, generic.listed_ids()),
            (200, vec![minted.clone()]),
            "case {case:?}: the generic EntityId filter must select the same entity, got {} \
             ({:?}) with {:?}",
            generic.status,
            generic.error_code(),
            generic.body
        );
    }
}

/// A type the model declares no per-type filter for keeps the bare minted form: its ids
/// are stated by nothing narrower than the service-wide `EntityId` shape, so the generic
/// surface — the only `EntityId` filter such a type has — takes the minted id back.
#[tokio::test]
async fn an_unshaped_type_keeps_the_bare_minted_form() {
    let case = format!("{UNSHAPED_ENTITY_TYPE}, a type with no per-type filter");
    let router = emulator();
    let minted = minted_entity_id(&router, &case, UNSHAPED_ENTITY_TYPE).await;

    assert!(
        is_entity_id(&minted),
        "case {case:?}: the minted id must be inside the modelled entity-id form, got \
         {minted:?}"
    );
    assert!(
        MODELLED_ID_FORM
            .iter()
            .all(|(_, prefix, _)| prefix.is_empty() || !minted.starts_with(prefix)),
        "case {case:?}: a type the model states no prefix for must not borrow another \
         type's, got {minted:?}"
    );

    let generic = list_entities(
        &router,
        json!({
            "Catalog": CATALOG,
            "EntityType": UNSHAPED_ENTITY_TYPE,
            "FilterList": [{"Name": "EntityId", "ValueList": [minted.clone()]}],
        }),
    )
    .await;
    assert_eq!(
        (generic.status, generic.listed_ids()),
        (200, vec![minted.clone()]),
        "case {case:?}: the generic EntityId filter must select the entity, got {} ({:?}) \
         with {:?}",
        generic.status,
        generic.error_code(),
        generic.body
    );
}

/// Why the minted form has to follow the type: the per-type filter of a type whose ids the
/// model states a prefix for in its own `@pattern` REFUSES a value without it, so an id
/// minted in the bare form could never be fed back into the filter the model provides for
/// it.
#[tokio::test]
async fn the_prefixed_type_filter_refuses_an_unprefixed_value() {
    let router = emulator();
    let prefix = MODELLED_ID_FORM
        .iter()
        .find(|(_, prefix, counted)| !prefix.is_empty() && counted.is_none())
        .expect("one entity type's ids are stated with a prefix in the filter's own pattern");
    let (entity_type, stated, _) = *prefix;

    // (case, the value fed into the per-type filter, the status it must answer). A value
    // the boundary walk refuses against the shape's own `@pattern` is a 400, the status
    // this service answers a shape-level violation with.
    let rows: Vec<(&str, String, u16)> = vec![
        (
            "a value in the bare entity-id form",
            "ent-000000000001".to_string(),
            400,
        ),
        (
            "a value whose prefix is only part of the stated one",
            format!("{}000000000001", &stated[..stated.len() - 1]),
            400,
        ),
        (
            "a value carrying the stated prefix",
            format!("{stated}000000000001"),
            200,
        ),
    ];

    for (case, value, expected) in rows {
        let answer = list_entities(
            &router,
            json!({
                "Catalog": CATALOG,
                "EntityType": entity_type,
                "EntityTypeFilters": {
                    format!("{entity_type}Filters"): {"EntityId": {"ValueList": [value.clone()]}},
                },
            }),
        )
        .await;
        assert_eq!(
            answer.status, expected,
            "case {case:?}: feeding {value:?} into the {entity_type} EntityId filter must \
             answer {expected}, got {} with {:?}",
            answer.status, answer.body
        );
        if expected != 200 {
            assert_eq!(
                answer.error_code(),
                "ValidationException",
                "case {case:?}: a value outside the stated form is a validation fault, got \
                 {:?}",
                answer.body
            );
            assert!(
                answer
                    .body
                    .pointer("/message")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .contains(stated),
                "case {case:?}: the refusal must quote the form the model states, got {:?}",
                answer.body
            );
        }
    }
}

/// The other half of the same rule: the member of ANOTHER entity's summary that reports an
/// id of this type carries the minted id too. An offer created from an entity this catalog
/// minted keeps that entity's id, reports it through the member the model gives for it, and
/// is selected by the filter of that very member.
///
/// The rows are the two types whose own id an offer's summary reports
/// ([`REPORTED_BY_AN_OFFER`]), which differ in what the member's target states: a bare
/// prefix (`OfferSetIdString`, `@length(max: 50)`) and a prefix with a counted repetition
/// (`OfferSubsidiaryAuthorizationIdString`, `@length(max: 22)`). Every value fed back here
/// is one the catalog itself minted, never a hand-written id.
#[tokio::test]
async fn an_offer_carries_the_minted_id_of_the_entity_it_was_created_from() {
    for (entity_type, member) in REPORTED_BY_AN_OFFER {
        let case = format!("an offer reporting a minted {entity_type} id through {member}");
        let router = emulator();
        let minted = minted_entity_id(&router, &case, entity_type).await;

        let offer = created_entity_id(
            &router,
            &case,
            "Offer",
            json!({
                "Name": "an offer created from a minted id",
                "ProductId": "prod-aaa111",
                member.to_string(): minted.clone(),
            }),
        )
        .await;

        // The offer the change set created reports the id it was created from.
        let listed = list_entities(
            &router,
            json!({"Catalog": CATALOG, "EntityType": "Offer", "MaxResults": 50}),
        )
        .await;
        let summary = listed
            .list("/EntitySummaryList")
            .into_iter()
            .find(|item| item["EntityId"].as_str() == Some(offer.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the offer {offer} must be listed, got {:?}",
                    listed.body
                )
            });
        assert_eq!(
            summary["OfferSummary"][*member],
            json!(minted),
            "case {case:?}: the offer must report the id the catalog minted, got {summary:?}"
        );

        // And the filter of that member selects the offer by the same minted id.
        let selected = list_entities(
            &router,
            json!({
                "Catalog": CATALOG,
                "EntityType": "Offer",
                "EntityTypeFilters": {
                    "OfferFilters": {member.to_string(): {"ValueList": [minted.clone()]}},
                },
            }),
        )
        .await;
        assert_eq!(
            (selected.status, selected.listed_ids()),
            (200, vec![offer.clone()]),
            "case {case:?}: the {member} filter must select the offer created from that id, \
             got {} ({:?}) with {:?}",
            selected.status,
            selected.error_code(),
            selected.body
        );

        // The entity that id names is still the one this catalog holds under it.
        let described = describe_entity(&router, &minted).await;
        let reported_type = described.text("/EntityType");
        assert!(
            described.status == 200 && reported_type.starts_with(&format!("{entity_type}@")),
            "case {case:?}: the minted id must still name the {entity_type} it was minted \
             for, got {} with {:?}",
            described.status,
            described.body
        );
    }
}
