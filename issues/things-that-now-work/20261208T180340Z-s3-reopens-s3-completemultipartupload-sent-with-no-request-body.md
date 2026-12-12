Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.complete-multipart-without-a-request-body-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.complete-multipart-without-a-request-body-rejected|run#15|AssertionError|assert result == ("InvalidRequest", _NEEDS_A_PART, 400), (
Issue-Commit: 14d1d9f515e794d08e961e894b700c4cebba0d79

# REOPENS: s3 CompleteMultipartUpload sent with NO request body is refused MalformedXML instead of AWS's InvalidRequest "You must specify at least one part"

> _Note: this issue was identified against the code base at commit `14d1d9f515e794d08e961e894b700c4cebba0d79`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteMultipartUpload

## Description
REOPENS 20261207T132623Z-s3-completemultipartupload-with-an-empty-part-list-is.md: its fix left the call refused. That issue asked for the EMPTY-part-list payload (a CompleteMultipartUpload XML element carrying no Part child) to be classified MalformedXML instead of InvalidRequest. The fix was applied to the whole refusal class, so the DIFFERENT case of no request payload at all — which AWS answers with InvalidRequest "You must specify at least one part" — now also answers MalformedXML. One cause, one failing check.

Cause 1 of 1: CompleteMultipartUpload with the httpPayload member omitted entirely is classified as an XML schema-validation failure. Failing check: s3.complete-multipart-without-a-request-body-rejected.

AWS: Smithy com.amazonaws.s3#CompleteMultipartUpload is POST /{Bucket}/{Key+}?uploadId=..., its MultipartUpload member (xmlName CompleteMultipartUpload) is the httpPayload and is NOT required, and the operation models no errors — so the error class is recorded behavior only. The recording pins, for a request that sends no payload at all, HTTP 400 with error Code "InvalidRequest" and Message "You must specify at least one part". That message is entirely fixed text for this error class: it interpolates nothing from the request or from state, so it is reproduced verbatim. AWS reserves Code "MalformedXML" with the fixed sentence "The XML you provided was not well-formed or did not validate against our published schema" for a payload that IS present but does not validate (for example the empty-part-list body of the reopened issue). The refusal is side-effect free: the key stays absent (HeadObject 404), the upload stays open and ListParts still reports the uploaded part, and a later completion naming that part succeeds and stores its bytes.

Emulator: the no-payload completion is refused HTTP 400 with Code "MalformedXML" and Message "The XML you provided was not well-formed or did not validate against our published schema". The status is right; the code and the message are not. Because the check aborts on that triple, the follow-on requirements (key absent, part retained, later completion storing the bytes) were not exercised in this run and are unverified either way.

Why: a client branches on the error CODE. "No part list was sent" and "the part list I sent does not validate" are distinct repair paths — the first means the manifest was never attached (an SDK/marshalling or control-flow bug in the caller), the second means the manifest contents are wrong. Collapsing both into MalformedXML sends code-driven retry/repair logic, SDK error mappers and message-matching assertions down the wrong branch, and the two cases can no longer be told apart at all against the emulator.

Fix: the CompleteMultipartUpload handler's payload validation in the s3 service crate — split the two refusal classes: an ABSENT payload (no body) answers Code InvalidRequest with the fixed sentence "You must specify at least one part" at HTTP 400, while a PRESENT payload that does not validate against the published schema (including one with no Part element) keeps Code MalformedXML with its own fixed sentence. Both must stay side-effect free.

Traces: s3.complete-multipart-without-a-request-body-rejected (replay report, service heading s3).

## Evidence
Failing check (verdict: mismatch): s3.complete-multipart-without-a-request-body-rejected
  File "run.py", line 461, in <lambda>
  File "check_s3_complete_multipart_without_a_request_body_rejected.py", line 80, in run
  assert result == ("InvalidRequest", _NEEDS_A_PART, 400), (
  AssertionError: a completion with no part list must be refused InvalidRequest/400 'You must specify at least one part'; got ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema', 400)

Expected (recorded behavior; CompleteMultipartUpload models no errors):
  HTTP status 400
  Error Code: InvalidRequest
  Error Message: You must specify at least one part        <- fixed text in full, nothing interpolated
Actual from the emulator:
  HTTP status 400 (correct)
  Error Code: MalformedXML
  Error Message: The XML you provided was not well-formed or did not validate against our published schema   <- AWS's wording for a PRESENT but invalid payload, not for an absent one

Not reached because the check aborts on the refusal classification: HeadObject must answer 404 for the key, ListParts must still report (PartNumber 1, <etag>), and a completion naming that part must succeed and return the part's bytes on GetObject.

Related: the fixed issue 20261207T132623Z-s3-completemultipartupload-with-an-empty-part-list-is.md covers the complementary case (MultipartUpload={"Parts": []} -> MalformedXML); its two checks pass, so the classification has simply been widened over the no-payload case as well.

## Steps to Reproduce
Boot the emulator and replay s3.complete-multipart-without-a-request-body-rejected from suite simparity-behavioral-aws-v1, or by hand:
1. s3:CreateBucket (general-purpose bucket; add CreateBucketConfiguration.LocationConstraint outside us-east-1).
2. s3:CreateMultipartUpload(Bucket=<bucket>, Key=<key>) -> UploadId; ListMultipartUploads shows it as the key's only open upload.
3. s3:UploadPart(Bucket=<bucket>, Key=<key>, UploadId=<id>, PartNumber=1, Body=<~1.7 KiB>) -> ETag.
4. s3:CompleteMultipartUpload(Bucket=<bucket>, Key=<key>, UploadId=<id>) with NO MultipartUpload member — i.e. the POST carries no request payload at all.
   AWS: HTTP 400, Code InvalidRequest, Message "You must specify at least one part".
   Emulator: HTTP 400, Code MalformedXML, Message "The XML you provided was not well-formed or did not validate against our published schema".
5. Confirm the refusal is side-effect free: HeadObject(<bucket>,<key>) -> 404; ListMultipartUploads still lists <id>; ListParts still reports (1, <etag>); then CompleteMultipartUpload with MultipartUpload={"Parts":[{"PartNumber":1,"ETag":<etag>}]} succeeds and GetObject returns exactly the uploaded bytes.
6. Contrast with MultipartUpload={"Parts": []} on a second upload, which must stay MalformedXML — the two classes must not share one answer.
