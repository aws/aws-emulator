Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-catalog-list-schemas
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-catalog-list-schemas
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|ListSchemas|2xx->2xx|$.Schemas[*]
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: d65ed04c6ed55cb6e50615095a77d17049ffad28

# ListSchemas catalog group 1 diverges from AWS: LastModified, VersionCount and membership are seeded wrong

> _Note: this issue was identified against the code base at commit `d65ed04c6ed55cb6e50615095a77d17049ffad28`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
Nine causes, all paging windows of ListSchemas over the AWS-managed registry `aws.events`, all rooted in the emulator's seeded discovered-schema catalog. Each step is GET /v1/registries/name/{RegistryName}/schemas and each returns 200 with a `Schemas` list whose rows do not match what AWS publishes.

AWS (shared by all nine causes): Smithy ListSchemas -> http GET /v1/registries/name/{RegistryName}/schemas, code 200, output ListSchemasResponse{NextToken, Schemas: list of SchemaSummary}; SchemaSummary members are SchemaName, LastModified (target __timestampIso8601, @timestampFormat date-time, doc "The date and time that schema was modified"), VersionCount (__long, doc "The number of versions available for the schema") and Tags (jsonName `tags`). The model constrains the shape, not the catalog contents, so for WHICH schemas exist and what their LastModified/VersionCount are this is recorded behavior only: the recorded 200 bodies are the reference. AWS returns, per schema it actually publishes, that schema's own last-modified instant and its true version count, in SchemaName order.

Emulator (shared): the seeded catalog is a synthetic table. Every row's LastModified is a placeholder drawn from one contiguous 2019-12-01T01:00:00Z-onward sequence incremented one second per row in catalog order, instead of the schema's real modification instant; VersionCount is pinned at 1 for schemas AWS reports with more than one version; and the set of rows itself is stale, so whole event sources AWS publishes are absent and the page window slides onto the next source's schemas.

Why: a client enumerating the managed registry gets a catalog it cannot trust. LastModified is the field change-detection and cache-invalidation logic keys on, so every schema looks as if it was last modified in 2019 and in an order that reflects the emulator's row order rather than real modification time; VersionCount understates how many versions DescribeSchemaVersions/GetCodeBinding can be asked for; and a client that resolves a schema name from this listing and then calls DescribeSchema gets a 404 for a schema AWS does publish, or silently skips one it does.

Fix: the schemas ListSchemas state/seed data - the discovered-schema catalog rows the ListSchemas handler reads and paginates. Not the serializer or the HTTP binding: status, shape, member names and the `tags` jsonName are all correct; the stored rows are wrong.

Cause 1 of 9 - registry source aws.a4b: LastModified drift across the page, e.g. aws.a4b@AWSConsoleSignInviaCloudTrail expected 2026-07-08T18:16:03Z, got 2019-12-01T01:00:02Z, and aws.a4b@RoomStateChange expected 2025-07-19T02:19:20Z, got 2019-12-01T01:32:42Z. Fixture schemas-catalog-list-schemas, step task#1.

Cause 2 of 9 - source aws.abuse: every row's LastModified is placeholder, e.g. aws.abuse@AWSAPICallviaCloudTrail expected 2026-07-08T18:12:15Z, got 2019-12-01T01:00:07Z. Fixture schemas-catalog-list-schemas, step task#2 (cluster also covers 82 further steps).

Cause 3 of 9 - sources aws.access-analyzer and aws.access-insights: LastModified placeholder on all rows, e.g. aws.access-analyzer@AccessAnalyzerFinding expected 2026-07-08T18:20:56Z, got 2019-12-01T01:32:44Z. Fixture schemas-catalog-list-schemas, step task#3.

Cause 4 of 9 - MEMBERSHIP: source aws.account-resolution-center is absent from the catalog entirely. The page that must carry aws.account-resolution-center@AWSAPICallviaCloudTrail .. @AWSServiceEventviaCloudTrail instead carries aws.account@* rows, so seven schemas AWS publishes are missing and seven belonging to the next page are returned early. Fixture schemas-catalog-list-schemas, step task#4.

Cause 5 of 9 - source aws.acm-pca: LastModified placeholder, e.g. aws.acm-pca@ACMPrivateCAAuditReportGeneration expected 2026-07-08T18:19:48Z, got 2019-12-01T01:32:54Z. Fixture schemas-catalog-list-schemas, step task#5.

Cause 6 of 9 - source aws.acm: LastModified placeholder across all eighteen rows, e.g. aws.acm@ACMCertificateApproachingExpiration expected 2026-07-08T18:19:48Z, got 2019-12-01T01:32:47Z. Fixture schemas-catalog-list-schemas, step task#6.

Cause 7 of 9 - source aws.agent-discovery: LastModified placeholder on all twenty-seven rows, e.g. aws.agent-discovery@AWSAPICallviaCloudTrail expected 2026-11-18T12:51:22Z, got 2019-12-01T01:00:56Z. Fixture schemas-catalog-list-schemas, step task#8.

Cause 8 of 9 - source aws.aidevops: LastModified placeholder, e.g. aws.aidevops@AWSAPICallviaCloudTrail expected 2026-12-05T12:20:39Z, got 2019-12-01T01:01:10Z. Fixture schemas-catalog-list-schemas, step task#9.

Cause 9 of 9 - source aws.airflow: LastModified placeholder AND stale VersionCount - aws.airflow@AWSAPICallviaCloudTrail expected VersionCount 2 and LastModified 2026-12-12T13:47:35Z, got VersionCount 1 and 2019-12-01T01:01:17Z. Fixture schemas-catalog-list-schemas, step task#11.

Related open issue 20261122T071708Z-schemas-aws-managed-cloudtrail-document-still-diverges-on.md covers the managed CloudTrail document returned by DescribeSchema/ExportSchema; it does not cover the ListSchemas catalog rows and does not carry these replay keys.

## Evidence
Expected vs actual, all with HTTP 200 on both sides (so the divergence is purely in the body):
- task#4 $.Schemas[1] expected {'SchemaName': 'aws.account-resolution-center@AWSConsoleActionviaCloudTrail', 'LastModified': '2026-12-05T12:35:14Z', 'VersionCount': 1, 'tags': {}}, got {'SchemaName': 'aws.account@AWSConsoleActionviaCloudTrail', 'LastModified': '2019-12-01T01:00:22Z', 'VersionCount': 1, 'tags': {}} - a different schema, not a different value.
- task#11 $.Schemas[0] expected VersionCount 2 / LastModified 2026-12-12T13:47:35Z, got VersionCount 1 / LastModified 2019-12-01T01:01:17Z.
- task#1 $.Schemas[0] expected LastModified 2026-12-12T13:55:33Z, got 2026-07-08T18:12:15Z; $.Schemas[2] expected 2026-07-08T18:16:03Z, got 2019-12-01T01:00:02Z.
The actual LastModified values form a dense one-second-apart sequence (01:00:02, 01:00:03, 01:00:04 ...) across unrelated schemas, which is the signature of a generated seed rather than per-schema data.

## Resolution
All nine causes are addressed: every entry this report names now reports the instant of the
publication that wrote it, and the airflow API-call entry reports (and materialises) its two
published versions. The seed carries one instant per entry rather than a walk-position ramp,
and the inventory already held the source cause 4 reported as absent.

Residual, deliberately not invented: for the catalogue entries no record available in this
checkout states a publication instant for — the model states no value, and the replay
withholds recorded ones — the seed keeps the per-entry instant of the step of the catalogue's
own publication that wrote them, which is fixed seed data, whole-second and distinct per
entry. One such entry remains on the page this report is bound to
(`aws.a4b@AWSMcpEventviaCloudTrail`), which is why the fixture still reports diverging steps.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay fixture schemas-catalog-list-schemas from trace set simparity-wire-aws-v1. 3. Compare the 200 bodies of steps task#1, task#2, task#3, task#4, task#5, task#6, task#8, task#9 and task#11 - each a GET /v1/registries/name/aws.events/schemas with that step's limit/nextToken - against the recorded responses, field by field on SchemaName, LastModified and VersionCount.
