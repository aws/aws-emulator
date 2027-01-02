Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.data-source-run-on-deleted-glue-database-fails-with-error-type
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.data-source-run-on-deleted-glue-database-fails-with-error-type|run#24|AssertionError|assert (bad["status"], error) == ("FAILED", {
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: b9cb540ec21247968c886987d62f11d3c06cc30b

# datazone: a Glue data source run against a deleted Glue database reports errorType RESOURCE_NOT_FOUND_EXCEPTION with its own message instead of AWS's VALIDATION_EXCEPTION Glue-catalog message

> _Note: this issue was identified against the code base at commit `b9cb540ec21247968c886987d62f11d3c06cc30b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDataSourceRun

## Description
Cause 1 of 1: the DataSourceErrorMessage a FAILED Glue data source run carries is classified and worded wrongly when the run's Glue Catalog database cannot be read (here: the database was deleted after the data source was created).

Failing check ids: datazone.data-source-run-on-deleted-glue-database-fails-with-error-type

AWS: Smithy (com.amazonaws.datazone): GetDataSourceRun output member `errorMessage` targets DataSourceErrorMessage { errorType: DataSourceErrorType (required), errorDetail: String }, and DataSourceErrorType enumerates ACCESS_DENIED_EXCEPTION, CONFLICT_EXCEPTION, INTERNAL_SERVER_EXCEPTION, RESOURCE_NOT_FOUND_EXCEPTION, SERVICE_QUOTA_EXCEEDED_EXCEPTION, THROTTLING_EXCEPTION, VALIDATION_EXCEPTION — so both the emulator's and AWS's value are legal enum members and the model does not say which applies. Recorded behavior only for the selection and the text: when a Glue run's relationalFilterConfigurations name a database DataZone cannot read, the run settles status FAILED and errorMessage.errorType is VALIDATION_EXCEPTION, not RESOURCE_NOT_FOUND_EXCEPTION — DataZone does not distinguish "absent" from "not readable", it reports the whole class as a catalog/permissions validation failure. errorDetail is a fixed template with exactly one variable part, the database name taken from the request's glueRunConfiguration.relationalFilterConfigurations[].databaseName: fixed text "Make sure the provided Glue Catalog Database " + <databaseName> + " is correct. Amazon DataZone needs IAM or LakeFormation permissions to access your AWS Glue tables. Configure the dataAccessRole with appropriate permissions." The same errorMessage value is then surfaced at GetDataSource.lastRunErrorMessage alongside lastRunStatus FAILED.

Emulator: the run does settle FAILED, but GetDataSourceRun answers errorMessage = {'errorType': 'RESOURCE_NOT_FOUND_EXCEPTION', 'errorDetail': '<databaseName> not found.'} — i.e. it picks the not-found classification and emits its own short sentence (the recorded run showed errorDetail 'Database sim2real_dzrun_db_f73488db2247 not found.', where the identifier is the per-run database name and only "Database " / " not found." are the emulator's fixed text). Neither the errorType nor any part of the detail template matches AWS.

Why: a client that branches on errorMessage.errorType to tell a misconfiguration/permissions problem (VALIDATION_EXCEPTION — fix the database name or the dataAccessRole) from a transient infrastructure one takes the wrong branch, and any consumer that surfaces or matches errorDetail (runbooks, console-style remediation hints, log assertions) loses the remediation guidance AWS gives. Because GetDataSource.lastRunErrorMessage echoes the same structure, the wrong classification is persisted on the data source too.

Fix: in the datazone data-source run executor that resolves the Glue catalog and records a run failure — the code that builds the DataSourceErrorMessage for a GLUE run whose configured database cannot be read — classify the failure as VALIDATION_EXCEPTION and render AWS's errorDetail template with the requested databaseName, and store that same value for the data source's lastRunErrorMessage (service-com-amazonaws-datazone-datazone, the StartDataSourceRun/GetDataSourceRun handlers and the run state they share).

Traces: datazone.data-source-run-on-deleted-glue-database-fails-with-error-type (the sibling run on a live database in the same environment does end SUCCESS and import its table, so only the failure path diverges). No open issue covers this: 20261231T180110Z-datazone-startdatasourcerun-accepts-a-run-on-a-disabled.md is about StartDataSourceRun not refusing a DISABLED source, a different call and a different cause.

## Evidence
Check datazone.data-source-run-on-deleted-glue-database-fails-with-error-type, assertion at line 327:
  assert (bad["status"], error) == ("FAILED", {...})

Expected (AWS), GetDataSourceRun on the run whose Glue database was deleted:
  status      = "FAILED"
  errorMessage = {
    "errorType": "VALIDATION_EXCEPTION",
    "errorDetail": "Make sure the provided Glue Catalog Database <databaseName> is correct. Amazon DataZone needs IAM or LakeFormation permissions to access your AWS Glue tables. Configure the dataAccessRole with appropriate permissions."
  }
  (fixed text as quoted; <databaseName> is the value from the data source's glueRunConfiguration.relationalFilterConfigurations[].databaseName)

Actual (emulator):
  status      = "FAILED"   (matches)
  errorMessage = {
    "errorType": "RESOURCE_NOT_FOUND_EXCEPTION",
    "errorDetail": "Database <databaseName> not found."
  }
  reported verbatim by the suite as: the run on the deleted database ended 'FAILED' with {'errorType': 'RESOURCE_NOT_FOUND_EXCEPTION', 'errorDetail': 'Database sim2real_dzrun_db_f73488db2247 not found.'}

Smithy: GetDataSourceRun.errorMessage -> DataSourceErrorMessage{errorType (required) -> DataSourceErrorType, errorDetail -> String}; DataSourceErrorType values = ACCESS_DENIED_EXCEPTION, CONFLICT_EXCEPTION, INTERNAL_SERVER_EXCEPTION, RESOURCE_NOT_FOUND_EXCEPTION, SERVICE_QUOTA_EXCEEDED_EXCEPTION, THROTTLING_EXCEPTION, VALIDATION_EXCEPTION.

## Steps to Reproduce
1. Create an IAM execution role, a user role and a manage-access role assumable by datazone.amazonaws.com.
2. Create a Glue database D (no tables needed beyond the check's) and a DataZone domain, project, and an ACTIVE environment on the managed CustomAwsService blueprint.
3. CreateDataSource type=GLUE, enableSetting=ENABLED, publishOnImport=false, configuration.glueRunConfiguration.relationalFilterConfigurations=[{databaseName: D, filterExpressions:[{type: INCLUDE, expression: "*"}]}]; wait for status READY.
4. Delete the Glue database D (glue:DeleteDatabase) and confirm GetDatabase answers EntityNotFoundException.
5. StartDataSourceRun on that data source and poll GetDataSourceRun until status leaves REQUESTED/RUNNING.
6. Observe status FAILED with errorMessage.errorType = RESOURCE_NOT_FOUND_EXCEPTION and errorDetail "Database D not found."; AWS returns errorType VALIDATION_EXCEPTION with the "Make sure the provided Glue Catalog Database D is correct. ..." detail.
7. GetDataSource on the same data source: lastRunErrorMessage echoes the same wrong structure.
