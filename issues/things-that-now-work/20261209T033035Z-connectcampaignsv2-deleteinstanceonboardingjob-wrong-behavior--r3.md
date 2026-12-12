Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: af163ee89bd4c5a56673eb393dae6cc0f63b1f3b

# DeleteInstanceOnboardingJob removes an instance's configuration record while its campaigns still hold it, the exact state the sibling remover of that same record refuses to create

_Filed: 2026-12-09T03:30:35Z_
_Operation: DeleteInstanceOnboardingJob | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `af163ee89bd4c5a56673eb393dae6cc0f63b1f3b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteInstanceOnboardingJob` and `DeleteConnectInstanceConfig` are the two callers of ONE removal helper (`RegionStore::remove_instance_configuration`), and `state.rs` says so explicitly. `DeleteConnectInstanceConfig` guards that removal on the instance still owning campaigns — it answers `InvalidStateException` ("This instance still has campaigns") unless the request names a `campaignDeletionPolicy` — with the stated rationale that "a campaign depends on the configuration of the instance it belongs to and removing it would leave that campaign pointing at a configuration no reader can resolve". `DeleteInstanceOnboardingJob` goes through the same helper and asks the campaign question not at all: `delete_instance_onboarding` checks only that the job's status is FAILED and then removes the record.

The result is reachable, because the SAME record carries both "the instance's current job" and "the instance's configuration": a successfully onboarded instance that already owns campaigns can be re-onboarded onto a different `encryptionConfig` whose KMS key cannot be used, which rewrites the record's job in place (`start_instance_onboarding` -> `start_job`) so it settles FAILED. From there `DeleteInstanceOnboardingJob` succeeds and removes the record (and the instance's integrations with it) while the campaigns of that instance stay in the store.

After that removal the store is in exactly the state the sibling path exists to prevent: `DescribeCampaign` still returns the campaign naming `connectInstanceId`, `GetConnectInstanceConfig` answers 404 for that instance, `ListCampaigns` filtered by it answers 400 "Instance is not onboarded", `CreateCampaign` refuses it as no campaign target — and `DeleteConnectInstanceConfig`, the one operation that can cascade-delete those campaigns with their instance, now answers 404 `NotConfigured`, so its campaign guard and its `DELETE_ALL` cascade can never run for them again. Either `DeleteInstanceOnboardingJob` must weigh the instance's campaigns the way the other remover of the same record does, or the crate's claim that the two "cannot disagree about what goes with it" does not hold.

## Evidence

Both removals go through one helper, which state.rs states:

services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:3260-3263
```
/// The ONE place an instance's onboarding record is taken out of the store, so the
/// two operations that remove one — `DeleteInstanceOnboardingJob` on a job that has
/// failed and `DeleteConnectInstanceConfig` on the configuration a finished job
/// published — cannot disagree about what goes with it.
```

The guard the OTHER caller applies, and its stated reason:

src/state.rs:4060-4066 (`delete_instance_config` doc)
```
/// An instance that still OWNS a campaign, where the request named NO policy for
/// those campaigns, keeps its configuration:
/// [`InstanceConfigDeletion::HeldByCampaigns`] is the whole answer and nothing is
/// written, since a campaign depends on the configuration of the instance it
/// belongs to and removing it would leave that campaign pointing at a
/// configuration no reader can resolve.
```
src/state.rs:4080-4087
```
        if policy.blocked_by_campaigns()
            && self.instance_campaign_count(region, connect_instance_id) > 0
        {
            return InstanceConfigDeletion::HeldByCampaigns;
        }
```
src/state.rs:2248-2252 (`INSTANCE_HAS_CAMPAIGNS_MESSAGE` doc)
```
/// What `DeleteConnectInstanceConfig` answers when the instance whose configuration it
/// was asked to remove still owns at least one campaign and the request named no
/// `campaignDeletionPolicy`, at HTTP 409 under the modelled `InvalidStateException`:
/// the campaigns of an instance depend on its configuration, so the un-forced delete is
/// blocked rather than leaving them pointing at a configuration that is gone.
```

This operation claims the same removal yet asks nothing about campaigns:

src/state.rs:4000-4003 (`delete_instance_onboarding` doc)
```
/// A delete that goes through removes the record through
/// [`RegionStore::remove_instance_configuration`], so it takes with it everything
/// held on the configuration that record IS — the instance's integrations
/// included — exactly as the other remover of that record does.
```
src/state.rs:4009-4019 (body — status is the only question asked)
```
        let Some(record) = self.instance_onboarding(region, connect_instance_id) else {
            return DeleteOnboardingOutcome::NoSuchJob;
        };
        if record.status_at(now) != ONBOARDING_STATUS_FAILED {
            return DeleteOnboardingOutcome::NotFailed;
        }
        if let Some(store) = self.regions.get_mut(region) {
            store.remove_instance_configuration(connect_instance_id);
        }
        DeleteOnboardingOutcome::Deleted
```
src/ops/delete_instance_onboarding_job.rs:254-256
```
        let outcome = state
            .lock()
            .delete_instance_onboarding(&region, &input.connect_instance_id, now);
```

How a FAILED job is reached on an instance that already owns campaigns — the record's job is rewritten in place, with no campaign question either:

src/state.rs:3958-3962
```
        if let Some(existing) = store.instance_onboarding.get_mut(connect_instance_id) {
            if !existing.is_on_config(&encryption_config) {
                existing.start_job(encryption_config, failure_code, now);
            }
            return Ok(existing.clone());
```

Test coverage: `tests/all/onboarding_job_deletion.rs:52-58` already reaches a FAILED job through `start_with(..)` ("[`start`], on the `encryptionConfig` given — which is what decides the outcome the job settles on, so it is how a case reaches a FAILED job") and `tests/all/onboarding_job_deletion.rs:18-21` asserts only that the integrations go with the record; no case in that suite, nor in `tests/all/connect_instance_config_deletion.rs`, creates a campaign before deleting the onboarding job, so the orphaning is unpinned in either direction.

## Steps to Reproduce

1. Register a Connect instance (`instance-1`) in the Amazon Connect registry, as the onboarding suite's `register_connect_instance` helper does.
2. `PUT /v2/connect-instance/instance-1/onboarding` with `{"encryptionConfig":{"enabled":false}}` and wait out `ONBOARDING_JOB_DURATION`; `GET .../onboarding` reports `SUCCEEDED`.
3. `PUT /v2/campaigns` with `{"name":"c1","connectInstanceId":"instance-1","channelSubtypeConfig":{...}}` -> 200, note the campaign id C.
4. Check the guard the sibling applies: `DELETE /v2/connect-instance/instance-1/config` (no `campaignDeletionPolicy`) -> 409 `InvalidStateException` "This instance still has campaigns", nothing removed.
5. `PUT /v2/connect-instance/instance-1/onboarding` again with `{"encryptionConfig":{"enabled":true,"encryptionType":"KMS","keyArn":"arn:aws:kms:us-east-1:<account>:key/00000000-0000-0000-0000-000000000000"}}` (a key KMS holds no record of) and wait out `ONBOARDING_JOB_DURATION`; `GET .../onboarding` now reports `FAILED` with `KMS_KEY_NOT_FOUND`.
6. `DELETE /v2/connect-instance/instance-1/onboarding` -> 200: the onboarding record (the instance's whole configuration) is removed even though campaign C still names `instance-1`.
7. `GET /v2/campaigns/C` -> 200 with `connectInstanceId: instance-1`, while `GET /v2/connect-instance/instance-1/config` -> 404 and `POST /v2/campaigns-summary` with `filters.instanceIdFilter = instance-1` -> 400 "Instance is not onboarded".
8. `DELETE /v2/connect-instance/instance-1/config?campaignDeletionPolicy=DELETE_ALL` -> 404 "Instance is not onboarded": the cascading delete that would have taken those campaigns with the instance can no longer reach them.
