Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.update-provisioned-limit-out-of-range-value-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-identity-provider|UpdateProvisionedLimit|InvalidParameterException
Issue-Commit: 1d9ca4db560513fce13197f0fca92127619d19f0

# REOPENS: cognito-idp UpdateProvisionedLimit again refuses the in-range value GetProvisionedLimit publishes (400 InvalidParameterException "Requested value is the same as the current provisioned limit"), so the API_CATEGORY/UserAuthentication ceiling refusal is still never reached

> _Note: this issue was identified against the code base at commit `1d9ca4db560513fce13197f0fca92127619d19f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedLimit

## Description
REOPENS 20261206T224324Z-cognito-idp-updateprovisionedlimit-the-same-value-no-op.md: its fix left the call refused.

That fixed issue re-keyed the same-value no-op refusal onto the ProvisionedLimitValue the read path publishes; the gate now fires unconditionally whenever the requested value equals the published one, which is exactly the state this check starts from, so the request AWS accepts is refused again. The same refusal was previously filed and closed as 20261204T113640Z-cognito-idp-updateprovisionedlimit-refuses-re-applying-the-limit.md.

One root cause in the cognito-idp service crate, grounded in one failing behavioral check that the replay report marks neither ALREADY FILED nor OWNED. A fixer must close this ONE cause before submitting.

Cause 1 of 1: UpdateProvisionedLimit refuses an in-range RequestedLimitValue for LimitDefinition {LimitClass: API_CATEGORY, Attributes: {Category: UserAuthentication}} when that value is the one GetProvisionedLimit has just reported for the same definition on a freshly booted emulator (no explicit provisioned-limit write of its own having happened), instead of accepting it with HTTP 200 and a complete Limit. Because that accepted call is the check's positive control, the call the check exists to exercise — a RequestedLimitValue far above the account's Service Quotas ceiling, which must be refused ServiceQuotaExceededException and must leave the limit in force unchanged — is never reached, so the over-permissiveness guard on the ceiling is unexercised on this path.

AWS: Smithy (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json) UpdateProvisionedLimit input {LimitDefinition: LimitDefinitionType required, RequestedLimitValue: IntegerType required default 0}, output {Limit: LimitType required}; modeled errors InvalidParameterException (client, httpError 400), NotAuthorizedException (403), ResourceNotFoundException (404), ServiceQuotaExceededException (client, httpError 400, documented "The request exceeded your account's service quota. To increase your limit, use or submit a Service Quotas increase request."), TooManyRequestsException (429), InternalErrorException (server, 500, defaulted). GetProvisionedLimit input {LimitDefinition required}, output {Limit: LimitType required}; LimitType = {LimitDefinition required, ProvisionedLimitValue: IntegerType required ("the rate that Amazon Cognito currently enforces for your account", RPS), FreeLimitValue: IntegerType required ("the default (free) limit value", RPS)}. The no-change rule is NOT modeled, so for which requests are refused this is recorded behavior only: the recording shows that applying the value the account currently reports for API_CATEGORY/UserAuthentication — ProvisionedLimitValue when the read publishes one, otherwise FreeLimitValue — is ACCEPTED with HTTP 200 and a Limit whose ProvisionedLimitValue equals the integer sent, and that a value far beyond the account's Service Quotas ceiling is then refused with Error.Code 'ServiceQuotaExceededException' (HTTP 400), leaving the value in force unchanged. Hypothesis (neither modeled nor stated by the recording): the no-op refusal AWS does serve — HTTP 400, Error.Code 'InvalidParameterException', Error.Message 'Requested value is the same as the current provisioned limit', a sentence that is ENTIRELY fixed text interpolating no category, definition, integer or ceiling — is keyed on a limit that has actually been PROVISIONED for that category, so a first write that happens to equal the free/default rate is not a no-op. The sibling check cognito-idp.provisioned-limit-numeric-precision-preserved, which PASSES in this run, records that refusal for API_CATEGORY/UserCreation, and both recordings must hold simultaneously.

Emulator: answers the control call HTTP 400 with Error.Code 'InvalidParameterException' and Error.Message 'Requested value is the same as the current provisioned limit' (botocore raises botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the UpdateProvisionedLimit operation: Requested value is the same as the current provisioned limit). The value sent is exactly what the emulator's own GetProvisionedLimit reported one call earlier for the same LimitDefinition, so the gate refuses the request it should treat as the initial provisioning write, and the check aborts at its control, never issuing the out-of-range request. In that message the whole sentence is fixed text; the only request/state-derived values in this interaction are the LimitDefinition category and the integer echoed back, and neither appears in the message.

Why: a client relying on AWS's behavior provisions an API-category limit by reading the current rate and then applying the rate it wants, which on first provisioning is frequently the rate already reported. Against AWS that write is accepted and the account then has an explicitly provisioned limit; against the emulator it is refused 400 InvalidParameterException, so any reconciler, console 'apply' or IaC convergence loop that starts from the published value can never provision the category at all, and the client sees an 'invalid parameter' error class for a value the service itself just published as in range. Knock-on: nothing in this path ever establishes that an absurd RequestedLimitValue is refused ServiceQuotaExceededException and leaves the limit unchanged.

Fix: the accept/refuse gate in the UpdateProvisionedLimit handler of the cognito-idp service crate and the account-level provisioned-limit state it compares against. The no-op refusal must distinguish 'a limit has been provisioned for this category and the request repeats it' (keep refusing, 400 InvalidParameterException with that fixed sentence, no state change) from 'no limit has been provisioned for this category and the request asks for a value equal to the free/default rate' (must be ACCEPTED with 200 and a complete LimitType: LimitDefinition as sent, ProvisionedLimitValue == the value sent, FreeLimitValue for the category, exact integers), and must keep the ServiceQuotaExceededException ceiling refusal reachable after an accepted control write. Do not satisfy this by deleting the no-op gate: fixed issues 20261205T071638Z, 20261129T221101Z and 20261206T224324Z record that removal regressing the opposite direction.

Related OPEN issue: 20261208T152902Z-cognito-idp-updateprovisionedlimit-refuses-the-in-range-value.md describes this same refusal, but it does not carry this check's replay key, so the replay report does not mark the check as owned by it; close them together.

Traces (check ids): cognito-idp.update-provisioned-limit-out-of-range-value-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout: 1183/1268 passed (93.3%), 70 mismatched, 15 errored, 0 skipped, 0 unloadable. cognito-idp 924/980 (94%), 56 failed; of the 85 failing checks in the run, 83 are marked OWNED by an open issue and the two unowned emulator divergences are filed (this one and the OIDC discovery issuer one).

### cognito-idp
#### [error] cognito-idp.update-provisioned-limit-out-of-range-value-rejected
```
File "client.py", line 1094, in _make_api_call
  raise error_class(parsed_response, operation_name)
botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the UpdateProvisionedLimit operation: Requested value is the same as the current provisioned limit
```
What the check does, from its source as replayed:
  d = {'LimitClass': 'API_CATEGORY', 'Attributes': {'Category': 'UserAuthentication'}}
  baseline = cognito.get_provisioned_limit(LimitDefinition=d)['Limit']
  current_value = baseline.get('ProvisionedLimitValue', baseline['FreeLimitValue'])
  control = cognito.update_provisioned_limit(LimitDefinition=d, RequestedLimitValue=current_value)['Limit']   # <-- raises here
  assert control['ProvisionedLimitValue'] == current_value
  # then, never reached:
  code = <error code of> cognito.update_provisioned_limit(LimitDefinition=d, RequestedLimitValue=2_000_000_000)
  assert code == 'ServiceQuotaExceededException'
  assert cognito.get_provisioned_limit(LimitDefinition=d)['Limit'] value == current_value

Expected (AWS, as the recording asserts): the control call answers HTTP 200 with Limit.ProvisionedLimitValue == the integer sent; the 2,000,000,000 call answers HTTP 400 with Error.Code 'ServiceQuotaExceededException'; GetProvisionedLimit afterwards still reports the value in force.
Observed (emulator): the control call answers HTTP 400 with Error.Code 'InvalidParameterException' (and the matching x-amzn-errortype / $.__type) and Error.Message 'Requested value is the same as the current provisioned limit'. The check aborts there, so the ceiling refusal and the unchanged-state assertion are never evaluated.

Message decomposition: 'Requested value is the same as the current provisioned limit' is entirely FIXED text — it interpolates no category, no LimitDefinition, no integer and no ceiling, so no part of it comes from the request or from emulator state. The divergence is not the wording of that sentence but that it is served at all for this request class. The ceiling refusal the check expects next is Error.Code 'ServiceQuotaExceededException' at HTTP 400, whose message's variable parts are the RequestedLimitValue from the request and the account ceiling from state.

Value provenance: 'UserAuthentication' is the LimitDefinition category the check selects and 2,000,000,000 is its deliberately absurd request value; current_value is whatever the emulator's own GetProvisionedLimit publishes for that category in the run and is template fill, not part of the requirement. No host, port, generated name or id, timestamp or request id is part of this finding.

Discriminating evidence: the sibling check cognito-idp.provisioned-limit-numeric-precision-preserved — which reads API_CATEGORY/UserCreation and re-requests the published value expecting the InvalidParameterException no-op refusal — PASSES in this run, as do the other provisioned-limit checks that write an explicit value and then repeat it. So the gate is unconditional on 'request value == published value', and the only path it gets wrong is the one this check takes: the initial provisioning write for a category whose published value is the free/default rate. This is the refusal that fixed issue 20261206T224324Z-cognito-idp-updateprovisionedlimit-the-same-value-no-op.md (and before it 20261204T113640Z) claimed to resolve.

Smithy citations used (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json):
  UpdateProvisionedLimit input {LimitDefinition: LimitDefinitionType required, RequestedLimitValue: IntegerType required default 0}; output {Limit: LimitType required}; errors InvalidParameterException(client,400), NotAuthorizedException(403), ResourceNotFoundException(404), ServiceQuotaExceededException(client,400), TooManyRequestsException(429), InternalErrorException(server,500,defaulted).
  GetProvisionedLimit input {LimitDefinition required}; output {Limit required}. LimitType {LimitDefinition required, ProvisionedLimitValue required, FreeLimitValue required}.
  The no-change rule and the ceiling-refusal condition are not modeled — recorded behavior only.

## Steps to Reproduce
0. Clone this checkout, boot the emulator built from it and replay the behavioral check id in trace_ids:
     cognito-idp.update-provisioned-limit-out-of-range-value-rejected
   It must pass before this issue is submitted as fixed.

1. Minimal reproduction, on a FRESHLY booted emulator (the provisioned limit is an account-level singleton, so no other setup is needed and no earlier write must have happened):
     import boto3
     idp = boto3.client('cognito-idp', endpoint_url=<emulator endpoint>)
     d = {'LimitClass': 'API_CATEGORY', 'Attributes': {'Category': 'UserAuthentication'}}
     cur = idp.get_provisioned_limit(LimitDefinition=d)['Limit']
     v = cur.get('ProvisionedLimitValue', cur['FreeLimitValue'])
     idp.update_provisioned_limit(LimitDefinition=d, RequestedLimitValue=v)
   Expected (AWS, as recorded): HTTP 200 and Limit.ProvisionedLimitValue == v.
   Observed: HTTP 400, Error.Code 'InvalidParameterException', Error.Message 'Requested value is the same as the current provisioned limit'.

2. Then exercise what the check is really for, which today is unreachable:
     idp.update_provisioned_limit(LimitDefinition=d, RequestedLimitValue=2_000_000_000)
   Expected: HTTP 400 with Error.Code 'ServiceQuotaExceededException', and a following idp.get_provisioned_limit(LimitDefinition=d) still reporting the value in force (unchanged).

3. Regression guards that must keep holding:
   - cognito-idp.provisioned-limit-numeric-precision-preserved must keep passing: repeating a value that HAS been provisioned for a category must still be refused HTTP 400 InvalidParameterException with the fixed sentence 'Requested value is the same as the current provisioned limit', leaving the stored value untouched;
   - the sibling provisioned-limit checks that write an explicit in-range value and then repeat it must keep passing;
   - a DIFFERENT in-range value must still be accepted 200 with a complete LimitType (LimitDefinition as sent, ProvisionedLimitValue == value sent, FreeLimitValue for the category, exact integers);
   - an unknown API_CATEGORY Attributes.Category must still answer InvalidParameterException;
   - every refused UpdateProvisionedLimit must have no effect on what GetProvisionedLimit reports.

4. Re-replay the full behavioral suite and confirm cognito-idp.update-provisioned-limit-out-of-range-value-rejected passes and no previously passing cognito-idp check regresses.
