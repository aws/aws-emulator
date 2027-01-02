Issue-Source: trace-sweep-divergence
Issue-Trace: iot-managed-integrations-connector-event-matter-cluster-count
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iot-managed-integrations-connector-event-matter-cluster-count iot-managed-integrations-connector-event-matter-event-count iot-managed-integrations-connector-event-unknown-connector iot-managed-integrations-connector-event-validation-errors
Issue-Shape-Id: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Key: iot-managed-integrations|SendConnectorEvent|4xx->4xx|$.Message
Issue-Key: iot-managed-integrations|SendConnectorEvent|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: iot-managed-integrations|SendConnectorEvent|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations
Issue-Commit: e955f82d3b38291e3910513d8bfa028002e4df73

# SendConnectorEvent returns ResourceNotFoundException 404 instead of ValidationException 400 for connectors with no destinations

> _Note: this issue was identified against the code base at commit `e955f82d3b38291e3910513d8bfa028002e4df73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendConnectorEvent

## Description
Cause 1 of 1: SendConnectorEvent classifies a cloud connector that has no connector destinations (including a connector id that is not present at all) as a missing resource instead of as a validation failure.

AWS: SendConnectorEvent (POST /connector-event/{ConnectorId}, success code 202) models both ValidationException (httpError 400) and ResourceNotFoundException (httpError 404). Recorded behavior only: for every recorded request whose ConnectorId resolves to no connector destinations, the service answers HTTP 400 with the error body member `Message` set to "No Connector Destinations found for the given CloudConnectorId" — i.e. the connector-event ingress path reports this condition as a ValidationException, not as a not-found. The whole message is fixed text for this error class; it interpolates nothing from the request (the offending ConnectorId is NOT embedded in it). Smithy: SendConnectorEvent errors = [AccessDeniedException 403, InternalServerException 500, ResourceNotFoundException 404, ServiceUnavailableException 503, ThrottlingException 429, ValidationException 400]; ValidationException/ResourceNotFoundException both carry a `Message` member of target ErrorMessage. The recording covers both an unknown connector id (fixture iot-managed-integrations-connector-event-unknown-connector#task#1) and connectors present but with no destinations, and both get the same 400 — so existence of the connector record is not what AWS keys this error on.

Emulator: answers HTTP 404 with `x-amzn-errortype: ResourceNotFoundException` and `Message` = "Cloud connector not found." — a different status, a different modeled error shape, and a different (invented) message. Replay reports `status: expected 400, got 404`, `$.Message: value_mismatch (expected 'No Connector Destinations found for the given CloudConnectorId', got 'Cloud connector not found.')`, `$headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')`. The same substitution occurs on all 6 clustered steps across 4 fixtures.

Why: the AWS SDKs deserialize by `x-amzn-errortype`, so a client catching `ValidationException` around SendConnectorEvent — the documented signal that the connector is not wired to any destination and the event cannot be delivered — instead receives `ResourceNotFoundException`. Retry/error-classification middleware treats a 404 and a 400 differently, and any handler branching on the error shape or matching the message text takes the wrong branch or falls through to a generic failure. Connector-event publishers cannot distinguish "connector exists but has no destinations" from "no such connector", because the emulator collapses both into a not-found that AWS never emits here.

Fix: the SendConnectorEvent handler's connector-destination lookup (the pre-dispatch check that resolves ConnectorId to its destinations) must raise the service's ValidationException (HTTP 400, `x-amzn-errortype: ValidationException`, `Message` = the fixed text "No Connector Destinations found for the given CloudConnectorId") rather than ResourceNotFoundException when the resolution yields no destinations, and must apply that same verdict when the connector id itself is unknown. The error-mapping belongs with the handler's validation stage, not with the generic state-lookup not-found path it currently delegates to.

Related but not covering: the open issue 20261230T083416Z-iot-managed-integrations-startdevicediscovery-validates-controller-existence-before-input-constraints-returning.md describes the same family of defect (existence check winning over validation, yielding 404) for StartDeviceDiscovery; it does not carry this operation or these replay keys.

Traces: iot-managed-integrations-connector-event-matter-cluster-count#task#2 (representative), #task#3; iot-managed-integrations-connector-event-matter-event-count#task#3; iot-managed-integrations-connector-event-unknown-connector#task#1; iot-managed-integrations-connector-event-validation-errors#task#6.

## Evidence
Expected (recorded AWS): HTTP 400, error body {"Message": "No Connector Destinations found for the given CloudConnectorId"} (ValidationException, httpError 400 per Smithy).
Actual (emulator): HTTP 404, header x-amzn-errortype: ResourceNotFoundException, body {"Message": "Cloud connector not found."}.
Replay detail verbatim:
  status: expected 400, got 404
  $.Message: value_mismatch (expected 'No Connector Destinations found for the given CloudConnectorId', got 'Cloud connector not found.')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
Cluster size: 6 steps (affected_count 5 beyond the representative) across 4 fixtures; verdict mismatch; divergence_key service=iot-managed-integrations|SendConnectorEvent|status=400->404|keys=$.Message,$headers.x-amzn-errortype,status
Smithy (services/service-com-amazonaws-iotmanagedintegrations-iotmanagedintegrations/smithy-model/com-amazonaws-iotmanagedintegrations-iotmanagedintegrations.json): SendConnectorEvent http POST /connector-event/{ConnectorId} code 202; errors include ValidationException (client, 400) and ResourceNotFoundException (client, 404); ValidationException.Message -> ErrorMessage.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture iot-managed-integrations-connector-event-matter-cluster-count, step task#2: POST /connector-event/{ConnectorId} (SendConnectorEvent) for a cloud connector that has no connector destinations registered.
3. Observe the response status and body: the emulator answers 404 with x-amzn-errortype: ResourceNotFoundException and Message "Cloud connector not found.", where the recording has 400 with Message "No Connector Destinations found for the given CloudConnectorId".
4. Repeat with an entirely unknown ConnectorId (fixture iot-managed-integrations-connector-event-unknown-connector, step task#1) — AWS still records 400 with the same message, the emulator still answers 404.
