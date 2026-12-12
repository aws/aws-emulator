Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
Issue-Key: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs|_body#1|Timeout|time.sleep(_POLL_S)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 9150faff5fcee00075c784b939d9774cbea0ec8a

# elasticache__logs: the slow-log → CloudWatch Logs delivery flow still reaches no gradable observation — the check is cut at the replay bound with no frame and no assertion (recurrence of a fixed issue)

> _Note: this issue was identified against the code base at commit `9150faff5fcee00075c784b939d9774cbea0ec8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCacheCluster

## Description
One root cause (Cause 1 of 1), grounded in the only failing elasticache__logs check in this replay — the single failure in the whole report that the suite marked neither "ALREADY FILED" nor "OWNED by" an open issue.

This is a RECURRENCE of 20261129T053907Z-elasticache-logs-the-slow-log-to-cloudwatch-logs--r3.md (status: fixed), whose Issue-Key pinned exactly this check and this signature ('Timeout' with no frame). That fix did not restore the flow: the check still produces no graded observation at all. It is also the third recurrence after 20261124T110659Z-elasticache-logs-the-slow-log-delivery-join-makes.md (fixed) and 20261123T163447Z-elasticache-logs-the-slow-log-to-cloudwatch-logs--r2.md (fixed). Not described here as a new defect: the same cause has been closed three times and is still present. Two OPEN elasticache__logs issues do NOT cover it — 20261119T003525Z-elasticache-logs-delivered-slow-log-records-are-synthesised.md asserts on members of a record that is already delivered (ClientAddress placeholder '?:0', empty ClientName), an assertion far inside this check that this run never reaches; neither carries this run's replay key, which is why the report left this check unowned.

Cause 1 of 1: the ElastiCache slow-log vended-log delivery path to CloudWatch Logs produces nothing a client can grade. The check creates a redis cache parameter group with slowlog-log-slower-than=0 and slowlog-max-len raised, creates a destination log group /aws/elasticache/<name>, creates a single-node redis cluster (cache.t3.micro, NumCacheNodes 1, Port 6379, a cache subnet group, TransitEncryptionEnabled=false) with LogDeliveryConfigurations=[{LogType 'slow-log', DestinationType 'cloudwatch-logs', DestinationDetails.CloudWatchLogsDetails.LogGroup <group>, LogFormat 'json', Enabled true}], polls DescribeCacheClusters for CacheClusterStatus 'available' and for that configuration's Status 'active', reads CacheNodes[0].Endpoint with ShowCacheNodeInfo=true, runs one read-only marker verb per arm (GETRANGE enabled, STRLEN while disabled, TYPE after re-enable) and joins the delivered JSON records out of the log group. The replay's complete diagnostic is 'Check timed out after 60.0s' — no stack frame, no assertion, no HTTP status, no error code — so not one step of that sequence was ever compared.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): CreateCacheCluster takes LogDeliveryConfigurations (LogDeliveryConfigurationRequestList of LogDeliveryConfigurationRequest {LogType, DestinationType, DestinationDetails, LogFormat, Enabled}) and returns CacheCluster; DescribeCacheClusters (paginated on Marker, input ShowCacheNodeInfo) returns CacheClusters with CacheClusterStatus, CacheNodes[].Endpoint {Address, Port} and LogDeliveryConfigurations; ModifyCacheCluster takes LogDeliveryConfigurations plus ApplyImmediately and returns CacheCluster. LogDeliveryConfiguration.Status targets enum LogDeliveryConfigurationStatus = active|enabling|modifying|disabling|error; CloudWatchLogsDestinationDetails carries LogGroup. Documented behavior (https://docs.aws.amazon.com/AmazonElastiCache/latest/dg/Log_Delivery.html) plus recorded behavior: each of those calls answers HTTP 200 at once and the status members advance monotonically to a terminal value a polling client observes — CacheClusterStatus 'creating' then 'available'; a newly requested slow-log configuration 'enabling' then 'active'; after a disable carrying only the log type with ApplyImmediately=true, 'disabling' then gone; 'enabling' then 'active' again on re-enable. A command executed against the node endpoint is delivered into the configured log group as a JSON record carrying CacheClusterId, CacheNodeId, Id, Timestamp, 'Duration (us)', Command (with key names and values redacted as '<VERB> ... (N more arguments)'), ClientAddress and ClientName. This is a success path: the model declares no error for it and the recording carries no error code or non-2xx status to match.
  Emulator: nothing in the sequence is gradable. The only output the replay produced is 'Error: Check timed out after 60.0s'. The emulator therefore never returned a terminal CacheClusterStatus, never drove the slow-log LogDeliveryConfigurations[].Status to a terminal value, and never delivered a slow-log record for the suite to compare. Hypothesis: one of the three control-plane waits (CacheClusterStatus to 'available'; the slow-log configuration Status to 'active' after the create; its Status off 'active' after ModifyCacheCluster with ApplyImmediately=true) never reaches a terminal value, or each poll is charged the client's full poll interval, so the control-plane waits alone consume the client's budget before the delivery join begins.
  Why: a client wiring ElastiCache slow logs into CloudWatch Logs can never confirm the wiring. A poll loop over DescribeCacheClusters either hangs or advances more slowly than the client's own timeout, so 'still enabling', 'active' and 'no delivery path at all' become indistinguishable — the exact distinction the enabled / disabled / re-enabled arms rest on. Automation gated on a delivery configuration becoming active, and any consumer reading slow-log records from the destination group, stall indefinitely; a disable can never be shown to suppress delivery because delivery was never observed working.
  Fix: the elasticache crate's CreateCacheCluster and ModifyCacheCluster handlers and the cache-cluster state behind DescribeCacheClusters (CacheClusterStatus, CacheNodes[].Endpoint, LogDeliveryConfigurations[].Status) must advance those status members to their terminal enum values promptly, and the slow-log delivery component must publish engine-recorded entries, with the documented members, into the configured CloudWatch Logs group, and stop publishing while the configuration is disabled — so a polling client converges inside a normal client timeout.
  Traces: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs (suite report section '### elasticache__logs', verdict [mismatch]).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout. Overall: 1279/1457 passed (87.8%); per-service line 'elasticache__logs 1/2 (50%) 1 failed'.

Failing check exactly as the report lists it:

### elasticache__logs

#### [mismatch] elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs
Error: Check timed out after 60.0s

That single line is the entire diagnostic the replay produced. There is no stack frame, no assertion text, no AWS error code and no HTTP status, because the run was cut off before the first graded observation. The check is NOT marked 'OWNED by' or 'ALREADY FILED' in the report — it is the only one of the 159 listed failures that is not.

Expected (AWS):
- CreateCacheCluster answers 200 with CacheCluster echoing CacheClusterId and CacheClusterStatus 'creating'.
- DescribeCacheClusters then reports CacheClusterStatus 'available', exactly one CacheNodes entry with Endpoint.Address and Endpoint.Port, and a LogDeliveryConfigurations entry with LogType 'slow-log', DestinationType 'cloudwatch-logs', DestinationDetails.CloudWatchLogsDetails.LogGroup equal to the requested group, LogFormat 'json' and Status 'active'.
- The read-only verb issued against that endpoint is delivered into the destination log group as a JSON record carrying CacheClusterId, CacheNodeId, Id, Timestamp, 'Duration (us)', Command (key names/values redacted), ClientAddress and ClientName.
- ModifyCacheCluster with ApplyImmediately=true and that configuration disabled (naming only the log type) drives Status off 'active', and a verb issued in that window is NOT delivered.
- Re-enabling returns Status to 'active' and a later verb is delivered again.

Actual (emulator): none of the above is observed. The check is killed at the replay budget with no response graded at any step.

Message/status note: this is a success path, so the requirement carries no error code and no error message — the requirement is the HTTP 200 answers plus the terminal enum values of CacheClusterStatus and LogDeliveryConfiguration.Status (model enum: active|enabling|modifying|disabling|error) and the presence of the delivered record with the documented members. The cluster id, log-group name, parameter-group name, engine version, VPC CIDR, node address/port, and the record's Id / Timestamp / 'Duration (us)' values are per-run values that fill the template and are not part of it; the harness's own 60 s budget number is likewise not a requirement.

Recurrence evidence: 20261129T053907Z-elasticache-logs-the-slow-log-to-cloudwatch-logs--r3.md is marked fixed and carries Issue-Trace-Ids: elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs with Issue-Key '...|_body#1|Timeout|time.sleep(_POLL_S)' — the identical check and the identical frameless-timeout signature observed again here.

Model evidence: CreateCacheCluster input LogDeliveryConfigurations -> LogDeliveryConfigurationRequestList, output CacheCluster; DescribeCacheClusters input ShowCacheNodeInfo, output CacheClusters (CacheClusterStatus, CacheNodes[].Endpoint, LogDeliveryConfigurations), paginated on Marker; ModifyCacheCluster input LogDeliveryConfigurations + ApplyImmediately; LogDeliveryConfiguration.Status -> enum LogDeliveryConfigurationStatus = active|enabling|modifying|disabling|error; CloudWatchLogsDestinationDetails.LogGroup.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1, check elasticache__logs.slow-log-delivery-lands-the-engine-command-in-cloudwatch-logs.
2. CreateCacheParameterGroup for the redis family that DescribeCacheEngineVersions reports, then ModifyCacheParameterGroup with ParameterNameValues [{slowlog-log-slower-than, '0'}, {slowlog-max-len, '1000'}].
3. CreateLogGroup in CloudWatch Logs, e.g. /aws/elasticache/<name>.
4. CreateCacheCluster with Engine 'redis', CacheNodeType 'cache.t3.micro', NumCacheNodes 1, Port 6379, that parameter group, a cache subnet group in the executor VPC, TransitEncryptionEnabled=false, and LogDeliveryConfigurations [{LogType 'slow-log', DestinationType 'cloudwatch-logs', DestinationDetails.CloudWatchLogsDetails.LogGroup <group>, LogFormat 'json', Enabled true}]. Confirm 200 and that the response echoes CacheClusterId with CacheClusterStatus 'creating'.
5. Poll DescribeCacheClusters until CacheClusterStatus is 'available' AND the slow-log LogDeliveryConfigurations entry reports Status 'active' with the requested LogGroup and LogFormat 'json'. Observe that these waits do not converge inside a normal client timeout.
6. DescribeCacheClusters with ShowCacheNodeInfo=true, read CacheNodes[0].Endpoint, issue one read-only verb (e.g. GETRANGE) against it, then FilterLogEvents on the destination log group for a JSON slow-log record naming that verb and CacheClusterId, with CacheNodeId, Id, Timestamp, 'Duration (us)', Command, ClientAddress and ClientName.
7. ModifyCacheCluster with ApplyImmediately=true and the slow-log configuration disabled (log type only); poll until its Status is no longer 'active', issue another verb (e.g. STRLEN) and confirm no new record arrives.
8. ModifyCacheCluster with ApplyImmediately=true re-enabling the configuration; confirm Status returns to 'active' and a later verb (e.g. TYPE) is delivered again.
9. Re-replay the check: it must reach and grade these assertions instead of being cut at the replay bound with no frame.
