// SPDX-License-Identifier: CC0-1.0

//! WHICH member a refusal about a filter-value binding names.
//!
//! A refusal this service states about a request member names that member by the path the
//! request boundary names it by, and a request carries more than one `filterValues` map:
//! the operation's own, and the one inside each entry of its `promotions` list. The map
//! inside a list entry is named by the list member, the entry's 1-based position, the
//! collection step and the member inside it
//! (`service_common::validation::element_member_path`, the spelling `refusal_wording.rs`
//! pins for the promotion's own `name`), so a refusal about a promotion's `filterValues`
//! names `promotions.1.member.filterValues` — never the operation's top-level member of the
//! same name, which such a request need not carry at all.
//!
//! The suite drives that as a TABLE whose rows differ in WHICH map carries the binding at
//! fault (the request's own, the promotion's, and both maps present with either one at
//! fault), in the REQUIREMENT the binding breaks (a parameter an `INCLUDE` expression
//! requires that the map bound no value for, and a value an ordering comparison cannot
//! apply), in the PREDICATE the parameter sits in (an `IN` set, a comparison) and in the
//! FORM of the offending value. Every row must name the map the caller actually sent, and
//! nothing else.

use serde_json::{json, Value};

use service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state::{
    self as registry, Campaign, Item, RecipeType,
};

use crate::support::{
    absent_member_clause, ids, items, Emulator, COLUMN_GENRE, COLUMN_YEAR, RECOMMENDATIONS,
};

/// The `USER_PERSONALIZATION` campaign every row recommends from.
const CAMPAIGN: &str = "arn:aws:personalize:us-east-1:000000000000:campaign/promotion-member-path";

/// `INCLUDE ItemID WHERE Items.GENRE IN ($GENRE)`.
const INCLUDE_GENRE: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/promotion-member-path-in";
/// `INCLUDE ItemID WHERE Items.YEAR >= $YEAR`.
const INCLUDE_FROM_YEAR: &str =
    "arn:aws:personalize:us-east-1:000000000000:filter/promotion-member-path-compare";

/// The ordering operator `INCLUDE_FROM_YEAR` carries.
const OPERATOR: &str = ">=";

/// The Items dataset the seeded filters read.
const DATASET: &str = "Items";

/// How many Items the seeded catalog holds.
const CATALOG_SIZE: usize = 6;

/// The user every row personalizes for.
const USER: &str = "user-promotion-member-path";

/// The name the promotion rows give their promotion.
const PROMOTION_NAME: &str = "promo-member-path";

/// The share of the reported entries the promotion rows ask for.
const PROMOTION_PERCENT: i64 = 50;

/// The path the operation's OWN filter-value map is named by.
const FILTER_VALUES: &str = "filterValues";

/// The path a member of the request's promotion is named by, up to that member's own name.
const PROMOTION_MEMBER_PREFIX: &str = "promotions.1.member.";

/// The path the `filterValues` of the request's promotion is named by.
fn promotion_member(member: &str) -> String {
    format!("{PROMOTION_MEMBER_PREFIX}{member}")
}

/// The `GENRE` the seeded catalog's first entry carries — the value a row keeps BOUND,
/// read off the catalog so no row depends on a literal.
fn bound_genre() -> String {
    items(CATALOG_SIZE)[0]
        .attributes
        .get(COLUMN_GENRE)
        .cloned()
        .expect("the seeded catalog carries a GENRE column")
}

/// The `YEAR` the seeded catalog's first entry carries.
fn bound_year() -> String {
    items(CATALOG_SIZE)[0]
        .attributes
        .get(COLUMN_YEAR)
        .cloned()
        .expect("the seeded catalog carries a YEAR column")
}

/// Whether a stored entry's `GENRE` column holds `wanted`.
fn holds_genre(item: &Item, wanted: &str) -> bool {
    item.attributes
        .get(COLUMN_GENRE)
        .is_some_and(|stored| stored.split('|').any(|held| held == wanted))
}

/// An emulator holding the campaign and both filters these rows bind.
fn seeded() -> Emulator {
    let emulator = Emulator::new();
    let engine = &*emulator.engine;

    assert!(
        registry::register_campaign(
            engine,
            Campaign::new(
                CAMPAIGN,
                "promotion-member-path",
                RecipeType::UserPersonalization,
                items(CATALOG_SIZE),
            ),
        ),
        "the campaign seam must register the campaign"
    );
    for (arn, expression) in [
        (INCLUDE_GENRE, "INCLUDE ItemID WHERE Items.GENRE IN ($GENRE)"),
        (INCLUDE_FROM_YEAR, "INCLUDE ItemID WHERE Items.YEAR >= $YEAR"),
    ] {
        assert_eq!(
            registry::register_filter(engine, arn, expression),
            Ok(true),
            "case {arn}: the filter seam must accept {expression:?}"
        );
    }
    emulator
}

/// A request body naming `filter_arn`/`filter_values` as the operation's OWN filter, with
/// whatever promotion `promotion` carries.
fn request(own: Option<(&str, Value)>, promotion: Option<(&str, Value)>) -> Value {
    let mut body = json!({
        "campaignArn": CAMPAIGN,
        "userId": USER,
        "numResults": CATALOG_SIZE,
    });
    if let Some((filter_arn, filter_values)) = own {
        body["filterArn"] = json!(filter_arn);
        body["filterValues"] = filter_values;
    }
    if let Some((filter_arn, filter_values)) = promotion {
        body["promotions"] = json!([{
            "name": PROMOTION_NAME,
            "percentPromotedItems": PROMOTION_PERCENT,
            "filterArn": filter_arn,
            "filterValues": filter_values,
        }]);
    }
    body
}

/// The sentence a map at `path` earns for a parameter an `INCLUDE` expression requires and
/// that map bound no value for.
fn unbound(path: &str, parameter: &str) -> String {
    format!(
        "{path} provides no value for the filter expression parameter ${parameter}, which \
         the INCLUDE expression requires"
    )
}

/// The sentence a map at `path` earns for a value an ordering comparison cannot apply.
fn unorderable(path: &str, parameter: &str, column: &str) -> String {
    format!(
        "{path} binds the filter expression parameter ${parameter} to a non-numeric value, \
         which the {DATASET}.{column} {OPERATOR} comparison cannot apply: {OPERATOR} \
         compares numbers only"
    )
}

/// One row: how it reads, the request, the member path the refusal must name, and the whole
/// sentence it must be.
struct Row {
    case: String,
    body: Value,
    path: String,
    expected: String,
}

/// Every row of the table: the two requirements, reached through each map a request can
/// carry one of, in several forms.
fn rows() -> Vec<Row> {
    let genre = bound_genre();
    let year = bound_year();
    let mut rows = Vec::new();

    // The two requirements measured against the PROMOTION's own map, which is the member
    // the caller sent — a request carrying a promotion need name no top-level filter at
    // all, and these rows name none.
    for (form, raw) in [
        ("the key absent", None),
        ("the empty string", Some("")),
        ("whitespace only", Some("  \t ")),
        ("bare separators", Some(",,")),
    ] {
        let values = match raw {
            None => json!({}),
            Some(raw) => json!({ COLUMN_GENRE: raw }),
        };
        rows.push(Row {
            case: format!("a promotion's IN parameter bound to {form}"),
            body: request(None, Some((INCLUDE_GENRE, values))),
            path: promotion_member(FILTER_VALUES),
            expected: unbound(&promotion_member(FILTER_VALUES), COLUMN_GENRE),
        });
    }
    rows.push(Row {
        case: "a promotion's comparison parameter left unbound".to_string(),
        body: request(None, Some((INCLUDE_FROM_YEAR, json!({})))),
        path: promotion_member(FILTER_VALUES),
        expected: unbound(&promotion_member(FILTER_VALUES), COLUMN_YEAR),
    });
    for (form, raw) in [
        ("a quoted value", "\"recent\""),
        ("an undelimited value", "recent"),
        ("text that only starts with a number", "\"2010-or-so\""),
    ] {
        rows.push(Row {
            case: format!("a promotion's ordering comparison bound to {form}"),
            body: request(
                None,
                Some((INCLUDE_FROM_YEAR, json!({ COLUMN_YEAR: raw }))),
            ),
            path: promotion_member(FILTER_VALUES),
            expected: unorderable(&promotion_member(FILTER_VALUES), COLUMN_YEAR, COLUMN_YEAR),
        });
    }

    // The same two requirements measured against the operation's OWN map, which keeps its
    // own name.
    rows.push(Row {
        case: "the request's own IN parameter left unbound".to_string(),
        body: request(Some((INCLUDE_GENRE, json!({}))), None),
        path: FILTER_VALUES.to_string(),
        expected: unbound(FILTER_VALUES, COLUMN_GENRE),
    });
    rows.push(Row {
        case: "the request's own ordering comparison bound to text".to_string(),
        body: request(
            Some((INCLUDE_FROM_YEAR, json!({ COLUMN_YEAR: "\"recent\"" }))),
            None,
        ),
        path: FILTER_VALUES.to_string(),
        expected: unorderable(FILTER_VALUES, COLUMN_YEAR, COLUMN_YEAR),
    });

    // Both maps present: the refusal names the map at fault, not whichever map the request
    // happens to carry.
    rows.push(Row {
        case: "both maps present, the promotion's at fault".to_string(),
        body: request(
            Some((INCLUDE_GENRE, json!({ COLUMN_GENRE: format!("\"{genre}\"") }))),
            Some((INCLUDE_FROM_YEAR, json!({}))),
        ),
        path: promotion_member(FILTER_VALUES),
        expected: unbound(&promotion_member(FILTER_VALUES), COLUMN_YEAR),
    });
    rows.push(Row {
        case: "both maps present, the request's own at fault".to_string(),
        body: request(
            Some((INCLUDE_FROM_YEAR, json!({ COLUMN_YEAR: "\"recent\"" }))),
            Some((INCLUDE_GENRE, json!({ COLUMN_GENRE: format!("\"{genre}\"") }))),
        ),
        path: FILTER_VALUES.to_string(),
        expected: unorderable(FILTER_VALUES, COLUMN_YEAR, COLUMN_YEAR),
    });
    rows.push(Row {
        case: "both maps present, the promotion's ordering comparison at fault".to_string(),
        body: request(
            Some((INCLUDE_FROM_YEAR, json!({ COLUMN_YEAR: year.clone() }))),
            Some((INCLUDE_FROM_YEAR, json!({ COLUMN_YEAR: "\"recent\"" }))),
        ),
        path: promotion_member(FILTER_VALUES),
        expected: unorderable(&promotion_member(FILTER_VALUES), COLUMN_YEAR, COLUMN_YEAR),
    });

    rows
}

#[tokio::test]
async fn a_filter_value_binding_refusal_names_the_map_the_request_carried_it_on() {
    let emulator = seeded();

    for row in rows() {
        let case = &row.case;
        let refusal = emulator.refusal(RECOMMENDATIONS, row.body.clone()).await;
        assert_eq!(
            (refusal.status, refusal.code.as_str()),
            (400, "InvalidInputException"),
            "case {case}: a binding the filter cannot apply is invalid input, got {refusal:?}"
        );
        assert_eq!(
            refusal.message, row.expected,
            "case {case}: expected the refusal to name {:?}, got {:?}",
            row.path, refusal.message
        );
        // Nothing but that member is named: with every occurrence of the row's own path
        // removed, no other spelling of the member is left in the sentence.
        let remainder = refusal.message.replace(&row.path, "");
        assert!(
            !remainder.contains(FILTER_VALUES),
            "case {case}: the refusal must name only {:?}, got {:?}",
            row.path,
            refusal.message
        );
    }
}

#[tokio::test]
async fn both_requirements_about_a_promotion_name_the_same_promotion_member() {
    let emulator = seeded();

    // The two requirements this handler measures against members of the SAME promotion: an
    // absent `filterArn` and a `filterValues` map that binds nothing for a parameter the
    // promotion's own filter requires. Both name their member below the promotion's own
    // path, so one promotion is one member path.
    let absent_filter_arn = emulator
        .refusal(
            RECOMMENDATIONS,
            json!({
                "campaignArn": CAMPAIGN,
                "userId": USER,
                "numResults": CATALOG_SIZE,
                "promotions": [{
                    "name": PROMOTION_NAME,
                    "percentPromotedItems": PROMOTION_PERCENT,
                    "filterValues": { COLUMN_GENRE: format!("\"{}\"", bound_genre()) },
                }],
            }),
        )
        .await;
    assert_eq!(
        absent_filter_arn.message,
        absent_member_clause(&promotion_member("filterArn")),
        "case an absent promotion filterArn: expected the promotion's own member path, got {:?}",
        absent_filter_arn.message
    );

    let unbound_filter_values = emulator
        .refusal(
            RECOMMENDATIONS,
            request(None, Some((INCLUDE_GENRE, json!({ COLUMN_GENRE: " , " })))),
        )
        .await;
    assert_eq!(
        unbound_filter_values.message,
        unbound(&promotion_member(FILTER_VALUES), COLUMN_GENRE),
        "case an unbound promotion filterValues: expected the promotion's own member path, \
         got {:?}",
        unbound_filter_values.message
    );

    for (case, message) in [
        ("the absent filterArn", &absent_filter_arn.message),
        ("the unbound filterValues", &unbound_filter_values.message),
    ] {
        assert!(
            message.contains(PROMOTION_MEMBER_PREFIX),
            "case {case}: a clause about a promotion member names it below \
             {PROMOTION_MEMBER_PREFIX:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_promotion_whose_own_map_binds_the_parameter_is_still_served() {
    let emulator = seeded();
    let genre = bound_genre();

    // The contrast: naming the member by the promotion's path changed nothing about what
    // the promotion's filter selects, so a promotion that DOES bind the parameter still
    // takes its share of the reported entries from the entries its filter keeps.
    let response = emulator
        .ok(
            RECOMMENDATIONS,
            request(
                None,
                Some((INCLUDE_GENRE, json!({ COLUMN_GENRE: format!("\"{genre}\"") }))),
            ),
        )
        .await;

    let promoted: Vec<String> = crate::support::entries(&response, "itemList")
        .into_iter()
        .filter(|entry| entry.get("promotionName").and_then(Value::as_str) == Some(PROMOTION_NAME))
        .filter_map(|entry| {
            entry
                .get("itemId")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect();
    let holding: Vec<String> = items(CATALOG_SIZE)
        .iter()
        .filter(|item| holds_genre(item, &genre))
        .map(|item| item.item_id.clone())
        .collect();
    assert!(
        !promoted.is_empty(),
        "case a bound promotion: the promotion must take at least one slot, got {response}"
    );
    for id in &promoted {
        assert!(
            holding.contains(id),
            "case a bound promotion: only an entry the promotion's filter keeps may be \
             promoted, got {id} promoted out of {holding:?}"
        );
    }
    assert_eq!(
        ids(&response, "itemList", "itemId").len(),
        CATALOG_SIZE,
        "case a bound promotion: the response still reports the whole catalog, got {response}"
    );
}
