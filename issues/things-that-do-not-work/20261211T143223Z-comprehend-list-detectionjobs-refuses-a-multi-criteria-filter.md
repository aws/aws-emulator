Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: comprehend.list-sentiment-jobs-two-criteria-filter-rejected
Issue-Shape-Id: com.amazonaws.comprehend#Comprehend_20171127
Issue-Key: comprehend.list-sentiment-jobs-two-criteria-filter-rejected|run#36|AssertionError|assert got == ("InvalidRequestException",
Issue-Finder-Service: com.amazonaws.comprehend#Comprehend_20171127
Issue-Trace-Services: com.amazonaws.comprehend#Comprehend_20171127
Issue-Commit: 91b218eb7a5f02366705b2efa138df5dc0908870

# Comprehend List*DetectionJobs refuses a multi-criteria Filter with InvalidFilterException instead of InvalidRequestException, with the wrong message

> _Note: this issue was identified against the code base at commit `91b218eb7a5f02366705b2efa138df5dc0908870`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSentimentDetectionJobs

## Description
ONE net-new root cause in the comprehend crate's analysis-job listing refusal path. A fixer must close this one cause before submitting.

PRIOR ART: the replay report marks this check neither ALREADY FILED nor OWNED — no open comprehend issue carries its replay key. The closest open issue, 20261210T023323Z-comprehend-refusal-paths-accept-system-tags-and-return, is also about refusal-path error classes but covers TagResource system tags, DescribeEndpoint ARN-region validation, ListTagsForResource tag projection and the awsJson1_1 SerializationException mapping for ListDocumentClassifierSummaries; it says nothing about the Filter cardinality rule on the List*DetectionJobs family, so it does not cover this. The other open comprehend issues concern inference content (confidence scores, annotation spans, output S3 locations) and unimplemented stubs.

Cause 1 of 1: a Filter that sets more than one criterion is refused with the wrong error class and a message of the emulator's own wording.
  AWS: Smithy: ListSentimentDetectionJobs(Filter: SentimentDetectionJobFilter{JobName, JobStatus, SubmitTimeBefore, SubmitTimeAfter}, NextToken @length min 1, MaxResults @range 1..500); modelled errors InternalServerException (500), InvalidFilterException (400), InvalidRequestException (400), TooManyRequestsException (429). The model documents the cardinality rule on the Filter member itself: "You can filter jobs on their name, status, or the date and time that they were submitted. You can only set one filter at a time." Recorded behavior: a Filter naming BOTH JobName and JobStatus is refused with HTTP 400, error code InvalidRequestException and Message "Filters, if specified, must specify exactly 1 filter." — that message is entirely fixed text for this error class; no member name, job name, status or count from the request is interpolated into it. The refusal is independent of the jobs' state: the same filter is refused identically while the named job is IN_PROGRESS and after it reaches COMPLETED. Either half of the same filter on its own (JobName alone, JobStatus alone) is accepted and lists normally. Hypothesis: although InvalidFilterException is modelled on this operation, AWS reserves it for a filter whose VALUES are invalid, and treats over-specification as a plain request-shape fault.
  Emulator: HTTP 400 with error code InvalidFilterException and Message "Only one filter can be set at a time. Specify a different filter." — i.e. the right rule enforced under the wrong error class, with text derived from the InvalidFilterException shape's doc string rather than AWS's refusal message.
  Why: SDK and client error dispatch keys on the error code, not on the message. A client that catches InvalidRequestException to report "your query is malformed, fix the filter" sees an unrelated InvalidFilterException and falls through to its generic/unknown-error branch (or to retry logic, since it cannot tell this permanent caller fault from a filter-value problem it could adjust). Code that asserts on or logs the message also diverges, and because both AWS and the emulator answer 400 the status alone gives a client no way to notice.
  Fix: the refusal branch in the ListSentimentDetectionJobs handler that fires when the filter sets more than one criterion — return the operation's InvalidRequestException (400) carrying AWS's fixed message instead of InvalidFilterException, and keep InvalidFilterException for invalid filter VALUES. The same multi-criterion check is written against the shared JobFilterParts helper used by every family's List*DetectionJobs, so apply the same error class and message consistently across that family rather than only in the sentiment handler.
  Traces: comprehend.list-sentiment-jobs-two-criteria-filter-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, verdict 'mismatch' (not ALREADY FILED, not OWNED):

  [mismatch] comprehend.list-sentiment-jobs-two-criteria-filter-rejected
  check_comprehend_list_sentiment_jobs_two_criteria_filter_rejected.py, line 200:
    assert got == ("InvalidRequestException",
                   "Filters, if specified, must specify exactly 1 filter.")
  AssertionError: a filter naming both a job name and a status gave
    ('InvalidFilterException', 'Only one filter can be set at a time. Specify a different filter.')

The refused call is:
  comprehend.list_sentiment_detection_jobs(Filter={"JobName": <job name>, "JobStatus": "COMPLETED"})
and the check makes it twice — once while the job is still running and once after it reaches COMPLETED — asserting both refusals are identical, so the divergence is not state- or timing-dependent.

Expected vs actual, with the fixed/variable split:
  Error code: expected 'InvalidRequestException', got 'InvalidFilterException'.
  Message:    expected 'Filters, if specified, must specify exactly 1 filter.' (100% fixed text for this error class — nothing from the request appears in it), got 'Only one filter can be set at a time. Specify a different filter.'
  HTTP status: 400 in both, so only the code and message diverge.

Everything else in this check passes: the single-criterion JobName filter and the single-criterion JobStatus=COMPLETED filter both list exactly the started job with matching JobArn, JobName, LanguageCode, DataAccessRoleArn, InputDataConfig.S3Uri/InputFormat and SubmitTime, and EndTime >= SubmitTime. So the cardinality rule itself is present and correctly triggered — only its error class and message are wrong.

Source of the behavior: services/service-com-amazonaws-comprehend-comprehend-20171127/src/ops/list_sentiment_detection_jobs.rs lines 176-188 construct InvalidFilterException with that literal message when filter.count_set() > 1. No per-run value (request id, clock, generated name) is involved in the divergence.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from the checkout, and replay the behavioral suite (run_behavioral_suite). The check comprehend.list-sentiment-jobs-two-criteria-filter-rejected is reported as [mismatch] with no owning issue and no stub path.
2. Create the fixture prerequisites the check sets up: an S3 bucket holding the input documents, a data-access role trusting comprehend.amazonaws.com, and a sentiment job started with StartSentimentDetectionJob(InputDataConfig={S3Uri: <reviews uri>, InputFormat: 'ONE_DOC_PER_FILE'}, LanguageCode='en').
3. Confirm each single-criterion filter is accepted: ListSentimentDetectionJobs(Filter={'JobName': <job name>}) and ListSentimentDetectionJobs(Filter={'JobStatus': 'COMPLETED'}) each return HTTP 200 and list the job.
4. Call ListSentimentDetectionJobs(Filter={'JobName': <job name>, 'JobStatus': 'COMPLETED'}) — two criteria in one filter. The emulator answers HTTP 400 with code InvalidFilterException and Message 'Only one filter can be set at a time. Specify a different filter.'; AWS answers HTTP 400 with code InvalidRequestException and Message 'Filters, if specified, must specify exactly 1 filter.'
5. Wait for the job to reach COMPLETED and repeat step 4. The refusal must be byte-identical to the one in step 4 — the rule does not depend on job state.
6. Check the sibling families that share the same multi-criterion check (ListEntitiesDetectionJobs, ListKeyPhrasesDetectionJobs, ListDominantLanguageDetectionJobs, ListTopicsDetectionJobs, ...): a multi-criterion Filter there must also be refused with InvalidRequestException and the same fixed message.
7. Re-replay comprehend.list-sentiment-jobs-two-criteria-filter-rejected to confirm the fix. It must still pass the single-criterion listing assertions (JobArn/JobName/LanguageCode/DataAccessRoleArn/InputDataConfig/SubmitTime and EndTime >= SubmitTime) while the two-criteria refusal now matches the recorded code and message.
