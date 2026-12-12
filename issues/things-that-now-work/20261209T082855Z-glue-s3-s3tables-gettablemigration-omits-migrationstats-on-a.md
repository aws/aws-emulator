Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__s3__s3tables.sync-table-migration-carries-new-source-objects-into-the-table
Issue-Key: glue__s3__s3tables.sync-table-migration-carries-new-source-objects-into-the-table|run#41|KeyError|assert first["migrationStats"].get("objectsMigrated") == 1, (
Issue-Commit: 09f0d0c9d5bdd31177246b61018822329c07eac5

# glue__s3__s3tables: GetTableMigration omits migrationStats on a succeeded table migration

> _Note: this issue was identified against the code base at commit `09f0d0c9d5bdd31177246b61018822329c07eac5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTableMigration

## Description
Cause 1 of 1: a table migration that GetTableMigration reports as succeeded carries no migrationStats, so the number of objects migrated/failed/pending is unreadable.
AWS: GetTableMigration on a migration started by StartTableMigration (sourceType glueTable) returns migrationStats once planning finishes and updates it when the migration ends; for a source table holding one Parquet object, a succeeded 'start' migration reports migrationStats.objectsMigrated = 1, and a subsequent SyncTableMigration reports migrationStats.objectsFailedMigration = 0. Smithy: s3tables GetTableMigrationResponse member migrationStats -> MigrationStats {objectsMigrated, objectsFailedMigration, objectsPendingMigration}, documented as 'The number of source objects that migrated, failed or are pending ... The counts are set when planning finishes and updated when the migration ends.'
Emulator: GetTableMigration answers 200 with state 'succeeded', type 'start' and hasValidPlan true, but the response has no migrationStats member at all — the client read raises KeyError: 'migrationStats'. Because the response claims success while reporting no stats, the check cannot confirm whether any source object was actually moved, and the sync leg and the destination row-count/ListTableMigrations assertions are never reached.
Why: a client cannot tell how much of its table actually migrated (or failed), so it cannot gate its cutover on the migration's own report, and a migration that moved nothing is indistinguishable from one that moved every object.
Fix: the migration engine's per-migration statistics state (set at end of planning, updated at completion by StartTableMigration/SyncTableMigration) and the GetTableMigration serializer that must emit migrationStats.
Traces: glue__s3__s3tables.sync-table-migration-carries-new-source-objects-into-the-table.

## Evidence
KeyError: 'migrationStats' raised on first['migrationStats'] where first = GetTableMigration(migrationId=<the StartTableMigration id>) after it reached a terminal state; the same response satisfied state == 'succeeded', type == 'start' and hasValidPlan is True. Expected shape: migrationStats present with objectsMigrated equal to the number of source objects the plan covered (1 in this recording, which is a request-derived value, not part of the requirement) and objectsFailedMigration 0 on the sync leg.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite).
2. Create an S3 source bucket with one Parquet object under data/, a Glue database and an EXTERNAL_TABLE over that prefix, an S3 Tables bucket and namespace, and a role trusted by migration.s3tables.amazonaws.com.
3. s3tables StartTableMigration(roleARN, sourceType='glueTable', source.glueTable={catalogId, databaseName, tableName}, destinationTable, migrationOutput).
4. Poll s3tables GetTableMigration(migrationId) until state is terminal and read migrationStats.objectsMigrated.
5. Put a second source object, SyncTableMigration(roleARN, tableARN, migrationOutput), poll GetTableMigration and read migrationStats.objectsFailedMigration.
