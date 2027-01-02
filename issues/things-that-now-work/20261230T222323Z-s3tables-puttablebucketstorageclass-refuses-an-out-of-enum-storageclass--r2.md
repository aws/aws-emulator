Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3tables.put-table-bucket-storage-class-invalid-value-rejected s3tables.put-table-bucket-storage-class-conflicting-active-tables-blocked
Issue-Shape-Id: com.amazonaws.s3tables#S3TableBuckets
Issue-Key: s3tables.put-table-bucket-storage-class-invalid-value-rejected|run#5|AssertionError|assert code == "ValidationException", f"expected ValidationException, got {code}"
Issue-Key: s3tables.put-table-bucket-storage-class-conflicting-active-tables-blocked|run#5|AssertionError|assert code == "ValidationException", f"code={code}"
Issue-Finder-Service: com.amazonaws.s3tables#S3TableBuckets
Issue-Trace-Services: com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: a88a87bad7dcd69e33e1549eed0ae4ee5a1275c3

# s3tables: PutTableBucketStorageClass refuses an out-of-enum storageClass with BadRequestException and a service-worded sentence instead of ValidationException with the enum-constraint message

> _Note: this issue was identified against the code base at commit `a88a87bad7dcd69e33e1549eed0ae4ee5a1275c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTableBucketStorageClass

## Description
Cause 1 of 1: PutTableBucketStorageClass rejects a `storageClassConfiguration.storageClass` value outside the modeled enum with the WRONG error code and the WRONG message. Failing checks: s3tables.put-table-bucket-storage-class-invalid-value-rejected, s3tables.put-table-bucket-storage-class-conflicting-active-tables-blocked.

AWS: `PutTableBucketStorageClassRequest.storageClassConfiguration` is required and targets `StorageClassConfiguration`, whose required member `storageClass` targets the enum `com.amazonaws.s3tables#StorageClass` with values [STANDARD, INTELLIGENT_TIERING] (Smithy: PutTableBucketStorageClass input; shape StorageClassConfiguration.storageClass -> StorageClass enum). The model declares BadRequestException/ConflictException/ForbiddenException/InternalServerErrorException/NotFoundException/TooManyRequestsException for the operation and does NOT declare ValidationException; the recorded behavior shows AWS refusing an unmodeled enum value at the framework validation boundary, BEFORE the operation's own refusals, with HTTP 400 and error code `ValidationException` carrying the standard AWS constraint sentence (recorded behavior only for the code and the sentence):
  "1 validation error detected: Value at 'storageClassConfiguration.storageClass' failed to satisfy constraint: Member must satisfy enum value set: [INTELLIGENT_TIERING, STANDARD]"
Message template: the fixed text is "<N> validation error[s] detected: Value at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [<comma-separated enum values>]". Its variable parts are the error count, the dotted input member path taken from the request (here `storageClassConfiguration.storageClass`), and the enum value list taken from the model (here `INTELLIGENT_TIERING, STANDARD`). The rejected value itself is NOT echoed. Nothing in a single recording — a bucket name, an ARN, a request id — is part of the template.

Emulator: the request is refused with error code `BadRequestException` and the service-local fixed sentence "The specified storage class is not valid." instead of `ValidationException` with the constraint sentence. Replay output: `AssertionError: expected ValidationException, got BadRequestException` and `AssertionError: code=BadRequestException`. The refusal is produced inside the handler: `crate::state::stored_storage_class` maps a value `StorageClass::from_wire` does not recognise to `state::INVALID_STORAGE_CLASS_MESSAGE`, and the handler lifts that string through its `bad_request(..)` constructor into `BadRequestException`.

Why: a client that distinguishes a malformed request from a service-side refusal keys on the error code. AWS answers an out-of-enum member with `ValidationException`, so SDK retry/branching code and user-facing error handling written against AWS never matches the emulator's `BadRequestException`, and the message the client surfaces names neither the offending member path nor the accepted values, so a caller cannot tell which member failed or what it may send. Both behavioral checks also assert, after the refusal, that the bucket's default storage class is unchanged and that a subsequent valid value (INTELLIGENT_TIERING) is accepted and read back by GetTableBucketStorageClass; those assertions are never reached while the code is wrong and must pass once it is fixed.

Fix: the input-validation boundary for this operation, not the handler body. The enum constraint on `storageClassConfiguration.storageClass` belongs to the centralized deserialize/validate walk that runs before `handle`, which should emit the modeled-enum `ValidationException` with the constraint message; the handler's own `bad_request`/`stored_storage_class` fallback should then no longer be the path an out-of-enum value takes. Any other operation in this service that takes a `StorageClassConfiguration` must refuse the same way.

Traces: s3tables.put-table-bucket-storage-class-invalid-value-rejected (asserts code at check line 33, message at line 37ff), s3tables.put-table-bucket-storage-class-conflicting-active-tables-blocked (asserts code at check line 30). Emulator code: services/service-com-amazonaws-s3tables-s3tablebuckets/src/ops/put_table_bucket_storage_class.rs lines 144-151 (`bad_request`) and 197-204 (the validate call), services/service-com-amazonaws-s3tables-s3tablebuckets/src/state.rs lines 1720-1732 (`stored_storage_class`) and line 2128 (`INVALID_STORAGE_CLASS_MESSAGE`).

## Evidence
Check s3tables.put-table-bucket-storage-class-invalid-value-rejected:
  request: PutTableBucketStorageClass(tableBucketARN=<created bucket arn>, storageClassConfiguration={"storageClass": "ULTRA_FAST_TIER"})
  expected: HTTP 400, Error.Code == "ValidationException", Error.Message == "1 validation error detected: Value at 'storageClassConfiguration.storageClass' failed to satisfy constraint: Member must satisfy enum value set: [INTELLIGENT_TIERING, STANDARD]"
  actual:   Error.Code == "BadRequestException" (AssertionError: expected ValidationException, got BadRequestException), Error.Message == "The specified storage class is not valid." (from state::INVALID_STORAGE_CLASS_MESSAGE)

Check s3tables.put-table-bucket-storage-class-conflicting-active-tables-blocked:
  request: PutTableBucketStorageClass(tableBucketARN=<created bucket arn>, storageClassConfiguration={"storageClass": "NOT_A_REAL_STORAGE_CLASS"})
  expected: Error.Code == "ValidationException" with the same constraint message
  actual:   AssertionError: code=BadRequestException

Smithy (services/service-com-amazonaws-s3tables-s3tablebuckets/smithy-model/com-amazonaws-s3tables-s3tablebuckets.json): StorageClass = enum [STANDARD, INTELLIGENT_TIERING]; StorageClassConfiguration.storageClass required; PutTableBucketStorageClass PUT /buckets/{tableBucketARN}/storage-class, success 200, modeled errors BadRequestException(400), ConflictException(409), ForbiddenException(403), InternalServerErrorException(500), NotFoundException(404), TooManyRequestsException(429).

## Steps to Reproduce
1. CreateTableBucket(name=<unique lowercase name>) and keep the returned arn.
2. GetTableBucketStorageClass(tableBucketARN=arn) and record storageClassConfiguration.storageClass.
3. Call PutTableBucketStorageClass(tableBucketARN=arn, storageClassConfiguration={"storageClass": "ULTRA_FAST_TIER"}) (any value outside [STANDARD, INTELLIGENT_TIERING]).
4. Observe the error code is BadRequestException with message "The specified storage class is not valid."; AWS answers ValidationException with "1 validation error detected: Value at 'storageClassConfiguration.storageClass' failed to satisfy constraint: Member must satisfy enum value set: [INTELLIGENT_TIERING, STANDARD]".
5. GetTableBucketStorageClass again — the default must be unchanged by the rejected call.
6. PutTableBucketStorageClass with a valid, distinct enum value (e.g. INTELLIGENT_TIERING) and re-read it — it must be accepted and returned.
