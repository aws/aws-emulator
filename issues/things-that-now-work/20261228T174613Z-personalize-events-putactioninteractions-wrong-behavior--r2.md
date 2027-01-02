Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 0fdc0f5e1e5f9e894858a73298a583e7a9758228

# PutActionInteractions ingests into an Action interactions dataset marked in use, although the sibling metadata puts refuse a busy dataset with the same modelled ResourceInUseException

_Filed: 2026-12-28T17:46:13Z_
_Operation: PutActionInteractions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0fdc0f5e1e5f9e894858a73298a583e7a9758228`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every put of this crate that writes into a registered dataset refuses the call with the modelled `ResourceInUseException` (409) while that dataset's `in_use` flag is set — except `PutActionInteractions`, which checks only the *tracker's* flag.

`PutActionInteractions` writes into the action-interaction stream that this crate itself says belongs to an Action interactions DATASET: the handler resolves that dataset (through `EventTracker::ingests_action_interactions` -> `dataset_group_dataset`, which hands back the `&Dataset` itself) and refuses the call when the group holds no such dataset. Having resolved it, the handler throws the dataset away (`.is_some()`) and never reads its `in_use` flag, so an Action interactions dataset marked busy keeps accepting batches with HTTP 200 while an Items/Users/Actions dataset marked busy is refused 409 by the one shared metadata pass.

The consequence inside the crate: `Dataset::in_use` is documented as existing "to make the modelled `ResourceInUseException` (409) reachable from state", but there is exactly ONE reader of that field in the whole crate (`ingest_metadata_records`), and that reader runs only for `MetadataKind::{Items,Users,Actions}`. For a dataset whose type is `Action_Interactions` the flag is therefore dead: no path of this service can ever observe it, even though `PutActionInteractions` models the very error it exists to make reachable. The handler already answers that error for the tracker, and the crate already carries the wording helper (`dataset_in_use_message`), so nothing new is being asked for — the existing busy-resource check is simply skipped on the resource the stream belongs to.

## Evidence

The sibling path that DOES apply the check — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/state.rs:917-919 (the one pass behind `PutItems`, `PutUsers` and `PutActions`):

    if dataset.in_use {
        return Err(MetadataPutError::InUse(dataset_in_use_message(dataset_arn)));
    }

The field it reads, and the reason the crate gives for it — state.rs:656-658:

    /// Set by whoever registered the dataset while it is busy (an import job running,
    /// say), to make the modelled `ResourceInUseException` (409) reachable from state.
    pub in_use: bool,

The path that skips it — src/ops/put_action_interactions.rs:222-237:

    if !tracker.ingests_action_interactions(datasets) {
        return Err(invalid_input(
            crate::state::ACTION_INTERACTIONS_NOT_SUPPORTED_MESSAGE,
        ));
    }
    if tracker.in_use {
        return Err(PutActionInteractionsErrorModeled::ResourceInUseException(
            ResourceInUseException {
                message: Some(format!(
                    "The event tracker with the tracking ID {} is in use.",
                    input.tracking_id
                )),
            },
        )
        .into());
    }

The dataset IS resolved on that line and then discarded — state.rs:402-409:

    pub fn ingests_action_interactions(&self, datasets: &BTreeMap<String, Dataset>) -> bool {
        dataset_group_dataset(
            datasets,
            self.dataset_group_arn.as_deref(),
            DatasetType::ActionInteractions,
        )
        .is_some()
    }

where `dataset_group_dataset` returns the dataset itself (state.rs:619-626: "pub fn dataset_group_dataset<'a>(... ) -> Option<&'a Dataset>").

That the stream is a dataset's, in the crate's own words — src/ops/put_action_interactions.rs:18-22: "one that resolves to a tracker with no Action interactions dataset behind it, that dataset being what the stream belongs to ([`crate::state::EventTracker::ingests_action_interactions`])" — and state.rs:51-56: "an action-interaction stream belongs to an Action interactions dataset, whose tracking id the control plane mints with that dataset".

That `dataset.in_use` has exactly one reader: `rg in_use` over the crate lists it only at src/state.rs:366 (the tracker field), 658 (the dataset field) and 917 (the metadata-pass check), plus src/ops/put_action_interactions.rs:227 (`tracker.in_use`).

Test coverage: no suite marks an Action interactions DATASET in use. src/state/action_interactions_capability.rs:430-464 (`a_busy_tracker_answers_the_capability_fault_first_and_the_in_use_error_otherwise`) calls only `emulator.mark_tracker_in_use(without)` (line 438); tests/all/ingestion.rs:763-766 (`an_in_use_dataset_refuses_every_metadata_put`) and src/state/metadata_put_failure_rendering.rs:221 (`every_metadata_put_states_an_in_use_dataset_with_the_same_sentence`) exercise `mark_dataset_in_use` for the three metadata puts only. So nothing pins the 200 this handler currently answers.

## Steps to Reproduce

1. Seed a tracker and the Action interactions dataset of its group: `state.lock().register_event_tracker("tracker-1", Some("arn:aws:personalize:us-east-1:123456789012:dataset-group/demo".to_string()))` and `state.lock().register_dataset("arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTION_INTERACTIONS")`.
2. Mark that DATASET busy the way tests/all/ingestion.rs:146-152 does: `state.lock().datasets.get_mut("arn:aws:personalize:us-east-1:123456789012:dataset/demo/ACTION_INTERACTIONS").unwrap().in_use = true;`.
3. POST /action-interactions with `{"trackingId":"tracker-1","actionInteractions":[{"actionId":"action-1","sessionId":"session-1","timestamp":1764000000,"eventType":"Taken"}]}`. `ingests_action_interactions` answers true (state.rs:402-409) and `tracker.in_use` is false, so put_action_interactions.rs:244 ingests the batch and the call answers HTTP 200 with an empty body; the record is in the stream.
4. Mark the equivalent Items dataset busy instead and POST /items with one item: state.rs:917-919 refuses it with `ResourceInUseException` (409) and "The dataset with the ARN ... is in use.".
5. Compare: the same `Dataset::in_use` flag, documented at state.rs:656-658 as existing "to make the modelled `ResourceInUseException` (409) reachable from state", is honoured for one dataset type and unreachable for the other, although `PutActionInteractions` models that error and already answers it for the tracker.
