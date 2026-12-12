Issue-Source: trace-sweep-divergence
Issue-Trace: quicksight-tag-resource-round-trip-and-invalid-key-rejected
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: quicksight-tag-resource-round-trip-and-invalid-key-rejected
Issue-Shape-Id: com.amazonaws.quicksight#QuickSight_20180401
Issue-Key: quicksight|ListTagsForResource|2xx->2xx|$.Tags
Issue-Finder-Service: com.amazonaws.quicksight#QuickSight_20180401
Issue-Trace-Services: com.amazonaws.quicksight#QuickSight_20180401
Issue-Commit: b28c1fa036febfd47dd812d065b671005cbb699b

# quicksight tag round-trip is not persisted: ListTagsForResource reports no Tags for a resource that was tagged

> _Note: this issue was identified against the code base at commit `b28c1fa036febfd47dd812d065b671005cbb699b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Cause 1 of 1: a ListTagsForResource read that follows a tag write on the same resource ARN answers 200 but omits the Tags member entirely, so the tag round trip reports nothing.

AWS: Smithy (services/service-com-amazonaws-quicksight-quicksight-20180401/smithy-model/com-amazonaws-quicksight-quicksight-20180401.json) models ListTagsForResource as GET /resources/{ResourceArn}/tags, success code 200, output members Tags (TagList, @length min 1 max 200), RequestId and Status (@httpResponseCode). TagResource (POST /resources/{ResourceArn}/tags, Tags @required, @length 1..200) is documented as: "You can use the TagResource operation with a resource that already has tags. If you specify a new tag key for the resource, this tag is appended to the list of tags associated with the resource. If you specify a tag key that is already associated with the resource, the new tag value that you specify replaces the previous value for that tag." So after a successful TagResource on an ARN, ListTagsForResource on that same ARN must report every key/value pair currently associated with the resource — the keys just written, plus any the resource already carried, minus any a later UntagResource removed. Only a resource that currently carries NO tags at all may omit the Tags list (TagList's minimum length is 1, so an empty list is not representable); a resource that carries tags must present them.

Emulator: the replayed step answers HTTP 200 with the Tags member absent — replay detail "$.Tags: missing (expected [{'Key': 'sim2real-env', 'Value': 'probe'}], got None)" — for an ARN that a preceding tag write in the same fixture had just tagged, and the same omission recurs on the second read later in the fixture (task#6). The status, RequestId and Status members are right; only the tag content is missing. The reason is that the tag store of this crate is populated ONLY by the creates: services/service-com-amazonaws-quicksight-quicksight-20180401/src/state/tagged_resource.rs documents "WHICH resources carry tags is what the creates of this service persist", and ComAmazonawsQuicksightQuicksight20180401State::tags_of reads record.tags off the per-kind record (data_sources, data_sets, dashboards, themes, folders, topics, namespaces, users). Nothing on the tag-write path ever mutates those lists, so tags_of answers with the create-time list (empty here) and ListTagsForResource's handler maps an empty list to no Tags member at all (ops/list_tags_for_resource.rs, `tags: (!tags.is_empty()).then(...)`). The read side is correct; the write side never lands.

Why: a client that tags a QuickSight resource and then reads its tags back — the ordinary way tags are used to scope permissions, attribute cost, or verify a deployment applied its labels — is told the resource has no tags. Because the response is a 200 with a well-formed body, there is no error for the client to retry or branch on: it simply sees an unlabelled resource, and any logic gated on a tag's presence or value silently takes the untagged branch. Tag-based authorization and tag-driven reconciliation loops therefore behave as if every tag write were a no-op.

Fix: the service's tag write path and the tag store it should mutate — the TagResource handler (services/service-com-amazonaws-quicksight-quicksight-20180401/src/ops/tag_resource.rs) and its UntagResource counterpart must write through to the per-kind record's `tags` field that state/tagged_resource.rs's `tags_of` already reads (append new keys, replace the value of an existing key, remove the keys an untag names), resolving the target with the shared `parse_tagged_resource`/record lookup so a tag write and a tag read agree on which record an ARN names. ListTagsForResource's own handler needs no change beyond continuing to omit the list only when the resource genuinely carries none. Note that the unimplemented TagResource operation is tracked separately by its own scaffold-stub issue; this issue is the state-fidelity half — the tag store has no write path at all, so implementing the handler without wiring it into these records would leave this read still empty. No existing open quicksight issue covers it (the open quicksight issues concern StartAssetBundleImportJob messages, the StartDashboardSnapshotJob stub, and service-quotas catalogs).

Traces: quicksight-tag-resource-round-trip-and-invalid-key-rejected#task#3 (representative) and #task#6, both ListTagsForResource reads in the tag round-trip fixture.

## Evidence
Fixture quicksight-tag-resource-round-trip-and-invalid-key-rejected, step task#3, operation ListTagsForResource (cluster divergence_key service=quicksight|ListTagsForResource|status=200->200|keys=$.Tags, affected_count 2).

Expected (recorded AWS response): HTTP 200 with a Tags list containing the key/value pair the preceding tag write applied (recording shows one entry, Key "sim2real-env" / Value "probe" — those strings are the fixture's own request values, not part of the requirement; the requirement is that the keys and values just written are reported back).

Actual (emulator): HTTP 200, body carries RequestId and Status but no $.Tags member at all. Replay detail verbatim: "$.Tags: missing (expected [{'Key': 'sim2real-env', 'Value': 'probe'}], got None)". Same omission at step task#6, the second read in the same fixture.

Code evidence: src/ops/list_tags_for_resource.rs returns `tags: (!tags.is_empty()).then(|| tags.to_vec())` from `state.tags_of(...)`; src/state/tagged_resource.rs `tags_of` reads only each record's create-time `tags` field, and src/ops/tag_resource.rs is a scaffold whose `handle` returns `Scaffolded::not_implemented("TagResource")`, so no tag write ever reaches that field.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture quicksight-tag-resource-round-trip-and-invalid-key-rejected (replay_wire_corpus).
2. Observe step task#3: GET /resources/{ResourceArn}/tags for the ARN tagged earlier in the fixture returns HTTP 200 with no Tags member, where the recording returns the tag list that was written.
3. Observe step task#6: the second ListTagsForResource read in the same fixture omits Tags the same way.
4. Equivalently by hand: create a taggable QuickSight resource (e.g. a data set) without Tags, call TagResource on its ARN with one tag, then call ListTagsForResource on that ARN — the response is 200 with no Tags.
