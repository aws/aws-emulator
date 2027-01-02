Issue-Source: trace-sweep-divergence
Issue-Trace: s3c-account-id-host-prefix-is-authorized-before-the-request
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3c-account-id-host-prefix-is-authorized-before-the-request s3c-access-point-name-validation-splits-into-two-identities
Issue-Shape-Id: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Key: s3control|GetAccessPoint|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|GetAccessPoint|4xx->2xx|status
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.AccountId
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: s3control|GetAccessPoint|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: s3control|GetAccessPoint|4xx->4xx|status
Issue-Key: s3control|ListAccessPoints|4xx->2xx|$.ErrorResponse
Issue-Key: s3control|ListAccessPoints|4xx->2xx|status
Issue-Key: s3control|CreateAccessPoint|4xx->4xx|$.ErrorResponse.Error.URI
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: 848de576f56859d5cbe18db8cc405ec1687cffdd

# s3control: the account-id host prefix is not authorized before the request, and error XML omits the /v20180820 URI prefix

> _Note: this issue was identified against the code base at commit `848de576f56859d5cbe18db8cc405ec1687cffdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAccessPoint

## Description
This bundle has 4 causes; all four must be closed.

The s3control front door now delivers host-prefixed requests (the '{AccountId}.' prefix reaches the handlers), but the account id it carries is never authorized: every account-scoped operation is executed against the emulator's single account store as though the request's account id were always the caller's own. Three of the four causes below are that missing pre-request authorization on different operations; the fourth is the s3control error document omitting the API-version segment of the request URI it must echo.

Cause 1 of 4: GetAccessPoint on an EXISTING access point with an account id the caller is not authorized for is served normally instead of being denied (fixture s3c-account-id-host-prefix-is-authorized-before-the-request, step task#4).
AWS: Smithy (com.amazonaws.s3control#AWSS3ControlServiceV20180820, restXml): GetAccessPoint is GET /v20180820/accesspoint/{Name} with endpoint.hostPrefix "{AccountId}."; AccountId is @required, @httpHeader("x-amz-account-id") and @hostLabel with pattern ^\d{12}$. AWS authorizes that account id BEFORE it looks at the addressed resource: a request whose account id is not one the signing identity may act for is refused with HTTP 403 and the S3 Control error document <Error><Code>AccessDenied</Code><Message>Access Denied</Message><AccountId>...</AccountId></Error> plus RequestId and HostId. The fixed text here is the code 'AccessDenied' and the message 'Access Denied'; the AccountId element is a variable part taken from the request's account id (the recording shows 000000000000), and RequestId/HostId are per-request values. Recorded response: 403 with exactly that Error body.
Emulator: answers HTTP 200 with the access point's GetAccessPointResult; no ErrorResponse at all ($.ErrorResponse: missing, got None).
Why: a client relying on AWS's behavior treats a successful GetAccessPoint as proof it is entitled to that account's access point. The emulator hands out another account's access-point configuration (bucket, network origin, VPC configuration, public-access-block) to an identity AWS would refuse, so cross-account isolation cannot be tested and code paths that expect to handle AccessDenied are never exercised.
Fix: s3control request authorization — the shared account-id resolution/authorization step that runs for every account-scoped operation, before the operation handler resolves the named resource. It must compare the request's resolved account id (host label + x-amz-account-id) against the caller's authorized account and, on mismatch, short-circuit with the 403 AccessDenied error document above.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#4.

Cause 2 of 4: the same unauthorized account id on a NON-EXISTENT access point leaks resource existence — the emulator answers the resource lookup instead of denying first (fixture s3c-account-id-host-prefix-is-authorized-before-the-request, step task#5).
AWS: same modeling as Cause 1. Because authorization happens before resource resolution, AWS answers 403 AccessDenied / 'Access Denied' with the AccountId element whether or not the named access point exists — it never reveals that the name is unknown. Recorded response: 403, Code 'AccessDenied', Message 'Access Denied', AccountId present.
Emulator: HTTP 404 with Code 'NoSuchAccessPoint' and Message 'The specified accesspoint does not exist', and no AccountId element ($.ErrorResponse.Error.AccountId: missing). Diverging status 404 vs 403, diverging code 'NoSuchAccessPoint' vs 'AccessDenied', diverging message 'The specified accesspoint does not exist' vs 'Access Denied'.
Why: the ordering is observable and security-relevant. A caller that is not entitled to the account can enumerate which access-point names exist there by distinguishing 404 NoSuchAccessPoint from 403 AccessDenied; clients and policy tests that branch on AccessDenied see a not-found instead and misreport the failure as a missing resource rather than a denial.
Fix: same component as Cause 1 — the authorization step must run ahead of the access-point lookup in the GetAccessPoint handler, so the 403 is produced without consulting state.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#5.

Cause 3 of 4: ListAccessPoints with an unauthorized account id lists that account's access points instead of denying (fixture s3c-account-id-host-prefix-is-authorized-before-the-request, step task#8).
AWS: Smithy: ListAccessPoints is GET /v20180820/accesspoint with the same endpoint.hostPrefix "{AccountId}." and the same @required/@hostLabel/@httpHeader AccountId. The account-id authorization precedes listing, so an unauthorized account id yields 403 with Code 'AccessDenied', Message 'Access Denied' and the AccountId element, not a list. Recorded response: 403 with that Error body.
Emulator: HTTP 200 with a populated AccessPointList and no ErrorResponse ($.ErrorResponse: missing, got None).
Why: the listing surface is the widest leak of the three — an identity AWS would refuse enumerates every access point in another account, including names, buckets and aliases. Any client using ListAccessPoints to decide what it may touch derives a wrong answer.
Fix: same component as Causes 1-2; the account-id authorization gate must cover the collection operations (ListAccessPoints and the other account-scoped list operations), not only item reads.
Traces: s3c-account-id-host-prefix-is-authorized-before-the-request#task#8.

Cause 4 of 4: the s3control error document's URI element omits the API-version segment of the request path (fixture s3c-access-point-name-validation-splits-into-two-identities, step task#4).
AWS: Smithy: CreateAccessPoint is PUT /v20180820/accesspoint/{Name} (Name @httpLabel, @length min 3 max 255). When the name is rejected, the S3 Control error document carries a <URI> element echoing the request's URI PATH as sent — i.e. the full path beginning at '/', '/v20180820/accesspoint/<Name>'. The fixed parts are the leading '/' and the modeled path prefix '/v20180820/accesspoint/'; the trailing segment is the Name from the request. Status and code are unaffected and match (both 400).
Emulator: emits $.ErrorResponse.Error.URI as 'accesspoint/<Name>' — the leading slash and the '/v20180820' version segment are dropped, so the value is a relative fragment rather than the request path.
Why: the URI element is how a client (or a log/correlation tool) identifies which request the error belongs to; a value that is neither the request path nor a resolvable URI breaks that correlation, and a client that re-derives the resource from Error.URI reconstructs a path the service does not serve.
Fix: the s3control error serializer — the routine that builds the ErrorResponse/Error document must populate URI from the unmodified request path (including the leading '/' and the '/v20180820' prefix), not from the route-relative remainder left after path matching.
Traces: s3c-access-point-name-validation-splits-into-two-identities#task#4.

Related open issues: the earlier s3control reports (e.g. 20261203T211401Z-s3control-createaccesspoint-and-every-account-scoped-operation-is.md and 20261116T222947Z-s3control-the-account-id-host-prefix-every-operation.md) concern the host prefix not being SERVED at all. These four causes are downstream of that and are distinct: the prefixed host is now reached, the account id it carries is simply not authorized, and none of those issues carries these fixture steps' replay keys.

## Evidence
Wire replay of simparity-wire-aws-v1 against the emulator built from this checkout: 546 steps, 535 passed, 11 mismatched, 4 divergence clusters — all four in service 's3control', all with empty stub_path and empty owned_by.

Cause 1 — fixture s3c-account-id-host-prefix-is-authorized-before-the-request, step task#4, operation GetAccessPoint, verdict mismatch:
  expected_status 403, actual_status 200
  detail: status: expected 403, got 200
          $.ErrorResponse: missing (expected {'Error': {'Code': 'AccessDenied', 'Message': 'Access Denied', 'AccountId': '000000000000'}, 'RequestId': ..., 'HostId': ...}, got None)
  (RequestId/HostId in the recording are per-request values and are not part of the requirement; the requirement is a 403 whose Error carries Code 'AccessDenied', Message 'Access Denied' and an AccountId element holding the request's 12-digit account id.)

Cause 2 — same fixture, step task#5, operation GetAccessPoint, verdict mismatch:
  expected_status 403, actual_status 404
  detail: status: expected 403, got 404
          $.ErrorResponse.Error.Code: value_mismatch (expected 'AccessDenied', got 'NoSuchAccessPoint')
          $.ErrorResponse.Error.Message: value_mismatch (expected 'Access Denied', got 'The specified accesspoint does not exist')
          $.ErrorResponse.Error.AccountId: missing (expected '000000000000', got None)

Cause 3 — same fixture, step task#8, operation ListAccessPoints, verdict mismatch:
  expected_status 403, actual_status 200
  detail: status: expected 403, got 200
          $.ErrorResponse: missing (expected {'Error': {'Code': 'AccessDenied', 'Message': 'Access Denied', 'AccountId': '000000000000'}, 'RequestId': ..., 'HostId': ...}, got None)

Cause 4 — fixture s3c-access-point-name-validation-splits-into-two-identities, step task#4, operation CreateAccessPoint, verdict mismatch:
  expected_status 400, actual_status 400 (status agrees)
  detail: $.ErrorResponse.Error.URI: value_mismatch (expected '/v20180820/accesspoint/<Name>', got 'accesspoint/<Name>')
  (the recorded Name is a generated probe name; the requirement is the path shape '/v20180820/accesspoint/' + the request's Name, not that literal name.)

Model evidence (smithy_query, com.amazonaws.s3control#AWSS3ControlServiceV20180820): GetAccessPoint GET /v20180820/accesspoint/{Name}, ListAccessPoints GET /v20180820/accesspoint, CreateAccessPoint PUT /v20180820/accesspoint/{Name}; each has endpoint.hostPrefix "{AccountId}." and an AccountId member that is @required + @httpHeader("x-amz-account-id") + @hostLabel with pattern ^\d{12}$.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout; confirm /__admin/health answers 200 and the s3control data listener accepts host-prefixed requests ('<12-digit account id>.<authority>').
2. Replay the wire corpus (replay_wire_corpus) and observe the four s3control divergence clusters listed under Evidence.
3. Causes 1-3: replay fixture s3c-account-id-host-prefix-is-authorized-before-the-request. At step task#4 a GetAccessPoint for an existing access point under an account id the caller is not authorized for must answer 403 with Error.Code 'AccessDenied', Error.Message 'Access Denied' and an AccountId element; the emulator answers 200 with the access point. At step task#5 the same call for a name that does not exist must still answer 403 AccessDenied (authorization precedes lookup); the emulator answers 404 NoSuchAccessPoint / 'The specified accesspoint does not exist'. At step task#8 ListAccessPoints under that account id must answer 403 AccessDenied; the emulator answers 200 with a populated AccessPointList.
4. Cause 4: replay fixture s3c-access-point-name-validation-splits-into-two-identities. At step task#4 CreateAccessPoint is rejected 400 (correct), but the error document's Error.URI is 'accesspoint/<Name>' instead of the request path '/v20180820/accesspoint/<Name>'.
5. After the fix, re-replay both fixtures: all four steps must pass — the three authorization steps returning 403 with the AccessDenied error document (including the AccountId element) and the CreateAccessPoint rejection returning Error.URI equal to the full request path.
