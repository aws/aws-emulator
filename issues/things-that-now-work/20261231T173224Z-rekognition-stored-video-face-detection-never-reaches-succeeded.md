Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result
Issue-Shape-Id: com.amazonaws.rekognition#RekognitionService
Issue-Key: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result|_finished#13|AssertionError|raise AssertionError(f"face detection job unfinished after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.rekognition#RekognitionService
Issue-Trace-Services: com.amazonaws.rekognition#RekognitionService
Issue-Commit: 177ca5d0607a255c1078b5255a118d7d9a3f10d6

# Rekognition stored-video face detection never reaches SUCCEEDED inside a caller's polling budget: the Start→Get path consumes the whole run budget before the first poll

> _Note: this issue was identified against the code base at commit `177ca5d0607a255c1078b5255a118d7d9a3f10d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetFaceDetection

## Description
Cause 1 of 1: StartFaceDetection → GetFaceDetection on a short stored clip does not complete within the time a polling client allows, so no caller ever observes a SUCCEEDED face-detection job or the paged result walk behind it. Failing check id: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result.

AWS: Smithy (services/service-com-amazonaws-rekognition-rekognitionservice/smithy-model) models StartFaceDetection as answering immediately with a JobId, and GetFaceDetection as reporting JobStatus (VideoJobStatus, one of FAILED | IN_PROGRESS | SUCCEEDED) for that JobId, with `Faces` (FaceDetections) "sorted by the time the faces were detected", `VideoMetadata` on every page, and `MaxResults` (default 1000, max 1000) / `NextToken` paging. For a clip a few seconds long, real Rekognition moves the job from IN_PROGRESS to SUCCEEDED within seconds-to-tens-of-seconds, which is what makes an ordinary poll loop terminate. There is no modeled error for "still running past a deadline"; the only legitimate terminal statuses are SUCCEEDED and FAILED (with StatusMessage).

Emulator: the check creates a bucket, tags it, PutObjects a 3-second face clip, calls StartFaceDetection, and then polls GetFaceDetection. It never saw anything but IN_PROGRESS: by the time it reached its first poll, the wall-clock budget it had left was already negative (the check computes its wait as min(600, time_left - 90) and that evaluated to a negative span), i.e. the calls on the path *before* the first poll had already consumed essentially the entire per-check budget. The job was therefore still reported IN_PROGRESS and the walk over `Faces`/`NextToken` (MaxResults=1) was never exercised at all.

Hypothesis (not stated by the model or the recording): the emulator's own status clock is not the slow part — crate::state::video_jobs sets COMPLETION_SPAN = 3 s and bounds the wait at MAX_ANALYSIS_WAIT = COMPLETION_SPAN + video_media::MAX_ANALYSIS_TIME (20 s), so status_at() must return SUCCEEDED within ~23 s of the start. The budget was consumed by the synchronous request path that precedes the first poll: staging the MP4 into the object store and StartFaceDetection's step that reads the whole object back out of it and sets the measurement going (crate::state::video_analysis::start → crate::state::video_media), which decodes H.264 frames on this host.

Why: a client that uploads a short video and polls GetFaceDetection with any normal timeout gets a job that is permanently IN_PROGRESS from its point of view. It never reads Faces, never reads VideoMetadata, and cannot page results at all — every downstream behavior of the stored-video analysis family (time-sorted detections, NextToken paging, the absence of NextToken on a default 1000-result page) is unreachable, and so is the completion notification a NotificationChannel would carry.

Fix: the StartFaceDetection handler and the shared stored-video start path it runs — services/service-com-amazonaws-rekognition-rekognitionservice/src/ops/start_face_detection.rs, src/state/video_analysis.rs and src/state/video_media.rs — plus the object read it performs against the S3 object store. The answer for a short clip must become SUCCEEDED, with Faces sorted by Timestamp and NextToken paging, within a span a polling client can wait out; the work that measures the media must not be charged to the request path that precedes the first Get poll. Note: no open issue covers this — the open rekognition issues are scaffold stubs (ListDatasetEntries, DescribeProjectVersions, SearchUsers, StartProjectVersion, DistributeDatasetEntries, ListDatasetLabels, DetectModerationLabels, ListProjectPolicies), CreateDataset message wording, DetectLabels/celebrity fidelity, and a CloudFormation rollback.

Traces: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result (the AssertionError reports the job unfinished with the negative wait budget the check had left).

## Evidence
Expected (AWS): StartFaceDetection returns a JobId; a subsequent GetFaceDetection poll on a ~3 s clip reaches JobStatus == "SUCCEEDED" within seconds, carrying VideoMetadata and `Faces` sorted ascending by Timestamp, with no NextToken on the default 1000-result page; walking the same job with MaxResults=1 and each returned NextToken yields exactly the same detections, none repeated and none lost.

Actual (emulator): the check never reached a SUCCEEDED poll. Replay output:
  File "check_rekognition_get_face_detection_one_per_page_walk_matches_the_time_sorted_full_result.py", line 78, in run
    full = _finished(rek, job_id, min(600.0, (ctx.time_left() or 600.0) - 90.0))
  File ".../", line 30, in _finished
    raise AssertionError(f"face detection job unfinished after {budget_s:.0f}s")
  AssertionError: face detection job unfinished after -30s
A negative wait budget means fewer than 90 s of the check's wall clock remained when the first GetFaceDetection was issued — the CreateBucket / PutBucketTagging / PutObject(face clip) / StartFaceDetection sequence before it had already absorbed the budget — and the one poll it did make still answered JobStatus == "IN_PROGRESS". (The concrete "-30s" figure and the clip's identifiers are per-run values, not requirements; the requirement is that a short clip's job becomes SUCCEEDED promptly.)

Emulator code bounding the status transition (so the delay is upstream of it, not in the clock): services/service-com-amazonaws-rekognition-rekognitionservice/src/state/video_jobs.rs lines 53 (COMPLETION_SPAN = 3 s), 68-75 (MAX_ANALYSIS_WAIT), 233-239 (status_at); services/service-com-amazonaws-rekognition-rekognitionservice/src/state/video_media.rs line 121 (MAX_ANALYSIS_TIME = 20 s).

## Steps to Reproduce
1. Boot the emulator and create an S3 bucket in the configured region; tag it.
2. PutObject a short (~3 s) H.264 MP4 of a face into that bucket.
3. Call rekognition StartFaceDetection with Video={"S3Object":{"Bucket":<bucket>,"Name":<key>}} and record the returned JobId.
4. Poll GetFaceDetection(JobId=<job id>) every 2 s and measure how long the Start→first-poll sequence plus the IN_PROGRESS→SUCCEEDED transition takes end to end.
5. Observe that the job is still IN_PROGRESS long after a short clip's analysis should have finished, so steps 6-7 are never reached.
6. Once SUCCEEDED, assert the page carries VideoMetadata, no NextToken, and Faces sorted ascending by Timestamp.
7. Walk the same job with MaxResults=1, following each NextToken, and assert the concatenated detections equal the full page exactly.
Replay: rekognition.get-face-detection-one-per-page-walk-matches-the-time-sorted-full-result
