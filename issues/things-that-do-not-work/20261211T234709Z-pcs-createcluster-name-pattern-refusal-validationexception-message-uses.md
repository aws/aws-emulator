Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pcs.create-cluster-reserved-name-prefix-rejected
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: pcs.create-cluster-reserved-name-prefix-rejected|run#9|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: a74906f4be9ba725fe41c10a9d792132b470dc39

# pcs CreateCluster name-pattern refusal: ValidationException message uses the wrong validation-error count prefix ("1 validation error detected" instead of "1 validation error(s) detected")

> _Note: this issue was identified against the code base at commit `a74906f4be9ba725fe41c10a9d792132b470dc39`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the ValidationException message PCS serves when `CreateCluster` is called with a `clusterName` that violates the modelled name pattern carries the wrong count prefix. Failing check: pcs.create-cluster-reserved-name-prefix-rejected.

AWS: Smithy `com.amazonaws.pcs#CreateCluster` input member `clusterName` is required, `@length(min 3, max 40)` and `@pattern("^(?!pcs_)^[A-Za-z][A-Za-z0-9-]+$")`; the operation models `ValidationException` with httpError 400. A `clusterName` beginning `pcs_` therefore fails the pattern and AWS refuses the call with HTTP 400 / error code `ValidationException`. The recorded message for this refusal is:
  "1 validation error(s) detected: Value at 'clusterName' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!pcs_)^[A-Za-z][A-Za-z0-9-]+"
Its FIXED text is `<n> validation error(s) detected: Value at '` … `' failed to satisfy constraint: Member must satisfy regular expression pattern: ` — including the literal `(s)` after `error`; its VARIABLE parts are the error count `<n>` (here 1, from how many members were rejected), the member path `clusterName` (taken from the request shape) and the pattern clause, which is the member's `@pattern` trait rendered without the anchoring `^`/`$` (`(?!pcs_)^[A-Za-z][A-Za-z0-9-]+`). The error code and 400 status are taken from the model; the exact count-prefix wording is recorded behavior only for this operation.

Emulator: answers the right status (400) and the right error code (`ValidationException`), and gets the member path and the pattern clause right, but renders the count prefix as the grammatically-agreed singular — "1 validation error detected: …" — dropping the literal `(s)`. Observed message: "1 validation error detected: Value at 'clusterName' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!pcs_)^[A-Za-z][A-Za-z0-9-]+". Hypothesis: the shared refusal formatter pluralises the word "error" from the error count instead of emitting AWS's fixed `error(s)` literal for this refusal class.

Why: a client that matches, logs or asserts on PCS's validation sentence (test suites, CLI output comparisons, support tooling that parses the count prefix out of the message) sees a message that never occurs in AWS. The refusal itself is correct, so the failure surfaces only as a wrong human/parsed message — but the message text of an error is part of the contract.

Fix: the pcs crate's shared validation-refusal message formatter (the `ValidationException` construction used by the CreateCluster `clusterName` pattern/length check) must emit AWS's count prefix verbatim for this refusal class rather than deriving singular/plural from the count. Note this is NOT covered by open issue 20261210T111604Z-pcs-validationexception-omits-the-required-reason-and-fieldlist.md, which is about the missing `reason`/`fieldList` members and the interpolated rejected value on UpdateCluster / CreateComputeNodeGroup / UpdateComputeNodeGroup; that issue's recordings show the prefix without `(s)`, so the prefix rendering must be driven per refusal/recorded form, not globally flipped.

Traces: behavioral check pcs.create-cluster-reserved-name-prefix-rejected (the rest of that check — code `ValidationException`, no cluster created, ListClusters still answering — is satisfied).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, verdict `mismatch` on check pcs.create-cluster-reserved-name-prefix-rejected:

  File "check_pcs_create_cluster_reserved_name_prefix_rejected.py", line 40, in run
    assert message == expected
  AssertionError: expected message "1 validation error(s) detected: Value at 'clusterName' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!pcs_)^[A-Za-z][A-Za-z0-9-]+", got "1 validation error detected: Value at 'clusterName' failed to satisfy constraint: Member must satisfy regular expression pattern: (?!pcs_)^[A-Za-z][A-Za-z0-9-]+"

Expected (AWS): HTTP 400, Error.Code `ValidationException`, Error.Message prefix `1 validation error(s) detected: `.
Actual (emulator): HTTP 400, Error.Code `ValidationException`, Error.Message prefix `1 validation error detected: ` — the literal `(s)` is missing; the remainder of the sentence matches.

Model evidence (smithy_query, com-amazonaws-pcs-awsparallelcomputingservice.json, operation CreateCluster): `clusterName` -> target ClusterName, required, length {min 3, max 40}, pattern `^(?!pcs_)^[A-Za-z][A-Za-z0-9-]+$`; errors include ValidationException (client, httpError 400).

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Create a VPC and a subnet in it (ec2 CreateVpc 10.0.0.0/16, CreateSubnet 10.0.1.0/24 in an available AZ).
3. Call pcs CreateCluster with clusterName="pcs_<anything>" (a reserved prefix containing an underscore, so it fails the modelled name pattern), scheduler={type: SLURM, version: 25.05}, size=SMALL, networking={subnetIds: [<subnet>]}.
4. The call is refused 400 ValidationException as expected, but inspect Error.Message: it begins "1 validation error detected: " where AWS begins "1 validation error(s) detected: ".
5. Replay check pcs.create-cluster-reserved-name-prefix-rejected to confirm.
