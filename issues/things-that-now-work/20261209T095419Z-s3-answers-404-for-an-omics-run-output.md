Issue-Source: trace-sweep-divergence
Issue-Trace: omics-run-batch-processed-then-deleted
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-run-batch-processed-then-deleted omics-run-cancel-then-delete-removes-run
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: s3|GetObject|2xx->4xx|$.label_echo.echoed
Issue-Key: s3|DeleteBucket|2xx->4xx|status
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# s3 answers 404 for an omics run output object and 409 for the emptied run bucket

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Two S3 divergences on the objects and buckets an omics workflow run uses. Two causes.

Cause 1 of 2: GetObject answers 404 for the output object a completed run wrote.
AWS: Smithy: GetObject (GET /{Bucket}/{Key+}) returns 200 with the object body and the response headers accept-ranges 'bytes', Last-Modified, ETag, Content-Type (the object's stored type, 'binary/octet-stream' for an upload with no explicit type), x-amz-checksum-crc32 with x-amz-checksum-type 'FULL_OBJECT' when the object was stored with a CRC32 full-object checksum, and x-amz-server-side-encryption 'AES256'; NoSuchKey (404) is the modeled error for a key that does not exist.
Emulator: answers 404 with an application/xml error body and none of those headers for the key the run's outputs were written under.
Why: a client that reads a run's output after the run reaches a terminal state gets NoSuchKey, so the output is unreachable and the whole read-results path is broken; clients also lose the checksum/SSE headers they validate against.
Hypothesis: the run outputs are never materialised into the output bucket by the emulator's run execution, so the key genuinely does not exist - the requirement is that a completed run's declared output object is retrievable with 200 and the headers above. The related open issue 20261208T172557Z-s3-listobjectsv2-reports-keycount-0-and-no-contents--r3.md reports the listing side of absent omics-written objects and does not carry this step's replay key.
Fix: the S3 object state populated by the omics run-output path, plus the GetObject response-header serializer (checksum/SSE/content-type headers).
Traces: omics-run-batch-processed-then-deleted#task#9.

Cause 2 of 2: DeleteBucket answers 409 for a bucket the trace has emptied.
AWS: Smithy: DeleteBucket (DELETE /{Bucket}) returns 204 with an empty body; S3 refuses with 409 BucketNotEmpty only while objects or incomplete multipart uploads remain. The recording deletes the bucket's contents first and AWS answers 204.
Emulator: answers 409 for that same delete, so the bucket can never be removed.
Why: a teardown or reclaim client cannot delete its bucket and fails on a non-retryable conflict; repeated runs accumulate undeletable buckets.
Hypothesis: the emulator's bucket-empty check counts residue the delete path left behind (for example objects written by the omics run, or markers not removed by the preceding deletes), so the emptiness predicate disagrees with what listing reports.
Fix: the DeleteBucket handler's emptiness check against object state (and whatever object residue the preceding deletes leave).
Traces: omics-run-cancel-then-delete-removes-run#teardown#19.

## Evidence
Cause 1: GetObject - expected status 200, got 404; headers accept-ranges 'bytes', last-modified, etag, x-amz-checksum-crc32 'YVW7+w==', x-amz-checksum-type 'FULL_OBJECT', x-amz-server-side-encryption 'AES256' all missing; content-type expected 'binary/octet-stream', got 'application/xml'.
Cause 2: DeleteBucket - expected status 204, got 409.

## Steps to Reproduce
1. Replay omics-run-batch-processed-then-deleted and inspect step task#9: GetObject of the run's output key returns 404 instead of 200 with the object body and checksum/SSE headers.
2. Replay omics-run-cancel-then-delete-removes-run and inspect step teardown#19: DeleteBucket returns 409 instead of 204 after the bucket's contents were deleted.
