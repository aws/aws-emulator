Issue-Source: trace-sweep-divergence
Issue-Trace: polly-speech-synthesis-task-lifecycle
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: polly-speech-synthesis-task-lifecycle
Issue-Shape-Id: com.amazonaws.polly#Parrot_v1
Issue-Key: polly|StartSpeechSynthesisTask|2xx->2xx|$.SynthesisTask.OutputUri
Issue-Finder-Service: com.amazonaws.polly#Parrot_v1
Issue-Trace-Services: com.amazonaws.polly#Parrot_v1
Issue-Commit: 155bb5e2474318ac88532570bd21811c2c93fe83

# Polly StartSpeechSynthesisTask announces SynthesisTask.OutputUri at its own API endpoint instead of the object store's pathway

> _Note: this issue was identified against the code base at commit `155bb5e2474318ac88532570bd21811c2c93fe83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSpeechSynthesisTask

## Description
Cause 1 of 1: the pathway reported in SynthesisTask$OutputUri is rooted at the Polly front door the start request arrived on, not at the endpoint that serves the output object, so the URI does not identify the object the task writes.

AWS: Smithy (services/service-com-amazonaws-polly-parrot-v1/smithy-model/com-amazonaws-polly-parrot-v1.json): StartSpeechSynthesisTask POST /v1/synthesisTasks -> StartSpeechSynthesisTaskOutput{SynthesisTask}; input OutputS3BucketName (required, pattern ^[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9]$) and OutputS3KeyPrefix (pattern ^[0-9a-zA-Z\/\!\-_\.\*\'\(\):;\$@=+\,\?&]{0,800}$); SynthesisTask$OutputUri is documented only as "Pathway for the output speech file". The composition of that pathway is recorded behavior only: the recording shows an HTTP 200 whose OutputUri is a path-style URL whose AUTHORITY is the object store's regional endpoint for the request's Region and whose PATH is /<OutputS3BucketName>/<OutputS3KeyPrefix><TaskId>.<format-suffix> — i.e. the address at which the stored object is actually readable. The authority and the generated task identifier in the recording are per-environment values and are not themselves the requirement; the requirement is WHICH endpoint the authority names (the one serving the bucket) and that the path addresses the task's own object path-style.

Emulator: the 200 body carries an OutputUri rooted at the address the Polly request itself was reached on, so the replay comparator reports $.SynthesisTask.OutputUri: resource_not_identified — the announced pathway cannot be resolved to the output object at all, rather than merely spelling its host differently. The object identity in the path (bucket + prefix + task id + format suffix) is built correctly; only the base is wrong. The emulator composes that base per response from the answering request's own parts (announced_output_base -> service_common::data_plane_addressing::announced_emulator_base), which deliberately returns this service's listener, and every report of a task (StartSpeechSynthesisTask, GetSpeechSynthesisTask, ListSpeechSynthesisTasks) roots the URI there.

Why: OutputUri is the only handle a client has on the synthesized audio of an asynchronous task — SDK, CLI and Polly->S3 pipeline code starts a task and then fetches that URI. Pointed at the Polly API endpoint, that fetch is an API request for the path /<bucket>/<key> instead of an object read, so the audio is unreachable and the whole asynchronous synthesis workflow dead-ends even though the task reports COMPLETED. A client cannot work around it, because nothing else in the response states where the object lives beyond the bucket and key it supplied.

Fix: the announced-location composition for synthesis tasks, not the key builder: it must root the path-style /<bucket>/<key> at the emulator endpoint that serves object reads for the request's Region (the address the bucket is readable at) rather than at the address this service was reached on, and every task report must take the same base so the three reads agree.

Traces: polly-speech-synthesis-task-lifecycle#task#2 (StartSpeechSynthesisTask, expected 200 / got 200, body member $.SynthesisTask.OutputUri).

Not covered by any open issue: the replay reports no owner for this step. The open issue 20261022T175007Z-polly-startspeechsynthesistask-stub.md ("Implement polly StartSpeechSynthesisTask: unimplemented scaffold stub") concerns the operation being unimplemented — it now answers 200 and the replay records no stub for it — and 20261030T071447Z-polly-synthesizespeech-output-stream-diverges-from-the-rendered.md concerns the synchronous SynthesizeSpeech payload, not the announced task output location.

## Evidence
Replay of fixture polly-speech-synthesis-task-lifecycle, step task#2 (StartSpeechSynthesisTask), verdict mismatch, expected status 200 / actual status 200.

detail: $.SynthesisTask.OutputUri: resource_not_identified (expected 'https://s3.us-west-2.amazonaws.com/sim2real-probe-polly-synthbucket-111374e2/ffb4619c-db31-4696-9ca7-de10defc06c2.mp3', got 'https://127.0.0.1:36149/sim2real-probe-polly-synthbucket-111374e2/dcda5ed1-498d-4883-aaba-b86bb32c30ef.mp3')

Expected (AWS): authority = the object store's regional endpoint serving the caller's bucket; path = /<bucket>/<prefix><TaskId>.<suffix>.
Actual (emulator): authority = the address the Polly request itself arrived on (this service's own listener); path is correct. The bucket name agrees; the differing uuid is each run's own task id and is not the divergence, and the literal host/port in either value is a per-environment value — the divergence is that the authority names the API front door instead of the endpoint the object is readable at, which is why the comparator could not identify the resource.

Source of the behavior in the checkout: services/service-com-amazonaws-polly-parrot-v1/src/state/output_location.rs (module header states the rule it implements; announced_output_base line 60, announced_object_uri line 70) and its use in services/service-com-amazonaws-polly-parrot-v1/src/ops/start_speech_synthesis_task.rs lines 546-547 and 559-565.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Fixture polly-speech-synthesis-task-lifecycle, step task#2 issues POST /v1/synthesisTasks (StartSpeechSynthesisTask) with OutputFormat=mp3, a required OutputS3BucketName and a VoiceId.
3. Read $.SynthesisTask.OutputUri from the 200 response: its authority is the host:port the Polly request was sent to, not the endpoint serving object reads for the request's Region, so the comparator reports resource_not_identified for that member.
4. Equivalently, by hand: start a task, then GET the returned OutputUri — the request lands on the Polly API endpoint and does not return the synthesized mp3 object.
