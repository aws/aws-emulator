// SPDX-License-Identifier: CC0-1.0

//! WHICH module words each sentence a handler of this service states for itself, driven over
//! the wire.
//!
//! The rule: the module that words a self-stated refusal follows the KIND of condition and
//! not where that condition is checked. An input bound this service enforces on top of the
//! model's, and a value outside an enumerated type, are both worded by
//! [`crate::service::validation`] — through the one clause writer the framework's own
//! boundary walk goes through (that module's rules 7 and 8) — so a clause, a member path and
//! a value set have ONE rendering in this crate. The sentences this store words are the fixed
//! per-operation constants it declares ([`super::ACTIVITIES_INVALID_NEXT_TOKEN`],
//! [`super::INVALID_NEXT_TOKEN`], [`super::PAYMENT_INSTRUMENT_VET_FAILURE`]): each states its
//! condition and nothing else — no member path, no requirement and no value.
//!
//! Nothing on the wire is new here; every sentence below is one this crate already answers
//! with. What the rows pin is its SOURCE, so the predicate of a service-enforced bound living
//! beside the bound ([`super::max_results_refusal`]) cannot be mistaken for the bound's
//! sentence living there: the predicate is the store's and the sentence is the clause
//! writer's.

use ::serde_json::{json, Value};

use super::test_harness::{comparison, harness, ok, one_activity_id, refusal_message};
use super::{
    stated_validation, ACTIVITIES_INVALID_NEXT_TOKEN, ACTIVITIES_MAX_RESULTS_CEILING,
    ACTIVITY_STATUS_COMPLETED, INVALID_NEXT_TOKEN, PAYMENT_INSTRUMENT_VET_FAILURE,
};

/// The maximum the MODEL declares for `maxResults`
/// (`smithy_query(query="shape",shape="MaxResults")`: `@range(min: 1, max: 1000)`), which is
/// the largest page size the framework's walk admits — so every row up to it reaches the
/// handler, where the listing's own ceiling is what refuses it.
const MODELLED_MAX_RESULTS: i32 = 1000;

/// The envelope every sentence the clause writer states opens with
/// (`crate::service::validation`'s rule 1), and the marker one clause carries (its rule 2):
/// together, the form that tells a clause-written sentence from a sentence this store words.
const ENVELOPE_MARKER: &str = "validation error detected: ";
/// See [`ENVELOPE_MARKER`].
const CLAUSE_MARKER: &str = "failed to satisfy constraint:";

/// Every fixed sentence this STORE words, by the name it is declared under — the sentences a
/// self-stated refusal carries when its source really is this module.
fn sentences_this_store_words() -> [(&'static str, &'static str); 3] {
    [
        ("ACTIVITIES_INVALID_NEXT_TOKEN", ACTIVITIES_INVALID_NEXT_TOKEN),
        ("INVALID_NEXT_TOKEN", INVALID_NEXT_TOKEN),
        ("PAYMENT_INSTRUMENT_VET_FAILURE", PAYMENT_INSTRUMENT_VET_FAILURE),
    ]
}

/// The clause writer's own sentence for `value`, submitted at the member `member`, being
/// outside the enumerated type that member targets — reached exactly as a handler reaches it,
/// with the value set resolved by the one reading of the model the boundary walk checks
/// against.
fn clause_written_for_an_enum(member: &str, value: &str) -> String {
    let declared = crate::service::validation::declared_enum_values(member).unwrap_or_else(|| {
        panic!("case {member}: one reading of the model must resolve this member's value set")
    });
    crate::service::validation::outside_enum(member, value, declared)
}

/// The same writer's sentence for the ELEMENT of a list member whose elements target an
/// enumerated type, stated at the LIST member with the whole list as the value: `position` is
/// the 1-based position of the first element outside the set, as the walk's own paths spell
/// one.
fn clause_written_for_an_enum_element(
    member: &str,
    position: usize,
    value: &str,
    submitted: &[&str],
) -> String {
    let declared = crate::service::validation::declared_enum_values(member).unwrap_or_else(|| {
        panic!("case {member}: one reading of the model must resolve this member's value set")
    });
    crate::service::validation::outside_element_enum(
        member,
        position,
        value,
        declared,
        &::service_common::validation::rendered_list(submitted),
    )
}

/// RULE, the bound half: a page size above the ceiling the activity listing serves is refused
/// with the sentence the CLAUSE WRITER states for a service-enforced bound — not with any
/// sentence this store words — whatever else the request carried.
///
/// The rows span the class the rule generalises over: one past the ceiling, two past it,
/// twice it, and the modelled maximum's two topmost values, each asked alone and beside every
/// other member this listing models. The sentence quotes no value (rule 7), so every row
/// reads identically, and the ceiling itself is still served.
#[tokio::test]
async fn a_service_enforced_bound_states_the_clause_writers_sentence() {
    let router = harness().0;
    let expected = crate::service::validation::above_ceiling(
        super::MAX_RESULTS_MEMBER,
        ACTIVITIES_MAX_RESULTS_CEILING,
    );

    // The sentence is the writer's: it carries the envelope and the clause a walk's own
    // refusal carries, and it is none of the sentences this store words.
    assert!(
        expected.contains(ENVELOPE_MARKER) && expected.contains(CLAUSE_MARKER),
        "case the bound's sentence: expected the clause writer's envelope and clause, got \
         {expected:?}"
    );
    for (name, sentence) in sentences_this_store_words() {
        assert_ne!(
            expected.as_str(),
            sentence,
            "case {name}: a service-enforced bound's sentence is not one this store words, got \
             {expected:?}"
        );
        assert_ne!(
            expected,
            stated_validation(sentence),
            "case {name} wrapped: a service-enforced bound's sentence is not one this store \
             words, got {expected:?}"
        );
    }

    let beside: [(&str, Value); 3] = [
        ("alone", json!({})),
        ("with a languageCode", json!({"languageCode": "ja-JP"})),
        (
            "with a status filter",
            json!({"filterActivityStatuses": [ACTIVITY_STATUS_COMPLETED]}),
        ),
    ];
    for size in [
        ACTIVITIES_MAX_RESULTS_CEILING + 1,
        ACTIVITIES_MAX_RESULTS_CEILING + 2,
        ACTIVITIES_MAX_RESULTS_CEILING * 2,
        MODELLED_MAX_RESULTS - 1,
        MODELLED_MAX_RESULTS,
    ] {
        for (shape, extra) in &beside {
            let mut body = extra.clone();
            body["maxResults"] = json!(size);
            let case = format!("maxResults {size} {shape}");
            let actual = refusal_message(&router, &case, "ListAccountActivities", &body).await;
            assert_eq!(
                actual, expected,
                "case {case}: expected the clause writer's sentence {expected:?}, got {actual:?}"
            );
            assert!(
                !actual.contains(&size.to_string()),
                "case {case}: a service-enforced bound quotes no value, got {actual:?}"
            );
        }
    }

    // The positive control: the ceiling itself is a page size the listing serves, so the rows
    // above are not passing because every request is refused.
    let page = ok(
        &router,
        "ListAccountActivities",
        &json!({"maxResults": ACTIVITIES_MAX_RESULTS_CEILING}),
    )
    .await;
    assert!(
        page["activities"].is_array(),
        "case maxResults at the ceiling: expected a served page, got {page}"
    );
}

/// RULE, the enum half and the store's own: a value outside an enumerated type is refused with
/// the sentence that SAME clause writer states — at a member targeting the type and at a list
/// member whose elements do, in every operation that carries one — while the sentence for a
/// `nextToken` a listing never issued is the fixed one this store declares, carrying neither
/// the writer's envelope nor a clause.
///
/// The rows span the operations (all four), the kind of member, the depth the member was
/// reached at, and how the submitted value misses the set; the token rows span both listings,
/// whose sentences this store holds separately.
#[tokio::test]
async fn an_enum_refusal_is_the_writers_and_the_token_refusal_is_this_stores() {
    let router = harness().0;
    let activity_id = one_activity_id(&router).await;
    let statuses = [ACTIVITY_STATUS_COMPLETED, "Expiring"];

    // (the case, the operation, the request, the sentence the clause writer states for it).
    let written: [(&str, &str, Value, String); 5] = [
        (
            "GetAccountActivity languageCode",
            "GetAccountActivity",
            json!({"activityId": activity_id, "languageCode": "xx-XX"}),
            clause_written_for_an_enum("languageCode", "xx-XX"),
        ),
        (
            "ListAccountActivities languageCode",
            "ListAccountActivities",
            json!({"maxResults": 1, "languageCode": "EN-US"}),
            clause_written_for_an_enum("languageCode", "EN-US"),
        ),
        (
            "ListAccountActivities filterActivityStatuses",
            "ListAccountActivities",
            json!({"filterActivityStatuses": statuses}),
            clause_written_for_an_enum_element("filterActivityStatuses", 2, "Expiring", &statuses),
        ),
        (
            "UpgradeAccountPlan accountPlanType",
            "UpgradeAccountPlan",
            json!({"accountPlanType": ""}),
            clause_written_for_an_enum("accountPlanType", ""),
        ),
        (
            "GetFreeTierUsage filter.dimensions.key",
            "GetFreeTierUsage",
            json!({
                "maxResults": 10,
                "filter": comparison("SERVICE_NAME", &["AWSLambda"], &["EQUALS"]),
            }),
            clause_written_for_an_enum("filter.dimensions.key", "SERVICE_NAME"),
        ),
    ];

    for (case, operation, body, expected) in &written {
        let actual = refusal_message(&router, case, operation, body).await;
        assert_eq!(
            actual, *expected,
            "case {case}: expected the clause writer's sentence {expected:?}, got {actual:?}"
        );
        assert!(
            actual.contains(ENVELOPE_MARKER) && actual.contains(CLAUSE_MARKER),
            "case {case}: a clause-written sentence carries the envelope and the clause, got \
             {actual:?}"
        );
        for (name, sentence) in sentences_this_store_words() {
            assert_ne!(
                actual.as_str(),
                sentence,
                "case {case}: this sentence is the writer's, not {name}, got {actual:?}"
            );
        }
    }

    // The other source: the sentence each listing states for a token it never issued is the
    // fixed one this store declares, and it carries no clause at all.
    let unissued = "not-a-token-this-listing-issued";
    let stored: [(&str, &str, String); 2] = [
        (
            "ListAccountActivities nextToken",
            "ListAccountActivities",
            ACTIVITIES_INVALID_NEXT_TOKEN.to_string(),
        ),
        (
            "GetFreeTierUsage nextToken",
            "GetFreeTierUsage",
            stated_validation(INVALID_NEXT_TOKEN),
        ),
    ];
    for (case, operation, expected) in &stored {
        let actual = refusal_message(
            &router,
            case,
            operation,
            &json!({"nextToken": unissued}),
        )
        .await;
        assert_eq!(
            actual, *expected,
            "case {case}: expected the sentence this store words {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(ENVELOPE_MARKER) && !actual.contains(CLAUSE_MARKER),
            "case {case}: a sentence this store words carries no clause, got {actual:?}"
        );
        assert!(
            !actual.contains(unissued),
            "case {case}: the sentence states the condition and nothing of the request, got \
             {actual:?}"
        );
    }
}
