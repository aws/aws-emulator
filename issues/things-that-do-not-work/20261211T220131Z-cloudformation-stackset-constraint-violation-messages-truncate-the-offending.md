Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-stackset-description-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-stackset-description-length-edge cfn-stackset-execution-role-token-pattern-edge cfn-stackset-permission-model-call-as-enum-edge cloudformation-update-stackset-enum-members cloudformation-update-stackset-pattern-members
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|CreateStackSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|UpdateStackSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 4269bc9bede3a5839d34f8c98d125346b158e94c

# CloudFormation StackSet constraint-violation messages truncate the offending value and misorder the enum value set

> _Note: this issue was identified against the code base at commit `4269bc9bede3a5839d34f8c98d125346b158e94c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStackSet

## Description
Two net-new wire causes in the same component: the formatter that renders CloudFormation's '1 validation error detected: ...' constraint-violation message. The status (400) and the error code (ValidationError) are correct in both; only the message text diverges, and the message is a requirement. Open issue 20261209T124555Z-cloudformation-7-net-new-causes-in-stacksets-operation.md reports a related truncation on ListTypeRegistrations' TypeArn (its cause 6), but it is a behavioral issue about that operation and does not cover the StackSet input paths below.

Cause 1 of 2: the offending value is truncated instead of echoed in full.
AWS: Smithy: CreateStackSet.Description targets Description with @length {min: 1, max: 1024}. An over-long Description is refused with HTTP 400, code ValidationError and the standard constraint message '1 validation error detected: Value '<value>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024'. The fixed text is that sentence, including the '1 validation error detected: Value '' preamble, the " at '" + member path + "' failed to satisfy constraint: " joiner and the constraint clause; the variable parts are the member path ('description'), the limit (1024, from the model) and the offending value, which is echoed from the request IN FULL, however long it is. The same formatter is shared by the ExecutionRoleName pattern and PermissionModel enum members of CreateStackSet, which diverge in the same cluster.
Emulator: emits the same sentence but replaces the tail of the echoed value with an elision and a byte count — '...' [1025 bytes]' — so the value in the message is not the value from the request.
Why: a client that reads the offending value out of the message (to log it, to point a user at the offending field content, or to assert on it in a test) gets a placeholder instead, and any consumer matching the message as a whole fails even though it sent exactly the request AWS describes.
Fix: the CloudFormation input-validation constraint-violation message formatter — remove the value elision so the request's value is interpolated verbatim.
Traces: cfn-stackset-description-length-edge#task#1 (cluster also covers cfn-stackset-execution-role-token-pattern-edge#task#1 and cfn-stackset-permission-model-call-as-enum-edge#task#1).

Cause 2 of 2: the enum value set is listed in the wrong order.
AWS: recorded behavior only for the ordering. An unmodelled PermissionModel is refused with HTTP 400, code ValidationError and message '1 validation error detected: Value '<value>' at 'permissionModel' failed to satisfy constraint: Member must satisfy enum value set: [SELF_MANAGED, SERVICE_MANAGED]'. The fixed text is that sentence and the bracketed value set; the only variable part is the rejected value, echoed from the request. Note the Smithy model declares PermissionModels as [SERVICE_MANAGED, SELF_MANAGED], i.e. AWS does NOT render the model's declaration order — the recorded order is [SELF_MANAGED, SERVICE_MANAGED], and that is the requirement. The same divergence appears on UpdateStackSet's pattern/enum members in the sibling fixture.
Emulator: renders the set in the model's declaration order, 'Member must satisfy enum value set: [SERVICE_MANAGED, SELF_MANAGED]'.
Why: the enum value set in this message is how a client (or a human reading a log) learns the accepted values; a client asserting on or parsing the refusal message sees a different message from the one AWS returns for an identical request.
Fix: the enum constraint-violation branch of the same message formatter — render each enum's value set in the order AWS reports it rather than the model's member order.
Traces: cloudformation-update-stackset-enum-members#task#1 (cluster also covers cloudformation-update-stackset-pattern-members#task#1).

## Evidence
Cause 1 — CreateStackSet, status 400 -> 400, code ValidationError in both. $.ErrorResponse.Error.Message expected "1 validation error detected: Value '<1025-character Description echoed in full>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024", got "1 validation error detected: Value '<value truncated>... [1025 bytes]' at 'description' failed to satisfy constraint: Member must have length less than or equal to 1024".
Cause 2 — UpdateStackSet, status 400 -> 400, code ValidationError in both. $.ErrorResponse.Error.Message expected "1 validation error detected: Value 'ORG_MANAGED' at 'permissionModel' failed to satisfy constraint: Member must satisfy enum value set: [SELF_MANAGED, SERVICE_MANAGED]", got "... enum value set: [SERVICE_MANAGED, SELF_MANAGED]".

## Steps to Reproduce
1. Replay fixtures cfn-stackset-description-length-edge and cloudformation-update-stackset-enum-members against the emulator.
2. Cause 1: call CreateStackSet with a Description of 1025 characters and compare ErrorResponse.Error.Message against AWS's — the emulator elides the echoed value as "... [1025 bytes]" instead of reproducing it.
3. Cause 2: call UpdateStackSet with PermissionModel='ORG_MANAGED' and compare the bracketed enum value set in ErrorResponse.Error.Message — the emulator emits [SERVICE_MANAGED, SELF_MANAGED] where AWS emits [SELF_MANAGED, SERVICE_MANAGED].
4. The sibling fixtures cfn-stackset-execution-role-token-pattern-edge, cfn-stackset-permission-model-call-as-enum-edge and cloudformation-update-stackset-pattern-members exercise the same formatter on the pattern and enum members.
