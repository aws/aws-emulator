Issue-Source: trace-sweep-divergence
Issue-Trace: connecthealth-domain-lifecycle
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connecthealth-domain-lifecycle connecthealth-domain-tag-key-length-and-deleted-domain connecthealth-domain-tags-refused-after-domain-deleted
Issue-Shape-Id: com.amazonaws.connecthealth#ConnectHealth
Issue-Key: connecthealth|CreateDomain|2xx->2xx|$.onboardingGeneration
Issue-Key: connecthealth|GetDomain|2xx->2xx|$.onboardingGeneration
Issue-Key: connecthealth|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: connecthealth|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Commit: af163ee89bd4c5a56673eb393dae6cc0f63b1f3b

# connecthealth: 2 net-new causes — Domain onboardingGeneration is served as A2A_STREAMING where the wire records LEGACY, and every tagging refusal carries a bare x-amzn-errortype

> _Note: this issue was identified against the code base at commit `af163ee89bd4c5a56673eb393dae6cc0f63b1f3b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
TWO distinct root causes on the connecthealth Domain and resource-tagging surface, found by replaying wire trace set simparity-wire-aws-v1 against the emulator built from this checkout. They are bundled because they share one service; each is numbered below and carries its own fixture/step. A fixer must close BOTH before submitting. Neither is reported stub-blocked nor owned by an open issue. Model citations are from services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json (service ConnectHealth, version 2025-01-29, restJson1, sigv4Name/arnNamespace health-agent).

=== Cause 1 of 2: a Domain's onboardingGeneration is served as 'A2A_STREAMING' where the recorded wire reports 'LEGACY', on both CreateDomain and GetDomain ===
AWS: recorded behavior only — the Smithy model declares NO onboardingGeneration member on either CreateDomainOutput (members domainId, arn, name, kmsKeyArn, encryptionContext, status, webAppUrl, webAppConfiguration, createdAt; POST /domain, code 201) or GetDomainOutput (the same members plus tags; GET /domain/{domainId}, code 200), so there is no modelled enum to cite and no modelled default. The recording shows a plainly created domain (the fixture passes no webAppSetupConfiguration-dependent variation) answered 201 with onboardingGeneration = 'LEGACY', and the SAME domain read back with GetDomain answered 200 with onboardingGeneration = 'LEGACY'. The value is a fixed string for this class of request, not a per-run value, and it is stable across create and read.
Emulator: both responses carry onboardingGeneration = 'A2A_STREAMING'. CreateDomain 201 -> `$.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')`; GetDomain 200 -> the same detail. Status and every other asserted member are correct; only this member's value diverges. NOTE: this is the inverse of the direction asserted by resolved issue 20261127T101150Z-connecthealth-domain-and-tag-responses-diverge-epoch-microsecond.md (its Cause 2 claimed the recording wanted 'A2A_STREAMING' and the emulator served 'LEGACY'); the current replay of the same corpus reports the opposite, so the stamped default has been flipped past the recorded value rather than onto it. The requirement is the recorded value, 'LEGACY'.
Why: onboardingGeneration is how a client decides which onboarding/streaming path a domain supports. A client told 'A2A_STREAMING' for every domain the emulator mints takes the A2A streaming branch where real AWS puts it on the legacy branch, so code written against AWS diverges at the first branch after CreateDomain and again on every GetDomain refresh.
Fix: the Domain state default / response projection in the connecthealth crate that stamps this recorded (unmodelled) member for a freshly created domain — the one value shared by the CreateDomain and GetDomain projections, not two per-handler literals.
Traces: connecthealth-domain-lifecycle#setup#1 (CreateDomain, representative), connecthealth-domain-lifecycle#task#2 (GetDomain).

=== Cause 2 of 2: every tagging refusal carries x-amzn-errortype as the bare error code, which is not the recorded form ===
AWS: recorded behavior only for the header's serialized form — the model declares the error shapes (ValidationException, errorKind client, httpError 400, single `message` member, documented 'This error is thrown when the client supplies invalid input to the API.'; ResourceNotFoundException, client, httpError 404, single `message` member, 'This error is thrown when the requested resource is not found.') and the service CORS config exposes x-amzn-errortype, but the model does not state the header's wire form. On all four refusals below the replay reports the header as FAILING the recorded shape rather than as absent, so the header IS sent by both and only its value form diverges. Hypothesis: AWS's health-agent restJson1 error responses qualify the error type with its shape identity (the `<ErrorCode>:<coral-namespace-URI>` form AWS commonly emits) instead of the bare code; the requirement is that x-amzn-errortype match the recorded form for every error this service raises, with the error code itself taken from the raised shape.
Emulator: sends the bare code. TagResource 400 (over-long tag key) -> `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')`. TagResource 404, ListTagsForResource 404 and UntagResource 404 against a deleted domain's ARN -> `got 'ResourceNotFoundException'`. The statuses (400/404) and the bodies' `message` members now match the recording; only the header diverges.
Why: clients that resolve the modelled error from the header rather than from the body read a value shaped differently from AWS's, and any proxy or SDK that splits the header on ':' to recover the code gets a different result against the emulator than against AWS — so error classification differs for the same request. This is the one cause of resolved issue 20261127T101150Z (its Cause 7) that is still open on replay; the resolved issue does not cover it.
Fix: the connecthealth crate's restJson1 error serializer — the single place that stamps x-amzn-errortype for a refusal — not the individual tagging handlers.
Traces: connecthealth-domain-tag-key-length-and-deleted-domain#task#3 (TagResource 400; cluster also covers #task#4), connecthealth-domain-tag-key-length-and-deleted-domain#task#8 (TagResource 404; cluster also covers connecthealth-domain-tags-refused-after-domain-deleted#task#6), connecthealth-domain-tags-refused-after-domain-deleted#task#7 (ListTagsForResource 404), connecthealth-domain-tags-refused-after-domain-deleted#task#8 (UntagResource 404).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up=true (/__admin/health 200, data listener accepting), bootstrap_signal=false, 13 fixtures replayed, 117 steps, 109 passed, 8 mismatched, 0 errored, 0 blocked, score 93.2%, 6 divergence clusters. connecthealth is in get_bootstrap_status()'s bootstrapped set. All 6 clusters are connecthealth; none carries stub_path or owned_by, and all 6 are bundled here as the 2 causes above.

Cause 1 — onboardingGeneration (2 clusters):
  CreateDomain, expected 201 / got 201, connecthealth-domain-lifecycle#setup#1
    $.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')
    divergence_key: service=connecthealth|CreateDomain|status=201->201|keys=$.onboardingGeneration
  GetDomain, expected 200 / got 200, connecthealth-domain-lifecycle#task#2
    $.onboardingGeneration: value_mismatch (expected 'LEGACY', got 'A2A_STREAMING')
    divergence_key: service=connecthealth|GetDomain|status=200->200|keys=$.onboardingGeneration
  'LEGACY' is fixed recorded text for this class of request, not a per-run value; no other member of either body diverges.

Cause 2 — x-amzn-errortype on four refusals (4 clusters):
  TagResource, expected 400 / got 400, connecthealth-domain-tag-key-length-and-deleted-domain#task#3 (cluster also covers #task#4)
    $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')
  TagResource, expected 404 / got 404, connecthealth-domain-tag-key-length-and-deleted-domain#task#8 (cluster also covers connecthealth-domain-tags-refused-after-domain-deleted#task#6)
    $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  ListTagsForResource, expected 404 / got 404, connecthealth-domain-tags-refused-after-domain-deleted#task#7
    $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  UntagResource, expected 404 / got 404, connecthealth-domain-tags-refused-after-domain-deleted#task#8
    $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  The expected header value is asserted by SHAPE, not literally, so the requirement is the recorded form (qualified error type), with the code supplied by the raised shape; the emulator emits the bare code and fails the shape.

Model citations used (services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json): CreateDomain POST /domain code 201, output members domainId/arn/name/kmsKeyArn/encryptionContext/status/webAppUrl/webAppConfiguration/createdAt — NO onboardingGeneration member; GetDomain GET /domain/{domainId}, output as above plus tags -> TagMap, errors ResourceNotFoundException; TagResource POST /tags/{resourceArn} code 204; UntagResource DELETE /tags/{resourceArn} code 204; ListTagsForResource GET /tags/{resourceArn}; ValidationException errorKind client httpError 400 member message; ResourceNotFoundException errorKind client httpError 404 member message; service ConnectHealth 2025-01-29, restJson1 (h2, http/1.1), sigv4Name health-agent, CORS additionalExposedHeaders includes x-amzn-errortype.

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or drive a botocore 'connecthealth'/health-agent client at the emulator's data listener.

Cause 1 (fixture connecthealth-domain-lifecycle, steps setup#1 and task#2):
1. CreateDomain(name=<unique>) -> 201.
   Expect: onboardingGeneration 'LEGACY' (the recorded value for a plainly created domain).
   Observe: onboardingGeneration 'A2A_STREAMING'.
2. GetDomain(domainId=<that domain>) -> 200.
   Expect: onboardingGeneration 'LEGACY'. Observe: 'A2A_STREAMING'.

Cause 2 (fixtures connecthealth-domain-tag-key-length-and-deleted-domain, steps task#3/task#4/task#8; connecthealth-domain-tags-refused-after-domain-deleted, steps task#6/task#7/task#8):
3. CreateDomain(name=<unique>) -> 201, note its arn.
4. TagResource(resourceArn=<that arn>, tags={<a 129-character key>: <any value>}) -> 400 ValidationException (body message now matches).
   Inspect the x-amzn-errortype response header. Expect the recorded qualified error-type form; observe the bare 'ValidationException'.
5. DeleteDomain(domainId) and let the domain reach DELETED.
6. TagResource(resourceArn=<that arn>, tags={k: v}) -> 404 ResourceNotFoundException; inspect x-amzn-errortype — observe bare 'ResourceNotFoundException'.
7. ListTagsForResource(resourceArn=<that arn>) -> 404; same header divergence.
8. UntagResource(resourceArn=<that arn>, tagKeys=[k]) -> 404; same header divergence.

To confirm the fix, re-replay the representative connecthealth-domain-lifecycle#setup#1 plus every step listed in trace_ids: connecthealth-domain-lifecycle#task#2, connecthealth-domain-tag-key-length-and-deleted-domain#task#3, connecthealth-domain-tag-key-length-and-deleted-domain#task#8, connecthealth-domain-tags-refused-after-domain-deleted#task#7, connecthealth-domain-tags-refused-after-domain-deleted#task#8.
