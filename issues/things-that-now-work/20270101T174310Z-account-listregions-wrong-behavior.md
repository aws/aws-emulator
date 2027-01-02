Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 1ca156c3b15892f83745ecc78dbbd2c0825372a6

# ListRegions' enum-member note names one "other" enum-valued member where the suite it cites covers three, and mis-states the refusal for one of them

_Filed: 2027-01-01T17:43:09Z_
_Operation: ListRegions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1ca156c3b15892f83745ecc78dbbd2c0825372a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler header explains why `RegionOptStatusContains` is not re-checked in the handler and names the suite that pins the refusal: "`tests/all/enum_input_validation.rs` pins that refusal over the forms a client gets wrong, and over the service's other enum-valued member." Singular "other" says this service has two enum-valued input members. The cited suite says three, and has a dedicated table for each: `AlternateContactType`, `RegionOptStatusContains` and `ProtectedActionsVersion`. The sentence is also wrong about the refusal in the other direction: the refusal the sentence is about is "the modelled `ValidationException` (HTTP 400)", but for `AlternateContactType` this service answers a 403 `AccessDeniedException` decided ahead of the request walk, so no reading of "the service's other enum-valued member" makes the sentence true — it either undercounts the members or misreports the refusal class for the one it means. A reader relying on this note to know which members the centralized walk refuses is given the wrong census of the service.

## Evidence

services/service-com-amazonaws-account-account/src/ops/list_regions.rs:12-17:
```
//! the `RegionOptStatus` enum, so an element outside that enum's value set is refused
//! with the modelled `ValidationException` (HTTP 400) by the centralized validating
//! walk BEFORE this handler runs — never served as a filter that matched nothing. The
//! value set is therefore not re-checked here; `tests/all/enum_input_validation.rs`
//! pins that refusal over the forms a client gets wrong, and over the service's other
//! enum-valued member.
```

The suite it cites, services/service-com-amazonaws-account-account/tests/all/enum_input_validation.rs:22 — `//! This service models three such members`, and :32 — `//! The tables below span all three: their rows differ along the member, the`, and :450 — `//! rule as the two members above, for the service's third enum-valued input member`.

And the refusal class differs for one of those members: services/service-com-amazonaws-account-account/src/service/target_authorization.rs:68-72 —
```
const CONTACT_TYPE: ScopedTarget = ScopedTarget {
    member: "AlternateContactType",
    names_no_target: |kind| matches!(kind, ViolationKind::EnumValue(_)),
    refusal: crate::state::unauthorized_alternate_contact_type,
};
```
served at target_authorization.rs:48 — `const ACCESS_DENIED_STATUS: u16 = 403;`

Test coverage: `tests/all/enum_input_validation.rs` covers all three members; the same undercount was already corrected once in the suite itself (fixed issue `20261228T041120Z-account-putmpaconfiguration-wrong-behavior`), but this handler's copy of the census was not.

## Steps to Reproduce

1. Read services/service-com-amazonaws-account-account/src/ops/list_regions.rs lines 11-17 and note "the service's other enum-valued member" (singular)
2. Read services/service-com-amazonaws-account-account/tests/all/enum_input_validation.rs lines 22-32 and 449-451 and note "This service models three such members" and "the service's third enum-valued input member"
3. Read src/service/target_authorization.rs lines 43-48 and 68-72 and note that an out-of-enum AlternateContactType is answered 403 AccessDeniedException, not the 400 ValidationException the list_regions sentence is about
