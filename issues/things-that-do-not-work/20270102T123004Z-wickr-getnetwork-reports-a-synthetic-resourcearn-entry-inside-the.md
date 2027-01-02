Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wickr.network-tags-merge-overwrite-and-untag
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr.network-tags-merge-overwrite-and-untag|run#20|AssertionError|assert network_tags == remaining, f"GetNetwork reported tags {network_tags!r}"
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: e3393f318e778dc6413bcda58e604918dfb3d374

# GetNetwork reports a synthetic "resourceArn" entry inside the network's tags map

> _Note: this issue was identified against the code base at commit `e3393f318e778dc6413bcda58e604918dfb3d374`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
Cause 1 of 1: GetNetwork injects a service-invented tag key into the network's tag map, so the resource read disagrees with the tag surface (CreateNetwork tags / TagResource / UntagResource / ListTagsForResource). Failing check: wickr.network-tags-merge-overwrite-and-untag.

AWS: GetNetworkResponse$tags is modelled as `NetworkTags` (map, @length max 50) and documented as "The tag key-value pairs associated with the network." (Smithy: GetNetwork output member `tags` -> NetworkTags; ListTagsForResource output member `tags` -> the same NetworkTags shape; TagResource/UntagResource take the same map keyed by the network's ARN). The tag set of a network is exactly the pairs the caller established: the map CreateNetwork stored, merged with the pairs TagResource added or overwrote, minus the keys UntagResource removed. AWS sets no key of its own in it, so a read of the network reports the SAME set ListTagsForResource reports for the network's ARN — no ARN, id, or other service-derived pseudo-entry appears as a tag.

Emulator: after the recorded sequence (CreateNetwork with {"sim2real": <check>, "tier": "initial"}, TagResource {"tier": "second", "owner": "team-a", "scratch": "x"}, UntagResource ["scratch", "never-set"]), ListTagsForResource correctly reports {"sim2real": <check>, "tier": "second", "owner": "team-a"}, but GetNetwork reports that set PLUS an extra entry keyed "resourceArn" whose value is the network's own ARN: {'resourceArn': 'arn:aws:wickr:us-east-1:<account>:network/<networkId>', 'owner': 'team-a', 'sim2real': '<check>', 'tier': 'second'}. The extra pair is unconditional — it is added to every network read whether or not anything tagged the network — and the key name is fixed text while its value is composed from the request's partition/Region/account and the network's id.

Why: a client that reads tags back through GetNetwork sees a key it never set. Tag-diffing and reconciliation loops (Terraform-style read-then-compare, or any "untag everything not in my desired set" routine) will try to delete or overwrite "resourceArn"; cost-allocation/inventory code attributes a bogus tag to the network; and the same network reports two different tag sets depending on which API read it, which no AWS resource does. The phantom entry also consumes one of the 50 map slots the model bounds.

Fix: the network projection's tag rendering — `crate::state::network_record_tags` in services/service-com-amazonaws-wickr-wickradminapi/src/state/network_tags.rs, which clones the record's tags and inserts the `NETWORK_TAG_RESOURCE_ARN` ("resourceArn") entry, and its caller in the GetNetwork handler (src/ops/get_network.rs, the `tags:` member of `GetNetworkOutput`). A read of the network should report the stored tag set as-is, i.e. the same projection the tag surface uses (`network_tags_view`). The network's ARN is already its own modelled member `networkArn`; it must not be duplicated as a tag. The same helper is shared with the ListNetworks projection, so that read needs the same correction.

Traces: wickr.network-tags-merge-overwrite-and-untag (final assertion `GetNetwork reported tags {...}` after the merge/overwrite/untag sequence). Not covered by the open issues 20261226T111146Z-wickr-getnetwork-refuses-an-unplaceable-networkid-in-the-authentication.md (GetNetwork refusal class) or the two wickr security-group issues, which concern different members and outcomes.

## Evidence
Expected (AWS): GetNetwork(networkId=<id>).tags == ListTagsForResource(arn=<networkArn>).tags == {"sim2real": "<check>", "tier": "second", "owner": "team-a"} — exactly the caller-established pairs, with no service-set key.
Actual (emulator): ListTagsForResource returns {"sim2real": "<check>", "tier": "second", "owner": "team-a"} (correct), but GetNetwork returns {'resourceArn': 'arn:aws:wickr:us-east-1:<account>:network/<networkId>', 'owner': 'team-a', 'sim2real': '<check>', 'tier': 'second'} — one extra entry whose key is the fixed string "resourceArn" and whose value is the network's own ARN (the account, Region and 8-digit id in the recorded value are per-run values, not part of the requirement).
Status code is 200 in both cases; the divergence is in the response body's `tags` map only.
Source: services/service-com-amazonaws-wickr-wickradminapi/src/state/network_tags.rs lines 111-117 (`network_record_tags` inserts NETWORK_TAG_RESOURCE_ARN) and src/ops/get_network.rs lines 246-253 (GetNetwork renders `tags` from that helper).

## Steps to Reproduce
1. Against the emulator in us-east-1: CreateNetwork(networkName=<=20 chars, accessLevel="STANDARD", tags={"sim2real": "x", "tier": "initial"}) and note networkId.
2. arn = GetNetwork(networkId).networkArn.
3. TagResource(arn=arn, tags={"tier": "second", "owner": "team-a", "scratch": "x"}).
4. UntagResource(arn=arn, tagKeys=["scratch", "never-set"]).
5. ListTagsForResource(arn=arn) -> {"sim2real": "x", "tier": "second", "owner": "team-a"} (correct).
6. GetNetwork(networkId).tags -> the same three pairs plus an extra "resourceArn" -> <networkArn> entry. Expected: the two maps are identical.
Replay: behavioral check wickr.network-tags-merge-overwrite-and-untag.
