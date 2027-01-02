Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 98dac8e0058c67623f3b50f2b80c0075615ad68a

# A dataset's type is derived from the last ARN segment without the `dataset` resource-type check the crate's other ARN reader applies, so one registered ARN is a typed dataset to the metadata puts and no dataset at all to the event streams

_Filed: 2026-12-27T14:37:05Z_
_Operation: PutActions | Class: validation_

> _Note: this issue was identified against the code base at commit `98dac8e0058c67623f3b50f2b80c0075615ad68a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate reads a Personalize dataset ARN's structure in two places, and only one of them checks that the ARN actually names a `dataset` resource.

`DatasetType::from_arn` -> `dataset_type_segment` takes the last `/`-delimited segment of the ARN and nothing else. `register_dataset` stores that as the dataset's `dataset_type`, and `ingest_metadata_records` (the one pass behind `PutActions`, `PutItems` and `PutUsers`) serves the put whenever `dataset.dataset_type == Some(records_type)`. So an ARN such as `arn:aws:personalize:us-east-1:123456789012:event-tracker/demo/ACTIONS` — which satisfies the modelled `datasetArn` pattern `^arn:([a-z\d-]+):personalize:.*:.*:.+$` — is treated as an ACTIONS dataset and a `PutActions` batch is stored into it with HTTP 200.

The crate's OTHER reader of the same ARN shape, `in_dataset_group`, does apply the check: it resolves the dataset's resource id through `service_common::arn::resource_id_of_type(dataset_arn, DATASET_RESOURCE_TYPE)`, and that constant exists in this very module precisely to state that "The ARN resource type of a dataset, whose resource field is `dataset/<dataset group name>/<DATASET_TYPE>`". An ARN whose resource type is not `dataset` answers `None` there, so `dataset_group_dataset` — the resolution the two event streams use to find the dataset a stream's records belong to, and the one `EventTracker::ingests_action_interactions` gates `PutActionInteractions` on — never sees that dataset at all.

The result is one registry entry that two halves of the same crate disagree about: the metadata puts accept it as a dataset of a published type and store addressable records into it, while every event-stream path treats it as not a dataset of its group. The metadata path simply skips the helper the crate already has and already uses for exactly this question.

Honest scope note: the only writer of the registry is the registration seam (no modelled operation of this service creates a dataset), and the control plane's `CreateDataset` mints a well-formed `dataset/<group>/<TYPE>` ARN, so a client cannot reach the divergence through this service's own API today. The defect is that the type derivation does not apply the crate's own resource-type rule, so the seam — which this crate documents as the supported way to create a target — can register an entry the crate then describes two different ways.

## Evidence

The path that skips the check — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:525-533:

  "/// The segment of a dataset ARN that names its TYPE: a Personalize dataset ARN's
   /// resource is `dataset/<dataset group name>/<DATASET_TYPE>`, so the type is the last
   /// `/`-delimited segment ...
   /// The one place this emulator decides a dataset's type from its ARN.
   pub fn dataset_type_segment(dataset_arn: &str) -> &str {
       dataset_arn.split('/').next_back().unwrap_or(dataset_arn)
   }"

and what consumes it, state.rs:1045-1057:

  "pub fn register_dataset(&mut self, dataset_arn: &str) -> Option<&mut Dataset> { ... .or_insert_with(|| Dataset { arn: dataset_arn.to_string(), dataset_type: DatasetType::from_arn(dataset_arn), ..Dataset::default() })"

which `PutActions` reaches through its only call, services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/ops/put_actions.rs:190-196 (`crate::state::put_metadata_records(&*self.engine, &input.dataset_arn, crate::state::MetadataKind::Actions, &input.actions, ...)`), and which decides the put in state.rs:911-915:

  "if dataset.dataset_type != Some(records_type) {
       return Err(MetadataPutError::InvalidInput(
           kind.dataset_type_mismatch_message(dataset_arn),
       ));
   }"

The sibling path that DOES apply the check — state.rs:539-542 and 555-580:

  "/// The ARN resource type of a dataset, whose resource field is
   /// `dataset/<dataset group name>/<DATASET_TYPE>` — a dataset's identity inside its group
   /// is its type, which is what ties a dataset ARN to its group's.
   const DATASET_RESOURCE_TYPE: &str = \"dataset\";"

  "pub fn in_dataset_group(dataset_arn: &str, group_arn: &str) -> bool { ...
       ::service_common::arn::resource_id_of_type(dataset_arn, DATASET_RESOURCE_TYPE)
           .and_then(|resource| resource.strip_prefix(name))
           .is_some_and(|rest| rest.starts_with('/'))
   }"

and the resolution built on it, state.rs:619-628:

  "pub fn dataset_group_dataset<'a>(...) -> Option<&'a Dataset> { let group_arn = dataset_group_arn?; datasets.values().find(|dataset| { dataset.dataset_type == Some(dataset_type) && in_dataset_group(&dataset.arn, group_arn) }) }"

The same module states the two readings are meant to be one question — state.rs:606-618: "The one resolution of 'the group's dataset of this type', because every caller asking it is asking about a dataset addressed through a tracking id rather than by its own ARN" — and state.rs:775-783 says the same of a dataset's columns: "The ONE reading of 'this dataset's columns', because the question is the same one about the same field however the caller reached the dataset".

Test coverage: the resource-type discipline is exercised only on the group side — src/state/action_interactions_capability.rs:24-29 enumerates "a dataset of that type in a different group, segments naming no published type" and src/state/metadata_put_target_refusal_order.rs:234 covers "a `datasetArn` naming a dataset of a type the put does not serve"; no row registers an ARN whose RESOURCE TYPE is not `dataset`, so neither suite pins which answer such an ARN gets.

## Steps to Reproduce

1. Register a target through the documented registry seam with an ARN whose resource type is not `dataset` but whose last segment names a published type: `state.lock().register_dataset("arn:aws:personalize:us-east-1:123456789012:event-tracker/demo/ACTIONS")` (the string satisfies the modelled `datasetArn` pattern `^arn:([a-z\d-]+):personalize:.*:.*:.+$`).
2. POST /actions with `{"datasetArn": "arn:aws:personalize:us-east-1:123456789012:event-tracker/demo/ACTIONS", "actions": [{"actionId": "action-1"}]}` — `register_dataset` recorded `dataset_type: Some(DatasetType::Actions)` from the trailing segment (state.rs:1054, 531-533), so the type gate at state.rs:911-915 passes and the record is stored with HTTP 200.
3. Now ask the other half of the crate about the same ARN shape: register `arn:aws:personalize:us-east-1:123456789012:event-tracker/demo/ACTION_INTERACTIONS` plus a tracker whose `dataset_group_arn` is `arn:aws:personalize:us-east-1:123456789012:dataset-group/demo`, then POST /action-interactions with that tracking id.
4. `EventTracker::ingests_action_interactions` -> `dataset_group_dataset` -> `in_dataset_group` calls `resource_id_of_type(dataset_arn, DATASET_RESOURCE_TYPE)` (state.rs:577), which answers `None` for a non-`dataset` resource type, so the call is refused 400 `InvalidInputException` with "ActionInteractions is not supported." — the same registry entry is a typed dataset to the metadata put in step 2 and no dataset at all here.
