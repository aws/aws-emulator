Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-job-listing-parameters-and-template-copy
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-job-listing-parameters-and-template-copy
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: s3|GetObject|2xx->4xx|$.name
Issue-Key: s3|GetObject|2xx->4xx|$.parameterDefinitions
Issue-Key: s3|GetObject|2xx->4xx|$.specificationVersion
Issue-Key: s3|GetObject|2xx->4xx|$.steps
Issue-Related: 20261128T022809Z-s3-rejects-every-signed-request-that-carries-an.md
Issue-Related: 20261128T022809Z-s3-rejects-signed-requests-whose-header-values-carry.md
Issue-Commit: ac8c51a0194ad48869d0c02e9625331baa973d48

# s3 GetObject answers 404 for a copied deadline job template

> _Note: this issue was identified against the code base at commit `ac8c51a0194ad48869d0c02e9625331baa973d48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Cause 1 of 1: a GetObject for the job template that CopyJobTemplate wrote answers 404 with an XML error body instead of 200 with the object.
AWS: GetObject on an existing key answers HTTP 200 with the object's bytes and the object metadata headers - content-type 'binary/octet-stream' for an object stored without an explicit type, accept-ranges 'bytes', last-modified, etag, x-amz-server-side-encryption 'AES256' for a bucket with default SSE-S3, and the stored checksum headers x-amz-checksum-crc32 with x-amz-checksum-type 'FULL_OBJECT'. The header names and the literal values 'bytes', 'binary/octet-stream', 'AES256' and 'FULL_OBJECT' are fixed; the etag, last-modified and the checksum digest are properties of the stored bytes, not values of one run. The body here is the Deadline job template document that was copied to the bucket (specificationVersion 'jobtemplate-2023-09', its name, its parameterDefinitions and its steps).
Emulator: answers HTTP 404 with content-type 'application/xml' (an S3 error document), none of the object metadata headers, and no object body - so the key is not present in the emulator's bucket at all.
Why: the request after a server-side copy is the one that proves the copy happened. A client that copies a job template to S3 and then reads it back gets NoSuchKey and cannot retrieve the template; any workflow that round-trips an object through a Deadline copy is broken, and a client distinguishing 'object missing' from 'copy failed' has no signal.
Hypothesis: the object was never written, because the deadline CopyJobTemplate operation that should have stored it is an unimplemented stub (open issue 20261209T111752Z-deadline-copyjobtemplate-stub.md) - that issue covers the Deadline operation and does NOT carry this s3 step's replay key, so the s3-side read failure is filed here. Whether the fix lands in the copy path or in s3's object store, this step must answer 200 with the object.
Fix: the s3 GetObject handler's object lookup together with whatever writes the object into the bucket (the Deadline job-template copy path); GetObject must also emit the full object-metadata header set listed above on a hit.
Traces: deadline-job-listing-parameters-and-template-copy#task#11.

## Evidence
deadline-job-listing-parameters-and-template-copy#task#11 (s3 GetObject):
  expected status 200; body {'specificationVersion': 'jobtemplate-2023-09', 'name': 'ParameterisedEcho', 'parameterDefinitions': [{'name': 'Greeting', 'type': 'STRING', 'default': 'hello'}, {'name': 'FrameCount', 'type': 'INT', 'default': 2, 'minValue': 1, 'maxValue': 10}], 'steps': [{'name': 'EchoStep', 'script': {'actions': {'onRun': {'command': '/bin/echo', 'args': ['done']}}}}]}; headers accept-ranges 'bytes', last-modified present, etag present, x-amz-checksum-crc32 present, x-amz-checksum-type 'FULL_OBJECT', content-type 'binary/octet-stream', x-amz-server-side-encryption 'AES256'
  actual   status 404; content-type 'application/xml'; no object body and none of the other headers (accept-ranges, last-modified, etag, x-amz-checksum-crc32, x-amz-checksum-type, x-amz-server-side-encryption all missing)

## Steps to Reproduce
Boot the emulator and replay deadline-job-listing-parameters-and-template-copy: CreateFarm; CreateQueue; CreateJob from a parameterised template; CreateBucket; call the Deadline job-template copy that targets that bucket/key; then s3 GetObject on the written key. The GetObject answers 404 with an application/xml error document instead of 200 with the template and the object-metadata headers.
