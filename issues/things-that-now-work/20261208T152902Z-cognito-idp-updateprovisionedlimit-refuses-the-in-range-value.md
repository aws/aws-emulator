Issue-Severity: MEDIUM
Issue-Commit: 75570f9d969479a0f2055b1f8af5cd11df5931c9

# cognito-idp UpdateProvisionedLimit refuses the in-range value GetProvisionedLimit publishes (400 InvalidParameterException "Requested value is the same as the current provisioned limit"), so the API_CATEGORY/UserAuthentication ceiling refusal is never reached

> _Note: this issue was identified against the code base at commit `75570f9d969479a0f2055b1f8af5cd11df5931c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedLimit

## Description
REOPENS 20261204T113640Z-cognito-idp-updateprovisionedlimit-refuses-re-applying-the-limit.md: its fix left the call refused. That issue was filed and closed for exactly this refusal (UpdateProvisionedLimit answering 400 InvalidParameterException 'Requested value is the same as the current provisioned limit' to a request that re-applies the value in force), and the behavioral check below is refused that way again. The most recent fixed issue on this gate, 20261206T224324Z-cognito-idp-updateprovisionedlimit-the-same-value-no-op.md, re-keyed the no-op refusal onto the ProvisionedLimitValue the read path publishes; that re-keying made the gate fire unconditionally on any request whose value equals the published one, which is the state this check starts from, so the refusal now also swallows a request AWS accepts.

1 net-new root cause in the cognito-idp service crate. It is the only failing cognito-idp check in this replay that the report marks neither ALREADY FILED nor OWNED by an open issue. A fixer must close this ONE cause before submitting.

Cause 1 of 1: UpdateProvisionedLimit refuses an in-range RequestedLimitValue for LimitDefinition {LimitClass: API_CATEGORY, Attributes: {Category: UserAuthentication}} when that value is the one GetProvisionedLimit has just reported for the same definition on a freshly booted emulator (i.e. with no explicit provisioned-limit write of its own having happened), instead of accepting it with 200 and a complete Limit. Because that accepted call is the check's positive control, the call the check actually exists to exercise — a RequestedLimitValue far above the account's Service Quotas ceiling, which must be refused ServiceQuotaExceededException and must leave the limit in force unchanged — is never reached at all, so the over-permissiveness guard on the ceiling is unexercised on this path.

AWS: Smithy (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json) UpdateProvisionedLimit input {LimitDefinition: LimitDefinitionType required, RequestedLimitValue: IntegerType required default 0}, output {Limit: LimitType required}; modeled errors InvalidParameterException (errorKind client, httpError 400), NotAuthorizedException (403), ResourceNotFoundException (404), ServiceQuotaExceededException (errorKind client, httpError 400), TooManyRequestsException (429), InternalErrorException (server, 500, defaulted). GetProvisionedLimit input {LimitDefinition required}, output {Limit: LimitType required}. Operation documentation: 'Sets the provisioned limit for a specific API category. The value must be between the default limit and your account-level maximum limit in Service Quotas.' The no-change rule is not modeled, so for which requests are refused this is recorded behavior only: the recording shows that applying the value the account currently reports for API_CATEGORY/UserAuthentication — ProvisionedLimitValue when the read publishes one, otherwise FreeLimitValue — is ACCEPTED with HTTP 200 and a Limit whose ProvisionedLimitValue equals the integer sent, and that a value far beyond the account's Service Quotas ceiling is then refused with Error.Code 'ServiceQuotaExceededException' (HTTP 400) and leaves the value in force unchanged. Hypothesis (neither modeled nor stated by the recording): the no-op refusal AWS does serve — HTTP 400, Error.Code 'InvalidParameterException', Error.Message 'Requested value is the same as the current provisioned limit', a sentence that is entirely FIXED text and interpolates no category, definition or integer — is keyed on a limit that has actually been PROVISIONED for that category, so a first write that happens to equal the free/default rate is not a no-op; the sibling check cognito-idp.provisioned-limit-numeric-precision-preserved, which passes in this run, records that refusal for API_CATEGORY/UserCreation, and both recordings must hold simultaneously.

Emulator: answers the control call HTTP 400 with Error.Code 'InvalidParameterException' and Error.Message 'Requested value is the same as the current provisioned limit' (botocore raises botocore.errorfactory.InvalidParameterException 'An error occurred (InvalidParameterException) when calling the UpdateProvisionedLimit operation: Requested value is the same as the current provisioned limit'). The value sent is exactly what the emulator's own GetProvisionedLimit reported one call earlier for the same LimitDefinition, so the gate refuses the request it should treat as the initial provisioning write, and the check aborts at its control, never issuing the out-of-range request. In that message the whole sentence is fixed text; the only request/state-derived values in this interaction are the LimitDefinition category and the integer echoed back, and neither appears in the message.

Why: a client relying on AWS's behavior provisions an API-category limit by reading the current rate and then applying the rate it wants, which on first provisioning is frequently the rate already reported. Against AWS that write is accepted and the account now has an explicitly provisioned limit; against the emulator it is refused 400 InvalidParameterException, so any reconciler, console 'apply' or IaC convergence loop that starts from the published value can never provision the category at all, and the client sees an error class ('invalid parameter') for a value the service itself just published as in range. The knock-on effect is that the ceiling guard is never reached: nothing in this path ever establishes that an absurd RequestedLimitValue is refused ServiceQuotaExceededException and leaves the limit unchanged.

Fix: the accept/refuse gate in the UpdateProvisionedLimit handler of the cognito-idp service crate and the account-level provisioned-limit state it compares against. The no-op refusal must distinguish 'a limit has been provisioned for this category and the request repeats it' from 'no limit has been provisioned for this category and the request asks for a value equal to the free/default rate' — the latter must be ACCEPTED with 200 and a complete LimitType (LimitDefinition as sent, ProvisionedLimitValue == the value sent, FreeLimitValue for the category, all exact integers) — while keeping the refusal that the passing sibling check asserts, and keeping the ServiceQuotaExceededException ceiling refusal (with the limit in force left untouched) reachable after an accepted control write. Do not satisfy this by deleting the no-op gate: fixed issues 20261205T071638Z, 20261129T221101Z and 20261206T224324Z record that removal regressing the opposite direction.

Traces (check ids): cognito-idp.update-provisioned-limit-out-of-range-value-rejected.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout: 1186/1268 passed (93.5%), 67 mismatched, 15 errored, 0 skipped, 0 unloadable. Service pass rate cognito-idp 928/980 (95%), 52 failed; of the 82 failing checks in the whole run, 80 are marked OWNED by an existing open issue, one is a runner-budget timeout, and the single unowned emulator divergence is the one filed here.

### cognito-idp
#### [error] cognito-idp.update-provisioned-limit-out-of-range-value-rejected
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the UpdateProvisionedLimit operation: Requested value is the same as the current provisioned limit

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

Message decomposition: 'Requested value is the same as the current provisioned limit' is entirely FIXED text — it interpolates no category, no LimitDefinition, no integer and no ceiling, so no part of it is taken from the request or from emulator state. The divergence is not the wording of that sentence but that it is served at all for this request class. The ceiling refusal the check expects next is Error.Code 'ServiceQuotaExceededException' at HTTP 400; its message's variable parts are the RequestedLimitValue from the request and the account ceiling from state.

Value provenance: 'UserAuthentication' is the LimitDefinition category the check selects and 2,000,000,000 is its deliberately absurd request value; current_value is whatever the emulator's own GetProvisionedLimit publishes for that category in the run and is template fill, not part of the requirement. No host, port, generated name or id, timestamp or request id is part of this finding.

Discriminating evidence: the sibling check cognito-idp.provisioned-limit-numeric-precision-preserved — which reads API_CATEGORY/UserCreation and re-requests the published value expecting the InvalidParameterException no-op refusal — PASSES in this run, as do the other provisioned-limit checks that write an explicit value and then repeat it. So the gate is now unconditional on 'request value == published value', and the only path it gets wrong is the one this check takes: the initial provisioning write for a category whose published value is the free/default rate.

Smithy citations used (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json):
  UpdateProvisionedLimit input {LimitDefinition: LimitDefinitionType required, RequestedLimitValue: IntegerType required default 0}; output {Limit: LimitType required}; errors InvalidParameterException(client, 400), NotAuthorizedException(403), ResourceNotFoundException(404), ServiceQuotaExceededException(client, 400), TooManyRequestsException(429), InternalErrorException(server, 500, defaulted). Documentation: 'Sets the provisioned limit for a specific API category. The value must be between the default limit and your account-level maximum limit in Service Quotas.'
  GetProvisionedLimit input {LimitDefinition: LimitDefinitionType required}; output {Limit: LimitType required}.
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
   Observed: HTTP 400, Error.Code 'InvalidParameterException', Error.Message 'Requested value is the same as the current provisioned limit' (botocore raises idp.exceptions.InvalidParameterException).

2. Then exercise what the check is really for, which today is unreachable:
     idp.update_provisioned_limit(LimitDefinition=d, RequestedLimitValue=2_000_000_000)
   Expected: HTTP 400 with Error.Code 'ServiceQuotaExceededException', and a following idp.get_provisioned_limit(LimitDefinition=d) still reporting the value in force (unchanged).

3. Regression guards that must keep holding:
   - cognito-idp.provisioned-limit-numeric-precision-preserved must keep passing: repeating a value that HAS been provisioned for a category must still be refused HTTP 400 InvalidParameterException with the fixed sentence 'Requested value is the same as the current provisioned limit', and must leave the stored value untouched;
   - the eight sibling provisioned-limit checks that write an explicit in-range value and then repeat it must keep passing;
   - a DIFFERENT in-range value must still be accepted 200 with a complete LimitType (LimitDefinition as sent, ProvisionedLimitValue == value sent, FreeLimitValue for the category, exact integers);
   - an unknown API_CATEGORY Attributes.Category must still answer InvalidParameterException;
   - every refused UpdateProvisionedLimit must have no effect on what GetProvisionedLimit reports.

4. Re-replay the full behavioral suite and confirm cognito-idp.update-provisioned-limit-out-of-range-value-rejected passes and no previously passing cognito-idp check regresses.
