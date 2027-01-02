Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 970936186917e9b8172a67ed4625bbb34687d6df

# The onboarded-instance predicate census claims "every operation that resolves an onboarded instance" and "all four", but four more operations resolve that very predicate and answer the same modelled 404 — three integration operations and the configuration removal — and none of them is driven in the file

_Filed: 2026-12-27T01:28:32Z_
_Operation: PutConnectInstanceIntegration | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `970936186917e9b8172a67ed4625bbb34687d6df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/onboarded_instance_predicate_is_one_rule.rs` is this crate's one named home for the rule "an instance is onboarded in a region exactly when that region holds an onboarding record whose job has reached `SUCCEEDED`, and every operation that resolves an onboarded instance ... answers that one question the same way". Its module header makes an unqualified COMPLETENESS claim about the operations it spans and then enumerates exactly four of them (`PutInstanceCommunicationLimits`, `GetInstanceCommunicationLimits`, `GetConnectInstanceConfig` and `CreateCampaign`'s gate); its row-count sentence, its test doc and its final assertion each restate that number ("all four are served, or all four answer the modelled `ResourceNotFoundException` (HTTP 404)", "either served by all four operations or refused by all four", "refused by all four operations"), and `drive()` issues exactly those four requests.

The crate's own statement of the predicate is wider: `StoredInstanceOnboarding::is_onboarded_at` says it is "THE predicate behind 'is this instance onboarded?': every resolver of an onboarded instance asks this one method — the store's shared read resolver and the mutable one a configuring caller goes through alike". Ten handler paths resolve it. Eight of them refuse the not-onboarded half with the very modelled `ResourceNotFoundException` (HTTP 404) the suite asserts, and the suite drives only four. The four omitted ones are:

* `ListConnectInstanceIntegrations` (`!store.is_onboarded(..)` -> 404 `ResourceNotFoundException`),
* `PutConnectInstanceIntegration` (the same guard, the same 404, and it is a WRITER — the very half the header's "the writer ... as much as the readers" framing exists to cover),
* `DeleteConnectInstanceIntegration` (the same guard, the same 404),
* `DeleteConnectInstanceConfig`, which reaches the predicate through `delete_instance_config` -> `onboarded_instance` and answers `InstanceConfigDeletion::NotConfigured` as a 404 `ResourceNotFoundException`.

(The remaining two resolvers are genuinely outside the suite's status class and need no row: `ListCampaigns`' filter answers HTTP 400 `ValidationException`, and `StartInstanceOnboardingJob` asks the predicate only to decide whether campaigns still hold the record, not to refuse the call.)

The omission is an asymmetry rather than a deliberate exclusion, and the header says so itself: it promises the rule holds for "the writer ... as much as the readers" "so no record is configurable by one and invisible to the other", then drives one writer out of the four that exist and leaves the two integration WRITES — which configure the very instance the suite is about — unassigned. There is no wire-visible divergence today: all four omitted handlers do apply the predicate, so this is LOW. The defect is the false completeness claim in the file that exists so that no resolver of this predicate can go unassigned. The fix is to add the four rows to `drive()` (or to state why a row is excluded) and to correct "all four"/the prose enumeration; no handler, response or existing assertion changes.

## Evidence

The completeness claim and its enumeration — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/onboarded_instance_predicate_is_one_rule.rs:12-18:

```
//! The rule under test: an instance is onboarded in a region exactly when that region
//! holds an onboarding record whose job has reached `SUCCEEDED`, and every operation
//! that resolves an onboarded instance — the writer
//! `PutInstanceCommunicationLimits` as much as the readers
//! `GetInstanceCommunicationLimits`, `GetConnectInstanceConfig` and `CreateCampaign`'s
//! gate — answers that one question the same way, so no record is configurable by one
//! and invisible to the other.
```

the row count the header states — onboarded_instance_predicate_is_one_rule.rs:20-24:

```
//! Each row below puts the record in one of the states the API reaches and drives the
//! writer and the readers over it: all four are served, or all four answer the modelled
//! `ResourceNotFoundException` (HTTP 404), according to what the record's own job
//! status reports. The served row is then read back, so the write really went through
//! the record the readers resolve.
```

restated over the test — onboarded_instance_predicate_is_one_rule.rs:284-286:

```
/// The writer of an onboarded instance's configuration and every reader of it resolve
/// the instance by the SAME predicate: each state of the record is either served by all
/// four operations or refused by all four, as the record's own job status decides.
```

and in its closing assertion — onboarded_instance_predicate_is_one_rule.rs:384-388:

```
    assert!(
        refused.len() >= 3,
        "case \"the drive\": expected every record that is not onboarded to be refused by all \
         four operations, got {refused:?}"
    );
```

The four requests `drive()` actually issues — onboarded_instance_predicate_is_one_rule.rs:214-281: `PutInstanceCommunicationLimits` (:217-229), `GetInstanceCommunicationLimits` (:231-243), `GetConnectInstanceConfig` (:245-257), `CreateCampaign` (:259-279). No other request is made.

The crate's own, wider statement of the same rule — src/state.rs:3005-3020:

```
    /// Whether the instance this record belongs to is onboarded to Campaigns at `now` —
    /// the job the record carries has reached [`ONBOARDING_STATUS_SUCCEEDED`], so a job
    /// still `IN_PROGRESS` is not onboarded yet and one that settled `FAILED` never
    /// became so.
    ///
    /// THE predicate behind "is this instance onboarded?": every resolver of an
    /// onboarded instance asks this one method — the store's shared read resolver and
    /// the mutable one a configuring caller goes through alike — so what counts as
    /// onboarded is stated once and a reader and a writer cannot answer about the same
    /// instance differently.
```

The four omitted resolvers, each answering the suite's own 404:

src/ops/put_connect_instance_integration.rs:286-308:

```
        // The other half: an integration belongs to a Connect instance onboarded to
        // Campaigns: the instance-onboarding store is the one record of which instances
        // those are, so an instance whose onboarding job has not finished there has
        // nothing to integrate and the put is refused BEFORE anything is stored.
        if !store.is_onboarded(&region, &input.connect_instance_id, now) {
...
                PutConnectInstanceIntegrationErrorModeled::ResourceNotFoundException(
```

src/ops/delete_connect_instance_integration.rs:286-304:

```
        if !store.is_onboarded(&region, &input.connect_instance_id, now) {
...
                DeleteConnectInstanceIntegrationErrorModeled::ResourceNotFoundException(
```

src/ops/list_connect_instance_integrations.rs:215-225:

```
        if !store.is_onboarded(&region, &input.connect_instance_id, now) {
            return Err(
                ListConnectInstanceIntegrationsErrorModeled::ResourceNotFoundException(
```

and `DeleteConnectInstanceConfig`, which reaches the same predicate through the store — src/state.rs:4659-4664:

```
        if self
            .onboarded_instance(region, connect_instance_id, now)
            .is_none()
        {
            return InstanceConfigDeletion::NotConfigured;
        }
```

answered as the class's 404 — src/ops/delete_connect_instance_config.rs:317-328:

```
                return Err(
                    DeleteConnectInstanceConfigErrorModeled::ResourceNotFoundException(
                        ResourceNotFoundException {
                            // The instance holds no finished onboarding, so the sentence
                            // is the one this service states about an instance that is
                            // not onboarded (`crate::state::INSTANCE_NOT_ONBOARDED_MESSAGE`).
                            message: crate::state::INSTANCE_NOT_ONBOARDED_MESSAGE.to_string(),
```

The full resolver set — `grep -n 'is_onboarded(\|onboarded_instance(\|onboarded_instance_mut(' src/state.rs src/ops/*.rs`: src/ops/create_campaign.rs:396, src/ops/list_campaigns.rs:251, src/ops/list_connect_instance_integrations.rs:215, src/ops/put_connect_instance_integration.rs:290, src/ops/delete_connect_instance_integration.rs:286, src/ops/get_instance_communication_limits.rs:208, src/ops/get_connect_instance_config.rs:211, plus src/state.rs:4428 (`put_instance_communication_limits`), :4502 (`start_instance_onboarding`) and :4660 (`delete_instance_config`).

Test coverage surveyed (why this is LOW, not HIGH): the 404 itself IS asserted for the omitted operations elsewhere — `tests/all/connect_instance_registry_gate.rs` tables `PutConnectInstanceIntegration` (:194-207), `DeleteConnectInstanceIntegration` (:208-221), `ListConnectInstanceIntegrations` (:222-227) and `DeleteConnectInstanceConfig` (:246-...), and `tests/all/instance_refusal_messages.rs` tables all eleven instance-scoped operations. So what is missing is this census's rows and its count, not the behaviour.

## Steps to Reproduce

1. Read `tests/all/onboarded_instance_predicate_is_one_rule.rs:12-18`: the suite states the rule for "every operation that resolves an onboarded instance" and enumerates four — `PutInstanceCommunicationLimits`, `GetInstanceCommunicationLimits`, `GetConnectInstanceConfig` and `CreateCampaign`'s gate.
2. Read `:20-24`, `:284-286` and `:384-388`: the row count is restated three more times as "all four".
3. Read `drive()` at `:214-281`: exactly four requests are issued — PUT and GET `/v2/connect-instance/{id}/communication-limits`, GET `/v2/connect-instance/{id}/config`, and PUT `/v2/campaigns`.
4. Read `src/state.rs:3005-3020`: the crate states the predicate is asked by "every resolver of an onboarded instance ... the store's shared read resolver and the mutable one a configuring caller goes through alike".
5. Run `grep -n 'is_onboarded(\|onboarded_instance(\|onboarded_instance_mut(' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/*.rs`: ten paths resolve the predicate, not four.
6. Read `src/ops/put_connect_instance_integration.rs:286-308`, `src/ops/delete_connect_instance_integration.rs:286-304` and `src/ops/list_connect_instance_integrations.rs:215-225`: each guards on `store.is_onboarded(..)` and answers the suite's own modelled `ResourceNotFoundException` (HTTP 404).
7. Read `src/state.rs:4659-4664` with `src/ops/delete_connect_instance_config.rs:295-329`: `DeleteConnectInstanceConfig` resolves the same `onboarded_instance` predicate and answers the same modelled 404.
8. Run `grep -n 'integrations\|/config' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/onboarded_instance_predicate_is_one_rule.rs`: the only `/config` request is the GET at `:249` and no integration path appears at all, so four of the eight resolvers in this 404 class are driven nowhere in the census.
9. Read `tests/all/connect_instance_registry_gate.rs:194-227` and `tests/all/instance_refusal_messages.rs:143-150`: the refusals themselves are pinned for the omitted operations, confirming the gap is the census's false completeness claim rather than a mis-served refusal.
