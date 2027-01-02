// SPDX-License-Identifier: CC0-1.0

//! WHERE `ListBillingGroups` decides that a filter names a value it cannot apply: from the
//! REQUEST, before a single stored billing group is read.
//!
//! RULE under test: whether this read is refused is a function of the request alone — a
//! filter member whose value lies outside the enumeration the model declares for it
//! (`Filters.Names[].SearchOption`, `Filters.Statuses[]`, `Filters.BillingGroupTypes[]`)
//! earns the modelled 400 `ValidationException`, in the same words, whatever month is
//! read, whatever the store holds and whichever sibling filter travels with it — while the
//! values the model DOES enumerate are served and go on selecting groups out of state.
//! Nothing about the answer may depend on whether a group happened to reach the per-group
//! predicate.
//!
//! The rows span what the rule generalises over: the unenumerated value (two options other
//! AWS string searches document, an invented one, the enumerated option miscased, the same
//! option padded, and a present-but-empty one — [`UNSUPPORTED_OPTIONS`]), the filter member
//! carrying it, the world the
//! request is answered from (a store with no billing group at all, and one holding groups
//! the filter's value matches), the sibling filter paired with it (none, and each of the
//! shapes that select nothing: an ARN no group carries, a status no group holds, a primary
//! account nobody is, a type no group is), and the billing period read (the current one,
//! and a closed one no group billed in). The option set the rows rest on is read off the
//! model itself rather than asserted from memory
//! (`the_model_enumerates_the_search_options_this_service_applies`).
//!
//! Every assertion goes over the service's real `restJson1` wire through
//! [`MultiServiceRouter::dispatch`] — the same path the production router serves.

use serde_json::{json, Value};

// The harness this crate's period-scoped billing-group suites share: a router over one
// engine with the emulated account designated the payer (this control plane is the payer
// account's alone), plus the writes a row needs to give the read something to select.
use crate::billing_group_billing_periods::{current_period, primary_account_id, Emulator};
// The wire error code of a failure answer, read the one way this crate's suites read it.
use crate::payer_account_gate::error_code;
use crate::pricing_rule_association_periods::shift_period;

/// `POST /list-billing-groups` — the read under test.
const LIST_PATH: &str = "/list-billing-groups";

/// This service's Smithy model, read at compile time so the option set under test cannot
/// drift from the model this crate is generated from.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-billingconductor-awsbillingconductor.json"
));

/// The one option `SearchOption` enumerates
/// (`smithy_query(query="shape",shape="SearchOption")`), pinned against the model by
/// [`the_model_enumerates_the_search_options_this_service_applies`].
const SUPPORTED_OPTION: &str = "STARTS_WITH";

/// Values OUTSIDE `SearchOption`'s enumeration, spanning the ways a caller reaches one:
/// options other AWS string searches document (`CONTAINS`, `ENDS_WITH`), an invented one
/// (`EQUALS`), the enumerated option miscased (`starts_with`) and padded (` STARTS_WITH`)
/// — the value is matched as sent, not normalised — and a present-but-empty option (`""`).
const UNSUPPORTED_OPTIONS: &[&str] = &[
    "CONTAINS",
    "ENDS_WITH",
    "EQUALS",
    "starts_with",
    " STARTS_WITH",
    "",
];

/// A `Filters.Names` entry searching for `value` under the option `option`.
fn names_filter(option: &str, value: &str) -> Value {
    json!([{"SearchOption": option, "SearchValue": value}])
}

/// A sibling member of `ListBillingGroupsFilter` a row pairs the name search with, and the
/// billing period the row reads — the two things the answer must NOT depend on.
struct Companion {
    label: &'static str,
    /// Filter members laid beside `Names`, each selecting no group at all.
    filter: Value,
    /// `BillingPeriod`, when the row reads a month other than the current one.
    period: Option<String>,
    /// Whether this companion excludes every group the read could otherwise report, so the
    /// served half of the rule knows what to expect without reading the label.
    selects_nothing: bool,
}

/// The sibling filters and periods every unenumerated value is tried against: none, then
/// one of each shape of predicate that excludes every group the period holds, then a
/// closed month no group billed in.
fn companions() -> Vec<Companion> {
    vec![
        Companion {
            label: "no sibling filter",
            filter: json!({}),
            period: None,
            selects_nothing: false,
        },
        Companion {
            label: "Arns naming a group nothing stored carries",
            filter: json!({"Arns": ["ZZZZZZZZZZ"]}),
            period: None,
            selects_nothing: true,
        },
        Companion {
            label: "Statuses naming a status no group holds",
            filter: json!({"Statuses": ["PENDING"]}),
            period: None,
            selects_nothing: true,
        },
        Companion {
            label: "PrimaryAccountIds naming a non-member",
            filter: json!({"PrimaryAccountIds": ["000000000001"]}),
            period: None,
            selects_nothing: true,
        },
        Companion {
            label: "BillingGroupTypes naming a type no group is",
            filter: json!({"BillingGroupTypes": ["TRANSFER_BILLING"]}),
            period: None,
            selects_nothing: true,
        },
        Companion {
            label: "a closed billing period no group billed in",
            filter: json!({}),
            period: Some(shift_period(&current_period(), -6)),
            selects_nothing: true,
        },
    ]
}

/// The request body a row sends: the name search under `option`, the companion's sibling
/// filters beside it, and the companion's billing period when it names one.
fn request(option: &str, value: &str, companion: &Companion) -> Value {
    let mut filter = companion.filter.clone();
    filter["Names"] = names_filter(option, value);
    let mut body = json!({ "Filters": filter });
    if let Some(period) = &companion.period {
        body["BillingPeriod"] = json!(period);
    }
    body
}

/// An emulator holding no billing group at all — the world the refusal is hardest to
/// reach from, because no group reaches a per-group predicate.
fn empty_store() -> Emulator {
    Emulator::new()
}

/// An emulator holding two standard billing groups, one of them named with the prefix the
/// rows search for, so a row's name search has something it WOULD match.
async fn populated_store() -> Emulator {
    let em = Emulator::new();
    let plan = em.create_plan("FilterValidationPlan").await;
    em.create_group("Alpha-Group", &plan, &primary_account_id(0), &json!({}))
        .await;
    em.create_group("Beta-Group", &plan, &primary_account_id(1), &json!({}))
        .await;
    em
}

/// The message the service answers a value outside a modelled enumeration with, for the
/// search option: the value the caller sent, the member's dotted path and the set the
/// model admits — the wording `tests/all/validation_message_value_sensitivity.rs` pins for
/// every other constraint this service reports.
fn search_option_refusal(option: &str) -> String {
    format!(
        "1 validation error detected: Value '{option}' at 'filters.names.1.member.searchOption' \
         failed to satisfy constraint: Member must satisfy enum value set: [{SUPPORTED_OPTION}]"
    )
}

/// The rule: a search option the model does not enumerate is refused from the request
/// alone.
///
/// Every combination of an unenumerated option, a world and a sibling filter/period is
/// answered with the SAME refusal — including every combination in which no group reaches
/// a per-group predicate at all (an empty store, a closed period, a sibling filter that
/// excludes every group), which is where a refusal raised per group would be skipped and
/// the request served an empty 200 instead.
#[tokio::test]
async fn an_unsupported_search_option_is_refused_whatever_the_store_holds() {
    let worlds = vec![
        ("a store with no billing group", empty_store()),
        ("a store holding billing groups", populated_store().await),
    ];

    for (world, em) in &worlds {
        for option in UNSUPPORTED_OPTIONS {
            for companion in companions() {
                let case = format!("{world}, {option:?}, {}", companion.label);
                let body = request(option, "Alpha", &companion);
                let (status, answer) = em.post(LIST_PATH, &body).await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the modelled 400, got {status} with {answer:?}"
                );
                assert_eq!(
                    error_code(&answer),
                    "ValidationException",
                    "case {case:?}: expected a ValidationException, got {answer:?}"
                );
                let expected = search_option_refusal(option);
                assert_eq!(
                    answer["Message"].as_str(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the message {expected:?}, got {answer:?}"
                );
                assert!(
                    answer.get("BillingGroups").is_none(),
                    "case {case:?}: expected no listing beside the refusal, got {answer:?}"
                );
            }
        }
    }
}

/// The same rule over the operation's OTHER enum-valued filter members: a value outside
/// what `BillingGroupStatus` or `BillingGroupType` enumerates is refused, and the two
/// worlds are answered with the very same body — the answer is owed to the request, not to
/// the store.
#[tokio::test]
async fn an_unenumerated_filter_value_is_refused_identically_whatever_the_store_holds() {
    let empty = empty_store();
    let populated = populated_store().await;

    // (the member at fault, the filter carrying it, the path a clause states it at)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "Filters.Names.SearchOption",
            json!({"Names": names_filter("CONTAINS", "Alpha")}),
            "filters.names.1.member.searchOption",
        ),
        (
            "Filters.Statuses",
            json!({"Statuses": ["NOT_A_STATUS"]}),
            "filters.statuses",
        ),
        (
            "Filters.BillingGroupTypes",
            json!({"BillingGroupTypes": ["NOT_A_TYPE"]}),
            "filters.billingGroupTypes",
        ),
    ];

    for (member, filter, path) in rows {
        let body = json!({ "Filters": filter });
        let (empty_status, empty_answer) = empty.post(LIST_PATH, &body).await;
        let (full_status, full_answer) = populated.post(LIST_PATH, &body).await;
        assert_eq!(
            empty_status, 400,
            "case {member:?}: expected the modelled 400 over an empty store, got \
             {empty_status} with {empty_answer:?}"
        );
        assert_eq!(
            error_code(&empty_answer),
            "ValidationException",
            "case {member:?}: expected a ValidationException, got {empty_answer:?}"
        );
        let message = empty_answer["Message"].as_str().unwrap_or_default();
        assert!(
            message.contains(path),
            "case {member:?}: expected the message to name {path:?}, got {message:?}"
        );
        assert_eq!(
            (full_status, &full_answer),
            (empty_status, &empty_answer),
            "case {member:?}: expected the same answer whatever the store holds, got \
             {full_status} with {full_answer:?} against {empty_status} with {empty_answer:?}"
        );
    }
}

/// The other half of the rule: the option the model DOES enumerate is served, over exactly
/// the same worlds and sibling filters — the refusal is about the value, not about the
/// member being present, and the name search still selects by prefix out of state.
#[tokio::test]
async fn the_enumerated_search_option_is_served_over_the_same_worlds() {
    // (world, emulator, how many groups the bare name search reports there)
    let worlds = vec![
        ("a store with no billing group", empty_store(), 0),
        ("a store holding billing groups", populated_store().await, 1),
    ];

    for (world, em, matching) in &worlds {
        for companion in companions() {
            let case = format!("{world}, {SUPPORTED_OPTION:?}, {}", companion.label);
            let body = request(SUPPORTED_OPTION, "Alpha", &companion);
            let (status, answer) = em.post(LIST_PATH, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the read to be served, got {status} with {answer:?}"
            );
            let listed = answer["BillingGroups"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected BillingGroups in {answer:?}"));
            // A companion that excludes every group reports none; only the bare search
            // reports the group its value matches.
            let expected = if companion.selects_nothing { 0 } else { *matching };
            assert_eq!(
                listed.len(),
                expected,
                "case {case:?}: expected {expected} billing group(s), got {answer:?}"
            );
            for element in listed {
                let name = element["Name"].as_str().unwrap_or_default();
                assert!(
                    name.starts_with("Alpha"),
                    "case {case:?}: expected only groups whose name starts with the search \
                     value, got {name:?}"
                );
            }
        }
    }
}

/// The premise the rows rest on, read off the model rather than remembered: `SearchOption`
/// enumerates exactly the options this service applies, so every other value is one it
/// cannot apply.
#[test]
fn the_model_enumerates_the_search_options_this_service_applies() {
    let model: Value = serde_json::from_str(MODEL).expect("parse the Smithy model");
    let shape = &model["shapes"]["com.amazonaws.billingconductor#SearchOption"];
    assert_eq!(
        shape["type"].as_str(),
        Some("enum"),
        "expected SearchOption to be an enum, got {shape:?}"
    );
    let values: Vec<String> = shape["members"]
        .as_object()
        .expect("SearchOption's members")
        .values()
        .map(|member| {
            member["traits"]["smithy.api#enumValue"]
                .as_str()
                .expect("an enum member's value")
                .to_string()
        })
        .collect();
    assert_eq!(
        values,
        vec![SUPPORTED_OPTION.to_string()],
        "expected the model's SearchOption values, got {values:?}"
    );
    for option in UNSUPPORTED_OPTIONS {
        assert!(
            !values.iter().any(|value| value == option),
            "case {option:?}: the rows assume the model does not enumerate it, got {values:?}"
        );
    }
}
