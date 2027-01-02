Issue-Source: trace-sweep-divergence
Issue-Trace: glue-create-udf-rejects-database-and-catalog-id-past-255
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-create-udf-rejects-database-and-catalog-id-past-255 glue-user-defined-function-database-scope-and-not-found
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateUserDefinedFunction|4xx->4xx|$.Message
Issue-Key: glue|CreateUserDefinedFunction|4xx->4xx|$.__type
Issue-Key: glue|DeleteUserDefinedFunction|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 75b0b94a1201cdea41278de71ed34eccd57b049c

# Glue UserDefinedFunction not-found refusals report the wrong error type and message

> _Note: this issue was identified against the code base at commit `75b0b94a1201cdea41278de71ed34eccd57b049c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserDefinedFunction

## Description
2 causes, one fault: the user-defined-function operations do not raise Glue's EntityNotFoundException with the service's not-found text when the named database or function does not exist. Both causes must be closed before submitting.

Cause 1 of 2: CreateUserDefinedFunction against a database that does not exist (fixture glue-create-udf-rejects-database-and-catalog-id-past-255, step task#2; the same cluster also covers step task#3 of that fixture). AWS: the request is refused HTTP 400 with __type 'EntityNotFoundException' and Message 'Database <databaseName> not found.' — fixed text 'Database ' + ' not found.' around the DatabaseName taken from the request. Smithy: CreateUserDefinedFunction binds EntityNotFoundException (client, httpError 400) and does NOT bind ValidationException at all; DatabaseName is @required with @length 1..255, so a name inside that bound that simply names no database is a not-found, not an input-validation failure. Emulator: answers 400 with __type 'ValidationException' and no Message member at all. Why: an SDK client catches EntityNotFoundException to create the missing database and retry; it gets an exception class the operation does not even model, with no message to fall back on, so the retry path never runs and the error is unclassifiable. Fix: the CreateUserDefinedFunction handler's database-existence check (it must raise EntityNotFoundException after the input-length gate, and populate Message), not the length validation.

Cause 2 of 2: DeleteUserDefinedFunction for a function that does not exist in an existing database (fixture glue-user-defined-function-database-scope-and-not-found, step task#7). AWS: HTTP 400 with the message 'Function <functionName> not found' — fixed text 'Function ' + ' not found' around the FunctionName taken from the request (Smithy: DeleteUserDefinedFunction binds EntityNotFoundException, client, httpError 400). Emulator: answers 400 with the emulator-authored fixed text 'Cannot find function.', which names neither the function nor the request's value. Why: a client (or a human reading the log) cannot tell WHICH function was missing, and a client matching on AWS's message text does not match. Fix: the DeleteUserDefinedFunction handler's not-found path (message construction), in the UDF state lookup.

Neither cause is owned by an open issue (owned_by was empty for both clusters in the replay report).

## Evidence
glue-create-udf-rejects-database-and-catalog-id-past-255#task#2 (CreateUserDefinedFunction), expected status 400, actual 400:
  $.__type: value_mismatch — expected 'EntityNotFoundException', got 'ValidationException'
  $.Message: missing — expected 'Database <name> not found.' (the recording's value is the long 255-char probe database name; only the surrounding text 'Database ... not found.' is the requirement, the name comes from the request), got None (no Message member served)
  affected also: glue-create-udf-rejects-database-and-catalog-id-past-255#task#3

glue-user-defined-function-database-scope-and-not-found#task#7 (DeleteUserDefinedFunction), expected status 400, actual 400:
  $.Message: value_mismatch — expected 'Function <functionName> not found' (the recording shows the probe's generated function name in that slot), got 'Cannot find function.'

Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): CreateUserDefinedFunction errors = AlreadyExistsException, EntityNotFoundException, GlueEncryptionException, InternalServiceException, InvalidInputException, OperationTimeoutException, ResourceNumberLimitExceededException (no ValidationException); DeleteUserDefinedFunction errors = EntityNotFoundException, InternalServiceException, InvalidInputException, OperationTimeoutException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-create-udf-rejects-database-and-catalog-id-past-255 step task#2: a CreateUserDefinedFunction naming a DatabaseName that exists nowhere in the catalog. The emulator answers 400 {"__type":"ValidationException"} with no Message; the recording is 400 {"__type":"EntityNotFoundException","Message":"Database <name> not found."}. Step task#3 of the same fixture reproduces it.
3. Replay fixture glue-user-defined-function-database-scope-and-not-found step task#7: a DeleteUserDefinedFunction for a function name that is absent from an existing database. The emulator answers Message 'Cannot find function.'; the recording is 'Function <functionName> not found'.
