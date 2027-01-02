Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: c8e35f14a02b0708b91f4cb3666685e71a3d8fd6

# The policy-gate suite's helper states that the synthetic authorization refusal spells its message member `message`, which this crate's own serializer and its own pinned test both deny

_Filed: 2026-12-28T19:25:16Z_
_Operation: ListPolicies | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c8e35f14a02b0708b91f4cb3666685e71a3d8fd6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate answers the Firewall Manager administrator-gate refusal with a SYNTHETIC `AccessDeniedException` whose single member is deliberately spelled `Message` (capital M) — `src/scaffolded.rs` says so in prose and builds the schema that way, and `tests/all/error_message_members.rs` pins it with a passing assertion that the body of exactly this refusal (answered by `ListPolicies` with no administrator associated) "must carry exactly one message member, named `Message`".

`tests/all/policy_administrator_gate.rs` — the suite that asserts the gate in front of `ListPolicies` and `PutPolicy` — carries a helper whose doc states the OPPOSITE rule: that "the synthetic authorization refusal" spells the member `message`. The code under that comment reads `message` FIRST and only falls back to `Message`, i.e. it probes a key this crate's serializer never emits for that refusal, and it does so on the very body the sibling suite pins as `Message`-only (line 194, on the `AccessDeniedException` the gate answers).

The stated rule is false: nothing in this crate emits a lowercase `message` for the authorization refusal. `administrator_gated_operations.rs` states the correct rule in the same test target and in the opposite order, so the two sibling comments directly contradict each other about the wire form of one refusal of one service. Only the fallback keeps the suite green, so the false rule is invisible until someone trusts it.

The drift has a second face: this one-line "read the envelope's message member" is hand-copied seven times across the test target, although TWO of the copies document themselves as the single home for it (`error_message_members::message_member`, "`pub(crate)` so a sibling suite in this test target reads an error's message under the same member-name rule rather than keeping a second copy of it", and `administrator_gated_operations::error_message`, "`pub(crate)` so a sibling suite in this test target reads an error's message through this one helper rather than keeping its own copy"). Four of the hand-copied ones prefer the casing the serializer never writes.

## Evidence

The crate's serializer and its reason, `services/service-com-amazonaws-fms-awsfms-20180101/src/scaffolded.rs:202-223`:
```
/// The `Message` member of the synthetic `AccessDeniedException` error shape.
///
/// Spelled `Message`, not `message`: this shape is not a framework signal but
/// the stand-in for an error the LIVE service answers with, and every error
/// shape in this service's model declares its one member as `Message` ...
/// so a lowercase name would answer a body with no message member at all as far as a
/// client is concerned.
static ACCESS_DENIED_EXCEPTION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#AccessDeniedException$Message",
        "smithy.framework",
        "Message",
    ),
    ShapeType::String,
    "Message",
    0,
)
.with_xml_name("Message")
.with_json_name("Message");
```

The passing test that pins it, for the refusal `ListPolicies` answers, `tests/all/error_message_members.rs:802-847`:
```
async fn the_message_member_name_does_not_vary_with_the_kind_of_client_error() {
    let ungated = emulator();
    let (denied_status, denied) = call(&ungated, "ListPolicies", &json!({})).await;
...
        assert_eq!(
            named,
            vec!["Message".to_string()],
            "case {expected_code}: the body must carry exactly one message member, named \
             `Message`, got {body}"
        );
```
and its reader, `tests/all/error_message_members.rs:100-108`: "The message member of an awsJson1_1 error body, read under the EXACT name the service's error shapes declare. Deliberately NOT tolerant of other casings".

The sibling comment that states the rule correctly, `tests/all/administrator_gated_operations.rs:63-80`:
```
/// Every client error this service answers — the modelled shapes and the
/// synthetic authorization and request-shape refusals alike — spells it `Message`, the name this service's
/// error shapes declare; the lowercase fallback is only for the emulator's own
/// HTTP 501 scaffold signal, which is not an error the service has.
pub(crate) fn error_message(body: &Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
```

The contradicted copy, `tests/all/policy_administrator_gate.rs:51-60`:
```
/// The message member of an awsJson1_1 error envelope, under either casing: the
/// modelled error shapes of this service spell it `Message`, the synthetic
/// authorization refusal `message`.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
```
used on the gate's `AccessDeniedException` body at `tests/all/policy_administrator_gate.rs:188-201`:
```
            assert_eq!(
                error_code(&body),
                "AccessDeniedException",
...
            let message = error_message(&body);
```

The other hand-copied, lowercase-first readers of the same envelope: `tests/all/member_accounts.rs:48-51` ("The `message` member of an awsJson1_1 error envelope."), `tests/all/apps_lists_enumeration.rs:457-461`, `tests/all/protocols_lists_enumeration.rs:443-447`, `tests/all/admin_account_scopes.rs:1202-1203`, `tests/all/policy_document_validation.rs:383-384` and `:557-558`.

Test coverage of the behaviour itself: `error_message_members::the_message_member_name_does_not_vary_with_the_kind_of_client_error` (the `Message`-only assertion above) and the gate suites `policy_administrator_gate` / `administrator_gated_operations`, which pass either way because of their fallback.

## Steps to Reproduce

1. Read `src/scaffolded.rs:202-223`: the synthetic `AccessDeniedException` member is named `Message`, with `with_json_name("Message")`, and the doc says a lowercase name would leave a client with no message member at all.
2. Read `tests/all/error_message_members.rs:802-847`: with no administrator associated, `ListPolicies` answers `AccessDeniedException` and the test asserts the body carries exactly one message member, named `Message`.
3. Read `tests/all/administrator_gated_operations.rs:63-80`: the shared helper documents that every client error of this service — the synthetic authorization refusal included — spells it `Message`, the lowercase fallback existing only for the 501 scaffold signal.
4. Read `tests/all/policy_administrator_gate.rs:51-60`: the suite's own copy of that helper documents the opposite ('the synthetic authorization refusal `message`') and reads the lowercase key first.
5. Observe at `tests/all/policy_administrator_gate.rs:194` that this helper is applied to the `AccessDeniedException` body the gate answers for `ListPolicies` / `PutPolicy` — the exact body the sibling suite pins as `Message`-only — so the first lookup always misses and only the fallback supplies the text.
