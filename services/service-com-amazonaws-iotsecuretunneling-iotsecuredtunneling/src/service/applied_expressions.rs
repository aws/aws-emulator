// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` this service's boundary DECLARES and no engine in front of it will
//! compile, applied as the class of values that expression states.
//!
//! ## The rule
//!
//! A member's `@pattern` is a rule about the REQUEST: a value the expression does not admit is
//! refused in the input-validation plane — this service's constraint envelope, naming the member
//! and quoting the expression ([`super::validation`]) — before anything the request names is
//! resolved and before any handler is asked. That holds for every expression a model declares,
//! whatever it costs to compile: an expression the validator in front of this service cannot
//! build a program for is treated there as SATISFIED (`pattern_matches` in
//! `vendor/smithy-schema-server/src/constraints.rs`, read-only from here), so the requirement
//! reaches no request, the value travels past the walk and is written into this service's state,
//! and a value AWS refuses as invalid input becomes durable here — served back by every later
//! read of the resource it was stored on, while the 400 branch of a caller's error handling is
//! never reached.
//!
//! The whole rule — which positions of an operation's input carry an expression, how the class
//! is held to, the bounds one request's evaluation is kept inside, and how the violations are
//! merged with the ones the framework's own walk found — is
//! [`::service_common::unapplied_patterns`], THE HOME for it. Nothing of it is restated here:
//! what this module states is only WHICH class is applied to WHICH declared expression, and the
//! positions it is applied at are read off the operation's own input SCHEMA, so a further member
//! targeting that type — on any operation, in any binding — is held to it without a line being
//! added here.
//!
//! ## Which expression, and why no engine applies it
//!
//! One expression of this model states a value's whole SIZE as a repetition of a Unicode
//! property class: `^[^\p{C}]{1,2048}$`, 1 to 2048 characters none of which is a Unicode OTHER
//! character. Such an expression compiles to one copy of that class per repetition, and the
//! class complementing `\p{C}` is most of Unicode, so the program is far past the ceiling the
//! engine the boundary validates with builds one under — and past the raised ceiling
//! `::service_common::unapplied_patterns` compiles a wide repetition under as well, which this
//! module's own suite pins. Held here as the class itself ([`is_unbroken_text`]), which is a
//! linear pass over the value and no matching at all.
//!
//! The one string shape of this model declaring that expression is `Description`
//! (`smithy_query(query="shape", shape="com.amazonaws.iotsecuretunneling#Description")`), and
//! the class follows the SHAPE: the walk over an input schema reaches every member targeting it.
//! No structure a request of this service NESTS below an operation's input declares a member
//! targeting it — `DestinationConfig`, `TimeoutConfig` and `Tag` declare none — so no nested
//! shape has to be named ([`NESTED_BODY_SHAPES`]).
//!
//! ## What is NOT decided here
//!
//! Nothing about the refusal. Each violation is reported as the member's DECLARED expression, so
//! the clause, its value half, the counted envelope and the error shape are
//! [`super::validation`]'s own — the same ones a clause the framework's walk found carries — and
//! a request breaking one of each is ONE counted refusal ([`stated_together`]).

use ::aws_smithy_schema::Schema;
use ::service_common::unapplied_patterns::{AdmittedValues, NestedBodyShapes};
use ::smithy_server_runtime::{Operation, ServerHttpProtocol, Violation};
use ::unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};
use aws_smithy_runtime_api::http::Request as WireRequest;

/// The expression the shape admitting unbroken text declares, as the model writes it.
const UNBROKEN_TEXT: &str = r"^[^\p{C}]{1,2048}$";

/// How many characters the repetition of that expression admits, at least and at most.
const UNBROKEN_TEXT_CHARACTERS: ::std::ops::RangeInclusive<usize> = 1..=2048;

/// The structures a request BODY carries below an input's own members whose members declare that
/// expression: none, for the reason the module header states.
const NESTED_BODY_SHAPES: NestedBodyShapes = &[];

/// Which values the class applied to the member declaring `declared` admits, or `None` for an
/// expression the validator in front of this service builds a program for and applies itself.
///
/// Keyed by the expression's own text, so the class answered for a member is the one its model
/// declares and a member whose expression is not among these is untouched.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    match declared {
        UNBROKEN_TEXT => Some(is_unbroken_text),
        _ => None,
    }
}

/// Whether `value` is text [`UNBROKEN_TEXT`] admits: every character of it is outside the
/// Unicode OTHER group, and it holds as many characters as that expression's repetition admits.
///
/// A character is admitted where it belongs to none of the categories `\p{C}` names — a control,
/// format, surrogate, private-use or unassigned code point — which the maintained
/// [`::unicode_properties`] tables group as OTHER, so a code point this refuses is one Unicode
/// assigns to one of those categories rather than one named by a character range written here.
///
/// The size half is counted in CHARACTERS, which is what a repetition of a character class
/// counts, and the count stops at the maximum: a value past it is refused whatever follows.
fn is_unbroken_text(value: &str) -> bool {
    let mut characters = 0usize;
    for character in value.chars() {
        if matches!(
            character.general_category_group(),
            GeneralCategoryGroup::Other
        ) {
            return false;
        }
        characters += 1;
        if characters > *UNBROKEN_TEXT_CHARACTERS.end() {
            return false;
        }
    }
    UNBROKEN_TEXT_CHARACTERS.contains(&characters)
}

/// Every value of `req` the class applied to `Op`'s members refuses — the forwarding this layer
/// compiles per operation, and nothing else.
///
/// The echo each violation was collected with is dropped: the violation already carries the
/// value a clause of this service quotes, under the one ceiling every clause restored from the
/// framework's walk is held to, so nothing here re-reads the request for it.
pub(crate) fn violations_outside_the_applied_class<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &WireRequest,
) -> Vec<Violation> {
    ::service_common::unapplied_patterns::violations_outside_the_applied_class::<Op>(
        protocol,
        req,
        applied_class,
        NESTED_BODY_SHAPES,
    )
    .into_iter()
    .map(|(violation, _echo)| violation)
    .collect()
}

/// The violations of one refused request stated TOGETHER: the ones the framework's own walk
/// found and the ones `outside` the class applied here, in the order one refusal of this service
/// states its clauses — and the walk's own alone where the class refused nothing, so a request
/// this layer has nothing to say about is refused exactly as it was before.
///
/// Non-generic: the merge is the same for every operation, so only the operation's input schema
/// reaches it.
pub(crate) fn stated_together(
    schema: &'static Schema,
    walked: Vec<Violation>,
    outside: Vec<Violation>,
) -> Vec<Violation> {
    if outside.is_empty() {
        return walked;
    }
    ::service_common::unapplied_patterns::stated_together(schema, walked, outside)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    use super::*;

    /// The expression this module keys its class by is one the MODEL really declares, and one
    /// the validator in front of this service really does not apply — the two facts that make
    /// this layer the place the requirement is applied at all.
    #[test]
    fn the_class_is_keyed_by_an_expression_the_model_declares_and_no_engine_applies() {
        let model = ::std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/smithy-model/com-amazonaws-iotsecuretunneling-iotsecuredtunneling.json"
        ))
        .expect("the model that generated this crate ships beside it");
        assert!(
            model.contains(&UNBROKEN_TEXT.replace('\\', "\\\\")),
            "expected the model to declare {UNBROKEN_TEXT:?}"
        );
        assert!(
            applied_class(UNBROKEN_TEXT).is_some(),
            "expected a class for {UNBROKEN_TEXT:?}"
        );
        assert!(
            !::service_common::unapplied_patterns::applied_at_the_boundary(UNBROKEN_TEXT),
            "expected the validator in front of this service not to apply {UNBROKEN_TEXT:?}; \
             with it applied there this layer has nothing to add"
        );
        assert!(
            ::service_common::unapplied_patterns::modelled_pattern_admits_wide_repetition(
                UNBROKEN_TEXT,
                "remote\tsupport session"
            ),
            "expected even the raised program ceiling not to hold {UNBROKEN_TEXT:?}; with it \
             compiled there the class below would be a second reading of one expression"
        );
        // Every OTHER expression this model declares is applied by that validator, so this
        // layer touches none of them.
        for expression in [
            r"^[a-zA-Z0-9_\-+=:]{1,128}$",
            "^[a-zA-Z0-9_=-]{1,4096}$",
            "^[a-zA-Z0-9:_-]+$",
            r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$",
        ] {
            assert!(
                applied_class(expression).is_none(),
                "case {expression:?}: expected no class for an expression the validator in \
                 front of this service applies as published"
            );
        }
    }

    /// RULE: the class admits text of 1 to 2048 characters none of which is a Unicode OTHER
    /// character, and admits nothing of a value outside either half of that.
    ///
    /// The rows span what the expression decides: the size bounds (the shortest admitted value,
    /// the longest, the empty value the repetition's floor excludes, and one character past its
    /// ceiling) and the category of each character (visible text of and beyond ASCII, spaces and
    /// separators the class does NOT exclude, and one value per category `\p{C}` names — a C0
    /// control, a C1 control, a format character, a private-use code point and an unassigned
    /// one).
    #[test]
    fn only_text_free_of_control_characters_and_within_the_repetition_is_admitted() {
        let at_the_maximum = "d".repeat(2048);
        let past_the_maximum = "d".repeat(2049);
        // A character beyond the Basic Multilingual Plane is ONE character, so a value of them
        // is inside the repetition at the count the class counts rather than at its byte length.
        let astral_at_the_maximum = "\u{1f527}".repeat(2048);
        // (case, the submitted text, whether the class admits it)
        let rows: [(&str, &str, bool); 16] = [
            ("one character", "x", true),
            ("ASCII text", "remote support session", true),
            ("text carrying the ASCII space", "session 7", true),
            ("punctuation and symbols", "ssh: batch #7 (owner=field/ops)!", true),
            ("letters beyond ASCII", "session à distance", true),
            ("a no-break space, which the class admits", "remote\u{a0}session", true),
            ("a line separator, which the class admits", "remote\u{2028}session", true),
            ("the repetition's maximum", &at_the_maximum, true),
            ("the maximum in astral characters", &astral_at_the_maximum, true),
            ("the empty value", "", false),
            ("one character past the maximum", &past_the_maximum, false),
            ("a tab", "remote\tsupport session", false),
            ("a newline", "remote\nsupport session", false),
            ("a C1 control character", "remote\u{85}session", false),
            ("a format character", "remote\u{200b}session", false),
            ("a private-use code point", "remote\u{e000}session", false),
        ];
        for (case, submitted, admitted) in rows {
            assert_eq!(
                is_unbroken_text(submitted),
                admitted,
                "case {case:?}: expected the class to admit it == {admitted}, got {:?} for a \
                 value of {} character(s)",
                is_unbroken_text(submitted),
                submitted.chars().count()
            );
        }
        // An unassigned code point is OTHER too, and which code points are unassigned is the
        // maintained tables' to say rather than this suite's: the plane 3 code point below is
        // unassigned in the tables this crate compiles against.
        assert!(
            !is_unbroken_text("remote\u{3fffd}session"),
            "case \"an unassigned code point\": expected the class to refuse it"
        );
    }

    /// The region every call below is signed for.
    const REGION: &str = "eu-west-1";

    /// A router carrying only this service, over the engine the test also inspects.
    fn mount(engine: &Arc<::engine::InMemoryEngine>) -> MultiServiceRouter {
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(engine)));
        router
    }

    /// Call one operation the way an SDK does and return `(status, body)`.
    async fn call(router: &MultiServiceRouter, operation: &str, input: &Value) -> (u16, Value) {
        let body = serde_json::to_vec(input).expect("serialize the request body");
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("IoTSecuredTunneling.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/\
                     IoTSecuredTunneling/aws4_request, SignedHeaders=host, Signature=abc"
                ),
            )
            .body(::bytes::Bytes::from(body))
            .expect("build the request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// The expression a clause of this service quotes for `Description`: the character grammar
    /// without the whole-value anchors the model writes around it
    /// ([`super::super::validation`]'s rule 1).
    const PUBLISHED: &str = r"[^\p{C}]{1,2048}";

    /// RULE, end to end: `OpenTunnel` carrying a description outside the modelled expression is
    /// refused 400 `ValidationException` in AWS's constraint envelope, naming the member and
    /// quoting that expression, and mints nothing — so the listing that follows reports no
    /// tunnel for it; one inside the expression is served and listed.
    #[tokio::test]
    async fn a_description_outside_the_modelled_expression_is_refused_and_nothing_is_minted() {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let router = mount(&engine);
        let past_the_maximum = "d".repeat(2049);
        // (case, the description the request carries)
        let refused: [(&str, &str); 6] = [
            ("a tab", "remote\tsupport session"),
            ("a newline", "remote\nsupport session"),
            ("a C0 control character", "remote\u{7}session"),
            ("a format character", "remote\u{200b}session"),
            ("the empty description", ""),
            ("one character past the maximum", &past_the_maximum),
        ];
        for (case, description) in refused {
            let (status, body) = call(
                &router,
                "OpenTunnel",
                &json!({
                    "description": description,
                    "destinationConfig": {"thingName": "thing-1", "services": ["SSH"]},
                }),
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, answered {status} {body:?}"
            );
            assert_eq!(
                body["__type"].as_str().unwrap_or_default(),
                "ValidationException",
                "case {case:?}: answered {body:?}"
            );
            assert_eq!(
                body["message"].as_str().unwrap_or_default(),
                format!(
                    "1 validation error detected: Value '{description}' at 'description' failed \
                     to satisfy constraint: Member must satisfy regular expression pattern: \
                     {PUBLISHED}"
                ),
                "case {case:?}: answered {body:?}"
            );
            assert!(
                body["tunnelId"].is_null() && body["tunnelArn"].is_null(),
                "case {case:?}: a refused request hands out nothing, answered {body:?}"
            );

            let (status, listed) = call(&router, "ListTunnels", &json!({})).await;
            assert_eq!(
                status, 200,
                "case {case:?}: ListTunnels answered {status} {listed:?}"
            );
            assert_eq!(
                listed["tunnelSummaries"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: a refused OpenTunnel stores no tunnel, listed {listed:?}"
            );
        }

        // The same member, inside the expression: served, stored and listed — so the refusals
        // above are the expression's doing and not the member's.
        let (status, opened) = call(
            &router,
            "OpenTunnel",
            &json!({
                "description": "remote support session",
                "destinationConfig": {"thingName": "thing-1", "services": ["SSH"]},
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case \"a description inside the expression\": answered {status} {opened:?}"
        );
        let (status, listed) = call(&router, "ListTunnels", &json!({})).await;
        assert_eq!(
            status, 200,
            "case \"a description inside the expression\": ListTunnels answered {status}"
        );
        let summaries = listed["tunnelSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            summaries.len(),
            1,
            "case \"a description inside the expression\": listed {listed:?}"
        );
        assert_eq!(
            summaries[0]["description"].as_str(),
            Some("remote support session"),
            "case \"a description inside the expression\": listed {listed:?}"
        );
    }

    /// RULE: a request breaking the expression applied here AND a constraint the framework's own
    /// walk applies is ONE counted refusal, whose clauses name the members in the order the
    /// input declares them.
    #[tokio::test]
    async fn a_request_breaking_both_is_one_counted_refusal() {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let router = mount(&engine);
        let (status, body) = call(
            &router,
            "OpenTunnel",
            &json!({
                "description": "remote\tsupport session",
                // `ThingName` is `@length` 1..128 and `^[a-zA-Z0-9:_-]+$`, so a name carrying a
                // space is a clause the framework's own walk finds — stated in this service's
                // own sentence for a destination naming no addressable thing.
                "destinationConfig": {"thingName": "thing one", "services": ["SSH"]},
            }),
        )
        .await;
        assert_eq!(status, 400, "expected 400, answered {status} {body:?}");
        assert_eq!(
            body["__type"].as_str().unwrap_or_default(),
            "ValidationException",
            "answered {body:?}"
        );

        // And with the destination clean, the description's clause is the whole refusal, counted
        // once.
        let (status, body) = call(
            &router,
            "OpenTunnel",
            &json!({
                "description": "remote\tsupport session",
                "destinationConfig": {"thingName": "thing-1", "services": ["SSH"]},
                "tags": [{"key": "env", "value": "test"}],
            }),
        )
        .await;
        assert_eq!(status, 400, "expected 400, answered {status} {body:?}");
        assert_eq!(
            body["message"].as_str().unwrap_or_default(),
            format!(
                "1 validation error detected: Value 'remote\tsupport session' at 'description' \
                 failed to satisfy constraint: Member must satisfy regular expression pattern: \
                 {PUBLISHED}"
            ),
            "answered {body:?}"
        );
    }
}
