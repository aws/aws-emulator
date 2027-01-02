Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-network-create-and-validation
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-network-create-and-validation wickr-network-lifecycle-and-not-found-errors wickr-network-tag-untag-round-trip
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|GetNetwork|2xx->2xx|$.tags.resourceArn
Issue-Key: wickr|ListNetworks|2xx->2xx|$.networks[*]
Issue-Key: wickr|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: d0b1ce39c4b88ef72aa05b7a027103d235abdd31

# wickr network projection omits the service's resourceArn tag entry and the tag surface types its not-found refusal

> _Note: this issue was identified against the code base at commit `d0b1ce39c4b88ef72aa05b7a027103d235abdd31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
Three net-new root causes in the Wickr Admin API emulator, all on the network TAG surface, all from this wire corpus replay. They are independent and each must be closed on its own; a fixer must close all THREE before submitting. None of the three is marked owned_by or blocked by a stub in the replay. Related but NOT covering them: the open issue 20261230T075357Z-wickr-deletebot-s-not-found-refusal-is-typed.md (same family of fault as Cause 3, but for DeleteBot's bot refusal, not the /tags/{arn} surface) and 20261229T150541Z-wickr-success-responses-omit-security-group-defaults-and.md (the tag WRITE operations' 204, a different cause, already filed).

Cause 1 of 3: GetNetwork reports a network whose tag map is missing the service-set resourceArn entry.
AWS: Smithy models GetNetwork output member tags as NetworkTags (map, @length max 50, key TagKey 1..128, value TagValue 0..256), documented "The tag key-value pairs associated with the network." The model says nothing about which keys the service itself sets, so this is recorded behavior only: a network's tag map ALWAYS carries an entry keyed `resourceArn` whose value is that same network's own ARN — arn:<partition>:wickr:<region>:<accountId>:network/<networkId>, i.e. exactly the value the response's own networkArn member carries — and it is present on a network created with no tags of its own. The key name `resourceArn` is fixed text; the value is derived from the request's partition/region/account and the network's id, never a literal from any one recording.
Emulator: the read answered HTTP 200 with $.tags.resourceArn absent (no such entry in the map at all). crate::state::created_network_tags (services/service-com-amazonaws-wickr-wickradminapi/src/state.rs:257-261) stores ONLY the pairs the create asked to apply — `requested.unwrap_or_default().into_iter().collect()` — and its own doc comment states the rule the recording contradicts: "the service sets no key of its own, and what names the network is Network$networkArn, not an entry inside its tags".
Why: a client that resolves a network's ARN from its tag map, or that round-trips the reported map back through TagResource, loses an entry AWS always reports; code that indexes tags['resourceArn'] fails outright, and a tag-drift comparison between what AWS reports and what the emulator reports never converges.
Fix: the network tag state and the network projection that reports it — crate::state::created_network_tags and the NetworkRecord tag map in src/state.rs, so every live network's tag map carries the service's own resourceArn entry pointing at that network's ARN.
Traces: wickr-network-create-and-validation#task#2 (GetNetwork, $.tags.resourceArn missing); also seen at wickr-network-lifecycle-and-not-found-errors#task#2 in the same cluster.

Cause 2 of 3: ListNetworks reports the same network with an EMPTY tags map.
AWS: Smithy models ListNetworks output networks as @required NetworkList of the same network shape, and the listing carries the same tag map the single read does. Recorded behavior: the listed entry for a network carries tags {"resourceArn": <that network's ARN>} — the identical projection Cause 1 describes.
Emulator: the listing answered HTTP 200 with the network entry present and correct in every other member (networkId, networkName, accessLevel, awsAccountId, networkArn, standing, migrationState) but with tags {} — an empty map rather than an absent one, so this is the listing's own projection of the same under-populated record. It is a separate reporting path from Cause 1 and must be confirmed separately, but both must agree once the record carries the entry.
Why: a client that lists networks to build a tag inventory sees every network as untagged, so tag-based selection and reconciliation over a listing silently matches nothing.
Fix: the network listing's tag projection in src/ops/list_networks.rs over the same NetworkRecord tag map as Cause 1 — the listing must report the map the single read reports.
Traces: wickr-network-lifecycle-and-not-found-errors#task#3 (ListNetworks, $.networks[0] differing only in tags: expected {'resourceArn': <network ARN>}, got {}).

Cause 3 of 3: ListTagsForResource's not-found refusal carries the bare Smithy shape name as its error-type discriminator.
AWS: Smithy models ListTagsForResource on GET /tags/{arn} with ResourceNotFoundError @httpError(404) ("The requested resource could not be found ... doesn't exist or has been deleted"). The model does not state the wire discriminator, so this is recorded behavior only: the recorded 404 refusal of an ARN naming no network of this account does NOT carry `ResourceNotFoundError` as its x-amzn-errortype — the corpus asserts that header by shape and the bare shape name the emulator writes fails that assertion. Hypothesis, grounded in the open issue 20261230T075357Z-wickr-deletebot-s-not-found-refusal-is-typed.md, which records the same API's bot not-found refusal as carrying NO error-shape discriminator at all so that an SDK resolves the error code to the bare status: this API serves its not-found refusals untyped, and the tag surface is no exception. The status (404) and the sentence (TAG_RESOURCE_GONE_MESSAGE, 'Resource was not found' — entirely fixed text, naming no part of the submitted ARN) both already match and are NOT part of this cause.
Emulator: the refusal answered HTTP 404 with x-amzn-errortype: ResourceNotFoundError, because ListTagsForResource is served through the plain envelope path (crate::service::EmulatedService::override_operation falls through to `self.envelope`, src/service.rs:492) with no untyped finishing step — unlike GetBot and GetSecurityGroup, which are fronted by finished_bot_read / finished_security_group_read over untyped_refusal::untyped (src/service.rs:315-336).
Why: a client branching on the error code takes the wrong branch — a delete-if-exists or tag-reconciliation loop written against AWS swallows the bare status code for this surface and re-raises anything else, so against the emulator it re-raises a lookup AWS reports as a plain not-found and aborts.
Fix: the wire class of ListTagsForResource's not-found refusal, in the service's answer-finishing seam — src/service.rs must front ListTagsForResource with the same untyped finishing step the bot and security-group reads use, at this refusal's status, so the 404 and its sentence leave without an error-shape discriminator. The handler, the status and the message stay as they are.
Traces: wickr-network-tag-untag-round-trip#task#9 (ListTagsForResource, $headers.x-amzn-errortype shape_mismatch).

## Evidence
All evidence is from the simparity-wire-aws-v1 replay of this checkout (125 steps, 87 passed, 38 mismatched, 10 divergence clusters, score 69.6%, emulator_up true, bootstrap_signal false). None of the three clusters below carries stub_path or owned_by.

Cause 1 — wickr-network-create-and-validation#task#2, GetNetwork, verdict mismatch, divergence_key service=wickr|GetNetwork|status=200->200|keys=$.tags.resourceArn, affected also wickr-network-lifecycle-and-not-found-errors#task#2:
  Expected: HTTP 200 with $.tags.resourceArn == the network's own ARN (recorded as 'arn:aws:wickr:us-east-1:000000000000:network/10000000' for that run's region/account/networkId — the key is fixed, the value is derived).
  Actual:   HTTP 200 with $.tags.resourceArn missing (None).
  Source: src/state.rs:257-261 created_network_tags, which collects only the caller's requested pairs.

Cause 2 — wickr-network-lifecycle-and-not-found-errors#task#3, ListNetworks, verdict mismatch, divergence_key service=wickr|ListNetworks|status=200->200|keys=$.networks[0]:
  Expected: networks[0] carrying tags {'resourceArn': <that network's ARN>} alongside networkId/networkName/accessLevel/awsAccountId/networkArn/standing/migrationState.
  Actual:   the same entry with tags {} — every other member matches.

Cause 3 — wickr-network-tag-untag-round-trip#task#9, ListTagsForResource, verdict mismatch, divergence_key service=wickr|ListTagsForResource|status=404->404|keys=$headers.x-amzn-errortype:
  Expected: HTTP 404 whose x-amzn-errortype does not have the shape of a bare Smithy error-shape name (asserted by shape, not by literal value).
  Actual:   HTTP 404 with x-amzn-errortype: ResourceNotFoundError. Status and message already agree.
  Source: src/service.rs:479-492 (no untyped finishing step for this operation; it falls through to the plain envelope), contrasted with src/service.rs:315-336 finished_bot_read / finished_security_group_read.
  Smithy (services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json): ListTagsForResource GET /tags/{arn}, errors include ResourceNotFoundError @httpError(404); output tags: NetworkTags.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus). Per cause, against the Wickr Admin API endpoint in us-east-1:

Cause 1: POST /networks (CreateNetwork with networkName and accessLevel, no tags) -> networkId; then GET /networks/{networkId} (GetNetwork). Emulator: 200 with no tags.resourceArn entry. AWS: tags carries resourceArn == the response's own networkArn. (Fixture wickr-network-create-and-validation, task#2.)

Cause 2: GET /networks (ListNetworks) after that create. Emulator: networks[0].tags == {}. AWS: networks[0].tags == {'resourceArn': <that network's ARN>}. (Fixture wickr-network-lifecycle-and-not-found-errors, task#3.)

Cause 3: DELETE /networks/{networkId} (DeleteNetwork), then GET /tags/{networkArn} (ListTagsForResource) for that ARN. Emulator: HTTP 404, message 'Resource was not found', x-amzn-errortype: ResourceNotFoundError. AWS: the same 404 and the same sentence, with no bare-shape-name discriminator on the response. Inspect the raw response headers and compare with GetSecurityGroup's refusal, which this emulator already serves untyped. (Fixture wickr-network-tag-untag-round-trip, task#9.)
