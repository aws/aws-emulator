Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.deploy-domain-cfn-presigned-url-works sagemaker.presigned-domain-url-expires-after-ttl
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.deploy-domain-cfn-presigned-url-works|_fetch_final_url#27|EgressRefused|with urllib.request.urlopen(req, timeout=timeout) as resp:
Issue-Key: sagemaker.presigned-domain-url-expires-after-ttl|_is_authenticated#11|EgressRefused|with opener.open(req, timeout=timeout) as resp:
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: ab1480bb7730cfc1d3555d2ad4cb34b5100f1186

# sagemaker: CreatePresignedDomainUrl's AuthorizedUrl is minted on a Studio-zone host the emulator neither claims nor serves (d-<id>.studio.<region>.localhost), so following a presigned domain URL reaches no address at all

> _Note: this issue was identified against the code base at commit `ab1480bb7730cfc1d3555d2ad4cb34b5100f1186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePresignedDomainUrl

## Description
ONE net-new root cause, grounded in two failing checks the suite report lists under `### sagemaker` that the report marked neither ALREADY FILED nor OWNED by an open issue.

=== Cause 1 of 1: the AuthorizedUrl CreatePresignedDomainUrl mints is published on a per-domain Studio host that is not an address the emulator serves, so every fetch of a presigned domain URL is refused before it reaches any handler ===
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models only the shape — CreatePresignedDomainUrl input = DomainId (required, @length 0..63, @pattern ^d-(-*[a-z0-9]){1,61}$), UserProfileName (required, @length 0..63), SessionExpirationDurationInSeconds (@range 1800..43200), ExpiresInSeconds (@range 5..300), SpaceName, LandingUri; output = AuthorizedUrl (PresignedDomainUrl) only; the only modelled error is ResourceNotFound (HTTP 400). The model says nothing about the address or the redirect target, so the rest is recorded behavior only: the AuthorizedUrl is minted in the domain's own Studio zone — a host of three or more DNS labels whose trailing labels are that zone's — and that host is REACHABLE: fetching the URL inside the ExpiresInSeconds window is answered (status < 400) and the redirect chain ends on a host in that same zone (an authenticated Studio session), while after the window has elapsed the same fetch stops authenticating. The requirement is the shape of the published host AND that the publisher actually serves it; the concrete host, port, domain id, user profile name and token of any one run fill that template and are no part of it.
Emulator: CreatePresignedDomainUrl answers HTTP 200 with an AuthorizedUrl whose host is a per-domain Studio-zone name the emulator does not claim — `d-<domain-id>.studio.<region>.localhost` — and the harness cannot route it at all: `CapabilityNotOffered: the target serves no address for d-9f3ff4fbca4e.studio.us-west-2.localhost` / `simparity.egress.EgressRefused: egress refused: 'd-9f3ff4fbca4e.studio.us-west-2.localhost' is not the endpoint under test (127.0.0.1); ... If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on`. The same refusal occurs for the TTL check's URL (`d-3dc01f8e1ce0.studio.us-west-2.localhost`). The host labels, the domain ids and the region in those strings are this run's values; the defect is that the announced host is not an address the emulator offers. Note the ADDRESS SHAPE has changed since open issue 20261226T160419Z-sagemaker-a-freshly-minted-createpresigneddomainurl-authorizedurl-is-served.md (which records the earlier form, the bare endpoint host with `/_aws/sagemaker/domain/<id>/studio` in the path, answered 200) and since open issue 20261127T083948Z-sagemaker-2-net-new-causes-the-studio-domain.md (its Cause 2, the same mechanism for deploy-domain-cfn-presigned-url-works): the URL now carries a Studio zone but is unreachable, so neither issue's recorded replay key matches and the report marked neither check OWNED. Fixed issue 20261231T162710Z-sagemaker-4-net-new-causes-describe-responses-publish.md (its Cause 4) required exactly "a host of the domain's Studio zone the emulator also claims and serves"; only the first half of that is now true for this operation.
Why: a client that does what the operation exists for — hand the AuthorizedUrl to a browser and land in that domain's Studio — reaches no address at all: the name does not resolve to, and is not served by, the emulator, so the hand-off fails with a connection/resolution error rather than an HTTP response. Nothing downstream can be observed either: whether the session authenticates, whether the chain's last hop stays in the Studio zone, and whether the URL stops authenticating after ExpiresInSeconds can none of them be graded while the published host answers nothing. Every client keyed on the published host (a per-domain allowlist, a cookie/origin or CSP scope, a proxy or browser-automation step) is wedged.
Fix: the Studio-address publisher and the listener that must answer on it — `crate::state::presigned_session_url` / `crate::state::studio_domain_url` (src/state/domain.rs, src/state/user_profile.rs) as consumed at src/ops/create_presigned_domain_url.rs, together with src/service/presigned_session.rs and src/service/studio_landing.rs: the emulator must claim and serve the per-domain Studio host it mints (so the harness can route it), and following a fresh AuthorizedUrl must be answered with status < 400 on a host in that same zone, with the ExpiresInSeconds window then ending that authentication.
Traces: sagemaker.deploy-domain-cfn-presigned-url-works, sagemaker.presigned-domain-url-expires-after-ttl.

## Evidence
Verbatim from the behavioral suite report (580/644 passed; 31 mismatched, 33 errored), under the heading `### sagemaker`:

#### [mismatch] sagemaker.deploy-domain-cfn-presigned-url-works
  Error: CapabilityNotOffered: the target serves no address for d-9f3ff4fbca4e.studio.us-west-2.localhost
  File "egress.py", line 367, in _hook
  refuse(host, endpoint_host)
  File "egress.py", line 317, in refuse
  raise EgressRefused(
  simparity.egress.EgressRefused: egress refused: 'd-9f3ff4fbca4e.studio.us-west-2.localhost' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

#### [mismatch] sagemaker.presigned-domain-url-expires-after-ttl
  Error: CapabilityNotOffered: the target serves no address for d-3dc01f8e1ce0.studio.us-west-2.localhost
  File "egress.py", line 367, in _hook
  refuse(host, endpoint_host)
  File "egress.py", line 317, in refuse
  raise EgressRefused(
  simparity.egress.EgressRefused: egress refused: 'd-3dc01f8e1ce0.studio.us-west-2.localhost' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on

How the checks reach the URL (from the check bodies in the report): both build the fetch with `_routed_request(ctx, url, ...)`, i.e. `target, route = ctx.endpoint_route(url)` — an AWS-shaped host IS reachable from the runner when the emulator claims it — and then `urllib.request.urlopen(req)` following redirects (the TTL check additionally keeps a cookie jar). `ctx.endpoint_route` is what refuses here: the emulator offers no address for the host it put in the AuthorizedUrl, so the request is never sent and the emulator is never asked.

Expected: CreatePresignedDomainUrl returns an AuthorizedUrl on a host of the domain's Studio zone (three or more DNS labels) that the emulator claims and serves; fetching it while the ExpiresInSeconds window is open is answered with status < 400 and the chain's last hop shares every label after the first with the presigned host; after the window elapses the same fetch no longer authenticates.
Actual: the AuthorizedUrl host is `d-<domain-id>.studio.<region>.localhost`, an address the target serves nothing on, so the fetch is refused by the harness's egress gate (CapabilityNotOffered) and no HTTP exchange happens at all. The domain ids d-9f3ff4fbca4e / d-3dc01f8e1ce0, the region us-west-2 and the endpoint 127.0.0.1 are this run's values and no part of the requirement.
Smithy: CreatePresignedDomainUrl output = AuthorizedUrl (PresignedDomainUrl) only; errors = [ResourceNotFound, HTTP 400] only; ExpiresInSeconds @range 5..300, SessionExpirationDurationInSeconds @range 1800..43200 — the model describes neither the address nor the redirect target, hence "recorded behavior only" above.
Note: in both checks every assertion before the fetch passed — the Domain (via CloudFormation in the first check) and UserProfile reached InService and CreatePresignedDomainUrl itself answered 200 with an AuthorizedUrl carrying a query token — so only the reachability/shape of the published address diverges.

## Steps to Reproduce
Against the booted emulator with boto3/botocore pointed at it (region and account as the harness signs for):
1. Create an IAM role trusting sagemaker.amazonaws.com and attach AmazonSageMakerFullAccess; pick (or create) a VPC with one subnet.
2. CreateDomain(DomainName=<name>, AuthMode='IAM', DefaultUserSettings={'ExecutionRole': <role arn>}, VpcId=<vpc>, SubnetIds=[<subnet>]) — directly or through a CloudFormation stack of AWS::SageMaker::Domain + AWS::SageMaker::UserProfile — and poll DescribeDomain until Status='InService'.
3. CreateUserProfile(DomainId=<id>, UserProfileName=<user>) and poll DescribeUserProfile until Status='InService'.
4. CreatePresignedDomainUrl(DomainId=<id>, UserProfileName=<user>, ExpiresInSeconds=300) and note the host of the returned AuthorizedUrl.
   Expected: the host is in the domain's own Studio zone (three or more DNS labels) AND is an address the emulator claims/serves, so an HTTP client can reach it.
   Observed: the host is 'd-<DomainId>.studio.<region>.localhost', which the target serves no address for — the harness's egress gate refuses the fetch with 'CapabilityNotOffered: the target serves no address for d-<id>.studio.<region>.localhost' and no request is ever sent.
5. Fetch that AuthorizedUrl with a client that follows redirects and keeps cookies.
   Expected: status < 400 and the chain's final URL is on a host sharing every label after the first with the presigned host.
   Observed: the request cannot be made at all (step 4).
6. (Blocked by steps 4-5, recorded because it is what the TTL check grades next.) CreatePresignedDomainUrl(..., ExpiresInSeconds=5), sleep 5 s, then re-fetch for up to 20 s. Expected: it stops authenticating. Unobservable while the published host answers nothing.
