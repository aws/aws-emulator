Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: b639d2334a77ad6cb36cc586da541c6b0b07d0e3

# The absent-resource texts declare three path categories (TAGGING / REPORTING / MUTATING) that do not partition their own call sites

_Filed: 2026-12-27T03:02:26Z_
_Operation: ListTagsForResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `b639d2334a77ad6cb36cc586da541c6b0b07d0e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps three distinct "no such rule" sentences in `crate::state`, and each one declares WHICH category of operation states it. All three declarations are contradicted by the actual call sites, and they contradict each other:

1. `no_resource_with_arn` is declared as the text "the TAGGING paths" state. Its three callers are `TagResource`, `UntagResource` and `ListTagsForResource` — and `ListTagsForResource` is not a tagging path: its own module header declares it "A REPORTING operation: it reads the store and writes nothing" (and its `not_found` doc, forty lines later in the same file, says the opposite: "The TAGGING paths state it over the whole submitted ARN").

2. `no_rule_with_id` is declared as "How the REPORTING paths state that no rule matches the ARN a request named" (plural), but it has exactly ONE caller, `DescribeNotificationRule`. The crate's other reporting path that answers 404 — `ListTagsForResource` — states a different sentence entirely, so a client gets two different absent-rule messages from the two read paths of the same service.

3. `no_rule_with_identifier` is declared as "How the MUTATING paths state the same absence", and then enumerates the callers: "`UpdateNotificationRule` names it by the id its ARN carries …, `Subscribe` by the whole ARN it was given". It has THREE callers — `Unsubscribe` is the third, and it is omitted from the census. Meanwhile `TagResource` and `UntagResource` are mutating paths that do NOT use this text at all, so the "MUTATING paths" label is wrong in both directions.

No response changes are implied by itself — the texts are each individually pinned — but the category labels are what a reader checks a handler against when adding or moving a path, and here the three labels neither match their call sites nor divide the operations between them. The crate's own integration suite restates the same incomplete two-way split, so nothing in the tree records that a third form exists.

## Evidence

The three declarations, all in `src/state.rs`.

`src/state.rs:664-671`:
```
/// How the TAGGING paths state that no resource matches the ARN a request named: the
/// whole submitted ARN, which is how those operations address the resource.
pub fn no_resource_with_arn(arn: &str) -> String {
    format!(
        "The following resource ARN was not found: {arn}. Make sure that the resource ARN \
         is correct and then try again."
    )
}
```

`src/state.rs:801-813`:
```
/// How the REPORTING paths state that no rule matches the ARN a request named: the rule
/// ID that ARN carries, and the sentence telling the caller to check it.
...
pub fn no_rule_with_id(arn: &str) -> String {
```

`src/state.rs:815-824`:
```
/// How the MUTATING paths state the same absence: `A notification rule with the Id
/// <identifier> was not found.`
///
/// `identifier` is what the calling operation names the rule by, which is the one thing
/// that differs between them — `UpdateNotificationRule` names it by the id its ARN
/// carries ([`rule_id_of_arn`]), `Subscribe` by the whole ARN it was given — so the slot
/// is the caller's, not this function's.
pub fn no_rule_with_identifier(identifier: &str) -> String {
```

The call sites that contradict them (grep over `src/`):
- `src/ops/tag_resource.rs:134` — `message: Some(crate::state::no_resource_with_arn(arn)),`
- `src/ops/untag_resource.rs:137` — `message: Some(crate::state::no_resource_with_arn(arn)),`
- `src/ops/list_tags_for_resource.rs:93` — `message: Some(crate::state::no_resource_with_arn(arn)),`
- `src/ops/describe_notification_rule.rs:201` — `message: Some(st::no_rule_with_id(&input.arn)),`
- `src/ops/subscribe.rs:248` — `message: Some(st::no_rule_with_identifier(&arn)),`
- `src/ops/update_notification_rule.rs:242` — `message: Some(st::no_rule_with_identifier(st::rule_id_of_arn(&input.arn))),`
- `src/ops/unsubscribe.rs:187` — `return Err(invalid(st::no_rule_with_identifier(st::rule_id_of_arn(` ← the third caller the census at state.rs:819-821 omits.

The operation that is on both sides at once — `src/ops/list_tags_for_resource.rs:5-7`:
```
//! Reports the tags the notification rule [`crate::state`] holds for the ARN — the same
//! map `TagResource` left there and `DescribeNotificationRule` reports. A REPORTING
//! operation: it reads the store and writes nothing.
```
against `src/ops/list_tags_for_resource.rs:88-96` in the same file:
```
/// HTTP 404 `ResourceNotFoundException`: no resource of this account and region matches
/// the ARN the request named. The TAGGING paths state it over the whole submitted ARN,
/// which is how they address the resource.
fn not_found(arn: &str) -> ListTagsForResourceError {
    ListTagsForResourceErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
        message: Some(crate::state::no_resource_with_arn(arn)),
    })
    .into()
}
```

The suite restates the same incomplete split — `tests/all/error_message_rules.rs:22-26`:
```
//! * an absent notification rule is reported from the SUBMITTED ARN, in the form the
//!   calling operation states — the reporting path by the rule ID the ARN carries plus
//!   the sentence telling the caller to check it, the mutating paths as
//!   `A notification rule with the Id <identifier> was not found.` — so the message is
//!   per-operation rather than one string for every call.
```
and its table (`tests/all/error_message_rules.rs:577-621`) covers exactly `DescribeNotificationRule`, `UpdateNotificationRule`, `Subscribe`, `Unsubscribe` — none of the three operations that state the third form.

Test coverage for the third form, so it is pinned and a corrected census changes no response: `tests/all/tag_resource.rs:297` and `tests/all/list_tags_for_resource.rs:108` both assert `"The following resource ARN was not found: {arn}. Make sure that the resource ARN is correct and then try again."`.

## Steps to Reproduce

1. Read `src/state.rs:664`, `src/state.rs:801` and `src/state.rs:815`: the three absent-rule texts declare themselves as the ones "the TAGGING paths", "the REPORTING paths" and "the MUTATING paths" state.
2. Grep the crate for the three functions: `no_resource_with_arn` is called from `src/ops/tag_resource.rs:134`, `src/ops/untag_resource.rs:137` and `src/ops/list_tags_for_resource.rs:93`; `no_rule_with_id` only from `src/ops/describe_notification_rule.rs:201`; `no_rule_with_identifier` from `src/ops/subscribe.rs:248`, `src/ops/update_notification_rule.rs:242` and `src/ops/unsubscribe.rs:187`.
3. Compare the categories with the call sites: `ListTagsForResource` states the "TAGGING" text although `src/ops/list_tags_for_resource.rs:5-7` declares it "A REPORTING operation: it reads the store and writes nothing"; `no_rule_with_id`'s plural "REPORTING paths" has one caller; and `TagResource`/`UntagResource` are mutating paths that never state the "MUTATING paths" text.
4. Read `src/state.rs:819-821`: the enumeration of `no_rule_with_identifier`'s callers names `UpdateNotificationRule` and `Subscribe` only, while `src/ops/unsubscribe.rs:187` is a third caller passing `st::rule_id_of_arn(&arn)`.
5. Observe the wire effect: POST /describeNotificationRule and POST /listTagsForResource with the same absent-but-well-formed rule ARN answer two different 404 messages, although both are read paths of the same service — `A notification rule with the following ID cannot be found: <id>. …` versus `The following resource ARN was not found: <arn>. …`.
