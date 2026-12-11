Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-list-applications-archive-filter-and-paging
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-list-applications-archive-filter-and-paging mgn-connector-name-and-settings-refusals
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-768c9fcf44b790600"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-768c9fcf44b790600"].tags
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-cb1cfcb71f51a3490"].applicationAggregatedStatus.healthStatus
Issue-Key: mgn|ListApplications|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:application/app-cb1cfcb71f51a3490"].tags
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-3025b127825288dc0"].ssmCommandConfig
Issue-Key: mgn|ListConnectors|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:connector/connector-31fd037e93714b290"].ssmCommandConfig
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f

# mgn filtered list responses omit defaulted and empty response members

> _Note: this issue was identified against the code base at commit `d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListApplications

## Description
The mgn list serializers drop response members that AWS always populates, so a list page that carries MORE THAN ONE matching item comes back structurally thinner than the recorded AWS page on every element. This bundle has 2 causes, both on multi-item (filter-matched) list pages. Related open issues cover the single-item shape of the same members but do NOT carry these clusters' replay keys: 20261209T172621Z-mgn-application-responses-omit-aggregated-status-health-empty.md and 20261209T172621Z-mgn-connector-responses-omit-the-defaulted-ssmcommandconfig-structure.md.

Cause 1 of 2: ListApplications omits applicationAggregatedStatus.healthStatus and the empty tags map on every item of a multi-item page.
AWS: Smithy (com.amazonaws.mgn, ListApplications -> ApplicationsList of Application): Application.applicationAggregatedStatus targets ApplicationAggregatedStatus, whose members are lastUpdateDateTime, healthStatus (ApplicationHealthStatus), progressStatus (ApplicationProgressStatus) and totalSourceServers (@default 0). Application.tags targets TagsMap (length 0..50). Recorded behavior: AWS serializes applicationAggregatedStatus.healthStatus for every listed application (the recording shows the healthy-with-no-source-servers value, 'HEALTHY'), and serializes tags as an empty JSON object when the application carries no tags, rather than omitting the member. ListApplications returns HTTP 200 with no error in this case.
Emulator: HTTP 200, but on a page matching two applications BOTH items are missing applicationAggregatedStatus.healthStatus (expected the aggregated health value, got absent) and missing tags (expected {}, got absent). The aggregated-status structure is emitted, so only the healthStatus member and the empty-map tags member are being skipped.
Why: a client that reads item.applicationAggregatedStatus.healthStatus to drive a migration dashboard or a readiness gate sees a null/absent health for every application and cannot distinguish 'healthy' from 'unknown'; an SDK that models tags as a map gets a null instead of an empty map, so tag enumeration over a list page throws instead of yielding zero tags. Because the omission is per element, it is invisible on a single-item listing and only breaks once more than one application exists.
Fix: the ListApplications response serializer / the Application-to-wire projection in the mgn service crate — populate applicationAggregatedStatus.healthStatus from the application's aggregated state for every element, and serialize tags as an empty map rather than omitting it when the tag set is empty. Same projection must be applied to each list element, not just to the first.
Traces: mgn-list-applications-archive-filter-and-paging#task#4 (both arn-keyed items diverge).

Cause 2 of 2: ListConnectors omits the defaulted ssmCommandConfig structure on every item of a multi-item page.
AWS: Smithy (com.amazonaws.mgn, ListConnectors -> ConnectorsList of Connector): Connector.ssmCommandConfig targets ConnectorSsmCommandConfig, whose s3OutputEnabled and cloudWatchOutputEnabled are both @required booleans (outputS3BucketName and cloudWatchLogGroupName are optional). Recorded behavior: AWS returns the ssmCommandConfig structure for every listed connector, with both required booleans present and false when the connector was created without SSM output configuration. ListConnectors returns HTTP 200 with no error in this case.
Emulator: HTTP 200, but on a page matching two connectors BOTH items omit ssmCommandConfig entirely (expected the structure with both required booleans, got absent).
Why: ConnectorSsmCommandConfig's two booleans are @required, so a strict SDK deserializer either rejects the Connector element or surfaces a connector whose SSM output configuration is unknown; a client that reads connector.ssmCommandConfig.cloudWatchOutputEnabled to decide whether to attach a log group dereferences a null. Again the fault only appears once a listing returns more than one connector.
Fix: the ListConnectors response serializer / the Connector-to-wire projection in the mgn service crate — always emit ssmCommandConfig for each element, defaulting s3OutputEnabled and cloudWatchOutputEnabled to false (and omitting only the optional bucket/log-group members) when the connector was stored without an explicit SSM command config.
Traces: mgn-connector-name-and-settings-refusals#task#5 (both arn-keyed items diverge).

## Evidence
Cause 1 — fixture mgn-list-applications-archive-filter-and-paging, step task#4, operation ListApplications, expected status 200, actual status 200:
  $.items[arn="...:application/app-768c9fcf44b790600"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="...:application/app-768c9fcf44b790600"].tags: missing (expected {}, got None)
  $.items[arn="...:application/app-cb1cfcb71f51a3490"].applicationAggregatedStatus.healthStatus: missing (expected 'HEALTHY', got None)
  $.items[arn="...:application/app-cb1cfcb71f51a3490"].tags: missing (expected {}, got None)
(the app-* ids and ARNs above are per-run values from this recording; the requirement is that healthStatus and an empty tags map are present on EVERY element)

Cause 2 — fixture mgn-connector-name-and-settings-refusals, step task#5, operation ListConnectors, expected status 200, actual status 200:
  $.items[arn="...:connector/connector-3025b127825288dc0"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
  $.items[arn="...:connector/connector-31fd037e93714b290"].ssmCommandConfig: missing (expected {'s3OutputEnabled': False, 'cloudWatchOutputEnabled': False}, got None)
(the connector-* ids and ARNs are per-run values; the requirement is that the ssmCommandConfig structure with both @required booleans is present on EVERY element)

Model citations: Smithy Application.applicationAggregatedStatus -> ApplicationAggregatedStatus{lastUpdateDateTime, healthStatus, progressStatus, totalSourceServers @default 0}; Application.tags -> TagsMap @length 0..50; Connector.ssmCommandConfig -> ConnectorSsmCommandConfig{s3OutputEnabled @required, cloudWatchOutputEnabled @required, outputS3BucketName, cloudWatchLogGroupName}. Neither ListApplications nor ListConnectors models an error for this path (ListApplications: UninitializedAccountException; ListConnectors: UninitializedAccountException, ValidationException), so 200 is correct and only the body shape diverges.

## Steps to Reproduce
Cause 1: replay fixture mgn-list-applications-archive-filter-and-paging and stop at step task#4. It creates several applications (no tags, no source servers), then POSTs /ListApplications with a filter that matches two of them. Inspect the 200 body: each element of items lacks applicationAggregatedStatus.healthStatus and lacks the tags member, whereas the recorded AWS page carries healthStatus on each element and tags as {}.

Cause 2: replay fixture mgn-connector-name-and-settings-refusals and stop at step task#5. It creates two connectors without SSM output configuration, then POSTs /ListConnectors. Inspect the 200 body: neither element carries ssmCommandConfig, whereas the recorded AWS page carries ssmCommandConfig with s3OutputEnabled=false and cloudWatchOutputEnabled=false on each element.

In both cases re-replay the named fixture/step after the fix; a single-item listing will not reproduce either cause.
