Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected|run#16|AssertionError|assert message == "The specified CloudFront public key does not exist.", (
Issue-Commit: 3156c3ea09781f85f6f9bce4853c048b45529345

# REOPENS: CloudFront GetPublicKey still words a cross-resource-type id as 'Id format is invalid' instead of the NoSuchPublicKey not-found sentence

> _Note: this issue was identified against the code base at commit `3156c3ea09781f85f6f9bce4853c048b45529345`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPublicKey

## Description
REOPENS 20261206T045141Z-cloudfront-getpublickey-still-refuses-an-unknown-id-with.md: its fix left the call refused. That issue is marked fixed, but the behavioral replay of this checkout shows the identical divergence, with the identical assertion and the identical observed message. It is not a new defect, and it is itself already a reopen of 20261116T042606Z-cloudfront-getpublickey-reports-an-absent-public-key-id.md (also marked fixed), so the pre-lookup identifier-format refusal on this route has now survived two closures.

One cause.

Cause 1 of 1: GetPublicKey (GET /2020-05-31/public-key/{Id}) given an identifier belonging to another CloudFront resource type (a key-group id) answers the right status and the right error code but the malformed-input message instead of the resource-absent message. Failing check: cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.

AWS: HTTP 404, Error.Code NoSuchPublicKey, Error.Message 'The specified CloudFront public key does not exist.' Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json): GetPublicKey input is {Id: string, @httpLabel, @required} with NO @pattern and NO @length; http {method GET, uri /2020-05-31/public-key/{Id}, code 200}; output {PublicKey @httpPayload, ETag @httpHeader}; modelled errors are AccessDenied (httpError 403) and NoSuchPublicKey (httpError 404, documented "The specified public key doesn't exist."). The model places no form constraint on Id and models no malformed-identifier error, so the wording is recorded behavior only: the recording carries any identifier through to the public-key lookup and reports the resource ABSENT. CloudFront resource-id namespaces are not interchangeable across resource types, so a key-group id (a separate resource on /2020-05-31/key-group/{Id} with its own 404) resolves to no public key and is reported not found, never malformed. Message anatomy: 'The specified CloudFront public key does not exist.' is fixed text for its error class in full — no id, name, value, limit, member name, timestamp or request id from the request or from state is interpolated — so reproducing the sentence verbatim is the whole requirement. The particular public-key id and key-group id the check creates are per-run values and are not part of the template.

Emulator: answers HTTP 404 with Error.Code NoSuchPublicKey (correct) and Error.Message 'Id format is invalid' (diverges). An identifier-form predicate is still evaluated against the {Id} path label BEFORE the state lookup, so an id outside the emulator's assumed public-key id shape never reaches the public-key store. The check's positive control in the same run — GetPublicKey on the id CreatePublicKey returned — succeeds and echoes its own Id, so the route is reachable and only the miss path is misworded.

Why: the two sentences are non-interchangeable client contracts. 'Id format is invalid' tells a caller its own identifier handling is broken and the request can never succeed as written — a non-retryable programming error. 'The specified CloudFront public key does not exist.' tells the caller the key is merely absent, so create-if-absent and re-resolve logic is correct. A client or test branching on the not-found wording takes the wrong branch on every GetPublicKey miss, and because the emulator's form predicate is strictly narrower than AWS's (which the model does not impose at all), an id outside the assumed shape is never resolved against state even when a key with that id exists.

CONFLICT a fixer must resolve, not silently pick: the open WIRE issue 20261206T231258Z-cloudfront-getpublickey-words-a-malformed-public-key-id.md pins this SAME route the OPPOSITE way — it requires 'Id format is invalid' for a non-public-key-form id and cites the same cross-resource-type fixture. The emulator's current behavior satisfies that issue and violates this behavioral check. The two cannot both hold for a key-group id on this route, so the fix must decide the branch boundary explicitly (which id forms are refused on form versus carried to the lookup) and reconcile the two replay keys, rather than swapping the sentence wholesale; a blind swap will re-break whichever of the two closed last. The behavioral recording graded here asserts the not-found sentence for a key-group id.

Fix: GetPublicKey's request validation / handler for GET /2020-05-31/public-key/{Id} in the cloudfront public-key component — the pre-lookup identifier-format rejection for a form the model does not constrain must not select the malformed-input message for an id that simply names no stored public key; let the lookup miss produce NoSuchPublicKey 404 with the fixed not-found text, for every id form rather than only the shape covered by an earlier fix. Do not regress the sibling routes that open issues pin the other way (GetOriginAccessControlConfig, GetFieldLevelEncryptionConfig).

Traces: behavioral check cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected (CreatePublicKey, then CreateKeyGroup over that key, then GetPublicKey with the key-group id).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 674/709 passed (95.1%), 31 mismatched, 4 errored, bootstrap_signal=false (the emulator is serving; cloudfront alone passes 455/471). Of the 34 listed failures, 33 are reported OWNED by open issues; this one is reported with no owner and no stub path.

Failing check: [mismatch] cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected
  File "check_cloudfront_op_contract_get_public_key_wrong_resource_type_id_rejected.py", line 42, in run
    assert message == "The specified CloudFront public key does not exist.", (
  AssertionError: expected AWS's exact not-found message for a key-group id, got 'Id format is invalid'

Expected (AWS):     HTTP 404, Error.Code NoSuchPublicKey, Error.Message 'The specified CloudFront public key does not exist.'
Actual (emulator):  HTTP 404, Error.Code NoSuchPublicKey (matches), Error.Message 'Id format is invalid' (diverges).

The check's earlier assertion, code == 'NoSuchPublicKey', PASSED, and its positive control GetPublicKey(Id=<public key id>) returned PublicKey.Id equal to the created id. So status, error code and envelope all agree; only Error.Message diverges — and the emulator pairs the NoSuchPublicKey code with a message from the malformed-input error class, which is internally inconsistent on its own.

Message anatomy: the expected sentence is fixed text in full for its error class; nothing in it is templated from the request or from emulator state, so neither the key-group id used in this run nor any other per-run value belongs in it. 'Id format is invalid' is likewise fixed text, but of the wrong error class.

Smithy evidence (smithy_query query='operation' operation='GetPublicKey' model_path='services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json'):
  GetPublicKey — input {Id: string, httpLabel, required} (no pattern, no length); http {GET, /2020-05-31/public-key/{Id}, code 200}; output {PublicKey httpPayload, ETag httpHeader}; errors AccessDenied(403), NoSuchPublicKey(404).
The route models no malformed-identifier error at all, so the format refusal the emulator emits has no modelled basis; the not-found wording is recorded behavior only.

Prior filings on this exact route and assertion:
  20261116T042606Z-cloudfront-getpublickey-reports-an-absent-public-key-id.md — status fixed.
  20261206T045141Z-cloudfront-getpublickey-still-refuses-an-unknown-id-with.md — status fixed, Issue-Trace-Ids cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected, Issue-Key ...|AssertionError|assert message == "The specified CloudFront public key does not exist." — i.e. the same check and the same assertion still fail after that fix.
Opposing open issue (same route, opposite requirement): 20261206T231258Z-cloudfront-getpublickey-words-a-malformed-public-key-id.md.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout.
2. Replay the behavioral suite simparity-behavioral-aws-v1, or run the single check cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected.
3. The check calls CreatePublicKey with an RSA public-key PEM and keeps the returned PublicKey.Id, then calls CreateKeyGroup over that key and keeps the returned KeyGroup.Id, asserting the two ids differ.
4. Positive control: GetPublicKey(Id=<public key id>) must succeed and echo its own Id (this currently passes).
5. Call GetPublicKey(Id=<key group id>) — GET /2020-05-31/public-key/<key-group id>.
6. Observe HTTP 404 with Error.Code NoSuchPublicKey and Error.Message 'Id format is invalid'. Expected HTTP 404 with Error.Code NoSuchPublicKey and Error.Message 'The specified CloudFront public key does not exist.' Status and code already match — compare only the message.
7. Reconcile the opposing open issue 20261206T231258Z-cloudfront-getpublickey-words-a-malformed-public-key-id.md, which requires 'Id format is invalid' for a non-public-key-form id on this same route, before choosing the branch boundary; do not regress the sibling routes pinned the other way (GetOriginAccessControlConfig per 20261204T074325Z..., GetFieldLevelEncryptionConfig per 20261205T080246Z...).
8. Confirm the modelled contract with smithy_query(query='operation', operation='GetPublicKey', model_path='services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json') — Id carries no @pattern/@length and no malformed-identifier error is modelled.
9. Re-replay cloudfront.op-contract-get-public-key-wrong-resource-type-id-rejected; the single cause must close before submitting.
