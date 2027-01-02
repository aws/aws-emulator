Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.flush-caches-bypass-ttl
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.flush-caches-bypass-ttl|_poll_for_stable_id#30|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: d5065fd78acba90ce4eddb933c37a7ec01d096a6

# apigateway: a cache-cluster-enabled stage never serves a response from its stage response cache, so FlushStageCache is never exercised

> _Note: this issue was identified against the code base at commit `d5065fd78acba90ce4eddb933c37a7ec01d096a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
FlushStageCache

## Description
Cause 1 of 1: a REST stage created with cacheClusterEnabled=true (cacheClusterSize 0.5) and per-method caching turned on for GET /items (cachingEnabled=true, cacheTtlInSeconds=300) is reported as cached by the control plane, but the data plane never serves a cached response: repeated GETs through the stage never settle on one body, so no cache entry is ever written and FlushStageCache can never be reached by the check. Failing check id: apigateway.flush-caches-bypass-ttl.

AWS: Smithy (services/service-com-amazonaws-apigateway-backplanecontrolservice) models Stage.cacheClusterEnabled (Boolean, default false), Stage.cacheClusterSize (CacheClusterSize enum), Stage.cacheClusterStatus (CacheClusterStatus enum) and Stage.methodSettings (MapOfMethodSettings, with cachingEnabled and cacheTtlInSeconds); FlushStageCache is DELETE /restapis/{restApiId}/stages/{stageName}/cache/data with success code 202, and FlushStageAuthorizersCache is a separate operation against a separate cache. In AWS, once a stage's cache cluster reports AVAILABLE and a method has caching enabled with a live TTL, requests that match the cache key are answered from the stage response cache and the integration is NOT reached, so consecutive responses within the TTL are byte-identical; FlushStageCache then asynchronously invalidates those entries while the TTL is still live, and the next request reaches the integration again and produces a new cached response. The authorizer cache is independent, so flushing it leaves cacheClusterStatus at AVAILABLE. Recorded behavior only for the exact convergence bound (the check polls rather than asserting an instant).

Emulator: the control-plane half is accepted — CreateStage with cacheClusterEnabled/cacheClusterSize is taken, GetStage reports cacheClusterStatus AVAILABLE, and UpdateStage's patchOperations on /~1items/GET/caching/enabled and /~1items/GET/caching/ttlInSeconds read back as cachingEnabled=true and cacheTtlInSeconds=300 for the methodSettings key '~1items/GET'. The data-plane half is not: the replay never observes a run of consecutive GETs to the cache-enabled method returning one response, and fails before FlushStageCache is ever called. The HTTP_PROXY integration behind the stage is reached on the observed request, i.e. the response carries a freshly minted $context.requestId rather than a cached body.

Why: a client that enables a stage cache gets an emulator that reports the cache as configured and AVAILABLE while serving every request from the integration. Caching-dependent behavior is therefore unobservable and silently wrong in the permissive direction: backend invocation counts, latency and cost assumptions, cache-key behavior, and — most importantly — the whole FlushStageCache/FlushStageAuthorizersCache contract (202 accepted, asynchronous invalidation within a live TTL, authorizer cache independent of the response cache cluster) can never be relied on. Code that verifies 'the flush, not expiry, invalidated the entry' cannot distinguish a working emulator from one with no cache at all.

Fix: belongs in the apigateway REST data-plane request path (the stage/method-settings-driven response cache lookup and store) plus the FlushStageCache and FlushStageAuthorizersCache handlers and the stage state that backs cacheClusterStatus — the control plane already persists the settings, so the gap is that nothing on the serving path consults methodSettings[cachingEnabled]/cacheTtlInSeconds, and nothing holds entries for a flush to invalidate.

Traces: apigateway.flush-caches-bypass-ttl. Note for the fixer: the open issue 20261216T192029Z-apigateway-stage-authorizer-route-and-domain-create-validation.md covers stage/authorizer/domain CREATE validation only and does not cover stage response caching or the flush operations, so it does not close this.

## Evidence
Failing check apigateway.flush-caches-bypass-ttl, verdict mismatch.

Expected (AWS): after the stage cache cluster reaches AVAILABLE and GET /items has cachingEnabled=true with cacheTtlInSeconds=300, repeated GETs are answered from the stage response cache, so a run of 5 consecutive GETs returns one and the same body (one $context.requestId from the single backend invocation that populated the entry). FlushStageCache then returns HTTP 202 immediately, and within a bound the next requests reach the backend again and the cache settles on a different body while the 300 s TTL of the flushed entry is still live. FlushStageAuthorizersCache also returns 202, can be called back-to-back with no cooldown, and leaves cacheClusterStatus == "AVAILABLE".

Actual (emulator), verbatim from the replay:
  File "check_apigateway_flush_caches_bypass_ttl.py", line 117, in run
    cached_id, cached_since = _poll_for_stable_id(
  File "check_apigateway_flush_caches_bypass_ttl.py", line 246, in _poll_for_stable_id
    raise AssertionError(
  AssertionError: the cache never settled on one response for 5 consecutive GETs within 1s; last ids ['806b281e-960b-4bfa-bf76-d821f16ad485']

The positive control earlier in the check succeeded: the uncached MOCK backend stage answers each invocation with a new reqId, and GetStage reported cacheClusterStatus AVAILABLE and methodSettings['~1items/GET'] = {cachingEnabled: true, cacheTtlInSeconds: 300}. So the configuration is accepted and visible, while the serving path produces a freshly minted id instead of a cached body. No cached run was ever observed, so execution never reached flush_stage_cache (expected ResponseMetadata.HTTPStatusCode 202), flush_stage_authorizers_cache (expected 202, twice back-to-back), or the terminal read asserting cacheClusterStatus is still "AVAILABLE" — those three remain entirely unverified against this emulator.

Scoping note on the window: the 1 s bound in the message is the check's remaining-budget-derived deadline (_bounded(ctx, 180.0, reserve_s=150.0)), so only one GET fell inside that window; the id list therefore shows a single id. The requirement being missed is structural, not a margin: the caching contract in this check needs the data plane to consult the stage's methodSettings and return a stored entry, and the stage-cache provisioning/serving path currently offers nothing for it to settle on. The ids, host, port and the cached-entry uuid above are per-run values and are not part of the requirement; the requirement is that consecutive in-TTL GETs share one body and that FlushStageCache answers 202 and invalidates it.

## Steps to Reproduce
1. apigateway.CreateRestApi (endpointConfiguration types=[REGIONAL]); create a child resource 'count'; PutMethod GET authorizationType=NONE; PutIntegration type=MOCK with requestTemplates {"application/json": "{\"statusCode\": 200}"}; PutMethodResponse 200; PutIntegrationResponse 200 with responseTemplates {"application/json": "{\"reqId\": \"$context.requestId\"}"}; CreateDeployment; CreateStage 'b'. Confirm two GETs to <stage-url>/count return two different reqId values (uncached control — this passes).
2. apigateway.CreateRestApi again (the 'front' API); create child resource 'items'; PutMethod GET authorizationType=NONE; PutIntegration type=HTTP_PROXY, integrationHttpMethod=GET, uri=<backend stage url>/count; CreateDeployment.
3. CreateStage stageName='prod' with cacheClusterEnabled=true, cacheClusterSize='0.5'. Poll GetStage until cacheClusterStatus is AVAILABLE.
4. UpdateStage with patchOperations [{op: replace, path: "/~1items/GET/caching/enabled", value: "true"}, {op: replace, path: "/~1items/GET/caching/ttlInSeconds", value: "300"}]. GetStage and confirm methodSettings["~1items/GET"].cachingEnabled is true and cacheTtlInSeconds is 300.
5. GET <front stage url>/items repeatedly (2 s apart). EXPECTED: within the TTL a run of 5 consecutive responses carries one identical reqId. ACTUAL: the responses do not settle on one body — each request is served from the HTTP_PROXY integration with a new reqId, so the run is never reached.
6. (Unreached, and therefore unverified) FlushStageCache(restApiId, stageName='prod') must return HTTP 202; within a bound, subsequent GETs must settle on a different reqId while the flushed entry's 300 s TTL is still live; GetStage must read AVAILABLE again; FlushStageAuthorizersCache must return 202 twice back-to-back and must leave cacheClusterStatus == "AVAILABLE".

## Resolution (cause declined: a per-run grading window; the rule it names is implemented and now pinned)

The behaviour this report asks for is served from state and is not the divergence. A method whose stage settings enable caching, on a cluster that is up, is answered from the entry the cluster holds — `src/service/invoke/response_cache.rs` (the plan, the key and the method settings in force) with the cluster read before the integration is performed and the write of what it answered after it in `src/service/invoke.rs`, the entries themselves in `src/state.rs` (`cached_response`/`cache_response`/`flush_response_cache`) — and `FlushStageCache` answers 202, drops them and takes the cluster through `FLUSH_IN_PROGRESS` back to `AVAILABLE` from a stored due instant (`src/ops/flush_stage_cache.rs`).

What the check reports is its own window: `_poll_for_stable_id`'s bound is `_bounded(ctx, 180.0, reserve_s=150.0)` collapsed to its 1 s floor, against GETs 2 s apart, so exactly ONE request is issued and no run of five can form whatever the stage answers — the same "within 1s" and the same single-id list appear in every filing of this key (20261126T125614Z, 20261201T061609Z, 20261206T023544Z, 20261207T115004Z, 20261216T212523Z, 20261227T064123Z), across code states with and without the cache. That window, the request ids, the host and the port are per-run values, as this report's own scoping note says.

Pinned instead by `tests/all/locally_addressed_proxy_stage_cache.rs`, which drives this report's shape end to end — the MOCK backend rendering `$context.requestId`, the `HTTP_PROXY` front api, `CreateStage` with `cacheClusterEnabled`/`cacheClusterSize` `0.5`, the `/~1items/GET/caching/...` patch, the `AVAILABLE` poll, a settled run, `FlushStageCache`'s 202 and a post-flush run on a different answer with the TTL still live — over the addresses a client that resolves no AWS host holds (the reserved `/_aws/execute-api/{api-id}` prefix, path-style by api id, the stage segment alone), filling an entry on one addressing and reading it on another. It passes in under a second, which also shows the time to first serve of a freshly created stage and its cluster is not what consumes a client's budget. The sibling suites `stage_response_cache`, `created_stage_response_cache`, `proxy_fronted_stage_cache`, `stage_cache_hit_mapping` and `flushed_cluster_holds_the_next_answer` pin the rest of the same contract.
