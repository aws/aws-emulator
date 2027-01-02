Issue-Source: trace-sweep-divergence
Issue-Trace: s3-acl-documents-as-returned
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-acl-documents-as-returned s3-acl-grant-sets-and-documents s3-acl-headers-on-object-writes-to-an-enforced-bucket s3-ownership-controls-and-acl-document-shapes s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts s3-grant-metadata-encryption-and-if-match-headers-beside-other-broken-headers-on-multipart-creates
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutObject|4xx->2xx|$.Error
Issue-Key: s3|PutObject|4xx->2xx|$headers.content-type
Issue-Key: s3|PutObject|4xx->2xx|status
Issue-Key: s3|CopyObject|4xx->2xx|$.Error
Issue-Key: s3|CopyObject|4xx->2xx|status
Issue-Key: s3|CreateMultipartUpload|4xx->2xx|$.Error
Issue-Key: s3|CreateMultipartUpload|4xx->2xx|status
Issue-Key: s3|CreateMultipartUpload|4xx->4xx|$.Error.Code
Issue-Related: 20261230T182544Z-s3-request-header-validation-refuses-the-wrong-header.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: eafb8f8b8338890333dc14e39ae5c728a4948947

# s3 object writes carrying ACL headers are not refused on a bucket that disallows ACLs

> _Note: this issue was identified against the code base at commit `eafb8f8b8338890333dc14e39ae5c728a4948947`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
The emulator does not apply a bucket's ACL-disallowed state (BucketOwnerEnforced object ownership) to object-write requests that carry ACL input. AWS refuses any write whose request supplies a canned ACL (x-amz-acl) or an explicit grant header (x-amz-grant-read / x-amz-grant-read-acp / x-amz-grant-write-acp / x-amz-grant-full-control) against such a bucket; the emulator accepts the write, and where it does refuse it picks the wrong check first. 4 causes, all the same missing gate in the object-write path.

Cause 1 of 4: PutObject with ACL input on an ACL-disallowed bucket is accepted.
AWS: Smithy: PutObject input members ACL (@httpHeader x-amz-acl, enum ObjectCannedACL), GrantRead/GrantReadACP/GrantWriteACP/GrantFullControl (@httpHeader x-amz-grant-*); http {method: PUT, uri: /{Bucket}/{Key+}, code: 200}. When the bucket's ownership control disallows ACLs, AWS answers HTTP 400 with an XML error body (Content-Type: application/xml) whose Error.Code is the fixed token 'AccessControlListNotSupported' and whose Error.Message is the fixed sentence 'The bucket does not allow ACLs'; RequestId and HostId are per-run values. Recorded response confirms status 400 and that code/message pair.
Emulator: answers HTTP 200 with no Error element and no application/xml content-type — the write succeeds.
Why: a client that relies on S3 rejecting ACL-bearing writes to an ownership-enforced bucket sees the object stored with an ACL it believes S3 refused, so its error path and its ownership invariant are both untested and a real deployment fails where the emulator passed.
Fix: PutObject's request validation in the s3 object-write handler — the bucket-ownership/ACL gate must run for the canned-ACL and grant headers before the object is stored, and the refusal must serialize as the XML error body.
Traces: s3-acl-documents-as-returned#task#15 (representative); cluster also covers s3-acl-grant-sets-and-documents#task#10, s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#9, s3-ownership-controls-and-acl-document-shapes#task#18.

Cause 2 of 4: CopyObject with ACL input on an ACL-disallowed bucket is accepted.
AWS: Smithy: CopyObject input members ACL (@httpHeader x-amz-acl) and GrantRead/GrantReadACP/GrantWriteACP/GrantFullControl; http {method: PUT, uri: /{Bucket}/{Key+}?x-id=CopyObject, code: 200}. Same refusal as Cause 1: HTTP 400, Error.Code 'AccessControlListNotSupported', Error.Message 'The bucket does not allow ACLs' (both fixed text).
Emulator: answers HTTP 200 with the copy result and no Error element.
Why: the copy lands where AWS refuses it, so a client's ownership-enforcement handling for copies is never exercised.
Fix: CopyObject's request validation in the s3 object-write handler — the same ACL gate, applied to the destination bucket.
Traces: s3-acl-grant-sets-and-documents#task#16 (representative); cluster also covers s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#10, s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts#task#7.

Cause 3 of 4: CreateMultipartUpload with ACL input on an ACL-disallowed bucket is accepted.
AWS: Smithy: CreateMultipartUpload input members ACL (@httpHeader x-amz-acl) and GrantRead/GrantReadACP/GrantWriteACP/GrantFullControl; http {method: POST, uri: /{Bucket}/{Key+}?uploads, code: 200}. Same refusal: HTTP 400, Error.Code 'AccessControlListNotSupported', Error.Message 'The bucket does not allow ACLs'.
Emulator: answers HTTP 200 and mints an upload id.
Why: the client gets an upload id for a multipart write AWS would never have started, so every subsequent part and the completion diverge too.
Fix: CreateMultipartUpload's request validation in the s3 multipart handler — the ACL gate must run before the upload is created.
Traces: s3-acl-grant-sets-and-documents#task#17 (representative); cluster also covers s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#11 and #task#14, s3-grant-metadata-encryption-and-if-match-headers-beside-other-broken-headers-on-multipart-creates#task#22.

Cause 4 of 4: when CreateMultipartUpload carries BOTH ACL input and an unsupported checksum algorithm, the emulator reports the checksum fault instead of the ACL fault.
AWS: for a request that is both ACL-bearing against an ACL-disallowed bucket and carries an unsupported x-amz-checksum-algorithm, AWS evaluates the ACL/ownership gate first and answers HTTP 400 with Error.Code 'AccessControlListNotSupported' and Error.Message 'The bucket does not allow ACLs'.
Emulator: answers HTTP 400 but with Error.Code 'InvalidRequest' and Error.Message 'Checksum algorithm provided is unsupported. Please try again with any of the valid types: [CRC32, CRC32C, CRC64NVME, MD5, SHA1, SHA256, SHA512, XXHASH128, XXHASH3, XXHASH64]' — the right status, the wrong error class.
Why: a client that branches on Error.Code (retry-with-a-different-checksum vs stop-sending-ACLs) takes the wrong branch and retries forever against a gate that will never pass.
Fix: the check ordering in CreateMultipartUpload's request validation — the ownership/ACL gate must be evaluated ahead of checksum-algorithm validation.
Traces: s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#15 (representative); cluster also covers s3-acl-headers-on-object-writes-to-an-enforced-bucket#task#16, s3-grant-metadata-encryption-and-if-match-headers-beside-other-broken-headers-on-multipart-creates#task#27, #task#32 and #task#36.

Related open issues that do NOT cover these (different steps, no replay key for them): 20261231T212836Z-s3-2-net-new-causes-putobject-with-an.md and 20261230T182544Z-s3-request-header-validation-refuses-the-wrong-header.md.

## Evidence
Cause 1 — PutObject, fixture s3-acl-documents-as-returned step task#15: expected status 400, got 200; $.Error missing (expected {'Code': 'AccessControlListNotSupported', 'Message': 'The bucket does not allow ACLs', ...}, got None); $headers.content-type missing (expected 'application/xml', got None). 4 steps affected.
Cause 2 — CopyObject, fixture s3-acl-grant-sets-and-documents step task#16: expected 400, got 200; $.Error missing (expected Code 'AccessControlListNotSupported' / Message 'The bucket does not allow ACLs'). 3 steps affected.
Cause 3 — CreateMultipartUpload, fixture s3-acl-grant-sets-and-documents step task#17: expected 400, got 200; $.Error missing (same expected code/message). 4 steps affected.
Cause 4 — CreateMultipartUpload, fixture s3-acl-headers-on-object-writes-to-an-enforced-bucket step task#15: status 400 both sides; $.Error.Code expected 'AccessControlListNotSupported', got 'InvalidRequest'; $.Error.Message expected 'The bucket does not allow ACLs', got 'Checksum algorithm provided is unsupported. Please try again with any of the valid types: [CRC32, CRC32C, CRC64NVME, MD5, SHA1, SHA256, SHA512, XXHASH128, XXHASH3, XXHASH64]'. 5 steps affected.

## Steps to Reproduce
1. Create a bucket whose object-ownership setting disallows ACLs (BucketOwnerEnforced).
2. Cause 1: PUT /{bucket}/{key} with x-amz-acl or an x-amz-grant-* header. Expect 400 + XML Error AccessControlListNotSupported / 'The bucket does not allow ACLs'; observe 200.
3. Cause 2: PUT /{bucket}/{key}?x-id=CopyObject with x-amz-copy-source plus x-amz-acl or an x-amz-grant-* header. Expect the same 400; observe 200.
4. Cause 3: POST /{bucket}/{key}?uploads with x-amz-acl or an x-amz-grant-* header. Expect the same 400; observe 200.
5. Cause 4: repeat step 4 adding an unsupported x-amz-checksum-algorithm value. Expect Error.Code AccessControlListNotSupported; observe InvalidRequest with the checksum-algorithm sentence.
6. Or replay the fixtures/steps listed in the evidence.
