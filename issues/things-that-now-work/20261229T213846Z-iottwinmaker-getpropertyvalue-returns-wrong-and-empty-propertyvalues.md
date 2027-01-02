Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-entity-composite-component-property-name-length
Issue-Step: task#13
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-entity-composite-component-property-name-length iottwinmaker-tabular-property-filter-list-value-entry-bound iottwinmaker-tabular-property-filter-operator-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|GetPropertyValue|2xx->2xx|$.propertyValues.rrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrrr.propertyValue.doubleValue
Issue-Key: iottwinmaker|GetPropertyValue|2xx->2xx|$.propertyValues
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iottwinmaker GetPropertyValue returns wrong and empty propertyValues

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPropertyValue

## Description
Two net-new causes in the GetPropertyValue read path: the latest value it returns for a property is not the value that was written, and for one read shape it returns no `propertyValues` map at all. No open iottwinmaker issue covers GetPropertyValue's success path (the open 20261229T142237Z-iottwinmaker-5-net-new-causes-batchputpropertyvalues-refuses-an.md touches GetPropertyValue only for a refusal message).

AWS: Smithy: GetPropertyValue (POST /workspaces/{workspaceId}/entity-properties/value, httpError-free 200) returns `propertyValues`, a PropertyLatestValueMap keyed by the requested selectedProperties entry, each value a PropertyLatestValue carrying `propertyReference` (componentName/entityId/propertyName as requested) and `propertyValue` (a DataValue). Recorded behavior: the map contains one entry per selected property, its propertyReference echoes the componentName, entityId and propertyName from the request, and its propertyValue carries the value most recently written for that property -- a DOUBLE property written as 7.5 reads back as doubleValue 7.5; a property with no written value still yields an entry carrying only the propertyReference.
Emulator: Cause 1 -- returns doubleValue 1.0 for a property whose written value is 7.5, i.e. it serves the component type's placeholder/default instead of the entity's stored value. Cause 2 -- returns a 200 with NO `propertyValues` member at all where the recording has the entry for the selected property. Status 200 matches in both.
Why: GetPropertyValue is the service's primary read; a client gets a silently wrong number (not an error, so nothing alerts it) or an empty response it reads as "no such property". Dashboards, rules and anything computing on the value are wrong without any signal, which is worse than a failure.
Fix: the GetPropertyValue handler's latest-value lookup in the iottwinmaker crate -- resolve the value from the entity's stored property value (falling back to the definition default only when nothing has been written), and always emit a propertyValues entry for each selectedProperties element, carrying the echoed propertyReference even when no propertyValue exists.

Cause 1 of 2: the latest value served for a long-named composite-component property is the default rather than the written value. Fixture iottwinmaker-entity-composite-component-property-name-length step task#13 ($.propertyValues.<256-char property name>.propertyValue.doubleValue expected 7.5, got 1.0).
Cause 2 of 2: `propertyValues` is absent entirely for a selected property that has no written value. Fixture iottwinmaker-tabular-property-filter-list-value-entry-bound step task#9 (expected {'zone': {'propertyReference': {'componentName': 'site', 'entityId': <entityId>, 'propertyName': 'zone'}}}, got None); this cluster also covers iottwinmaker-tabular-property-filter-operator-pattern step task#9.

Traces: the two fixture#step bindings above.

## Evidence
Replay of simparity-wire-aws-v1: 298 steps, 250 passed, 48 mismatched. Both clusters are 200 -> 200 mismatches on the response body.

Cause 1 -- iottwinmaker-entity-composite-component-property-name-length#task#13 (GetPropertyValue):
  $.propertyValues.rrrr...r (256 'r' characters).propertyValue.doubleValue: value_mismatch (expected 7.5, got 1.0)

Cause 2 -- iottwinmaker-tabular-property-filter-list-value-entry-bound#task#9 (GetPropertyValue), affected_count 2:
  $.propertyValues: missing
    expected {'zone': {'propertyReference': {'componentName': 'site', 'entityId': 'sim2real-probe-tmlv-8c27dca0', 'propertyName': 'zone'}}}
    got      None

The property name, entity id and the number 7.5 are per-recording values; the requirements are that the served latest value is the one written for the property and that a propertyValues entry (with the echoed propertyReference) exists for every selected property.

## Steps to Reproduce
Cause 1: CreateWorkspace; CreateComponentType with a DOUBLE property whose default is 1.0 and wait ACTIVE; CreateEntity with a composite component using a 256-character property name; UpdateEntity (or BatchPutPropertyValues) to set that property to 7.5; then GetPropertyValue(workspaceId, entityId, componentPath/componentName, selectedProperties=[<the 256-character name>]) and read propertyValues.<name>.propertyValue.doubleValue -- AWS returns 7.5, the emulator returns the definition default 1.0.

Cause 2: CreateWorkspace; CreateComponentType with a STRING property 'zone' and wait ACTIVE; CreateEntity with component 'site' of that type and no written value for 'zone'; then GetPropertyValue(workspaceId, entityId, componentName='site', selectedProperties=['zone']) -- AWS returns 200 with propertyValues={'zone': {'propertyReference': {'componentName': 'site', 'entityId': <id>, 'propertyName': 'zone'}}}; the emulator returns 200 with no propertyValues member.

Replay fixtures iottwinmaker-entity-composite-component-property-name-length (task#13) and iottwinmaker-tabular-property-filter-list-value-entry-bound (task#9).
