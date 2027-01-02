Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.account#Account
Issue-Commit: 97ab13511d348ff17a9844c3a097e6238bb3c7aa

# StartPrimaryEmailUpdate's header declares AccountId required, while the model calls it optional and the handler implements the absent-member path

_Filed: 2027-01-02T12:28:22Z_
_Operation: StartPrimaryEmailUpdate | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `97ab13511d348ff17a9844c3a097e6238bb3c7aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The handler file's "Modeled contract" Input census marks `AccountId` **required**. The model declares no `@required` on that member, and the member's own documentation states the opposite: "The AccountId is optional. If you omit it, the operation applies to the calling account. Omitting AccountId is supported when the caller is the management account of an organization that has multi-party approval enabled." That last sentence is precisely the rule the handler below the header exists to enforce — it resolves its target through `ComAmazonawsAccountAccountState::protected_target_account_id`, a helper whose entire purpose is deciding what an ABSENT `AccountId` means (standalone call when the management account has a multi-party approval team, `AccessDeniedException` otherwise). A header that says the member must be present describes an operation in which that whole code path is unreachable, and the clipped doc text in the same bullet stops at "The management account …", so the optionality sentence the handler quotes in its own body never appears in the file's stated contract.

This is the same header defect the crate carries for the two sibling primary-email operations — `GetPrimaryEmail` (filed as 20270101T174310Z-account-getprimaryemail-wrong-behavior) and `AcceptPrimaryEmailUpdate` (filed as 20270101T174310Z-account-acceptprimaryemailupdate-wrong-behavior--r2) — and `StartPrimaryEmailUpdate` is the third and last member of that family, still unfiled. Every other header in the crate that carries an optional `AccountId` renders it without the marker (e.g. `list_regions.rs:70`, `get_region_opt_status.rs:55`), so the crate is internally inconsistent about the same member.

No behaviour changes: the fix is to refresh the one Input bullet so the census matches the model the header claims to reproduce.

## Evidence

STALE CENSUS — services/service-com-amazonaws-account-account/src/ops/start_primary_email_update.rs:70-78:
```
//! * `AccountId` (AccountId, pattern ^\d{12}$) **required** — Specifies the 12-digit account
//!   ID number of the Amazon Web Services account that you want to access or modify with this
//!   operation. ... This operation
//!   can only be called from the management account or the delegated administrator account of
//!   an organization for a member account. The management account …
```

MODEL — `smithy_query(query="operation", operation="StartPrimaryEmailUpdate")`:
```
"input": {"AccountId": {"target": "AccountId", "pattern": "^\\d{12}$"},
          "PrimaryEmail": {"target": "PrimaryEmailAddress", "required": true, "length": {"min": 5, "max": 64}, "sensitive": true}}
```
(`PrimaryEmail` carries `"required": true`; `AccountId` carries no such flag.)

MODEL DOC — `smithy_query(query="doc", shape="StartPrimaryEmailUpdateRequest", member="AccountId")`:
```
<p>The <code>AccountId</code> is optional. If you omit it, the operation applies to the calling account. Omitting <code>AccountId</code> is supported when the caller is the management account of an organization that has multi-party approval enabled.</p>
```

The generated denormalization agrees — services/service-com-amazonaws-account-account/OPERATIONS.md:153:
```
- **Input:** `AccountId` (string, pattern ^\d{12}$), `PrimaryEmail` (string, len 5..64, required)
```
and OPERATIONS.md:18-20 states the marker's rule: "A member is marked `required` when the model gives it `@required`, or a `@default` that declares a value. Every other member is optional".

THE SAME FILE CONTRADICTS ITS OWN HEADER — start_primary_email_update.rs:194-207:
```
        // The authorization rule comes FIRST, before the proposed address is
        // looked at or stored: ... The member is OPTIONAL, and left out the
        // call "applies to the calling account" — which that same documentation
        // admits only "when the caller is the management account of an
        // organization that has multi-party approval enabled", so both halves of
        // the rule are decided in the one place that states it
        // (`state::ComAmazonawsAccountAccountState::protected_target_account_id`).
```
and start_primary_email_update.rs:216:
```
        let account_id = match store.protected_target_account_id(input.account_id.as_deref(), now) {
```
with the absent-member arm implemented in services/service-com-amazonaws-account-account/src/state/mpa.rs:603-609:
```
        match requested {
            Some(_) => super::target_account_id(requested),
            None if self.settled_approval_team(now).is_some() => {
                Ok(default_account_id().to_string())
            }
            None => Err(standalone_requires_multi_party_approval()),
        }
```

SIBLING HEADERS IN THE SAME CRATE THAT RENDER AN OPTIONAL `AccountId` CORRECTLY — src/ops/list_regions.rs:70 (`//! * `AccountId` (AccountId, pattern ^\d{12}$) — Specifies the 12-digit account ID number of`) and src/ops/get_region_opt_status.rs:55 (same form, no marker, while `RegionName` two bullets down DOES carry **required**).

Test coverage: `tests/all/primary_email_update.rs`, `tests/all/primary_email_update_in_flight.rs` and `tests/all/own_account_target_refusal.rs` drive both the named-account and the absent-member paths of this operation over HTTP; no test asserts any header census, so refreshing the bullet changes no response and breaks no test.

## Steps to Reproduce

1. Run smithy_query(query="operation", operation="StartPrimaryEmailUpdate") and observe that only `PrimaryEmail` carries `"required": true` — `AccountId` carries none
2. Run smithy_query(query="doc", shape="StartPrimaryEmailUpdateRequest", member="AccountId") and read "The AccountId is optional. If you omit it, the operation applies to the calling account."
3. Read services/service-com-amazonaws-account-account/src/ops/start_primary_email_update.rs line 70 and observe the member marked **required**, with the clipped doc ending at "The management account …" so the optionality sentence never appears
4. Read lines 194-223 of the same file and observe the handler calling the member OPTIONAL and passing `input.account_id.as_deref()` into `protected_target_account_id`, whose `None` arms are in src/state/mpa.rs:603-609
5. Compare with src/ops/list_regions.rs:70 and src/ops/get_region_opt_status.rs:55, where the same optional `AccountId` member carries no **required** marker
