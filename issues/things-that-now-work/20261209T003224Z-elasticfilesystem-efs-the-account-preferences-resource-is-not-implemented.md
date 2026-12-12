Issue-Source: trace-sweep-divergence
Issue-Trace: efs-account-preferences
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: efs-account-preferences
Issue-Shape-Id: com.amazonaws.efs#MagnolioAPIService_v20150201
Issue-Key: elasticfilesystem|DescribeAccountPreferences|2xx->2xx|$
Issue-Key: elasticfilesystem|PutAccountPreferences|4xx->4xx|$.Message
Issue-Commit: 3094c3fcb0a5242c9a3b4d9c26fc422113d09147

# efs: the account-preferences resource is not implemented — DescribeAccountPreferences returns an empty body and PutAccountPreferences rejects SHORT_ID with the wrong message

> _Note: this issue was identified against the code base at commit `3094c3fcb0a5242c9a3b4d9c26fc422113d09147`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAccountPreferences

## Description
The EFS account-preferences resource (GET/PUT /2015-02-01/account-preferences) is only half-wired: the read side returns no preference at all, and the write side's rejection of SHORT_ID carries a message the emulator invented rather than the one AWS returns. 2 causes, both on the elasticfilesystem service.

=== Cause 1 of 2: DescribeAccountPreferences returns 200 with an empty body, omitting ResourceIdPreference ===
Fixture efs-account-preferences, step task#1.

AWS: Smithy: DescribeAccountPreferences, http GET /2015-02-01/account-preferences, code 200, output shape DescribeAccountPreferencesResponse with members ResourceIdPreference (-> ResourceIdPreference) and NextToken (-> Token, @length 1..128, pattern ^.+$). ResourceIdPreference is a structure of ResourceIdType (enum LONG_ID | SHORT_ID) and Resources (list of Resource enum). Its doc: "Describes the resource type and its ID preference for the user's Amazon Web Services account, in the current Amazon Web Services Region"; ResourceIdType "Identifies the EFS resource ID preference, either LONG_ID (17 characters) or SHORT_ID (8 characters)"; Resources "Identifies the Amazon EFS resources to which the ID preference setting applies, FILE_SYSTEM and MOUNT_TARGET". The operation is documented to "return the account preferences settings for the Amazon Web Services account associated with the user making the request, in the current Amazon Web Services Region". The model does not state what an account with no explicit preference reports, so for that part: recorded behavior only — the recording shows a never-configured account answering 200 with ResourceIdPreference populated, ResourceIdType LONG_ID and Resources listing both applicable resource types (FILE_SYSTEM and MOUNT_TARGET), and NextToken absent. That is consistent with AWS's documented post-September-2021 position that all new EFS IDs are long: the effective account preference is always reportable, so the member is always present.

Emulator: answers the same 200 but with an entirely empty JSON body ({}). The replay reports `$: empty_body (expected {'NextToken': None, 'ResourceIdPreference': {'ResourceIdType': 'LONG_ID', 'Resources': ['FILE_SYSTEM', 'MOUNT_TARGET']}}, got {})`. The status is right; the whole output structure is missing.

Why: a client cannot read the account's resource-ID preference at all. SDK callers get a null/absent ResourceIdPreference and either NPE on `response.resourceIdPreference().resourceIdType()` or conclude no preference exists; code that branches on LONG_ID vs SHORT_ID before choosing an id-parsing or id-length path silently takes the wrong branch, and tooling that reads the preference to decide whether an account is migrated reports "unset" for an account AWS reports as LONG_ID. It also makes the Put/Describe round-trip unverifiable: nothing a client writes can be read back.

Fix: the DescribeAccountPreferences handler and its serializer must emit the account's effective preference instead of an empty body — resolve the per-account/per-region preference from state (defaulting to the effective LONG_ID for all applicable resource types when nothing was ever put), populate ResourceIdPreference.ResourceIdType and ResourceIdPreference.Resources with the applicable resource types, and leave NextToken absent when there is no further page rather than emitting it as null.

Traces: efs-account-preferences#task#1 (DescribeAccountPreferences, expected 200, actual 200, body empty).

=== Cause 2 of 2: PutAccountPreferences rejects SHORT_ID with a non-AWS error message ===
Fixture efs-account-preferences, step task#4.

AWS: Smithy: PutAccountPreferences, http PUT /2015-02-01/account-preferences, code 200; input member ResourceIdType (-> enum ResourceIdType, values LONG_ID | SHORT_ID, @required); modeled errors BadRequest (client, httpError 400) and InternalServerError (server, 500). BadRequest is documented "Returned if the request is malformed or contains an error such as an invalid parameter value or a missing required parameter" and carries ErrorCode (@required, @length min 1) and Message. SHORT_ID is still a legal enum value, so the rejection is not a shape violation — it is a service-side rule, and the recording shows AWS's wording for it: 400 with Message exactly "Setting the resource ID type preference to SHORT_ID is invalid after September 2021. All new IDs are now long." That text is entirely fixed for this error class; it has no variable parts substituted from the request or from state (the only request-derived token, SHORT_ID, is the sole value that triggers the rule, so it is fixed text here too).

Emulator: returns the correct status 400, but Message is "ResourceIdType SHORT_ID is not supported; the only supported resource ID preference is LONG_ID" — different fixed text, and it names the member ("ResourceIdType") and restates the allowed value rather than giving AWS's dated-policy sentence. The replay reports `$.Message: value_mismatch (expected 'Setting the resource ID type preference to SHORT_ID is invalid after September 2021. All new IDs are now long.', got 'ResourceIdType SHORT_ID is not supported; the only supported resource ID preference is LONG_ID')`.

Why: the error message is part of the contract. Clients and operators that match on the message to distinguish "this account cannot go back to short ids, by policy" from a generic parameter-validation BadRequest — log scrapers, retry/backoff classifiers, support runbooks, and test assertions written against AWS — do not match, so a policy rejection is misread as a malformed-parameter error and may be retried or surfaced to users with misleading text that implies the value is merely unsupported by this API rather than withdrawn since September 2021.

Fix: the PutAccountPreferences handler's validation path must raise its BadRequest with AWS's wording for this error class — the fixed sentence "Setting the resource ID type preference to SHORT_ID is invalid after September 2021. All new IDs are now long." — rather than a locally phrased unsupported-value message. The status (400) and the BadRequest shape are already correct; only the Message text needs to come from the AWS template.

Traces: efs-account-preferences#task#4 (PutAccountPreferences, expected 400, actual 400, $.Message mismatch).

No open issue covers this surface: the existing open EFS issues concern the NFSv4.1 data plane (20261207T224736Z-efs-a-mount-target-has-no-nfsv4-1), shared-mount checks (20261023T153329Z, 20261208T215750Z) and CloudFormation-driven EFS resources (20261117T112858Z, 20261123T000847Z, 20261123T234406Z). None of them touch account preferences.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture efs-account-preferences (service elasticfilesystem), 2 mismatch clusters, no stub_path and no owned_by on either.

Cause 1 — step task#1, operation DescribeAccountPreferences, verdict mismatch:
  expected status 200, actual status 200
  divergence_key: service=elasticfilesystem|DescribeAccountPreferences|status=200->200|keys=$
  detail: $: empty_body (expected {'NextToken': None, 'ResourceIdPreference': {'ResourceIdType': 'LONG_ID', 'Resources': ['FILE_SYSTEM', 'MOUNT_TARGET']}}, got {})
  Expected body: ResourceIdPreference present with ResourceIdType=LONG_ID and Resources=[FILE_SYSTEM, MOUNT_TARGET]; NextToken absent.
  Actual body:   {} — the modeled output members are absent entirely.

Cause 2 — step task#4, operation PutAccountPreferences, verdict mismatch:
  expected status 400, actual status 400
  divergence_key: service=elasticfilesystem|PutAccountPreferences|status=400->400|keys=$.Message
  detail: $.Message: value_mismatch
    expected Message: "Setting the resource ID type preference to SHORT_ID is invalid after September 2021. All new IDs are now long."
    actual   Message: "ResourceIdType SHORT_ID is not supported; the only supported resource ID preference is LONG_ID"
  Status and the BadRequest error shape match; only the message text diverges.

Model evidence (services/service-com-amazonaws-efs-magnolioapiservice-v20150201/smithy-model/com-amazonaws-efs-magnolioapiservice-v20150201.json):
  DescribeAccountPreferences: GET /2015-02-01/account-preferences, code 200; output DescribeAccountPreferencesResponse { ResourceIdPreference -> ResourceIdPreference, NextToken -> Token @length 1..128 pattern ^.+$ }; errors [InternalServerError 500].
  ResourceIdPreference: structure { ResourceIdType -> enum ResourceIdType, Resources -> list of Resource }.
  ResourceIdType: enum values [LONG_ID, SHORT_ID].
  PutAccountPreferences: PUT /2015-02-01/account-preferences, code 200; input { ResourceIdType @required }; errors [BadRequest client 400, InternalServerError 500].
  BadRequest: client error, httpError 400, members { ErrorCode @required @length min 1, Message }.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture efs-account-preferences from trace set simparity-wire-aws-v1 (service elasticfilesystem).

Cause 1 — step task#1:
  Call DescribeAccountPreferences on a fresh account/region with no preference ever put:
    GET /2015-02-01/account-preferences
  Observe: HTTP 200 with body {}.
  Expect:  HTTP 200 with ResourceIdPreference populated — ResourceIdType the account's effective preference (LONG_ID on a never-configured account) and Resources listing the applicable resource types (FILE_SYSTEM, MOUNT_TARGET) — and no NextToken member when there is no further page.

Cause 2 — step task#4:
  Call PutAccountPreferences asking for the short-id preference:
    PUT /2015-02-01/account-preferences  {"ResourceIdType": "SHORT_ID"}
  Observe: HTTP 400 BadRequest with Message "ResourceIdType SHORT_ID is not supported; the only supported resource ID preference is LONG_ID".
  Expect:  HTTP 400 BadRequest with Message "Setting the resource ID type preference to SHORT_ID is invalid after September 2021. All new IDs are now long."

3. Re-replay efs-account-preferences#task#1 and efs-account-preferences#task#4 to confirm both causes are closed.
