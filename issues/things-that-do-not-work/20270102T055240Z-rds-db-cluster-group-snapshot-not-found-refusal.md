Issue-Source: trace-sweep-divergence
Issue-Trace: rds-db-cluster-group-snapshot-and-integration-resync-absent-targets
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-db-cluster-group-snapshot-and-integration-resync-absent-targets
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBClusterGroupSnapshots|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|DeleteDBClusterGroupSnapshot|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 5d7aa91277d427f19c800c86c17cacf6e3c92933

# rds DB cluster group snapshot not-found refusal is worded by the emulator, not AWS (2 causes)

> _Note: this issue was identified against the code base at commit `5d7aa91277d427f19c800c86c17cacf6e3c92933`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusterGroupSnapshots

## Description
TWO net-new root causes, one per operation that performs the DB cluster group snapshot lookup. Both were reported by the wire replay as neither ALREADY FILED nor OWNED by an open issue. A fixer MUST close both before submitting.

Cause 1 of 2: DescribeDBClusterGroupSnapshots refuses an absent snapshot identifier with the right status and code but the emulator's own message text.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) binds DBClusterGroupSnapshotNotFoundFault to DescribeDBClusterGroupSnapshots — errorKind client, httpError 404, awsQueryError code 'DBClusterGroupSnapshotNotFound' / httpResponseCode 404 — documented as 'The specified DB cluster group snapshot wasn't found. Verify that the DB cluster group snapshot identifier is correct.' (input DBClusterGroupSnapshotIdentifier: length 1..255, pattern ^[a-zA-Z0-9:][a-zA-Z0-9:\-]*$). Recorded behavior: HTTP 404, Error.Code 'DBClusterGroupSnapshotNotFound', Error.Message "Aurora can't find a DB cluster group snapshot with the specified identifier. Verify that the identifier is correct and try again." — that sentence is entirely FIXED text: nothing in it is interpolated from the request or from state, so no identifier from the run appears in it.
Emulator: HTTP 404 and Error.Code 'DBClusterGroupSnapshotNotFound' are correct, but Error.Message is "Aurora can't find the specified snapshot for cluster group. Verify that the resource exists and is available in your account." — different fixed text, asserting availability and account scope instead of the identifier rule AWS states.
Why: a client that keys on the refusal text — idempotent teardown telling 'already gone' from a real failure, a user-facing mapping of the refusal, or log-based alerting on the wording — does not match, so a request both AWS and the emulator refuse is reported with incompatible wording.
Fix: the not-found refusal message emitted by the DB cluster group snapshot lookup used by the DescribeDBClusterGroupSnapshots handler in the rds crate.
Traces: rds-db-cluster-group-snapshot-and-integration-resync-absent-targets#task#1 (the cluster also covers task#4).

Cause 2 of 2: DeleteDBClusterGroupSnapshot emits the same wrong sentence.
AWS: Smithy binds the same DBClusterGroupSnapshotNotFoundFault (client, httpError 404, awsQueryError code 'DBClusterGroupSnapshotNotFound') to DeleteDBClusterGroupSnapshot, whose DBClusterGroupSnapshotIdentifier is required. Recorded behavior: HTTP 404, Error.Code 'DBClusterGroupSnapshotNotFound', Error.Message "Aurora can't find a DB cluster group snapshot with the specified identifier. Verify that the identifier is correct and try again." — identical fixed text to the describe.
Emulator: the same substituted sentence "Aurora can't find the specified snapshot for cluster group. Verify that the resource exists and is available in your account.".
Why: deleting an already-absent snapshot is the normal teardown path; a client that distinguishes benign from real failures by the refusal message mis-classifies it.
Fix: the same lookup/refusal path as Cause 1, reached from the DeleteDBClusterGroupSnapshot handler — both operations must word the refusal identically.
Traces: rds-db-cluster-group-snapshot-and-integration-resync-absent-targets#task#5.

Not already covered: open issue 20270101T233505Z-rds-the-dbclustergroupsnapshotnotfound-refusal-carries-the-emulator-s.md describes the same wording defect but is grounded in the BEHAVIORAL corpus (Issue-Corpus: simparity-behavioral-aws-v1, Issue-Trace-Ids: rds.cluster-group-manual-snapshot-lifecycle-then-not-found); the wire replay reported these two clusters with owned_by empty, i.e. that issue's replay keys do not carry these fixture steps, so it would close without these two wire steps ever being replayed. This issue carries the wire replay keys for them.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Both clusters: verdict=mismatch, service=rds, expected_status 404, actual_status 404, stub_path empty, owned_by empty.

Cause 1 — fixture rds-db-cluster-group-snapshot-and-integration-resync-absent-targets, step task#1 (affects task#1 and task#4), operation DescribeDBClusterGroupSnapshots:
  $.ErrorResponse.Error.Message: value_mismatch
    expected: "Aurora can't find a DB cluster group snapshot with the specified identifier. Verify that the identifier is correct and try again."
    got:      "Aurora can't find the specified snapshot for cluster group. Verify that the resource exists and is available in your account."
  Error.Code ('DBClusterGroupSnapshotNotFound') and the 404 status matched.

Cause 2 — same fixture, step task#5, operation DeleteDBClusterGroupSnapshot:
  $.ErrorResponse.Error.Message: value_mismatch, the identical expected-vs-got pair as above; Error.Code and status matched.

The whole expected message is fixed text. The snapshot and group identifiers used in the run are per-run values and are NOT part of the requirement — AWS's sentence interpolates nothing.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 corpus (replay_wire_corpus), or just the fixture rds-db-cluster-group-snapshot-and-integration-resync-absent-targets.
3. Step task#1: call DescribeDBClusterGroupSnapshots(DBClusterGroupSnapshotIdentifier=<an identifier that does not exist>) and read the HTTP status, ErrorResponse.Error.Code and ErrorResponse.Error.Message. AWS answers 404 / 'DBClusterGroupSnapshotNotFound' / "Aurora can't find a DB cluster group snapshot with the specified identifier. Verify that the identifier is correct and try again."
4. Step task#5: call DeleteDBClusterGroupSnapshot(DBClusterGroupSnapshotIdentifier=<the same absent identifier>) and read the same three fields — the identical refusal is required.
5. Both messages must be that exact fixed sentence, with no identifier, account or availability clause substituted in.
