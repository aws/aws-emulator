Issue-Source: trace-sweep-divergence
Issue-Trace: rds-activity-stream-audit-policy-state-enum-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-activity-stream-audit-policy-state-enum-edge rds-create-db-cluster-identifier-rules-and-major-only-engine-version rds-aurora-postgresql-cluster-stop-and-start rds-modify-instance-capacity-reservation-identifier-length-edge rds-modify-instance-recovery-point-arn-and-reservation-pattern-edges
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|ModifyActivityStream|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: rds|ModifyActivityStream|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|CreateDBCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|StartDBCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: rds|ModifyDBInstance|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Related: 20261209T113110Z-rds-constraint-violation-refusals-use-the-wrong-error-code.md
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# Resource-identity and invalid-state refusals are emulator-authored instead of AWS's codes and wording

> _Note: this issue was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyActivityStream

## Description
Five net-new causes on one service (rds). Each is a refusal where the emulator substitutes its own error code or prose for the wording AWS uses for that error class.

Cause 1 of 5: ModifyActivityStream's AuditPolicyState refusal uses the generic constraint-violation form instead of the service's own sentence.
AWS: Smithy: ModifyActivityStream.AuditPolicyState targets the AuditPolicyState enum (locked, unlocked). The recorded refusal is 400 with Error.Code InvalidParameterCombination and the fixed message "The audit policy state is invalid. The only supported values are locked and unlocked." — the sentence has no variable parts; it does not quote the rejected value.
Emulator: answers Error.Code InvalidParameterValue with the generic "1 validation error detected: Value '<value>' at 'auditPolicyState' failed to satisfy constraint: Member must satisfy enum value set: [locked, unlocked]".
Why: a client that dispatches on InvalidParameterCombination, or matches the service's sentence, does not recognise the refusal.
Fix: the ModifyActivityStream handler's validation must raise InvalidParameterCombination with the service's fixed sentence rather than falling through to the generic enum validator.
Traces: rds-activity-stream-audit-policy-state-enum-edge#task#1.

Cause 2 of 5: ModifyActivityStream on a resource that cannot carry an activity stream reports the ARN back as malformed.
AWS: Smithy: ModifyActivityStream models ResourceNotFoundFault and InvalidDBInstanceStateFault. The recorded refusal is 400 with the fixed message "You can't modify the database activity stream on this resource." — no variable parts.
Emulator: answers a message of the form "Invalid resource name: <resourceArn>", echoing the request's ARN.
Why: the emulator tells the client its ARN is malformed when AWS's answer is that this resource does not support the operation, so the client retries with a reformatted ARN instead of changing resource.
Fix: the ModifyActivityStream handler's refusal path — resolve the ARN, then refuse unsupported resources with AWS's sentence.
Traces: rds-activity-stream-audit-policy-state-enum-edge#task#2.

Cause 3 of 5: CreateDBCluster's identifier-rule refusal replaces AWS's rule statement with its own prose.
AWS: the recorded refusal is 400 with the fixed message "The parameter DBClusterIdentifier is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens." — the whole sentence is fixed text naming the member; it does not quote the rejected identifier.
Emulator: answers a message of the form "Invalid database cluster identifier: <identifier>", which states no rule.
Why: a client (or a human reading the error) is not told which identifier rule was broken, and a client matching AWS's sentence does not recognise the refusal.
Fix: the CreateDBCluster identifier validation's message template.
Traces: rds-create-db-cluster-identifier-rules-and-major-only-engine-version#task#1.

Cause 4 of 5: StartDBCluster's invalid-state refusal omits one of the states AWS lists as acceptable.
AWS: the recorded refusal's message is of the form "DbCluster <dbClusterIdentifier> is in <currentStatus> state but expected it to be one of stopped,inaccessible-encryption-credentials-recoverable." — fixed text "DbCluster ", " is in ", " state but expected it to be one of " and the comma-separated state list "stopped,inaccessible-encryption-credentials-recoverable."; the identifier and the current status come from the request and the cluster's state.
Emulator: lists only "stopped.", dropping inaccessible-encryption-credentials-recoverable.
Why: a client that reads the acceptable-state list out of the message, or asserts the message text, is told a start is impossible from a state AWS does permit.
Fix: the InvalidDBClusterStateFault message template used by the StartDBCluster handler.
Traces: rds-aurora-postgresql-cluster-stop-and-start#task#10.

Cause 5 of 5: ModifyDBInstance reports a missing DB instance where AWS reports the missing capacity reservation.
AWS: the recorded refusal is 404 with Error.Code DBCapacityReservationNotFound and a message of the form "The specified DBCapacityReservation '<identifier>' does not exist." — fixed text "The specified DBCapacityReservation '" and "' does not exist.", with the identifier taken from the request.
Emulator: answers Error.Code DBInstanceNotFound with a message of the form "DB instance not found: <dbInstanceIdentifier>".
Why: the client is pointed at the wrong request member: it concludes its instance is gone when the unresolvable value is the capacity-reservation identifier.
Fix: ModifyDBInstance's validation order — validate the capacity-reservation identifier and raise DBCapacityReservationNotFound before (or independently of) the instance lookup miss.
Traces: rds-modify-instance-capacity-reservation-identifier-length-edge#task#2.

## Evidence
rds-activity-stream-audit-policy-state-enum-edge#task#1 ModifyActivityStream: Error.Code expected 'InvalidParameterCombination', got 'InvalidParameterValue'; message expected 'The audit policy state is invalid. The only supported values are locked and unlocked.', got "1 validation error detected: Value '<v>' at 'auditPolicyState' failed to satisfy constraint: Member must satisfy enum value set: [locked, unlocked]".
#task#2 ModifyActivityStream: message expected "You can't modify the database activity stream on this resource.", got 'Invalid resource name: <arn>'.
rds-create-db-cluster-identifier-rules-and-major-only-engine-version#task#1 CreateDBCluster: message expected 'The parameter DBClusterIdentifier is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.', got 'Invalid database cluster identifier: <id>'.
rds-aurora-postgresql-cluster-stop-and-start#task#10 StartDBCluster: message expected '... expected it to be one of stopped,inaccessible-encryption-credentials-recoverable.', got '... expected it to be one of stopped.'.
rds-modify-instance-capacity-reservation-identifier-length-edge#task#2 ModifyDBInstance: Error.Code expected 'DBCapacityReservationNotFound', got 'DBInstanceNotFound'; message expected "The specified DBCapacityReservation '<id>' does not exist.", got 'DB instance not found: <id>'.

## Steps to Reproduce
Replay fixtures rds-activity-stream-audit-policy-state-enum-edge (task#1, task#2), rds-create-db-cluster-identifier-rules-and-major-only-engine-version (task#1), rds-aurora-postgresql-cluster-stop-and-start (task#10) and rds-modify-instance-capacity-reservation-identifier-length-edge (task#2); compare Error.Code and Error.Message with the recorded refusals.
