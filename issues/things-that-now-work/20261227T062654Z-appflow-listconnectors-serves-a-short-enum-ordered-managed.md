Issue-Source: trace-sweep-divergence
Issue-Trace: appflow-catalog-list-connectors
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appflow-catalog-list-connectors
Issue-Shape-Id: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Key: appflow|ListConnectors|2xx->2xx|$.connectors[*]
Issue-Finder-Service: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda
Issue-Commit: 9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa

# appflow ListConnectors serves a short, enum-ordered managed catalog instead of AWS's published connector listing

> _Note: this issue was identified against the code base at commit `9d6066cdbc77ea01786c0d31c2c7ad5c4cc794fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListConnectors

## Description
1 cause.

Cause 1 of 1: ListConnectors publishes a catalog built from the modelled ConnectorType enum — in the enum's declaration order and with one entry per enum value — where AWS publishes a longer listing, in a different order, that also contains the Lambda-provisioned connectors AWS itself registered.

AWS: Smithy: ListConnectors (POST /list-connectors, success 200) returns ListConnectorsResponse{connectors: ConnectorList of ConnectorDetail, nextToken}; input maxResults (@range 1..100) and nextToken; errors InternalServerException(500), ValidationException(400). ConnectorDetail members: connectorDescription, connectorName, connectorOwner, connectorVersion, applicationType, connectorType (ConnectorType enum), connectorLabel, registeredAt, registeredBy, connectorProvisioningType, connectorModes, supportedDataTransferTypes. The model states nothing about WHICH connectors the listing contains or in what order, so for the catalog itself this is recorded behavior only. The recording shows AWS answering 200 with a listing of 81+ entries that has two properties the emulator's does not: (a) the AWS-managed entries appear in an order of AWS's own, not the ConnectorType enum's — at the position the emulator fills with the 12th enum value (SNOWFLAKE), the recording carries the Lookout for Metrics entry (connectorType/connectorName/connectorLabel 'LOOKOUTMETRICS', connectorDescription 'Amazon Lookout for Metrics', connectorModes ['DESTINATION'], connectorOwner/registeredBy 'AWS', connectorVersion '1.0', applicationType/connectorProvisioningType/registeredAt/supportedDataTransferTypes unset); and (b) beyond the managed entries the listing continues with connectors of connectorType 'CustomConnector' whose connectorProvisioningType is 'LAMBDA', whose connectorOwner and registeredBy are 'AWS' and which carry a registeredAt instant, each named by its own connectorLabel/connectorName (the recording's examples include CircleCI, Microsoft Teams and Kustomer) — i.e. the connectors AWS publishes as Lambda-provisioned custom connectors rather than as modelled enum types. Note the per-connector registeredAt values and the exact membership of that tail are recorded data, not a template: the requirement is that the listing carries these AWS-published entries with those member shapes, not any one recorded timestamp.

Emulator: answers 200 with a well-formed ConnectorList, but one derived solely from crate::state::VENDED_CONNECTORS via managed_connector_catalog(): exactly one entry per modelled ConnectorType value, emitted in the enum's declaration order, with connectorName/connectorType/connectorLabel all set to the upper-cased token and applicationType, connectorProvisioningType, registeredAt and supportedDataTransferTypes deliberately unset. Replay reports '$.connectors[11]: missing (expected LOOKOUTMETRICS entry ..., got SNOWFLAKE entry ...)' — the 12th enum value sits where AWS puts Lookout for Metrics — and then '$.connectors[24] .. $.connectors[80]: missing (... got None)': once the enum is exhausted the emulator's list simply ends, so every AWS-published Lambda-provisioned CustomConnector entry is absent. Expected status 200, actual status 200; the divergence is entirely in the body (divergence_key service=appflow|ListConnectors|status=200->200|keys=$.connectors[11],$.connectors[24]...$.connectors[80]).

Why: ListConnectors is the discovery call a client makes to learn what it may build a flow with, so a client that enumerates the emulator's answer concludes the AWS-published Lambda-provisioned connectors do not exist and never attempts a CreateConnectorProfile/CreateFlow against one; a client that indexes or pages the listing (it is @paginated on maxResults/nextToken) lands on a different connector at the same offset than it does on AWS, and one that filters for a connector by label or counts the catalog gets a short, differently ordered result. Because the status is 200 and the shape is valid, nothing surfaces the gap.

Fix: the appflow managed-connector catalog in state — crate::state::VENDED_CONNECTORS and the projection over it in src/state/connector_catalog.rs (managed_connector_catalog / managed_connector_detail), which is what src/ops/list_connectors.rs chains the account's own registrations onto. The catalog must carry the connectors AWS publishes, in AWS's published order, including the entries whose connectorType is CustomConnector with connectorProvisioningType LAMBDA, connectorOwner/registeredBy 'AWS' and a registeredAt instant, rather than one entry per modelled enum value in enum order.

Traces: appflow-catalog-list-connectors#task#1.

## Evidence
Fixture appflow-catalog-list-connectors, step task#1, operation ListConnectors: expected status 200, actual status 200, verdict mismatch.
Detail (replay): "$.connectors[11]: missing (expected {'applicationType': None, 'connectorDescription': 'Amazon Lookout for Metrics', 'connectorLabel': 'LOOKOUTMETRICS', 'connectorModes': ['DESTINATION'], 'connectorName': 'LOOKOUTMETRICS', 'connectorOwner': 'AWS', 'connectorProvisioningType': None, 'connectorType': 'LOOKOUTMETRICS', 'connectorVersion': '1.0', 'registeredAt': None, 'registeredBy': 'AWS', 'supportedDataTransferTypes': None}, got {'connectorDescription': 'Snowflake', 'connectorName': 'SNOWFLAKE', ... 'connectorType': 'SNOWFLAKE', 'connectorLabel': 'SNOWFLAKE', 'connectorModes': ['DESTINATION']})"; then "$.connectors[24]: missing (expected {... 'connectorLabel': 'CircleCI', 'connectorModes': ['SOURCE'], 'connectorName': 'CircleCI', 'connectorOwner': 'AWS', 'connectorProvisioningType': 'LAMBDA', 'connectorType': 'CustomConnector', 'connectorVersion': '1.0', 'registeredAt': <instant>, 'registeredBy': 'AWS'}, got None)", the same for $.connectors[25] (Microsoft Teams), $.connectors[26] (Kustomer) and on through $.connectors[80] — i.e. everything past the emulator's 24 enum-derived entries is absent.
divergence_key: service=appflow|ListConnectors|status=200->200|keys=$.connectors[11],$.connectors[24],$.connectors[25],...,$.connectors[80]
Index evidence that the order is the enum's: the modelled ConnectorType enum is [Salesforce, Singular, Slack, Redshift, S3, Marketo, Googleanalytics, Zendesk, Servicenow, Datadog, Trendmicro, Snowflake, ...] — its 12th value (index 11) is Snowflake, which is exactly what the emulator serves at $.connectors[11], while AWS serves LOOKOUTMETRICS there. The enum has 24 values, which is exactly where the emulator's list stops ($.connectors[24] onwards are missing).
Code basis: services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/src/ops/list_connectors.rs:162-177 chains crate::state::managed_connector_catalog() with the account's registered_connectors; src/state/connector_catalog.rs:135-140 builds that catalog as one managed_connector_detail per entry of crate::state::VENDED_CONNECTORS, in that table's declaration order, and src/state/connector_catalog.rs:114-127 leaves applicationType, connectorProvisioningType, registeredAt and supportedDataTransferTypes unset for every entry.
Model basis: smithy_query(operation="ListConnectors") — POST /list-connectors, code 200, paginated{inputToken nextToken, outputToken nextToken, pageSize maxResults}, output connectors: ConnectorList; smithy_query(shape="ConnectorDetail,ConnectorList,ConnectorType").
Not covered by any open issue: the other open appflow issues concern error-message wording (20261225T155126Z-appflow-connector-not-found-404s-share-one-emulator, 20261029T192701Z-appflow-error-message-text-diverges-from-aws-wording), a ListTagsForResource stub, Glue cataloging flows and concurrent StartFlow — none touches the connector catalog ListConnectors publishes.

## Steps to Reproduce
1. Clone the repo and boot the emulator, then replay the wire corpus (replay_wire_corpus).
2. Against a fresh account that has registered no custom connectors of its own, POST /list-connectors with no maxResults and no nextToken (ListConnectors).
3. Observe the 200 response body: the emulator returns one entry per modelled ConnectorType value, in the enum's declaration order, and nothing after them — $.connectors[11] is the SNOWFLAKE entry and $.connectors[24] and beyond do not exist.
4. Compare with the recorded AWS answer for the same call: $.connectors[11] is the LOOKOUTMETRICS entry (connectorDescription 'Amazon Lookout for Metrics', connectorModes ['DESTINATION']), and the listing continues past the managed entries with AWS-published connectors of connectorType 'CustomConnector' / connectorProvisioningType 'LAMBDA' / registeredBy 'AWS' that carry a registeredAt instant.
5. Confirm the fix by re-replaying fixture appflow-catalog-list-connectors, step task#1; the listing must match AWS's membership and order, not the ConnectorType enum's.
