Issue-Source: trace-sweep-divergence
Issue-Trace: rekognition-detect-text-image-source-validation
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rekognition-detect-text-image-source-validation rekognition-image-analysis-detect-operations
Issue-Shape-Id: com.amazonaws.rekognition#RekognitionService
Issue-Key: rekognition|DetectText|2xx->2xx|$.TextModelVersion
Issue-Commit: fd0608a27f2d0002676ad6435d569b890f045f55

# Rekognition DetectText omits TextModelVersion from its response

> _Note: this issue was identified against the code base at commit `fd0608a27f2d0002676ad6435d569b890f045f55`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectText

## Description
Cause 1 of 1: DetectText responses are serialized without the top-level `TextModelVersion` member, so the response is structurally incomplete for every DetectText call, regardless of image source (inline Bytes or S3Object).

AWS: Smithy model services/service-com-amazonaws-rekognition-rekognitionservice/smithy-model/com-amazonaws-rekognition-rekognitionservice.json — operation DetectText, output shape DetectTextResponse has members `TextDetections` (TextDetectionList) and `TextModelVersion` (String, documented as "The model version used to detect text."). Real Rekognition always populates `TextModelVersion` on a successful (HTTP 200) DetectText response with the version string of the text-detection model that served the request; the recorded responses carry it as a dotted version string. The value is an attribute of the emulator's own text-detection model, not of the request, so it is a fixed per-deployment string rather than a per-run value.

Emulator: replay of both DetectText steps returns HTTP 200 (status matches, expected 200 / actual 200) with `TextDetections` present but `$.TextModelVersion` absent entirely (`missing (expected '3.0', got None)`). The member is not emitted at all — it is not an empty string or a differing version, it is omitted from the JSON body.

Why: a client that reads `TextModelVersion` to record or branch on which text model produced a detection gets a null/absent field. SDK response objects expose it as None/null, so code that logs it, compares it across calls, or gates behavior on the model version silently loses the signal or raises on a null dereference; any client-side schema validation of the modeled DetectTextResponse shape also sees an incomplete response. Because the status is 200, nothing surfaces the gap as an error — the response just quietly lacks a modeled field.

Fix: the DetectText output serializer / response construction in the rekognition service crate's DetectText handler must populate the `TextModelVersion` member on every successful response with the service's text-detection model version constant (the same constant for all requests), alongside `TextDetections`. The analogous model-version members on the other detect operations should be checked for the same omission while that code is open.

Traces: rekognition-detect-text-image-source-validation#task#6 (inline image-source validation flow) and rekognition-image-analysis-detect-operations#task#6 (detect-operations flow) — one cluster, 2 affected steps, both diverging only on $.TextModelVersion. No open rekognition issue covers this: the existing open issues 20261125T185721Z-rekognition-celebrity-recognition-answers-from-a-synthetic-seeded.md and 20261127T000000Z-rekognition-detectlabels-names-no-real-world-entity-of-a-photograph.md concern celebrity-catalogue and DetectLabels label content, not DetectText's response shape.

## Evidence
Replay cluster divergence_key=service=rekognition|DetectText|status=200->200|keys=$.TextModelVersion, verdict=mismatch, expected_status=200, actual_status=200, affected_count=2.
Detail: "$.TextModelVersion: missing (expected '3.0', got None)".
Expected (AWS / recording): 200 response body containing both TextDetections and TextModelVersion (a dotted model-version string; '3.0' is the recorded run's value, the requirement is that the member is present and carries the service's text-model version).
Actual (emulator): 200 response body containing TextDetections only; TextModelVersion is not serialized.
Model evidence: smithy_query query=operation operation=DetectText -> output {"TextDetections": TextDetectionList, "TextModelVersion": String}; smithy_query query=doc shape=DetectTextResponse member=TextModelVersion -> "The model version used to detect text."

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. Replay fixture rekognition-detect-text-image-source-validation, step task#6 (DetectText). Replay fixture rekognition-image-analysis-detect-operations, step task#6 for the second instance.
3. Observe the DetectText response: HTTP 200, body has TextDetections but no TextModelVersion key.
4. Equivalent by hand: POST to the rekognition endpoint with X-Amz-Target: RekognitionService.DetectText and a body of {"Image": {...}} (either inline Bytes or an S3Object) and inspect the JSON response for a top-level TextModelVersion member.
