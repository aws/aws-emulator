Issue-Source: trace-sweep-divergence
Issue-Trace: logs-b2-delivery-source-destination-pipeline
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: logs-b2-delivery-source-destination-pipeline logs-catalog-describe-configuration-templates
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|DescribeConfigurationTemplates|2xx->2xx|$.configurationTemplates[*]
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: aa1c4ad8685768758808838e3194aeb8e3406bfe

# logs DescribeConfigurationTemplates catalog set A: aidevops autoloop bedrock bedrock-agentcore context eks rows are emulator-authored

> _Note: this issue was identified against the code base at commit `aa1c4ad8685768758808838e3194aeb8e3406bfe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationTemplates

## Description
7 net-new causes, all one root fault: the emulator SYNTHESISES the vended-log-delivery configuration-template catalog instead of serving AWS's published rows, so for a given filter it answers with rows AWS does not publish, omits rows AWS does publish, and orders the list differently.

AWS (shared by all seven causes): DescribeConfigurationTemplates returns the read-only vended-log-delivery catalog. Smithy: DescribeConfigurationTemplates input {service @length 1..255 @pattern ^[\w_-]*$, logTypes @length 1..10, resourceTypes @length 1..10, deliveryDestinationTypes @length 1..4, limit @range 1..50}, output configurationTemplates -> ConfigurationTemplates (list), paginated(items=configurationTemplates, pageSize=limit); errors ResourceNotFoundException/ValidationException/ThrottlingException (400) and ServiceUnavailableException (500). The catalog CONTENT - which (service, logType, resourceType, deliveryDestinationType) rows exist, their allowedFields and per-field `mandatory` flags, allowedOutputFormats, allowedSuffixPathFields, allowedFieldDelimiters, defaultDeliveryConfigValues.recordFields / fieldDelimiter / s3DeliveryConfiguration.suffixPath, s3TablesIntegration and allowedActionForAllowVendedLogsDeliveryForResource - is NOT modeled in Smithy: recorded behavior only, and the fixtures record AWS's published rows. Every cause below is HTTP 200 -> 200, so the divergence is purely in the served catalog body.

Emulator (shared): a generated row set is returned, keyed only loosely on the filter, so rows are missing, substituted or extra at the list positions the client reads.

Why (shared): this catalog is the contract a client reads BEFORE calling CreateDelivery - allowedFields/`mandatory` tell it which recordFields it may request, allowedOutputFormats and allowedFieldDelimiters which output format it may ask for, allowedSuffixPathFields which S3 suffixPath tokens are legal, and allowedActionForAllowVendedLogsDeliveryForResource which IAM action the resource policy must grant. A client that enumerates the catalog and branches on it builds a delivery configuration AWS would refuse, or never discovers a destination type (XRAY) the service really supports, and a console/IaC tool that renders the catalog shows a log-type inventory that does not exist.

Fix: the DescribeConfigurationTemplates handler's catalog data source (the static configuration-template table it serves from) and the filter/ordering logic that selects rows out of it - the table must carry AWS's published rows verbatim and the handler must return them in AWS's order rather than generating a row per requested filter.

Cause 1 of 7 - extra row for a bedrock/project TRACES template. Fixture logs-b2-delivery-source-destination-pipeline, step task#2. Emulator serves an EXTRA element at $.configurationTemplates[30] (expected None): {service: bedrock, logType: TRACES, resourceType: project, deliveryDestinationType: XRAY, defaultDeliveryConfigValues.recordFields: [trace], allowedFields: [resource_arn (mandatory false), trace (mandatory true)], allowedOutputFormats: [], allowedActionForAllowVendedLogsDeliveryForResource: bedrock:AllowVendedLogDeliveryForResource, allowedFieldDelimiters: [tab, space, comma]}. AWS returns no such row for this filter.

Cause 2 of 7 - the whole aidevops row set is absent. Fixture logs-catalog-describe-configuration-templates, step task#1 (cluster also covers task#2, task#7, task#17, task#22, task#26, task#29). $.configurationTemplates[0] through [5] are reported missing: AWS returns at [0] the aidevops row (allowedActionForAllowVendedLogsDeliveryForResource aidevops:AllowVendedLogDeliveryForResource, allowedFields timestamp/resource_arn(mandatory)/resource_id/event_timestamp(mandatory)/optional_account_id/optional_agent_space_id/optional_level/optional_association_id/optional_status/optional_webhook_id/optional_mcp_endpoint_url/optional_service_type/optional_service_endpoint_url/optional_service_id/optional_request_id/optional_operation/optional_task_type/optional_task_id/optional_reference/optional_error_type/optional_error_message/optional_details, allowedOutputFormats [plain, json, w3c, parquet], allowedSuffixPathFields [accountid, region, resource_id, yyyy, MM, dd, HH]); the emulator returns nothing at those positions.

Cause 3 of 7 - the autoloop edgegateway rows are absent. Fixture logs-catalog-describe-configuration-templates, step task#4. $.configurationTemplates[9] through [20] are reported missing; AWS returns at [9] the autoloop INFO_LOGS/edgegateway/S3 row (allowedFields timestamp, resource_arn, event_timestamp, log_timestamp, transformer_arn, object_identifier, event_identifier, trace_identifier, edge_subscription_identifier, revision, log_message, edge_sync_configuration_identifier; defaultDeliveryConfigValues.s3DeliveryConfiguration.suffixPath {region}/{yyyy}/{MM}/{dd}/{HH}/; allowedSuffixPathFields [accountid, region, yyyy, MM, dd, HH]) and the emulator returns nothing there.

Cause 4 of 7 - a bedrock TRACES/XRAY row is substituted by a RUNTIME_LOGS/S3 row. Fixture logs-catalog-describe-configuration-templates, step task#5. At $.configurationTemplates[7] AWS returns {service bedrock, logType TRACES, resourceType agentic-retrieve-stream, deliveryDestinationType XRAY, allowedFields [timestamp, resourceArn, trace(mandatory true)], allowedOutputFormats [], defaultDeliveryConfigValues.recordFields [trace]}; the emulator instead serves {service bedrock, logType RUNTIME_LOGS, resourceType agentic-retrieve-stream, deliveryDestinationType S3, 14 allowedFields (timestamp, resource_id, resourceId, traceId, spanId, sessionId, requestId, operation, attributes, body, eventType, eventVersion, eventName, level), allowedOutputFormats [plain, json, w3c, parquet]}. Positions [7] through [17] all diverge: the logType and deliveryDestinationType are wrong, so an XRAY trace destination is undiscoverable.

Cause 5 of 7 - the entire bedrock-agentcore answer diverges. Fixture logs-catalog-describe-configuration-templates, step task#6. All 48 positions $.configurationTemplates[0]..[47] are reported divergent. AWS returns at [0] the bedrock-agentcore APPLICATION_LOGS/workload-identity/S3 row (allowedActionForAllowVendedLogsDeliveryForResource bedrock-agentcore:AllowVendedLogDeliveryForResource; allowedFields timestamp, resource_arn(mandatory), workload_identity_id, event_timestamp(mandatory), request_id, trace_id, span_id, operation_name, operation_type, start_time, end_time, duration_ms, account_id, request, response, resource, attributes, timeUnixNano, severityNumber, severityText, body, traceId, spanId; allowedSuffixPathFields [accountid, region, workload_identity_id, yyyy, MM, dd, HH]); the emulator's row set does not line up with it at any index.

Cause 6 of 7 - the context agent-context TRACES row is absent. Fixture logs-catalog-describe-configuration-templates, step task#10 (cluster also covers task#11, task#16). AWS returns exactly one row {service context, logType TRACES, resourceType agent-context, deliveryDestinationType XRAY, allowedFields [trace (mandatory true)], allowedOutputFormats [], defaultDeliveryConfigValues.recordFields [trace], allowedActionForAllowVendedLogsDeliveryForResource context:AllowVendedLogDeliveryForResource}; the emulator returns None at $.configurationTemplates[0], i.e. an empty catalog for service=context.

Cause 7 of 7 - the eks row set is mis-ordered/substituted. Fixture logs-catalog-describe-configuration-templates, step task#14. 43 positions ($.configurationTemplates[0] and [3]..[44]) diverge: AWS returns at [0] the eks EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS/argocd/S3 row (allowedFields timestamp, resource_arn(mandatory), resource_id, event_timestamp(mandatory), stream, level, message, error, version, component, duration; allowedSuffixPathFields [accountid, region, resource_id, yyyy, MM, dd, HH]) and the emulator's list does not present AWS's rows at AWS's indices, so a client paging the catalog with `limit` reads a different page of rows than AWS serves.

Note: no existing open issue covers the DescribeConfigurationTemplates catalog; the nearest open logs issues (20261225T020606Z-logs-startquery-the-over-cap-datefloor-bin-period, 20261227T214022Z-logs-insights-parse-ignores-the-literal-text-after) concern Insights query handling and are unrelated.

## Evidence
All seven causes replay HTTP 200 against an expected HTTP 200: the status is right and only the served catalog body diverges.

Cause 1 (logs-b2-delivery-source-destination-pipeline#task#2): $.configurationTemplates[30]: extra - expected None, got {'service': 'bedrock', 'logType': 'TRACES', 'resourceType': 'project', 'deliveryDestinationType': 'XRAY', 'defaultDeliveryConfigValues': {'recordFields': ['trace']}, 'allowedFields': [{'name': 'resource_arn', 'mandatory': False}, {'name': 'trace', 'mandatory': True}], 'allowedOutputFormats': [], 'allowedActionForAllowVendedLogsDeliveryForResource': 'bedrock:AllowVendedLogDeliveryForResource', 'allowedFieldDelimiters': ['\t', ' ', ',']}.

Cause 2 (logs-catalog-describe-configuration-templates#task#1, 7 steps affected): $.configurationTemplates[0]..[5]: missing - expected the aidevops rows (e.g. [0] allowedActionForAllowVendedLogsDeliveryForResource 'aidevops:AllowVendedLogDeliveryForResource', 22 allowedFields from timestamp through optional_details, allowedOutputFormats ['plain','json','w3c','parquet']), got None.

Cause 3 (logs-catalog-describe-configuration-templates#task#4): $.configurationTemplates[9]..[20]: missing - expected the autoloop 'INFO_LOGS'/'edgegateway'/'S3' rows, got None.

Cause 4 (logs-catalog-describe-configuration-templates#task#5): $.configurationTemplates[7]..[17]: expected logType 'TRACES' / deliveryDestinationType 'XRAY' / allowedFields [timestamp, resourceArn, trace(mandatory)] / allowedOutputFormats [], got logType 'RUNTIME_LOGS' / deliveryDestinationType 'S3' / 14 allowedFields / allowedOutputFormats ['plain','json','w3c','parquet'].

Cause 5 (logs-catalog-describe-configuration-templates#task#6): all 48 positions $.configurationTemplates[0]..[47] diverge; expected [0] = bedrock-agentcore 'APPLICATION_LOGS'/'workload-identity'/'S3' with allowedSuffixPathFields ['accountid','region','workload_identity_id','yyyy','MM','dd','HH'].

Cause 6 (logs-catalog-describe-configuration-templates#task#10, 3 steps affected): $.configurationTemplates[0]: missing - expected the context 'TRACES'/'agent-context'/'XRAY' row with allowedFields [{'mandatory': True, 'name': 'trace'}], got None.

Cause 7 (logs-catalog-describe-configuration-templates#task#14): 43 positions ($.configurationTemplates[0], [3]..[44]) diverge for service=eks; expected [0] = 'EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS'/'argocd'/'S3'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture logs-b2-delivery-source-destination-pipeline step task#2 - DescribeConfigurationTemplates - and compare $.configurationTemplates[30] against the recording (an extra bedrock/project TRACES/XRAY row is served).
3. Causes 2-7: replay fixture logs-catalog-describe-configuration-templates steps task#1, task#4, task#5, task#6, task#10 and task#14 - each issues DescribeConfigurationTemplates with a different `service` filter (aidevops, autoloop, bedrock, bedrock-agentcore, context, eks) - and diff the returned $.configurationTemplates list element-by-element against the recorded response.
4. All six steps return HTTP 200; the divergence is entirely in the catalog rows, their field sets/mandatory flags and their list positions.

## Resolution

The catalogue's rows carry what each sender publishes, per row rather than per derivation:

* a template for the X-Ray trace destination carries the TRACE, and the fields a sender allows
  AROUND the trace are that row's published data instead of one list substituted for every sender
  — the agent context service allows the trace alone, the Bedrock managed-agent project allows the
  resource ARN beside it and the Bedrock agentic streaming resource allows the record's own
  ingestion timestamp and the resource ARN in that sender's spelling;
* a kind of resource whose own identifier its sender publishes names the sending resource by THAT
  identifier in its record — the same variable the row offers for an S3 suffix path — and holds it
  back from the default record field list exactly as the generic bare id is held back (the
  AgentCore workload identity, gateway, memory and runtime resources);
* the suffix-path variables are ONE list per sender, so every kind of resource the EKS sender vends
  logs from publishes the generic list;
* the AutoLoop edge gateway, the Bedrock agentic streaming resource's trace template and the agent
  context service's trace template are published rows of the catalogue.

Cause by cause, against the recorded units (`replay_issue_units`, whose recorded bodies are
withheld):

* Cause 3 (AutoLoop edge gateway) — FIXED for the rows the report names: replaying the bound step
  moves its single remaining divergence by exactly three positions, so the three new templates are
  the recorded ones. The autoloop slice's `[12]`..`[20]` are three further kinds of resource of that
  sender which the report does not name.
* Cause 4 (the Bedrock agentic stream's TRACES/XRAY template at `[7]`) — FIXED: published before
  that resource's runtime logs, carrying the fields the report quotes.
* Cause 6 (the agent context service) — FIXED: the one row the report states is published, and the
  replay confirms it (removing it puts the diverged-step count back up by one).
* Cause 5 (bedrock-agentcore) — the row the report quotes at `[0]` is published as recorded now
  that the record names the workload identity by its own identifier. The recording holds 48 rows
  where the published (service, log type) pairings yield 42; the two further pairings are not named.
* Cause 7 (eks) — the row the report quotes at `[0]` is published as recorded now that the sender's
  suffix-path variables are the generic list. The order and identity of the rows after `[2]` need
  log types the report does not name.
* Cause 2 (aidevops) — NOT fixed: every member the report quotes for the missing `[0]` (the IAM
  action, the 22 allowed fields, the four output formats and the suffix-path variables) is what this
  catalogue already publishes for the aidevops rows, and the bound step's page confirms it — its
  first six elements are those rows and they match the recording. The six rows reported missing are
  therefore kinds of resource of that sender the report does not name.
* Cause 1 (an extra bedrock/project TRACES row) — NOT reproducible against this catalogue: removing
  that row and restoring it leaves the replay verdict byte-identical, so it is not in the page that
  step serves, and the same recording publishes it at the bedrock slice's `[6]` (cause 4 reports
  that slice diverging only from `[7]`). One element of that page still differs and the report names
  no row for it.

Covered by `vended_log_catalogue_published_row_data.rs` in the CloudWatch Logs crate (trace
templates per sender, the resource-kind identifier across six AgentCore resource kinds, one
suffix-path list per sender over the EKS rows, and the AutoLoop rows in their published order), with
the existing catalogue suites asserting the rows whole over the wire.

