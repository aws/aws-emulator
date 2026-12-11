// SPDX-License-Identifier: CC0-1.0

//! A value that only LOOKS like the UUID form CloudFront issues identifiers in, submitted where
//! an identifier of a kind minted under its OWN namespace letter belongs, end to end over HTTP.
//!
//! RULE under test: the operations addressed by a public key `Id` and by a field-level
//! encryption profile `Id` model ONE not-found error each for an `Id` they cannot resolve
//! (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,UpdatePublicKey,\
//! DeletePublicKey,GetFieldLevelEncryptionProfile")` reports each kind's not-found error and
//! `AccessDenied` and no argument error, over an `Id` that is a plain `string` `@httpLabel` with
//! no `@pattern` and no `@length`), so the MESSAGE is the whole of what tells two conditions
//! apart — and how much of the value a route reads before it resolves it is that resource kind's
//! own contract. The field-level encryption profile's routes read the NAMESPACE a value claims,
//! which a value opening under no namespace letter of this mint claims none of, so they carry
//! every row through to their store and report the profile that is ABSENT. The public key's
//! routes read whether the value was written exactly as another KIND of the token mint issues its
//! identifiers, which none of these rows is, so the STORE answers for every one of them and each
//! earns the absent-key sentence.
//!
//! The half of the rule where the value IS of the UUID form is
//! [`crate::uuid_form_identifier_names_another_kinds_record`]'s, whose records, request helpers
//! and assertions this suite drives rather than spelling a second copy of them.
//!
//! The rows span the BOUNDARY of the form: a UUID in upper case, one with its separators
//! removed, one with a group of the wrong width, one carrying a sixth group no UUID has, and one
//! recased AND stripped of its separators, which lands inside the identifier alphabet under a
//! leading digit — every one of them opening with a digit, so none claims a namespace of this
//! mint.
//!
//! Both sentences are fixed text, so no row may see its value echoed back, and the records this
//! account really holds are read at their own identifiers afterwards: these are reporting calls
//! and one refused update and delete per row, so nothing above may change what a later caller
//! sees.

use crate::distribution_lifecycle::{emulator, is_minted_uuid};
use crate::uuid_form_identifier_names_another_kinds_record::{
    address, assert_held_records_survived, assert_refusal, hold, sentence,
};

/// The RULE's boundary: a value that only LOOKS like a UUID is of neither form CloudFront issues
/// an identifier in and names no record of any kind, so neither surface reports an identifier it
/// cannot read — the field-level encryption profile's routes find no namespace claim in a value
/// opening under no namespace letter of this mint, and the public key's routes find none of the
/// forms another kind of that mint issues an identifier in, so both resolve every row against
/// their store.
#[tokio::test]
async fn a_value_that_is_no_uuid_earns_the_sentence_its_own_form_decides() {
    let router = emulator();
    let held = hold(&router).await;

    // One real UUID, broken one way per row: recased, with its separators removed, with a group
    // of the wrong width, and with a sixth group no UUID carries — then the row that lands
    // inside the identifier alphabet, recased AND with its separators removed. Every one of them
    // opens with a digit, so none claims a namespace of this mint. `(case, the `Id` submitted)`.
    let uuid = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
    let rows: Vec<(String, String)> = vec![
        ("a UUID in upper case".to_string(), uuid.to_uppercase()),
        (
            "a UUID with its separators removed".to_string(),
            uuid.replace('-', ""),
        ),
        (
            "a UUID with a group one character short".to_string(),
            "3f2504e0-4f89-41d3-9a0c-0305e82c330".to_string(),
        ),
        (
            "a UUID carrying a sixth group".to_string(),
            format!("{uuid}-0305e82c3301"),
        ),
        (
            "a UUID in upper case with its separators removed, of the identifier alphabet"
                .to_string(),
            uuid.to_uppercase().replace('-', ""),
        ),
    ];

    for (case, id) in &rows {
        assert!(
            !is_minted_uuid(id),
            "case {case:?}: the value submitted must NOT be of the UUID form, got {id:?}"
        );
        for (operation, code, answer) in address(&router, id, &held).await {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?})"),
                code,
                sentence(code, id),
                id,
            );
        }
    }

    assert_held_records_survived(&router, &held).await;
}
