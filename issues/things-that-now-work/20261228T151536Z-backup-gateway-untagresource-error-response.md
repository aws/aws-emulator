Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 9ebba965ba665658b481bce6294d79988c69d3fc

# The element-position census claims to span EVERY member whose element position a refusal names, and its derived guard reads only one of the crate's two element-path helpers — so `TagKeys` is invisible to both

_Filed: 2026-12-28T15:15:36Z_
_Operation: UntagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `9ebba965ba665658b481bce6294d79988c69d3fc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/element_position_counts_from_one.rs` is this crate's census of how a refusal numbers a LIST ELEMENT. It states twice that it spans the whole class: "over EVERY member of this service a refusal names an element position of", enumerating three members (`BandwidthRateLimitIntervals`, `Tags`, `VmwareToAwsTagMappings`), and then says "that these three members are every member this service numbers an element of is not left to hand maintenance" because `the_tables_span_every_position_naming_refusal_the_source_carries` derives the class from the crate's own source — "every validation path built for an element of a list member and every refusal sentence that states a position".

This crate numbers an element of a FOURTH list member: `UntagResourceInput$TagKeys`. `crate::state::validate_tag_keys` counts `let position = index + 1;` and builds the element's validation path with `crate::service::element_path(TAG_KEYS_MEMBER, position)`, so the reserved-key refusal `UntagResource` answers names `tagKeys.<n>.member` — the very numbering the census exists to pin. `TagKeys`, `UntagResource` and `element_path` appear nowhere in the census file.

The derivation cannot catch the omission either, by construction: `PATH_HELPER` is the single literal `"element_member_path("`, and `path_members` scans for that literal only. This crate has TWO element-naming path helpers in `src/service.rs` — `element_member_path` (a member inside a structure element) and `element_path` (the element itself, documented "for a list whose elements are values rather than structures (a list of tag keys)") — and the `element_path` call site is not a substring match for `element_member_path(`, so `position_naming_sites()` never records it, the derived set equals `sites_under_test()`, and the completeness assertion passes vacuously.

The numbering itself is correct today and the `tagKeys.<n>.member` path is pinned elsewhere (`tests/all/reserved_tag_keys_are_not_removable.rs:131`). What is wrong is that the file that exists to be the numbering's census overstates its span, and the guard added to keep that statement true reads one of the two helpers — so a change to `element_path`, or a fifth value-element member, is reported as already spanned.

This is a different census and a different guard mechanism from the open issue `20261228T010905Z-backup-gateway-untagresource-wrong-behavior`, which is about the body-rule-ordering census (`request_body_rules_precede_the_arn_gate.rs`), `state.rs`'s body-rule enumeration, and the validation-cause census (`validation_census_names_every_cause.rs`, whose guard keys on the literal `"ValidationException {"`). Neither that issue's claims nor its guard analysis touches `element_position_counts_from_one.rs` or `PATH_HELPER`.

## Evidence

The span claim — `tests/all/element_position_counts_from_one.rs:19-32`:
```
//! The tables below span that class rather than one request, over EVERY member of this
//! service a refusal names an element position of:
//!
//! * `BandwidthRateLimitIntervals`, numbered in prose ...
//! * `Tags` and `VmwareToAwsTagMappings`, numbered in a validation path — each of the two
//!   prose tag-pair rules broken by the element at the front, in the middle and at the back
//!   of lists of one, two, three and twenty, through the operation that carries each member
//!   (`TagResource` and `PutHypervisorPropertyMappings`).
```
and the no-hand-maintenance claim — `:34-41`:
```
//! ... and that these three members are every member this service numbers an element of
//! is not left to hand maintenance —
//! [`the_tables_span_every_position_naming_refusal_the_source_carries`] derives that class
//! from the crate's own source, every validation path built for an element of a list member
//! and every refusal sentence that states a position, and holds the tables against the
//! derivation, as this crate's other censuses are held against theirs.
```

The other side — the fourth member, `src/state.rs:3574-3582`:
```
pub fn validate_tag_keys(keys: &[String]) -> Result<(), String> {
    for (index, key) in keys.iter().enumerate() {
        // As in `validate_tags`: the position names the element that was refused — here
        // the element ITSELF carries the key, rather than a member inside it.
        let position = index + 1;
        validate_tag_key(key, &crate::service::element_path(TAG_KEYS_MEMBER, position))?;
    }
```
reached by the handler at `src/ops/untag_resource.rs:205-210`:
```
        crate::state::validate_tag_keys(&input.tag_keys).map_err(|message| {
            crate::state::uncoded_validation_refusal(
                message,
                UntagResourceErrorModeled::ValidationException,
            )
        })?;
```
and the helper it numbers through, `src/service.rs:169-180`:
```
/// The validation path of the element at `position` of the list member `list_member` —
/// the path a violation of the ELEMENT ITSELF is reported at, for a list whose elements
/// are values rather than structures (a list of tag keys), where
/// [`element_member_path`] names a member inside the element.
///
/// `position` counts from 1, as a validation path counts a list's elements.
pub(crate) fn element_path(list_member: &str, position: usize) -> String {
```

Why the guard cannot see it — `tests/all/element_position_counts_from_one.rs:569-571`:
```
/// The helper this crate builds every element-naming validation path with: its first
/// argument is the list member the path is built FOR.
const PATH_HELPER: &str = "element_member_path(";
```
and `:652-654` / `:681-700`:
```
fn path_members(text: &str, constants: &BTreeMap<String, String>) -> BTreeSet<String> {
    let mut members = BTreeSet::new();
    for (at, _) in text.match_indices(PATH_HELPER) {
...
fn position_naming_sites() -> BTreeSet<String> {
...
        for member in path_members(&text, &constants) {
            sites.insert(format!("the validation path of {member}"));
        }
```
`"element_member_path("` is not a substring of `crate::service::element_path(`, so `src/state.rs:3579` contributes no site, `sites_under_test()` (`:710-719`) and the derived set agree, and the assertion at `:746-751` ("every site of this crate's source that names an element position must be driven by a table above") passes without `tagKeys`.

Test coverage: the omitted member's numbering IS asserted in another suite — `tests/all/reserved_tag_keys_are_not_removable.rs:131`:
```
    let at = format!("at 'tagKeys.{position}.member'");
```
so the behaviour is covered and only the completeness claim and its guard are not. The three members the census does drive are covered by its own tables (`:513` `the_prose_refusal_and_every_validation_path_number_one_element_alike`, which crosses exactly those three).

## Steps to Reproduce

1. Read `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/element_position_counts_from_one.rs:19-32` and `:34-41`: the file claims its tables span EVERY member of this service a refusal names an element position of, enumerates three, and says the claim is held against a derivation from the crate's own source.
2. Read `src/state.rs:3574-3582`: `validate_tag_keys` numbers `let position = index + 1;` and builds `crate::service::element_path(TAG_KEYS_MEMBER, position)` — a fourth list member (`UntagResourceInput$TagKeys`) whose refusal names a one-based element position.
3. Read `src/ops/untag_resource.rs:205-210`: `UntagResource` answers that refusal over the wire, so the path `tagKeys.<n>.member` is really served (pinned at `tests/all/reserved_tag_keys_are_not_removable.rs:131`).
4. Run `grep -n 'TagKeys\|tagKeys\|UntagResource\|element_path(' tests/all/element_position_counts_from_one.rs` → no match: the member is in no table of the census that claims to span every such member.
5. Read `tests/all/element_position_counts_from_one.rs:571` (`const PATH_HELPER: &str = "element_member_path(";`) and `:652-654`, `:681-700`: the derivation scans for that one literal, so the crate's second element-path helper (`src/service.rs:175`, `element_path`) contributes no site and `the_tables_span_every_position_naming_refusal_the_source_carries` (`:727-751`) passes with the fourth member absent.
