Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.catalog-update-rejects-federated-catalog-and-unknown-id glue__s3tables.update-catalog-unknown-catalog-id-rejected
Issue-Key: glue.catalog-update-rejects-federated-catalog-and-unknown-id|run#11|AssertionError|assert msg1 == "Update on FederateCatalog is not allowed.", f"unexpected message: {msg1!r}"
Issue-Key: glue__s3tables.update-catalog-unknown-catalog-id-rejected|run#20|AssertionError|assert message == "Update on FederateCatalog is not allowed.", (
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 3b734624804e0542801a74ad96ff3bc2869fa0e6

# glue UpdateCatalog has no federated-catalog restriction: a federated catalog's update is refused with the Create-Database-Default message instead of "Update on FederateCatalog is not allowed."

> _Note: this issue was identified against the code base at commit `3b734624804e0542801a74ad96ff3bc2869fa0e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCatalog

## Description
1 net-new cause.

Cause 1 of 1: UpdateCatalog does not implement the federated-catalog restriction, and the refusal it does produce carries an unrelated message. Failing checks: glue.catalog-update-rejects-federated-catalog-and-unknown-id, glue__s3tables.update-catalog-unknown-catalog-id-rejected (the second check is listed under the `glue__s3tables` heading; it is the same emulator defect in the same Glue operation, so it is bundled here rather than filed twice).

AWS:      Smithy (com.amazonaws.glue#UpdateCatalog): input CatalogId (CatalogIdString, required, @length 1..255) + CatalogInput (required); modeled errors include EntityNotFoundException and InvalidInputException, both HTTP 400. The model does not state the federated-catalog rule, so for the rule itself this is recorded behavior only: both recordings show that UpdateCatalog against a catalog that was created with CatalogInput.FederatedCatalog set (ConnectionName "aws:s3tables", Identifier = an S3 Tables table-bucket ARN) is refused with HTTP 400, error code InvalidInputException and the message "Update on FederateCatalog is not allowed." That message is entirely FIXED text — it has no variable parts, and it reproduces AWS's own spelling "FederateCatalog" (not "FederatedCatalog") and its terminal period. The recordings also show that the restriction is evaluated AFTER the catalog lookup (an unknown CatalogId is still EntityNotFoundException, message "Catalog not found.") and BEFORE any write (the catalog's Description is unchanged after the refusal), and that a CatalogInput which states only Description — with no CreateDatabaseDefaultPermissions member at all — is NOT what AWS objects to on this path.

Emulator: the call is refused with the right status and the right error code (HTTP 400, InvalidInputException) but the wrong message: "Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission". The handler has no federated-catalog branch at all. Instead, after the catalog is found, it evaluates the Lake Formation create-database-default-permissions rule against `input.catalog_input.create_database_default_permissions.as_deref()`; because the request omits that optional member the rule treats the absent value as "outside the setting" and emits CREATE_DATABASE_DEFAULT_UNSUPPORTED. So the right answer is reached by accident on a federated catalog (right code, wrong reason, wrong text), and the same over-strict rule would wrongly refuse an ordinary non-federated UpdateCatalog that states only Description.

Why:     a client that updates a federated catalog gets a diagnostic about Lake Formation default database permissions for a restriction that has nothing to do with them. Error-message assertions and operator runbooks keyed on "Update on FederateCatalog is not allowed." do not match, and a client told its CreateDatabaseDefaultPermissions value is wrong will retry with that member supplied — which on AWS would then be accepted or refused for yet another reason, while here it will either keep failing or, worse, mutate a federated catalog the real service refuses to touch. The same miscoded rule makes a legitimate partial-definition update of a non-federated catalog look like a client input error.

Fix:     the UpdateCatalog handler's refusal ordering and its message source. Add the federated-catalog restriction to the handler, after the catalog is resolved from the store and before any mutation, keyed off the stored definition's federated source rather than off the request, with its own fixed InvalidInputException message in the service's message module; and narrow the create-database-default-permissions rule in state so an ABSENT CreateDatabaseDefaultPermissions member is not treated as a value outside the setting.

Traces:  glue.catalog-update-rejects-federated-catalog-and-unknown-id and glue__s3tables.update-catalog-unknown-catalog-id-rejected, both of which create a federated catalog over an S3 Tables bucket and then assert the UpdateCatalog refusal's message. Handler: services/service-com-amazonaws-glue-awsglue/src/ops/update_catalog.rs — the lookup is at lines 232-240, and the create-database-default-permissions branch that fires instead of the federated check is at lines 247-262 (message constant crate::state::messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED).

## Evidence
Check glue.catalog-update-rejects-federated-catalog-and-unknown-id:
  assert msg1 == "Update on FederateCatalog is not allowed."
  AssertionError: unexpected message: 'Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission'

Check glue__s3tables.update-catalog-unknown-catalog-id-rejected:
  assert message == "Update on FederateCatalog is not allowed."
  AssertionError: unexpected InvalidInputException message: 'Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission'

Expected (AWS): HTTP 400, Error.Code = InvalidInputException, Error.Message = "Update on FederateCatalog is not allowed." (wholly fixed text, no request- or state-derived parts).
Actual (emulator): HTTP 400, Error.Code = InvalidInputException, Error.Message = "Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission".

Status and error code agree; only the message — and the reason behind it — diverge. The surrounding assertions that passed pin the ordering the fix must preserve: an unknown CatalogId still answers EntityNotFoundException / "Catalog not found.", and GetCatalog after the refusal still reports the catalog's original Description, so the refusal must stay pre-write.

## Steps to Reproduce
1. s3tables.CreateTableBucket(name=<any valid bucket name>) -> note the returned table-bucket ARN.
2. glue.CreateCatalog(Name=<catalog-name>, CatalogInput={"Description": "original description", "FederatedCatalog": {"ConnectionName": "aws:s3tables", "Identifier": <that ARN>}}).
3. glue.UpdateCatalog(CatalogId=<catalog-name>, CatalogInput={"Description": "rejected description"}) — i.e. a CatalogInput that omits CreateDatabaseDefaultPermissions.
4. Inspect the error: AWS answers HTTP 400 InvalidInputException with message "Update on FederateCatalog is not allowed."; the emulator answers HTTP 400 InvalidInputException with message "Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission".
5. glue.GetCatalog(CatalogId=<catalog-name>) still reports Description "original description" (this part matches AWS and must stay so).
6. Control for the second half of the cause: create a NON-federated catalog and call glue.UpdateCatalog on it with a CatalogInput stating only Description — the emulator refuses it with the same create-database-default message, where AWS does not object to the omitted member.
