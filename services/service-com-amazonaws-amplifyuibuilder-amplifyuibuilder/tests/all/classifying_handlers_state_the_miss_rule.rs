// SPDX-License-Identifier: CC0-1.0

//! Every handler of this crate that CLASSIFIES an unresolvable id states that
//! classification in its module summary — the set of handlers derived from the code, and
//! the statement held to the wire.
//!
//! The RULE under test: a handler that tells the two refusal classes of an unresolvable id
//! apart states BOTH of them in its module SUMMARY, by WHERE the id resolves — an id a
//! resource of another app environment holds is the wrong scope (the modelled
//! `InvalidParameterException`, HTTP 400), and an id that names no resource anywhere is
//! absent (the modelled `ResourceNotFoundException`, HTTP 404). A handler that states
//! neither has an EMPTY stated contract for a miss, and, because
//! [`super::miss_rule_prose_census`] derives its census from exactly the files that state
//! the rule, it is in no census either — so nothing holds its contract to the answer it
//! gives, which is how the one handler whose classification was once wrong became the one
//! handler whose prose said nothing about it.
//!
//! WHICH handlers classify is not written down here: the set is derived from the code, as
//! the handlers whose body carries both classes into one refusal, so a handler added later
//! is held to stating its contract without anyone putting it on a list. Deriving it is also
//! what covers the kinds a per-kind table cannot: a kind with no delete is no less
//! addressed by the identifier triple than one with both.
//!
//! The last case closes the loop on the wire, for every kind this service addresses by that
//! triple — the codegen job included, which the read-and-delete table cannot drive because
//! that kind has no delete: the status its reader's own prose pairs a class with is the status
//! that class is answered with, end to end over HTTP.
//!
//! The request harness is [`super::codegen_job_scope`]'s, which owns the refusal-class
//! rules themselves.

use crate::codegen_job_scope::{
    create, emulator, read, Kind, APP_ID, ENVIRONMENT, READ_NOT_FOUND_MESSAGE, WRONG_SCOPE_PHRASE,
};
use crate::miss_rule_prose_census::{
    assert_states_the_rule_answered, code_of, prose_copies, rust_sources_under, MissClass,
    HANDLER_DIRECTORY,
};

/// The call a handler of this crate carries both classes of the pair into: the one place an
/// unresolvable id becomes one of the two modelled errors (`crate::state::IdMiss::refusal`,
/// which takes the wrong-scope constructor and the absent one).
const REFUSAL_CALL: &str = "refusal(";

/// The ARGUMENT LIST of the call opening at `at`: the text between its `(` and the `)` that
/// closes it, so a class named further down the handler is never read as one this refusal
/// carries.
fn argument_list(code: &str, at: usize) -> &str {
    let open = at + REFUSAL_CALL.len();
    let mut depth = 1usize;
    for (offset, character) in code[open..].char_indices() {
        match character {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return &code[open..open + offset];
                }
            }
            _ => {}
        }
    }
    &code[open..]
}

/// Whether this code carries both classes of the pair into one refusal: the handler
/// classifies an unresolvable id itself, rather than merely naming a class somewhere.
pub(crate) fn classifies_a_miss(code: &str) -> bool {
    code.match_indices(REFUSAL_CALL).any(|(at, _)| {
        let arguments = argument_list(code, at);
        MissClass::ALL
            .iter()
            .all(|class| arguments.contains(class.shape()))
    })
}

/// The handlers of this crate that classify an unresolvable id, derived from their code.
fn handlers_that_classify_a_miss() -> Vec<String> {
    let handlers: Vec<String> = rust_sources_under(HANDLER_DIRECTORY)
        .into_iter()
        .filter(|(_, source)| classifies_a_miss(&code_of(source)))
        .map(|(path, _)| path)
        .collect();
    assert!(
        handlers.len() >= 2,
        "this crate classifies an unresolvable id in the handlers of several operations, so \
         the derivation must find them in {HANDLER_DIRECTORY}, got {handlers:?}"
    );
    handlers
}

/// Every handler that classifies an unresolvable id states the rule it classifies by, so it
/// is in the derived census and its stated contract is held to the wire by the suites that
/// read that census.
#[test]
fn every_handler_that_classifies_a_miss_states_the_rule_in_its_summary() {
    let censused: Vec<String> = prose_copies()
        .into_iter()
        .map(|(path, _)| path)
        .collect::<Vec<String>>();

    for handler in handlers_that_classify_a_miss() {
        assert!(
            censused.contains(&handler),
            "case {handler:?}: this handler answers both classes of an unresolvable id, so \
             its module summary must state which class such an id falls in (by where the id \
             resolves, naming {:?}) and so stand in the derived census, got {censused:?}",
            MissClass::ALL.map(|class| class.shape())
        );
    }
}

/// The derivation counts the code that performs the classification and nothing else. The
/// rows differ along what it generalises over: how many classes the refusal carries, whether
/// the other class stands inside its argument list or after the call, whether the classes are
/// named in code or in prose, and where that prose stands.
#[test]
fn the_derivation_counts_the_code_that_classifies_and_nothing_else() {
    let rows: [(&str, bool, &str); 7] = [
        (
            "a refusal carrying both classes",
            true,
            "        return Err(store\n\
             \x20           .classify_theme_miss(&input.app_id, &input.environment_name, &input.id)\n\
             \x20           .refusal(\n\
             \x20               GetThemeErrorModeled::InvalidParameterException,\n\
             \x20               GetThemeErrorModeled::ResourceNotFoundException,\n\
             \x20               crate::state::item_not_found,\n\
             \x20           )\n\
             \x20           .into());\n",
        ),
        (
            "a refusal carrying one class",
            false,
            "        return Err(miss\n\
             \x20           .refusal(GetThemeErrorModeled::ResourceNotFoundException)\n\
             \x20           .into());\n",
        ),
        (
            "a one-class refusal with the other class named in the statement after it",
            false,
            "        let absent = miss\n\
             \x20           .refusal(GetThemeErrorModeled::ResourceNotFoundException)\n\
             \x20           .into();\n\
             \x20       let wrong = GetThemeErrorModeled::InvalidParameterException(reported);\n",
        ),
        (
            "a handler that constructs one class without classifying",
            false,
            "        if let Some(refusal) = crate::state::invalid_entity_name(&data.name) {\n\
             \x20           return Err(CreateThemeErrorModeled::InvalidParameterException(refusal)\n\
             \x20               .into());\n\
             \x20       }\n",
        ),
        (
            "both classes named in a comment over the refusal",
            false,
            "        // An id another app environment owns answers the modelled\n\
             \x20       // `InvalidParameterException`, and an id that resolves nowhere the\n\
             \x20       // modelled `ResourceNotFoundException`.\n\
             \x20       return Err(absent.into());\n",
        ),
        (
            "both classes named in the module doc's contract block",
            false,
            "//! ## Errors\n\
             //!\n\
             //! * `InvalidParameterException` (HTTP 400)\n\
             //! * `ResourceNotFoundException` (HTTP 404)\n\
             \n\
             fn handle() {}\n",
        ),
        (
            "a handler that classifies nothing",
            false,
            "        Ok(GetMetadataOutput { features })\n",
        ),
    ];

    for (case, expected, source) in rows {
        let classifies = classifies_a_miss(&code_of(source));
        assert_eq!(
            classifies, expected,
            "case {case:?}: expected the derivation to count this code as classifying an \
             unresolvable id = {expected}, got {classifies}"
        );
    }
}

/// The handler that READS one kind: `src/ops/get_<stem>.rs`, with the stem derived from the
/// collection the kind is addressed under (`codegen-jobs` is read by `get_codegen_job.rs`),
/// so the kinds the harness drives name their own readers without a list.
fn read_handler_of(kind: Kind) -> String {
    let collection = kind.collection();
    let singular = collection.strip_suffix('s').unwrap_or(collection);
    format!("{HANDLER_DIRECTORY}/get_{}.rs", singular.replace('-', "_"))
}

/// A well-formed version 4 UUID nothing ever created, and an id that is no UUID at all:
/// both name no resource anywhere.
const ABSENT_ROWS: [(&str, &str); 2] = [
    ("a uuid nothing created", "44444444-4444-4444-8444-444444444444"),
    ("an id that is no uuid at all", "no-such-record"),
];

/// Every reader addressed by the identifier triple states both classes of an unresolvable
/// id, and the status its prose pairs a class with is the status this run observed that
/// class being answered with.
///
/// The rows differ along what the rule generalises over: the resource KIND addressed (every
/// one this service addresses by the triple, whether or not it also has a delete), which
/// half of the (appId, environmentName) pair a wrong-scope row gets wrong, and the FORM of
/// an id that resolves nowhere.
#[tokio::test]
async fn every_readers_stated_classes_are_the_classes_it_answers() {
    let censused = prose_copies();
    let paths: Vec<&str> = censused.iter().map(|(path, _)| path.as_str()).collect();

    let wrong_scope_rows = [
        ("another app, the same environment", "d9999zzzz", ENVIRONMENT),
        ("the same app, another environment", APP_ID, "production"),
    ];

    for kind in Kind::ALL {
        let path = read_handler_of(kind);
        let (_, source) = censused
            .iter()
            .find(|(censused, _)| *censused == path)
            .unwrap_or_else(|| {
                panic!(
                    "case {path:?}: the {kind:?} reader answers both classes of an \
                     unresolvable id, so its module summary must state them and stand in the \
                     derived census, got {paths:?}"
                )
            });

        let router = emulator();
        let owned = create(&router, kind, APP_ID, ENVIRONMENT, "Owned").await;

        // What the wire answers for each class, read off this run rather than written down.
        let mut observed: Vec<(MissClass, String, u16)> = Vec::new();
        for (row, app_id, environment) in wrong_scope_rows {
            let case = format!("{row}, on the {kind:?} read");
            let answer = read(&router, kind, app_id, environment, &owned).await;
            assert!(
                answer.message().contains(WRONG_SCOPE_PHRASE),
                "case {case:?}: a wrong-scope refusal's message must contain \
                 {WRONG_SCOPE_PHRASE:?}, got {:?}",
                answer.message()
            );
            observed.push((MissClass::WrongScope, case, answer.status));
        }
        for (row, unknown) in ABSENT_ROWS {
            let case = format!("{row}, on the {kind:?} read");
            let answer = read(&router, kind, APP_ID, ENVIRONMENT, unknown).await;
            assert_eq!(
                answer.message(),
                READ_NOT_FOUND_MESSAGE,
                "case {case:?}: expected the message {READ_NOT_FOUND_MESSAGE:?}, got {:?}",
                answer.message()
            );
            observed.push((MissClass::Absent, case, answer.status));
        }

        let answered: [(MissClass, u16); 2] = MissClass::ALL.map(|class| {
            let rows: Vec<&(MissClass, String, u16)> = observed
                .iter()
                .filter(|(observed_class, _, _)| *observed_class == class)
                .collect();
            let (_, first_case, status) = rows
                .first()
                .expect("every class of the pair is driven for every kind");
            for (_, case, other) in &rows {
                assert_eq!(
                    other, status,
                    "case {case:?}: every call of the {class:?} class must answer one status, \
                     but {first_case:?} answered {status} and this one {other}"
                );
            }
            (class, *status)
        });
        let [(_, wrong_scope_status), (_, absent_status)] = answered;
        assert_ne!(
            wrong_scope_status, absent_status,
            "case {path:?}: the two classes are two refusals, so the {kind:?} read must not \
             answer them with one status, got {wrong_scope_status} for both"
        );

        // The reader's own prose, held to those two answers — the one reading every suite of
        // this crate that holds this prose to the wire makes
        // ([`crate::miss_rule_prose_census::assert_states_the_rule_answered`]).
        assert_states_the_rule_answered(&path, source, answered);
    }
}
