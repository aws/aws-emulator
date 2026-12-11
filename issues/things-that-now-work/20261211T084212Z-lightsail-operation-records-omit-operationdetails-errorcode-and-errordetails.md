Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-block-disk-create-attach-detach-delete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-block-disk-create-attach-detach-delete lightsail-instance-known-host-keys-reset lightsail-instance-reboot-returns-to-running lightsail-instance-stop-reaches-stopped lightsail-load-balancer-create-attach-detach lightsail-stopped-instance-start-reaches-running lightsail-instance-state-running-stopped-and-gone lightsail-bucket-access-key-list-and-delete lightsail-bucket-created-at-epoch-seconds lightsail-instance-alarm-put-update-delete lightsail-instance-port-close-and-active-names lightsail-instance-port-states-follow-public-ports lightsail-instance-ports-and-metadata-options lightsail-instance-snapshot-listed-and-restored lightsail-key-pair-untag-resource
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetOperation|2xx->2xx|$.operation.operationDetails
Issue-Key: lightsail|StopInstance|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|DeleteBucketAccessKey|2xx->2xx|$.operations[*].errorCode
Issue-Key: lightsail|DeleteBucketAccessKey|2xx->2xx|$.operations[*].errorDetails
Issue-Key: lightsail|DeleteBucketAccessKey|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|DeleteBucket|2xx->2xx|$.operations[*].errorCode
Issue-Key: lightsail|DeleteBucket|2xx->2xx|$.operations[*].errorDetails
Issue-Key: lightsail|DeleteBucket|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|PutAlarm|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|DeleteAlarm|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|DeleteKnownHostKeys|2xx->2xx|$.operations[*].operationDetails
Issue-Key: lightsail|CloseInstancePublicPorts|2xx->2xx|$.operation.operationDetails
Issue-Key: lightsail|PutInstancePublicPorts|2xx->2xx|$.operation.operationDetails
Issue-Key: lightsail|UntagResource|2xx->2xx|$.operations[*].operationDetails
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 882a8c99ea36a01d73901918785ac4ba77f90b33

# lightsail Operation records omit operationDetails, errorCode and errorDetails

> _Note: this issue was identified against the code base at commit `882a8c99ea36a01d73901918785ac4ba77f90b33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOperation

## Description
The wire sweep replays 71 lightsail fixtures (561 steps, 396 pass). This issue bundles 10 net-new causes that share ONE fault: every Operation record the emulator publishes is built WITHOUT the Operation members AWS always populates — operationDetails and, on terminal records, errorCode/errorDetails. Smithy Operation = {id, resourceName, resourceType, createdAt, location, isTerminal, operationDetails ('Details about the operation'), operationType, status, statusChangedAt, errorCode ('The error code'), errorDetails}. AWS populates operationDetails with the OTHER party of the operation (the counterpart resource name, the port specification, the add-on label) and emits it as the empty string when the operation has no detail; a terminal successful record carries errorCode and errorDetails as empty strings, never absent. The emulator omits all three keys, so an SDK reading response['operations'][0]['operationDetails'] gets a KeyError/None instead of a value. A fixer must close all 10 causes below before submitting.

Cause 1 of 10: GetOperation (fixture lightsail-block-disk-create-attach-detach-delete, step task#9; this cluster also covers 7 further steps across the instance, load-balancer and key-pair fixtures).
AWS: GetOperation -> Operation; the record read back for an AttachDisk/attach-style operation carries operationDetails = the counterpart resource name the operation names.
Emulator: $.operation.operationDetails is absent (expected the counterpart resource name, got None); status stays 200.
Why: a client that polls GetOperation and keys off operationDetails to learn WHICH resource the operation touched cannot do so, and any SDK model that requires the member fails to deserialize it.
Fix: the Operation record builder in the service's state/operations module (the one every ops/*.rs handler calls to mint an Operation) must always set operationDetails; GetOperation's serializer must emit it.
Traces: lightsail-block-disk-create-attach-detach-delete#task#9.

Cause 2 of 10: StopInstance (lightsail-block-disk-create-attach-detach-delete, task#11).
AWS: StopInstance -> {operations: [Operation]}; the record carries operationDetails as the empty string (the operation has no counterpart resource).
Emulator: $.operations[0].operationDetails is absent (expected '', got None).
Why: the member is unconditionally absent, so a client cannot distinguish 'no detail' from 'member not served'.
Fix: same Operation builder — emit operationDetails as '' when there is no detail, rather than omitting the key.
Traces: lightsail-block-disk-create-attach-detach-delete#task#11.

Cause 3 of 10: DeleteBucketAccessKey (lightsail-bucket-access-key-list-and-delete, task#5).
AWS: the terminal operation record carries operationDetails = the operation label ('DeleteBucketAccessKey') and errorCode/errorDetails as empty strings.
Emulator: all three of $.operations[0].errorCode, $.operations[0].errorDetails and $.operations[0].operationDetails are absent.
Why: a client that inspects errorCode to decide whether a terminal operation succeeded sees no member at all, so a successful and a failed operation are indistinguishable on the wire.
Fix: the bucket-access-key handler plus the shared Operation builder must populate the operation label and the empty error members.
Traces: lightsail-bucket-access-key-list-and-delete#task#5.

Cause 4 of 10: DeleteBucket (lightsail-bucket-created-at-epoch-seconds, task#3).
AWS: the DeleteBucket operation record carries errorCode/errorDetails as empty strings and operationDetails with the operation's detail text.
Emulator: errorCode and errorDetails absent, and operationDetails is '' where AWS carries a detail value.
Why: same as cause 3 — the terminal outcome of a bucket delete cannot be read from the record.
Fix: the DeleteBucket handler and the shared Operation builder.
Traces: lightsail-bucket-created-at-epoch-seconds#task#3.

Cause 5 of 10: PutAlarm on an existing alarm (lightsail-instance-alarm-put-update-delete, task#6).
AWS: the PutAlarm operation record's operationDetails is the alarm name the request named.
Emulator: $.operations[0].operationDetails absent.
Why: a client cannot tell from the operation list which alarm a PutAlarm touched.
Fix: the PutAlarm handler must set operationDetails from the request's alarmName.
Traces: lightsail-instance-alarm-put-update-delete#task#6.

Cause 6 of 10: DeleteAlarm (lightsail-instance-alarm-put-update-delete, task#9).
AWS: the DeleteAlarm operation record's operationDetails is the monitored resource the deleted alarm watched.
Emulator: operationDetails is '' (member present but empty).
Why: the detail that identifies what the deleted alarm monitored is lost.
Fix: the DeleteAlarm handler must set operationDetails from the stored alarm's monitored resource name before the record is minted.
Traces: lightsail-instance-alarm-put-update-delete#task#9.

Cause 7 of 10: DeleteKnownHostKeys (lightsail-instance-known-host-keys-reset, task#4).
AWS: the record carries operationDetails as the empty string.
Emulator: the member is absent.
Fix/Why: as cause 2, in the DeleteKnownHostKeys handler.
Traces: lightsail-instance-known-host-keys-reset#task#4.

Cause 8 of 10: CloseInstancePublicPorts (lightsail-instance-port-close-and-active-names, task#6).
AWS: the record's operationDetails is the port specification the request closed, formatted '<fromPort>/<protocol>(<cidr>)' — fixed punctuation with the port, protocol and CIDR taken from the request's portInfo.
Emulator: $.operation.operationDetails absent.
Why: the audit trail of which port rule was closed is unavailable to a client reading the operation.
Fix: the CloseInstancePublicPorts handler must render the request's portInfo into operationDetails.
Traces: lightsail-instance-port-close-and-active-names#task#6.

Cause 9 of 10: PutInstancePublicPorts (lightsail-instance-port-states-follow-public-ports, task#6; cluster also covers 4 further steps in lightsail-instance-ports-and-metadata-options and lightsail-instance-snapshot-listed-and-restored).
AWS: same rule as cause 8 — operationDetails renders the port specification the request applied.
Emulator: absent.
Fix: the PutInstancePublicPorts handler.
Traces: lightsail-instance-port-states-follow-public-ports#task#6.

Cause 10 of 10: UntagResource (lightsail-key-pair-untag-resource, task#3).
AWS: the record carries operationDetails as the empty string.
Emulator: absent.
Fix: the UntagResource handler / shared Operation builder.
Traces: lightsail-key-pair-untag-resource#task#3.

## Evidence
Per cause, expected (recorded AWS response) vs actual (emulator), both at HTTP 200:
1. GetOperation — $.operation.operationDetails: expected the counterpart resource name, got None (fixture lightsail-block-disk-create-attach-detach-delete#task#9; same cluster: ...#task#14, lightsail-instance-known-host-keys-reset#task#5, lightsail-instance-reboot-returns-to-running#task#6, lightsail-instance-stop-reaches-stopped#task#6, lightsail-load-balancer-create-attach-detach#task#7 and #task#11, lightsail-stopped-instance-start-reaches-running#task#8).
2. StopInstance — $.operations[0].operationDetails: expected '', got None (cluster also covers lightsail-instance-state-running-stopped-and-gone#task#5, lightsail-instance-stop-reaches-stopped#task#5).
3. DeleteBucketAccessKey — $.operations[0].errorCode expected '', got None; $.operations[0].errorDetails expected '', got None; $.operations[0].operationDetails expected 'DeleteBucketAccessKey', got None.
4. DeleteBucket — errorCode/errorDetails expected '', got None; operationDetails expected a detail value, got ''.
5. PutAlarm — $.operations[0].operationDetails expected the alarm name from the request, got None.
6. DeleteAlarm — $.operations[0].operationDetails expected the monitored resource name, got ''.
7. DeleteKnownHostKeys — operationDetails expected '', got None.
8. CloseInstancePublicPorts — $.operation.operationDetails expected '22/tcp(192.0.2.0/24)' (that recording's port/protocol/CIDR filling the template), got None.
9. PutInstancePublicPorts — same template, got None.
10. UntagResource — operationDetails expected '', got None.
Smithy: com.amazonaws.lightsail#Operation members operationDetails/errorCode/errorDetails are plain strings with no @required, but AWS serves them on every record; resource names and port values above are the recordings' values filling the templates, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it.
2. Replay the wire fixtures named under Traces, e.g. lightsail-block-disk-create-attach-detach-delete (steps task#9, task#11), lightsail-bucket-access-key-list-and-delete (task#5), lightsail-bucket-created-at-epoch-seconds (task#3), lightsail-instance-alarm-put-update-delete (task#6, task#9), lightsail-instance-known-host-keys-reset (task#4), lightsail-instance-port-close-and-active-names (task#6), lightsail-instance-port-states-follow-public-ports (task#6), lightsail-key-pair-untag-resource (task#3).
3. Or by hand: CreateInstances, then PutInstancePublicPorts(portInfos=[{fromPort:22,toPort:22,protocol:'tcp',cidrs:['192.0.2.0/24']}]) and inspect operation.operationDetails; StopInstance and inspect operations[0].operationDetails; CreateBucket then DeleteBucket and inspect operations[0].errorCode/errorDetails. Each member is absent where AWS serves a value or an empty string.
