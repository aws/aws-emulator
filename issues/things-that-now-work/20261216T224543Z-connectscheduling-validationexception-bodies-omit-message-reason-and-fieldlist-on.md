Issue-Source: trace-sweep-divergence
Issue-Trace: connectscheduling-create-time-off-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectscheduling-create-time-off-refusals connectscheduling-time-off-by-id-and-balance-refusals
Issue-Shape-Id: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Key: connectscheduling|CreateTimeOff|4xx->4xx|$.FieldList
Issue-Key: connectscheduling|CreateTimeOff|4xx->4xx|$.Reason
Issue-Key: connectscheduling|GetTimeOff|4xx->4xx|$.FieldList
Issue-Key: connectscheduling|GetTimeOff|4xx->4xx|$.Reason
Issue-Key: connectscheduling|ApproveTimeOff|4xx->4xx|$.FieldList
Issue-Key: connectscheduling|ApproveTimeOff|4xx->4xx|$.Reason
Issue-Key: connectscheduling|RejectTimeOff|4xx->4xx|$.FieldList
Issue-Key: connectscheduling|RejectTimeOff|4xx->4xx|$.Reason
Issue-Key: connectscheduling|CancelTimeOff|4xx->4xx|$.FieldList
Issue-Key: connectscheduling|CancelTimeOff|4xx->4xx|$.Reason
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->4xx|$.FieldList
Issue-Key: connectscheduling|PutTimeOffBalance|4xx->4xx|$.Reason
Issue-Related: 20261216T224543Z-connectscheduling-accessdeniedexception-is-never-raised-unauthorized-instance-callers-get.md
Issue-Finder-Service: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Trace-Services: com.amazonaws.connectscheduling#AmazonConnectScheduling
Issue-Commit: 90ab7802670ab9777e8814960e23f76c9aff07da

# ValidationException bodies omit Message, Reason and FieldList on every field-validation refusal (6 causes)

> _Note: this issue was identified against the code base at commit `90ab7802670ab9777e8814960e23f76c9aff07da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTimeOff

## Description
When input fails a modeled constraint the emulator gets the HTTP status right (400) but serializes an EMPTY ValidationException body: no Message, no Reason and no FieldList. AWS returns all three.

AWS (Smithy: com.amazonaws.connectscheduling#ValidationException, errorKind client, @httpError 400; member Message required; member Reason targets ValidationExceptionReason with values UNKNOWN_OPERATION | CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER, documented as 'Branch on this value rather than on the message wording'; member FieldList targets ValidationExceptionFieldList of ValidationExceptionField {Name required, Message required}, documented as 'The specific input fields that failed validation, when Reason is FIELD_VALIDATION_FAILED'). For a constraint violation on an input member AWS therefore answers 400 with Reason = "FIELD_VALIDATION_FAILED", a FieldList holding one entry per failing member, and a top-level Message equal to that single entry's Message.

The message is a TEMPLATE, not a literal. Its fixed text is the per-constraint-class sentence; its variable parts come from the request and the model:
  - required member absent: "<Name> is required."
  - @pattern violated: "<Name> must satisfy regular expression pattern: <pattern>."
  - @enum violated: "<Name> must satisfy enum value set: [<members, in model order>]."
  - @length min violated: "<Name> must have length greater than or equal to <min>."
  - @length max violated: "<Name> must have length less than or equal to <max>."
<Name> is the field path as ValidationExceptionField.Name documents it — 'the path to the field that failed validation, using JSON pointer-style dotted notation for nested members', e.g. the bare member name for a top-level member and 'Balance.Unit' for a member of the Duration structure. The pattern, the enum value list and the length bound are taken from the member's own constraints in the model, never from a single recording.

Emulator (all six causes): HTTP 400 with x-amzn-errortype: ValidationException, but $.Message, $.Reason and $.FieldList are all absent from the body.

Cause 1 of 6: CreateTimeOff — required member absent.
  Fixture connectscheduling-create-time-off-refusals, step task#3.
  Member ApprovalType (CreateTimeOffRequest.ApprovalType, required, enum AWAIT_APPROVAL|AUTOMATIC) is omitted. AWS: Reason FIELD_VALIDATION_FAILED, FieldList [{Name: "ApprovalType", Message: "ApprovalType is required."}], Message "ApprovalType is required." Emulator: all three missing.

Cause 2 of 6: GetTimeOff — @pattern violated on a URI label.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#3.
  Member TimeOffId (GetTimeOffRequest.TimeOffId, @httpLabel, @pattern ^[a-z0-9-]+$). AWS: Reason FIELD_VALIDATION_FAILED, FieldList [{Name: "TimeOffId", Message: "TimeOffId must satisfy regular expression pattern: [a-z0-9-]+."}], same text as Message. Emulator: all three missing.

Cause 3 of 6: ApproveTimeOff — @enum violated.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#5.
  Member RuleFailureAction (ApproveTimeOffRequest.RuleFailureAction, enum REJECT|OVERRIDE). AWS: Reason FIELD_VALIDATION_FAILED, FieldList [{Name: "RuleFailureAction", Message: "RuleFailureAction must satisfy enum value set: [OVERRIDE, REJECT]."}], same text as Message. Emulator: all three missing.

Cause 4 of 6: RejectTimeOff — @length min violated.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#7.
  Member Description (RejectTimeOffRequest.Description, @length min 1 max 500). AWS: Reason FIELD_VALIDATION_FAILED, FieldList [{Name: "Description", Message: "Description must have length greater than or equal to 1."}], same text as Message. Emulator: all three missing.

Cause 5 of 6: CancelTimeOff — @length max violated.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#9.
  Member TimeOffId (CancelTimeOffRequest.TimeOffId, @length min 1 max 64). AWS: Reason FIELD_VALIDATION_FAILED, FieldList [{Name: "TimeOffId", Message: "TimeOffId must have length less than or equal to 64."}], same text as Message. Emulator: all three missing.

Cause 6 of 6: PutTimeOffBalance — @enum violated on a NESTED member, so the field path is dotted.
  Fixture connectscheduling-time-off-by-id-and-balance-refusals, step task#13.
  Member Balance.Unit (PutTimeOffBalanceRequest.Balance targets Duration; Duration.Unit required, enum DurationUnit MINUTES|HOURS|DAYS). AWS: Reason FIELD_VALIDATION_FAILED, FieldList [{Name: "Balance.Unit", Message: "Balance.Unit must satisfy enum value set: [HOURS, DAYS, MINUTES]."}], same text as Message. Note the Name is the dotted path, not the bare member name. Emulator: all three missing.

Why this matters to a client: ValidationException.Message is a REQUIRED member, so the emulator's body is not a valid ValidationException at all — an SDK that reads the message for logging or for its exception string gets nothing, and the operator sees a 400 with no explanation of which field was wrong. Reason is the member AWS documents as the one to branch on, so a client that distinguishes a parse failure (CANNOT_PARSE) from a field failure (FIELD_VALIDATION_FAILED) from anything else (OTHER) cannot branch at all and must treat every 400 identically. FieldList is how a client maps the failure back to the offending input member — a form or an API gateway that highlights the bad field, or a retry layer that strips an over-long value, has nothing to work from. Cause 6 also carries the only evidence of the dotted-path convention for nested members, so a client cannot learn that Balance.Unit (not Unit) is the field it must fix.

Fix: the service's ValidationException serializer and the shared constraint-validation layer that feeds it. The validator must collect each failing member as a ValidationExceptionField (Name = dotted field path, Message = the per-constraint-class template above filled from the member's own @pattern / enum values / @length bound), set Reason = FIELD_VALIDATION_FAILED, and set the top-level Message to the single failing entry's Message. The serializer must then emit Message, Reason and FieldList into the restJson1 body rather than an empty object. This is one shared defect across all six operations, not six per-handler bugs: the status and the x-amzn-errortype header are already correct, only the body is empty.

Traces (examples of the defect): connectscheduling-create-time-off-refusals#task#3 (representative), connectscheduling-time-off-by-id-and-balance-refusals#task#3, #task#5, #task#7, #task#9, #task#13.

## Evidence
Cause 1 — connectscheduling-create-time-off-refusals#task#3 (CreateTimeOff), status 400 expected and 400 observed, body diverges:
  $.FieldList: missing (expected [{'Name': 'ApprovalType', 'Message': 'ApprovalType is required.'}], got None)
  $.Message: missing (expected 'ApprovalType is required.', got None)
  $.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  (cluster also covers steps task#4, task#5, task#6 of the same fixture)

Cause 2 — connectscheduling-time-off-by-id-and-balance-refusals#task#3 (GetTimeOff), 400/400:
  $.FieldList: missing (expected [{'Name': 'TimeOffId', 'Message': 'TimeOffId must satisfy regular expression pattern: [a-z0-9-]+.'}], got None)
  $.Message: missing (expected 'TimeOffId must satisfy regular expression pattern: [a-z0-9-]+.', got None)
  $.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)

Cause 3 — connectscheduling-time-off-by-id-and-balance-refusals#task#5 (ApproveTimeOff), 400/400:
  $.FieldList: missing (expected [{'Name': 'RuleFailureAction', 'Message': 'RuleFailureAction must satisfy enum value set: [OVERRIDE, REJECT].'}], got None)
  $.Message: missing (expected 'RuleFailureAction must satisfy enum value set: [OVERRIDE, REJECT].', got None)
  $.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)

Cause 4 — connectscheduling-time-off-by-id-and-balance-refusals#task#7 (RejectTimeOff), 400/400:
  $.FieldList: missing (expected [{'Name': 'Description', 'Message': 'Description must have length greater than or equal to 1.'}], got None)
  $.Message: missing (expected 'Description must have length greater than or equal to 1.', got None)
  $.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)

Cause 5 — connectscheduling-time-off-by-id-and-balance-refusals#task#9 (CancelTimeOff), 400/400:
  $.FieldList: missing (expected [{'Name': 'TimeOffId', 'Message': 'TimeOffId must have length less than or equal to 64.'}], got None)
  $.Message: missing (expected 'TimeOffId must have length less than or equal to 64.', got None)
  $.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  (cluster also covers step task#10 of the same fixture)

Cause 6 — connectscheduling-time-off-by-id-and-balance-refusals#task#13 (PutTimeOffBalance), 400/400:
  $.FieldList: missing (expected [{'Name': 'Balance.Unit', 'Message': 'Balance.Unit must satisfy enum value set: [HOURS, DAYS, MINUTES].'}], got None)
  $.Message: missing (expected 'Balance.Unit must satisfy enum value set: [HOURS, DAYS, MINUTES].', got None)
  $.Reason: missing (expected 'FIELD_VALIDATION_FAILED', got None)
  (cluster also covers step task#14 of the same fixture)

Model grounding: com.amazonaws.connectscheduling#ValidationException {Message required, Reason -> ValidationExceptionReason, FieldList -> ValidationExceptionFieldList}, @httpError 400; ValidationExceptionReason values [UNKNOWN_OPERATION, CANNOT_PARSE, FIELD_VALIDATION_FAILED, OTHER]; ValidationExceptionField {Name required (dotted JSON-pointer-style path), Message required}. Constraints cited per cause: CreateTimeOffRequest.ApprovalType required; GetTimeOffRequest.TimeOffId @pattern ^[a-z0-9-]+$; ApproveTimeOffRequest.RuleFailureAction enum [REJECT, OVERRIDE]; RejectTimeOffRequest.Description @length 1..500; CancelTimeOffRequest.TimeOffId @length 1..64; Duration.Unit -> DurationUnit enum [MINUTES, HOURS, DAYS] reached through PutTimeOffBalanceRequest.Balance.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture connectscheduling-create-time-off-refusals, step task#3: call CreateTimeOff (POST /scheduling/instances/{InstanceId}/users/{UserId}/timeoffs) omitting the required ApprovalType member. The emulator answers 400 with x-amzn-errortype: ValidationException and an empty JSON body; AWS answers 400 with Reason 'FIELD_VALIDATION_FAILED', FieldList [{Name: 'ApprovalType', Message: 'ApprovalType is required.'}] and Message 'ApprovalType is required.'
3. Replay fixture connectscheduling-time-off-by-id-and-balance-refusals and observe:
   - task#3: GetTimeOff with a TimeOffId label violating @pattern ^[a-z0-9-]+$.
   - task#5: ApproveTimeOff with RuleFailureAction outside enum [REJECT, OVERRIDE].
   - task#7: RejectTimeOff with a zero-length Description (@length min 1).
   - task#9: CancelTimeOff with a TimeOffId longer than 64 characters (@length max 64).
   - task#13: PutTimeOffBalance with Balance.Unit outside enum [MINUTES, HOURS, DAYS].
4. In every case the emulator returns HTTP 400 whose body contains none of $.Message, $.Reason or $.FieldList. Assert the three members are present and that FieldList[].Name carries the dotted field path ('Balance.Unit' for step task#13).
