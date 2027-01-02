Issue-Source: trace-sweep-divergence
Issue-Trace: databrew-job-run-and-session-name-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: databrew-job-run-and-session-name-bounds databrew-recipe-publish-missing-and-tag-round-trip
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew|StopJobRun|4xx->4xx|$.Message
Issue-Key: databrew|ListTagsForResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 4fbc3341999b2cecf670dfe57046143be6651135

# DataBrew 404 not-found refusals diverge from the recording

> _Note: this issue was identified against the code base at commit `4fbc3341999b2cecf670dfe57046143be6651135`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopJobRun

## Description
Two net-new divergences, both in how the DataBrew emulator serves a 404 ResourceNotFoundException. The status code is right in both; what diverges is the refusal's rendering — the identifier interpolated into the message in one, and the error-type header in the other.

Cause 1 of 2: StopJobRun states a missing JOB about the RunId path label instead of the Name path label.
  AWS: Smithy: StopJobRun binds two required httpLabels, Name (JobName, @length 1..240) and RunId (JobRunId, @length 1..255), at POST /jobs/{Name}/jobRun/{RunId}/stopJobRun, and models ResourceNotFoundException (HTTP 404, member Message). The recording shows that when the JOB the request addresses does not exist, the 404 body is {"Message": "The job <JobName> wasn't found"} — fixed text "The job " + " wasn't found" (definite article, kind in lower case, no terminating period), with the single variable part taken from the request's Name path label, i.e. the job whose lookup failed. The sibling run-addressing operation DescribeJobRun words the same job miss about Name and replays clean, which is corroborating evidence for which label AWS names.
  Emulator: answers 404 with the right form but interpolates the RunId path label: expected $.Message "The job jr_<...> wasn't found" (the Name the step sent), actual "The job db_<...> wasn't found" (the RunId the step sent). The two labels only diverge visibly because this fixture's step sends different values in Name and RunId; whenever they differ, the emulator names the wrong one.
  Why: a client that reports or branches on which resource was missing is told a job run id was the job that could not be found. Any caller correlating the message against the job name it asked to stop sees a job it never named, and operator-facing error surfaces report a non-existent job name.
  Fix: the StopJobRun handler's job-miss branch — it must pass the Name path label, not the RunId, to the not-found message builder. The refusal FORM (definite article, no terminating period) is already correct and must not change.
  Traces: databrew-job-run-and-session-name-bounds#task#4 (StopJobRun, expected 404 / actual 404, $.Message value_mismatch).

Cause 2 of 2: ListTagsForResource's 404 carries an x-amzn-errortype header value the recording does not.
  AWS: recorded behavior only. Smithy: ListTagsForResource is GET /tags/{ResourceArn} and models ResourceNotFoundException (HTTP 404); the shape carries no error-code override, so the restJson1 default error type for it is the bare shape name. The recording for this tag-plane 404 does NOT assert a bare 'ResourceNotFoundException' error-type value — the step's expected x-amzn-errortype is shape-asserted rather than value-asserted, and the emulator's value fails that shape. The 404 status and the body (the tag plane's fixed sentence, which names neither the kind nor the name the ARN carries) both match; only the header diverges.
  Emulator: returns 404 with header 'x-amzn-errortype: ResourceNotFoundException' — replay reports $headers.x-amzn-errortype shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException'). Note that the same service's StopJobRun 404 replays with its error-type header matching, so this is specific to the tag-plane site rather than to the error shape.
  Hypothesis: the tag-plane (/tags/{ResourceArn}) refusal is served by a different front door in AWS, so its 404 does not announce the modelled Smithy error type in that header the way the job-plane 404 does; the emulator applies one uniform error serializer to every site.
  Why: a client that classifies errors from the error-type header sees a header AWS does not send in that form for this site; recorded-wire conformance checks and SDK error-type assertions against the tag plane diverge from AWS even though status and body agree.
  Fix: the error serialization path for the tag-plane operations (the ListTagsForResource response/error serializer), where the x-amzn-errortype header is emitted.
  Traces: databrew-recipe-publish-missing-and-tag-round-trip#task#9 (ListTagsForResource, expected 404 / actual 404, $headers.x-amzn-errortype shape_mismatch).

## Evidence
Replay of trace set simparity-wire-aws-v1 (17 fixtures, 202 steps, 200 passed, 2 mismatched, score 99.0%, emulator up).

Cause 1 — fixture databrew-job-run-and-session-name-bounds, step task#4, operation StopJobRun, verdict mismatch, expected_status 404, actual_status 404:
  detail: $.Message: value_mismatch (expected "The job jr_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found", got "The job db_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef wasn't found")
  divergence_key: service=databrew|StopJobRun|status=404->404|keys=$.Message
  The expected identifier is the request's Name path label; the emulated one is its RunId path label. Fixed text of the message class: "The job " <job name> " wasn't found" (no terminating period); the only variable part is the job name the request carried.

Cause 2 — fixture databrew-recipe-publish-missing-and-tag-round-trip, step task#9, operation ListTagsForResource, verdict mismatch, expected_status 404, actual_status 404:
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  divergence_key: service=databrew|ListTagsForResource|status=404->404|keys=$headers.x-amzn-errortype
  Status and body agree; only the error-type header diverges, and only at the /tags/{ResourceArn} site (the same service's StopJobRun 404 header matches).

Model citations: StopJobRun input Name (JobName, @length 1..240, @httpLabel, required) and RunId (JobRunId, @length 1..255, @httpLabel, required), errors ResourceNotFoundException(404)/ValidationException(400), http POST /jobs/{Name}/jobRun/{RunId}/stopJobRun. ListTagsForResource input ResourceArn (Arn, @length 20..2048, @httpLabel, required), errors InternalServerException(500)/ResourceNotFoundException(404)/ValidationException(400), http GET /tags/{ResourceArn}. ResourceNotFoundException: structure, client error, httpError 404, member Message; no error-code override.

No open issue claims either step: both divergence clusters report owned_by [] and stub_path "".

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 corpus.

Cause 1: replay fixture databrew-job-run-and-session-name-bounds up to step task#4 — CreateJob/StartJobRun establish the surrounding state, then StopJobRun is called with a Name the account holds no job under and a RunId whose value differs from that Name. Equivalently: POST /jobs/<missing-job-name>/jobRun/<some-run-id>/stopJobRun. Observe the 404 body: it should read "The job <missing-job-name> wasn't found"; the emulator reports the run id instead.

Cause 2: replay fixture databrew-recipe-publish-missing-and-tag-round-trip up to step task#9 — GET /tags/<arn of a DataBrew resource this account does not hold>. Observe the 404's x-amzn-errortype response header: the emulator sends 'ResourceNotFoundException', which does not match the header the recording carries for that step.
