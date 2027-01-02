Issue-Source: trace-sweep-divergence
Issue-Trace: iot-managed-integrations-schema-version-format-and-filter-validation
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-managed-integrations-schema-version-format-and-filter-validation
Issue-Shape-Id: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Key: iot-managed-integrations|GetSchemaVersion|4xx->4xx|$.Message
Issue-Key: iot-managed-integrations|ListSchemaVersions|4xx->4xx|$.Message
Issue-Related: 20261231T204239Z-iot-managed-integrations-schema-version-reads-skip-id-validation-and-serve.md
Issue-Finder-Service: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Commit: 4b352a7d1cd567cf84d5ba5400b06df4855f6070

# Schema-version read path emits wrong ValidationException status and enum order

> _Note: this issue was identified against the code base at commit `4b352a7d1cd567cf84d5ba5400b06df4855f6070`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSchemaVersion

## Description
This issue bundles TWO net-new causes, both in the iot-managed-integrations schema-version read path (GetSchemaVersion / ListSchemaVersions). They share one fault: the emulator's rejection of a bad schema-version request does not reproduce AWS's ValidationException response — one cause gets the HTTP status and error shape wrong, the other gets the message text wrong. BOTH causes must be closed and re-replayed before this issue is submitted.

Cause 1 of 2 — GetSchemaVersion answers 404 ResourceNotFoundException with a non-AWS message where AWS answers 400 ValidationException.
AWS: Smithy (services/service-com-amazonaws-iotmanagedintegrations-iotmanagedintegrations/smithy-model/com-amazonaws-iotmanagedintegrations-iotmanagedintegrations.json): GetSchemaVersion GET /schema-versions/{Type}/{SchemaVersionedId}, readonly; SchemaVersionedId is @required, @httpLabel, @length(min 7, max 128), @pattern ^[a-zA-Z0-9.]+@(\d+\.\d+(\.\d+)?|\$latest)$; modeled errors include ValidationException (httpError 400, member Message) and ResourceNotFoundException (httpError 404). AWS screens the identifier's SHAPE before it consults the schema registry, so a SchemaVersionedId that cannot satisfy the modeled length/pattern is refused with HTTP 400 and the ValidationException body {"Message": "An invalid SchemaVersionedId is provided."} plus an x-amzn-errortype header naming ValidationException. That entire sentence is FIXED text for this error class — it interpolates nothing from the request or from state. Only a well-formed identifier that names nothing reaches the lookup and earns 404 ResourceNotFoundException.
Emulator: answers HTTP 404 with x-amzn-errortype: ResourceNotFoundException and $.Message 'Request schema not available.' — a not-found verdict, the wrong modeled error shape, and a message string AWS does not emit for any error class on this operation.
Why: a client cannot distinguish a client-side identifier bug (permanent, 400, do not retry, fix the input) from a schema that is genuinely absent (404, may appear later). SDK error handling and retry classification branch on the error shape, so callers silently treat a malformed-input defect as a missing resource, and create-then-read flows collapse the two cases.
Fix: GetSchemaVersion's input validation in the operation handler — enforce the modeled @length/@pattern on SchemaVersionedId and raise ValidationException (400) with AWS's fixed message BEFORE the handler queries schema state. Related but NOT covering: open issue 20261231T204239Z-iot-managed-integrations-schema-version-reads-skip-id-validation-and-serve.md describes the same step but its replay keys cover only status and $headers.x-amzn-errortype for this operation, not the $.Message divergence, so this cause is reported net-new by replay (owned_by empty); the fix must also correct the message body. Ordering-of-validation is the same family as 20261230T083416Z-iot-managed-integrations-startdevicediscovery-validates-controller-existence-before-input-constraints-returning.md, which covers a different operation.
Traces: iot-managed-integrations-schema-version-format-and-filter-validation#task#3 (expected 400 ValidationException, got 404 ResourceNotFoundException).

Cause 2 of 2 — ListSchemaVersions renders the 'visibility' enum value set in model-declaration order instead of AWS's order.
AWS: Smithy: ListSchemaVersions GET /schema-versions/{Type}; input member Visibility -> SchemaVersionVisibility (enum) bound @httpQuery "VisibilityFilter"; error ValidationException (400). For a value outside the enum AWS returns HTTP 400 with the message whose fixed text is "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]"; the variable parts are the member path (here 'visibility', the lower-cased member, not the query-parameter name) and the bracketed value list. The recorded response renders that list as [PRIVATE, PUBLIC], while the model declares SchemaVersionVisibility as PUBLIC, PRIVATE — so the printed order is the service's own, NOT the model's declaration order (recorded behavior only for the ordering; the membership is the model's).
Emulator: returns 400 with the right scaffolding and the right members but the list in model order: "1 validation error detected: Value at 'visibility' failed to satisfy constraint: Member must satisfy enum value set: [PUBLIC, PRIVATE]".
Why: the message body differs from AWS for every rejected VisibilityFilter value, so clients and test suites asserting on the ValidationException text fail against the emulator and cannot pin client-side error handling.
Fix: the enum-constraint branch of the shared request-validation message renderer — the rendered value list must follow the service's ordering for each enum rather than the model member order. Open issue 20261229T142052Z-iot-managed-integrations-validationexception-message-orders-constraints-and-enum-value-sets.md is the same renderer fault for OTHER members ('format' on GetSchemaVersion, 'type' on ListSchemaVersions); it does not cover SchemaVersionVisibility / the 'visibility' member, which replay reports unowned.
Traces: iot-managed-integrations-schema-version-format-and-filter-validation#task#6 (400/400, $.Message value_mismatch).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, /__admin/health 200, data listener accepting). Both clusters report stub_path empty and owned_by empty, i.e. net-new.

Cause 1 — fixture iot-managed-integrations-schema-version-format-and-filter-validation, step task#3, GetSchemaVersion (verdict mismatch, expected_status 400, actual_status 404):
  expected: status 400; $.Message = "An invalid SchemaVersionedId is provided."; $headers.x-amzn-errortype = ValidationException-shaped
  actual:   status 404; $.Message = "Request schema not available."; $headers.x-amzn-errortype = "ResourceNotFoundException"
  divergence_key: service=iot-managed-integrations|GetSchemaVersion|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status

Cause 2 — same fixture, step task#6, ListSchemaVersions (verdict mismatch, 400 vs 400, $.Message only):
  expected: "1 validation error detected: Value at 'visibility' failed to satisfy constraint: Member must satisfy enum value set: [PRIVATE, PUBLIC]"
  actual:   "1 validation error detected: Value at 'visibility' failed to satisfy constraint: Member must satisfy enum value set: [PUBLIC, PRIVATE]"
  divergence_key: service=iot-managed-integrations|ListSchemaVersions|status=400->400|keys=$.Message

Model evidence (smithy_query on services/service-com-amazonaws-iotmanagedintegrations-iotmanagedintegrations/smithy-model/com-amazonaws-iotmanagedintegrations-iotmanagedintegrations.json):
  GetSchemaVersion.SchemaVersionedId: @required @httpLabel @length(7,128) @pattern ^[a-zA-Z0-9.]+@(\d+\.\d+(\.\d+)?|\$latest)$; errors include ValidationException(400) and ResourceNotFoundException(404).
  ListSchemaVersions.Visibility -> SchemaVersionVisibility @httpQuery "VisibilityFilter"; errors include ValidationException(400) and NO ResourceNotFoundException.
  SchemaVersionVisibility enum values (declaration order) = [PUBLIC, PRIVATE]; ValidationException = client error, httpError 400, single member Message.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay fixture iot-managed-integrations-schema-version-format-and-filter-validation from trace set simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1 — step task#3: GET /schema-versions/{Type}/{SchemaVersionedId} with a SchemaVersionedId that violates the modeled @length/@pattern. Observe HTTP 404 with x-amzn-errortype ResourceNotFoundException and Message 'Request schema not available.' where AWS returns HTTP 400 ValidationException with Message 'An invalid SchemaVersionedId is provided.'.
4. Cause 2 — step task#6: GET /schema-versions/{Type}?VisibilityFilter=<value outside the SchemaVersionVisibility enum>. Observe the 400 ValidationException message rendering the value set as [PUBLIC, PRIVATE] where AWS renders [PRIVATE, PUBLIC].
5. Re-replay both steps after the fix; both must pass before submitting.
