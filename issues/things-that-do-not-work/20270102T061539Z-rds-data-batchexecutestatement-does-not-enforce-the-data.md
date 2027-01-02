Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds-data.batch-execute-statement-past-call-timeout-rejected-and-batch-not-applied
Issue-Shape-Id: com.amazonaws.rdsdata#RdsDataService
Issue-Key: rds-data.batch-execute-statement-past-call-timeout-rejected-and-batch-not-applied|run#41|Timeout|late = _ids(data, cluster_arn, secret_arn)
Issue-Finder-Service: com.amazonaws.rdsdata#RdsDataService
Issue-Trace-Services: com.amazonaws.rdsdata#RdsDataService
Issue-Commit: 5d7aa91277d427f19c800c86c17cacf6e3c92933

# rds-data: BatchExecuteStatement does not enforce the Data API 45 s call limit — a parameter set that sleeps past it never returns StatementTimeoutException

> _Note: this issue was identified against the code base at commit `5d7aa91277d427f19c800c86c17cacf6e3c92933`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchExecuteStatement

## Description
Cause 1 of 1: BatchExecuteStatement never terminates a statement that outruns the Data API's synchronous call limit, so no StatementTimeoutException refusal is ever produced and the call does not come back.

AWS: the RDS Data API bounds every synchronous call (ExecuteStatement/BatchExecuteStatement outside a transaction) at 45 seconds; a statement still running at that point is cancelled by the engine and the call is REFUSED. Smithy: BatchExecuteStatement models error StatementTimeoutException, errorKind client, httpError 400 (shape com.amazonaws.rdsdata#StatementTimeoutException, doc "The execution of the SQL statement timed out.", members message + dbConnectionId). The refusal therefore arrives as HTTP 400 with error code StatementTimeoutException and, per the recorded behavior this check asserts, the engine's own cancellation message "canceling statement due to statement timeout" — that text is fixed (it is PostgreSQL's cancellation message for a statement timeout, no request- or state-derived values in it). Because a batch runs as one unit, a batch cancelled this way applies NONE of its parameter sets, not even those that had already completed, and the engine retains no live backend running the batch's statement once the refusal is returned (reference: https://docs.aws.amazon.com/AmazonRDS/latest/AuroraUserGuide/data-api-timeouts.html).

Emulator: the replayed check provisions an Aurora PostgreSQL Serverless v2 cluster with the HTTP endpoint enabled, creates the table, runs a control batch of three fast parameter sets (which succeeds), and then issues the same batch with the middle parameter set pausing (pg_sleep) past the call limit with an SDK read timeout of 120 s so that the SERVICE's answer, not the SDK's, ends the call. No refusal is ever observed: the check never gets past that call and dies on its own wall-clock budget ("Check timed out after 60.0s"). Hypothesis: the emulator executes the sleeping statement for its full requested duration (or otherwise waits on it indefinitely) instead of applying a 45 s call limit and cancelling it, so the StatementTimeoutException/400 is never emitted. Whether the batch's rows are left applied afterwards could not be observed, because the call never returns to let the check read the table back.

Why: a client that relies on the Data API's documented timeout contract hangs. Clients size their own read timeouts around the 45 s limit and treat StatementTimeoutException as the signal to shorten or chunk the statement; against this emulator the request instead blocks for as long as the statement runs (here 70 s, in general unbounded), so the caller's socket read timeout fires and it sees a generic connection error with no error code, cannot distinguish a too-slow statement from an unavailable database, and has no guarantee about whether the batch committed. Any retry/back-off logic keyed on StatementTimeoutException is dead code, and tests for the documented all-or-nothing behavior of a cancelled batch cannot run at all.

Fix: the BatchExecuteStatement handler in the rds-data service (and the shared statement-execution path it uses with ExecuteStatement) must bound the synchronous execution of a non-transactional statement at the Data API call limit, cancel the in-flight statement when the limit elapses, roll the whole batch back so no parameter set is applied and no backend is left executing it, and serialize the refusal as HTTP 400 with error code StatementTimeoutException and the engine's cancellation message.

Traces: rds-data.batch-execute-statement-past-call-timeout-rejected-and-batch-not-applied.

## Evidence
Expected (real AWS): data.batch_execute_statement(resourceArn=<cluster>, secretArn=<secret>, database=<db>, sql="INSERT INTO <table> (id) SELECT :id FROM (SELECT pg_sleep(:pause)) AS wait", parameterSets=[(id=11,pause=0), (id=12,pause=70), (id=13,pause=0)]) is refused within the 45 s call limit with ResponseMetadata.HTTPStatusCode == 400, Error.Code == "StatementTimeoutException", Error.Message == "canceling statement due to statement timeout"; a follow-up SELECT shows only the control rows (the batch's own ids are absent, including the fast first one), and pg_stat_activity shows no other backend still running the batch's INSERT.

Actual (emulator): no response is returned for that BatchExecuteStatement at all. The SDK client was configured with read_timeout=120 and max_attempts=1 specifically so the service's answer would end the call, and the check still expired on its own budget: "Error: Check timed out after 60.0s". The control batch immediately before it returned 3 updateResults and the table read back [1, 2, 3], so cluster provisioning, the HTTP endpoint, secret resolution and ordinary batch execution all worked — only the over-limit statement never gets cancelled or refused.

## Steps to Reproduce
1. Create an Aurora PostgreSQL Serverless v2 cluster with EnableHttpEndpoint=True plus a db.serverless writer, a Secrets Manager secret holding the master credentials, and wait for the cluster to report Status=available with HttpEndpointEnabled=true.
2. ExecuteStatement: CREATE TABLE ledger_rows (id BIGINT PRIMARY KEY).
3. BatchExecuteStatement with sql "INSERT INTO ledger_rows (id) SELECT :id FROM (SELECT pg_sleep(:pause)) AS wait" and parameterSets [{id:1,pause:0.0},{id:2,pause:0.0},{id:3,pause:0.0}] — observe 3 updateResults and rows [1,2,3] (this part passes).
4. Repeat the same BatchExecuteStatement with parameterSets [{id:11,pause:0.0},{id:12,pause:70.0},{id:13,pause:0.0}], using an SDK read timeout well above 45 s (e.g. botocore Config(read_timeout=120, retries={'max_attempts':1})).
5. Expected: the call is refused at the 45 s call limit with HTTP 400 / StatementTimeoutException / "canceling statement due to statement timeout"; afterwards SELECT id FROM ledger_rows ORDER BY id still returns only [1,2,3] and pg_stat_activity holds no active backend running that INSERT. Observed: the call never returns a refusal within the call limit, so the caller blocks past 45 s (the replayed check expires at 60 s).
