Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: d38d58ebc7331955246246b6943c15bf67450338

# Application$Components is serialized as an empty list when the application has no components, while every other list/map this crate projects (including the member beside it in the same function) is reported absent when empty

_Filed: 2026-12-10T10:33:30Z_
_Operation: GetApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d38d58ebc7331955246246b6943c15bf67450338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StoredApplication::view` is the ONE place an `Application` is assembled (`RegionState::application_view`, reached by `GetApplication` and `RegisterApplication`). Inside that single function, `associated_application_arns` is normalised "empty -> absent" while `components` is not: it is built with an unconditional `Some(...)`, so an application the service has discovered nothing for projects `Components` as the empty JSON array `[]` rather than omitting the member.

That state is not an edge case: `StoredApplication::components()` returns `&[]` for every application whose discovery has not completed (`src/state.rs:1371-1377` — "an application whose discovery has not completed has NONE"). So EVERY `RegisterApplication` response (the registration is still `REGISTERING` when it answers), every `GetApplication` during the discovery window, and every `GetApplication` of an application whose registration FAILED answers `"Components": []`, while the very same body omits `AssociatedApplicationArns` when that relation is empty.

The crate states the rule it is breaking in its own words at `src/state/configuration_checks.rs:754-755`: "A member this record does not hold is reported ABSENT rather than as an empty value, so a caller can tell 'nothing was recorded' from 'recorded as empty'." Every other projection in the crate applies it — `Component$Databases`, `Database$Credentials`, `Database$ConnectedComponentArns`, `Operation$Properties`, `RuleResult$Metadata`, `SubCheckResult$References`, and the tag sets through `RegionState::tags_for` — leaving `Application$Components` the single projected collection that distinguishes itself, and distinguishing it in a way a client cannot tell apart from "the service reported an empty inventory".

The fix is one branch at `src/state.rs:1222`, the same shape as the branch three lines below it. (Note the top-level `Components` of `ListComponentsOutput` is a listing page and is not what this is about: an empty page there is a normal answer, not a projected member of a record.)

## Evidence

The two list members of ONE projection, `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1214-1230` — `components` unconditional, `associated_application_arns` normalised:
```rust
    pub fn view(&self, associated_application_arns: Vec<String>) -> Application {
        Application {
            ...
            components: Some(self.components().iter().map(|c| c.id.clone()).collect()),
            last_updated: Some(::aws_smithy_types::DateTime::from(self.last_updated)),
            status_message: self.status_message.clone(),
            associated_application_arns: if associated_application_arns.is_empty() {
                None
            } else {
                Some(associated_application_arns)
            },
        }
    }
```
(`components: Some(...)` is `src/state.rs:1222`; the normalisation beside it is `src/state.rs:1225-1229`.)

The rule the crate STATES, `services/service-com-amazonaws-ssmsap-ssmsap/src/state/configuration_checks.rs:751-768`:
```rust
impl StoredRuleResult {
    /// Project the stored rule result onto the modelled `RuleResult`.
    ///
    /// A member this record does not hold is reported ABSENT rather than as an empty
    /// value, so a caller can tell "nothing was recorded" from "recorded as empty".
    pub fn view(&self) -> RuleResult {
        ...
            metadata: if self.metadata.is_empty() {
                None
```
and `src/state/configuration_checks.rs:802-806` for `SubCheckResult$References`.

Every sibling projection in this same crate that applies it:
- `src/state.rs:1434-1438` — `Component$Databases`: `databases: if databases.is_empty() { None } else { Some(databases) }`
- `src/state.rs:1520-1524` — `Database$Credentials`: `credentials: if credentials.is_empty() { None }`
- `src/state.rs:1534-1538` — `Database$ConnectedComponentArns`: `connected_component_arns: if connected_component_arns.is_empty() { None }`
- `src/state.rs:1913-1917` — `Operation$Properties`: `properties: if self.properties.is_empty() { None }`
- `src/state.rs:2457-2463` — `RegionState::tags_for`: `.filter(|tags| !tags.is_empty())`, documented "The tags held for `arn`, absent when none are."

What makes the empty state the common one, `src/state.rs:1371-1377`:
```rust
    pub fn components(&self) -> &[StoredComponent] {
        if self.discovery_completed {
            &self.described_components
        } else {
            &[]
        }
    }
```
with its doc at `src/state.rs:1363-1366`: "A component of a registered application exists only once the service's discovery of that application has produced it, so an application whose discovery has not completed has NONE".

The handlers that answer the projection: `src/ops/get_application.rs:197` (`let view = region_state.application_view(application);`) and `src/ops/register_application.rs:502`.

Test coverage — no existing test pins the empty ARRAY, so the fix changes no assertion:
- `tests/all/component_discovery.rs:227-233` asserts `string_list(registered.app("Components")) == Vec::<String>::new()`, and `string_list` (`tests/all/application_lifecycle.rs:489-499`) is `value.and_then(Value::as_array).map(...).unwrap_or_default()` — `vec![]` for both an absent member and `[]`.
- `tests/all/application_lifecycle.rs:749-755` and `tests/all/registration_derived_state.rs:205` use the same helper.
- `tests/all/shutdown_before_discovery.rs:164-173` explicitly tolerates absence: `.get("Components").filter(|value| !value.is_null()).and_then(Value::as_array).cloned().unwrap_or_default()`.
- `tests/all/registration_outcome.rs:352-361` and `tests/all/component_listing.rs:176-188` likewise `unwrap_or_default()`.

## Steps to Reproduce

1. POST /register-application signed for us-east-1 with {"ApplicationId":"APP1","ApplicationType":"HANA","Instances":["i-0123456789abcdef0"],"Sid":"HDB","SapInstanceNumber":"00","Credentials":[{"DatabaseName":"HDB","CredentialType":"ADMIN","SecretId":"sap/hdb/admin"}]}
2. Read the 200 response body: `Application.Status` is REGISTERING and `Application.Components` is present as `[]`, while `Application.AssociatedApplicationArns` is absent because the same projection normalises an empty list to an omitted member (src/state.rs:1225-1229)
3. POST /get-application {"ApplicationId":"APP1"} immediately, before the registration settles: the body again carries `"Components": []` rather than omitting the member, so a client cannot tell "nothing discovered yet" from "an inventory that is empty"
4. Register an application whose named EC2 instance does not exist so the discovery fails, wait for it to settle to Status FAILED / DiscoveryStatus REGISTRATION_FAILED, then POST /get-application for it: `Components` is still `[]`, for an application `StoredApplication::components()` (src/state.rs:1371-1377) says has none at all
5. Compare with the sibling projections on the same registration: POST /get-component for a discovered component returns no `Databases` member when the component has no database (src/state.rs:1434-1438), and POST /get-operation returns no `Properties` member for a record that carries none (src/state.rs:1913-1917) — the rule `Application$Components` alone does not follow
