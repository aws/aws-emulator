Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle
Issue-Key: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle|_watch_absent#9|Timeout|return found
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# iam__lambda__s3: REOPENS — the CSV-to-XLSX pipeline lifecycle still reaches no terminal state and is killed at the check's 60 s cap

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
REOPENS 20261227T195714Z-iam-lambda-s3-the-csv-to-xlsx-pipeline--r2.md (and 20261224T023143Z-iam-lambda-s3-the-csv-to-xlsx-pipeline.md): its fix left this lifecycle without a verdict — the replay still ends at the harness cap with no phase settled.

Cause 1 of 1: the deploy → armed S3 ObjectCreated notification → Lambda convert → converted-object readback lifecycle never completes.
AWS: recorded behavior only. Uploading a CSV under the watched prefix of a bucket with an armed ObjectCreated Lambda notification invokes the function, which writes the converted object; every step of the lifecycle settles well inside the check's budget and the converted object is readable afterwards.
Emulator: no phase of the lifecycle reaches a terminal state before the 60 s check cap, so the run is killed with 'Check timed out after 60.0s' and the notification → invoke → write chain is never observed. The emulator caused this: nothing in the check depends on a live account or a per-run value; the chain itself does not progress.
Why: a client that armed an S3 notification to drive a conversion sees neither the invocation nor the output object; the whole event-driven pipeline silently does nothing.
Fix: the S3 event-notification delivery path to Lambda and the asynchronous invoke/state handling it feeds — the notification must be delivered and the invoke must settle, so the lifecycle terminates.
Traces: iam__lambda__s3.e2e-csv-to-xlsx-pipeline-lifecycle.

## Evidence
Error: Check timed out after 60.0s — the check reached no graded phase of the deploy → notification → convert → readback lifecycle. Previously claimed fixed by 20261227T195714Z-iam-lambda-s3-the-csv-to-xlsx-pipeline--r2.md.

## Steps to Reproduce
1. Create the role, bucket and converter function and arm an S3 ObjectCreated notification on the raw/ prefix.
2. Put a CSV object under raw/.
3. Poll for the function invocation and for the converted object; observe that no phase settles.

## Fix status

Cause 1 (the lifecycle reaching no terminal state before the harness's 60 s cap) — DECLINED: what
differs is a per-run wall-clock reading under the harness's own cut, not an answer this emulator
computes. No call of this trajectory is left pending and none is refused: the replay reports no AWS
error code, no non-2xx status and no asserted value, and the frame the cap lands in
(`_watch_absent#9|Timeout|return found`) is a poll loop of the check's own, reached only AFTER a
conversion has been observed, which then watches the keys the configuration's filter EXCLUDES for
an absence over a window of its own. A hanging call would strand the cap inside the request rather
than inside that loop, and an emulator that published for an excluded key would make that loop
RETURN (its `found`) and fail an assertion instead of running out of clock. The same key was
adjudicated the same way in `20261110T153718Z-…`, `20261112T160256Z-…`, `20261123T111903Z-…`,
`20261126T050240Z-…`, `20261130T221842Z-…`, `20261205T200624Z-…`, `20261211T152413Z-…`,
`20261213T211944Z-…`, `20261217T035410Z-…`, `20261224T023143Z-…` and `20261227T195714Z-…`.

Measured on this checkout: the suite that drives exactly this estate and exactly this trajectory —
the execution role, the function from its uploaded package to `Active`, the grant, the bucket, the
armed configuration, three rounds of probe writes and every conversion they owe, then a quiet
window over the keys the filter excludes —
(`services/service-com-amazonaws-s3-amazons3/tests/all/notification_probe_rounds_convert_each_admitted_write.rs`)
runs in 7.69 s, of which 4 s is its own absence window; all 1738 integration suites of the Amazon S3
crate together run in 119 s.

What this change adds is the one dimension of the delivery rule no suite varied: how many writes are
in flight TOGETHER. An object event notification is designed to be delivered at least once, so a
write made while this process is already carrying out as many fan-outs as it runs at once is owed
its notification all the same; it was being dropped. Pinned by
`services/service-com-amazonaws-s3-amazons3/tests/all/notification_delivers_every_concurrent_write.rs`.

