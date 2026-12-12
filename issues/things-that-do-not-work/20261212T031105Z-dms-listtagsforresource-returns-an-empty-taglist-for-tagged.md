Issue-Source: trace-sweep-divergence
Issue-Trace: b1-endpoint-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: b1-endpoint-lifecycle dms-subnet-group-tags-and-repeated-delete
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|ListTagsForResource|2xx->2xx|$.TagList[*]
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: f50f306eace7d82274e72e39d30c76b6724cc20b

# dms ListTagsForResource returns an empty TagList for tagged resources

> _Note: this issue was identified against the code base at commit `f50f306eace7d82274e72e39d30c76b6724cc20b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
ListTagsForResource answers HTTP 200 with an EMPTY TagList for DMS resources that are holding tags, so every tag a caller attaches to a DMS resource is invisible to the tag-read path. Two causes, each on a different resource family.

Cause 1 of 2: tags supplied when the resource is CREATED are not returned by ListTagsForResource (endpoint).
  AWS: Smithy: CreateEndpoint.Tags (TagList of Tag{Key,Value,ResourceArn}); ListTagsForResource (input ResourceArn / ResourceArnList) returns output member TagList, errors InvalidResourceStateFault / ResourceNotFoundFault. AWS persists the tags given at create time against the created resource's ARN and a subsequent ListTagsForResource on that ARN answers 200 with one Tag entry per attached tag, carrying the Key and Value exactly as supplied.
  Emulator: the call answers 200 but TagList is absent/empty — the replayed step reports "$.TagList[0]: missing (expected {'Key': <key>, 'Value': <value>}, got None)". The create itself succeeded, so the tag set given to it was dropped rather than stored under the resource ARN.
  Why: a client that tags a DMS endpoint at create time and then reads the tags back (cost allocation, ownership lookup, tag-based access control, any "find my resources by tag" loop) sees an untagged resource and concludes the tagging call never happened, or deletes/retags in a loop.
  Fix: the create handlers' state write plus the ListTagsForResource handler's read of it — the per-resource tag set must be stored under the resource's ARN at create time and projected back by ListTagsForResource.
  Traces: b1-endpoint-lifecycle#task#5 (cluster also covers dms-subnet-group-tags-and-repeated-delete#task#11).

Cause 2 of 2: tags attached to a replication subnet group are not returned by ListTagsForResource.
  AWS: Smithy: CreateReplicationSubnetGroup.Tags (TagList) and AddTagsToResource(ResourceArn required, Tags required) -> empty output; ListTagsForResource then returns the full TagList for that ARN. Several tags on one resource all come back, in one TagList, each with its own Key/Value.
  Emulator: 200 with no TagList entries — the step reports "$.TagList[0]: missing (expected {'Key': 'owner', ...}, got None)" and "$.TagList[1]: missing (expected {'Key': 'cost-center', ...}, got None)". The key/value words quoted here are this recording's values; the requirement is that EVERY tag the request attached comes back, not these particular strings.
  Why: tag-driven automation against subnet groups (cleanup by owner tag, chargeback by cost-center tag) finds nothing to act on, and a repeated-delete/retag flow becomes non-idempotent against the emulator.
  Fix: the replication-subnet-group record's tag field in the service state, and the AddTagsToResource/ListTagsForResource handlers that write and read it.
  Traces: dms-subnet-group-tags-and-repeated-delete#task#9.

No existing open dms issue covers the tag-read path; the open dms issues concern validation/refusal wording and unimplemented stubs.

## Evidence
Cause 1 (b1-endpoint-lifecycle#task#5, ListTagsForResource): expected 200 with TagList[0] = {'Key': 'sim2real', 'Value': 'endpoint-lifecycle'}; actual 200 with TagList[0] missing (None). Same cluster: dms-subnet-group-tags-and-repeated-delete#task#11.
Cause 2 (dms-subnet-group-tags-and-repeated-delete#task#9, ListTagsForResource): expected 200 with TagList[0] = {'Key': 'owner', 'Value': 'AnyCompany'} and TagList[1] = {'Key': 'cost-center', 'Value': 'migrations-lab'}; actual 200 with both entries missing (None).
In both cases the status matches (200) and only the tag payload diverges, so the operation is reachable and answers — it just returns no tags.

## Steps to Reproduce
1. Boot the emulator and replay fixture b1-endpoint-lifecycle: CreateEndpoint with a Tags list, then ListTagsForResource on the returned endpoint ARN (step task#5) -> 200 with an empty TagList instead of the created tags.
2. Replay fixture dms-subnet-group-tags-and-repeated-delete: create a replication subnet group, attach two tags, then ListTagsForResource on its ARN (step task#9) -> 200 with an empty TagList instead of both tags; the same empty read recurs at task#11.
