Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-mapper-segments-listed-after-mapping
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-mapper-segments-listed-after-mapping mgn-network-migration-mapper-segment-review
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].logicalID
Issue-Key: mgn|ListNetworkMigrationMapperSegments|2xx->2xx|$.items[*].outputS3Configuration.s3Key
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 384ab490f25b3050b494e2248aacaa64e03911a1

# mgn mapper segments report a name-derived logicalID and artifact key instead of the recorded generated identifier

## Resolution (cause 1 fixed in substance; its residual replay key declined as a per-run value)

A mapper segment's `logicalID` is no longer folded out of the name of the source network
construct the segment was translated from: the mapping run now MINTS it when it records the
segment, through the same per-run id minting the crate's other identifiers use, checked
against every logical name the store holds, and the artifact key the run writes under is
therefore composed of minted values alone. Nothing a caller supplies determines either member
any more, which is what the recording requires of them (it asserts their shape, while it
asserts the `name` and `description` beside them literally).

The recording withholds the minted text, so the replay of this issue's two units still reports
both keys as diverging; that residual is a difference only in a per-run, server-generated
identifier of the modelled `LogicalID` form (@length 1..255, @pattern
`^[a-zA-Z][a-zA-Z0-9-]*$`), minted once per segment and stable across reads, and it is
DECLINED on that ground. What the emulator must keep is the identifier's form and its
invariants, and that is pinned by
`services/service-com-amazonaws-mgn-applicationmigrationservice/tests/all/network_migration_mapper_segment_logical_ids.rs`
(two runs over identically named constructs share no identifier, and neither an identifier nor
an artifact key carries any word of the construct's name) and by the unit test beside the
minting in `src/state/network_migration_mapper_segments.rs`.

> _Note: this issue was identified against the code base at commit `384ab490f25b3050b494e2248aacaa64e03911a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListNetworkMigrationMapperSegments

## Description
Cause 1 of 1: ListNetworkMigrationMapperSegments reports a mapper segment whose `logicalID` — and the `outputS3Configuration.s3Key` composed from it — is derived from the name of the source network construct the segment was translated from, where the recorded service reports a value the recording classifies as a per-run generated identifier.

AWS: recorded behavior only. Smithy (services/service-com-amazonaws-mgn-applicationmigrationservice/smithy-model/com-amazonaws-mgn-applicationmigrationservice.json) states only the form, not the composition: NetworkMigrationMapperSegment$logicalID targets LogicalID, @length 1..255, @pattern ^[a-zA-Z][a-zA-Z0-9-]*$, documented as "The logical identifier for the segment in the infrastructure code"; NetworkMigrationMapperSegment$outputS3Configuration targets S3Configuration, documented as "The S3 location where segment artifacts are stored". The operation is POST /network-migration/ListNetworkMigrationMapperSegments, success 200. In both recordings the expected `logicalID` and the expected `outputS3Configuration.s3Key` are carried as shaped, non-asserted values — i.e. the recorded service emits, for each of those two members, a value that varies per run because it is minted by the service, and the recording therefore asserts their shape rather than a literal. That is the requirement: both members are server-minted per run, and nothing in them is a fixed string a client could have supplied.

Emulator: it composes `logicalID` deterministically from the source construct's own name — the runs of letters and digits of that name, lower-cased and joined by '-', closed with the segment's 1-based place among the run's segments — and then embeds that same string as the final path component of the artifact key. Replay of ListNetworkMigrationMapperSegments therefore answers 200 with `$.items[0].logicalID` = 'dvs-edge1' and `$.items[0].outputS3Configuration.s3Key` = '<definitionId>/<executionId>/mapper/<jobId>/dvs-edge1.json', where in each position the recording carries a shaped, service-minted value. The status (200) and the rest of the segment structure agree; only these two members diverge.

Why: a client that keys generated infrastructure code off `logicalID`, or that composes/locates a segment artifact from the reported `outputS3Configuration`, is handed a name echoing the source model rather than the identifier AWS mints. Two segments translated from identically named constructs of different runs collide on the human-readable part of the key, and any client or test that treats `logicalID` as an opaque service-minted identifier (not as a copy of the construct name) reads the wrong value — a key composed by the client from the real AWS identifier will not name the object the emulator wrote.

Fix: the mapper-segment state that mints a translated segment, in the mgn service crate's network-migration mapper-segment state — `mapper_segment_logical_id` must mint the segment's logical identifier per run instead of folding the construct's name, and `mapper_segment_artifact_key` must compose the artifact key from minted identifiers rather than from the folded name. ListNetworkMigrationMapperSegments' handler only reads these records, so the handler itself needs no change.

Not covered by the open issue '20261230T034815Z-mgn-startnetworkmigrationmappingupdate-never-applies-its-segment-updates-a.md': that one is about StartNetworkMigrationMappingUpdate failing to apply scopeTags/updatedAt to a segment, and carries no replay key for these two members of the listing.

Traces: mgn-mapper-segments-listed-after-mapping#task#8 (representative) and mgn-network-migration-mapper-segment-review#task#7 — the same cause observed on two fixtures.

## Evidence
Replay cluster service=mgn|ListNetworkMigrationMapperSegments|status=200->200, expected_status 200, actual_status 200, verdict mismatch, affected_count 2.

Detail, verbatim:
  $.items[0].logicalID: value_mismatch (expected '<shaped-not-asserted>', got 'dvs-edge1')
  $.items[0].outputS3Configuration.s3Key: value_mismatch (expected '<shaped-not-asserted>', got 'nmd-20f4824e96f8fc0a0/01fabcd9-d1a6-e7ac-0000-000000000001/mapper/fd8ed5f6-0739-94e6-0000-000000000003/dvs-edge1.json')

Expected: `logicalID` a per-run service-minted identifier in the LogicalID form (@length 1..255, @pattern ^[a-zA-Z][a-zA-Z0-9-]*$), and `outputS3Configuration.s3Key` an artifact key whose components are likewise service-minted — which is why the recording shapes both rather than asserting a literal.
Actual: `logicalID` = 'dvs-edge1', a fold of the source construct's name ('dvs-edge') plus its place ('1'); `s3Key` = '<definitionId>/<executionId>/mapper/<jobId>/dvs-edge1.json', the same fold appended to the id-composed prefix. Of the recorded expectation, the fixed text is the key's structure '<definitionId>/<executionId>/mapper/<jobId>/<segment>.json'; the variable parts are the definition id (NetworkMigrationDefinitionID form ^nmd-[0-9a-zA-Z]{17}$), the execution id and job id (uuid form ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$) and the per-segment component — 'dvs-edge1' is one run's filled-in value, not part of the requirement.

Affected steps: mgn-mapper-segments-listed-after-mapping#task#8, mgn-network-migration-mapper-segment-review#task#7. Code involved: services/service-com-amazonaws-mgn-applicationmigrationservice/src/state/network_migration_mapper_segments.rs lines 289-307 (mapper_segment_logical_id), lines 442-451 (mapper_segment_artifact_key), line 683 (the record is built with the folded name); the read path is services/service-com-amazonaws-mgn-applicationmigrationservice/src/ops/list_network_migration_mapper_segments.rs line 285 (to_shape()).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture mgn-mapper-segments-listed-after-mapping up to step task#8 (initialize mgn for the account, create a network migration definition, start an execution and let its mapping run complete, then POST /network-migration/ListNetworkMigrationMapperSegments with that definition's networkMigrationDefinitionID and the execution's networkMigrationExecutionID).
3. Inspect the 200 response: $.items[0].logicalID is the lower-cased, hyphen-joined source construct name with the segment's place appended (e.g. 'dvs-edge1') and $.items[0].outputS3Configuration.s3Key ends in that same string plus '.json', where the recorded service returns per-run service-minted values in both positions.
4. The same divergence reproduces on fixture mgn-network-migration-mapper-segment-review step task#7.
