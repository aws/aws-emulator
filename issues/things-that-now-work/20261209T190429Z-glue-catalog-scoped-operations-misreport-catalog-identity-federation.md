Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-delete-partition-catalog-id-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-delete-partition-catalog-id-refusals glue-describe-entity-custom-catalog-id glue-federated-catalog-update-description
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchDeletePartition|4xx->4xx|$.Message
Issue-Key: glue|BatchDeletePartition|4xx->4xx|$.__type
Issue-Key: glue|DescribeEntity|4xx->4xx|$.Message
Issue-Key: glue|DescribeEntity|4xx->4xx|$.__type
Issue-Key: glue|UpdateCatalog|4xx->4xx|$.Message
Issue-Key: glue|GetCatalog|2xx->2xx|$.Catalog.CatalogIdentifier
Issue-Key: glue|GetCatalog|2xx->2xx|$.Catalog.FederatedCatalog.ConnectionType
Issue-Key: glue|UpdateCatalog|2xx->4xx|$
Issue-Key: glue|UpdateCatalog|2xx->4xx|status
Issue-Key: glue|GetCatalog|2xx->2xx|$.Catalog.Description
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue catalog-scoped operations misreport catalog identity, federation metadata and update refusals

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchDeletePartition

## Description
Eight causes, one shared fault: the emulator resolves the CatalogId/catalog identity AFTER (or instead of) validating it, so catalog-scoped refusals come back with the wrong error class and a message about the database rather than the catalog; and for a federated catalog it refuses a legal UpdateCatalog, never applies the update, and omits the federation and identifier members on read.

AWS (general): CatalogId is validated and resolved first (Smithy: BatchDeletePartition.CatalogId targets CatalogIdString @length 1..255; InvalidInputException and EntityNotFoundException are both bound to these operations with httpError 400 and a `Message` member). A malformed catalog id is an InvalidInputException about the catalog; an unknown catalog id is "Catalog not found."; neither is reported as a missing database. UpdateCatalog on a federated catalog succeeds when the request is legal and the subsequent GetCatalog shows the new Description, the catalog's CatalogIdentifier and FederatedCatalog.ConnectionType.

Emulator (general): the database lookup runs first (so the message names the database), the error class is picked from whichever lookup failed, and the federated-catalog path is blanket-refused.

Why: a caller cannot tell a bad catalog id from a missing database, so retry/branch logic on EntityNotFoundException vs InvalidInputException goes the wrong way; and a federated catalog is read-only and mis-described in the emulator, so clients that update a catalog description or inspect its federation connection type get stale or missing data with no error to explain it.

Fix: the catalog-identity resolution step shared by these handlers (validate and resolve CatalogId before the database/table lookup, and render the catalog-scoped messages), the UpdateCatalog handler's federated-catalog branch, and the GetCatalog serializer (CatalogIdentifier, FederatedCatalog.ConnectionType).

Cause 1 of 8: BatchDeletePartition with a malformed CatalogId. AWS: 400 InvalidInputException, Message "Catalog id is invalid. The catalog id must be prepended with the account id prefix and can only contain lowercase letters, numbers, underscores, and slashes." (fixed text). Emulator: 400 EntityNotFoundException "Database <name> not found.". Trace: glue-batch-delete-partition-catalog-id-refusals#task#4.
Cause 2 of 8: BatchDeletePartition with a well-formed but unknown CatalogId. AWS Message: "Catalog not found." (fixed text). Emulator: "Database <name> not found.". Trace: glue-batch-delete-partition-catalog-id-refusals#task#5.
Cause 3 of 8: DescribeEntity with a custom catalog id. AWS: 400 InvalidInputException, Message "Custom catalogId <accountId>:<catalogName> not supported for the operation" — fixed text with the submitted catalog id. Emulator: 400 EntityNotFoundException "Catalog not found.". Trace: glue-describe-entity-custom-catalog-id#task#2.
Cause 4 of 8: DescribeEntity, second variant of the same input — AWS sends the same "Custom catalogId ... not supported for the operation" message; the emulator sends its catalog-id-format sentence instead. Trace: glue-describe-entity-custom-catalog-id#task#3.
Cause 5 of 8: UpdateCatalog with a CreateDatabaseDefaultPermissions that AWS rejects. AWS Message: "Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission" (fixed text). Emulator: "Update on FederateCatalog is not allowed.". Trace: glue-federated-catalog-update-description#task#3.
Cause 6 of 8: GetCatalog on a federated catalog omits FederatedCatalog.ConnectionType (AWS returns the connection type, e.g. the aws:s3tables form) and returns a CatalogIdentifier that fails the recorded shape — AWS's CatalogIdentifier is not the "<accountId>:<catalogName>" string the emulator echoes. Trace: glue-federated-catalog-update-description#task#4.
Cause 7 of 8: UpdateCatalog with a legal description change on a federated catalog is refused — AWS answers 200 with an empty body; the emulator answers 400 InvalidInputException "Update on FederateCatalog is not allowed.". Trace: glue-federated-catalog-update-description#task#5.
Cause 8 of 8: consequence of cause 7 plus cause 6 — GetCatalog still reports the first description instead of the updated one, and again omits FederatedCatalog.ConnectionType and mis-shapes CatalogIdentifier. Trace: glue-federated-catalog-update-description#task#6.

## Evidence
Cause 1: $.__type InvalidInputException -> EntityNotFoundException; $.Message 'Catalog id is invalid. The catalog id must be prepended with the account id prefix and can only contain lowercase letters, numbers, underscores, and slashes.' -> 'Database <name> not found.'.
Cause 2: $.Message 'Catalog not found.' -> 'Database <name> not found.'.
Cause 3: $.__type InvalidInputException -> EntityNotFoundException; $.Message 'Custom catalogId <id> not supported for the operation' -> 'Catalog not found.'.
Cause 4: $.Message 'Custom catalogId <id> not supported for the operation' -> 'Catalog id is invalid. The catalog id must be prepended with the account id prefix ...'.
Cause 5: $.Message 'Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission' -> 'Update on FederateCatalog is not allowed.'.
Cause 6: $.Catalog.FederatedCatalog.ConnectionType missing (expected 'aws:s3tables'); $.Catalog.CatalogIdentifier failed the recorded shape (got '<accountId>:<catalogName>').
Cause 7: status expected 200 with empty body, got 400 {__type: 'InvalidInputException', Message: 'Update on FederateCatalog is not allowed.'}.
Cause 8: $.Catalog.Description expected the updated description, got the original; FederatedCatalog.ConnectionType missing; CatalogIdentifier mis-shaped.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect glue-batch-delete-partition-catalog-id-refusals#task#4 and #task#5; glue-describe-entity-custom-catalog-id#task#2 and #task#3; glue-federated-catalog-update-description#task#3, #task#4, #task#5 and #task#6.
