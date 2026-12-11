Issue-Source: trace-sweep-divergence
Issue-Trace: http-api-created-date-utc-iso8601-millis
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: http-api-created-date-utc-iso8601-millis http-api-stage-and-deployment-dates-utc-iso8601-millis
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateApi|2xx->2xx|$.createdDate
Issue-Key: apigateway|GetApi|2xx->2xx|$.createdDate
Issue-Key: apigateway|GetApis|2xx->2xx|$.items[name="sim2real-probe-apigwv2-ts-680ce396"].createdDate
Issue-Key: apigateway|CreateStage|2xx->2xx|$.createdDate
Issue-Key: apigateway|CreateStage|2xx->2xx|$.lastUpdatedDate
Issue-Key: apigateway|CreateDeployment|2xx->2xx|$.createdDate
Issue-Key: apigateway|GetStage|2xx->2xx|$.createdDate
Issue-Key: apigateway|GetStage|2xx->2xx|$.lastUpdatedDate
Issue-Key: apigateway|GetStages|2xx->2xx|$.items[*].createdDate
Issue-Key: apigateway|GetStages|2xx->2xx|$.items[*].lastUpdatedDate
Issue-Key: apigateway|GetDeployments|2xx->2xx|$.items[*].createdDate
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 6835373e055c74a77aecc2f806b5a60aefb4e1f6

# apigateway HTTP API date members are serialized with microsecond precision instead of AWS ISO-8601 milliseconds

> _Note: this issue was identified against the code base at commit `6835373e055c74a77aecc2f806b5a60aefb4e1f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
Every ApiGatewayV2 (apigateway service token) response member that targets the model's ISO-8601 timestamp shape is rendered with six fractional-second digits. AWS renders exactly three. This is ONE root cause in the service's timestamp serializer, observed on 8 separate replay clusters across the API, stage and deployment read/write paths; a fixer must close all 8.

Cause 1 of 1: date-time members are written with sub-millisecond (microsecond) precision.

AWS: Smithy: CreateApi$CreatedDate, UpdateApi$CreatedDate, CreateStage$CreatedDate/$LastUpdatedDate, CreateDeployment$CreatedDate and the corresponding GetApi/GetApis/GetStage/GetStages/GetDeployments members all target com.amazonaws.apigatewayv2#__timestampIso8601, which carries @timestampFormat("date-time"). On the wire AWS emits an RFC3339/ISO-8601 UTC instant with a fixed three-digit fractional-second field and a 'Z' offset, i.e. YYYY-MM-DDTHH:MM:SS.mmmZ. The corpus asserts the SHAPE of these members (expected '<shaped-not-asserted>' = the recorded wire shape, millisecond ISO-8601 UTC), not any particular instant.

Emulator: emits the same instant with SIX fractional digits, e.g. a createdDate of the form '<...>T<...>.196875Z' / '<...>.607416Z' / '<...>.633991Z' (the digits themselves are per-run host-clock values and are not the requirement — the extra three fractional digits are). Affected in this replay: CreateApi.createdDate, GetApi.createdDate, GetApis.items[].createdDate, CreateStage.createdDate + lastUpdatedDate, GetStage.createdDate + lastUpdatedDate, GetStages.items[].createdDate + lastUpdatedDate, CreateDeployment.createdDate, GetDeployments.items[].createdDate.

Why: a client that parses these fields with AWS's documented date-time format (many SDK/shape validators and strict RFC3339-millis parsers do) rejects or mis-parses the value, and any consumer that compares a createdDate string round-tripped through a real AWS recording against the emulator's gets an inequality that is purely formatting. Date members are part of every API/stage/deployment read, so the defect is reachable from almost every control-plane call.

Fix: the service's response serializer for __timestampIso8601 / date-time members (the shared timestamp formatting helper used by the apigatewayv2 handlers' output encoding), not any single operation handler — truncate/round the fractional second to exactly 3 digits and always keep the trailing 'Z'.

Traces: http-api-created-date-utc-iso8601-millis#task#1 (CreateApi), #task#2 (GetApi), #task#3 (GetApis); http-api-stage-and-deployment-dates-utc-iso8601-millis#task#4 (CreateStage), #task#5 (CreateDeployment), #task#6 (GetStage), #task#7 (GetStages), #task#8 (GetDeployments).

## Evidence
Replay cluster service=apigateway|CreateApi|status=201->201|keys=$.createdDate — '$.createdDate: value_mismatch (expected <shaped-not-asserted>, got 2026-12-11T17:21:02.196875Z)'. Same verdict on GetApi ($.createdDate), GetApis ($.items[...].createdDate), CreateStage ($.createdDate, $.lastUpdatedDate), GetStage ($.createdDate, $.lastUpdatedDate), GetStages ($.items[0].createdDate, $.items[0].lastUpdatedDate), CreateDeployment ($.createdDate) and GetDeployments ($.items[0].createdDate). Expected wire shape: ISO-8601 UTC with exactly three fractional digits (e.g. 2026-12-11T17:21:02.196Z). Actual: six fractional digits. Statuses match (201/200); only the serialized form diverges.

## Steps to Reproduce
1. Replay fixture http-api-created-date-utc-iso8601-millis: CreateApi (task#1) an HTTP API, then GetApi (task#2) and GetApis (task#3) and inspect createdDate.
2. Replay fixture http-api-stage-and-deployment-dates-utc-iso8601-millis: CreateStage (task#4), CreateDeployment (task#5), then GetStage (task#6), GetStages (task#7), GetDeployments (task#8) and inspect createdDate/lastUpdatedDate.
3. Each timestamp comes back with 6 fractional-second digits; AWS returns 3.
