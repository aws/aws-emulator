Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pricingplanmanager#AWSPricingPlanManager
Issue-Commit: 155bb5e2474318ac88532570bd21811c2c93fe83

# A pending DOWNGRADE's application instant is not floored at its confirmation instant, so a downgrade scheduled near a month boundary takes effect unconfirmed and never publishes an effectiveDate

_Filed: 2026-12-11T11:10:09Z_
_Operation: UpdateSubscription | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `155bb5e2474318ac88532570bd21811c2c93fe83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateSubscription`'s downgrade path attaches a `ScheduledChangeRecord` built by `ScheduledChangeRecord::pending_downgrade`, which sets the instant the store APPLIES the change at (`due_at`) to `end_of_billing_period(now)` while setting the instant the change is CONFIRMED at (`confirm_at`) to `now + CONFIRMATION_SPAN_MILLIS`. Those two instants are computed independently, so nothing keeps `due_at` at or after `confirm_at`.

The crate states the opposite rule for the sibling change type: `cancellation_due` says in so many words that "A change takes effect only once it has been confirmed", and it ENFORCES that by running its span from `confirmation_due(now)` rather than from the scheduling call. `pending_downgrade` states no such floor and applies none.

`apply_due_changes` confirms a change only when `confirm_at <= now`, and applies it when `due_at <= now`, in that order but independently. So whenever `end_of_billing_period(now) - now < CONFIRMATION_SPAN_MILLIS` — i.e. when the `UpdateSubscription` downgrade call lands in the last 3 seconds of a calendar month — the record is rewritten to the lower tier and `scheduled_change` is dropped while `confirmed` is still `false`. The consequence is that the downgrade takes effect without ever having been confirmed, and `ScheduledChange$effectiveDate` is never published at all: the member is gated on `confirmed` (`ScheduledChangeRecord::effective_date`), so no caller can ever read the date the model says the change takes effect at. That contradicts both the crate's own "takes effect only once it has been confirmed" rule and the guarantee attached to `CONFIRMATION_SPAN_MILLIS` that the span "is never zero".

The same hole is reachable a second way: `end_of_billing_period` saturates to `LAST_REPRESENTABLE_DATE_TIME` and its own comment claims "The result is never earlier than `now`, so it can never read as already due" — but `apply_due_changes` treats equality as due (`if due_at > now { continue; }`), and the crate's own test for that claim only asserts `boundary.secs() >= start.secs()`. At the saturating instant `due_at == now`, so a downgrade scheduled there is applied by the very next call, again unconfirmed and undated.

The fix is local to `pending_downgrade`: floor `due_at` at `confirm_at` the way `cancellation_due` already does, so the ordering the crate states holds by construction instead of only for calls that happen to land more than 3 seconds before a month boundary.

## Evidence

The rule the crate states for a scheduled change, and the floor it applies for a CANCELLATION — `services/service-com-amazonaws-pricingplanmanager-awspricingplanmanager/src/state.rs:361-368`:
```
/// The instant a cancellation scheduled at `now` is applied at.
///
/// A change takes effect only once it has been confirmed, so the span this store owes the
/// end of the subscription ([`CANCELLATION_SPAN_MILLIS`]) runs from the confirmation the
/// change waits for ([`confirmation_due`]) rather than from the call that scheduled it.
pub fn cancellation_due(now: DateTime) -> DateTime {
    instant_after_millis(confirmation_due(now), CANCELLATION_SPAN_MILLIS)
}
```

The DOWNGRADE, built with no such floor — `src/state.rs:307-322`:
```
    pub fn pending_downgrade(
        now: DateTime,
        plan_tier: String,
        usage_level: Option<String>,
    ) -> Self {
        let takes_effect_at = end_of_billing_period(now);
        Self {
            change_type: ChangeType::Downgrade,
            takes_effect_at,
            confirm_at: confirmation_due(now),
            confirmed: false,
            due_at: takes_effect_at,
            plan_tier: Some(plan_tier),
            usage_level,
        }
    }
```
with `confirmation_due(now) = instant_after_millis(now, CONFIRMATION_SPAN_MILLIS)` and `pub const CONFIRMATION_SPAN_MILLIS: i64 = 3_000;` (`src/state.rs:333-339`), so `confirm_at = now + 3s` while `due_at` is the first instant of the next calendar month.

The two gates, independent, in `apply_due_changes` — `src/state.rs:789-798`:
```
            if !change.confirmed && instant_key(change.confirm_at) <= instant_key(now) {
                change.confirmed = true;
            }
            // The instant the change is APPLIED at is the stored one: …
            if instant_key(change.due_at) > instant_key(now) {
                continue;
            }
```
and the arm that then rewrites the record and drops the change — `src/state.rs:804-811`:
```
                ChangeType::Downgrade => {
                    if let Some(tier) = change.plan_tier {
                        record.plan_tier = tier;
                    }
                    record.usage_level = change.usage_level;
                    record.scheduled_change = None;
                    record.touch(now);
                }
```

The date that is therefore never published — `src/state.rs:268-270`:
```
    pub fn effective_date(&self) -> Option<DateTime> {
        self.confirmed.then_some(self.takes_effect_at)
    }
```
and the guarantee the span is supposed to give — `src/state.rs:330-333`: "AWS publishes no duration for it, so this span is the emulator's own choice, like every other transition it owes. It is never zero, so a caller that reads straight after scheduling a change still sees the undated form the scheduling call answered with."

The handler that attaches it — `src/ops/update_subscription.rs:295-306`:
```
        if is_downgrade {
            // … so that date is both the instant this store applies the
            // change at and the one the change will report, once the change is confirmed:
            // this call attaches it undated.
            record.scheduled_change = Some(crate::state::ScheduledChangeRecord::pending_downgrade(
                now,
                plan_tier,
                usage_level,
            ));
```

The second reachable path, and the comment it contradicts — `src/state.rs:876`: "The result is never earlier than `now`, so it can never read as already due." Equality IS due at `src/state.rs:796` (`if instant_key(change.due_at) > instant_key(now) { continue; }`), and the crate's own test only pins `>=` — `src/state.rs:1089-1090`:
```
            assert!(
                boundary.secs() >= start.secs(),
```

Test coverage of the intended order (confirm, then apply), which is what the ordering hole defeats — `tests/all/scheduled_change_confirmation.rs:199-236` (`a_pending_change_carries_no_date_until_it_is_confirmed`) and `tests/all/scheduled_change_confirmation.rs:286-315`, which assert the DOWNGRADE rows report `effectiveDate` only after the confirmation and that the tier has not moved yet. No row places `due_at` before `confirm_at`, so none of them reaches this path.

## Steps to Reproduce

1. CreateSubscription for planFamily=CloudFront, planTier=PREMIUM, approvalMode=IMMEDIATE over a CloudFront distribution and a WAF web ACL; note the ETag.
2. At an instant within the last 3 seconds of a calendar month (CONFIRMATION_SPAN_MILLIS), call UpdateSubscription with planTier=FREE and that If-Match. The answer attaches scheduledChange {changeType: DOWNGRADE} with no effectiveDate, as expected: pending_downgrade sets confirm_at = now + 3s and due_at = end_of_billing_period(now), which is now less than 3 seconds away.
3. Call GetSubscription a second or two later, after the month boundary but before confirm_at. apply_due_changes finds confirm_at > now, so confirmed stays false; it then finds due_at <= now and runs the Downgrade arm: planTier becomes FREE and scheduledChange is dropped.
4. Observe that the subscription has moved to the lower tier while the change was never confirmed, and that no response at any point carried scheduledChange.effectiveDate, although ScheduledChange$effectiveDate is documented as "populated after the change is confirmed by the billing system" and src/state.rs:363 states "A change takes effect only once it has been confirmed".
5. Equivalent injected reproduction, using the existing test seam place_change_instants (tests/all/scheduled_change_confirmation.rs:64-81): schedule a downgrade, then write change.due_at to one second in the past while leaving change.confirm_at in the future, and call GetSubscription once. The tier moves and scheduledChange disappears with confirmed still false. Contrast a CANCELLATION, whose due_at is derived from confirmation_due so the same state cannot be constructed by the handler at all.
