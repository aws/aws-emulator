Issue-Source: trace-sweep-divergence
Issue-Trace: marketplace-agreement-validation-error-paths
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: marketplace-agreement-validation-error-paths
Issue-Shape-Id: com.amazonaws.marketplaceagreement#AWSMPCommerceService_v20200301
Issue-Key: marketplace-agreement|ListAgreementCancellationRequests|4xx->4xx|$.fields[name="partyType"].message
Issue-Finder-Service: com.amazonaws.marketplaceagreement#AWSMPCommerceService_v20200301
Issue-Trace-Services: com.amazonaws.marketplaceagreement#AWSMPCommerceService_v20200301
Issue-Commit: b13f54fc8ba5d7693b264685644914a00e0e89b1

# marketplace-agreement ValidationExceptionField message for an unacceptable member value carries a trailing period AWS does not send

> _Note: this issue was identified against the code base at commit `b13f54fc8ba5d7693b264685644914a00e0e89b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAgreementCancellationRequests

## Description
One cause.

Cause 1 of 1: the `ValidationExceptionField$message` this service states for the unacceptable-value refusal class ends in a period, so every refusal of a member whose value the service does not accept diverges from AWS in the text of its `fields[].message`. Reproduced here on `ListAgreementCancellationRequests` with a `partyType` that names neither party, but the text is one fixed string shared by the whole crate, so every operation and every member that reaches the same class diverges the same way.

AWS: `ListAgreementCancellationRequests` models `partyType` required, `@length(1,32)`, `^[A-Za-z]+$`, and declares `ValidationException` (HTTP 400) whose `fields` is a list of `ValidationExceptionField{name,message}` — both members required, target `BoundedString` `@length(1,4096)` `^(.)+$` (Smithy: ListAgreementCancellationRequests.partyType; shape ValidationException; shape ValidationExceptionField; ValidationExceptionReason value INVALID_PARTY_TYPE). The model fixes the shape but not the sentence, so the wording is recorded behavior only: the recording shows AWS answering HTTP 400 `ValidationException` with `reason` naming the member's invalid-value reason and one `fields` entry `{"name": "partyType", "message": "Member is invalid"}`. The whole sentence is FIXED text — "Member is invalid", with NO trailing period and no variable part; the only request-derived value in the entry is `name`, the dotted path of the member the request got wrong (here `partyType`), and the only state-derived value in the envelope is `requestId`.

Emulator: the same step answers HTTP 400 `ValidationException` (status matches) but the field entry reads `{"name": "partyType", "message": "Member is invalid."}` — the identical sentence plus a trailing '.'. The crate defines the unacceptable-value class as `FIELD_INVALID = "Member is invalid."` and the unresolved-reference class as `FIELD_INVALID_REFERENCE = "Member is invalid"`, i.e. it already holds AWS's exact text but assigns it only to the resolve-failure class; `RefusalKind::Invalid` (which `RefusalKind::of_reason` returns for every non-`MISSING_` reason, and which the boundary walk's `violation_kind` returns for a length/pattern/enum miss) maps to the period-terminated string. So BOTH refusal paths into this class — the boundary validator's constraint violation and a handler's own `validation_exception("INVALID_<MEMBER>", path)` — serve the wrong sentence.

Why: a client that branches on, logs or asserts the per-field explanation AWS returns sees a sentence AWS never sends. Field messages are what SDK validation surfaces and what request-validation test suites and user-facing forms echo, so a consumer comparing `fields[].message` against AWS's text (or deduplicating the two classes by it) mis-classifies the refusal: the emulator's unacceptable-value text is no longer distinguishable from AWS's by exact match, while the emulator's unresolved-reference text collides with the text AWS uses for the unacceptable-value class.

Fix: the service's shared validation-error builder — the `RefusalKind::Invalid` arm of `RefusalKind::field_message`, i.e. the `FIELD_INVALID` constant in the crate's validation-failure module. The invalid-value class must state AWS's sentence without the trailing period, and the unresolved-reference class must keep the sentence AWS words for it; all downstream builders (`validation_exception`, `validation_exception_naming`, `validation_exception_in_kind`, `validation_exception_for`, `unresolved_reference`) read through that one map and need no other change.

Traces: fixture `marketplace-agreement-validation-error-paths` step `task#2` (ListAgreementCancellationRequests, expected 400 / actual 400, `$.fields[name="partyType"].message` value_mismatch). Code: services/service-com-amazonaws-marketplaceagreement-awsmpcommerceservice-v20200301/src/state/failures.rs line 72 (`FIELD_INVALID`), line 79 (`FIELD_INVALID_REFERENCE`), lines 122-129 (`RefusalKind::field_message`); handler call site services/service-com-amazonaws-marketplaceagreement-awsmpcommerceservice-v20200301/src/ops/list_agreement_cancellation_requests.rs lines 180-187.

## Evidence
Replay of fixture marketplace-agreement-validation-error-paths, step task#2 (ListAgreementCancellationRequests), verdict mismatch:
- expected status 400, actual status 400 (status and error shape agree)
- diverging key: $.fields[name="partyType"].message
- expected: "Member is invalid"
- actual:   "Member is invalid."

The divergence is the error message text, which is a requirement: AWS's sentence for this refusal class is fixed text with no trailing period, and the only variable part of the entry is `name`, the member path taken from the request (`partyType`). The emulator source confirms it is a constant, not a per-request value: state/failures.rs defines FIELD_INVALID = "Member is invalid." for RefusalKind::Invalid while the AWS text "Member is invalid" is bound to RefusalKind::UnresolvedReference (FIELD_INVALID_REFERENCE).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `marketplace-agreement-validation-error-paths`.
2. At step `task#2`, call marketplace-agreement `ListAgreementCancellationRequests` with a `partyType` that satisfies the modeled pattern/length but names neither party (e.g. a word other than Proposer/Acceptor); a value that misses the modeled `^[A-Za-z]+$`/length constraint reaches the same class through the boundary validator.
3. Observe HTTP 400 ValidationException. Inspect the `fields` entry whose `name` is `partyType`.
4. Its `message` is "Member is invalid."; AWS returns "Member is invalid" (no trailing period).
5. The same wrong sentence is served for every other member and operation of this service that is refused in the unacceptable-value class, since the text is a single shared constant.
