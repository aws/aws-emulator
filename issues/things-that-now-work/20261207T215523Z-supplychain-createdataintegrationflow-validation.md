Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 927d621a43a18a53fd5b58e96c8e9cf490180e46

# Flow writes check only one direction of the type-to-configuration dependency, so an S3 source carrying a datasetSource is stored and read back

_Filed: 2026-12-07T21:55:23Z_
_Operation: CreateDataIntegrationFlow | Class: validation_

> _Note: this issue was identified against the code base at commit `927d621a43a18a53fd5b58e96c8e9cf490180e46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`flow_configuration_problem` — the one rule both flow writes (`CreateDataIntegrationFlow`, `UpdateDataIntegrationFlow`) apply to a declared source/target/transformation type — only refuses a declared type whose configuring member is ABSENT. It never looks at the opposite direction: a configuration member the request carried for a type that member configures nothing for. So `sources: [{sourceType: "S3", sourceName: "o", s3Source: {...}, datasetSource: {datasetIdentifier: "<arn>"}}]` is accepted, persisted whole, and reported back by `GetDataIntegrationFlow` / `ListDataIntegrationFlows` with BOTH ends present on one source (`flow_to_wire` projects `s3_source` and `dataset_source` unconditionally, and the reported shape declares both as optional members), i.e. the stored flow carries a dataset end on an S3 source and the read advertises it. The same holds for `targetType: "S3"` carrying a `datasetTarget` and for `transformationType: "NONE"` carrying a `sqlTransformation`.

This crate already implements the missing half: `unsupported_configuration_message` exists and is documented as "the other direction of the dependency", and the sibling data-plane path `event_dataset_target_problem` (reached by `SendDataIntegrationEvent`) calls it for exactly the equivalent mismatch (`eventType` other than `scn.data.dataset` carrying a `datasetTarget` -> 400). The doc on that sibling even asserts that the flow writes refuse their dependency with BOTH sentence forms, which `flow_configuration_problem` does not do. `UpdateDataIntegrationFlow` shares the same helper, so the same mismatch is accepted there; both symptoms are one defect in the shared rule.

## Evidence

The crate states the rule in both directions, and names the flow writes as users of both forms — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:856-861 (doc of `event_dataset_target_problem`):
```
/// chooses, so a target such a send carries configures nothing. The model cannot express
/// the dependency — the member is plainly optional — so the pair is checked here and
/// refused with the modelled 400, in the same sentence forms the flow writes refuse their
/// own type-to-configuration dependency with ([`missing_configuration_message`] and
/// [`unsupported_configuration_message`]).
```
services/.../src/state.rs:1042-1047:
```
/// How a write refuses a configuration member the request carried for a declared type that
/// member configures nothing for — the other direction of the dependency
/// [`missing_configuration_message`] reports, so both are reported in one sentence form.
pub fn unsupported_configuration_message(member: &str, discriminator: &str, value: &str) -> String {
    format!("{member} is not supported when {discriminator} is {value}")
```
The sibling path that DOES ask both directions — services/.../src/state.rs:866-881:
```
    match (
        event_type == DATA_INTEGRATION_EVENT_TYPE_DATASET,
        carries_dataset_target,
    ) {
        (true, false) => Some(missing_configuration_message(...)),
        (false, true) => Some(unsupported_configuration_message(
            "datasetTarget",
            "eventType",
            event_type,
        )),
```
The flow rule, which asks only one — services/.../src/state.rs:1061-1082 (every arm returns `missing_configuration_message`, and the non-declared member is never inspected):
```
    for source in sources {
        let missing = match source.source_type.as_str() {
            FLOW_ENDPOINT_TYPE_S3 => source.s3_source.is_none().then_some("s3Source"),
            FLOW_ENDPOINT_TYPE_DATASET => {
                source.dataset_source.is_none().then_some("datasetSource")
            }
            _ => None,
        };
```
A grep of the crate shows `unsupported_configuration_message` is called from exactly one site (state.rs:875, the event send) and from no flow path.

The consequence is visible on the wire — services/.../src/ops/types/flow_wire.rs:354-383: `DataIntegrationFlowSourceWire` carries `s3_source` and `dataset_source` as two independent optional members (`(M_S3_SOURCE, s3_source, "s3Source", 2, opt, ...)`, `(M_DATASET_SOURCE, dataset_source, "datasetSource", 3, opt, ...)`), and state.rs:1892-1909 (`flow_to_wire`) projects both whatever `source_type` says.

The handlers that call the one-sided rule: services/.../src/ops/create_data_integration_flow.rs:215-226 and services/.../src/ops/update_data_integration_flow.rs:235-246.

Test coverage: only the missing direction is pinned for flows — tests/all/data_integration_flows.rs:886 `a_declared_type_without_its_configuration_is_refused` and :2433 `an_update_declaring_a_type_without_its_configuration_is_refused`, both built on tests/all/data_integration_flows.rs:77-83 `expected_missing_configuration_sentence`. The other direction is pinned only for the event send — tests/all/data_integration_event_send.rs:1126-1127 `fn target_unsupported_sentence` and :1185 `(false, Some(_)) => Expected::PairRefused(target_unsupported_sentence(event_type))`. No test asserts that a flow write ACCEPTS a mismatched pair, so nothing pins the current behaviour.

## Steps to Reproduce

1. POST /api/instance to create an instance and note its instanceId.
2. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/mixed-ends with body {"sources":[{"sourceType":"S3","sourceName":"orders","s3Source":{"bucketName":"b","prefix":"p"},"datasetSource":{"datasetIdentifier":"arn:aws:scn:us-east-1:<account>:instance/{instanceId}/namespaces/default/datasets/orders"}}],"transformation":{"transformationType":"NONE"},"target":{"targetType":"S3","s3Target":{"bucketName":"b","prefix":"out"}}}
3. Observe 200: the flow is stored although `datasetSource` configures nothing for `sourceType: S3`.
4. GET /api/data-integration/instance/{instanceId}/data-integration-flows/mixed-ends and observe the source reported with both `s3Source` and `datasetSource`.
5. Compare with the sibling pair check: POST /api-data/data-integration/instance/{instanceId}/data-integration-events with an `eventType` other than `scn.data.dataset` plus a `datasetTarget`, which is refused 400 "datasetTarget is not supported when eventType is …".
