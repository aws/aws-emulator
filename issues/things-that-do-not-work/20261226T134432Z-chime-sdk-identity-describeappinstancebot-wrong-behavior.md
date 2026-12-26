Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: c3dbbf76826cedbb661c53272d5aba3db507cd37

# The unresolved-ARN module's caller census names DescribeAppInstanceBot as the one reader of `unresolved_arn_decision`, which no handler in the crate calls

_Filed: 2026-12-26T13:44:32Z_
_Operation: DescribeAppInstanceBot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `c3dbbf76826cedbb661c53272d5aba3db507cd37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/unresolved_arn.rs` is the crate's single statement of the unresolved-ARN rule, and its module header doubles as the census of which handler reads which entry point. It states twice that `unresolved_arn_decision` is the entry point a handler with its own 404 shape reads, and names `DescribeAppInstanceBot` as "the one caller" of it. Neither is true of the code: `describe_app_instance_bot.rs` calls `crate::state::unresolved_bot_decision`, and a grep for `unresolved_arn_decision` over the whole crate matches only this module's own two doc lines, its own definition, the one internal call from `unresolved_arn_refusal`, and the `pub use` re-export in `state.rs` — no handler, and no file outside `src/state/unresolved_arn.rs`, calls it. So the function the header advertises as the handler-facing entry point is a publicly re-exported function with zero callers, while the entry point the bot handlers actually read (`unresolved_bot_decision`) is described only as the bot-space override. A reader auditing "which operations read the shared decision rather than the two-shape refusal" is sent to the wrong function, and the next handler that needs a more specific absence shape is pointed at a dead export.

## Evidence

The claim — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:44-46:
```
//! operations that REPORT an absence read the two-shape [`UnresolvedRefusal`], whose absence
//! arm is the modelled `BadRequestException` every one of them declares, and a handler whose
//! model declares a more specific absence shape may read the decision itself
//! ([`unresolved_arn_decision`]) and report that class through its own shape.
```
and src/state/unresolved_arn.rs:52-57:
```
//! refusal and has no absence arm to decide. `DescribeAppInstanceBot` is the one caller of
//! [`unresolved_arn_decision`] that reads the decision rather than [`UnresolvedRefusal`]: its
//! own model is the only one in this service declaring a 404 shape, so the absences it is left
//! to report — the ARNs [`unresolved_bot_decision`] does not answer, which name no bot — go
//! through that shape, while the class, the code and the sentence are this one rule's like
//! every other caller's.
```

The code it describes — src/ops/describe_app_instance_bot.rs:199-205 (the only place that handler resolves an unresolvable ARN):
```
        let Some(record) = state.bot(&input.app_instance_bot_arn) else {
            return Err(unresolved_bot_refusal(crate::state::unresolved_bot_decision(
                &state,
                &input.app_instance_bot_arn,
            ))
            .into());
        };
```

Every match for `unresolved_arn_decision` in the crate (grep over services/service-com-amazonaws-chimesdkidentity-chimeidentityservice):
* src/state/unresolved_arn.rs:46 — the doc claim above
* src/state/unresolved_arn.rs:53 — the doc claim above
* src/state/unresolved_arn.rs:256 — `unresolved_arn_decision(store, addressed, arn).into()` (inside `unresolved_arn_refusal`)
* src/state/unresolved_arn.rs:270 — `pub fn unresolved_arn_decision(`
* src/state/unresolved_arn.rs:310 — `unresolved_arn_decision(store, AddressedResource::AppInstanceBot, bot_arn)` (inside `unresolved_bot_decision`)
* src/state.rs:98 — `unresolved_arn_decision, unresolved_arn_refusal, unresolved_bot_decision, unresolved_refusal,` (the `pub use` re-export)

No `src/ops/*.rs` file matches, so the named "one caller" calls a different function and the advertised entry point has no handler caller at all.

Test coverage of the behaviour (which is correct and must not change): tests/all/app_instance_bot_description.rs:2197 `the_bot_operations_report_one_absence_through_the_shape_each_model_declares` and tests/all/token_reuse_and_deleted_refusals.rs:1896 `every_absence_is_reported_through_the_shape_each_model_declares`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:44-57 — the header names `unresolved_arn_decision` as the entry point a handler with its own 404 shape reads, and `DescribeAppInstanceBot` as "the one caller" of it
2. grep -n 'unresolved_arn_decision' -r services/service-com-amazonaws-chimesdkidentity-chimeidentityservice — the only matches are inside src/state/unresolved_arn.rs itself plus the `pub use` line in src/state.rs:98
3. grep -n 'unresolved' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/describe_app_instance_bot.rs — the handler calls `crate::state::unresolved_bot_decision`, never `unresolved_arn_decision`
4. Expected (by the header's own census): the named handler calls the named function, or the header names the function the bot handlers actually read. Actual: the advertised, publicly re-exported entry point has no caller outside its own module.
