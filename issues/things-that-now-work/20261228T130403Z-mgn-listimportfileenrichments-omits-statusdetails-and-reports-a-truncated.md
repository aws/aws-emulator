Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-import-file-enrichment-job
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-import-file-enrichment-job
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListImportFileEnrichments|2xx->2xx|$.items[*].checksum.hash
Issue-Key: mgn|ListImportFileEnrichments|2xx->2xx|$.items[*].statusDetails
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 956b018af42ed8c79fc4f9ca3cdbd7cbbe5e1e1d

# mgn ListImportFileEnrichments omits statusDetails and reports a truncated checksum hash

> _Note: this issue was identified against the code base at commit `956b018af42ed8c79fc4f9ca3cdbd7cbbe5e1e1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListImportFileEnrichments

## Description
Replaying the import-file-enrichment fixture shows ListImportFileEnrichments returning an ImportFileEnrichment item that is missing a modeled member and carries a checksum hash that is not the digest of the enrichment output object. 2 causes, both on the same ListImportFileEnrichments response.

Cause 1 of 2 - `items[].statusDetails` is never populated (fixture mgn-import-file-enrichment-job, step task#4; same response re-read at task#7).
AWS: Smithy: com.amazonaws.mgn#ImportFileEnrichment.statusDetails -> LargeBoundedString (@length 0..65536); ListImportFileEnrichments output `items` -> ImportFileEnrichmentsList of ImportFileEnrichment, HTTP 200 on POST /network-migration/ListImportFileEnrichments. The recorded service returns statusDetails on a finished job - for a job that completed with no per-row findings it is the JSON-encoded empty collection (recorded value: the two-character string `[]`), i.e. the member is always present on a terminal job and carries the serialized findings list, empty or not. Recorded behavior only for the encoding (the model types it as a free string).
Emulator: the member is absent from the item entirely (`$.items[0].statusDetails: missing (expected '[]', got None)`), with status 200 otherwise matching.
Why: a client that reads statusDetails to decide whether an enrichment job produced warnings (status SUCCEEDED vs SUCCEEDED_WITH_WARNINGS) sees `None`/undefined instead of a serialized findings list, so it cannot distinguish "ran clean" from "not reported" and typed SDKs that parse the string fail or silently skip the warning path.
Fix: the ListImportFileEnrichments response serializer / the ImportFileEnrichment projection in the mgn import-file-enrichment state - the job record must carry and emit statusDetails for every terminal job, defaulting to the serialized empty findings list rather than being omitted.
Traces: mgn-import-file-enrichment-job#task#4, mgn-import-file-enrichment-job#task#7.

Cause 2 of 2 - `items[].checksum.hash` is not the SHA-256 digest of the enrichment output object (fixture mgn-import-file-enrichment-job, step task#4; same response at task#7).
AWS: Smithy: ImportFileEnrichment.checksum -> com.amazonaws.mgn#Checksum{encryptionAlgorithm: EncryptionAlgorithm enum [SHA256], hash: Hash}. The recorded service reports, as `checksum.hash`, the base64-encoded SHA-256 digest of the enrichment output object that the job wrote to s3BucketTarget - the SAME value S3 serves for that object as `x-amz-checksum-sha256` (44 base64 characters for a SHA-256 digest). The on-disk model's Hash bound (@length 32, @pattern ^[A-Za-z0-9+/=]{32}$) understates the recorded width, so the recording governs: the requirement is the full digest, identical to the object's own checksum, not a 32-character slice of it.
Emulator: returns a 32-character prefix of its own object checksum - it emitted the hash as the first 32 characters of the value it serves on the output object, so the field is both truncated and (because the object body itself is wrong, see the companion s3 GetObject issue) not the digest of what AWS would have written.
Why: a client that verifies the downloaded enrichment file by comparing the job's checksum.hash against the object's x-amz-checksum-sha256 (or against a locally computed SHA-256) can never match - the compared strings differ in length, so every integrity check on a correctly downloaded file reports corruption.
Fix: the ImportFileEnrichment checksum computation/serialization in the mgn enrichment-job state - store the full base64 SHA-256 of the written output object and emit it unmodified, and do not clamp it to the model's understated length bound.
Traces: mgn-import-file-enrichment-job#task#4, mgn-import-file-enrichment-job#task#7.

Neither cause is covered by an existing open issue: the open mgn issues concern InitializeService (20261022T132055Z, 20261227T023253Z), the account-initialization gate (20261023T003710Z, 20261219T192130Z, 20261225T235616Z, 20261227T021038Z), 204 Content-Length on tag responses (20261104T100723Z) and ListNetworkMigrationMapperSegments (20261226T205245Z).

## Evidence
Replay cluster service=mgn|ListImportFileEnrichments|status=200->200 (affected_count 2: mgn-import-file-enrichment-job#task#4, mgn-import-file-enrichment-job#task#7).
Expected HTTP 200 / actual HTTP 200, body diverges:
  $.items[0].statusDetails: missing (expected '[]', got None)
  $.items[0].checksum.hash: value_mismatch (expected 'sem60YqZuMeR5/CukDztFiv5n5/NDlKWNS9rCj7JawI=' - 44-char base64 SHA-256, identical to the output object's x-amz-checksum-sha256 - got '2WbFHo+HMvl4FPfjAHcVhD0Tncp1W1SO' - 32 chars, a prefix of the emulator's own object checksum '2WbFHo+HMvl4FPfjAHcVhD0Tncp1W1SOGNoOPBHowQ0=')
The literal digests above are per-run values of one recording; the requirement is structural: statusDetails present (serialized findings list, empty list when there are no findings) and checksum.hash == the full base64 SHA-256 of the object named by s3BucketTarget.

## Steps to Reproduce
1. Replay fixture mgn-import-file-enrichment-job against the emulator (trace set simparity-wire-aws-v1).
2. Run the enrichment job to a terminal status, then POST /network-migration/ListImportFileEnrichments (step task#4; repeated at task#7) filtered to that jobID.
3. In the 200 response, inspect items[0]: statusDetails is absent, and checksum.hash is 32 characters instead of the full base64 SHA-256 of the object identified by items[0].s3BucketTarget.
4. GET that output object from S3 and compare its x-amz-checksum-sha256 with items[0].checksum.hash - they do not match.
