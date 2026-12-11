Issue-Source: trace-sweep-divergence
Issue-Trace: cleanroomsml-ml-configuration-lifecycle
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanroomsml-ml-configuration-lifecycle
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.KeyCount
Issue-Commit: d221215e73af6fe810d8c23729ed7c0fe789dc92

# s3 ListObjectsV2 reports KeyCount 0 and no Contents for zero-byte keys the bucket holds

> _Note: this issue was identified against the code base at commit `d221215e73af6fe810d8c23729ed7c0fe789dc92`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
Cause 1 of 1: a bucket that holds objects (here two zero-byte `_CHECK` marker keys written under the ML output prefixes before the listing) is enumerated as EMPTY by ListObjectsV2 (operation ListObjectsV2, service s3).

AWS: ListObjectsV2 enumerates every key the bucket currently holds inside the request's Prefix/StartAfter/Delimiter window. Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): ListObjectsV2, GET /{Bucket}?list-type=2, success code 200, output shape ListObjectsV2Output with xmlName ListBucketResult and members KeyCount, Contents (target ObjectList, xmlFlattened), IsTruncated, Name, Prefix, MaxKeys, CommonPrefixes, NextContinuationToken; the only modeled error is NoSuchBucket (404). The requirement is the general one: KeyCount equals the number of keys returned on the page, and there is exactly one Contents entry per enumerated key carrying Key, LastModified, ETag, Size and StorageClass (plus ChecksumAlgorithm/ChecksumType when the object was stored with a checksum). A zero-length object is an ordinary object: it is enumerated with Size '0' and the empty-content ETag. That the two marker keys exist in the bucket at this point of the fixture is recorded behavior only (the S3 model says nothing about who wrote them); the recording shows the listing reporting KeyCount '2' with one Contents entry per marker key (Size '0', StorageClass STANDARD, ChecksumAlgorithm CRC32, ChecksumType FULL_OBJECT). The bucket name, the key texts, the ETag value and the timestamps in that recording are per-run, state-derived values and are NOT requirements; the requirement is that a key the bucket holds is enumerated at all, with KeyCount equal to the number of enumerated keys and a matching Contents entry per key.

Emulator: the same request answers 200 with the right envelope but reports ListBucketResult.KeyCount '0' and no Contents element at all (replay detail: "$.ListBucketResult.KeyCount: value_mismatch (expected '2', got '0')" and "$.ListBucketResult.Contents: missing (expected [{'Key': 'ml-output-a/_CHECK', ...}, {'Key': 'ml-output-b/_CHECK', ...}], got None)"). The status, Name, Prefix, MaxKeys and IsTruncated are right; the stored objects are simply never enumerated, so either the write never reaches the bucket's object index or the listing path does not see those indexed objects. Hypothesis: a zero-length body is dropped somewhere between the write and the object index, since every other S3 step of this fixture passes.

Why: list-after-write is how every client confirms a write landed and how every pipeline discovers work. A client that writes marker/probe keys and then lists the bucket (or a prefix of it) sees an empty bucket forever, so access probes that write a marker and list it to confirm the write fail, paginators terminate on the first page, and prefix-scoped crawl/sync/cleanup logic never processes the objects. An empty listing is indistinguishable from a bucket that legitimately holds nothing, so the client cannot detect the fault — it just reports no data.

Fix: the s3 ListObjectsV2 handler's view of bucket state — the object-index/listing path that enumerates stored keys, and whatever drops a zero-length object on the way into that index.

Traces: cleanroomsml-ml-configuration-lifecycle#task#13 (expected 200 / actual 200, cluster key service=s3|ListObjectsV2|status=200->200|keys=$.ListBucketResult.Contents,$.ListBucketResult.KeyCount, affected_count 1; stub_path and owned_by empty in the replay report, so nothing already filed carries this step). Open issues with the same symptom that do NOT carry this fixture step and therefore do not cover it: 20261201T212701Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r2.md (zero-byte probe key in fixture assessment-run-unknown-task-rejected#task#8), 20261206T230046Z-s3-reopens-s3-listobjectsv2-still-reports-an-empty-bucket.md (Firehose-delivered object) and 20261117T042544Z-s3-listobjectsv2-reports-checksumalgorithm-crc32-for-a-firehose.md (an object that does list, with the wrong checksum algorithm).

## Evidence
Fixture cleanroomsml-ml-configuration-lifecycle, step task#13, operation ListObjectsV2, service s3, expected 200 / actual 200.
Expected (recorded): ListBucketResult.KeyCount '2' with two Contents entries — {Key 'ml-output-a/_CHECK', LastModified <shaped-not-asserted>, ETag '"d41d8cd98f00b204e9800998ecf8427e"' (the empty-content ETag), ChecksumAlgorithm 'CRC32', ChecksumType 'FULL_OBJECT', Size '0', StorageClass 'STANDARD'} and the same entry for Key 'ml-output-b/_CHECK'.
Actual: ListBucketResult.KeyCount '0' and Contents absent (None); IsTruncated 'false', Name, Prefix and MaxKeys as recorded.
Fixed vs variable: the fixed requirement is KeyCount = number of enumerated keys with exactly one Contents entry per key carrying Key/LastModified/ETag/Size/StorageClass (plus the checksum members for a checksummed object); the bucket name, the key texts, the ETag value and LastModified in the recording are request/state-derived per-run values, not literals to reproduce.
Replay cluster: divergence_key service=s3|ListObjectsV2|status=200->200|keys=$.ListBucketResult.Contents,$.ListBucketResult.KeyCount; affected ['cleanroomsml-ml-configuration-lifecycle#task#13'] (affected_count 1); verdict mismatch; stub_path empty; owned_by empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture cleanroomsml-ml-configuration-lifecycle through step task#13: the ML configuration lifecycle creates the bucket and writes the zero-byte marker keys under the two ML output prefixes, then issues ListObjectsV2 (GET /{Bucket}?list-type=2) against the bucket.
3. Observe the response is 200 with ListBucketResult.KeyCount '0' and no Contents element.
4. Expected: KeyCount equal to the number of keys the bucket holds in the requested window (2 here) and one Contents entry per key, each with Size '0', StorageClass 'STANDARD' and the empty-content ETag.
5. Equivalent minimal repro: PutObject with an empty body to two keys of one bucket, then GET /{Bucket}?list-type=2 — both keys must appear in Contents with KeyCount 2.
