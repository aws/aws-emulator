Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.iotjobsdataplane#IotLaserThingJobManagerExternalService
Issue-Commit: f24a2f6607509a8f5fe3e04110ec519253e6ec53

# UpdateJobExecution re-words the JobExecutionStatus enum refusal in a sentence of its own instead of this crate's one envelope rule

_Filed: 2026-12-11T23:36:55Z_
_Operation: UpdateJobExecution | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f24a2f6607509a8f5fe3e04110ec519253e6ec53`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states exactly one rule for how a MODEL-declared constraint is refused, whoever applies it: the refusal is worded in the request-validation layer's counted envelope, and an enumerated type's admissible values are listed in the hashed order that layer walks its table in — never in the order the model declares them. `crate::state::check_describe_job_id` follows that rule for a handler-applied constraint by building its refusal through the crate's own helper `crate::state::pattern_refusal`, which wraps `aws_smithy_schema_server::constraints::envelope`.

`UpdateJobExecution::refuse_from_request` applies a second check of a model-declared constraint — membership of `JobExecutionStatus` — and does NOT use that helper or that rule: it hand-writes `"status must be one of {…}, got {…}"` and joins `JOB_EXECUTION_STATUS_VALUES` in the order the model declares them, which is the one ordering `src/service/enum_value_sets.rs` says this plane does not state. So the same rule ("how does this plane state a refused JobExecutionStatus value") exists in two places in this crate's own code, in two incompatible forms, and the two can drift: a change to the crate's stated wording (the envelope, the hashed value order) leaves this copy behind, and a change to the enum catalog changes this copy's sentence in an order no other refusal of this plane uses.

No response and no test moves if this copy is made to go through the crate's envelope helper (or dropped, which the handler's own comment says is safe): the branch is unreachable over the wire, because the boundary validator refuses every out-of-enum `status` before any handler runs — exactly what the handler comment states and what `tests/all/validation_refusal_wire_form.rs` pins. This is therefore a duplicated-rule finding with no behavioural impact, not a wrong answer on the wire.

## Evidence

The copy that breaks the rule — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/ops/update_job_execution.rs:215-229: "// `status` is a modeled enum, so the boundary validator has already / // refused anything outside it; checking it here as well keeps the / // store's invariant local … / if !JOB_EXECUTION_STATUS_VALUES.contains(&input.status.as_str()) { … message: Some(format!( / \"status must be one of {}, got {}\", / JOB_EXECUTION_STATUS_VALUES.join(\", \"), / input.status / )),"

The rule and the helper it skips — src/state.rs:165-172: "Check a read's `jobId` against what its member admits … and answer `Err` with the message a request-validation refusal carries: the framework's own counted envelope and clause over this member and the value the request sent … It states the constraint the MODEL declares, so it is worded by the layer that reports every other declared constraint rather than in a sentence of this plane's own", implemented at src/state.rs:188-196: "fn pattern_refusal(member: &str, pattern: &str, value: &str) -> String { ::aws_smithy_schema_server::constraints::envelope(&[Violation { … }]).unwrap_or_default() }".

The ordering rule the hand-written sentence contradicts — src/service/enum_value_sets.rs:6-10: "RULE: a boundary refusal of a value outside an enumerated type states that type's value set in the order the front door's own TABLE of the admissible values is walked … and not in the order the model declares the type's members in." and src/service/stated_refusal.rs:16-18: "Nothing else moves: the counted envelope, the member paths, the value each clause echoes and every other requirement stay the framework's, so this plane cannot word a constraint differently from the services that state the same sentence".

Test coverage proving no response or test changes (the branch is unreachable over the wire) — tests/all/validation_refusal_wire_form.rs:96-118: "RULE: a `status` outside `JobExecutionStatus` is refused 400 by the validation layer, in its counted envelope, quoting the value the request carried and listing the type's admissible values in the order that layer lists them … async fn a_status_outside_the_enum_is_refused_with_the_listed_value_set()" with rows "BOGUS_STATUS", "in_progress", "SUCCEDED", "_", "Q", ""; and tests/all/validation_refusal_wire_form.rs:62-71, which pins the stated set as "REMOVED, SUCCEEDED, TIMED_OUT, IN_PROGRESS, QUEUED, CANCELED, FAILED, REJECTED" — a different order from `JOB_EXECUTION_STATUS_VALUES.join(", ")` (src/ops/types/shared_types.rs:62: "CANCELED", "FAILED", "IN_PROGRESS", "QUEUED", "REJECTED", "REMOVED", "SUCCEEDED", "TIMED_OUT") that the handler copy would state.

## Steps to Reproduce

1. Read src/ops/update_job_execution.rs:215-229: the handler refuses a `status` outside `JobExecutionStatus` with its own sentence, listing `JOB_EXECUTION_STATUS_VALUES` in declared order and no counted envelope.
2. Read src/state.rs:165-196: the other handler-applied model constraint of this crate (DescribeJobExecution's `jobId` pattern) is refused through `pattern_refusal`, i.e. `aws_smithy_schema_server::constraints::envelope`, precisely so a handler-applied constraint reads like one the layer reported.
3. Read src/service/enum_value_sets.rs:6-10 and src/service/stated_refusal.rs:16-18: this plane states an enum value set in hashed order inside the framework's envelope, which is the opposite of the handler copy's declared-order sentence.
4. Run tests/all/validation_refusal_wire_form.rs::a_status_outside_the_enum_is_refused_with_the_listed_value_set: every out-of-enum status is answered by the boundary layer, so the handler copy never reaches a client — removing it or routing it through `pattern_refusal` leaves every response and every existing test unchanged.
