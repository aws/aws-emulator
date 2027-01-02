// SPDX-License-Identifier: CC0-1.0

//! How `ListRecommendedActions` WORDS a refusal of its input — the text of
//! `ValidationException$message` and of each `fieldList` entry, which is part of
//! the error contract a client matches on.
//!
//! Two rules are pinned here, both over a SET of inputs rather than over one
//! request:
//!
//! * A refused member is stated twice and the two statements carry different
//!   halves of it, each identifying the member ONCE. The summary envelope
//!   (`N validation error(s) detected: …`) names the member's dotted path and the
//!   requirement it failed; that member's own `fieldList` entry states the same
//!   requirement and names no path, because the entry's `name` member is what
//!   identifies it there. NEITHER half discloses the value the request sent in that
//!   member: the entry's value slot carries a FIXED token ([`WITHHELD`]), so the
//!   message a client logs and matches on is the same string whatever a caller
//!   submitted. A requirement over an enumerated value set lists that enum's members
//!   in the order this service states that set in, which is a property of the
//!   service's message and not the model's declaration order — so each enum carries
//!   its own order and no sorting of the model reproduces both.
//! * A `nextToken` whose payload this service cannot use is refused as a
//!   pagination-token exception that names the operation it was presented to and the
//!   DECODING failure the layer found in the token's own payload — the wrapping schema
//!   that payload states, or the field a payload too short to carry one leaves missing
//!   — and nothing else: none of the token's own TEXT reaches the sentence.
//! * A constraint the model declares on a COLLECTION's element shape is stated at
//!   the collection member, with every requirement that shape declares nested inside
//!   `Member must satisfy constraint: [ … ]` — never at the element's own position
//!   and never as the single constraint that happened to fail. So one offending
//!   collection is ONE validation error however many of its elements were at fault.
//!
//! Every case drives a real awsJson request through [`MultiServiceRouter::dispatch`].

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bcmrecommendedactions_awsbillingandcostmanagementrecommendedactions as bcm;

use bcm::state::{member_strings, FilterName, MatchOption};

/// The awsJson1_0 target this service answers.
const TARGET: &str = "AWSBillingAndCostManagementRecommendedActions.ListRecommendedActions";

/// A SigV4 `Authorization` header whose credential scope names this service's
/// signing name — the routing signal the router reads. The signature is not
/// checked: request authentication is off for these tests.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20261029/us-east-1/bcm-recommended-actions/aws4_request, SignedHeaders=host;x-amz-target, Signature=0000000000000000000000000000000000000000000000000000000000000000";

/// The operation a refusal of a pagination token names: the name the model gives
/// this operation (`smithy_query(query="list_operations")`).
const OPERATION: &str = "ListRecommendedActions";

/// The value set `ActionFilter$key` closes, as a refusal lists it. The members are
/// the model's (`smithy_query(query="shape", shape="FilterName")`: FEATURE,
/// SEVERITY, TYPE); the ORDER is the one this service states the set in.
const FILTER_NAME_SET: &str = "[FEATURE, TYPE, SEVERITY]";

/// The value set `ActionFilter$matchOption` closes, as a refusal lists it. The
/// members are the model's (`smithy_query(query="shape", shape="MatchOption")`:
/// EQUALS, NOT_EQUALS); the ORDER is this service's, and it is not the order
/// [`FILTER_NAME_SET`] uses relative to the model's — which is why neither listing
/// can be derived by sorting or by reusing the model's.
const MATCH_OPTION_SET: &str = "[NOT_EQUALS, EQUALS]";

/// The modelled bounds of `NextToken` (`smithy_query(query="shape",
/// shape="NextToken")`: length 1..8192).
const NEXT_TOKEN_LENGTH: (usize, usize) = (1, 8192);

/// The token a `fieldList` entry carries where the clause's value would stand. A
/// FIXED string: the model marks no member of this input `@sensitive`
/// (`smithy_query(query="shape", shape="ActionFilter,FilterName,MatchOption")`), so
/// the withholding is a property of how this service words a per-field message, and
/// the string it withholds with is recorded behaviour rather than anything the model
/// states.
const WITHHELD: &str = "[redacted]";

/// One emulator: a shared engine, and a router with this service mounted on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// A fresh emulator, holding the inventory the service computed for this
    /// account.
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(bcm::EmulatedService::new(engine));
        Self { router }
    }

    /// `ListRecommendedActions` with `body` as the request payload, reporting the
    /// status and the parsed response payload.
    async fn list(&self, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "bcm-recommended-actions.us-east-1.amazonaws.com")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", TARGET)
            .header("authorization", AUTHORIZATION)
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or_else(|error| {
                panic!(
                    "response body is not JSON ({error}): {}",
                    String::from_utf8_lossy(response.body())
                )
            })
        };
        (status, payload)
    }
}

/// The `message` of a refusal, asserted to be a 400 `ValidationException`.
fn refusal_message(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} with {body}"
    );
    let code = body
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: error body carries no __type: {body}"));
    assert!(
        code.ends_with("ValidationException"),
        "case {case:?}: expected a ValidationException, got {code:?} in {body}"
    );
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: a refusal must state a message, got {body}"))
        .to_string()
}

/// The `fieldList` entry `name` carries, with its message.
fn field_message(case: &str, body: &Value, name: &str) -> String {
    let fields = body
        .get("fieldList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList array, got {body}"));
    let entry = fields
        .iter()
        .find(|field| field.get("name").and_then(Value::as_str) == Some(name))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a fieldList entry naming {name:?}, got {body}")
        });
    entry
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: entry {name:?} states no message in {body}"))
        .to_string()
}

/// One refused enum member: the path the refusal names it by, the value set the
/// clause must list, and the value the request sent (which NEITHER half of the
/// refusal may disclose).
struct RefusedMember {
    path: &'static str,
    value_set: &'static str,
    sent: String,
}

/// The span of a sent value a refusal is checked against: enough of it to identify
/// it wherever it might be echoed, and short enough that a value a refusal would
/// have elided is still caught by its leading characters.
fn traced(sent: &str) -> String {
    sent.chars().take(32).collect()
}

/// One enum-refusal case: a request and every member it refuses, in the order the
/// refusal states them.
struct EnumCase {
    case: &'static str,
    request: Value,
    refused: Vec<RefusedMember>,
}

/// A filter naming `key` and `match_option`, over one value.
fn filters(actions: Vec<Value>) -> Value {
    json!({"filter": {"actions": actions}})
}

/// Requests whose `key` or `matchOption` is outside the enum its member closes.
///
/// The rows differ along which enum member is refused, the SHAPE of the rejected
/// value (a value of no enum, a member of the OTHER enum, a published member in the
/// wrong case, an empty string, a value longer than a refusal echoes), which
/// element of the filter list carries it, and how many members one request refuses
/// at once.
fn enum_cases() -> Vec<EnumCase> {
    let long = "K".repeat(300);
    vec![
        EnumCase {
            case: "a key outside the published set",
            request: filters(vec![
                json!({"key": "NOT_A_FILTER_KEY", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.key",
                value_set: FILTER_NAME_SET,
                sent: "NOT_A_FILTER_KEY".to_string(),
            }],
        },
        EnumCase {
            case: "a key spelling a member of the other enum",
            request: filters(vec![
                json!({"key": "EQUALS", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.key",
                value_set: FILTER_NAME_SET,
                sent: "EQUALS".to_string(),
            }],
        },
        EnumCase {
            case: "a published key member in the wrong case",
            request: filters(vec![
                json!({"key": "severity", "matchOption": "EQUALS", "values": ["INFO"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.key",
                value_set: FILTER_NAME_SET,
                sent: "severity".to_string(),
            }],
        },
        EnumCase {
            case: "a matchOption outside the published set",
            request: filters(vec![
                json!({"key": "FEATURE", "matchOption": "CONTAINS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.matchOption",
                value_set: MATCH_OPTION_SET,
                sent: "CONTAINS".to_string(),
            }],
        },
        EnumCase {
            case: "a matchOption spelling a member of the other enum",
            request: filters(vec![
                json!({"key": "TYPE", "matchOption": "TYPE", "values": ["CREATE_BUDGET"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.matchOption",
                value_set: MATCH_OPTION_SET,
                sent: "TYPE".to_string(),
            }],
        },
        EnumCase {
            case: "a published matchOption member in the wrong case",
            request: filters(vec![
                json!({"key": "FEATURE", "matchOption": "not_equals", "values": ["IAM"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.matchOption",
                value_set: MATCH_OPTION_SET,
                sent: "not_equals".to_string(),
            }],
        },
        EnumCase {
            case: "an empty key",
            request: filters(vec![
                json!({"key": "", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.key",
                value_set: FILTER_NAME_SET,
                sent: String::new(),
            }],
        },
        EnumCase {
            case: "a key longer than a refusal echoes",
            request: filters(vec![
                json!({"key": long, "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.1.member.key",
                value_set: FILTER_NAME_SET,
                sent: long.clone(),
            }],
        },
        EnumCase {
            case: "the second filter in the list carries the bad key",
            request: filters(vec![
                json!({"key": "FEATURE", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
                json!({"key": "ACCOUNT", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![RefusedMember {
                path: "filter.actions.2.member.key",
                value_set: FILTER_NAME_SET,
                sent: "ACCOUNT".to_string(),
            }],
        },
        EnumCase {
            case: "both enum members of one filter are outside their sets",
            request: filters(vec![
                json!({"key": "ACCOUNT", "matchOption": "CONTAINS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![
                RefusedMember {
                    path: "filter.actions.1.member.key",
                    value_set: FILTER_NAME_SET,
                    sent: "ACCOUNT".to_string(),
                },
                RefusedMember {
                    path: "filter.actions.1.member.matchOption",
                    value_set: MATCH_OPTION_SET,
                    sent: "CONTAINS".to_string(),
                },
            ],
        },
        EnumCase {
            case: "two filters, one bad member each",
            request: filters(vec![
                json!({"key": "ACCOUNT", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
                json!({"key": "SEVERITY", "matchOption": "LIKE", "values": ["INFO"]}),
            ]),
            refused: vec![
                RefusedMember {
                    path: "filter.actions.1.member.key",
                    value_set: FILTER_NAME_SET,
                    sent: "ACCOUNT".to_string(),
                },
                RefusedMember {
                    path: "filter.actions.2.member.matchOption",
                    value_set: MATCH_OPTION_SET,
                    sent: "LIKE".to_string(),
                },
            ],
        },
    ]
}

#[tokio::test]
async fn an_enum_refusal_lists_the_value_set_in_the_order_the_service_states_it() {
    let emulator = Emulator::new();

    for EnumCase {
        case,
        request,
        refused,
    } in enum_cases()
    {
        let (status, body) = emulator.list(&request).await;
        let message = refusal_message(case, status, &body);

        // The summary: one clause per refused member, each naming the member path
        // and the value set it failed — and never the value the request sent.
        let clauses: Vec<String> = refused
            .iter()
            .map(|member| {
                format!(
                    "Value at '{}' failed to satisfy constraint: Member must satisfy enum value \
                     set: {}",
                    member.path, member.value_set
                )
            })
            .collect();
        let expected = if clauses.len() == 1 {
            format!("1 validation error detected: {}", clauses[0])
        } else {
            format!(
                "{} validation errors detected: {}",
                clauses.len(),
                clauses.join("; ")
            )
        };
        assert_eq!(
            message, expected,
            "case {case:?}: expected message {expected:?}, got {message:?}"
        );

        for member in &refused {
            // The member's own entry states the same requirement over the fixed
            // token, and names no member path: the entry's own `name` is what
            // identifies the member there.
            let stated = field_message(case, &body, member.path);
            let expected_entry = format!(
                "Value {WITHHELD} failed to satisfy constraint: Member must satisfy enum value \
                 set: {}",
                member.value_set
            );
            assert_eq!(
                stated, expected_entry,
                "case {case:?}: expected the entry for {:?} to state {expected_entry:?}, got \
                 {stated:?}",
                member.path
            );
            // And NEITHER half carries the value the request sent: the whole body is
            // searched, so no part of the refusal may reflect it back. An empty value
            // has nothing to disclose, and a long one is caught by its leading
            // characters.
            let echoed = traced(&member.sent);
            if !echoed.is_empty() {
                let rendered = body.to_string();
                assert!(
                    !rendered.contains(&echoed),
                    "case {case:?}: the refusal must not echo the rejected value {echoed:?}, \
                     got {rendered}"
                );
            }
        }
    }
}

/// Values a caller can send in an enum-typed member, spanning the forms a message
/// built by interpolating caller input would differ along: ordinary text, a
/// published member with whitespace around it, text spelling the quote-and-path
/// frame a clause is assembled from, text spelling the withheld-value token itself,
/// JSON, non-ASCII text, a line break, digits, and a value longer than any refusal
/// would echo.
///
/// None of them is a member of `FilterName` or of `MatchOption`
/// (`smithy_query(query="shape", shape="FilterName,MatchOption")`), so each one is
/// refused in whichever of the two members carries it.
fn submitted_values() -> Vec<String> {
    vec![
        "NOT_A_PUBLISHED_MEMBER".to_string(),
        " FEATURE ".to_string(),
        "x' at 'filter.actions.1.member.key".to_string(),
        "<redacted>".to_string(),
        "{\"nested\": [\"json\"]}".to_string(),
        "ünïcödé".to_string(),
        "two\nlines".to_string(),
        "741".to_string(),
        "Z".repeat(300),
    ]
}

#[tokio::test]
async fn an_enum_refusal_is_the_same_whatever_value_the_member_carried() {
    let emulator = Emulator::new();

    // THE RULE: a per-field message states the member's requirement and withholds
    // what the member carried, so the refusal of one member is ONE response whatever
    // a caller submitted there — which is what makes the message safe to log and
    // exact-matchable. Asserted by refusing the same member over a set of values and
    // comparing the whole bodies: a message assembled from the request could not keep
    // them equal.
    for (member, value_set) in [
        ("key", FILTER_NAME_SET),
        ("matchOption", MATCH_OPTION_SET),
    ] {
        let expected_entry = format!(
            "Value {WITHHELD} failed to satisfy constraint: Member must satisfy enum value set: \
             {value_set}"
        );
        let path = format!("filter.actions.1.member.{member}");
        let mut first: Option<(String, Value)> = None;
        for value in submitted_values() {
            let case = format!("{member} carrying {value:?}");
            let action = match member {
                "key" => json!({"key": value, "matchOption": "EQUALS", "values": ["BUDGETS"]}),
                _ => json!({"key": "FEATURE", "matchOption": value, "values": ["BUDGETS"]}),
            };
            let (status, body) = emulator.list(&filters(vec![action])).await;
            refusal_message(&case, status, &body);

            let stated = field_message(&case, &body, &path);
            assert_eq!(
                stated, expected_entry,
                "case {case:?}: expected the entry for {path:?} to state {expected_entry:?}, got \
                 {stated:?}"
            );
            // Nothing the caller chose reaches the body at all.
            let echoed = traced(&value);
            let rendered = body.to_string();
            assert!(
                !rendered.contains(&echoed),
                "case {case:?}: the refusal must not echo the submitted value {echoed:?}, got \
                 {rendered}"
            );
            // And the response is the same one every other value of this member is
            // refused with.
            match &first {
                None => first = Some((case, body)),
                Some((before, expected)) => assert_eq!(
                    &body, expected,
                    "case {case:?}: expected the same refusal as case {before:?} ({expected}), \
                     got {body}"
                ),
            }
        }
    }
}

/// The modelled `@range` of `MaxResults` (`smithy_query(query="shape",
/// shape="MaxResults")`: min 1, max 1000).
const MAX_RESULTS_RANGE: (i32, i32) = (1, 1000);

/// The modelled minimum `@length` of `FilterValues` (`smithy_query(query="shape",
/// shape="ActionFilter,FilterValues")`: min 1).
const FILTER_VALUES_MIN_LENGTH: i64 = 1;

/// What the request SENT in one member: a value, or nothing at all for a member it
/// left out. A refusal reports neither, but which of the two it was decides the word
/// its clauses carry where a value would stand.
enum Sent {
    /// The member carried this value.
    Value(String),
    /// The member was absent, so there is no value to withhold.
    Nothing,
}

/// One member a refusal states: the dotted path it names the member by, the
/// requirement that member failed, and what the request sent in it.
struct StatedMember {
    path: String,
    requirement: String,
    sent: Sent,
}

impl StatedMember {
    /// The clause the SUMMARY states about this member: its path and the
    /// requirement, with the value the request sent withheld.
    fn summary_clause(&self) -> String {
        let value = match self.sent {
            Sent::Value(_) => "Value",
            // An absent member sent no value to withhold, so the fact that it
            // arrived with none is stated in both halves.
            Sent::Nothing => "Value null",
        };
        format!(
            "{value} at '{}' failed to satisfy constraint: {}",
            self.path, self.requirement
        )
    }

    /// The message this member's own `fieldList` ENTRY states: the requirement, over
    /// the fixed token that stands where a value would, and no member path — the
    /// entry's `name` carries that. A member the request left out sent no value to
    /// withhold, so its entry keeps the `null` its absence is.
    fn entry_message(&self) -> String {
        let value = match &self.sent {
            Sent::Value(_) => WITHHELD,
            Sent::Nothing => "null",
        };
        format!(
            "Value {value} failed to satisfy constraint: {}",
            self.requirement
        )
    }
}

/// One refusal case: a request and every member its refusal states.
struct StatedCase {
    case: String,
    request: Value,
    refused: Vec<StatedMember>,
}

/// The requirement clause of an enumerated value set, over the set as this service
/// lists it.
fn enum_value_set(set: &str) -> String {
    format!("Member must satisfy enum value set: {set}")
}

/// The dotted path of a member of the `position`-th (1-based) `ActionFilter`.
fn filter_path(position: usize, member: &str) -> String {
    format!("filter.actions.{position}.member.{member}")
}

/// The `fieldList` entries of a refusal, as `(name, message)` pairs.
fn field_entries(case: &str, body: &Value) -> Vec<(String, String)> {
    body.get("fieldList")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList array, got {body}"))
        .iter()
        .map(|entry| {
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: a fieldList entry names no member in {body}")
                });
            let message = entry
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: entry {name:?} states no message in {body}")
                });
            (name.to_string(), message.to_string())
        })
        .collect()
}

/// Requests refused for a member, spanning every constraint class this input
/// carries.
///
/// The rows differ along what the rule generalises over: the CONSTRAINT class (an
/// enumerated value set, a numeric range, a list's length, a string's length, a
/// required member that is absent), the bound crossed, the kind of member (a
/// top-level scalar, a member nested in a structure in a list), the form of the
/// rejected value (a short value, an empty one, one longer than a refusal echoes,
/// one that spells a member-path clause of its own) and how many members one
/// request refuses at once.
fn stated_cases() -> Vec<StatedCase> {
    let (min_results, max_results) = MAX_RESULTS_RANGE;
    let long_key = "K".repeat(300);
    let long_token = "x".repeat(NEXT_TOKEN_LENGTH.1 + 1);
    let empty_values = json!({"key": "SEVERITY", "matchOption": "NOT_EQUALS", "values": []});
    vec![
        StatedCase {
            case: "a key outside the published set".to_string(),
            request: filters(vec![
                json!({"key": "NOT_A_FILTER_KEY", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![StatedMember {
                path: filter_path(1, "key"),
                requirement: enum_value_set(FILTER_NAME_SET),
                sent: Sent::Value("NOT_A_FILTER_KEY".to_string()),
            }],
        },
        StatedCase {
            case: "a matchOption outside the published set".to_string(),
            request: filters(vec![
                json!({"key": "FEATURE", "matchOption": "CONTAINS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![StatedMember {
                path: filter_path(1, "matchOption"),
                requirement: enum_value_set(MATCH_OPTION_SET),
                sent: Sent::Value("CONTAINS".to_string()),
            }],
        },
        StatedCase {
            case: "an empty key".to_string(),
            request: filters(vec![
                json!({"key": "", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![StatedMember {
                path: filter_path(1, "key"),
                requirement: enum_value_set(FILTER_NAME_SET),
                sent: Sent::Value(String::new()),
            }],
        },
        StatedCase {
            // The VALUE, not the member, spells a path clause: the entry reports it
            // as sent, so no row can pass by deleting whatever reads like a path
            // from a clause built around caller input.
            case: "a key whose value spells a member-path clause".to_string(),
            request: filters(vec![json!({
                "key": format!("x' at '{}", filter_path(1, "key")),
                "matchOption": "EQUALS",
                "values": ["BUDGETS"],
            })]),
            refused: vec![StatedMember {
                path: filter_path(1, "key"),
                requirement: enum_value_set(FILTER_NAME_SET),
                sent: Sent::Value(format!("x' at '{}", filter_path(1, "key"))),
            }],
        },
        StatedCase {
            case: "a key longer than a refusal echoes".to_string(),
            request: filters(vec![
                json!({"key": long_key, "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![StatedMember {
                path: filter_path(1, "key"),
                requirement: enum_value_set(FILTER_NAME_SET),
                sent: Sent::Value(long_key.clone()),
            }],
        },
        StatedCase {
            case: "a page size one below the published minimum".to_string(),
            request: json!({"maxResults": min_results - 1}),
            refused: vec![StatedMember {
                path: "maxResults".to_string(),
                requirement: format!(
                    "Member must have value greater than or equal to {min_results}"
                ),
                sent: Sent::Value((min_results - 1).to_string()),
            }],
        },
        StatedCase {
            case: "a page size one past the published maximum".to_string(),
            request: json!({"maxResults": max_results + 1}),
            refused: vec![StatedMember {
                path: "maxResults".to_string(),
                requirement: format!("Member must have value less than or equal to {max_results}"),
                sent: Sent::Value((max_results + 1).to_string()),
            }],
        },
        StatedCase {
            case: "an empty values list".to_string(),
            request: filters(vec![empty_values.clone()]),
            refused: vec![StatedMember {
                path: filter_path(1, "values"),
                requirement: format!(
                    "Member must have length greater than or equal to {FILTER_VALUES_MIN_LENGTH}"
                ),
                // A collection sent a value like any other member — the framework
                // renders it as the element count it held — and that rendering is
                // withheld from the entry like any other.
                sent: Sent::Value("0 items".to_string()),
            }],
        },
        StatedCase {
            case: "a token one character past the published maximum length".to_string(),
            request: json!({"nextToken": long_token.clone()}),
            refused: vec![StatedMember {
                path: "nextToken".to_string(),
                requirement: format!(
                    "Member must have length less than or equal to {}",
                    NEXT_TOKEN_LENGTH.1
                ),
                sent: Sent::Value(long_token.clone()),
            }],
        },
        StatedCase {
            case: "a filter with no key".to_string(),
            request: filters(vec![json!({"matchOption": "EQUALS", "values": ["BUDGETS"]})]),
            refused: vec![StatedMember {
                path: filter_path(1, "key"),
                requirement: "Member must not be null".to_string(),
                sent: Sent::Nothing,
            }],
        },
        StatedCase {
            case: "the second filter has no matchOption".to_string(),
            request: filters(vec![
                json!({"key": "FEATURE", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
                json!({"key": "TYPE", "values": ["CREATE_BUDGET"]}),
            ]),
            refused: vec![StatedMember {
                path: filter_path(2, "matchOption"),
                requirement: "Member must not be null".to_string(),
                sent: Sent::Nothing,
            }],
        },
        StatedCase {
            case: "both enum members of one filter are outside their sets".to_string(),
            request: filters(vec![
                json!({"key": "ACCOUNT", "matchOption": "CONTAINS", "values": ["BUDGETS"]}),
            ]),
            refused: vec![
                StatedMember {
                    path: filter_path(1, "key"),
                    requirement: enum_value_set(FILTER_NAME_SET),
                    sent: Sent::Value("ACCOUNT".to_string()),
                },
                StatedMember {
                    path: filter_path(1, "matchOption"),
                    requirement: enum_value_set(MATCH_OPTION_SET),
                    sent: Sent::Value("CONTAINS".to_string()),
                },
            ],
        },
        StatedCase {
            case: "a page size outside its range and a values list below its length".to_string(),
            request: json!({
                "maxResults": max_results + 1,
                "filter": {"actions": [empty_values.clone()]},
            }),
            refused: vec![
                StatedMember {
                    path: "maxResults".to_string(),
                    requirement: format!(
                        "Member must have value less than or equal to {max_results}"
                    ),
                    sent: Sent::Value((max_results + 1).to_string()),
                },
                StatedMember {
                    path: filter_path(1, "values"),
                    requirement: format!(
                        "Member must have length greater than or equal to \
                         {FILTER_VALUES_MIN_LENGTH}"
                    ),
                    sent: Sent::Value("0 items".to_string()),
                },
            ],
        },
    ]
}

#[tokio::test]
async fn a_field_list_entry_withholds_the_value_and_states_the_requirement_and_no_member_path() {
    let emulator = Emulator::new();

    for StatedCase {
        case,
        request,
        refused,
    } in stated_cases()
    {
        let (status, body) = emulator.list(&request).await;
        let message = refusal_message(&case, status, &body);

        // The SUMMARY half: one clause per refused member, naming the member's
        // dotted path and the requirement it failed. Compared as a set because the
        // rule says nothing about which member a request is told about first.
        let count = refused.len();
        let prefix = if count == 1 {
            "1 validation error detected: ".to_string()
        } else {
            format!("{count} validation errors detected: ")
        };
        assert!(
            message.starts_with(&prefix),
            "case {case:?}: expected a summary opening {prefix:?}, got {message:?}"
        );
        let stated: BTreeSet<String> = message[prefix.len()..]
            .split("; ")
            .map(str::to_string)
            .collect();
        let expected: BTreeSet<String> = refused
            .iter()
            .map(StatedMember::summary_clause)
            .collect();
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the summary to state {expected:?}, got {stated:?}"
        );

        // The ENTRY half: one entry per refused member, its `name` the path and its
        // message the same requirement over the withheld-value token.
        let entries = field_entries(&case, &body);
        assert_eq!(
            entries.len(),
            count,
            "case {case:?}: expected {count} fieldList entries, got {entries:?}"
        );
        for member in &refused {
            let stated = entries
                .iter()
                .find(|(name, _)| name == &member.path)
                .map(|(_, message)| message.clone())
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected an entry naming {:?}, got {entries:?}",
                        member.path
                    )
                });
            let expected_entry = member.entry_message();
            assert_eq!(
                stated, expected_entry,
                "case {case:?}: expected the entry for {:?} to state {expected_entry:?}, got \
                 {stated:?}",
                member.path
            );
            // The path is the entry's `name`, so the message states no path clause of
            // its own and names the member nowhere — not even where the VALUE the
            // request sent spells a path clause, since no part of that value reaches
            // the message.
            assert!(
                !stated.contains(" at '") && !stated.contains(&member.path),
                "case {case:?}: the entry for {:?} must name no member path, got {stated:?}",
                member.path
            );
            // A member that DID send a value has that value withheld from both
            // halves: the entry's value slot is the fixed token, the summary names no
            // value at all, and nothing a caller chose appears anywhere in the body.
            if let Sent::Value(sent) = &member.sent {
                let slot = format!("Value {WITHHELD} ");
                assert!(
                    stated.starts_with(&slot),
                    "case {case:?}: the entry for {:?} must state {slot:?} where the submitted \
                     value would stand, got {stated:?}",
                    member.path
                );
                let echoed = traced(sent);
                if !echoed.is_empty() && !member.requirement.contains(&echoed) {
                    let rendered = body.to_string();
                    assert!(
                        !rendered.contains(&echoed),
                        "case {case:?}: the refusal of {:?} must not echo the submitted value \
                         {echoed:?}, got {rendered}",
                        member.path
                    );
                }
            }
            // And the two halves state the SAME requirement for the member, so a
            // client reading either is told the same thing about it.
            let requirement = format!("failed to satisfy constraint: {}", member.requirement);
            assert!(
                stated.ends_with(&requirement) && message.contains(&requirement),
                "case {case:?}: expected both halves to state {requirement:?}, got entry \
                 {stated:?} and summary {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_stated_value_set_is_a_re_ordering_of_the_published_members() {
    // A listing order is a re-ordering of the model's member set, never a
    // different set: every published member appears exactly once, so a refusal
    // cannot claim the service accepts more or fewer values than the model
    // declares. The members come from the model
    // (`smithy_query(query="shape", shape="FilterName,MatchOption")`).
    let cases: Vec<(&str, Vec<String>, Vec<String>)> = vec![
        (
            "FilterName",
            member_strings(FilterName::ALL),
            member_strings(FilterName::VALUE_SET_ORDER),
        ),
        (
            "MatchOption",
            member_strings(MatchOption::ALL),
            member_strings(MatchOption::VALUE_SET_ORDER),
        ),
    ];

    for (case, published, stated) in cases {
        assert_eq!(
            stated.len(),
            published.len(),
            "case {case:?}: expected {} listed members, got {stated:?}",
            published.len()
        );
        let published_set: BTreeSet<&String> = published.iter().collect();
        let stated_set: BTreeSet<&String> = stated.iter().collect();
        assert_eq!(
            stated_set, published_set,
            "case {case:?}: expected the listing to name exactly {published_set:?}, got \
             {stated_set:?}"
        );
    }

    // And the two orders are not one rule over the model: the first enum is listed
    // out of the model's order, the second is listed reversed — so a refusal cannot
    // derive either by sorting or by reusing the model's order.
    let filter_names = member_strings(FilterName::VALUE_SET_ORDER);
    assert_ne!(
        filter_names,
        member_strings(FilterName::ALL),
        "case \"FilterName\": the stated order is this service's, not the model's"
    );
    let match_options = member_strings(MatchOption::VALUE_SET_ORDER);
    assert_ne!(
        match_options,
        member_strings(MatchOption::ALL),
        "case \"MatchOption\": the stated order is this service's, not the model's"
    );
}

/// One unusable-token case: the token a request sent, and the DEFECT clause the refusal
/// states for it.
///
/// `reason` is that clause worked out by hand from the token's own leading base64 group,
/// independently of the code under test; `None` is a token whose payload cannot be
/// hand-computed from a literal (one derived from a minted token), for which the case asserts
/// the clause's FORM — the wrapping-schema sentence around some 16-bit number — instead.
struct TokenCase {
    case: String,
    token: String,
    reason: Option<String>,
}

/// The sentence a token this service cannot use is refused with: the operation it was
/// presented to, and `reason`, the defect the pagination layer found in the token's payload.
fn pagination_token_exception(reason: &str) -> String {
    format!("Pagination token exception in operation '{OPERATION}': {reason}")
}

/// The defect clause for a payload whose leading base64 group spells a wrapping schema.
fn wrapping_schema(schema: i16) -> String {
    format!("invalid payload wrapping schema {schema}")
}

/// The defect clause for a payload carrying no wrapping at all — fewer octets than a wrapping
/// schema occupies, or a leading group that is not base64.
const NO_WRAPPING: &str = "invalid payload (no encryption schema version)";

/// Tokens this service could not have minted.
///
/// The rows differ along everything the rule must not depend on: the token's length (the
/// published minimum, one base64 quantum, a minted token's length, the published maximum), its
/// alphabet (base64 text of both RFC 4648 alphabets, hex text, characters base64 does not
/// spell at all), and the bytes its leading characters decode to — the positive and the
/// negative half of the 16-bit range, zero, and no wrapping at all.
///
/// Each `reason` is the first two octets the token's leading group spells, read big-endian and
/// signed: `not-` is 0x9E 0x8B, `zzzz` is 0xCF 0x3C, `dead` is 0x75 0xE6, `ZZZZ` is 0x65 0x96,
/// `qqqq` is 0xAA 0xAA and `AAAA` is 0x00 0x00.
fn token_cases() -> Vec<TokenCase> {
    vec![
        TokenCase {
            case: "a value that is no token at all".to_string(),
            token: "not-a-real-token".to_string(),
            reason: Some(wrapping_schema(-24949)),
        },
        TokenCase {
            case: "a sentence whose leading group is not base64".to_string(),
            token: "(not a token)".to_string(),
            reason: Some(NO_WRAPPING.to_string()),
        },
        TokenCase {
            case: "a token-length value outside the hex alphabet".to_string(),
            token: "z".repeat(40),
            reason: Some(wrapping_schema(-12484)),
        },
        TokenCase {
            case: "hex text too short to be a token".to_string(),
            token: "deadbeef".to_string(),
            reason: Some(wrapping_schema(30182)),
        },
        TokenCase {
            case: "the shortest token the model permits".to_string(),
            token: "/".repeat(NEXT_TOKEN_LENGTH.0),
            reason: Some(NO_WRAPPING.to_string()),
        },
        TokenCase {
            case: "one quantum of zero bits".to_string(),
            token: "AAAA".to_string(),
            reason: Some(wrapping_schema(0)),
        },
        TokenCase {
            case: "a token of characters base64 does not spell".to_string(),
            token: "!!!!".to_string(),
            reason: Some(NO_WRAPPING.to_string()),
        },
        TokenCase {
            case: "one quantum of a single repeated character".to_string(),
            token: "ZZZZ".to_string(),
            reason: Some(wrapping_schema(26006)),
        },
        TokenCase {
            case: "the longest token the model permits".to_string(),
            token: "q".repeat(NEXT_TOKEN_LENGTH.1),
            reason: Some(wrapping_schema(-21846)),
        },
    ]
}

#[tokio::test]
async fn a_token_this_service_cannot_decode_is_refused_as_a_pagination_token_exception() {
    let emulator = Emulator::new();

    // A real token, damaged in ways that leave it unmintable: its payload is still
    // the one its own characters spell, so the refusal is the same class, but the
    // number is not hand-computable from a literal.
    let (status, first) = emulator.list(&json!({"maxResults": 1})).await;
    assert_eq!(
        status, 200,
        "minting a token: expected 200, got {status} with {first}"
    );
    let minted = first
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("minting a token: expected a nextToken, got {first}"))
        .to_string();

    let mut cases = token_cases();
    cases.push(TokenCase {
        case: "an upper-cased copy of a minted token".to_string(),
        token: minted.to_uppercase(),
        reason: None,
    });
    cases.push(TokenCase {
        case: "a minted token with one character dropped".to_string(),
        token: minted[..minted.len() - 1].to_string(),
        reason: None,
    });
    cases.push(TokenCase {
        case: "a minted token with a non-hex character appended".to_string(),
        token: format!("{minted}g"),
        reason: None,
    });

    for TokenCase {
        case,
        token,
        reason,
    } in cases
    {
        let (status, body) = emulator.list(&json!({"nextToken": token})).await;
        let message = refusal_message(&case, status, &body);
        match &reason {
            Some(reason) => {
                let expected = pagination_token_exception(reason);
                assert_eq!(
                    message, expected,
                    "case {case:?}: expected the refusal to state {expected:?}, got {message:?}"
                );
            }
            // A token derived from a minted one spells a payload no literal here can
            // state, so the case pins the clause's FORM: the wrapping-schema sentence
            // around some number the 16-bit field holds.
            None => {
                let prefix = pagination_token_exception("invalid payload wrapping schema ");
                let stated = message.strip_prefix(&prefix).unwrap_or_else(|| {
                    panic!("case {case:?}: expected {prefix:?} to open the refusal, got {message:?}")
                });
                assert!(
                    stated.parse::<i16>().is_ok(),
                    "case {case:?}: expected a 16-bit wrapping schema, got {stated:?} in \
                     {message:?}"
                );
            }
        }
        // The same token re-presented is refused with the same words: the sentence is a
        // function of the call, and nothing of the token's own TEXT reaches it.
        let (repeat_status, repeat_body) = emulator.list(&json!({"nextToken": token})).await;
        let repeated = refusal_message(&case, repeat_status, &repeat_body);
        assert_eq!(
            repeated, message,
            "case {case:?}: expected the same refusal on a second presentation, got {repeated:?}"
        );
        assert!(
            !message.contains(&token),
            "case {case:?}: the refusal must not echo the token, got {message:?}"
        );
        assert!(
            body.get("recommendedActions").is_none(),
            "case {case:?}: a refused token must not report a page, got {body}"
        );
    }
}

#[tokio::test]
async fn a_token_outside_the_published_length_is_refused_by_that_bound_instead() {
    let emulator = Emulator::new();

    // The pagination-token exception is for a token the service READ and could not
    // use. A token outside `NextToken`'s published length never gets that far: it
    // fails the modelled bound, and is stated as the member-level refusal every
    // other constraint is stated as. One case per bound crossed.
    let cases: Vec<(String, String)> = vec![
        (
            "one character short of the published minimum".to_string(),
            String::new(),
        ),
        (
            "one character past the published maximum".to_string(),
            "x".repeat(NEXT_TOKEN_LENGTH.1 + 1),
        ),
    ];

    for (case, token) in cases {
        let (status, body) = emulator.list(&json!({"nextToken": token})).await;
        let message = refusal_message(&case, status, &body);
        assert!(
            message.starts_with("1 validation error detected: Value at 'nextToken' failed to \
                                 satisfy constraint: Member must have length"),
            "case {case:?}: expected the length bound to be stated, got {message:?}"
        );
        assert!(
            !message.contains("Pagination token exception"),
            "case {case:?}: a token refused by its length was never read as a token, got \
             {message:?}"
        );
    }

    // And a token INSIDE the bounds that this service did mint is still served, so
    // neither refusal claims a request it has nothing to refuse.
    let (status, first) = emulator.list(&json!({"maxResults": 1})).await;
    assert_eq!(
        status, 200,
        "case \"a minted token\": expected 200, got {status} with {first}"
    );
    let minted = first
        .get("nextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case \"a minted token\": expected a nextToken, got {first}"))
        .to_string();
    assert!(
        minted.len() >= NEXT_TOKEN_LENGTH.0,
        "case \"a minted token\": expected a token within the published length, got {minted:?}"
    );
    let (status, resumed) = emulator
        .list(&json!({"maxResults": 1, "nextToken": minted}))
        .await;
    assert_eq!(
        status, 200,
        "case \"a minted token\": expected the token to resume the listing, got {status} with \
         {resumed}"
    );
}

/// A value set as a clause LISTS it. Built from the order this service holds for
/// that enum (`bcm::state`'s `VALUE_SET_ORDER` / `ALL`) rather than from a literal
/// of this suite's own, so a case reads the one home of each.
fn listed(members: &[String]) -> String {
    format!("[{}]", members.join(", "))
}

/// One refused enum member of a request, with the orders of the value set it closes:
/// the one the model declares and the one this service lists it in.
struct OrderedSetCase {
    case: &'static str,
    request: Value,
    path: &'static str,
    /// The set as the MODEL declares it — the order a violation carries into the
    /// refusal, whichever path found it.
    declared: Vec<String>,
    /// The set as this service LISTS it.
    stated: Vec<String>,
}

#[tokio::test]
async fn the_order_a_refusal_lists_a_value_set_in_is_the_order_the_service_holds() {
    // The listing order has ONE home: a violation names the value set the model
    // declares, and the order the refusal lists it in is applied as the refusal is
    // rendered. Driven END TO END, so what is under test is the whole operation's
    // refusal, and read off the order the service HOLDS rather than off a literal,
    // so re-ordering that constant moves this expectation with it.
    let emulator = Emulator::new();
    let cases = vec![
        OrderedSetCase {
            case: "a key outside the set the model declares",
            request: filters(vec![
                json!({"key": "ACCOUNT", "matchOption": "EQUALS", "values": ["BUDGETS"]}),
            ]),
            path: "filter.actions.1.member.key",
            declared: member_strings(FilterName::ALL),
            stated: member_strings(FilterName::VALUE_SET_ORDER),
        },
        OrderedSetCase {
            case: "a matchOption outside the set the model declares",
            request: filters(vec![
                json!({"key": "FEATURE", "matchOption": "CONTAINS", "values": ["BUDGETS"]}),
            ]),
            path: "filter.actions.1.member.matchOption",
            declared: member_strings(MatchOption::ALL),
            stated: member_strings(MatchOption::VALUE_SET_ORDER),
        },
    ];

    for OrderedSetCase {
        case,
        request,
        path,
        declared,
        stated,
    } in cases
    {
        let (status, body) = emulator.list(&request).await;
        let message = refusal_message(case, status, &body);
        let entry = field_message(case, &body, path);
        let stated_listing = listed(&stated);
        let declared_listing = listed(&declared);
        for (half, text) in [("summary", &message), ("entry", &entry)] {
            assert!(
                text.contains(&stated_listing),
                "case {case:?}: expected the {half} to list the value set as {stated_listing:?}, \
                 got {text:?}"
            );
            assert!(
                !text.contains(&declared_listing),
                "case {case:?}: expected the {half} not to list the model's declared order \
                 {declared_listing:?}, got {text:?}"
            );
        }
    }
}

/// One violation reaching this operation's refusal rendering, and the value set the
/// refusal must list once it has been stated.
struct StatedValueSet {
    case: &'static str,
    /// The set the violation NAMES, in the order it arrives in.
    arrives: Vec<String>,
    /// The set the refusal must list, in the order it must list it in.
    stated: Vec<String>,
}

#[test]
fn every_violation_the_refusal_renders_is_stated_in_the_order_the_service_holds() {
    use bcm::ops::list_recommended_actions::{
        field_validation_failed, ListRecommendedActionsErrorModeled,
    };
    use smithy_server_runtime::{Violation, ViolationKind};

    // The same one home, reached directly, over every order a violation can ARRIVE
    // in: the model's declared order — which is how a violation found at the
    // constraint boundary carries it, and how this operation's own backstop builds
    // one — the service's own order, and an order neither publishes. Plus a value set
    // this service publishes no order for, which is stated exactly as it was found.
    let declared_keys = member_strings(FilterName::ALL);
    let stated_keys = member_strings(FilterName::VALUE_SET_ORDER);
    let declared_options = member_strings(MatchOption::ALL);
    let stated_options = member_strings(MatchOption::VALUE_SET_ORDER);
    // A set no enum of this input closes: neither value is a member of `FilterName`
    // or `MatchOption` (`smithy_query(query="shape", shape="FilterName,MatchOption")`).
    let unpublished = vec!["ALPHA".to_string(), "BETA".to_string()];
    let mut reordered_keys = declared_keys.clone();
    reordered_keys.reverse();

    let cases = vec![
        StatedValueSet {
            case: "the key set in the model's declared order",
            arrives: declared_keys,
            stated: stated_keys.clone(),
        },
        StatedValueSet {
            case: "the key set already in the service's order",
            arrives: stated_keys.clone(),
            stated: stated_keys.clone(),
        },
        StatedValueSet {
            case: "the key set in an order neither publishes",
            arrives: reordered_keys,
            stated: stated_keys,
        },
        StatedValueSet {
            case: "the matchOption set in the model's declared order",
            arrives: declared_options,
            stated: stated_options.clone(),
        },
        StatedValueSet {
            case: "the matchOption set already in the service's order",
            arrives: stated_options.clone(),
            stated: stated_options,
        },
        StatedValueSet {
            case: "a value set this service publishes no order for",
            arrives: unpublished.clone(),
            stated: unpublished,
        },
    ];

    let path = "filter.actions.1.member.key";
    for StatedValueSet {
        case,
        arrives,
        stated,
    } in cases
    {
        let refusal = field_validation_failed(&[Violation {
            path: path.to_string(),
            kind: ViolationKind::EnumValue(arrives),
            value: Some("'OUTSIDE'".to_string()),
            sensitive: false,
        }]);
        let exception = match refusal {
            ListRecommendedActionsErrorModeled::ValidationException(exception) => exception,
            other => panic!("case {case:?}: expected a ValidationException, got {other:?}"),
        };
        let listing = listed(&stated);
        assert!(
            exception.message.contains(&listing),
            "case {case:?}: expected the summary to list {listing:?}, got {:?}",
            exception.message
        );
        let fields = exception.field_list.as_deref().unwrap_or_default();
        let entry = fields
            .iter()
            .find(|field| field.name == path)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a fieldList entry naming {path:?}, got {fields:?}")
            });
        assert!(
            entry.message.contains(&listing),
            "case {case:?}: expected the entry to list {listing:?}, got {:?}",
            entry.message
        );
    }
}

/// The constraint set `FilterValues`' ELEMENT shape declares, as a clause stated at
/// the collection member nests it.
///
/// The members come from the model (`smithy_query(query="shape",
/// shape="FilterValues,FilterValue")`: the element targets `FilterValue`, `@length`
/// min 1 max 1024, `@pattern "[\S\s]*"`); the ORDER is the one an element-constraint
/// clause states — the `@length` maximum, then its minimum, then the `@pattern` — and
/// the expression is stated as the whole-value match the partial-match `@pattern` is
/// equivalent to, which brackets it with `.*`.
const FILTER_VALUE_ELEMENT_SET: &str = r"Member must satisfy constraint: [Member must have length less than or equal to 1024, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*[\S\s]*.*]";

/// The requirement a clause states for the `values` list's OWN modelled minimum
/// length (`smithy_query(query="shape", shape="FilterValues")`: `@length` min 1) —
/// what the same member earns when the COLLECTION, rather than one of its elements,
/// is at fault.
const FILTER_VALUES_OWN_MINIMUM: &str = "Member must have length greater than or equal to 1";

/// One element-constraint case: the request, and the member path and requirement of
/// each validation error the refusal must state, in order.
struct ElementConstraintCase {
    case: &'static str,
    request: Value,
    stated: Vec<(&'static str, &'static str)>,
}

/// The path of a member of the `index`-th (1-based) `ActionFilter` in the request, as
/// a refusal spells it.
fn filter_member(index: usize, member: &str) -> String {
    format!("filter.actions.{index}.member.{member}")
}

#[tokio::test]
async fn a_constraint_an_element_broke_is_stated_at_the_collection_with_the_whole_element_set() {
    let emulator = Emulator::new();

    // `FilterValue` is modelled `@length min 1 max 1024` (`smithy_query(query="shape",
    // shape="FilterValue")`), so a value of 1025 characters is over its maximum and an
    // empty one is under its minimum.
    let over_maximum = "x".repeat(1025);
    let filter = |values: Value| json!({"key": "FEATURE", "matchOption": "EQUALS", "values": values});

    // The rows differ along what the rule generalises over: WHICH element constraint
    // the value broke, HOW MANY elements of one list were at fault, how many
    // constraints they broke between them, WHICH filter in the list carried them, and
    // whether the fault was the elements' or the collection's own.
    let cases: Vec<ElementConstraintCase> = vec![
        ElementConstraintCase {
            case: "one element past the element maximum",
            request: json!({"filter": {"actions": [filter(json!([over_maximum]))]}}),
            stated: vec![("filter.actions.1.member.values", FILTER_VALUE_ELEMENT_SET)],
        },
        ElementConstraintCase {
            case: "one element under the element minimum",
            request: json!({"filter": {"actions": [filter(json!(["BUDGETS", ""]))]}}),
            stated: vec![("filter.actions.1.member.values", FILTER_VALUE_ELEMENT_SET)],
        },
        ElementConstraintCase {
            case: "two elements of one list past the element maximum",
            request: json!({"filter": {"actions": [
                filter(json!([over_maximum, over_maximum]))
            ]}}),
            stated: vec![("filter.actions.1.member.values", FILTER_VALUE_ELEMENT_SET)],
        },
        ElementConstraintCase {
            case: "two elements of one list breaking two different element constraints",
            request: json!({"filter": {"actions": [filter(json!([over_maximum, ""]))]}}),
            stated: vec![("filter.actions.1.member.values", FILTER_VALUE_ELEMENT_SET)],
        },
        ElementConstraintCase {
            case: "an offending element in the second filter",
            request: json!({"filter": {"actions": [
                filter(json!(["BUDGETS"])),
                filter(json!([over_maximum]))
            ]}}),
            stated: vec![("filter.actions.2.member.values", FILTER_VALUE_ELEMENT_SET)],
        },
        ElementConstraintCase {
            case: "an offending element in each of two filters",
            request: json!({"filter": {"actions": [
                filter(json!([over_maximum])),
                filter(json!([""]))
            ]}}),
            stated: vec![
                ("filter.actions.1.member.values", FILTER_VALUE_ELEMENT_SET),
                ("filter.actions.2.member.values", FILTER_VALUE_ELEMENT_SET),
            ],
        },
        // The other side of the rule: a constraint the COLLECTION itself declares is
        // the collection's own requirement, so it keeps its own clause at that member
        // rather than being restated as the element shape's set.
        ElementConstraintCase {
            case: "the list itself under its own minimum length",
            request: json!({"filter": {"actions": [filter(json!([]))]}}),
            stated: vec![("filter.actions.1.member.values", FILTER_VALUES_OWN_MINIMUM)],
        },
    ];

    for ElementConstraintCase {
        case,
        request,
        stated,
    } in cases
    {
        let (status, body) = emulator.list(&request).await;
        let message = refusal_message(case, status, &body);

        // One validation error per offending MEMBER, counted in the envelope: two
        // offending elements of one list are one error, because the member the
        // request has to change is the one list.
        let expected_prefix = if stated.len() == 1 {
            "1 validation error detected: ".to_string()
        } else {
            format!("{} validation errors detected: ", stated.len())
        };
        let expected_message = format!(
            "{expected_prefix}{}",
            stated
                .iter()
                .map(|(path, requirement)| format!(
                    "Value at '{path}' failed to satisfy constraint: {requirement}"
                ))
                .collect::<Vec<String>>()
                .join("; ")
        );
        assert_eq!(
            message, expected_message,
            "case {case:?}: expected the summary {expected_message:?}, got {message:?}"
        );

        let names: Vec<String> = body
            .get("fieldList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a fieldList array, got {body}"))
            .iter()
            .filter_map(|field| field.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        let expected_names: Vec<String> = stated
            .iter()
            .map(|(path, _)| (*path).to_string())
            .collect();
        assert_eq!(
            names, expected_names,
            "case {case:?}: expected fieldList to name {expected_names:?}, got {names:?} in {body}"
        );

        for (path, requirement) in &stated {
            let entry = field_message(case, &body, path);
            let expected_entry = format!("Value {WITHHELD} failed to satisfy constraint: {requirement}");
            assert_eq!(
                entry, expected_entry,
                "case {case:?}: expected the entry for {path:?} to state {expected_entry:?}, got \
                 {entry:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_element_inside_the_published_bounds_is_served() {
    let emulator = Emulator::new();

    // The other side of the bound the rule is about: a value ON each published bound of
    // `FilterValue` (`@length min 1 max 1024`) is accepted, so the refusal above is the
    // bound being crossed and not the constraint being checked at all. A value no record
    // carries simply matches nothing, which is a 200 with an empty page.
    let cases: Vec<(&str, String)> = vec![
        ("an element at the published minimum length", "x".to_string()),
        ("an element at the published maximum length", "x".repeat(1024)),
        (
            "an element carrying characters the element pattern admits",
            "a value\twith\nwhitespace".to_string(),
        ),
    ];

    for (case, value) in cases {
        let (status, body) = emulator
            .list(&json!({"filter": {"actions": [
                {"key": "FEATURE", "matchOption": "EQUALS", "values": [value]}
            ]}}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body}"
        );
        assert!(
            body.get("recommendedActions").is_some(),
            "case {case:?}: expected a page, got {body}"
        );
    }
}

#[tokio::test]
async fn the_collection_a_clause_is_stated_at_is_the_one_the_request_named() {
    let emulator = Emulator::new();

    // The path a grouped clause states is built from the REQUEST — the 1-based index
    // of the filter whose list was at fault — so it moves with that index rather than
    // being fixed at the first filter. One row per position in a three-filter list.
    let over_maximum = "y".repeat(1025);
    let good = json!({"key": "SEVERITY", "matchOption": "EQUALS", "values": ["INFO"]});

    for offending in 1..=3usize {
        let actions: Vec<Value> = (1..=3usize)
            .map(|index| {
                if index == offending {
                    json!({"key": "FEATURE", "matchOption": "EQUALS", "values": [over_maximum]})
                } else {
                    good.clone()
                }
            })
            .collect();
        let case = format!("the offending list in filter {offending} of 3");
        let (status, body) = emulator
            .list(&json!({"filter": {"actions": actions}}))
            .await;
        let message = refusal_message(&case, status, &body);
        let path = filter_member(offending, "values");
        let expected = format!(
            "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
             {FILTER_VALUE_ELEMENT_SET}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the summary {expected:?}, got {message:?}"
        );
        let entry = field_message(&case, &body, &path);
        assert!(
            entry.contains(FILTER_VALUE_ELEMENT_SET),
            "case {case:?}: expected the entry for {path:?} to nest the element set, got {entry:?}"
        );
    }
}
