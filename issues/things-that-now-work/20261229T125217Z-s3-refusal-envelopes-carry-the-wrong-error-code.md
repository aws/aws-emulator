Issue-Source: trace-sweep-divergence
Issue-Trace: s3-wrong-document-roots-continued
Issue-Step: task#18
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-wrong-document-roots-continued s3-website-codes-retention-documents-and-lock-headers-without-lock s3-unparsable-documents-on-every-configuration-write s3-tagging s3-put-object-email-grantee-acl-refused-405-while-canonical-id-grant-lands s3-object-write-header-checks-on-multipart-copy-and-put s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts s3-annotations-delete-batches-restore-and-head-conditions
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.ETag
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.PartNumber
Issue-Key: s3|CompleteMultipartUpload|4xx->4xx|$.Error.UploadId
Issue-Key: s3|PutBucketTagging|2xx->4xx|$
Issue-Key: s3|PutBucketTagging|2xx->4xx|status
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Code
Issue-Key: s3|UpdateObjectEncryption|4xx->4xx|$.Error.Message
Issue-Key: s3|PutBucketTagging|4xx->4xx|$.Error.Message
Issue-Key: s3|PutObject|4xx->4xx|$.Error.Method
Issue-Key: s3|PutObject|4xx->4xx|$.Error.ResourceType
Issue-Key: s3|UploadPart|4xx->4xx|$.Error.Message
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error.Code
Issue-Key: s3|DeleteObjects|2xx->2xx|$.DeleteResult.Error.Message
Issue-Related: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md
Issue-Related: 20261217T210340Z-s3-sse-c-header-validation-returns-the-wrong.md
Issue-Related: 20261229T125217Z-s3-bucket-policy-explicit-deny-is-not-enforced.md
Issue-Related: 20261229T125217Z-s3-request-validation-runs-body-digest-checks-before.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: ad06bd777a4b36a63018d4fbd947fd9ebaa969f2

# s3 refusal envelopes carry the wrong error code and omit contextual members

> _Note: this issue was identified against the code base at commit `ad06bd777a4b36a63018d4fbd947fd9ebaa969f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteMultipartUpload

## Description
Refusals across several operations answer a different Error.Code than AWS, word the message in the emulator's own voice, or drop the contextual <Error> members (ArgumentName, ArgumentValue, Method, ResourceType, UploadId, PartNumber, ETag, TagKey, Content-MD5) that identify what was wrong. 10 causes.

Cause 1 of 10: CompleteMultipartUpload naming a part that was never uploaded, submitted inside a document with an unexpected root element.
  AWS: recorded behavior only. Recording: 400 Code 'InvalidPart', Message "One or more of the specified parts could not be found.  The part may not have been uploaded, or the specified entity tag may not match the part's entity tag." (fixed text, note the double space), with Error.UploadId, Error.PartNumber and Error.ETag taken from the request.
  Emulator: 400 MalformedXML 'The XML you provided was not well-formed or did not validate against our published schema' with none of those members - the root-element shape is rejected before the parts are resolved.
  Why: the client cannot see which part number/ETag was rejected.
  Fix: the CompleteMultipartUpload body parsing/validation and its error serializer.
  Traces: s3-wrong-document-roots-continued#task#18 (2 affected steps)

Cause 2 of 10: PutBucketTagging with an unexpected document root that AWS accepts.
  AWS: recording: 204 with an empty body - AWS tolerates the submitted root element.
  Emulator: 400 MalformedXML 'The XML you provided was not well-formed or did not validate against our published schema'.
  Why: a tagging write AWS accepts is refused, so the bucket's tags are never set.
  Fix: the PutBucketTagging body parser's root-element handling.
  Traces: s3-wrong-document-roots-continued#task#10 (2 affected steps)

Cause 3 of 10: PutObjectLegalHold with a LegalHold document missing its Status element.
  AWS: recording: 400 Code 'MalformedXML', Message 'The XML you provided was not well-formed or did not validate against our published schema' (fixed text).
  Emulator: 400 Code 'ValidationException' with a generated message naming the member and its enum values.
  Why: 'ValidationException' is not an S3 error code at all; S3 reports schema violations as MalformedXML, and an SDK's S3 error mapping does not recognise the emulator's code.
  Fix: the PutObjectLegalHold document validation - report schema violations as MalformedXML rather than through the generic structural validator.
  Traces: s3-website-codes-retention-documents-and-lock-headers-without-lock#task#19

Cause 4 of 10: UpdateObjectEncryption with an unparsable document.
  AWS: recording: 400 MalformedXML 'The XML you provided was not well-formed or did not validate against our published schema'.
  Emulator: 400 InvalidRequest with a long prose message about valid encryption types - the semantic check runs on an unparsed document.
  Why: the caller is told to pick a different encryption type when the document never parsed.
  Fix: parse-before-validate in the UpdateObjectEncryption handler.
  Traces: s3-unparsable-documents-on-every-configuration-write#task#22

Cause 5 of 10: PutBucketTagging with the same tag key twice.
  AWS: recording: 400 Message 'Cannot provide multiple Tags with the same key' (fixed text) with Error.TagKey set to the duplicated key from the request.
  Emulator: 400 Message 'System tags cannot be added/updated by requester' with Error.TagKey 'aws:reserved' - it reports a reserved-prefix violation that the request does not contain.
  Why: the caller is told about a tag key it never sent.
  Fix: duplicate-key detection in the PutBucketTagging validation, and the TagKey member it reports.
  Traces: s3-tagging#task#16

Cause 6 of 10: PutObject with an email-address grantee in an ACL grant header.
  AWS: recording: 405 MethodNotAllowed with Error.Method set to the request verb ('PUT') and Error.ResourceType set to 'ACL'.
  Emulator: 405 with the right code and message but neither member.
  Why: the client cannot tell which resource class the 405 refers to.
  Fix: the MethodNotAllowed serializer must populate Method from the request and ResourceType from the addressed subresource.
  Traces: s3-put-object-email-grantee-acl-refused-405-while-canonical-id-grant-lands#task#4

Cause 7 of 10: UploadPartCopy carrying x-amz-website-redirect-location.
  AWS: recording: 400 Code 'InvalidArgument', Message 'x-amz-website-redirect-location header is not supported for this operation.' (fixed text), with Error.ArgumentName 'x-amz-website-redirect-location' and Error.ArgumentValue set to the header value sent.
  Emulator: 200 - the header is silently ignored and the part copy succeeds.
  Why: the client believes a redirect location was recorded when nothing was.
  Fix: the UploadPartCopy header validation - reject the unsupported header.
  Traces: s3-object-write-header-checks-on-multipart-copy-and-put#task#34

Cause 8 of 10: UploadPartCopy whose x-amz-copy-source names an invalid versionId.
  AWS: recording: 400 Code 'InvalidArgument', Message 'Invalid version id specified' (fixed text), with Error.ArgumentName 'x-amz-copy-source' and Error.ArgumentValue set to the offending version id from the request.
  Emulator: 400 Code 'InvalidRequest', Message 'Invalid Request' with neither member.
  Why: a generic refusal that names neither the header nor the value.
  Fix: the copy-source parser in the UploadPartCopy handler and the InvalidArgument envelope it emits.
  Traces: s3-object-write-header-checks-on-multipart-copy-and-put#task#33

Cause 9 of 10: UploadPart with an invalid x-amz-checksum-crc64nvme value names the wrong header.
  AWS: recording: 400 Message 'Value for x-amz-checksum-crc64nvme header is invalid.' - fixed text 'Value for ' / ' header is invalid.' with the offending header NAME from the request in the middle.
  Emulator: the same template filled with 'x-amz-sdk-checksum-algorithm' instead of the checksum header actually at fault.
  Why: the caller corrects the wrong header.
  Fix: the header-validation error path in the UploadPart handler must carry the name of the header it rejected.
  Traces: s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts#task#41

Cause 10 of 10: DeleteObjects per-object error for an empty ETag condition.
  AWS: recording: 200 whose DeleteResult/Error entry carries Code 'InvalidArgument' and Message 'The value provided for the ETag field cannot be empty for this API.' (fixed text).
  Emulator: the per-object Error carries Code 'PreconditionFailed' and Message 'At least one of the pre-conditions you specified did not hold' - the empty condition is evaluated instead of rejected.
  Why: the client is told the object changed rather than that its request entry is malformed.
  Fix: per-object condition validation inside the DeleteObjects handler.
  Traces: s3-annotations-delete-batches-restore-and-head-conditions#task#14

Related open issues that do NOT cover these causes: 20261102T111455Z-s3-refusal-envelopes-omit-aws-contextual-error-members.md (owns the PutBucketEncryption/GetObject clusters only) and 20261228T183551Z-s3-bucket-subresource-documents-rejected-as-malformedxml-instead.md.

## Evidence
Replay clusters index 164,163,161,158,149,143,135,134,106,17 (service 's3', verdict 'mismatch', owned_by empty, stub_path empty).

CompleteMultipartUpload, s3-wrong-document-roots-continued#task#18: Code expected 'InvalidPart', got 'MalformedXML'; UploadId, PartNumber and ETag members missing.
PutBucketTagging, s3-wrong-document-roots-continued#task#10: status expected 204 with {}, got 400 MalformedXML.
PutObjectLegalHold, s3-website-codes-retention-documents-and-lock-headers-without-lock#task#19: Code expected 'MalformedXML', got 'ValidationException'; Message expected 'The XML you provided was not well-formed or did not validate against our published schema', got 'LegalHold names no Status: a legal hold configuration names the status to apply, one of ["OFF", "ON"]'.
UpdateObjectEncryption, s3-unparsable-documents-on-every-configuration-write#task#22: Code expected 'MalformedXML', got 'InvalidRequest'.
PutBucketTagging, s3-tagging#task#16: Message expected 'Cannot provide multiple Tags with the same key', got 'System tags cannot be added/updated by requester'; TagKey expected the duplicated key, got 'aws:reserved'.
PutObject, s3-put-object-email-grantee-acl-refused-405-while-canonical-id-grant-lands#task#4: $.Error.Method ('PUT') and $.Error.ResourceType ('ACL') missing.
UploadPartCopy, s3-object-write-header-checks-on-multipart-copy-and-put#task#34: status expected 400, got 200; whole InvalidArgument envelope for x-amz-website-redirect-location missing.
UploadPartCopy, ...#task#33: Code expected 'InvalidArgument', got 'InvalidRequest'; Message expected 'Invalid version id specified', got 'Invalid Request'; ArgumentName/ArgumentValue missing.
UploadPart, s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts#task#41: Message expected 'Value for x-amz-checksum-crc64nvme header is invalid.', got 'Value for x-amz-sdk-checksum-algorithm header is invalid.'
DeleteObjects, s3-annotations-delete-batches-restore-and-head-conditions#task#14: DeleteResult.Error.Code expected 'InvalidArgument', got 'PreconditionFailed'.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay s3-wrong-document-roots-continued (steps task#10, task#18), s3-website-codes-retention-documents-and-lock-headers-without-lock (task#19) and s3-unparsable-documents-on-every-configuration-write (task#22).
3. Replay s3-tagging (task#16) and s3-put-object-email-grantee-acl-refused-405-while-canonical-id-grant-lands (task#4).
4. Replay s3-object-write-header-checks-on-multipart-copy-and-put (task#33, task#34), s3-grant-metadata-encryption-and-checksum-headers-beside-other-broken-headers-on-copies-and-parts (task#41) and s3-annotations-delete-batches-restore-and-head-conditions (task#14).
