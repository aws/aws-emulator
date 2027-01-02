Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.layer-publish-unknown-storage-mode-rejected-mints-no-version
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|PublishLayerVersion|InvalidParameterValueException
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: edcf8e6c84c95973629e17fa23e50107e6d39f0b

# lambda: PublishLayerVersion refuses a ZipFile layer whose Content.S3ObjectStorageMode is COPY with InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `edcf8e6c84c95973629e17fa23e50107e6d39f0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishLayerVersion

## Description
Cause 1 of 1: PublishLayerVersion treats Content.S3ObjectStorageMode as an S3-location member and refuses it whenever Content.ZipFile is present, so a direct layer upload that names the default storage mode explicitly cannot be published at all.

AWS: Smithy (service-com-amazonaws-lambda-awsgirapiservice): PublishLayerVersion.Content is required and targets LayerVersionContentInput, whose members are S3Bucket, S3Key, S3ObjectVersion, S3ObjectStorageMode and ZipFile. S3ObjectStorageMode targets the enum S3ObjectStorageMode with values [COPY, REFERENCE], documented as "COPY (default) - Uploads a copy of your layer archive to Lambda" / "REFERENCE - Lambda references the layer archive from the specified Amazon S3 bucket". S3ObjectStorageMode is therefore NOT part of the S3-location group that ZipFile excludes: AWS accepts Content={ZipFile=<archive>, S3ObjectStorageMode="COPY"} and answers 201 with the layer's first version (Version 1), and GetLayerVersion then reports Content.CodeSize equal to the number of bytes uploaded. For a value outside the enum AWS answers HTTP 400 with error code ValidationException and the message "1 validation error detected: Value '<value>' at 'content.s3ObjectStorageMode' failed to satisfy constraint: Member must satisfy enum value set: [REFERENCE, COPY]" — everything but <value> is fixed text, and <value> is the rejected value copied from the request — and mints no version, so the next accepted publish is still version 1.

Emulator: a PublishLayerVersion whose Content carries both ZipFile and S3ObjectStorageMode="COPY" is refused with HTTP 400, error code InvalidParameterValueException and the message "Please do not provide other FunctionCode parameters when providing a ZipFile." No version is minted and the refusal escapes the check as an unhandled ClientError (verdict: error). The message is also mis-worded for this operation: it names "FunctionCode", a function-code concept, while the member in question belongs to a layer's LayerVersionContentInput.

Why: a client that uploads a layer archive directly and states the default storage mode explicitly — as the SDK documentation invites — gets its publish refused and can never create the layer version. Any caller that passes Content through generically (a deploy tool that always emits S3ObjectStorageMode) is blocked on every layer, and the error code it sees (InvalidParameterValueException) is not the code AWS uses for a bad member of this structure (ValidationException) either.

Fix: PublishLayerVersion's request validation for Content — the ZipFile/S3-location mutual-exclusion rule must not count S3ObjectStorageMode as an S3-location member, and an out-of-enum S3ObjectStorageMode must be refused by enum validation as ValidationException with AWS's "1 validation error detected: ..." wording rather than by the mutual-exclusion rule.

Traces: failing check lambda.layer-publish-unknown-storage-mode-rejected-mints-no-version (verdict: error).

## Evidence
Expected (AWS, recorded): publish_layer_version(LayerName=<layer>, Content={"ZipFile": <zip bytes>, "S3ObjectStorageMode": "COPY"}) -> 201, Version 1; get_layer_version(VersionNumber=1).Content.CodeSize == len(<zip bytes>); list_layer_versions -> [1]. A preceding publish with S3ObjectStorageMode="MOVE" -> HTTP 400 ValidationException, "1 validation error detected: Value 'MOVE' at 'content.s3ObjectStorageMode' failed to satisfy constraint: Member must satisfy enum value set: [REFERENCE, COPY]", and no version minted.

Actual (emulator): the COPY publish raises botocore.errorfactory.InvalidParameterValueException: An error occurred (InvalidParameterValueException) when calling the PublishLayerVersion operation: Please do not provide other FunctionCode parameters when providing a ZipFile. The error is raised out of client.py _make_api_call and escapes the check, so no layer version is ever created.

## Steps to Reproduce
1. Build a small zip archive (e.g. containing python/storage_probe.py).
2. Call lambda PublishLayerVersion with LayerName=<new layer name>, Description="sim2real storage mode", Content={"ZipFile": <archive bytes>, "S3ObjectStorageMode": "COPY"}.
3. Observe HTTP 400 InvalidParameterValueException "Please do not provide other FunctionCode parameters when providing a ZipFile." instead of a 201 carrying Version 1.
4. Repeat step 2 with S3ObjectStorageMode="MOVE" and observe the refusal is not the ValidationException/"1 validation error detected: Value 'MOVE' at 'content.s3ObjectStorageMode' ..." shape AWS answers.
5. Replay check lambda.layer-publish-unknown-storage-mode-rejected-mints-no-version.
