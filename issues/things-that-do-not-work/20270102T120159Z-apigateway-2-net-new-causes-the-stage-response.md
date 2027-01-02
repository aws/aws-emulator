Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.flush-caches-bypass-ttl apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.flush-caches-bypass-ttl|_poll_for_stable_id#30|AssertionError|raise AssertionError(
Issue-Key: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected|_refused#14|Timeout|time.sleep(3)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a

# apigateway: 2 net-new causes — the stage response cache never becomes observable (FlushStageCache scenario reaches no verdict), and a TLS 1.3-only securityPolicy REST API neither serves TLS 1.3 nor refuses TLS 1.2 (cut at the 60 s ceiling)

> _Note: this issue was identified against the code base at commit `e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
FlushStageCache

## Description
Two net-new root causes in the apigateway emulator, both on the REST data plane behind a stage-level configuration knob. Neither is covered by any open issue (the nearest, 20261121T160140Z-apigateway-a-cloudformation-provisioned-usage-plan-never-meters.md, is about usage-plan metering, not caching or security policy).

Cause 1 of 2: a stage with cacheClusterEnabled + per-method caching never becomes observable, so FlushStageCache's contract cannot be exercised.
Failing check id: apigateway.flush-caches-bypass-ttl
AWS: FlushStageCache is modeled as DELETE /restapis/{restApiId}/stages/{stageName}/cache/data with success code 202 and errors BadRequestException(400)/ConflictException(409)/LimitExceededException(429)/NotFoundException(404)/TooManyRequestsException(429)/UnauthorizedException(401); FlushStageAuthorizersCache is the same shape on .../cache/authorizers, also 202. CacheClusterStatus is the enum CREATE_IN_PROGRESS | AVAILABLE | DELETE_IN_PROGRESS | NOT_AVAILABLE | FLUSH_IN_PROGRESS. On real AWS a stage created with cacheClusterEnabled=true and cacheClusterSize 0.5 settles to cacheClusterStatus AVAILABLE, and after UpdateStage turns on /~1items/GET/caching/enabled with ttlInSeconds 300 the data plane serves repeated GETs of that method from the cache — consecutive responses carry one identical body (the same $context.requestId minted by the single backend invocation) for the whole TTL, and FlushStageCache invalidates that entry while the TTL is still live so the next GETs reach the backend again and settle on a FRESH id; flushing the authorizer cache is an independent operation that leaves cacheClusterStatus AVAILABLE.
Emulator: the check dies in its POSITIVE CONTROL, before FlushStageCache is ever called, with `AssertionError: the cache never settled on one response for 5 consecutive GETs within 1s; last ids ['263eccf1-6b5a-43a8-9525-07a5df6d142b']`. The 'within 1s' bound and the single-element id history are the diagnosis: the poll budget had already been cut to its 1.0 s floor, i.e. the preceding phases — the first data-plane GET of the uncached HTTP_PROXY backend and the poll of GetStage.cacheClusterStatus up to AVAILABLE — consumed essentially the entire check budget, so exactly one cached GET could be issued and no run of consecutive identical responses could ever be observed. The stage's response cache is therefore never demonstrated to serve anything, and the flush semantics (202 accept, asynchronous invalidation inside a live 300 s TTL, cacheClusterStatus settling back to AVAILABLE, FlushStageAuthorizersCache being accepted back-to-back without disturbing the response cache cluster) are all unreached.
Why: a client that enables stage caching gets no caching and no timely AVAILABLE status. Code that relies on FlushStageCache to make a configuration change visible (the standard deploy-then-flush pattern) cannot tell a flushed cache from a cache that never existed; code that relies on caching to shield a backend sees every request hit the backend.
Fix: the apigateway stage handler's cache-cluster state machine (cacheClusterStatus must reach AVAILABLE promptly after CreateStage with cacheClusterEnabled, rather than lingering), and the REST data-plane integration path, which must honour the per-method caching/enabled + caching/ttlInSeconds method settings and must expose FlushStageCache / FlushStageAuthorizersCache as 202-accepted invalidations of two independent caches.
Traces: apigateway.flush-caches-bypass-ttl.

Cause 2 of 2: a REST API created with a TLS 1.3-only securityPolicy reaches no verdict at all — the scenario is killed at the replay ceiling.
Failing check id: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
AWS: CreateRestApi accepts the member `securityPolicy` (enum SecurityPolicy, whose values include SecurityPolicy_TLS13_1_3_2025_09, TLS_1_0, TLS_1_2, ...) and `endpointAccessMode` (enum EndpointAccessMode, value BASIC used here); the RestApi output echoes both back, and GetRestApi must report the stored securityPolicy. The behaviour the policy names is enforced at the stage's TLS front door: a REGIONAL stage under SecurityPolicy_TLS13_1_3_2025_09 completes a handshake with a TLS 1.3-only client and serves the signed request (200, the MOCK integration's body), and REFUSES a TLS 1.2-only client at the TLS layer — an SSL alert, not a reset and not a timeout, and not an HTTP answer — while an API left on the default policy still serves a TLS 1.2-only client. Recorded behavior only for the exact alert description.
Emulator: `Check timed out after 60.0s`. The check reaches no verdict: nothing is observed about whether GetRestApi echoes securityPolicy, whether the TLS 1.3-only client is served 200, or whether the TLS 1.2-only client is refused with a TLS alert. The scenario hangs, so either the default-policy stage never serves a signed TLS 1.2 GET 200 (its _served poll is bounded at 420 s and never satisfied) or the strict stage never serves TLS 1.3 — in both cases the securityPolicy contract is unserved.
Why: securityPolicy is a security control. A client that pins a REST API to a TLS 1.3-only policy and then verifies that downlevel clients are turned away gets no enforcement and, worse, no answer at all — a deployment gate built on this probe hangs instead of passing or failing.
Fix: the REST data plane's TLS listener for a stage (it must derive its minimum/maximum protocol version from the API's securityPolicy and abort a non-conforming handshake with a TLS alert) and the CreateRestApi/GetRestApi handler's persistence and echo of securityPolicy/endpointAccessMode.
Traces: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected.

## Evidence
Cause 1 — apigateway.flush-caches-bypass-ttl
Expected: GetStage reports cacheClusterStatus AVAILABLE for a stage created with cacheClusterEnabled=true/cacheClusterSize 0.5; with /~1items/GET/caching/enabled=true and ttlInSeconds=300, five consecutive GETs of the stage's /items return one identical body (one $context.requestId from a single backend invocation); FlushStageCache answers 202 and, while that 300 s TTL is still live, the following GETs settle on a different id; cacheClusterStatus returns to AVAILABLE; FlushStageAuthorizersCache answers 202 twice back-to-back and leaves cacheClusterStatus AVAILABLE.
Actual (replay):
  File "check_apigateway_flush_caches_bypass_ttl.py", line 117, in run
    cached_id, cached_since = _poll_for_stable_id(
  File "check_apigateway_flush_caches_bypass_ttl.py", line 246, in _poll_for_stable_id
    raise AssertionError(
  AssertionError: the cache never settled on one response for 5 consecutive GETs within 1s; last ids ['263eccf1-6b5a-43a8-9525-07a5df6d142b']
The budget for the caching observation had been squeezed to its 1.0 s floor by the earlier cache-cluster-provisioning/first-serve phases, so only one GET was made and FlushStageCache was never called. (The id in the message is one run's value, not a requirement.)

Cause 2 — apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
Expected: GetRestApi(restApiId=<strict api>) reports securityPolicy == "SecurityPolicy_TLS13_1_3_2025_09"; a SigV4-signed GET over a TLS-1.3-pinned client returns negotiated version "TLSv1.3" with status 200 and the MOCK body; the same GET over a TLS-1.2-pinned client raises ssl.SSLError (a TLS alert, no HTTP response); the default-policy API serves the TLS-1.2-pinned client "TLSv1.2" 200.
Actual (replay): Check timed out after 60.0s — no verdict; the emulator answered none of the above within the replay budget.

## Steps to Reproduce
Cause 1: create a REGIONAL REST API with a MOCK GET that returns {"reqId": "$context.requestId"}, deploy it to a stage, and create a second REGIONAL REST API whose GET /items is an HTTP_PROXY to that backend stage URL. CreateStage the front API with cacheClusterEnabled=True, cacheClusterSize="0.5"; poll GetStage until cacheClusterStatus is AVAILABLE; UpdateStage with patchOperations replacing /~1items/GET/caching/enabled=true and /~1items/GET/caching/ttlInSeconds=300. Then GET <invoke-url>/items repeatedly: five consecutive responses must carry one identical reqId. Call FlushStageCache(restApiId, stageName) — expect HTTP 202 — and GET again: the responses must settle on a NEW reqId while the 300 s TTL is still live. Finally call FlushStageAuthorizersCache twice back-to-back (202 each) and re-read GetStage.cacheClusterStatus (must still be AVAILABLE). Replay: behavioral check apigateway.flush-caches-bypass-ttl.

Cause 2: CreateRestApi(name=..., endpointConfiguration={"types":["REGIONAL"]}) once with no securityPolicy and once with securityPolicy="SecurityPolicy_TLS13_1_3_2025_09", endpointAccessMode="BASIC"; on each put an AWS_IAM MOCK GET / returning a JSON body and CreateDeployment to a stage. Read GetRestApi on the strict API and check securityPolicy is echoed. Then issue a SigV4-signed (service execute-api) GET of each stage's / over an ssl context pinned with minimum_version == maximum_version: TLSv1_2 against the default API (expect TLSv1.2 / 200 / the body), TLSv1_3 against the strict API (expect TLSv1.3 / 200 / the body), TLSv1_2 against the strict API (expect ssl.SSLError — a TLS alert, not a reset/timeout and not an HTTP status), then TLSv1_3 against the strict API again (expect TLSv1.3 / 200, proving the refusal was the version's and not an outage). Replay: behavioral check apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected.
