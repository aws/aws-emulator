Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-api-key-name-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-api-key-name-length-bound
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.createdDate
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.description
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.enabled
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.id
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.name
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.stageKeys
Issue-Key: apigateway|CreateApiKey|2xx->4xx|$.value
Issue-Key: apigateway|CreateApiKey|2xx->4xx|status
Issue-Key: apigateway|CreateApiKey|4xx->4xx|$.message
Issue-Key: apigateway|GetApiKeys|2xx->2xx|$.item[*]
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f19a7cfde150d31cd5a04dfd72d1eba3c736d89e

# apigateway CreateApiKey enforces a 512-character name bound instead of AWS's 1024 (3 causes)

> _Note: this issue was identified against the code base at commit `f19a7cfde150d31cd5a04dfd72d1eba3c736d89e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApiKey

## Description
THREE net-new causes on the apigateway (REST, BackplaneControlService) wire surface sharing ONE fault: CreateApiKey applies a 512-character maximum to the API key `name`, where AWS's bound is 1024. A name AT the bound is refused, the over-bound refusal carries an emulator-composed sentence and a limit AWS does not have, and the key therefore never appears in the listing. All THREE causes must be closed before this issue is submitted.

Cause 1 of 3: a name at AWS's length bound is refused 400 instead of creating the key (fixture apigateway-api-key-name-length-bound, step task#1).
AWS: Smithy CreateApiKey - POST /apikeys, success code 201; input {name: String, description, enabled (default false), generateDistinctId, value, stageKeys, customerId, tags}; output ApiKey{id, value, name, customerId, description, enabled, createdDate, lastUpdatedDate, stageKeys, tags}; errors BadRequestException 400, ConflictException 409, NotFoundException 404, LimitExceededException 429, TooManyRequestsException 429, UnauthorizedException 401. The model puts NO @length trait on `name`, so the bound is RECORDED BEHAVIOR ONLY: the recording accepts a name of exactly the maximum length (1024 characters) and answers 201 with the full ApiKey body (name echoed verbatim, description echoed, enabled, stageKeys [], value, id, createdDate, lastUpdatedDate).
Emulator: answers 400 with no body members at all - every ApiKey member is absent (status expected 201, got 400; $.id, $.name, $.value, $.description, $.enabled, $.stageKeys, $.createdDate, $.lastUpdatedDate all missing).
Why: a client that uses long descriptive key names (a name carrying an account/stage/purpose prefix) cannot create a key at all against the emulator, although AWS accepts it. The refusal is also unrecoverable by the client, since nothing in the API or the model states a 512 limit.
Fix: CreateApiKey's input validation in the apigateway control-plane handler - raise the `name` maximum to AWS's 1024 characters and only refuse beyond it.
Traces: apigateway-api-key-name-length-bound#task#1 (CreateApiKey, 201 vs 400).

Cause 2 of 3: the over-bound refusal message is emulator-composed and states the wrong limit (fixture apigateway-api-key-name-length-bound, step task#3).
AWS: for a name PAST the bound AWS answers 400 BadRequestException whose message is the fixed sentence "Invalid API Key name, can be at most 1024 characters." - the whole sentence is fixed text, with the limit (1024) being the service's own bound rather than a request value; no name or length from the request appears in it (recorded behavior only; the model declares BadRequestException 400 but no message text).
Emulator: answers 400 with the message 'name may be at most 512 characters, got 1025' - an invented wording whose fixed text differs entirely from AWS's and whose variable parts (the limit 512 and the submitted length) are not in AWS's template at all; the limit it publishes is half of AWS's.
Why: a client that matches on the refusal text (or a developer reading the message) is told the limit is 512, so clients get "fixed" to a bound AWS does not have; error-message assertions written against AWS fail.
Fix: CreateApiKey's name validation error construction - emit BadRequestException 400 with AWS's exact sentence "Invalid API Key name, can be at most 1024 characters.".
Traces: apigateway-api-key-name-length-bound#task#3 (CreateApiKey, 400 vs 400, key $.message).

Cause 3 of 3: the key refused in cause 1 is consequently absent from GetApiKeys (fixture apigateway-api-key-name-length-bound, step task#4).
AWS: Smithy GetApiKeys - GET /apikeys, success 200, output ApiKeys{item (jsonName "item"), position, warnings}. After the create in cause 1, the recording lists that key as item[0] with its full body (id, name at the bound, description, enabled false, stageKeys [], createdDate, lastUpdatedDate).
Emulator: answers 200 with an empty listing - $.item[0] missing - because the create was refused, so the state never holds the key.
Why: every downstream read of the key (GetApiKey, usage-plan key association, x-api-key authorization at a stage) is unreachable in the emulator for any name longer than 512 characters.
Fix: state follow-on of cause 1 - no separate change is expected once CreateApiKey accepts names up to 1024 characters and writes the key.
Traces: apigateway-api-key-name-length-bound#task#4 (GetApiKeys, 200 vs 200, key $.item[0]).

Related but NOT covering: open issue 20261209T133528Z-apigateway-usage-plans-and-api-keys-5-causes.md records the same 512-vs-1024 bound as its behavioral cause 4, but it is a BEHAVIORAL issue against simparity-behavioral-aws-v1 and carries no wire fixture/step linkage, so none of the three wire clusters here is owned by it (all three report owned_by []); its cause 4 also does not carry AWS's refusal sentence or the GetApiKeys consequence. A fixer closing that issue would not re-replay these steps.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true (/__admin/health 200, data listener :40035 accepts), 269 fixtures replayed, 2592 steps (2539 passed, 50 mismatched, 0 errored, 3 blocked), score_pct 98.0, 35 divergence clusters, bootstrap_signal false. All three clusters: service apigateway, verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture apigateway-api-key-name-length-bound, step task#1, operation CreateApiKey, divergence_key service=apigateway|CreateApiKey|status=201->400|keys=$.createdDate,$.description,$.enabled,$.id,$.lastUpdatedDate,$.name,$.stageKeys,$.value,status, affected_count 1:
  status: expected 201, got 400.
  $.name: missing - expected the submitted 1024-character name echoed back (this run a 'sim2real-probe-apigw-keyname-<hex>-a' prefix padded with 'n' to the bound; the literal is per-run, the length at the bound is the point), got None.
  $.description missing (expected 'name at the length bound'), $.enabled missing (expected False), $.stageKeys missing (expected []), $.id / $.value / $.createdDate / $.lastUpdatedDate missing.
  Smithy: CreateApiKey POST /apikeys code 201, output ApiKey; no @length on name; BadRequestException 400 modeled.

Cause 2 - fixture apigateway-api-key-name-length-bound, step task#3, operation CreateApiKey, divergence_key service=apigateway|CreateApiKey|status=400->400|keys=$.message, affected_count 1:
  status: expected 400, got 400 (the refusal itself is right).
  $.message: value_mismatch - expected 'Invalid API Key name, can be at most 1024 characters.' (entirely fixed text; the number is AWS's bound), got 'name may be at most 512 characters, got 1025' (fixed text differs; '512' is the emulator's wrong bound and '1025' is the submitted length, neither of which appears in AWS's template).

Cause 3 - fixture apigateway-api-key-name-length-bound, step task#4, operation GetApiKeys, divergence_key service=apigateway|GetApiKeys|status=200->200|keys=$.item[0], affected_count 1:
  status: expected 200, got 200.
  $.item[0]: missing - expected the ApiKey created in cause 1 ({createdDate, description 'name at the length bound', enabled False, id, lastUpdatedDate, name <1024 chars>, stageKeys []}), got None (empty listing).

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). The three clusters are in Evidence (service=apigateway, verdict mismatch, stub_path "", owned_by []).
2. Cause 1: POST /apikeys with name = exactly 1024 characters, description 'name at the length bound', enabled false. Expect 201 and the full ApiKey body with the name echoed; actual 400 with no ApiKey members. Replay apigateway-api-key-name-length-bound (task#1).
3. Cause 2: POST /apikeys with name = 1025 characters. Expect 400 BadRequestException message exactly 'Invalid API Key name, can be at most 1024 characters.'; actual 400 'name may be at most 512 characters, got 1025'. Replay apigateway-api-key-name-length-bound (task#3).
4. Cause 3: after step 2, GET /apikeys and read $.item. Expect the 1024-character-named key as item[0]; actual an empty listing. Replay apigateway-api-key-name-length-bound (task#4).
