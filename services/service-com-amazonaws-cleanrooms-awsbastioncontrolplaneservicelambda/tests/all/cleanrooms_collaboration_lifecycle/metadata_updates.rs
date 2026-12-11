// SPDX-License-Identifier: CC0-1.0

//! Editing a stored collaboration's METADATA: which values a member admits, and which
//! members an update moves.
//!
//! Two rules are under test, each asserted over a TABLE whose rows differ along what the
//! rule generalises over rather than re-running one recorded request:
//!
//! 1. A member value outside the requirement its shape's `@pattern` states is refused as
//!    invalid input — `ValidationException` (400) with this API's constraint sentence
//!    naming the member, the value exactly as sent and the expression as the service
//!    advertises it — and the stored resource is left as it was. This model states every
//!    text member's expression with a negative look-ahead over a character class spelled in
//!    UTF-16 surrogate halves, which no regular-expression engine of this tree compiles, so
//!    the requirement is applied as the class it is
//!    (`src/service/modelled_patterns.rs`); these rows are what pins that it is applied at
//!    all, on whichever operation carries the member.
//! 2. `UpdateCollaboration` replaces exactly the members its request carries, leaves every
//!    member it omits as stored, and every read of the collaboration — the response, the
//!    collaboration-scoped read, the listing, and the memberships in it, which report the
//!    collaboration's current name — serves the one stored record. A caller that is not the
//!    collaboration's owner cannot edit it at all.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses, with the one harness the suites of this crate share
//! ([`super::Emulator`]).

use serde_json::{json, Value};

use super::{collaboration_owned_elsewhere, error_code, error_message, Emulator};

/// The modelled `CollaborationName` `@pattern`, as
/// `smithy_query(query="operation",operation="UpdateCollaboration")` reports it for `name`.
/// `DisplayName` (the creator's display name) declares the same expression.
const NAME_PATTERN: &str = r"^(?!\s*$)[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t]*$";

/// The modelled `CollaborationDescription` `@pattern`, from the same query: it reserves a
/// value that is ALL whitespace while admitting the empty string.
const DESCRIPTION_PATTERN: &str =
    r"^(?!\s+$)[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDBFF-\uDC00\uDFFF\t\r\n]*$";

/// The published `@length` maximum of `CollaborationName`, from the same query.
const NAME_MAX_LENGTH: usize = 100;

/// Syntactically valid collaboration ids (the model's `UUID` form) that no create here
/// mints.
const NEVER_MINTED_IDS: [&str; 3] = [
    "00000000-0000-0000-0000-000000000000",
    "ffffffff-ffff-ffff-ffff-ffffffffffff",
    "0123456f-89ab-cdef-0123-456789abcdef",
];

/// The description every collaboration below is created with, so a name-only update can be
/// seen to leave it alone.
const KEPT_DESCRIPTION: &str = "kept across a name-only update";

/// The string at `pointer` in `body`, or a marker naming what was missing.
fn at<'a>(body: &'a Value, pointer: &str) -> &'a str {
    body.pointer(pointer).and_then(Value::as_str).unwrap_or("<absent>")
}

/// The sentence this API refuses a member outside its declared expression with: the fixed
/// opening, the value exactly as sent, the member, and the expression as the service
/// advertises it — without the `^`/`$` pair the model writes around it.
fn pattern_refusal(value: &str, member: &str, declared: &str) -> String {
    let advertised = declared.trim_start_matches('^').trim_end_matches('$');
    format!(
        "The following request parameter is invalid: Value '{value}' at '{member}' failed to \
         satisfy constraint: Member must satisfy regular expression pattern: {advertised}."
    )
}

/// A collaboration to edit.
fn collaboration(name: &str) -> Value {
    json!({
        "name": name,
        "description": KEPT_DESCRIPTION,
        "creatorDisplayName": "namer",
        "creatorMemberAbilities": ["CAN_QUERY", "CAN_RECEIVE_RESULTS"],
        "members": [],
        "queryLogStatus": "DISABLED",
    })
}

/// Create one collaboration and answer its id.
async fn created(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator.create_collaboration(collaboration(name)).await;
    assert_eq!(status, 200, "CreateCollaboration({name:?}) answered {body}");
    at(&body, "/collaboration/id").to_string()
}

/// One row of the refusal table: a request, the member it breaks and the value it sent.
struct Refused {
    label: &'static str,
    method: &'static str,
    path: String,
    body: Value,
    member: &'static str,
    value: &'static str,
    declared: &'static str,
}

/// RULE 1, over the operations and members that carry one of the expressions, and the values
/// each excludes.
#[tokio::test]
async fn a_value_outside_a_members_modelled_expression_is_refused() {
    let emulator = Emulator::new();
    let id = created(&emulator, "pattern-rows").await;
    let collaboration_path = format!("/collaborations/{id}");

    let mut display_name_body = collaboration("display-name-row");
    display_name_body["creatorDisplayName"] = json!(" ");

    let rows = [
        Refused {
            label: "a rename to three spaces",
            method: "PATCH",
            path: collaboration_path.clone(),
            body: json!({ "name": "   " }),
            member: "name",
            value: "   ",
            declared: NAME_PATTERN,
        },
        Refused {
            label: "a rename to one tab",
            method: "PATCH",
            path: collaboration_path.clone(),
            body: json!({ "name": "\t" }),
            member: "name",
            value: "\t",
            declared: NAME_PATTERN,
        },
        Refused {
            label: "a rename to a single space",
            method: "PATCH",
            path: collaboration_path.clone(),
            body: json!({ "name": " " }),
            member: "name",
            value: " ",
            declared: NAME_PATTERN,
        },
        Refused {
            label: "a re-description to spaces and a tab",
            method: "PATCH",
            path: collaboration_path.clone(),
            body: json!({ "description": " \t " }),
            member: "description",
            value: " \t ",
            declared: DESCRIPTION_PATTERN,
        },
        Refused {
            label: "a create whose name is two spaces",
            method: "POST",
            path: "/collaborations".to_string(),
            body: collaboration("  "),
            member: "name",
            value: "  ",
            declared: NAME_PATTERN,
        },
        Refused {
            label: "a create whose creator display name is a space",
            method: "POST",
            path: "/collaborations".to_string(),
            body: display_name_body,
            member: "creatorDisplayName",
            value: " ",
            declared: NAME_PATTERN,
        },
    ];

    for row in rows {
        let (status, answered) = emulator
            .call(row.method, &row.path, Some(row.body))
            .await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status}: {answered}",
            row.label
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "ValidationException",
            "case {:?}: expected ValidationException, got {code:?}",
            row.label
        );
        let stated = error_message(&answered);
        let expected = pattern_refusal(row.value, row.member, row.declared);
        assert_eq!(
            stated, expected,
            "case {:?}: expected {expected:?}, got {stated:?}",
            row.label
        );
    }

    // Every refusal above left the stored collaboration exactly as it was created.
    let (status, read) = emulator.get_collaboration(&id).await;
    assert_eq!(status, 200, "GetCollaboration answered {read}");
    assert_eq!(
        at(&read, "/collaboration/name"),
        "pattern-rows",
        "a refused rename must leave the stored name alone, got {read}"
    );
    assert_eq!(
        at(&read, "/collaboration/description"),
        KEPT_DESCRIPTION,
        "a refused re-description must leave the stored description alone, got {read}"
    );
}

/// RULE 1, from the other side: a value the member's expression and bounds ADMIT is stored,
/// whatever whitespace it carries inside, and a value past the published `@length` maximum
/// is refused for that bound rather than for the expression. The rows span the admitted
/// forms and both published name bounds plus one past the maximum.
#[tokio::test]
async fn a_value_the_expression_admits_is_stored() {
    let emulator = Emulator::new();
    let id = created(&emulator, "admitted-rows").await;
    let path = format!("/collaborations/{id}");
    let longest = "n".repeat(NAME_MAX_LENGTH);

    let rows: Vec<(&str, &str, String)> = vec![
        (
            "name",
            "whitespace around a non-blank name",
            "  padded  name  ".to_string(),
        ),
        ("name", "a tab between words", "tab\there".to_string()),
        ("name", "the shortest admitted name", "x".to_string()),
        ("name", "the longest admitted name", longest),
        ("description", "the empty description", String::new()),
        (
            "description",
            "a description keeping its spaces",
            " spaced ".to_string(),
        ),
        (
            "description",
            "a description with a line break",
            "one\ntwo".to_string(),
        ),
    ];

    for (member, label, value) in rows {
        let (status, answered) = emulator
            .call("PATCH", &path, Some(json!({ member: value })))
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status}: {answered}"
        );
        let (status, read) = emulator.get_collaboration(&id).await;
        assert_eq!(status, 200, "case {label:?}: GetCollaboration answered {read}");
        let stored = at(&read, &format!("/collaboration/{member}"));
        assert_eq!(
            stored, value,
            "case {label:?}: expected the stored {member} to be {value:?}, got {stored:?}"
        );
    }

    let too_long = "n".repeat(NAME_MAX_LENGTH + 1);
    let (status, answered) = emulator
        .call("PATCH", &path, Some(json!({ "name": too_long })))
        .await;
    assert_eq!(
        status, 400,
        "a name one character past the published maximum must be refused, got {status}: \
         {answered}"
    );
    let stated = error_message(&answered);
    let bound = format!(
        "at 'name' failed to satisfy constraint: Member must have length less than or equal \
         to {NAME_MAX_LENGTH}"
    );
    assert!(
        stated.contains(&bound),
        "expected the refusal to state {bound:?}, got {stated:?}"
    );
}

/// RULE 2: an update moves exactly the members the request carries, and every read serves
/// the one stored record.
#[tokio::test]
async fn an_update_moves_only_the_members_the_request_carries() {
    let emulator = Emulator::new();
    let id = created(&emulator, "edited-collaboration").await;
    let path = format!("/collaborations/{id}");

    let (status, membership) = emulator
        .create_membership(json!({
            "collaborationIdentifier": id,
            "queryLogStatus": "DISABLED",
        }))
        .await;
    assert_eq!(status, 200, "CreateMembership answered {membership}");
    let membership_id = at(&membership, "/membership/id").to_string();

    // One member at a time, each leaving the others where they were.
    let steps: [(&str, Value, [&str; 3]); 3] = [
        (
            "a name-only update",
            json!({ "name": "edited-collaboration-renamed" }),
            ["edited-collaboration-renamed", KEPT_DESCRIPTION, "SPARK"],
        ),
        (
            "a description-only update",
            json!({ "description": "re-described, name untouched" }),
            [
                "edited-collaboration-renamed",
                "re-described, name untouched",
                "SPARK",
            ],
        ),
        (
            "an engine-only update",
            json!({ "analyticsEngine": "CLEAN_ROOMS_SQL" }),
            [
                "edited-collaboration-renamed",
                "re-described, name untouched",
                "CLEAN_ROOMS_SQL",
            ],
        ),
    ];

    for (label, body, [name, description, engine]) in steps {
        let (status, answered) = emulator.call("PATCH", &path, Some(body)).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected HTTP 200, got {status}: {answered}"
        );
        for (pointer, expected) in [
            ("/collaboration/name", name),
            ("/collaboration/description", description),
            ("/collaboration/analyticsEngine", engine),
        ] {
            let answered_value = at(&answered, pointer);
            assert_eq!(
                answered_value, expected,
                "case {label:?}: expected {pointer} to answer {expected:?}, got \
                 {answered_value:?}"
            );
            let (_, read) = emulator.get_collaboration(&id).await;
            let stored = at(&read, pointer);
            assert_eq!(
                stored, expected,
                "case {label:?}: expected the stored {pointer} to be {expected:?}, got \
                 {stored:?}"
            );
        }

        // The listing serves the same record.
        let (_, listed) = emulator.call("GET", "/collaborations", None).await;
        let summaries: Vec<Value> = listed
            .pointer("/collaborationList")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter(|row| at(row, "/id") == id)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            summaries.len(),
            1,
            "case {label:?}: expected one listed collaboration for {id}, got {listed}"
        );
        let listed_name = at(&summaries[0], "/name");
        assert_eq!(
            listed_name, name,
            "case {label:?}: expected the listing to serve {name:?}, got {listed_name:?}"
        );

        // So do the memberships in it: a membership reports the collaboration's CURRENT
        // name.
        let (_, read_membership) = emulator.get_membership(&membership_id).await;
        let reported = at(&read_membership, "/membership/collaborationName");
        assert_eq!(
            reported, name,
            "case {label:?}: expected the membership to report {name:?}, got {reported:?}"
        );
    }
}

/// RULE 2's authorization half: this operation "can only be called by the collaboration
/// owner", and it models no not-found error — so an id nothing minted, a collaboration this
/// account only participates in, and one it is no party to all answer the same 403 and
/// rename nothing.
#[tokio::test]
async fn a_collaboration_the_caller_does_not_own_is_refused() {
    let emulator = Emulator::new();

    let participant = collaboration_owned_elsewhere(&emulator, "owned-elsewhere", Some(&["CAN_QUERY"])).await;
    let outsider = collaboration_owned_elsewhere(&emulator, "no-party-to-it", None).await;
    let rows: Vec<(String, &str)> = NEVER_MINTED_IDS
        .iter()
        .map(|id| ((*id).to_string(), "an id nothing minted"))
        .chain([
            (participant.clone(), "a collaboration this account only participates in"),
            (outsider.clone(), "a collaboration this account is no party to"),
        ])
        .collect();

    for (id, label) in rows {
        let (status, answered) = emulator
            .call(
                "PATCH",
                &format!("/collaborations/{id}"),
                Some(json!({ "name": "renamed-by-a-stranger" })),
            )
            .await;
        assert_eq!(
            status, 403,
            "case {label:?}: expected HTTP 403, got {status}: {answered}"
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "AccessDeniedException",
            "case {label:?}: expected AccessDeniedException, got {code:?}"
        );
    }

    // Neither stored collaboration was renamed.
    for (id, name) in [(&participant, "owned-elsewhere"), (&outsider, "no-party-to-it")] {
        let stored = emulator
            .store()
            .lock()
            .collaborations
            .get(id)
            .map(|record| record.name.clone())
            .unwrap_or_default();
        assert_eq!(
            stored, name,
            "case {id:?}: a refused update must leave the stored name {name:?}, got {stored:?}"
        );
    }
}
