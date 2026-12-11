Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-distribution-tenant-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-distribution-tenant-lifecycle cloudfront-public-key-error-paths
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListDistributionTenants|2xx->2xx|$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag
Issue-Key: cloudfront|GetPublicKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Commit: 4acdbe645af2eef20638a40e0fb2b2afa27ad3ec

# CloudFront 2 net-new causes: a listed distribution tenant's ETag is not the tenant's stored version, and GetPublicKey words a well-formed absent key id as a format error

> _Note: this issue was identified against the code base at commit `4acdbe645af2eef20638a40e0fb2b2afa27ad3ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDistributionTenants

## Description
TWO net-new wire causes, both reported with stub_path empty and owned_by empty, so no open issue carries either replay key. They are unrelated faults in two components and are bundled only to spend one issue; both must be closed.

Cause 1 of 2: ListDistributionTenants reports a distribution tenant with a version token that is not that tenant's current version.
AWS: HTTP 200 whose DistributionTenantList carries, for each tenant, a DistributionTenantSummary whose ETag is THAT tenant's current version — the same opaque version token the tenant's own Create/Get/Update returns and the token the tenant's If-Match-guarded writes accept. Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json): ListDistributionTenants http {method POST, uri /2020-05-31/distribution-tenants, code 200}, output {NextMarker, DistributionTenantList}, paginated {inputToken Marker, outputToken NextMarker, items DistributionTenantList, pageSize MaxItems}; DistributionTenantSummary.ETag is a @required string documented 'The current version of the distribution tenant.' The model therefore makes the listed ETag the tenant's version, not a free-form per-response value; its concrete token is recorded behavior only.
Emulator: answers 200 with a DistributionTenantSummary.ETag that diverges from the recorded one for the tenant this lifecycle fixture created. The emitted token has the right FORM (an 'E'-prefixed 13-character CloudFront version token), so the fault is its provenance, not its shape. Hypothesis: the list projection mints a token when it serialises the summary instead of reading the tenant's stored version — this is the ONLY step of fixture cloudfront-distribution-tenant-lifecycle that diverges, so the per-resource ETag the same run reports on the tenant's own create/read steps is not the one the list projection reports for it.
Why: the listed ETag is what a client harvests to drive an optimistic-concurrency write — UpdateDistributionTenant / DeleteDistributionTenant with If-Match. If the list reports a token that is not the tenant's stored version, every list-then-update and list-then-delete flow is refused as a precondition failure even though nothing changed the tenant, and a client cannot use a listing to detect that a tenant changed version.
Fix: ListDistributionTenants' summary projection in the cloudfront distribution-tenant component (and the tenant's version storage it should read) — project the tenant's stored version into DistributionTenantSummary.ETag, the identical token Get/Create return and If-Match validates, rather than deriving a token at serialisation time. The literal token recorded in any one run is a per-run value and is not the requirement; the requirement is that the three surfaces agree and that the listed token is accepted by If-Match.
Traces: cloudfront-distribution-tenant-lifecycle#task#4.

Cause 2 of 2: GetPublicKey refuses a well-formed public-key id that names no key with the malformed-identifier sentence instead of the absent-resource sentence.
AWS: HTTP 404 with ErrorResponse.Error.Code NoSuchPublicKey and ErrorResponse.Error.Message 'The specified CloudFront public key does not exist.' Smithy: GetPublicKey http {method GET, uri /2020-05-31/public-key/{Id}, code 200}; input {Id: string @httpLabel @required} with NO @pattern and NO @length; output {PublicKey @httpPayload, ETag @httpHeader}; modeled errors AccessDenied (httpError 403) and NoSuchPublicKey (httpError 404, documented "The specified public key doesn't exist."). The model places no form constraint on Id and models no malformed-identifier error at all, so both sentences are recorded behavior only — and for THIS request the recording reports the public key ABSENT. Message anatomy: 'The specified CloudFront public key does not exist.' is fixed text in full for its error class — no id, name, value, limit, member name, timestamp or request id from the request or from state is interpolated — so reproducing the sentence verbatim is the whole requirement, and the particular key id the fixture sends is a per-run value that is not part of the template.
Emulator: answers 404 with Error.Message 'Id format is invalid' — the malformed-input sentence for an id the recording carries through to the public-key lookup. The status (404) and the ErrorResponse envelope agree; only Error.Message diverges. An identifier-form predicate is evaluated against the {Id} path label BEFORE the state lookup, and that predicate is strictly narrower than AWS's (which the model does not impose at all), so an id outside the emulator's assumed public-key shape never reaches the public-key store even when AWS would simply report it absent.
Why: the two sentences are non-interchangeable client contracts. 'Id format is invalid' tells a caller its own identifier handling is broken and the request can never succeed as written — a non-retryable programming error. The absent-resource sentence tells the caller the key is merely gone, so create-if-absent and idempotent-teardown logic are correct. A client or test branching on the message takes the wrong branch on every GetPublicKey miss.
CONFLICT a fixer MUST resolve explicitly rather than swapping the sentence wholesale: the open WIRE issue 20261206T231258Z-cloudfront-getpublickey-words-a-malformed-public-key-id.md pins this SAME route the OPPOSITE way (it requires 'Id format is invalid' for an id belonging to another CloudFront resource type, representative cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3 plus cloudfront-public-key-and-key-group-lifecycle#task#10), and the open BEHAVIORAL issue 20261208T224950Z-cloudfront-reopens-cloudfront-getpublickey-still-words-a-cross-resource.md pins it the same way as this cause. Neither carries THIS replay key (this cluster is reported owned_by empty), and the emulator's current behavior satisfies the first and violates this one. The fix is the BRANCH BOUNDARY on this route: which id forms are refused on form, and which are carried to the state lookup and reported absent. Both branches must stay separately decidable; do not regress the sibling routes pinned the other way (GetOriginAccessControlConfig, GetFieldLevelEncryptionConfig).
Fix: GetPublicKey's request validation / handler for GET /2020-05-31/public-key/{Id} in the cloudfront public-key component — the pre-lookup form predicate must not claim an id is malformed when the id is in the public-key form and simply names no stored key; let the lookup miss produce NoSuchPublicKey 404 with the fixed not-found sentence.
Traces: cloudfront-public-key-error-paths#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true ("/__admin/health answered 200 and the :32963 data listener accepts"), 260 fixtures replayed, 1829 steps total, 1685 passed, 129 mismatched, 0 errored, 15 blocked, 115 diverged steps, 76 divergence clusters (all cloudfront), 14 not_implemented, score_pct 92.1, bootstrap_signal=false. Seventy-one clusters are reported owned by open issues or blocked by a stub; five are reported with stub_path empty and owned_by empty, and the two clusters below are two of those five (the other three are the Location-authority bundle filed alongside this issue).

Cause 1 - ListDistributionTenants, expected_status 200 -> actual_status 200, verdict mismatch, 1 affected step:
  fixture cloudfront-distribution-tenant-lifecycle, step task#4 (representative)
  detail: $.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag: value_mismatch (expected 'EJZ50Z92T9DP30', got 'E1MJV490Q2CKJ1')
  divergence_key: service=cloudfront|ListDistributionTenants|status=200->200|keys=$.ListDistributionTenantsResult.DistributionTenantList.DistributionTenantSummary.ETag
  Both tokens are 'E' + 13 characters, i.e. the CloudFront version-token form, so the FORM matches and only the value's provenance diverges. Scope signal: task#4 is the ONLY step of cloudfront-distribution-tenant-lifecycle reported as diverging in this replay — the fixture's earlier tenant create/read steps do not appear in any divergence cluster — so the tenant's own per-resource version did not diverge in this run while the list projection's did. The two surfaces disagree inside one run, which is the defect; the literal tokens are per-run values.
  Model: smithy_query query='shape' shape='DistributionTenantSummary' — ETag: {target: string, required: true, doc: 'The current version of the distribution tenant.'}; smithy_query query='operation' operation='ListDistributionTenants' — http {POST, /2020-05-31/distribution-tenants, code 200}, output {NextMarker, DistributionTenantList}, paginated {Marker/NextMarker/DistributionTenantList/MaxItems}, errors AccessDenied(403), EntityNotFound(404), InvalidArgument(400).

Cause 2 - GetPublicKey, expected_status 404 -> actual_status 404, verdict mismatch, 1 affected step:
  fixture cloudfront-public-key-error-paths, step task#2
  detail: $.ErrorResponse.Error.Message: value_mismatch (expected 'The specified CloudFront public key does not exist.', got 'Id format is invalid')
  divergence_key: service=cloudfront|GetPublicKey|status=404->404|keys=$.ErrorResponse.Error.Message
  Status (404) and the ErrorResponse envelope did not diverge; only Error.Message did. Note the DIRECTION: the emulator now emits 'Id format is invalid' and the recording requires the absent-resource sentence — the inverse of the open wire issue 20261206T231258Z-cloudfront-getpublickey-words-a-malformed-public-key-id.md, whose own expected/actual are the other way round and whose replay keys are cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3 and cloudfront-public-key-and-key-group-lifecycle#task#10, not this fixture. The replay reports this cluster owned_by empty, so neither that issue nor the behavioral issue 20261208T224950Z-cloudfront-reopens-cloudfront-getpublickey-still-words-a-cross-resource.md carries this key.
  Model: smithy_query query='operation' operation='GetPublicKey' — input {Id: string, httpLabel, required} with no pattern and no length; http {GET, /2020-05-31/public-key/{Id}, code 200}; output {PublicKey @httpPayload, ETag @httpHeader}; errors AccessDenied(403), NoSuchPublicKey(404). The route models no malformed-identifier error, so the emulator's form refusal has no modeled basis on this path.

Message anatomy for cause 2: both 'The specified CloudFront public key does not exist.' and 'Id format is invalid' are FIXED text in full for their respective error classes — nothing from the request or from emulator state is interpolated into either — so neither carries a per-run value and the required sentence is reproducible verbatim.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus with replay_wire_corpus (trace set simparity-wire-aws-v1).
2. Cause 1 (representative): replay fixture cloudfront-distribution-tenant-lifecycle to step task#4 — POST /2020-05-31/distribution-tenants and read DistributionTenantList/DistributionTenantSummary/ETag for the tenant the fixture created earlier in the same lifecycle.
3. In the same run, read the tenant directly (GetDistributionTenant / the tenant's create response) and compare its ETag with the one the listing reported: they must be the SAME token. Then use the LISTED token as If-Match on UpdateDistributionTenant/DeleteDistributionTenant — AWS accepts it; that is the acceptance test, and it must not depend on reproducing any particular token string.
4. Cause 2: replay fixture cloudfront-public-key-error-paths to step task#2 — GET /2020-05-31/public-key/{Id} with a well-formed public-key id that names no stored key. Observe HTTP 404 with ErrorResponse.Error.Message 'Id format is invalid'; expected HTTP 404 with 'The specified CloudFront public key does not exist.' Status and envelope already match — compare only the message.
5. Before changing cause 2, read the two issues that pin this route the other way and decide the branch boundary explicitly: 20261206T231258Z-cloudfront-getpublickey-words-a-malformed-public-key-id.md (requires 'Id format is invalid' for a cross-resource-type id; keys cloudfront-get-public-key-wrong-resource-type-id-rejected#task#3 and cloudfront-public-key-and-key-group-lifecycle#task#10) and the behavioral 20261208T224950Z-cloudfront-reopens-cloudfront-getpublickey-still-words-a-cross-resource.md. A wholesale sentence swap re-breaks whichever closed last.
6. Regression controls for cause 2: GetPublicKey with the id CreatePublicKey returned must still succeed; and the sibling routes pinned the other way (GetOriginAccessControlConfig, GetFieldLevelEncryptionConfig) must keep their current wording.
7. Confirm the modeled contracts with smithy_query(query='operation', operation='ListDistributionTenants,GetPublicKey', model_path='services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json') and smithy_query(query='shape', shape='DistributionTenantSummary', model_path=<same>).
8. Re-replay BOTH cloudfront-distribution-tenant-lifecycle#task#4 and cloudfront-public-key-error-paths#task#2; both causes must close before submitting.

## Resolution

Cause 2 FIXED (its fixture replays green, replay key reported `fixed`); cause 1 DECLINED as a
per-run generated value, with the rule it is about already pinned end to end.

- Cause 2: the branch boundary on the public key routes is now drawn where a value was ISSUED,
  not at the width or the alphabet it is written in. The one admission the four `Id`-addressed
  public key operations share
  (`src/state/path_identifiers.rs::ComAmazonawsCloudfrontCloudfront20200531State::unresolved_public_key_id`)
  reports the identifier it cannot read for exactly two classes — a value written as another kind
  of the letter mint issues its identifiers (that kind's namespace letter over a body of the
  issued width) and a value this account really HOLDS another kind's record under — and carries
  every other value through to the store, where the miss answers `NoSuchPublicKey` under the
  absent-key sentence. The key's own namespace letter over a body of ANY width therefore reaches
  the store: the width this emulator mints at is one width CloudFront writes one in, not the only
  one. The cross-resource branch the sibling fixtures pin
  (cloudfront-get-public-key-wrong-resource-type-id-rejected,
  cloudfront-public-key-and-key-group-lifecycle) stays decidable through the record the value
  names, and `tests/all/public_key_identifier_branch_boundary.rs` pins both halves over ONE value:
  the id of a held key group is unreadable, and the same id, once the group is deleted, is the key
  that is absent.
- Cause 1: a tenant's version token lives in ONE field of its record, minted only by the calls
  that change the tenant, and every projection that reports an `ETag` — both listings' summary
  (through `store::distribution_tenant_summary`), the tenant's own read, its create, its update
  and its web ACL association — reads that field. What remains is the TEXT of the token, which
  this service generates per run and no rule derives from the request, so the recorded literal
  cannot be reproduced without fitting that one recording. The equality the cause states is pinned
  by `tests/all/tenant_listing_version_token.rs` (the listed token against the tenant's own read
  and against `UpdateDistributionTenant`'s `If-Match`) and
  `tests/all/tenant_listed_version_token_is_the_delete_precondition.rs` (the listed token as
  `DeleteDistributionTenant`'s precondition).
