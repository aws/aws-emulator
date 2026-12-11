Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: e9239b8d3197ae75eb5c2bd8d5c30667bc4c7a0e

# The primary-email uniqueness guard compares addresses as exact strings, so a whitespace-padded form of an address already in use is admitted

_Filed: 2026-12-09T02:27:18Z_
_Operation: StartPrimaryEmailUpdate | Class: validation_

> _Note: this issue was identified against the code base at commit `e9239b8d3197ae75eb5c2bd8d5c30667bc4c7a0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartPrimaryEmailUpdate` (and `AcceptPrimaryEmailUpdate`, which reaches the same helper) decides whether the proposed root user email address is already taken with `ComAmazonawsAccountAccountState::primary_email_in_use_by_other`, whose two halves both compare addresses as EXACT strings: `account.primary_email == address`, and `seeded_primary_email_account_id`, which recognises an emulator-seeded root address only by `strip_prefix("root+")` / `strip_suffix("@example.com")`.

But the syntax the crate ADMITS for that member is wider than the forms those comparisons recognise. `PrimaryEmailAddress` carries no `@pattern`, so the handler applies this model's own email-address expression through `state::validated_email_address`; that expression is `^[\s]*[\w+=.#|!&-]+@[\w.-]+\.[\w]+[\s]*$`, which admits LEADING and TRAILING whitespace. So `" ada@example.com"` is an admitted `PrimaryEmail`, and it is unequal, as a string, to the `"ada@example.com"` another account already holds — and `" root+000000000001@example.com"` fails `strip_prefix`, so it is not recognised as the seeded root address owed to account `000000000001`.

Consequence: both halves of the guard are bypassed by padding the address with one space. Two account records end up holding the same mailbox — the outcome the module's own documentation says this mechanism exists to prevent (`what keeps one address from reaching two accounts`, `leaving two records holding one address`) and the outcome the modelled `ConflictException` is declared for (`you try to change an account's root user email to an email address which is already in use`). Nothing in the crate normalises the address before it is compared or stored: `StartPrimaryEmailUpdate` stores `input.primary_email` verbatim and `GetPrimaryEmail` reports it verbatim.

## Evidence

The admitted syntax (the model, `smithy_query(query="shape", shape="EmailAddress")`) — leading and trailing `\s` are part of the expression:

```
"EmailAddress": {"length": {"min": 1, "max": 254}, "pattern": "^[\\s]*[\\w+=.#|!&-]+@[\\w.-]+\\.[\\w]+[\\s]*$", "sensitive": true}
```

and that it is the expression this crate enforces on `PrimaryEmail` — services/service-com-amazonaws-account-account/src/state.rs:1809-1812:

```
/// The Smithy member whose `@pattern` is this service's own expression of an
/// email address: `PutAlternateContactRequest$EmailAddress`, whose target
/// (`EmailAddress`) is the one address shape in this model that carries one.
const EMAIL_ADDRESS_MEMBER: &str = "EmailAddress";
```

the handler applying it and then storing the value verbatim — services/service-com-amazonaws-account-account/src/ops/start_primary_email_update.rs:218-223 and :285-291:

```
        if let Err(refusal) = crate::state::validated_email_address(
            crate::state::PRIMARY_EMAIL_MEMBER,
            &input.primary_email,
        ) {
```
```
        let update = crate::state::PrimaryEmailUpdate::started(
            input.primary_email,
            crate::state::new_otp(),
            now,
        );
```

the guard it is checked against, comparing exact strings — services/service-com-amazonaws-account-account/src/state.rs:1470-1486:

```
    pub fn primary_email_in_use_by_other(&self, address: &str, account_id: &str) -> bool {
        if self
            .seeded_primary_email_owed(address)
            .is_some_and(|owed_to| owed_to != account_id)
        {
            return true;
        }
        self.accounts
            .values()
            .filter(|account| account.account_id != account_id)
            .any(|account| {
                account.primary_email == address
                    || account.primary_email_update.as_ref().is_some_and(|update| {
                        update.is_accepted() && update.requested_email == address
                    })
            })
    }
```

and the seeded-address half, which only recognises the UNPADDED form — services/service-com-amazonaws-account-account/src/state.rs:414-421:

```
pub fn seeded_primary_email_account_id(address: &str) -> Option<&str> {
    let account_id = address
        .strip_prefix(INITIAL_PRIMARY_EMAIL_LOCAL_PART)?
        .strip_suffix(INITIAL_PRIMARY_EMAIL_DOMAIN)?;
```

The invariant the crate states for that guard — services/service-com-amazonaws-account-account/src/state.rs:396-400:

```
/// Because the address is a function of the id ALONE, it is the address that id
/// will hold whenever its record is first touched — so it belongs to that
/// account before the record exists, which is what
/// [`seeded_primary_email_account_id`] reads back off an address and what keeps
/// one address from reaching two accounts.
```

and state.rs:1495-1499:

```
    /// instant the account comes to have a root user email address. Treating
    /// such an address as free would hand it to another account and then seed
    /// its own account with it on the next touch, leaving two records holding
    /// one address — and leaving the account that was handed it unable to even
    /// re-affirm the address it holds.
```

The refusal that is therefore not raised — services/service-com-amazonaws-account-account/src/state.rs:1934-1937:

```
/// The `ConflictException` payload for a primary email change to an address that
/// is already in use — the conflict this service's own `ConflictException`
/// documentation gives as its example: "you try to change an account's root user
/// email to an email address which is already in use".
```

Test coverage: `tests/all/primary_email_update_address_in_use.rs` and `tests/all/primary_email_update_self_reaffirmation.rs` exercise the guard, and `tests/all/primary_email_address_syntax.rs` spans the syntax rows — but only for a space INSIDE the value (primary_email_address_syntax.rs:265-266: `("a space inside the local part", "ada lovelace@example.com")`, `("a space inside the domain", "ada@exam ple.com")`). No row covers the leading/trailing whitespace the enforced expression admits, so nothing pins this behaviour.

## Steps to Reproduce

1. Boot the emulator with only the account service mounted (fresh store: only the caller's own account `000000000000` has a record).
2. POST /startPrimaryEmailUpdate {"AccountId":"000000000002","PrimaryEmail":" root+000000000001@example.com"} — admitted (200, Status PENDING): the leading space is inside the enforced expression `^[\s]*...[\s]*$`, and `seeded_primary_email_account_id(" root+000000000001@example.com")` is None because `strip_prefix("root+")` fails, so the address owed to account 000000000001 is treated as free.
3. Read the stored OTP out of the engine (as tests/all/phone_number_verification.rs does) and POST /acceptPrimaryEmailUpdate with the same padded address and that OTP — 200, Status ACCEPTED; after PRIMARY_EMAIL_UPDATE_COMPLETION (500 ms) account 000000000002 holds " root+000000000001@example.com".
4. POST /putAccountName {"AccountId":"000000000001","AccountName":"x"} to materialise that account — Account::new seeds it with `root+000000000001@example.com`.
5. POST /getPrimaryEmail for each of the two accounts: both report the same mailbox, differing only by the leading space — the "one address reaching two accounts" the module doc says the guard prevents.
6. Same hole without the seeding half: have account A complete an update to "ada@example.com", then start/accept an update for account B with " ada@example.com" — `primary_email_in_use_by_other` compares `account.primary_email == address` and answers false, so the modelled ConflictException is never raised.
