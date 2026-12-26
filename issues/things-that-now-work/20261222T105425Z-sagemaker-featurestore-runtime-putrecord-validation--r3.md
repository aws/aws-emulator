Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 0d2cd0d5574950dd2cdddb30b282b0ba374fcbb6

# A FeatureValue stating BOTH ValueAsString and ValueAsStringList is accepted, and the two stores then hold different values for it

_Filed: 2026-12-22T10:54:25Z_
_Operation: PutRecord | Class: validation_

> _Note: this issue was identified against the code base at commit `0d2cd0d5574950dd2cdddb30b282b0ba374fcbb6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The value-member rule of this crate only asks whether the member the group's declaration of a feature holds its value in is PRESENT; it never asks whether the other member is also stated. So a `FeatureValue` that carries BOTH `ValueAsString` and `ValueAsStringList` passes `value_member_refusal` for any feature, scalar or collection, and the write is taken.

The crate states that rule as symmetric and as refusing a value in the wrong member "in BOTH directions", and the sibling rule in the SAME file (`unparseable_value`) reads BOTH members as "every value the request states" — so one rule of record_schema.rs treats a value in the undeclared member as a stated value and the other ignores it.

The divergence is then written into the stores, which disagree:
* the online store keeps both members (`StoredFeatureValue::from` clones both, `to_feature_value` serves both), so `GetRecord`/`BatchGetRecord` serve a scalar feature with a `ValueAsStringList` beside its string;
* the offline Parquet row keeps only `ValueAsString` — `(Some(value), _) => value.clone()` — so for a feature the group declares WITH a `CollectionType` the replicated row holds the single string that was posted in the wrong member and drops the entire declared list, which the module doc promises is "held as the JSON array of its values, so a list column keeps every value it was written with".

The same acceptance reaches `BatchWriteRecord` (through the shared `prepare_record`) and `UpdateRecord` (which calls `value_member_refusal` directly), so the merged/updated record carries the same two-member value.

## Evidence

The check only looks at the declared member — services/.../src/state/record_schema.rs:174-179:
```
    fn stated_by(self, posted: &crate::ops::types::FeatureValue) -> bool {
        match self {
            Self::AsString => posted.value_as_string.is_some(),
            Self::AsStringList => posted.value_as_string_list.is_some(),
        }
    }
```
and record_schema.rs:383-386:
```
    held.iter().find_map(|posted| {
        let member = declared_value_member(definition, declared, &posted.feature_name)?;
        (!member.stated_by(posted)).then(|| value_member_required(member, &posted.feature_name))
    })
```
yet the doc above it, record_schema.rs:362-368, states: "Read by every write of this data plane, whole-record or partial: the member a value belongs in is a property of the FEATURE, so a value in the wrong one is refused the same way whichever call states it — and it is refused in BOTH directions, a collection feature's value stated as one string exactly as a one-value feature's value stated as a list."

The sibling rule in the same file DOES read both members as stated values — record_schema.rs:306-310:
```
        let unparseable = posted
            .value_as_string
            .iter()
            .chain(posted.value_as_string_list.iter().flatten())
            .any(|value| !holds_value(&feature_type, value));
```

Both members are stored — src/state.rs:811-818:
```
impl From<&crate::ops::types::FeatureValue> for StoredFeatureValue {
    fn from(value: &crate::ops::types::FeatureValue) -> Self {
        Self {
            feature_name: value.feature_name.clone(),
            value_as_string: value.value_as_string.clone(),
            value_as_string_list: value.value_as_string_list.clone(),
```
but the offline row keeps only the string — src/state/offline_store.rs:113-119:
```
                let value = match (&feature.value_as_string, &feature.value_as_string_list) {
                    (Some(value), _) => value.clone(),
                    (None, Some(values)) => {
                        ::serde_json::to_string(values).unwrap_or_default()
                    }
```
against that module's own promise, offline_store.rs:96-98: "A `ValueAsStringList` — what a collection-typed feature carries — is held as the JSON array of its values, so a list column keeps every value it was written with and one element is distinguishable from a list of one."

Test coverage: tests/all/collection_feature_value_member.rs:257-321 enumerates "Every way a `FeatureValue` can state its value outside the member its feature holds it in, in both directions of the rule" (one string for a List/Set/Vector feature, a list for an Integral/String/Fractional feature, the empty string, the empty list, neither member) — no row states BOTH members, so this input is unpinned by any test. The model permits it: `FeatureValue$ValueAsString` and `FeatureValue$ValueAsStringList` are two independent optional members, not a union (smithy_query shape=FeatureValue).

## Steps to Reproduce

1. CreateFeatureGroup (sagemaker control plane) with RecordIdentifierFeatureName="id", EventTimeFeatureName="event_time", FeatureDefinitions including a feature `tags` of FeatureType String with CollectionType List, OnlineStoreConfig.EnableOnlineStore=true and an OfflineStoreConfig.
2. Call PutRecord with Record = [ {"FeatureName":"id","ValueAsString":"W1"}, {"FeatureName":"event_time","ValueAsString":"2026-06-01T00:00:00Z"}, {"FeatureName":"tags","ValueAsString":"solo","ValueAsStringList":["a","b"]} ].
3. Observe HTTP 200: the value-member rule accepts the record although `tags` also carries a value in the member its declaration says it does not hold its value in (compare the same request with `ValueAsString` alone, which is refused 400 "Validation Error: ValueAsStringList required for feature [tags].").
4. Call GetRecord for id=W1: the served `tags` FeatureValue carries both ValueAsString "solo" and ValueAsStringList ["a","b"].
5. Read the replicated object in the group's OfflineStore S3 location: the `tags` column holds "solo" and the list ["a","b"] is gone, so the offline row and the online record state different values for the same feature of the same record.
