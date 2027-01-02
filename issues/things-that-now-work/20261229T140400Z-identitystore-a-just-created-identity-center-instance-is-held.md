Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: identitystore.create-user-address-formatted-off-pattern-rejected identitystore.create-user-address-postal-code-off-pattern-rejected identitystore.create-user-address-region-off-pattern-rejected identitystore.describe-user-extension-name-off-pattern-rejected identitystore.is-member-in-groups-group-ids-over-limit-rejected
Issue-Shape-Id: com.amazonaws.identitystore#AWSIdentityStore
Issue-Key: identitystore.create-user-address-formatted-off-pattern-rejected|_own_store#3|AssertionError|raise AssertionError(f"own instance never became ACTIVE: status {desc.get('Status')!r}")
Issue-Key: identitystore.create-user-address-postal-code-off-pattern-rejected|_own_store#3|AssertionError|raise AssertionError(f"own instance never became ACTIVE: status {desc.get('Status')!r}")
Issue-Key: identitystore.create-user-address-region-off-pattern-rejected|_own_store#3|AssertionError|raise AssertionError(f"own instance never became ACTIVE: status {desc.get('Status')!r}")
Issue-Key: identitystore.describe-user-extension-name-off-pattern-rejected|_own_store#3|AssertionError|raise AssertionError(f"own instance never became ACTIVE: status {desc.get('Status')!r}")
Issue-Key: identitystore.is-member-in-groups-group-ids-over-limit-rejected|_own_store#3|AssertionError|raise AssertionError(f"own instance never became ACTIVE: status {desc.get('Status')!r}")
Issue-Finder-Service: com.amazonaws.identitystore#AWSIdentityStore
Issue-Trace-Services: com.amazonaws.identitystore#AWSIdentityStore
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# A just-created Identity Center instance is held in CREATE_IN_PROGRESS, so DescribeInstance right after CreateInstance never answers ACTIVE and five identitystore checks abort in setup

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstance

## Description
Cause 1 of 1: the first DescribeInstance issued immediately after CreateInstance answers Status 'CREATE_IN_PROGRESS' instead of ACTIVE, so the per-check identity-store setup these five identitystore checks share never obtains an identity store id and every one of them aborts before reaching its own assertions. Failing check ids: identitystore.create-user-address-formatted-off-pattern-rejected, identitystore.create-user-address-postal-code-off-pattern-rejected, identitystore.create-user-address-region-off-pattern-rejected, identitystore.describe-user-extension-name-off-pattern-rejected, identitystore.is-member-in-groups-group-ids-over-limit-rejected.

AWS: Smithy (sso-admin): CreateInstance input {Name, ClientToken, Tags} -> CreateInstanceResponse{InstanceArn}; DescribeInstance output carries Status (enum InstanceStatus: CREATE_IN_PROGRESS | CREATE_FAILED | DELETE_IN_PROGRESS | ACTIVE), IdentityStoreId (Id, length 1..64, pattern ^[a-zA-Z0-9-]*$) and IdentityStoreArn. AWS documents no activation duration for a standalone-account instance, so for the timing this is recorded behavior only: in the recordings behind these five checks the very FIRST DescribeInstance after CreateInstance already reported Status 'ACTIVE' together with an IdentityStoreId of the d- + 10 hex digits form, which is why a setup helper that reads the instance once (it computes its poll deadline as min(180, time_left - 60) with no floor, so a tight runner budget leaves it a single read) completed against AWS.

Emulator: that same first DescribeInstance answers Status 'CREATE_IN_PROGRESS'. The created record is minted non-terminal and its move to ACTIVE is only owed a span later, so the single read sees the transient status and the helper raises AssertionError: own instance never became ACTIVE: status 'CREATE_IN_PROGRESS'. Nothing in these five checks is ever exercised: CreateUser address/extension pattern refusals and IsMemberInGroups GroupIds limit refusals are never asked. While that window is open the emulator additionally withdraws every other operation on the instance with ConflictException and the message "Instance <instanceArn> is in status CREATE_IN_PROGRESS. While the instance is in the CREATE_IN_PROGRESS state, you can call only DescribeInstance and DeleteInstance operations." (fixed text; <instanceArn> is the ARN from the request), a refusal AWS did not serve in these recordings.

Why: a client that creates an Identity Center instance and then immediately reads it, or immediately uses its IdentityStoreId against identitystore, sees a non-ACTIVE instance and a withdrawn surface where AWS serves an ACTIVE instance with a usable identity store. Create-then-use flows that AWS lets through fail outright or must be wrapped in retry loops AWS does not require, and on this emulator any caller without slack in its budget never gets a usable store at all.

Fix: the sso-admin crate's instance lifecycle (the CreateInstance handler and the instance record's status materialisation). An instance minted by CreateInstance should read ACTIVE — with its IdentityStoreId/IdentityStoreArn and its Regions settled — as of the response to that create, rather than being parked in a synthetic CREATE_IN_PROGRESS window that the first DescribeInstance after the create is guaranteed to observe; equivalently, the window must close before the create's response is served. The ConflictException gate that withdraws the rest of the surface must close with it.

Traces: the five failing checks above; the emulator-side knobs are services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state.rs:176 (INSTANCE_ACTIVATION_SPAN) and :1609-1636 (Instance::creating, which sets STATUS_CREATE_IN_PROGRESS and active_due).

## Evidence
Expected (recorded AWS): DescribeInstance(InstanceArn=<arn from CreateInstance>) answered on the first read with Status 'ACTIVE' and IdentityStoreId matching ^(d-[0-9a-f]{10}|[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$, so the shared setup returned a usable identity store id.

Actual (emulator): Status 'CREATE_IN_PROGRESS' with the activation only due later; all five checks fail identically in setup:
  File "check_identitystore_create_user_address_formatted_off_pattern_rejected.py", line 98, in run -> store = _own_store(ctx, sso)
  File "...", line 62, in _own_store -> raise AssertionError(f"own instance never became ACTIVE: status {desc.get('Status')!r}")
  AssertionError: own instance never became ACTIVE: status 'CREATE_IN_PROGRESS'
The same trace appears for create-user-address-postal-code-off-pattern-rejected, create-user-address-region-off-pattern-rejected, describe-user-extension-name-off-pattern-rejected and is-member-in-groups-group-ids-over-limit-rejected. Checks whose setup helper carries a polling floor (max(5..10 s, ...)) do reach ACTIVE on a later poll, which confirms the status is served only transiently and that the divergence is the window existing at all on the first read.

## Steps to Reproduce
1. Boot the emulator.
2. sso-admin CreateInstance(Name="sim2real-idc-<unique>", Tags=[{Key: sim2real, Value: <check>}]) and keep the returned InstanceArn.
3. Immediately call sso-admin DescribeInstance(InstanceArn=<that arn>) once, with no sleep.
4. Observe Status == 'CREATE_IN_PROGRESS' (AWS's recording answered 'ACTIVE' with an IdentityStoreId on this first read).
5. Within the same window, call any other instance-scoped operation on that ARN and observe the ConflictException "Instance <arn> is in status CREATE_IN_PROGRESS. ..." that AWS did not serve.
6. Re-replay identitystore.create-user-address-formatted-off-pattern-rejected and the four sibling checks listed in trace_ids to confirm the fix.
