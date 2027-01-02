Issue-Source: trace-sweep-divergence
Issue-Trace: s3-acls-and-ownership-1
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3-acls-and-ownership-1 s3-ownership-controls-and-acl-document-shapes s3-put-bucket-acl-canned-owner-enforced s3-sync-canned-acl-choices-on-enforced-bucket s3-bucket-and-object-acls-under-ownership-controls
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|PutBucketAcl|4xx->4xx|$.Error.ArgumentName
Issue-Key: s3|PutBucketAcl|4xx->4xx|$.Error.Code
Issue-Key: s3|CopyObject|2xx->4xx|$.CopyObjectResult
Issue-Key: s3|CopyObject|2xx->4xx|$headers.x-amz-server-side-encryption
Issue-Key: s3|CopyObject|2xx->4xx|status
Issue-Key: s3|GetObjectAcl|2xx->4xx|$.AccessControlPolicy
Issue-Key: s3|GetObjectAcl|2xx->4xx|status
Issue-Related: 20261224T182622Z-s3-refusals-answer-the-wrong-error-code-and.md
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 1fa44aa654b9ac5784e8670be9865fc2ef15cbfb

# s3 ACL and Object Ownership enforcement answers wrong errors and refuses allowed writes

> _Note: this issue was identified against the code base at commit `1fa44aa654b9ac5784e8670be9865fc2ef15cbfb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutBucketAcl

## Description
This bundle carries 4 causes in the S3 access-control / S3 Object Ownership path. The emulator mislabels the offending member in ACL-document refusals, uses the wrong error class when ACLs are disabled on a bucket, refuses a copy that BucketOwnerEnforced actually permits, and then cannot read back an object ACL at all.

Cause 1 of 4: PutBucketAcl ACL-document refusal names the wrong argument.
AWS: Smithy: PutBucketAcl, PUT /{Bucket}?acl, AccessControlPolicy is the httpPayload (shape AccessControlPolicy -> AccessControlList -> Grant -> Grantee). When a Grantee of type CanonicalUser carries an unusable ID, S3 answers 400 InvalidArgument and the Error document's ArgumentName identifies the member by its XML path within the ACL document, i.e. the fixed text 'CanonicalUser/ID'. The ArgumentName is a requirement: it is the element path S3 names for that grantee type, not the lower-cased local attribute name.
Emulator: answers the right status (400) but puts 'id' in $.Error.ArgumentName instead of 'CanonicalUser/ID'.
Why: a client that branches on Error.ArgumentName to point the user at the failing grantee (and the SDK/CLI error renderers that echo it) is told a member named 'id' is wrong; no such member exists in the ACL document, so the diagnostic is unactionable and any test asserting on the member path fails.
Fix: the PutBucketAcl handler's ACL-document validation — the grantee-validation branch that populates ArgumentName must emit the grantee element path for that Grantee type rather than the attribute's local name.
Traces: s3-acls-and-ownership-1#task#12.

Cause 2 of 4: PutBucketAcl on a BucketOwnerEnforced bucket answers InvalidArgument with an empty message instead of AccessControlListNotSupported.
AWS: Smithy: ObjectOwnership enum values BucketOwnerPreferred | ObjectWriter | BucketOwnerEnforced; the shape documents that under BucketOwnerEnforced 'Access control lists (ACLs) are disabled and no longer affect permissions' and that the bucket only accepts requests that do not specify an ACL. Recorded behavior: a PutBucketAcl against such a bucket is refused 400 with Error.Code 'AccessControlListNotSupported' and Error.Message 'The bucket does not allow ACLs' — that message is entirely fixed text, with no request- or state-derived parts.
Emulator: returns 400 with Error.Code 'InvalidArgument' and Error.Message '' (empty).
Why: AccessControlListNotSupported is the code callers and SDK helpers key on to detect that a bucket has ACLs disabled and fall back to a policy-based grant; seeing InvalidArgument they conclude their ACL document was malformed and retry it forever. The empty Message also leaves the CLI printing a refusal with no explanation at all.
Fix: the PutBucketAcl handler's ownership-controls gate — when the bucket's ObjectOwnership is BucketOwnerEnforced the refusal must be classified AccessControlListNotSupported with the fixed message, ahead of the generic argument validation that currently swallows it.
Traces: s3-ownership-controls-and-acl-document-shapes#task#20, s3-put-bucket-acl-canned-owner-enforced#task#5.

Cause 3 of 4: CopyObject carrying a canned ACL into a BucketOwnerEnforced bucket is refused instead of succeeding.
AWS: Smithy: CopyObject input ACL -> ObjectCannedACL via header x-amz-acl; PUT /{Bucket}/{Key+}?x-id=CopyObject, success code 200 with the CopyObjectResult payload (LastModified, ETag, checksum members) plus the x-amz-server-side-encryption response header. Per the ObjectOwnership documentation a BucketOwnerEnforced bucket still accepts writes whose ACL specifies bucket-owner-full-control or otherwise grants the owner the same permissions; those canned-ACL choices are accepted, not refused.
Emulator: answers 400, with no CopyObjectResult body and no x-amz-server-side-encryption header.
Why: every copy that an SDK or `aws s3 sync` issues with a canned ACL against an ACL-disabled bucket fails, so the object is never created. Downstream reads of the destination key then 404 (see Cause 4), turning one wrong refusal into a cascade of missing objects.
Fix: the CopyObject handler's ownership/ACL gate — the enforced-ownership check must admit the owner-equivalent canned ACL values instead of rejecting any request that carries x-amz-acl.
Traces: s3-sync-canned-acl-choices-on-enforced-bucket#task#9, s3-sync-canned-acl-choices-on-enforced-bucket#task#11.

Cause 4 of 4: GetObjectAcl cannot read back the ACL of an existing object.
AWS: Smithy: GetObjectAcl, GET /{Bucket}/{Key+}?acl, success 200 with output shape GetObjectAclOutput serialized as <AccessControlPolicy> carrying Owner and Grants (xmlName AccessControlList); its only modeled error is NoSuchKey (404), which applies when the key does not exist. For an object in an ACL-disabled bucket S3 reports the bucket owner as Owner and a single Grant to that canonical user with Permission FULL_CONTROL.
Emulator: answers 404 and serves no AccessControlPolicy document.
Why: a client reading an object's effective ACL — the normal way to confirm ownership after a write or a copy — is told the object does not exist, which is a different fault than 'this bucket has ACLs disabled' and misleads any audit or migration tool that walks object ACLs.
Fix: the GetObjectAcl handler and the object-ACL state it reads — an object must carry a synthesized owner-FULL_CONTROL ACL under BucketOwnerEnforced rather than having no ACL record for the lookup to find. Note this cause is partly masked by Cause 3 in the sync fixtures (the object is missing because the copy was refused); the standalone bucket-and-object-ACL fixture shows it independently.
Traces: s3-bucket-and-object-acls-under-ownership-controls#task#30, s3-sync-canned-acl-choices-on-enforced-bucket#task#10, s3-sync-canned-acl-choices-on-enforced-bucket#task#12.

## Evidence
Cause 1 — PutBucketAcl, fixture s3-acls-and-ownership-1 step task#12: status 400 both sides; $.Error.ArgumentName expected 'CanonicalUser/ID', got 'id'.

Cause 2 — PutBucketAcl, fixture s3-ownership-controls-and-acl-document-shapes step task#20 (also s3-put-bucket-acl-canned-owner-enforced#task#5): status 400 both sides; $.Error.Code expected 'AccessControlListNotSupported', got 'InvalidArgument'; $.Error.Message expected 'The bucket does not allow ACLs', got '' (empty string).

Cause 3 — CopyObject, fixture s3-sync-canned-acl-choices-on-enforced-bucket step task#9 (also task#11): status expected 200, got 400; $.CopyObjectResult missing (expected a structure with LastModified, ETag, ChecksumCRC32, ChecksumType FULL_OBJECT); response header x-amz-server-side-encryption missing (expected 'AES256').

Cause 4 — GetObjectAcl, fixture s3-bucket-and-object-acls-under-ownership-controls step task#30 (also s3-sync-canned-acl-choices-on-enforced-bucket#task#10 and #task#12): status expected 200, got 404; $.AccessControlPolicy missing (expected Owner.ID plus AccessControlList.Grant with Grantee.ID and Permission 'FULL_CONTROL'); got no document.

## Steps to Reproduce
1. Replay the wire corpus simparity-wire-aws-v1 against the emulator built from this checkout.
2. Cause 1: fixture s3-acls-and-ownership-1, step task#12 — PutBucketAcl with an AccessControlPolicy whose CanonicalUser grantee ID is unusable; inspect Error.ArgumentName in the 400 body.
3. Cause 2: fixture s3-ownership-controls-and-acl-document-shapes, step task#20 — create/configure a bucket with ObjectOwnership BucketOwnerEnforced, then PutBucketAcl against it; inspect Error.Code and Error.Message.
4. Cause 3: fixture s3-sync-canned-acl-choices-on-enforced-bucket, step task#9 — CopyObject into the enforced bucket with an x-amz-acl canned ACL; observe 400 instead of 200 + CopyObjectResult.
5. Cause 4: fixture s3-bucket-and-object-acls-under-ownership-controls, step task#30 — GetObjectAcl on an existing object in that bucket; observe 404 instead of the AccessControlPolicy document.
