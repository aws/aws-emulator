Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.put-integration-cache-key-in-integration-request-form-stored-with-resource-namespace apigateway.put-integration-unmapped-integration-request-cache-key-rejected apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: api-gateway|PutIntegration|BadRequestException
Issue-Key: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected|_refused#14|Timeout|time.sleep(3)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486
Issue-Resolution: PARTIAL — cause 1, PutIntegration refusing a mapped `integration.request.*` cache key, is fixed (its replay key reports `fixed`); cause 2, the TLS-1.3-only `securityPolicy` at a REST API's stage address, stays still_failing and is blocked in the read-only core at `vendor/server/src/listeners.rs:192` (see "Resolution" below)

# apigateway: 2 causes — PutIntegration refuses a legal integration.request.* cache key, and the TLS 1.3-only security-policy scenario never completes

## Resolution — one cause fixed, one blocked in the core

* **Cause 1 (a legal `integration.request.{location}.{name}` cache key) — fixed.** A
  `cacheKeyParameters` entry is now read as the REQUEST PARAMETER it names, on either request of
  the hop: one the method declares (`method.request.{location}.{name}`) or one of the integration
  request this integration's own `requestParameters` map a value onto
  (`integration.request.{location}.{name}`), and only an entry that is a request parameter of
  neither is refused (`src/ops/put_integration.rs`:
  `names_a_cacheable_request_parameter`, reached from `validate_integration`, so the create, the
  `UpdateIntegration` patch and a definition import hold a record to the same rule). The data
  plane reads each entry from the same two sources, an integration request parameter through the
  mapping that feeds it (`src/service/invoke/response_cache.rs`:
  `cache_key_parameter_source`), so an accepted key really keys the stage's cache. Pinned by
  `tests/all/integration_request_cache_key_parameters.rs`.
* **Cause 2 (a TLS-1.3-only `securityPolicy` at the stage address) — NOT fixed, blocked in
  `vendor/`.** The control-plane half is already correct (`securityPolicy` is validated, stored and
  echoed by `src/ops/create_rest_api.rs`, `src/ops/get_rest_api.rs` and
  `src/ops/update_rest_api.rs`), and the replay still times out in its TLS-1.2 refusal poll. What
  cannot be built from a service crate is the TLS termination: a REST API's stage is reached on the
  emulator's own data port, whose rustls configuration is built in the read-only core by
  `Listeners::rustls_server_config` (`vendor/server/src/listeners.rs:192`, all that
  `Listeners::tls_upgrader` at line 244 lends out). It takes no minimum or maximum protocol
  version and exposes none per connection or per SNI name, so no service ever sees that handshake.
  The one way a service here binds TLS versions is a listener of its OWN whose `host:port` a MODEL
  MEMBER publishes for a client to dial (`DomainName$regionalDomainName` does that), and a REST API
  models no such member. **Required core change:** have the emulator's own data port take a minimum
  and maximum TLS protocol version a service can register per endpoint host (SNI), so the floor a
  stored `securityPolicy` states is applied to the handshake and a `ClientHello` offering no
  admitted version is refused with an alert. Nothing was changed for this cause: no refusal
  re-worded, no endpoint announced.

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegration

## Description
Two net-new root causes in apigateway. Each is independent; both must be closed before this issue is submitted.

Cause 1 of 2: PutIntegration refuses cacheKeyParameters written in the integration.request.<location>.<name> form, which is the form AWS accepts.
AWS: Smithy models PutIntegration.cacheKeyParameters as ListOfString with no constraint, and API Gateway's caching documentation (https://docs.aws.amazon.com/apigateway/latest/developerguide/api-gateway-caching.html) has a cache key name a parameter the integration maps, written as integration.request.querystring.<name> or integration.request.header.<name>. The call is accepted, the list is stored verbatim (GetIntegration and GetMethod's methodIntegration both read it back), and with no cacheNamespace supplied the namespace defaults to the resource id. A cache key naming a parameter the integration does NOT map is the case AWS refuses.
Emulator: PutIntegration(type=MOCK, requestParameters={'integration.request.querystring.flavour': 'method.request.querystring.flavour'}, cacheKeyParameters=['integration.request.querystring.flavour']) is refused 400 BadRequestException 'Invalid cache key parameter specified' — the mapped, legal key is rejected, so the positive case fails and the negative case (an unmapped key) can never be distinguished from it.
Why: a caller cannot configure integration-level response caching at all: the only documented spelling of a cache key is refused at configuration time, so the integration, its cacheKeyParameters and its default cacheNamespace never exist, and every cache-key-sensitive behaviour downstream is unreachable.
Fix: the cacheKeyParameters validation in the PutIntegration handler — accept an integration.request.<location>.<name> key that the integration's requestParameters map, and refuse only one that is not mapped.
Traces: apigateway.put-integration-cache-key-in-integration-request-form-stored-with-resource-namespace, apigateway.put-integration-unmapped-integration-request-cache-key-rejected.

Cause 2 of 2: the TLS 1.3-only security-policy scenario reaches no verdict — the check runs to the harness budget with no answer.
AWS: a REST API created with a TLS 1.3-only securityPolicy refuses a TLS 1.2-pinned client at the TLS layer (an SSL alert, no HTTP answer) at its stage address while serving the same signed request over TLS 1.3, and GetRestApi reports the securityPolicy back; an API on the default policy serves a TLS 1.2-pinned client (recorded behavior only — the Smithy model carries no securityPolicy constraint for RestApi).
Emulator: the check never completes. Its only unbounded steps are the poll for the default-policy stage to serve a TLS 1.2-pinned signed GET (budget 420 s) and the poll for the TLS-1.3-only stage to answer a TLS 1.2 handshake with an ssl.SSLError (budget 60 s); the emulator produced neither state before the harness cut the check at 60 s. Hypothesis: the listener negotiates one TLS configuration for every API regardless of securityPolicy, so a version-pinned client is neither served nor refused as the policy requires.
Why: a client cannot observe or rely on a REST API's TLS security policy — neither that a stricter policy refuses an older client nor that the default policy still serves one — so a TLS-posture requirement cannot be tested against the emulator at all.
Fix: the per-API TLS configuration of the execute-api listener (apply a REST API's securityPolicy to the handshake it offers at that API's stage address) and the securityPolicy read-back in the CreateRestApi/GetRestApi handlers.
Traces: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected.

## Evidence
All failures are from the behavioral suite's apigateway service, run against the emulator in this checkout.

Cause 1 — botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the PutIntegration operation: Invalid cache key parameter specified. Raised on the legal, mapped key 'integration.request.querystring.flavour' (and again for 'integration.request.header.x-flavour'), where the recorded behavior is a 201 whose cacheKeyParameters echo the list sent and whose cacheNamespace defaults to the resource id.

Cause 2 — [mismatch] apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected / Error: Check timed out after 60.0s. No HTTP answer and no TLS alert were observed for either the default-policy stage over TLS 1.2 or the TLS-1.3-only stage over TLS 1.2 before the cut-off; the check's own internal budgets (420 s for 'served', 60 s for 'refused') were never reached, so no verdict was produced.

## Steps to Reproduce
1. Clone the repo and run the behavioral suite (run_behavioral_suite).
2. Re-replay the two checks listed in trace_ids; both are under the '### apigateway' heading.
3. Cause 1: CreateRestApi (REGIONAL) -> CreateResource -> PutMethod(GET, NONE, requestParameters {'method.request.querystring.flavour': False}) -> PutIntegration(type=MOCK, requestTemplates {'application/json': '{"statusCode": 200}'}, requestParameters {'integration.request.querystring.flavour': 'method.request.querystring.flavour'}, cacheKeyParameters ['integration.request.querystring.flavour']). The call is refused 400 'Invalid cache key parameter specified'; AWS returns 201 with cacheKeyParameters echoed and cacheNamespace equal to the resource id. Repeat with the header location to see the same refusal.
4. Cause 2: create two REST APIs, one on the default securityPolicy and one with the TLS 1.3-only securityPolicy, deploy a MOCK stage on each, then issue a SigV4-signed GET pinned to TLS 1.2 against each (ssl context with minimum_version == maximum_version == TLSv1_2) and one pinned to TLS 1.3 against the strict one. Expected: the default stage serves 200 over TLS 1.2, the strict stage serves 200 over TLS 1.3 and raises ssl.SSLError over TLS 1.2. Observed: the scenario produces no answer within the harness budget.
