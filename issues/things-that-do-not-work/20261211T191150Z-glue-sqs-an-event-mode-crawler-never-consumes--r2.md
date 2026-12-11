Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
Issue-Key: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive|run#27|Timeout|dlq_messages = sqs.receive_message(
Issue-Key: glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected|_receive_from_dlq#30|Timeout|resp = sqs.receive_message(QueueUrl=dlq_url, MaxNumberOfMessages=1, WaitTimeSeconds=wait)
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.sqs#AmazonSQS
Issue-Commit: d39ee54f9c34909db973ab54528c76bb6fc89837

# glue__sqs: an event-mode crawler never consumes its configured SQS event queue, so both DLQ-contract checks reach no verdict (60 s cap)

> _Note: this issue was identified against the code base at commit `d39ee54f9c34909db973ab54528c76bb6fc89837`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCrawler

## Description
One net-new root cause (Cause 1 of 1) reached through the two surviving glue__sqs behavioral checks. Both checks exercise the same contract — a crawler whose S3 target carries EventQueueArn plus DlqEventQueueArn, running with RecrawlPolicy.RecrawlBehavior=CRAWL_EVENT_MODE, must consume the messages sitting on its event queue during a crawl — and both end with no verdict at the harness cap.

Cause 1 of 1 — a CRAWL_EVENT_MODE crawler does not drain its event queue, and an unparseable event-queue message is neither deleted nor discarded. Failing checks: glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive, glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected.
AWS: the Glue model types the configuration but not the runtime contract — Smithy: S3Target.EventQueueArn ("A valid Amazon SQS ARN") and S3Target.DlqEventQueueArn ("A valid Amazon dead-letter SQS ARN"); RecrawlPolicy.RecrawlBehavior enum values CRAWL_EVERYTHING | CRAWL_NEW_FOLDERS_ONLY | CRAWL_EVENT_MODE, where CRAWL_EVENT_MODE "specifies crawling only the changes identified by Amazon S3 events". The runtime behavior is recorded behavior only: on each StartCrawler of such a crawler the crawl receives from the queue named by EventQueueArn; a message it cannot parse as an S3 event notification is deleted on the FIRST receive and discarded — it does not fail the crawl, it produces no catalog change (no new table, no new partition), it is NOT forwarded to the queue named by DlqEventQueueArn, and its receive count therefore never reaches the source queue's maxReceiveCount. After the crawl the event queue reports ApproximateNumberOfMessages 0 and the DLQ stays empty, while a well-formed S3 event queued afterwards is still processed and adds its partition. The crawler returns to State=READY with LastCrawl.Status=SUCCEEDED in both cases.
Emulator: neither check ever observes the queue being drained; both are reported as 'Check timed out after 60.0s', so no assertion downstream of the drain is ever reached. Hypothesis: the crawl has no event-queue consumer at all, so the probe polling ApproximateNumberOfMessages for 0 (and, in the second check, the subsequent partition/DLQ reads) never advances and the check burns its whole budget.
Why: a client that wires an S3 event queue plus a DLQ to drive incremental crawls sees messages accumulate on the event queue forever while the DLQ stays empty; the incremental crawl never advances, no partition is ever added from an event, and the discard-vs-DLQ contract (a malformed event is dropped, not dead-lettered) cannot be relied on in either direction. Nothing is refused, so there is no error for the client to act on.
Fix: the crawler run path's event-mode stage in services/service-com-amazonaws-glue-awsglue — it must, for each S3 target carrying EventQueueArn, receive from that queue during the crawl, delete an unparseable message on first receive without routing it to DlqEventQueueArn, apply well-formed S3 events as catalog changes, and finish the crawl SUCCEEDED either way.
Related but NOT covering these checks: open issue 20261111T052620Z-glue-sqs-3-net-new-causes-an-event.md describes an adjacent event-mode crawler gap, and the replay did not attribute either of these two checks to it (neither is reported as OWNED), so they are filed here.
Traces: the two failing check ids above.

## Evidence
Cause 1 — expected (AWS): after StartCrawler on a CRAWL_EVENT_MODE crawler, sqs.get_queue_attributes(QueueUrl=<event queue>, AttributeNames=['ApproximateNumberOfMessages']) returns '0' (the unparseable message was deleted on first receive), sqs.receive_message on the DlqEventQueueArn queue returns no message containing that body, glue.get_crawler(...)['Crawler']['LastCrawl']['Status'] == 'SUCCEEDED', and the partition count is unchanged by the malformed event while a well-formed event queued afterwards raises it by one.

Actual (emulator):
  [mismatch] glue__sqs.deploy-glue-crawler-sqs-dlq-configured-positive
  Error: Check timed out after 60.0s
  (the poll 'main queue drained of the malformed event by the crawl' never reaches 0)
  [mismatch] glue__sqs.glue-crawler-sqs-dlq-receives-malformed-event-rejected
  Error: Check timed out after 60.0s
  (no verdict reached on the drain / partition / DLQ reads that follow the second StartCrawler)

No HTTP refusal, error code or error message is produced in either case — the divergence is a silent absence of the event-queue consumer, not a wrong status.

## Steps to Reproduce
1. Create an S3 bucket and put an object under data/table1/dt=2024-01-01/data.csv.
2. Create two SQS queues: an event queue and a DLQ (optionally give the event queue a RedrivePolicy at the DLQ with maxReceiveCount 1).
3. Create an IAM role trusted by glue.amazonaws.com with sqs:ReceiveMessage/DeleteMessage/GetQueueAttributes/PurgeQueue etc. on both queue ARNs and s3:GetObject/ListBucket on the bucket.
4. glue.create_crawler(Name=..., Role=<role arn>, DatabaseName=..., Targets={'S3Targets':[{'Path':'s3://<bucket>/data/','EventQueueArn':<event queue arn>,'DlqEventQueueArn':<dlq arn>}]}, RecrawlPolicy={'RecrawlBehavior':'CRAWL_EVENT_MODE'}, SchemaChangePolicy={'UpdateBehavior':'UPDATE_IN_DATABASE','DeleteBehavior':'LOG'}).
5. glue.start_crawler, wait for State=READY and LastCrawl.Status=SUCCEEDED.
6. sqs.send_message(QueueUrl=<event queue url>, MessageBody='{"not_an_s3_event": true, "marker": "sim2real-malformed"}').
7. glue.start_crawler again and wait for READY.
8. Poll sqs.get_queue_attributes(QueueUrl=<event queue url>, AttributeNames=['ApproximateNumberOfMessages']) — observe it never returns 0 (the message is never consumed), and sqs.receive_message on the DLQ never shows it either; the check exhausts its budget with no verdict.
9. Repeat the same wiring deployed as one CloudFormation stack (bucket + queue + DLQ + queue policy + role + database + crawler) to reproduce the first check.
