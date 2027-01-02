Issue-Source: trace-sweep-divergence
Issue-Trace: s3-directory-bucket-conditional-deletes-remaining-branches
Issue-Step: task#52
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-directory-bucket-conditional-deletes-remaining-branches s3-directory-bucket-size-and-time-conditioned-deletes s3-complete-multipart-whole-object-checksum-values s3-completion-type-on-uploads-without-checksum-and-put-if-match-lists s3-multipart-create-forms-part-digests-and-completion-orders s3-object-read-write-condition-orders
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|DeleteObject|4xx->2xx|$
Issue-Key: s3|DeleteObject|4xx->2xx|$headers.content-type
Issue-Key: s3|DeleteObject|4xx->2xx|status
Issue-Key: s3|CompleteMultipartUpload|4xx->2xx|$.Error
Issue-Key: s3|CompleteMultipartUpload|4xx->2xx|status
Issue-Key: s3|CopyObject|4xx->4xx|$.Error.Condition
Issue-Related: 20261225T220311Z-s3-5-net-new-wire-causes-browser-origin.md
Issue-Related: 20261229T125217Z-s3-bucket-level-deny-and-expected-bucket-owner.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: eafb8f8b8338890333dc14e39ae5c728a4948947

# s3 conditional deletes and multipart completion checksums are not enforced

> _Note: this issue was identified against the code base at commit `eafb8f8b8338890333dc14e39ae5c728a4948947`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteObject

## Description
The emulator treats conditional object deletes as unconditional and does not verify a whole-object checksum at multipart completion, so requests AWS refuses return success, and where a precondition does exist it is evaluated after an unrelated check. 4 causes, all in the object-mutation precondition/integrity path.

Cause 1 of 4: DeleteObject on a key that does not exist answers 204 instead of 404 NoSuchKey.
AWS: Smithy: DeleteObject, http {method: DELETE, uri: /{Bucket}/{Key+}?x-id=DeleteObject, code: 204}; input members IfMatch (@httpHeader If-Match), IfMatchLastModifiedTime (x-amz-if-match-last-modified-time), IfMatchSize (x-amz-if-match-size). For a CONDITIONAL delete (one of those members present) against a key that is absent, AWS does not return the unconditional 204: it answers HTTP 404 with Content-Type: application/xml and an XML Error whose Code is the fixed token 'NoSuchKey', whose Message is the fixed sentence 'The specified key does not exist.', and which carries a Key member holding the requested object key from the request. RequestId/HostId are per-run values.
Emulator: answers HTTP 204 with an empty body and no application/xml content-type — the absent key is reported as a successful delete.
Why: a client using a conditional delete to assert 'this exact object still exists and matches' cannot distinguish 'deleted as asserted' from 'was never there', so it proceeds on a false premise and its missing-key branch is never taken.
Fix: DeleteObject's handler in the s3 object path — when a conditional-delete member is present, object existence must be resolved and a missing key must produce the XML NoSuchKey refusal instead of the unconditional 204.
Traces: s3-directory-bucket-conditional-deletes-remaining-branches#task#52 (representative); cluster covers 10 steps, #task#52 through #task#59 of that fixture plus s3-directory-bucket-size-and-time-conditioned-deletes#task#31 and #task#32.

Cause 2 of 4: DeleteObject with an unsatisfied If-Match answers 204 instead of 412 PreconditionFailed.
AWS: with IfMatch (@httpHeader If-Match) supplied and the object's current ETag not matching, AWS answers HTTP 412 with Content-Type: application/xml and an XML Error whose Code is the fixed token 'PreconditionFailed', whose Message is the fixed sentence 'At least one of the pre-conditions you specified did not hold', and which carries a Condition member naming the header that failed — here the fixed header name 'If-Match'.
Emulator: answers HTTP 204 with an empty body — the object is deleted despite the failed precondition.
Why: this destroys data. A client guards a delete with If-Match precisely so a concurrently-modified object is NOT removed; the emulator removes it and reports success, so the lost-update protection the client believes it has does not exist.
Fix: DeleteObject's precondition evaluation in the s3 object handler — If-Match / x-amz-if-match-last-modified-time / x-amz-if-match-size must be compared against stored object state and a mismatch must abort the delete with the XML PreconditionFailed refusal carrying Condition.
Traces: s3-directory-bucket-size-and-time-conditioned-deletes#task#30.

Cause 3 of 4: CompleteMultipartUpload accepts a whole-object checksum that does not match the assembled object.
AWS: Smithy: CompleteMultipartUpload input members ChecksumCRC32/ChecksumCRC32C/ChecksumCRC64NVME/ChecksumSHA1/ChecksumSHA256/... (@httpHeader x-amz-checksum-*) and ChecksumType; http {method: POST, uri: /{Bucket}/{Key+}, code: 200}. When the supplied whole-object checksum does not equal the checksum computed over the assembled object, AWS answers HTTP 400 with an XML Error whose Code is the fixed token 'BadDigest' and whose Message is the sentence 'The <algorithm> you specified did not match the calculated checksum.' — fixed text around a variable naming the algorithm from the request's x-amz-checksum-<alg> header (the recorded step supplies crc32c, giving 'The crc32c you specified did not match the calculated checksum.').
Emulator: answers HTTP 200 with the completion result and no Error element — the mismatching checksum is not verified.
Why: the entire point of the whole-object checksum is end-to-end integrity; a client that corrupts a part and declares the original digest is told the upload completed, so corruption is committed as a valid object.
Fix: CompleteMultipartUpload's handler/validation in the s3 multipart path — compute the whole-object checksum over the assembled parts and compare it to the supplied x-amz-checksum-* value before finalizing, refusing with BadDigest on mismatch.
Traces: s3-complete-multipart-whole-object-checksum-values#task#11 (representative); cluster also covers s3-completion-type-on-uploads-without-checksum-and-put-if-match-lists#task#7 and s3-multipart-create-forms-part-digests-and-completion-orders#task#42.

Cause 4 of 4: CopyObject evaluates the destination encryption key before the copy-source precondition.
AWS: Smithy: CopyObject input members CopySourceIfMatch (@httpHeader x-amz-copy-source-if-match), CopySourceIfNoneMatch, CopySourceIfModifiedSince, CopySourceIfUnmodifiedSince, and SSEKMSKeyId (@httpHeader x-amz-server-side-encryption-aws-kms-key-id). When the copy-source precondition does not hold, AWS answers HTTP 412 with an XML Error whose Code is the fixed token 'PreconditionFailed', whose Message is the fixed sentence 'At least one of the pre-conditions you specified did not hold', and whose Condition member names the failing header — here the fixed header name 'x-amz-copy-source-If-Match'.
Emulator: answers HTTP 400 with Code 'KMS.NotFoundException' and a message of the form "Key '<kms-key-arn>' does not exist" (the ARN being the request's SSEKMSKeyId), and emits no Condition member — it resolves the destination KMS key first and never reaches the precondition.
Why: a client retrying a conditional copy branches on PreconditionFailed to re-read the source and retry; told instead that a KMS key is missing, it goes off to fix key configuration that is not the fault, and the copy-source guard is never observed to work.
Fix: the check ordering in CopyObject's handler — copy-source preconditions must be evaluated before destination-side SSE-KMS key resolution.
Traces: s3-object-read-write-condition-orders#task#18 (representative); cluster also covers #task#19 and #task#20 of that fixture.

## Evidence
Cause 1 — DeleteObject, fixture s3-directory-bucket-conditional-deletes-remaining-branches step task#52: expected 404, got 204; $ empty_body (expected {'Error': {'Code': 'NoSuchKey', 'Message': 'The specified key does not exist.', 'Key': <requested key>, ...}}, got {}); $headers.content-type missing (expected 'application/xml'). 10 steps affected.
Cause 2 — DeleteObject, fixture s3-directory-bucket-size-and-time-conditioned-deletes step task#30: expected 412, got 204; $ empty_body (expected {'Error': {'Code': 'PreconditionFailed', 'Message': 'At least one of the pre-conditions you specified did not hold', 'Condition': 'If-Match', ...}}, got {}); $headers.content-type missing.
Cause 3 — CompleteMultipartUpload, fixture s3-complete-multipart-whole-object-checksum-values step task#11: expected 400, got 200; $.Error missing (expected {'Code': 'BadDigest', 'Message': 'The crc32c you specified did not match the calculated checksum.', ...}, got None). 3 steps affected.
Cause 4 — CopyObject, fixture s3-object-read-write-condition-orders step task#18: expected 412, got 400; $.Error.Code expected 'PreconditionFailed', got 'KMS.NotFoundException'; $.Error.Message expected 'At least one of the pre-conditions you specified did not hold', got "Key 'arn:aws:kms:...:key/...' does not exist"; $.Error.Condition expected 'x-amz-copy-source-If-Match', got None. 3 steps affected.

## Steps to Reproduce
1. Cause 1: DELETE /{bucket}/{key} for a key that does not exist, supplying a conditional-delete header (If-Match, x-amz-if-match-size or x-amz-if-match-last-modified-time). Expect 404 + XML NoSuchKey carrying Key; observe 204 with an empty body.
2. Cause 2: PUT an object, then DELETE /{bucket}/{key} with If-Match set to an ETag that is not the object's. Expect 412 + XML PreconditionFailed with Condition 'If-Match' and the object still present; observe 204 and the object removed.
3. Cause 3: create a multipart upload, upload parts, then POST /{bucket}/{key}?uploadId=... with an x-amz-checksum-crc32c value that does not match the assembled object. Expect 400 BadDigest 'The crc32c you specified did not match the calculated checksum.'; observe 200.
4. Cause 4: PUT /{bucket}/{key}?x-id=CopyObject with an x-amz-copy-source-if-match that does not hold AND an x-amz-server-side-encryption-aws-kms-key-id naming a nonexistent key. Expect 412 PreconditionFailed with Condition 'x-amz-copy-source-If-Match'; observe 400 KMS.NotFoundException.
5. Or replay the fixtures/steps listed in the evidence.
