Issue-Source: trace-sweep-divergence
Issue-Trace: scan-provisioned-products-access-level-filter-members
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: scan-provisioned-products-access-level-filter-members servicecatalog-update-provisioned-product-stackset-operation-type servicecatalog-notify-provision-engine-workflow-token-length servicecatalog-provision-token-pattern servicecatalog-service-action-id-character-set servicecatalog-execution-parameters-provisioned-product-id-bound servicecatalog-service-action-execution-parameters-provisioned-product-id-pattern
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|ScanProvisionedProducts|4xx->4xx|$.message
Issue-Key: servicecatalog|UpdateProvisionedProduct|4xx->4xx|$.message
Issue-Key: servicecatalog|NotifyProvisionProductEngineWorkflowResult|4xx->4xx|$.message
Issue-Key: servicecatalog|ProvisionProduct|4xx->4xx|$.message
Issue-Key: servicecatalog|AssociateServiceActionWithProvisioningArtifact|4xx->4xx|$.message
Issue-Key: servicecatalog|DescribeServiceActionExecutionParameters|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 1f05377f5f2db1979655f3bdc4ba3efff299d481

# servicecatalog: ValidationException messages state the wrong constraint descriptor - enum sets reordered, regex anchors rendered, wrong member path

> _Note: this issue was identified against the code base at commit `1f05377f5f2db1979655f3bdc4ba3efff299d481`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ScanProvisionedProducts

## Description
Six independent root causes in the Service Catalog request-validation message formatter. Every one of them answers the RIGHT HTTP status (400) and the right error code; what diverges is the CONSTRAINT DESCRIPTOR the message prints - the enum value set, the regular-expression pattern, or the member path. The error message is a requirement, so each is a defect. All six come from wire clusters the replay did NOT mark stubbed or owned. Each must be closed before this issue is submitted.

GENERAL RULE for all six: AWS's constraint-violation message has the fixed form "<n> validation error(s) detected: Value '<rejected value>' at '<member path>' failed to satisfy constraint: <constraint sentence>". Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: ". Variable parts: the rejected value (from the request), the member path (the lowerCamel input path of the member that failed), and the constraint sentence, whose trailing descriptor (the enum set, the pattern, the limit) is a property of the MEMBER, not of the request. The emulator derives those descriptors mechanically from the Smithy model; AWS publishes its own per-member descriptor strings, which do not match the model text.

Cause 1 of 6: ScanProvisionedProducts renders the AccessLevelFilterKey enum set in model declaration order, not the order AWS prints.
AWS: Smithy: ScanProvisionedProducts.AccessLevelFilter -> AccessLevelFilter; AccessLevelFilterKey is an enum whose model values are [Account, Role, User]; the operation models InvalidParametersException (HTTP 400). Recorded behavior only for the ORDER: AWS refuses an unmodelled key with HTTP 400 and the message "1 validation error detected: Value '<the submitted key>' at 'accessLevelFilter.key' failed to satisfy constraint: Member must satisfy enum value set: [User, Account, Role]". Fixed text: the sentence plus the descriptor "[User, Account, Role]" in exactly that order; variable part: only the submitted key.
Emulator: same status and same sentence, but the descriptor is "[Account, Role, User]" - the Smithy declaration order. Replay detail: expected "...enum value set: [User, Account, Role]", got "...enum value set: [Account, Role, User]".
Why: a client or operator comparing the emulator's refusal to AWS's (a recorded fixture, a golden log, an SDK test) sees a message that is not byte-equal to AWS's for the same request, even though the request and the violation are identical. AWS's descriptor order is stable per member, so it is part of the message.
Fix: the enum-constraint message formatter used by Service Catalog request validation (and the per-member descriptor table it reads) - it must emit AWS's published value-set ordering for accessLevelFilter.key rather than re-serialising the model's member order.
Traces: scan-provisioned-products-access-level-filter-members#task#4.

Cause 2 of 6: UpdateProvisionedProduct renders the StackSetOperationType enum set in model declaration order, not the order AWS prints.
AWS: Smithy: UpdateProvisionedProduct.ProvisioningPreferences -> UpdateProvisioningPreferences; StackSetOperationType is an enum whose model values are [CREATE, UPDATE, DELETE]; the operation models InvalidParametersException and ResourceNotFoundException (HTTP 400). Recorded behavior only for the ORDER: an unmodelled operation type is refused with HTTP 400 and "1 validation error detected: Value '<the submitted type>' at 'provisioningPreferences.stackSetOperationType' failed to satisfy constraint: Member must satisfy enum value set: [UPDATE, DELETE, CREATE]". Fixed text includes the descriptor "[UPDATE, DELETE, CREATE]"; variable part: only the submitted type.
Emulator: status and sentence match, descriptor is "[CREATE, UPDATE, DELETE]" - again the model order. Replay detail: expected "...[UPDATE, DELETE, CREATE]", got "...[CREATE, UPDATE, DELETE]".
Why: as Cause 1 - the refusal is not the refusal AWS gives, so message-level assertions and recorded-fixture comparisons break. Note this is a DIFFERENT ordering from Cause 1's, so there is no single sort the formatter can apply; the ordering has to be carried per member.
Fix: same formatter/descriptor table as Cause 1, for provisioningPreferences.stackSetOperationType.
Traces: servicecatalog-update-provisioned-product-stackset-operation-type#task#4, #task#5.

Cause 3 of 6: NotifyProvisionProductEngineWorkflowResult prints the RecordId pattern with the trailing '$' anchor AWS omits.
AWS: Smithy: NotifyProvisionProductEngineWorkflowResult.RecordId -> Id (required, @length 1..100, @pattern ^[a-zA-Z0-9_\-]*$); errors InvalidParametersException, ResourceNotFoundException (HTTP 400). Recorded behavior for the message: a record id containing an out-of-set character is refused with HTTP 400 and "1 validation error detected: Value '<the submitted id>' at 'recordId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\-]*" - i.e. AWS prints its published pattern string for Id members, which carries the leading '^' but NO trailing '$'. Fixed text: the sentence plus that pattern string; variable part: only the submitted id.
Emulator: status and sentence match, but the descriptor is the model pattern verbatim, "^[a-zA-Z0-9_\-]*$" - one character too long. Replay detail: expected "...pattern: ^[a-zA-Z0-9_\\-]*", got "...pattern: ^[a-zA-Z0-9_\\-]*$".
Why: the pattern in the message is what a caller shows a user or feeds to a local pre-check; the emulator's differs from AWS's for every Id-typed member, so no recorded AWS refusal for this class of violation can be reproduced.
Fix: the pattern-constraint message formatter - render AWS's published pattern string for the member rather than the Smithy @pattern trait value (strip the trailing anchor for Id members).
Traces: servicecatalog-notify-provision-engine-workflow-token-length#task#1, #task#2.

Cause 4 of 6: ProvisionProduct prints the ProvisionToken pattern with BOTH anchors AWS omits.
AWS: Smithy: ProvisionProduct.ProvisionToken -> IdempotencyToken (@idempotencyToken, required, @length 1..128, @pattern ^[a-zA-Z0-9][a-zA-Z0-9_-]*$); errors DuplicateResourceException, InvalidParametersException, ResourceNotFoundException (HTTP 400). Recorded behavior for the message: a token starting with '-' is refused with HTTP 400 and "1 validation error detected: Value '<the submitted token>' at 'provisionToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9_-]*" - for IdempotencyToken members AWS prints the pattern with NEITHER anchor.
Emulator: "...pattern: ^[a-zA-Z0-9][a-zA-Z0-9_-]*$" - the model trait verbatim. Replay detail: expected "...pattern: [a-zA-Z0-9][a-zA-Z0-9_-]*", got "...pattern: ^[a-zA-Z0-9][a-zA-Z0-9_-]*$".
Why: as Cause 3. Together with Cause 3 this shows the anchor handling is per-member-shape (Id keeps '^', IdempotencyToken keeps neither), so a blanket strip is also wrong - the descriptor must come from a per-shape table.
Fix: same pattern-constraint formatter as Cause 3, for IdempotencyToken-typed members.
Traces: servicecatalog-provision-token-pattern#task#9, #task#10.

Cause 5 of 6: AssociateServiceActionWithProvisioningArtifact prints the ServiceActionId pattern with the trailing '$' anchor AWS omits.
AWS: Smithy: AssociateServiceActionWithProvisioningArtifact.ServiceActionId -> Id (required, @length 1..100, @pattern ^[a-zA-Z0-9_\-]*$); errors DuplicateResourceException, InvalidParametersException, LimitExceededException, ResourceNotFoundException (HTTP 400). Recorded behavior: an id with a trailing '!' is refused with HTTP 400 and "1 validation error detected: Value '<the submitted id>' at 'serviceActionId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\-]*".
Emulator: "...pattern: ^[a-zA-Z0-9_\-]*$". Replay detail: expected "...pattern: ^[a-zA-Z0-9_\\-]*", got "...pattern: ^[a-zA-Z0-9_\\-]*$".
Why: as Cause 3. Listed separately because it is a separate operation and a separate wire cluster; if the fix is made in the shared formatter it closes with Cause 3, but it must be re-replayed on its own fixture to confirm.
Fix: same pattern-constraint formatter as Cause 3.
Traces: servicecatalog-service-action-id-character-set#task#5.

Cause 6 of 6: DescribeServiceActionExecutionParameters names the wrong member path in its length-constraint message.
AWS: Smithy: DescribeServiceActionExecutionParameters.ProvisionedProductId -> Id (required, @length 1..100, @pattern ^[a-zA-Z0-9_\-]*$); errors InvalidParametersException, ResourceNotFoundException (HTTP 400). Recorded behavior: an EMPTY provisioned product id is refused with HTTP 400 and "1 validation error detected: Value '' at 'entityId' failed to satisfy constraint: Member must have length greater than or equal to 1" - AWS reports this member under the path 'entityId', not under the wire member name. Fixed text: the whole sentence including "at 'entityId'" and the limit 1 (from the member's @length min); variable part: the rejected value (empty here).
Emulator: same status, same sentence, but the path is the wire member name: "1 validation error detected: Value '' at 'provisionedProductId' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the member path is how a client maps a validation error back to the field it sent; a caller that switches on the path (or an SDK test asserting AWS's message) never matches, and this member is the one case on the surface where AWS's path is NOT the input member name, so a generic lowerCamel derivation cannot produce it.
Fix: the request-validation layer for DescribeServiceActionExecutionParameters (the member-path mapping it hands the message formatter) - ProvisionedProductId must be reported as 'entityId'.
Traces: servicecatalog-execution-parameters-provisioned-product-id-bound#task#5, servicecatalog-service-action-execution-parameters-provisioned-product-id-pattern#task#2.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against this checkout: 617/698 steps passed (88.4%), 76 mismatched, 27 divergence clusters. The six clusters below are servicecatalog clusters with an empty stub_path and an empty owned_by.

Cause 1 - fixture scan-provisioned-products-access-level-filter-members step task#4, ScanProvisionedProducts, expected 400 / actual 400:
  $.message: expected "1 validation error detected: Value 'Organization' at 'accessLevelFilter.key' failed to satisfy constraint: Member must satisfy enum value set: [User, Account, Role]"
  got        "1 validation error detected: Value 'Organization' at 'accessLevelFilter.key' failed to satisfy constraint: Member must satisfy enum value set: [Account, Role, User]"
  ('Organization' is this fixture's submitted key - a value from the request, not part of the requirement; the bracketed set IS.)

Cause 2 - fixture servicecatalog-update-provisioned-product-stackset-operation-type steps task#4 and task#5, UpdateProvisionedProduct, 400/400:
  $.message: expected "...Value 'MERGE' at 'provisioningPreferences.stackSetOperationType' failed to satisfy constraint: Member must satisfy enum value set: [UPDATE, DELETE, CREATE]"
  got        "...Member must satisfy enum value set: [CREATE, UPDATE, DELETE]"

Cause 3 - fixture servicecatalog-notify-provision-engine-workflow-token-length steps task#1 and task#2, NotifyProvisionProductEngineWorkflowResult, 400/400:
  $.message: expected "...Value 'rec.zzzzzzzzzzzzz' at 'recordId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-]*"
  got        "...pattern: ^[a-zA-Z0-9_\\-]*$"

Cause 4 - fixture servicecatalog-provision-token-pattern steps task#9 and task#10, ProvisionProduct, 400/400:
  $.message: expected "...Value '-Tk9_launch-b08f5da9' at 'provisionToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9_-]*"
  got        "...pattern: ^[a-zA-Z0-9][a-zA-Z0-9_-]*$"

Cause 5 - fixture servicecatalog-service-action-id-character-set step task#5, AssociateServiceActionWithProvisioningArtifact, 400/400:
  $.message: expected "...Value 'act-hay7zyadcw5xr!' at 'serviceActionId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-]*"
  got        "...pattern: ^[a-zA-Z0-9_\\-]*$"

Cause 6 - fixture servicecatalog-execution-parameters-provisioned-product-id-bound step task#5 (cluster also covers servicecatalog-service-action-execution-parameters-provisioned-product-id-pattern#task#2), DescribeServiceActionExecutionParameters, 400/400:
  $.message: expected "1 validation error detected: Value '' at 'entityId' failed to satisfy constraint: Member must have length greater than or equal to 1"
  got        "1 validation error detected: Value '' at 'provisionedProductId' failed to satisfy constraint: Member must have length greater than or equal to 1"

Smithy citations (model services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): AccessLevelFilterKey enum values [Account, Role, User]; StackSetOperationType enum values [CREATE, UPDATE, DELETE]; Id = string @length 1..100 @pattern ^[a-zA-Z0-9_\-]*$; IdempotencyToken @length 1..128 @pattern ^[a-zA-Z0-9][a-zA-Z0-9_-]*$; DescribeServiceActionExecutionParameters.ProvisionedProductId required -> Id; every operation above models InvalidParametersException at HTTP 400. The ORDER of the rendered enum sets and the ANCHOR form of the rendered patterns are recorded behavior only - the model does not state them.

## Steps to Reproduce
Cause 1: ScanProvisionedProducts(AccessLevelFilter={'Key': 'Organization', 'Value': 'self'}). Both AWS and the emulator answer HTTP 400; read $.message - the bracketed enum set is [User, Account, Role] on AWS and [Account, Role, User] on the emulator.

Cause 2: provision a product, then UpdateProvisionedProduct(ProvisionedProductId=<pp>, ProvisioningPreferences={'StackSetOperationType': 'MERGE'}, UpdateToken=<token>). Read $.message - the set is [UPDATE, DELETE, CREATE] on AWS, [CREATE, UPDATE, DELETE] on the emulator.

Cause 3: NotifyProvisionProductEngineWorkflowResult(WorkflowToken=<base64>, RecordId='rec.zzzzzzzzzzzzz', Status='SUCCEEDED', IdempotencyToken=<token>) - a RecordId containing a '.'. Read $.message: AWS prints the pattern as ^[a-zA-Z0-9_\-]* and the emulator appends a '$'.

Cause 4: ProvisionProduct(ProductId=<p>, ProvisioningArtifactId=<pa>, PathId=<lp>, ProvisionedProductName=<n>, ProvisionToken='-Tk9_launch-b08f5da9') - a token starting with '-'. Read $.message: AWS prints [a-zA-Z0-9][a-zA-Z0-9_-]* with no anchors; the emulator prints ^...$.

Cause 5: AssociateServiceActionWithProvisioningArtifact(ProductId=<p>, ProvisioningArtifactId=<pa>, ServiceActionId='act-hay7zyadcw5xr!'). Read $.message: same trailing-'$' divergence as Cause 3.

Cause 6: DescribeServiceActionExecutionParameters(ProvisionedProductId='', ServiceActionId=<act>). Both answer HTTP 400; AWS names the member 'entityId' in the message and the emulator names it 'provisionedProductId'.
