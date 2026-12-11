Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.provisioned-limit-numeric-precision-preserved
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.provisioned-limit-numeric-precision-preserved|run#8|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: d285578d361164ee188ec984a110e948bfb05699

# cognito-idp UpdateProvisionedLimit accepts a RequestedLimitValue that already equals the current ProvisionedLimitValue instead of refusing the no-op 400 InvalidParameterException

> _Note: this issue was identified against the code base at commit `d285578d361164ee188ec984a110e948bfb05699`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProvisionedLimit

## Description
One root cause in the cognito-idp service crate, grounded in one failing behavioral check that the replay report marks neither ALREADY FILED nor OWNED. A fixer must close this ONE cause before submitting.

Cause 1 of 1: UpdateProvisionedLimit answers HTTP 200 and echoes the value back when the RequestedLimitValue is the value already in force for the same LimitDefinition (the no-op write), instead of refusing it with HTTP 400 InvalidParameterException. Observed for LimitDefinition {LimitClass: API_CATEGORY, Attributes: {Category: UserCreation}} on an account whose ProvisionedLimitValue equals its FreeLimitValue, i.e. the request repeats exactly what the emulator's own GetProvisionedLimit has just published for that definition. Failing check: cognito-idp.provisioned-limit-numeric-precision-preserved.

AWS: Smithy (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json) UpdateProvisionedLimit input {LimitDefinition: LimitDefinitionType required, RequestedLimitValue: IntegerType required default 0}, output {Limit: LimitType required}; modeled errors InvalidParameterException (client, httpError 400), NotAuthorizedException (403), ResourceNotFoundException (404), ServiceQuotaExceededException (client, httpError 400), TooManyRequestsException (429), InternalErrorException (server, 500, defaulted). GetProvisionedLimit input {LimitDefinition required}, output {Limit: LimitType required}; LimitType carries LimitDefinition, ProvisionedLimitValue and FreeLimitValue (required integers, RPS). The no-change rule itself is NOT modeled, so for this condition this is recorded behavior only: the recording asserts that a RequestedLimitValue equal to the ProvisionedLimitValue currently in force for that LimitDefinition is REFUSED with HTTP 400, Error.Code 'InvalidParameterException' and Error.Message 'Requested value is the same as the current provisioned limit'. That message is ENTIRELY fixed text: it interpolates no category, no LimitDefinition, no integer and no ceiling, so no part of it is taken from the request or from state. The recording further asserts that after such a refusal GetProvisionedLimit still reports the unchanged integer, and that a value above the account's Service Quotas ceiling is refused with Error.Code 'ServiceQuotaExceededException' whose message's variable parts are the requested value and the ceiling, both taken from the request and from account state.

Emulator: the call succeeds. update_provisioned_limit(LimitDefinition={'LimitClass': 'API_CATEGORY', 'Attributes': {'Category': 'UserCreation'}}, RequestedLimitValue=<the value GetProvisionedLimit just reported as ProvisionedLimitValue>) returns HTTP 200 with a Limit echoing that same integer; no InvalidParameterException is raised. The check fails at its no-op assertion with AssertionError: "UpdateProvisionedLimit accepted RequestedLimitValue=50 even though it already equals the current ProvisionedLimitValue -- real AWS rejects this as a no-op" (50 is this run's published value, template fill only, not part of the requirement). So the same-value gate is not applied on this path at all.

Why: a client relying on AWS's behavior uses the InvalidParameterException no-op refusal as the signal that its requested rate is already in force — a reconciler or IaC convergence loop treats the refusal as 'already converged, nothing to do' and treats a 200 as 'a change was applied'. Against the emulator every repeated apply reads as a fresh successful change, so convergence loops never settle, change-tracking and audit records show mutations that did not happen, and any client asserting on the documented refusal class sees a success it must not see. Because the emulator's accept path is now unconditional, the distinction between 'no limit provisioned yet for this category, value equals the free/default rate' (accept 200) and 'this category already has that value provisioned' (refuse 400) is lost in the permissive direction.

Fix: the accept/refuse gate in the UpdateProvisionedLimit handler of the cognito-idp service crate and the account-level provisioned-limit state it compares against. Restore the same-value no-op refusal — HTTP 400, Error.Code 'InvalidParameterException', Error.Message exactly 'Requested value is the same as the current provisioned limit' (whole sentence fixed text), with no change to stored state — keyed on the ProvisionedLimitValue actually in force for the requested LimitDefinition, while keeping the initial provisioning write (no limit provisioned yet for that category) accepted with HTTP 200 and a complete LimitType whose ProvisionedLimitValue is the exact integer sent. Do NOT satisfy this by refusing both: open issue 20261209T003740Z-cognito-idp-reopens-cognito-idp-updateprovisionedlimit-again-refuses-the-in.md (and fixed issues 20261208T152902Z, 20261206T224324Z, 20261204T113640Z) record that direction as its own defect, and that open issue names this very check as the regression guard it must not break; the two directions must hold simultaneously. Fixed issues 20261205T181516Z and 20261119T040922Z filed this same permissive direction before, so the gate has oscillated and needs a single condition that satisfies both checks.

Traces (check ids): cognito-idp.provisioned-limit-numeric-precision-preserved.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout: 1194/1303 passed (91.6%), 92 mismatched, 17 errored, 0 skipped, 0 unloadable. cognito-idp 934/1003 (93%), 69 failed. Of the 109 failing checks in the run, 108 are marked OWNED by an open issue or ALREADY FILED; this is the single unowned emulator divergence.

### cognito-idp
#### [mismatch] cognito-idp.provisioned-limit-numeric-precision-preserved
```
File "run.py", line 461, in <lambda>
  body = calls.in_phase(calls.BODY, lambda: fn(ctx))
File "check_cognito_idp_provisioned_limit_numeric_precision_preserved.py", line 42, in run
  raise AssertionError(
AssertionError: UpdateProvisionedLimit accepted RequestedLimitValue=50 even though it already equals the current ProvisionedLimitValue -- real AWS rejects this as a no-op
```

What the check does, from its source as replayed:
  LIMIT = {'LimitClass': 'API_CATEGORY', 'Attributes': {'Category': 'UserCreation'}}
  before = idp.get_provisioned_limit(LimitDefinition=LIMIT)['Limit']
  default_value = before['FreeLimitValue']; original = before.get('ProvisionedLimitValue')
  if original == default_value:
      try: idp.update_provisioned_limit(LimitDefinition=LIMIT, RequestedLimitValue=default_value)
      except idp.exceptions.InvalidParameterException as exc:
          assert exc.response['Error']['Message'] == 'Requested value is the same as the current provisioned limit'
      else: FAIL   # <-- taken here

Expected (AWS, as the recording asserts): HTTP 400, Error.Code 'InvalidParameterException' (and the matching x-amzn-errortype / $.__type), Error.Message 'Requested value is the same as the current provisioned limit'; GetProvisionedLimit afterwards still reports the same exact integer.
Observed (emulator): HTTP 200 with a Limit whose ProvisionedLimitValue equals the integer sent; no error is raised.

Message decomposition: 'Requested value is the same as the current provisioned limit' is entirely FIXED text — no category, LimitDefinition, integer or ceiling is interpolated, so nothing in it comes from the request or from emulator state. The divergence is that the refusal is not served at all for this request class, not its wording.

Value provenance: 'UserCreation' is the API_CATEGORY category the check selects; 50 is whatever this run's GetProvisionedLimit published as ProvisionedLimitValue/FreeLimitValue and is template fill, not part of the requirement. No host, port, generated name or id, timestamp or request id is part of this finding.

Discriminating evidence: the sibling check cognito-idp.update-provisioned-limit-out-of-range-value-rejected — which open issue 20261209T003740Z-cognito-idp-reopens-cognito-idp-updateprovisionedlimit-again-refuses-the-in.md was filed for, because the same-value gate refused its positive control — does NOT appear in this run's failing list. So the gate that previously fired unconditionally has been dropped rather than narrowed: the refusal direction is now absent on the path this check takes. That open issue lists this check explicitly as a regression guard that must keep passing, which it no longer does.

Smithy citations used (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json):
  UpdateProvisionedLimit input {LimitDefinition: LimitDefinitionType required, RequestedLimitValue: IntegerType required default 0}; output {Limit: LimitType required}; errors InvalidParameterException(client,400), NotAuthorizedException(403), ResourceNotFoundException(404), ServiceQuotaExceededException(client,400), TooManyRequestsException(429), InternalErrorException(server,500,defaulted).
  GetProvisionedLimit input {LimitDefinition required}; output {Limit required}; LimitType {LimitDefinition, ProvisionedLimitValue, FreeLimitValue}.
  The no-change rule is not modeled — recorded behavior only.

## Steps to Reproduce
0. Clone this checkout, boot the emulator built from it and replay the behavioral check id in trace_ids:
     cognito-idp.provisioned-limit-numeric-precision-preserved
   It must pass before this issue is submitted as fixed.

1. Minimal reproduction (the provisioned limit is an account-level singleton, so no other setup is needed):
     import boto3
     idp = boto3.client('cognito-idp', endpoint_url=<emulator endpoint>)
     d = {'LimitClass': 'API_CATEGORY', 'Attributes': {'Category': 'UserCreation'}}
     cur = idp.get_provisioned_limit(LimitDefinition=d)['Limit']
     v = cur['ProvisionedLimitValue']          # the value currently in force
     idp.update_provisioned_limit(LimitDefinition=d, RequestedLimitValue=v)
   Expected (AWS, as recorded): HTTP 400, Error.Code 'InvalidParameterException', Error.Message 'Requested value is the same as the current provisioned limit', and GetProvisionedLimit afterwards still reporting v unchanged.
   Observed: HTTP 200 with Limit.ProvisionedLimitValue == v and no error.

2. Regression guards that must keep holding together with the fix:
   - cognito-idp.update-provisioned-limit-out-of-range-value-rejected must keep passing: the INITIAL provisioning write for a category with no provisioned limit yet, whose requested value equals the published free/default rate, must still be ACCEPTED 200 with a complete LimitType (LimitDefinition as sent, ProvisionedLimitValue == the integer sent, FreeLimitValue for the category, exact integers), so the ceiling refusal after it stays reachable;
   - a RequestedLimitValue above the account's Service Quotas ceiling must still be refused HTTP 400 Error.Code 'ServiceQuotaExceededException', naming the requested value and the ceiling, leaving the value in force unchanged;
   - a DIFFERENT in-range value must still be accepted 200 and round-trip through GetProvisionedLimit as the exact integer;
   - an unknown API_CATEGORY Attributes.Category must still answer InvalidParameterException;
   - every refused UpdateProvisionedLimit must leave GetProvisionedLimit's report untouched.

3. Re-replay the full behavioral suite and confirm cognito-idp.provisioned-limit-numeric-precision-preserved passes and no previously passing cognito-idp provisioned-limit check regresses.
