Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.create-bucket-unlisted-bucket-type-rejected s3.s3-old-buckets-create-without-location-constraint-on-a-regional-endpoint-rejected s3.s3-txtsim-create-bucket-without-regional-constraint-rejected
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.create-bucket-unlisted-bucket-type-rejected|run#5|AssertionError|assert (code, message) == ("MalformedXML", SCHEMA_REFUSAL), (
Issue-Key: s3.s3-old-buckets-create-without-location-constraint-on-a-regional-endpoint-rejected|run#6|AssertionError|assert (code, status) == ("IllegalLocationConstraintException", 400), (
Issue-Key: s3.s3-txtsim-create-bucket-without-regional-constraint-rejected|run#8|AssertionError|assert code == "IllegalLocationConstraintException", (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# s3 CreateBucket request-validation refusals: an out-of-enum Bucket.Type answers InvalidRequest instead of MalformedXML, and a bodyless create on a regional endpoint answers MissingRequestBodyError instead of IllegalLocationConstraintException

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBucket

## Description
Two distinct root causes under the suite's `s3` heading, both in CreateBucket's request validation. Both must be closed before this issue is submitted.

Cause 1 of 2: CreateBucket refuses a CreateBucketConfiguration.Bucket.Type value outside the modeled enum with a service-shaped InvalidRequest instead of the payload-schema refusal.
  AWS: Smithy: CreateBucket takes `CreateBucketConfiguration` as its httpPayload (xmlName `CreateBucketConfiguration`); `CreateBucketConfiguration$Bucket` targets `BucketInfo`, whose `Type` member targets the enum `com.amazonaws.s3#BucketType` with exactly one value, `Directory`. Only `BucketAlreadyExists` and `BucketAlreadyOwnedByYou` are modeled errors, so the refusal code is recorded behavior only. Recorded behavior: a `Type` outside that enum is a BODY that does not validate against the published schema, so S3 answers HTTP 400 with error code `MalformedXML` and the message `The XML you provided was not well-formed or did not validate against our published schema` — entirely fixed text, with no part taken from the request — and creates nothing (HeadBucket on the name then answers 404).
  Emulator: the same request is refused with error code `InvalidRequest` and the message `Invalid Bucket Type value for Bucket configuration.` — an emulator-authored sentence that names the rejected member rather than AWS's schema sentence, and a code from a different refusal class.
  Why: a client that distinguishes a malformed request document (fix the XML you sent) from a semantically invalid request (fix the argument values) is told the wrong thing; directory-bucket provisioning code that branches on `MalformedXML` to re-serialize its CreateBucketConfiguration never takes that branch, and error-handling that treats `InvalidRequest` as retryable-after-reconfiguration loops.
  Fix: the CreateBucket handler's payload validation — enum membership on `BucketInfo$Type` must be enforced as part of validating the `CreateBucketConfiguration` document against the schema, raising `MalformedXML` with AWS's fixed sentence, in the same path that the already-fixed name/body-shape mismatch now uses. The fixed issue 20261221T005927Z-s3-2-net-new-causes-copyobject-echoes-the.md (Cause 2) made the name/body-shape mismatch answer MalformedXML, but it does not carry this check's replay key and the out-of-enum Type value still takes the InvalidRequest path.
  Traces: s3.create-bucket-unlisted-bucket-type-rejected

Cause 2 of 2: CreateBucket sent to a non-us-east-1 endpoint with no CreateBucketConfiguration at all is refused as a missing body instead of as an incompatible location constraint.
  AWS: Smithy: `CreateBucketConfiguration` is NOT a required member of `CreateBucketRequest`, so a request carrying no payload is well-formed on the wire; the refusal is therefore recorded behavior only. Recorded behavior: on a region-specific endpoint (any region other than us-east-1) a CreateBucket with no LocationConstraint is refused with HTTP 400 and error code `IllegalLocationConstraintException`, carrying the message `The unspecified location constraint is incompatible for the region specific endpoint this request was sent to.` — entirely fixed text, with no part taken from the request or from state — and nothing is created (the name does not appear in ListBuckets). The same name with the matching `CreateBucketConfiguration={"LocationConstraint": <that region>}` then creates successfully and ListBuckets/GetBucketLocation report that region.
  Emulator: the same request is refused HTTP 400 with error code `MissingRequestBodyError`, i.e. the absent payload is judged as a protocol-level missing body before any endpoint/location reconciliation is attempted. (Both failing checks assert on code and status first, so the emulator's message text for this code is not captured in the replay output; the code and status alone diverge.)
  Why: `MissingRequestBodyError` tells a client its request was malformed, when the request is well-formed and the account/endpoint pairing is what S3 objects to. Provisioning code that catches `IllegalLocationConstraintException` to retry with an explicit LocationConstraint — the documented remedy — never retries, and an SDK user reading the error concludes the SDK serialized the call wrongly. It also shows the handler treats an omitted optional payload as a protocol error, which is wrong for every bodyless CreateBucket.
  Fix: the CreateBucket handler's validation order and its endpoint/location reconciliation — an omitted `CreateBucketConfiguration` must be accepted as absent (it is optional) and then reconciled against the endpoint's region, raising `IllegalLocationConstraintException` with AWS's fixed sentence on a non-us-east-1 endpoint, instead of being rejected as a missing request body.
  Traces: s3.s3-old-buckets-create-without-location-constraint-on-a-regional-endpoint-rejected, s3.s3-txtsim-create-bucket-without-regional-constraint-rejected

## Evidence
Cause 1 — out-of-enum Bucket.Type (check s3.create-bucket-unlisted-bucket-type-rejected):
  request: CreateBucket(Bucket='<fresh-name>', CreateBucketConfiguration={'LocationConstraint': <region>, 'Bucket': {'Type': 'GeneralPurpose'}})
  expected: ('MalformedXML', 'The XML you provided was not well-formed or did not validate against our published schema')
  actual:   AssertionError: expected MalformedXML with the schema message, got 'InvalidRequest': 'Invalid Bucket Type value for Bucket configuration.'
  (The bucket name in the request is a per-run value; the requirement is the code and the fixed sentence, which carries no request-derived part.)

Cause 2 — bodyless create on a regional endpoint:
  s3.s3-old-buckets-create-without-location-constraint-on-a-regional-endpoint-rejected
    request: CreateBucket(Bucket='<fresh-name>') against the us-west-2 endpoint, no CreateBucketConfiguration
    expected: ('IllegalLocationConstraintException', 400) with the message 'The unspecified location constraint is incompatible for the region specific endpoint this request was sent to.'
    actual:   AssertionError: CreateBucket with no LocationConstraint via us-west-2 must be rejected IllegalLocationConstraintException/400; got 'MissingRequestBodyError'/400
  s3.s3-txtsim-create-bucket-without-regional-constraint-rejected
    request: CreateBucket(Bucket='<fresh-name>-west') against the us-west-2 endpoint, no CreateBucketConfiguration
    expected: code 'IllegalLocationConstraintException' with the same fixed message
    actual:   AssertionError: CreateBucket at us-west-2 with no constraint returned 'MissingRequestBodyError'; real S3 returns IllegalLocationConstraintException
  (The region in the message is NOT interpolated — AWS's sentence is fixed text. The bucket names are per-run values.)

## Steps to Reproduce
Cause 1:
1. Call CreateBucket with a fresh, structurally valid general-purpose bucket name and CreateBucketConfiguration={'LocationConstraint': <endpoint region>, 'Bucket': {'Type': 'GeneralPurpose'}} ('GeneralPurpose' is outside com.amazonaws.s3#BucketType, whose only value is 'Directory').
2. Read the error: the emulator answers code 'InvalidRequest' / 'Invalid Bucket Type value for Bucket configuration.' instead of 'MalformedXML' / 'The XML you provided was not well-formed or did not validate against our published schema'.
3. HeadBucket on the same name must answer 404 (nothing created) — this part already holds.

Cause 2:
4. Build an s3 client pinned to a non-us-east-1 region (e.g. us-west-2) and call CreateBucket(Bucket='<fresh-name>') with NO CreateBucketConfiguration.
5. Read the error: the emulator answers 400 'MissingRequestBodyError' instead of 400 'IllegalLocationConstraintException' with 'The unspecified location constraint is incompatible for the region specific endpoint this request was sent to.'
6. Confirm the name is absent from ListBuckets, then call CreateBucket on the same name with CreateBucketConfiguration={'LocationConstraint': 'us-west-2'} — the positive control must succeed and GetBucketLocation must report 'us-west-2'.
