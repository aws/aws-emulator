Issue-Source: trace-sweep-divergence
Issue-Trace: http-api-created-date-utc-iso8601-millis
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: http-api-created-date-utc-iso8601-millis
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetApis|2xx->2xx|$.items[name="sim2real-probe-apigwv2-ts-afe40cca"].createdDate
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 612e4ce2c004ab7f874b860b5e92dcad09e0d208

# apigateway GetApis serializes items[].createdDate with microsecond precision instead of ISO-8601 milliseconds

> _Note: this issue was identified against the code base at commit `612e4ce2c004ab7f874b860b5e92dcad09e0d208`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApis

## Description
The ApiGatewayV2 (service token `apigateway`) list-APIs read path renders the per-item creation timestamp with six fractional-second digits. AWS renders exactly three. One cause.

Cause 1 of 1: GetApis renders Api$CreatedDate inside $.items[] with sub-millisecond (microsecond) precision.

AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json) — GetApis output member Items targets __listOfApi (jsonName "items"); Api$CreatedDate (jsonName "createdDate") targets com.amazonaws.apigatewayv2#__timestampIso8601, which carries @timestampFormat("date-time"). GetApis is GET /v2/apis with HTTP 200. On the wire AWS emits an RFC3339/ISO-8601 UTC instant whose fractional-second field is exactly three digits followed by 'Z', i.e. YYYY-MM-DDTHH:MM:SS.mmmZ. The corpus asserts the SHAPE of this member (expected '<shaped-not-asserted>' = the recorded millisecond ISO-8601 UTC form), never a particular instant; the instant itself is a per-run clock value and is not a requirement.

Emulator: returns 200 with the correct item set, but each item's createdDate carries SIX fractional digits (this replay: '2026-12-11T19:16:09.917802Z' for the API created in the same fixture). The three extra fractional digits are the divergence; the digits' values are per-run.

Why: a client that parses this field with AWS's documented date-time format — strict RFC3339-millisecond parsers and several SDK/shape validators do — rejects or mis-parses the value, so a list-APIs page that AWS would hand back cleanly fails deserialization. Any consumer that compares a createdDate string obtained from GetApi/CreateApi against the one in the GetApis listing, or against a real AWS recording, sees an inequality that is purely formatting.

Fix: the apigatewayv2 response serializer for __timestampIso8601 / date-time members used when encoding list items — i.e. the shared timestamp formatting helper invoked by the GetApis handler's output encoding, not a per-operation special case. Truncate/round the fractional second to exactly three digits and always keep the trailing 'Z'.

Related open issue: 20261211T172804Z-apigateway-http-api-date-members-are-serialized-with.md describes the same root cause for CreateApi/GetApi/CreateStage/GetStage/GetStages/CreateDeployment/GetDeployments. It does NOT cover this cluster: its recorded replay key for GetApis embeds a per-run generated API name ($.items[name="sim2real-probe-apigwv2-ts-680ce396"].createdDate), so this run's key ($.items[name="sim2real-probe-apigwv2-ts-afe40cca"].createdDate) is unowned and the step is replayed by no filed issue. Fixing the shared serializer is expected to close both.

Traces: http-api-created-date-utc-iso8601-millis#task#3 (GetApis).

## Evidence
Replay cluster service=apigateway|GetApis|status=200->200|keys=$.items[name="sim2real-probe-apigwv2-ts-afe40cca"].createdDate, verdict mismatch, owned_by [] (no filed issue carries this replay key).

Expected: HTTP 200, $.items[<the API created in this fixture>].createdDate as ISO-8601 UTC with exactly three fractional-second digits and a 'Z' offset (e.g. 2026-12-11T19:16:09.917Z) — the corpus asserts the shape, not the instant.
Actual: HTTP 200, $.items[...].createdDate = '2026-12-11T19:16:09.917802Z' — six fractional-second digits.

Status and body structure match; only the timestamp's fractional-second width diverges. Fixed part of the requirement: the YYYY-MM-DDTHH:MM:SS.mmmZ layout with three fractional digits; variable part: the instant itself, taken from the emulator's clock/state at creation time.

## Steps to Reproduce
1. Replay fixture http-api-created-date-utc-iso8601-millis against the emulator.
2. task#1 creates an HTTP API (CreateApi).
3. task#3 calls GetApis (GET /v2/apis) and inspects $.items[].createdDate for that API.
4. The timestamp comes back with 6 fractional-second digits ('...T19:16:09.917802Z'); AWS returns 3 ('...T19:16:09.917Z').
