// SPDX-License-Identifier: CC0-1.0

//! Every handler of this crate addressed by a resource ARN, against the miss rule its own
//! module doc states.
//!
//! The RULE under test: a handler reached by an ARN is held to the prose rule exactly as a
//! handler reached by the identifier triple in its URI is, because the ARN carries that very
//! triple — an id a resource of another app environment owns is a request made in the wrong
//! scope (the modelled `InvalidParameterException`, HTTP 400) and an id that resolves
//! nowhere in the collection the ARN names is absent (the modelled
//! `ResourceNotFoundException`, HTTP 404). So its module doc stands in the derived census of
//! prose copies, and the classes that census holds it to are the classes its own operations
//! answer.
//!
//! WHICH handlers those are is derived from the code — the handlers that resolve their
//! target by the request's ARN member and carry both classes into one refusal themselves —
//! so a handler added to this surface later is held to stating its contract without anyone
//! listing it. The derived set is also held EQUAL to the set of operations driven over the
//! wire below, so neither half can quietly grow past the other: that gap is what a census
//! kept by hand opens.
//!
//! The last case closes the loop on the wire: both classes are driven through every
//! operation of this surface, on every collection this service names a tagged resource
//! under, and each derived handler's own prose is then held to the statuses that run
//! observed ([`super::miss_rule_prose_census::assert_states_the_rule_answered`]).
//!
//! The request harness is [`super::resource_tagging`]'s, which owns the tagging surface's
//! own rules; the code reading that decides whether a handler classifies a miss itself is
//! [`super::classifying_handlers_state_the_miss_rule`]'s.

use serde_json::json;
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::state::WRONG_SCOPE_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::classifying_handlers_state_the_miss_rule::classifies_a_miss;
use crate::miss_rule_prose_census::{
    assert_states_the_rule_answered, code_of, prose_copies, rust_sources_under, MissClass,
    HANDLER_DIRECTORY,
};
use crate::resource_tagging::{
    arn, create, emulator, list_tags, tag, untag, Answer, APP_ID, COLLECTIONS, ENVIRONMENT,
    NOT_FOUND_MESSAGE,
};

/// The input member a handler of this surface resolves its target by, as the generated input
/// struct spells it: every operation bound to `/tags/{resourceArn}` takes the ARN as its one
/// `@httpLabel`
/// (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`).
const ARN_INPUT_MEMBER: &str = "input.resource_arn";

/// Whether this code resolves the resource it answers for by the request's ARN.
fn addresses_a_resource_by_arn(code: &str) -> bool {
    code.contains(ARN_INPUT_MEMBER)
}

/// Whether this FILE is a handler addressed by an ARN that classifies an unresolvable id
/// itself: its code resolves the target by the ARN member and carries both classes of the
/// pair into one refusal. Read off the code alone, so prose that names either is never taken
/// for code that uses it.
fn resolves_an_arn_and_classifies(source: &str) -> bool {
    let code = code_of(source);
    addresses_a_resource_by_arn(&code) && classifies_a_miss(&code)
}

/// The handlers of this crate addressed by a resource ARN, derived from their code: the path
/// from the crate root, and the source its module doc is read out of.
fn arn_addressed_handlers() -> Vec<(String, String)> {
    let handlers: Vec<(String, String)> = rust_sources_under(HANDLER_DIRECTORY)
        .into_iter()
        .filter(|(_, source)| resolves_an_arn_and_classifies(source))
        .collect();
    assert!(
        handlers.len() >= 2,
        "this crate answers several operations addressed by a resource ARN, so the \
         derivation must find them in {HANDLER_DIRECTORY}, got {:?}",
        handlers
            .iter()
            .map(|(path, _)| path.as_str())
            .collect::<Vec<&str>>()
    );
    handlers
}

/// One operation of this surface, as the wire reaches it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaggingOperation {
    ListTags,
    Tag,
    Untag,
}

impl TaggingOperation {
    /// Every operation the model binds to `/tags/{resourceArn}`: the reader, the write and
    /// the removal, each declaring both classes of the pair
    /// (`smithy_query(query="operation",operation="ListTagsForResource,TagResource,UntagResource")`).
    const ALL: [Self; 3] = [Self::ListTags, Self::Tag, Self::Untag];

    /// The handler file that implements this operation, which is where its prose copy of the
    /// rule lives.
    fn handler_path(self) -> String {
        let stem = match self {
            Self::ListTags => "list_tags_for_resource",
            Self::Tag => "tag_resource",
            Self::Untag => "untag_resource",
        };
        format!("{HANDLER_DIRECTORY}/{stem}.rs")
    }

    /// Call this operation for one ARN. The write and the removal name the key the created
    /// resources carry, so a refusal that wrongly succeeded would be visible as a changed tag
    /// set rather than only as a status.
    async fn address(self, router: &MultiServiceRouter, resource_arn: &str) -> Answer {
        match self {
            Self::ListTags => list_tags(router, resource_arn).await,
            Self::Tag => tag(router, resource_arn, &json!({TAG_KEY: TAG_VALUE})).await,
            Self::Untag => untag(router, resource_arn, &[TAG_KEY.to_string()]).await,
        }
    }
}

/// The one tag every resource of the wire case is created with, and the key the write and the
/// removal name.
const TAG_KEY: &str = "owner";
const TAG_VALUE: &str = "platform";

/// Every handler addressed by a resource ARN states the rule, so it stands in the derived
/// census and its prose is held to the wire by the suites that read that census — and the
/// handlers the code defines are exactly the operations the wire case below drives.
#[test]
fn every_arn_addressed_handler_stands_in_the_derived_census() {
    let censused: Vec<String> = prose_copies().into_iter().map(|(path, _)| path).collect();

    let mut derived: Vec<String> = arn_addressed_handlers()
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    derived.sort();

    for path in &derived {
        assert!(
            censused.contains(path),
            "case {path:?}: this handler answers both classes of an id its ARN cannot \
             resolve, so its module summary must state which class such an id falls in (by \
             where the id resolves, naming {:?}) and so stand in the derived census, got \
             {censused:?}",
            MissClass::ALL.map(|class| class.shape())
        );
    }

    let mut driven: Vec<String> = TaggingOperation::ALL
        .iter()
        .map(|operation| operation.handler_path())
        .collect();
    driven.sort();
    assert_eq!(
        derived, driven,
        "case the ARN-addressed census: the handlers whose code resolves a resource by the \
         request's ARN are the operations this suite drives, so a handler outside the table \
         (or a table row whose handler stopped classifying) must be reconciled here rather \
         than held to nothing"
    );
}

/// The derivation counts the code that resolves an ARN and classifies, and nothing else. The
/// rows differ along what it generalises over: whether the target is resolved by the ARN or
/// by the triple in the URI, how many classes the refusal carries, and whether the ARN member
/// is named in code or only in prose.
#[test]
fn the_derivation_counts_the_code_that_resolves_an_arn_and_classifies() {
    let rows: [(&str, bool, &str); 5] = [
        (
            "an ARN read that carries both classes into one refusal",
            true,
            "        let tags = crate::state::resource_tags(&mut store, &input.resource_arn, now)\n\
             \x20           .map_err(|miss| {\n\
             \x20               miss.refusal(\n\
             \x20                   ListTagsForResourceErrorModeled::InvalidParameterException,\n\
             \x20                   ListTagsForResourceErrorModeled::ResourceNotFoundException,\n\
             \x20                   crate::state::item_not_found,\n\
             \x20               )\n\
             \x20           })?;\n",
        ),
        (
            "an ARN write that carries both classes into one refusal",
            true,
            "        let written = crate::state::with_resource_tags_mut(\n\
             \x20           &mut store,\n\
             \x20           &input.resource_arn,\n\
             \x20           now,\n\
             \x20           |tags| tags.extend(input.tags),\n\
             \x20       );\n\
             \x20       if let Err(miss) = written {\n\
             \x20           return Err(miss\n\
             \x20               .refusal(\n\
             \x20                   TagResourceErrorModeled::InvalidParameterException,\n\
             \x20                   TagResourceErrorModeled::ResourceNotFoundException,\n\
             \x20                   crate::state::item_not_found,\n\
             \x20               )\n\
             \x20               .into());\n\
             \x20       }\n",
        ),
        (
            "an ARN handler that refuses one class only",
            false,
            "        let tags = crate::state::resource_tags(&mut store, &input.resource_arn, now)\n\
             \x20           .map_err(|miss| {\n\
             \x20               miss.refusal(ListTagsForResourceErrorModeled::ResourceNotFoundException)\n\
             \x20           })?;\n",
        ),
        (
            "a handler addressed by the triple in its URI",
            false,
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
            "a module doc that names the ARN member in prose, over a triple-addressed body",
            false,
            "//! The tag set of the resource `input.resource_arn` names.\n\
             \n\
             \x20       return Err(store\n\
             \x20           .classify_theme_miss(&input.app_id, &input.environment_name, &input.id)\n\
             \x20           .refusal(\n\
             \x20               GetThemeErrorModeled::InvalidParameterException,\n\
             \x20               GetThemeErrorModeled::ResourceNotFoundException,\n\
             \x20               crate::state::item_not_found,\n\
             \x20           )\n\
             \x20           .into());\n",
        ),
    ];

    for (case, expected, source) in rows {
        let derived = resolves_an_arn_and_classifies(source);
        assert_eq!(
            derived, expected,
            "case {case:?}: expected the derivation to count this code as a handler \
             addressed by an ARN that classifies a miss = {expected}, got {derived}"
        );
    }
}

/// The app environments an ARN can address a resource of this one from, and the forms an id
/// that resolves nowhere arrives in. The rows differ along what the rule generalises over:
/// which half of the (appId, environmentName) pair a wrong-scope row gets wrong, and the FORM
/// of an id nothing holds.
const WRONG_SCOPE_ROWS: [(&str, &str, &str); 2] = [
    ("another app, the same environment", "d9999zzzz", ENVIRONMENT),
    ("the same app, another environment", APP_ID, "production"),
];
const ABSENT_ROWS: [(&str, &str); 2] = [
    ("a uuid nothing created", "33333333-3333-4333-8333-333333333333"),
    ("an id that is no uuid at all", "no-such-resource"),
];

/// Every operation addressed by an ARN answers the two classes of an unresolvable id with two
/// statuses, over every collection this service names a tagged resource under — and the prose
/// of every handler the code derives as ARN-addressed is the rule those answers follow, read
/// off this run rather than from a number written down beside it.
#[tokio::test]
async fn every_arn_addressed_handlers_stated_classes_are_the_classes_it_answers() {
    let router = emulator();
    let mut observed: Vec<(MissClass, String, u16)> = Vec::new();

    for collection in COLLECTIONS {
        let created = create(
            &router,
            collection,
            APP_ID,
            ENVIRONMENT,
            "Owned",
            Some(&json!({TAG_KEY: TAG_VALUE})),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "the {collection} create must succeed, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();

        for operation in TaggingOperation::ALL {
            for (row, app_id, environment) in WRONG_SCOPE_ROWS {
                let case = format!("{row} on {operation:?} of a {collection} resource");
                let answer = operation
                    .address(&router, &arn(collection, app_id, environment, &id))
                    .await;
                assert_eq!(
                    answer.message(),
                    WRONG_SCOPE_MESSAGE,
                    "case {case:?}: expected the message {WRONG_SCOPE_MESSAGE:?}, got {:?}",
                    answer.message()
                );
                observed.push((MissClass::WrongScope, case, answer.status));
            }

            for (row, absent) in ABSENT_ROWS {
                let case = format!("{row} on {operation:?} of a {collection} resource");
                let answer = operation
                    .address(&router, &arn(collection, APP_ID, ENVIRONMENT, absent))
                    .await;
                assert_eq!(
                    answer.message(),
                    NOT_FOUND_MESSAGE,
                    "case {case:?}: expected the message {NOT_FOUND_MESSAGE:?}, got {:?}",
                    answer.message()
                );
                observed.push((MissClass::Absent, case, answer.status));
            }
        }

        // Neither refusal wrote anything: the resource its owner addresses still carries
        // exactly the tag set its create persisted, key and value.
        let listed = list_tags(&router, &arn(collection, APP_ID, ENVIRONMENT, &id)).await;
        assert_eq!(
            listed.status, 200,
            "case the owned {collection} resource: its tag set must still read, got {} with \
             {:?}",
            listed.status, listed.body
        );
        assert_eq!(
            listed.tags(),
            json!({TAG_KEY: TAG_VALUE}),
            "case the owned {collection} resource: a refused call must leave the stored tag \
             set as it was, got {:?}",
            listed.tags()
        );
    }

    // The status each class was answered with on this run. A class answered two statuses is
    // no class at all, so that fails here rather than being averaged away.
    let answered: [(MissClass, u16); 2] = MissClass::ALL.map(|class| {
        let rows: Vec<&(MissClass, String, u16)> = observed
            .iter()
            .filter(|(observed_class, _, _)| *observed_class == class)
            .collect();
        let (_, first_case, status) = rows
            .first()
            .expect("every class of the pair is driven for every operation and collection");
        for (_, case, other) in &rows {
            assert_eq!(
                other, status,
                "case {case:?}: every call of the {class:?} class must answer one status, but \
                 {first_case:?} answered {status} and this one {other}"
            );
        }
        (class, *status)
    });

    let [(first_class, first_status), (second_class, second_status)] = answered;
    assert_ne!(
        first_status, second_status,
        "the {first_class:?} and {second_class:?} classes are two refusals, so one operation \
         must not answer them with one status, got {first_status} for both"
    );

    // Each ARN-addressed handler's own prose, held to those two answers — the one reading
    // every suite of this crate that holds this prose to the wire makes.
    for (path, source) in arn_addressed_handlers() {
        assert_states_the_rule_answered(&path, &source, answered);
    }
}
