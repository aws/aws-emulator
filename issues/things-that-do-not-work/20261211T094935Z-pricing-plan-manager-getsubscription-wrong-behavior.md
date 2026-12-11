Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: f0075947f923c7190acbc035bec27fdc79b38862

# A clock-owed sync completion or downgrade bumps the published ETag/updatedAt, which the same function says a clock-owed change must not do

_Filed: 2026-12-11T09:49:35Z_
_Operation: GetSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f0075947f923c7190acbc035bec27fdc79b38862`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`apply_due_changes` materialises three different clock-owed transitions on a stored subscription, and accounts for the record's revision (the value `etag()` publishes) in two contradictory ways:

* confirming a pending change deliberately does NOT move `updatedAt` or the revision, and the comment above it states the reason: no caller wrote the record;
* completing a resource-change sync (`status` -> `ACTIVE`) and applying a due downgrade both call `record.touch(now)`, which moves `updatedAt` AND increments the revision the `ETag` is.

The stated reason ("no caller wrote the record") holds equally for all three: every one of them is materialised by the clock inside whatever call happens to arrive next, including a pure read — `GetSubscription` and `ListSubscriptions` both call `apply_due_changes` before answering.

The observable consequence is that a plain read can invalidate a caller's `If-Match`. A caller that holds the tag `DisassociateResourcesFromSubscription`/`AssociateResourcesToSubscription` published is refused `400 ValidationException` ("Invalid or outdated ETag ...") on its next mutator once `SYNC_SPAN_MILLIS` has elapsed, although no caller ever wrote the record — while the identically clock-owed confirmation of a scheduled change leaves the tag standing, as this crate's own test asserts. This is NOT a complaint that a read materialises a change the clock already made due; it is that two materialisations in the same loop disagree about whether that counts as a revision of the record, so the crate's own eTag rule ("two reads of an unchanged subscription return the same token, and every mutation returns the next one" / "unchanged by any read") holds for one of them and is broken by the other two.

## Evidence

The rule, stated inside the very function that breaks it — `src/state.rs:786-788`:
```
// … Dating the change is not a revision of the subscription: no
// caller wrote the record, so neither its `updatedAt` nor the concurrency token
// it publishes moves.
if !change.confirmed && instant_key(change.confirm_at) <= instant_key(now) {
    change.confirmed = true;
}
```

The two branches of the same loop that do the opposite — `src/state.rs:770-778`:
```
if record.status == Status::SyncInProgress
    && record.sync_completes_at.is_some_and(|due| instant_key(due) <= instant_key(now))
{
    record.status = Status::Active;
    record.sync_completes_at = None;
    record.touch(now);
}
```
and `src/state.rs:804-811`:
```
ChangeType::Downgrade => {
    if let Some(tier) = change.plan_tier { record.plan_tier = tier; }
    record.usage_level = change.usage_level;
    record.scheduled_change = None;
    record.touch(now);
}
```
where `touch` is `src/state.rs:483-486`:
```
pub fn touch(&mut self, now: DateTime) {
    self.updated_at = now;
    self.revision = self.revision.saturating_add(1);
}
```
and the revision IS the published token — `src/state.rs:436-444`: "The token is a monotonic per-subscription revision … two reads of an unchanged subscription return the same token, and every mutation returns the next one." / `pub fn etag(&self) -> String { self.revision.to_string() }`.

The reads that run it: `src/ops/get_subscription.rs:170-172` — "// Bring the store up to the clock before reporting …" / `store.apply_due_changes(crate::state::now());` — and `src/ops/list_subscriptions.rs:181-183`.

The crate's own tests pin the rule the touching branches break:
* `tests/all/subscription_wire_form.rs:544-547`: "The entity tag is the record's revision in decimal: … the next integer after each mutation, **unchanged by any read**, and identical on the `ETag` response header and the `eTag` body member of the list summary."
* `tests/all/subscription_wire_form.rs:657`: "// A read reports the current token and does not move it."
* `tests/all/scheduled_change_confirmation.rs:306-310`: `assert_eq!(confirmed.require_etag(label), token, "case {label}: the confirmation is not a write by a caller, so the ETag stands");`
* `tests/all/subscription_lifecycle.rs:1138-1152` `listing_does_not_change_the_store`: "`ListSubscriptions` is a read: it never changes what a later caller sees."

No test covers the ETag across a clock-owed sync completion: `tests/all/subscription_lifecycle.rs:2929` (`a_resource_change_completes_on_the_clock_without_a_caller`) asserts only `status` and `resourceArns` after moving `sync_completes_at` into the past, and the rows of `the_entity_tag_is_the_decimal_revision_and_advances_once_per_mutation` (`tests/all/subscription_wire_form.rs:570-628`) contain no resource change, so none of them has anything due while a read runs.

## Steps to Reproduce

1. CreateSubscription for planFamily=CloudFront, planTier=PRO, approvalMode=IMMEDIATE over a distribution, a WAF web ACL and a Route 53 hosted zone; note the ETag the create publishes ("2").
2. DisassociateResourcesFromSubscription for the hosted zone with If-Match "2" -> 200, status SYNC_IN_PROGRESS, ETag "3" (begin_sync stores sync_completes_at = now + SYNC_SPAN_MILLIS, src/state.rs:493-497).
3. GetSubscription at once -> ETag "3", status SYNC_IN_PROGRESS (nothing is due yet).
4. Wait out SYNC_SPAN_MILLIS (or write sync_completes_at into the past, as tests/all/subscription_lifecycle.rs:2987-2995 does) and call GetSubscription again, with no mutator in between -> status ACTIVE, ETag "4", updatedAt moved: a read moved the published token.
5. Send any mutator (e.g. UpdateSubscription) with If-Match "3", the tag the last write published -> 400 ValidationException "Invalid or outdated ETag '3': retrieve current ETag and retry.", although no caller ever wrote the record.
6. Contrast the other clock-owed transition: UpdateSubscription to a lower tier to attach a pending downgrade, let CONFIRMATION_SPAN_MILLIS pass, then GetSubscription -> scheduledChange.effectiveDate appears and the ETag is unchanged (pinned by tests/all/scheduled_change_confirmation.rs:306-310).
