Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-bulk-put-items-loads-staged-items-and-describes-completion
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-bulk-put-items-loads-staged-items-and-describes-completion
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.Contents
Issue-Key: s3|ListObjectsV2|2xx->2xx|$.ListBucketResult.KeyCount
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 6cc3364c0477c725870e63becc925bfa2b8862ce

# S3 shows no bulk-operation output objects: ListObjectsV2 on the destination prefix answers KeyCount 0

> _Note: this issue was identified against the code base at commit `6cc3364c0477c725870e63becc925bfa2b8862ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListObjectsV2

## Description
AWS: recorded behavior only for the cross-service interaction — the S3 model states only the response shape. Smithy (s3): ListObjectsV2 returns ListBucketResult with KeyCount = the number of keys returned and one Contents entry per key. When a DynamoDB bulk operation completes against an S3 destination, AWS has written its output objects under the operation's output prefix, so a ListObjectsV2 scoped to `outcome/AWSDynamoDB/BulkOperation/<account>:<operationId>/` answers 200 with KeyCount >= 1 and a Contents entry per output object (the recording shows the manifest object `manifest-files.json`, with ChecksumAlgorithm CRC64NVME, ChecksumType FULL_OBJECT, StorageClass STANDARD; the key's prefix is fixed text, the account id and operation id come from the request/state, and LastModified, ETag and Size are per-run values that are not requirements).

Emulator: answers 200 but with $.ListBucketResult.KeyCount = '0' and NO $.ListBucketResult.Contents member at all — the listing is empty, so no output object exists under the prefix after the bulk operation has been described as complete.

Why: a client that drives a bulk load and then reads the operation's output from S3 (the usual pattern: wait for completion, list the output prefix, fetch the manifest, then fetch the data files it names) finds nothing to read and cannot discover, verify or process the operation's result. Because the listing succeeds with 200, the client cannot distinguish 'not written' from 'nothing to write' and will silently treat a completed load as having produced no output.

Fix: the bulk-operation completion path that is supposed to materialize its output objects into the destination bucket (the state/output-writing side of the operation, observed here through S3's ListObjectsV2 serializer, which correctly reports what the object store holds). The open issue 20261209T085408Z-dynamodb-4-net-new-causes-bulk-operations-write.md reports the same missing output from the DynamoDB side; it is filed against a different service, is not listed as owning this cluster, and does not carry this fixture/step as a replay key, so this S3-side divergence is filed separately and should be closed together with it.

Traces: dynamodb-bulk-put-items-loads-staged-items-and-describes-completion#task#9 (the cluster's only member).

## Evidence
Replay of simparity-wire-aws-v1, fixture dynamodb-bulk-put-items-loads-staged-items-and-describes-completion, step task#9, service s3, operation ListObjectsV2. Expected status 200, actual status 200; divergence_key `service=s3|ListObjectsV2|status=200->200|keys=$.ListBucketResult.Contents,$.ListBucketResult.KeyCount`.

Detail:
  $.ListBucketResult.KeyCount: value_mismatch (expected '1', got '0')
  $.ListBucketResult.Contents: missing (expected {'Key': 'outcome/AWSDynamoDB/BulkOperation/<account>:<operationId>/manifest-files.json', 'LastModified': '<shaped-not-asserted>', 'ETag': '<shaped-not-asserted>', 'ChecksumAlgorithm': 'CRC64NVME', 'ChecksumType': 'FULL_OBJECT', 'Size': '<shaped-not-asserted>', 'StorageClass': 'STANDARD'}, got None)

The step runs after the same fixture has staged items, run the bulk put and described the operation, so the output objects are expected to exist by the time the prefix is listed. affected_count = 1; stub_path and owned_by are both empty, so this cluster is neither blocked by an unimplemented operation nor owned by an open issue.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (`replay_wire_corpus`).
2. Replay fixture dynamodb-bulk-put-items-loads-staged-items-and-describes-completion up to step task#9: stage the input items in S3, start the DynamoDB bulk put operation, wait until DescribeBulkOperation reports it complete.
3. Call S3 ListObjectsV2 on the destination bucket with the operation's output prefix `outcome/AWSDynamoDB/BulkOperation/<account>:<operationId>/`.
4. Observe 200 with KeyCount 0 and no Contents; AWS returns KeyCount >= 1 with a Contents entry for the operation's manifest object (manifest-files.json, StorageClass STANDARD, ChecksumAlgorithm CRC64NVME, ChecksumType FULL_OBJECT).
5. Re-replay this fixture step to confirm a fix.
