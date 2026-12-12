Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 296c42606f39e0d09f41dc915b3942325b69b181

# BatchGetRecord's duplicate-feature-group guard compares the raw stated name, so one group named once bare and once by its ARN slips through and is read twice

_Filed: 2026-12-09T04:10:22Z_
_Operation: BatchGetRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `296c42606f39e0d09f41dc915b3942325b69b181`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchGetRecord` refuses an `Identifiers` list that names one feature group in more than one element. The guard builds its `HashSet` from `wanted.feature_group_name.as_str()` — the raw string the request stated — instead of the crate's own single reading of that spelling, `crate::state::group_key`.

The crate states, in `group_key`'s own doc, that the two spellings the modelled `FeatureGroupNameOrArn` admits denote ONE feature group and "must reach the same store", and every other path of this crate honours that: the online store is keyed by `group_key` (so `group_mut`/`group_or_create` collapse the two spellings), and `ListRecords` deliberately scopes its page token by `definition.name` "so the two spellings the modelled `FeatureGroupNameOrArn` admits resume one listing". A dedicated test pins the rule for `PutRecord`/`GetRecord`/`ListRecords` (`a_feature_group_arn_and_its_name_reach_one_online_store`).

So a request of the form `[{FeatureGroupName: "customers", RecordIdentifiersValueAsString: ["C1"]}, {FeatureGroupName: "arn:aws:sagemaker:us-east-1:123456789012:feature-group/customers", RecordIdentifiersValueAsString: ["C1"]}]` is exactly the request shape the guard exists to refuse — one feature group fanned out across two entries — yet it is accepted: both entries resolve to the same definition, both reach the same `FeatureGroupStore` via `group_mut` (which normalises through `group_key`), and the SAME record is pushed into `Records` twice, once under each spelling of the group's name. Each entry's `FeatureNames` projection is also applied separately to the one group, which the refusal's own doc says cannot happen ("An entry carries every record identifier wanted from the group it names").

The reason the handler gives for reading the raw string — "so it is read before any name is resolved" — does not require it: `crate::state::group_key` is a pure function over the string (it delegates to `::service_common::feature_store_groups::group_name`) and takes no directory lock and performs no resolution, which is precisely why the store can key on it. Inserting `crate::state::group_key(&wanted.feature_group_name)` into the set keeps the check where it is and still refuses the ARN/name pair.

## Evidence

The guard, on the RAW stated string — services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/src/ops/batch_get_record.rs:172-185:
```
        // Every record identifier wanted from one feature group belongs to that group's
        // OWN entry, so an `Identifiers` list naming one feature group more than once is a
        // defect of the request itself: the whole call is refused before any record is
        // read. The check is on the `FeatureGroupName` the request STATES — the name the
        // refusal is worded about — and so it is read before any name is resolved, which is
        // why an entry naming a group that does not exist is refused here too.
        let mut named_groups: std::collections::HashSet<&str> = std::collections::HashSet::new();
        if input
            .identifiers
            .iter()
            .any(|wanted| !named_groups.insert(wanted.feature_group_name.as_str()))
        {
            return Err(validation(crate::state::DUPLICATE_FEATURE_GROUP_IDENTIFIERS));
        }
```

The rule the crate states about the two spellings, and the helper that implements it — services/.../src/state.rs:745-755:
```
/// The store key for a `FeatureGroupNameOrArn`.
///
/// The member's pattern is `^(arn:aws…:feature-group/)?(<name>)$`: the ARN prefix is
/// OPTIONAL, so the ARN and the bare name denote the same feature group and must reach
/// the same store. The key is the name, which is also the key the SHARED feature-group
/// directory holds a definition under, so the ONE reading of that spelling is
/// [`::service_common::feature_store_groups::group_name`] and this delegates to it: a
/// name the data plane resolves and the store it reaches can never be two names.
pub fn group_key(name_or_arn: &str) -> &str {
    ::service_common::feature_store_groups::group_name(name_or_arn)
}
```

The sibling read that DOES normalise the two spellings before using the name as a scope — services/.../src/ops/list_records.rs:204-217:
```
        // ... It is read back under the SCOPE of the feature
        // group this request resolved to, the listing a cursor is a position in, so a
        // token issued for another group names no page here and is refused exactly as a
        // token this service never issued is. The scope is the group's own name, so the
        // two spellings the modelled `FeatureGroupNameOrArn` admits resume one listing.
        let cursor = match input.next_token.as_deref() {
            None => None,
            Some(token) => Some(
                PageCursor::decode(token, &definition.name)
```

What the refusal the guard answers claims about the list it refuses — services/.../src/state.rs:1333-1345:
```
/// How the BATCH read refuses a request whose `Identifiers` name ONE feature group in more
/// than one element.
///
/// Entirely fixed text: the refusal states the defect of the list and the remedy, and names
/// nothing the request supplied. An entry carries every record identifier wanted from the
/// group it names ("the list of names of Features to be retrieved, and the corresponding
/// RecordIdentifier values as strings", `BatchGetRecord$Identifiers`), so a group fanned out
/// across several entries is a request-building defect rather than a second read: the same
/// identifiers under ONE entry are served. It is the `FeatureGroupName` the request STATES
/// that the refusal speaks of, so the list is held to it before any name is resolved.
pub const DUPLICATE_FEATURE_GROUP_IDENTIFIERS: &str =
    "Validation Error: identifier list contains at least two identifiers having same \
     feature group name. Remove duplicates and try again.";
```

The read path both entries then land in, which DOES collapse the spellings — services/.../src/ops/batch_get_record.rs:271-273 calling `store.group_mut(&wanted.feature_group_name)`, and services/.../src/state.rs:97-98:
```
    pub fn group_mut(&mut self, name_or_arn: &str) -> Option<&mut FeatureGroupStore> {
        let group = self.groups.get_mut(group_key(name_or_arn))?;
```

Test coverage: the duplicate guard's own test `batch_get_record_refuses_an_identifier_list_naming_one_feature_group_twice` (tests/all/batch_get_record_identifier_validation.rs:443-514) enumerates seven duplicate shapes — count, position, differing identifiers, differing projections, a schemaless group, a non-existent group — and EVERY one spells the duplicated group the same way in both entries, so the ARN/name pair is pinned by no test. The one-group-two-spellings rule is pinned for the other operations by `a_feature_group_arn_and_its_name_reach_one_online_store` (tests/all/online_store_record_lifecycle.rs:1362-1399) and `a_feature_group_arn_and_its_name_reach_one_record` (tests/all/update_record_partial_update.rs:992).

## Steps to Reproduce

1. Register one feature group `customers` (RecordIdentifierFeatureName `customer_id`, EventTimeFeatureName `event_time`) in the shared feature-group directory, as the tests' `Emulator` setup does.
2. PutRecord into `customers` a record with `customer_id=C1`, `event_time=2024-01-01T00:00:00Z`, `city=Seattle`.
3. POST /BatchGetRecord with `Identifiers = [{"FeatureGroupName": "customers", "RecordIdentifiersValueAsString": ["C1"]}, {"FeatureGroupName": "arn:aws:sagemaker:us-east-1:123456789012:feature-group/customers", "RecordIdentifiersValueAsString": ["C1"]}]`.
4. Observe HTTP 200 with TWO entries in `Records` for the one record `C1` — one naming the group `customers`, one naming its ARN — instead of the 400 `Validation Error: identifier list contains at least two identifiers having same feature group name. Remove duplicates and try again.` that the same request with both entries spelled `customers` answers (src/ops/batch_get_record.rs:178-185).
5. Compare with src/state.rs:745-755 (`group_key`: "the ARN and the bare name denote the same feature group and must reach the same store") and with src/ops/list_records.rs:208-210, which scopes its page token by `definition.name` precisely "so the two spellings the modelled `FeatureGroupNameOrArn` admits resume one listing".
