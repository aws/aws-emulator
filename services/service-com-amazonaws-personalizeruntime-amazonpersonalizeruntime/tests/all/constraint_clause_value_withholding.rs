// SPDX-License-Identifier: CC0-1.0

//! What a constraint-violation clause of this service states, wherever the constraint was
//! checked.
//!
//! The rule, over every constraint class and every member that carries one: a clause names
//! the offending MEMBER PATH and the requirement the value broke — `Value at '<path>'
//! failed to satisfy constraint: <requirement>` — and states no byte of the value the
//! request sent. It is the dialect `src/service.rs` hands the shared renderer for the
//! refusals the BOUNDARY settles (the value is withheld for every member path, whatever
//! constraint it broke), and a requirement a HANDLER checks — a documented bound the model
//! does not carry, whether it bounds a member's VALUE or the number of entries it carries,
//! a documented map key, a column the resolved Items dataset has to carry —
//! is the same statement about the same request member, so it is stated the same way.
//!
//! So one member cannot come back two ways, and two members measured against one documented
//! bound cannot either: `numResults` below the `@range` minimum the model carries,
//! `numResults` past the documented maximum it does not, and the `inputList` the sibling
//! operation measures against that very maximum are all answered with the member, the
//! requirement and nothing of the value, and a client that lifts the clause out of the
//! message reads one dialect whichever side of the boundary refused it.
//!
//! The envelope is a separate choice and is NOT this rule: a boundary refusal carries AWS's
//! `N validation error(s) detected: ` count in front of its clauses, so a row asserts the
//! clause at the END of the message and the two refusal channels keep their own codes
//! (`ValidationException` at the boundary, this service's `InvalidInputException` for a
//! requirement a handler checked).

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, RecipeType, MAX_METADATA_COLUMNS, MAX_NUM_ACTION_RESULTS,
    MAX_NUM_RESULTS, MAX_NUM_RESULTS_WITH_METADATA, METADATA_DATASET_ITEMS,
};

use crate::support::{
    actions, items, Emulator, ACTION_RECOMMENDATIONS, COLUMN_GENRE, PERSONALIZE_RANKING,
    RECOMMENDATIONS,
};

/// A registered `USER_PERSONALIZATION` campaign with metadata in recommendations enabled —
/// what `GetRecommendations` serves.
const CAMPAIGN_USER: &str =
    "arn:aws:personalize:us-east-1:000000000000:campaign/user-personalization";
/// A registered `PERSONALIZED_RANKING` campaign with metadata enabled, for
/// `GetPersonalizedRanking`.
const CAMPAIGN_RANKING: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/ranking";
/// A registered `PERSONALIZED_ACTIONS` campaign, for `GetActionRecommendations`.
const CAMPAIGN_ACTIONS: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/actions";

/// How many entries the seeded catalogs hold.
const CATALOG_SIZE: usize = 6;

/// A column name no seeded Items catalog carries (its columns are `GENRE` and `YEAR`).
const COLUMN_NOT_IN_CATALOG: &str = "DIRECTOR";
/// A second one, for a list that mixes an admitted column with one the catalog lacks.
const OTHER_COLUMN_NOT_IN_CATALOG: &str = "BUDGET";

/// An emulator whose registry serves every operation of this service.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    let engine = &*emulator.engine;
    for (arn, recipe_type) in [
        (CAMPAIGN_USER, RecipeType::UserPersonalization),
        (CAMPAIGN_RANKING, RecipeType::PersonalizedRanking),
    ] {
        assert!(
            registry::register_campaign(
                engine,
                Campaign::new(arn, "demo", recipe_type, items(CATALOG_SIZE))
                    .with_metadata_enabled()
            ),
            "case {arn}: the campaign seam must register the campaign"
        );
    }
    assert!(
        registry::register_campaign(
            engine,
            Campaign::new_actions(CAMPAIGN_ACTIONS, "actions", actions(CATALOG_SIZE))
        ),
        "the campaign seam must register the action campaign"
    );
    emulator
}

/// `count` distinct Items-dataset column names, for `metadataColumns`.
fn column_names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("COLUMN_{index}")).collect()
}

/// `count` entries for `inputList`, each naming an item: what the only other member this
/// service measures against a documented maximum carries.
fn input_list(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("item-{index}")).collect()
}

/// The clause half every refusal in this suite must end with.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The framework's requirement sentence for a numeric bound, as a clause states it.
fn at_most(bound: usize) -> String {
    format!("Member must have value less than or equal to {bound}")
}

/// The same sentence for the number of entries a LIST member may carry, which is the
/// requirement a length maximum states
/// (`aws_smithy_schema_server::ViolationKind::MaxLength`).
fn length_at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The same sentence for a bound from below.
fn at_least(bound: usize) -> String {
    format!("Member must have value greater than or equal to {bound}")
}

/// The framework's requirement sentence for a member the request left out, which is what a
/// clause about a member a HANDLER of this service requires states — the same sentence the
/// boundary answers for a member the model marks `@required`
/// (`aws_smithy_schema_server::ViolationKind::MissingRequiredMember`).
const ABSENT_MEMBER: &str = "Member must not be null";

/// A well-formed filter ARN, for a promotion row whose subject is some OTHER member. The
/// registry does not hold it, which no row here reaches: a promotion member the request
/// left out is settled before anything is resolved.
const FILTER: &str = "arn:aws:personalize:us-east-1:000000000000:filter/promo";

/// The name a promotion row that is not about `Promotion$name` carries. Deliberately no
/// substring of the member path a clause names, so a row asserting it is not quoted back
/// cannot pass or fail on the path instead.
const PROMOTION_NAME: &str = "seasonal-sale";

/// One refused request: the member path its clause has to name, the requirement that clause
/// has to state, the error code the channel answers with, and the bytes the request carried
/// at that member — none of which the message may state.
struct Clause {
    case: &'static str,
    route: &'static str,
    body: Value,
    member: &'static str,
    requirement: String,
    code: &'static str,
    submitted: Vec<String>,
}

/// The code the BOUNDARY answers a constraint the model carries with.
const BOUNDARY: &str = "ValidationException";
/// The code this service answers a requirement one of its handlers checked with.
const HANDLER: &str = "InvalidInputException";

/// Every constraint class of this service that a request can break, on both sides of the
/// boundary: the modelled `@range` minimum of `numResults`, the documented maximum of the
/// same member on two operations and under the lower maximum a metadata request gets, the
/// documented maximum of the other metadata-bounded member (`inputList`'s length, under
/// both maxima), the documented `metadataColumns` key, its documented column cap, a column
/// the resolved Items dataset does not carry, and each member of a `promotions` entry a
/// promoted subset cannot be defined without.
fn rows() -> Vec<Clause> {
    let past_the_cap = column_names(MAX_METADATA_COLUMNS + 1);
    let far_past_the_cap = column_names(MAX_METADATA_COLUMNS + 3);
    vec![
        Clause {
            case: "numResults below the minimum the model carries",
            route: RECOMMENDATIONS,
            body: json!({ "campaignArn": CAMPAIGN_USER, "userId": "user-1", "numResults": -1 }),
            member: "numResults",
            requirement: at_least(0),
            code: BOUNDARY,
            submitted: vec!["-1".to_string()],
        },
        Clause {
            case: "numResults far below the minimum the model carries, on another operation",
            route: ACTION_RECOMMENDATIONS,
            body: json!({ "campaignArn": CAMPAIGN_ACTIONS, "userId": "user-1", "numResults": -501 }),
            member: "numResults",
            requirement: at_least(0),
            code: BOUNDARY,
            submitted: vec!["-501".to_string()],
        },
        Clause {
            case: "numResults one past the documented maximum",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "numResults": MAX_NUM_RESULTS + 1,
            }),
            member: "numResults",
            requirement: at_most(MAX_NUM_RESULTS),
            code: HANDLER,
            submitted: vec![(MAX_NUM_RESULTS + 1).to_string()],
        },
        Clause {
            case: "numResults far past the documented maximum",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "numResults": MAX_NUM_RESULTS * 3,
            }),
            member: "numResults",
            requirement: at_most(MAX_NUM_RESULTS),
            code: HANDLER,
            submitted: vec![(MAX_NUM_RESULTS * 3).to_string()],
        },
        Clause {
            case: "numResults past the lower maximum a metadata request gets",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "numResults": MAX_NUM_RESULTS_WITH_METADATA + 1,
                "metadataColumns": { METADATA_DATASET_ITEMS: [COLUMN_GENRE] },
            }),
            member: "numResults",
            requirement: at_most(MAX_NUM_RESULTS_WITH_METADATA),
            code: HANDLER,
            submitted: vec![(MAX_NUM_RESULTS_WITH_METADATA + 1).to_string()],
        },
        Clause {
            case: "numResults past the documented maximum of another operation",
            route: ACTION_RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_ACTIONS,
                "userId": "user-1",
                "numResults": MAX_NUM_ACTION_RESULTS + 1,
            }),
            member: "numResults",
            requirement: at_most(MAX_NUM_ACTION_RESULTS),
            code: HANDLER,
            submitted: vec![(MAX_NUM_ACTION_RESULTS + 1).to_string()],
        },
        Clause {
            case: "inputList one entry past the documented maximum",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": input_list(MAX_NUM_RESULTS + 1),
            }),
            member: "inputList",
            requirement: length_at_most(MAX_NUM_RESULTS),
            code: HANDLER,
            submitted: vec![(MAX_NUM_RESULTS + 1).to_string()],
        },
        Clause {
            case: "inputList several entries past the documented maximum",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": input_list(MAX_NUM_RESULTS + 7),
            }),
            member: "inputList",
            requirement: length_at_most(MAX_NUM_RESULTS),
            code: HANDLER,
            submitted: vec![(MAX_NUM_RESULTS + 7).to_string()],
        },
        Clause {
            case: "inputList past the lower maximum a metadata request gets",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": input_list(MAX_NUM_RESULTS_WITH_METADATA + 1),
                "metadataColumns": { METADATA_DATASET_ITEMS: [COLUMN_GENRE] },
            }),
            member: "inputList",
            requirement: length_at_most(MAX_NUM_RESULTS_WITH_METADATA),
            code: HANDLER,
            submitted: vec![(MAX_NUM_RESULTS_WITH_METADATA + 1).to_string()],
        },
        Clause {
            case: "a metadataColumns key naming another dataset type",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "metadataColumns": { "INTERACTIONS": [COLUMN_GENRE] },
            }),
            member: "metadataColumns",
            requirement: format!("the map key must be {METADATA_DATASET_ITEMS}"),
            code: HANDLER,
            submitted: vec!["INTERACTIONS".to_string()],
        },
        Clause {
            case: "a metadataColumns key that is the documented word in another case",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "metadataColumns": { "Items": [COLUMN_GENRE] },
            }),
            member: "metadataColumns",
            requirement: format!("the map key must be {METADATA_DATASET_ITEMS}"),
            code: HANDLER,
            submitted: vec!["Items".to_string()],
        },
        Clause {
            case: "a metadataColumns key naming another dataset type, on another operation",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": ["item-1"],
                "metadataColumns": { "USERS": [COLUMN_GENRE] },
            }),
            member: "metadataColumns",
            requirement: format!("the map key must be {METADATA_DATASET_ITEMS}"),
            code: HANDLER,
            submitted: vec!["USERS".to_string()],
        },
        Clause {
            case: "one metadataColumns column past the documented cap",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "metadataColumns": { METADATA_DATASET_ITEMS: past_the_cap.clone() },
            }),
            member: "metadataColumns",
            requirement: format!("at most {MAX_METADATA_COLUMNS} columns can be provided"),
            code: HANDLER,
            submitted: [
                vec![past_the_cap.len().to_string()],
                past_the_cap.clone(),
            ]
            .concat(),
        },
        Clause {
            case: "several metadataColumns columns past the documented cap, on another operation",
            route: PERSONALIZE_RANKING,
            body: json!({
                "campaignArn": CAMPAIGN_RANKING,
                "userId": "user-1",
                "inputList": ["item-1"],
                "metadataColumns": { METADATA_DATASET_ITEMS: far_past_the_cap.clone() },
            }),
            member: "metadataColumns",
            requirement: format!("at most {MAX_METADATA_COLUMNS} columns can be provided"),
            code: HANDLER,
            submitted: [
                vec![far_past_the_cap.len().to_string()],
                far_past_the_cap.clone(),
            ]
            .concat(),
        },
        Clause {
            case: "a promotion the request gave no name for",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "promotions": [{ "percentPromotedItems": 50, "filterArn": FILTER }],
            }),
            member: "promotions.1.member.name",
            requirement: ABSENT_MEMBER.to_string(),
            code: HANDLER,
            // An absent member submitted no bytes; the promotion's OTHER members are not
            // what the clause is about, and the row below pins that none of them is quoted.
            submitted: Vec::new(),
        },
        Clause {
            case: "a promotion the request gave no percentPromotedItems for",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "promotions": [{ "name": PROMOTION_NAME, "filterArn": FILTER }],
            }),
            member: "promotions.1.member.percentPromotedItems",
            requirement: ABSENT_MEMBER.to_string(),
            code: HANDLER,
            // The members the promotion DID carry: none of them is the member the clause
            // names, so none of them may appear in it either.
            submitted: vec![PROMOTION_NAME.to_string(), FILTER.to_string()],
        },
        Clause {
            case: "a promotion the request gave no filterArn for",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "promotions": [{ "name": PROMOTION_NAME, "percentPromotedItems": 50 }],
            }),
            member: "promotions.1.member.filterArn",
            requirement: ABSENT_MEMBER.to_string(),
            code: HANDLER,
            submitted: vec![PROMOTION_NAME.to_string()],
        },
        Clause {
            case: "a metadataColumns column the resolved Items dataset does not carry",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "metadataColumns": { METADATA_DATASET_ITEMS: [COLUMN_NOT_IN_CATALOG] },
            }),
            member: "metadataColumns",
            requirement: "the column is not in the Items dataset".to_string(),
            code: HANDLER,
            submitted: vec![COLUMN_NOT_IN_CATALOG.to_string()],
        },
        Clause {
            case: "a metadataColumns list mixing an admitted column with one the dataset lacks",
            route: RECOMMENDATIONS,
            body: json!({
                "campaignArn": CAMPAIGN_USER,
                "userId": "user-1",
                "metadataColumns": {
                    METADATA_DATASET_ITEMS: [COLUMN_GENRE, OTHER_COLUMN_NOT_IN_CATALOG],
                },
            }),
            member: "metadataColumns",
            requirement: "the column is not in the Items dataset".to_string(),
            code: HANDLER,
            submitted: vec![OTHER_COLUMN_NOT_IN_CATALOG.to_string()],
        },
    ]
}

/// How a clause that QUOTED the value would start, which no refusal of this service states.
const QUOTED_VALUE: &str = "Value '";

#[tokio::test]
async fn every_constraint_clause_names_the_member_and_the_requirement_and_echoes_no_value() {
    let emulator = seeded();

    for row in rows() {
        let refusal = emulator.refusal(row.route, row.body).await;
        assert_eq!(
            (refusal.status, refusal.code.as_str()),
            (400, row.code),
            "case {}: expected 400 {}, got {refusal:?}",
            row.case,
            row.code
        );
        let expected = clause(row.member, &row.requirement);
        assert!(
            refusal.message.ends_with(&expected),
            "case {}: expected a clause {expected:?}, got {:?}",
            row.case,
            refusal.message
        );
        assert!(
            !refusal.message.contains(QUOTED_VALUE),
            "case {}: no clause of this service quotes a value, got {:?}",
            row.case,
            refusal.message
        );
        for submitted in &row.submitted {
            assert!(
                !refusal.message.contains(submitted.as_str()),
                "case {}: the submitted {submitted:?} must never be quoted back, got {:?}",
                row.case,
                refusal.message
            );
        }
    }
}

#[tokio::test]
async fn one_member_is_answered_in_one_dialect_on_both_sides_of_the_boundary() {
    // The same member, under two requirements settled in two places: the `@range` minimum
    // the model carries, which the request's own validation pass answers, and the documented
    // maximum it does not, which the handler answers. Both clauses name that member and
    // state no value, so the only thing that differs between them is the requirement — which
    // is what a client that lifts the clause out of the message reads.
    let emulator = seeded();

    let rows: [(&str, &str, Value, String); 2] = [
        (
            "GetRecommendations",
            RECOMMENDATIONS,
            json!({ "campaignArn": CAMPAIGN_USER, "userId": "user-1" }),
            at_most(MAX_NUM_RESULTS),
        ),
        (
            "GetActionRecommendations",
            ACTION_RECOMMENDATIONS,
            json!({ "campaignArn": CAMPAIGN_ACTIONS, "userId": "user-1" }),
            at_most(MAX_NUM_ACTION_RESULTS),
        ),
    ];

    for (case, route, base, past_the_maximum) in rows {
        let mut messages: Vec<String> = Vec::new();
        for (described, requested, requirement) in [
            ("below the modelled minimum", -1_i64, at_least(0)),
            (
                "past the documented maximum",
                MAX_NUM_RESULTS as i64 * 4,
                past_the_maximum.clone(),
            ),
        ] {
            let mut body = base.clone();
            body["numResults"] = json!(requested);
            let refusal = emulator.refusal(route, body).await;
            let expected = clause("numResults", &requirement);
            assert!(
                refusal.message.ends_with(&expected),
                "case {case} {described}: expected a clause {expected:?}, got {:?}",
                refusal.message
            );
            assert!(
                !refusal.message.contains(&requested.to_string()),
                "case {case} {described}: the submitted {requested} must never be quoted back, \
                 got {:?}",
                refusal.message
            );
            messages.push(refusal.message);
        }
        let template = clause("numResults", "");
        for message in &messages {
            assert!(
                message.contains(&template),
                "case {case}: every clause about this member reads {template:?}, got {message:?}"
            );
        }
    }
}

/// The requirement the member `member` of a metadata-bounded operation breaks past `max`:
/// the sentence for the bound CLASS that member's maximum belongs to — a count of results
/// is a numeric maximum, a list of items to rerank a length one.
fn bounded_requirement(member: &str, max: usize) -> String {
    match member {
        "inputList" => length_at_most(max),
        _ => at_most(max),
    }
}

/// `member` carrying `size`, as the request states it.
fn bounded_member(member: &str, size: usize) -> Value {
    match member {
        "inputList" => json!(input_list(size)),
        _ => json!(size),
    }
}

/// How the bespoke sentence a handler-checked list maximum once came back as started. No
/// refusal of this service states a requirement that way: one requirement class cannot come
/// back in two dialects.
const BESPOKE_LENGTH_SENTENCE: &str = "Length of '";

#[tokio::test]
async fn every_metadata_bounded_member_states_its_documented_maximum_in_one_dialect() {
    // ONE doc sentence states both maxima — "If you are including metadata in
    // recommendations, the maximum is 50. Otherwise, the maximum is 500." — and each
    // metadata-bounded operation measures its own member against it: `GetRecommendations`
    // the number of results it would compute, `GetPersonalizedRanking` the number of entries
    // it would rerank. Over both operations, both maxima and several sizes past each, the
    // refusal is that member's constraint clause and nothing else: the member path, the
    // requirement its bound states, and no byte of what the request sent.
    let emulator = seeded();

    for (case, route, campaign, member) in [
        (
            "GetRecommendations numResults",
            RECOMMENDATIONS,
            CAMPAIGN_USER,
            "numResults",
        ),
        (
            "GetPersonalizedRanking inputList",
            PERSONALIZE_RANKING,
            CAMPAIGN_RANKING,
            "inputList",
        ),
    ] {
        for (described, with_metadata, max) in [
            ("without metadata", false, MAX_NUM_RESULTS),
            ("with metadata", true, MAX_NUM_RESULTS_WITH_METADATA),
        ] {
            for size in [max + 1, max + 9, max * 2] {
                let mut body = json!({ "campaignArn": campaign, "userId": "user-1" });
                if with_metadata {
                    body["metadataColumns"] = json!({ METADATA_DATASET_ITEMS: [COLUMN_GENRE] });
                }
                body[member] = bounded_member(member, size);
                let refusal = emulator.refusal(route, body).await;
                let expected = clause(member, &bounded_requirement(member, max));
                assert_eq!(
                    (
                        refusal.status,
                        refusal.code.as_str(),
                        refusal.message.as_str()
                    ),
                    (400, HANDLER, expected.as_str()),
                    "case {case} {described} at {size}: expected 400 {HANDLER} {expected:?}, \
                     got {refusal:?}"
                );
                assert!(
                    !refusal.message.contains(BESPOKE_LENGTH_SENTENCE),
                    "case {case} {described} at {size}: no requirement of this service is \
                     worded {BESPOKE_LENGTH_SENTENCE:?}, got {:?}",
                    refusal.message
                );
                assert!(
                    !refusal.message.contains(&size.to_string()),
                    "case {case} {described} at {size}: the size the request sent must never \
                     be quoted back, got {:?}",
                    refusal.message
                );
            }
        }
    }
}
