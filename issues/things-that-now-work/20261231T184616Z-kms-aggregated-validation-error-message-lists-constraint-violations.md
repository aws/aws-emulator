Issue-Source: trace-sweep-divergence
Issue-Trace: kms-update-custom-key-store-name-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-update-custom-key-store-name-length-bound update-custom-key-store-cluster-id-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|UpdateCustomKeyStore|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService
Issue-Commit: 0a45cf4c602e8a9103b41bde6b3957553c02f154

# KMS aggregated validation-error message lists constraint violations in the wrong order

> _Note: this issue was identified against the code base at commit `0a45cf4c602e8a9103b41bde6b3957553c02f154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCustomKeyStore

## Description
ONE net-new root cause: when a single input member violates MORE THAN ONE constraint, the emulator aggregates the violations into the "N validation errors detected: ..." message in a different ORDER than AWS, so the error message text diverges even though the status and error class are right.

Cause 1 of 1: UpdateCustomKeyStore reports a member's pattern violation AFTER its length violation; AWS reports pattern FIRST.
AWS: Smithy (services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): UpdateCustomKeyStore.NewCustomKeyStoreName targets CustomKeyStoreNameType @length(1..256); UpdateCustomKeyStore.CloudHsmClusterId targets CloudHsmClusterIdType @length(19..24) @pattern(^cluster-[2-7a-zA-Z]{11,16}$). The service's protocol-level constraint validation rejects such a request with HTTP 400 and the ValidationException-style aggregate message. Its template is fixed text plus values taken from the request: "<count> validation errors detected: " followed by one clause per violation, each of the form "Value '<the value sent for that member>' at '<the member's wire name>' failed to satisfy constraint: Member must satisfy regular expression pattern: <the pattern>" or "... Member must have length greater than or equal to <the minimum>", joined by "; ". Only <count>, the echoed value, the member name, the pattern and the bound are variable; everything else is fixed. Recorded behavior only (the model states the constraints, not their reporting order): for a member that violates both, AWS emits the PATTERN clause before the LENGTH clause.
Emulator: returns the correct status 400 and the correct clause texts, but in the opposite order — "2 validation errors detected: Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must satisfy regular expression pattern: [ -~]+" where AWS puts the pattern clause first. The same ordering defect appears for CloudHsmClusterId bounds, so it is the shared aggregation step and not one member's rule.
Why: the message is the only machine-readable detail a constraint rejection carries (there is no per-member error field), so clients, test suites and log scrapers that assert on or parse the first reported violation read a length failure where AWS reports a pattern failure. Code that branches on the leading clause to decide what to re-send takes the wrong branch, and golden-output tests pinned against AWS fail against the emulator for a request AWS rejects identically.
Fix: the shared constraint-validation/serialization step that collects a member's violations and joins them into the aggregate message — order the per-member clauses pattern-before-length (and keep that order stable across members) rather than in the order the checks happen to run.
Traces: kms-update-custom-key-store-name-length-bound#task#3 (representative) and update-custom-key-store-cluster-id-bounds#task#1.

Not covered by the open issue 20261218T221715Z-kms-accepts-eight-request-classes-aws-refuses-and.md: that issue is about accept/refuse decisions diverging (2xx where AWS gives 4xx and vice versa) on CreateAlias/CreateKey/ListAliases/ListRetirableGrants, and carries no key for UpdateCustomKeyStore or for message-clause ordering.

## Evidence
Cause 1 — kms-update-custom-key-store-name-length-bound#task#3, operation UpdateCustomKeyStore, verdict mismatch, status 400 expected and 400 returned (status and error class agree; only the message diverges):
  $.message expected: "2 validation errors detected: Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must satisfy regular expression pattern: [ -~]+; Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must have length greater than or equal to 1"
  $.message actual:   "2 validation errors detected: Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'newCustomKeyStoreName' failed to satisfy constraint: Member must satisfy regular expression pattern: [ -~]+"
The two clauses are identical in text; only their order differs — the pattern clause must precede the length clause. Fixed text of the template: "<N> validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", "' failed to satisfy constraint: Member must have length greater than or equal to ", and the "; " join. Values from the request/model: the echoed member value (empty string here), the member's wire name (newCustomKeyStoreName), the pattern ([ -~]+) and the minimum length (1) — these are not part of the requirement, the template is.
The cluster's other member, update-custom-key-store-cluster-id-bounds#task#1, shows the same inversion for the CloudHsmClusterId member (@length(19..24) @pattern(^cluster-[2-7a-zA-Z]{11,16}$)), confirming the defect is in the shared aggregation of violations rather than in one member's validator.
Model facts used (smithy_query query=operation/shape on services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): UpdateCustomKeyStore input members NewCustomKeyStoreName -> CustomKeyStoreNameType {length 1..256}, CloudHsmClusterId -> CloudHsmClusterIdType {length 19..24, pattern ^cluster-[2-7a-zA-Z]{11,16}$}; the operation's modeled errors are all 400-class client errors plus KMSInternalException (500).

## Steps to Reproduce
1. Call kms:UpdateCustomKeyStore(CustomKeyStoreId=<any id>, NewCustomKeyStoreName='') — a value that violates BOTH the member's length minimum and its character pattern. The emulator answers 400 with the aggregate message listing the length clause first; AWS answers 400 with the pattern clause first. Fixture kms-update-custom-key-store-name-length-bound#task#3.
2. Call kms:UpdateCustomKeyStore(CustomKeyStoreId=<any id>, CloudHsmClusterId=<a value violating both @length(19..24) and ^cluster-[2-7a-zA-Z]{11,16}$>) — same inversion on a different member, showing the ordering is applied by the shared validation aggregator. Fixture update-custom-key-store-cluster-id-bounds#task#1.
3. Compare only the $.message clause order: status (400) and error class already match.
Re-replay to confirm the fix: kms-update-custom-key-store-name-length-bound#task#3 and update-custom-key-store-cluster-id-bounds#task#1.
