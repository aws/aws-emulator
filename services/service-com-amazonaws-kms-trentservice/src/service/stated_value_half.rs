// SPDX-License-Identifier: CC0-1.0

//! WHICH value a constraint clause of this service quotes back, and which clause quotes
//! none at all.
//!
//! # The rule
//!
//! The value half of a clause is the value the REQUEST carried, quoted whole: it is the one
//! place a refusal reports the caller's own input back, so a client comparing it against what
//! it sent, echoing it or correcting it has to see its own bytes and nothing the service
//! wrote. Two consequences, and everything else about the clause — the envelope, the clause
//! count, the member path and every requirement — stays with the one place that writes them
//! ([`::service_common::validation_message`]):
//!
//! * a value the framework's walk ELIDED is restored to the whole submitted value. The walk
//!   stores a byte-bounded prefix plus `... [<n> bytes]` for a long value
//!   (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here), which is text
//!   no caller sent and AWS never emits; the request's own echo is that value, so the clause
//!   is restored from it
//!   ([`::service_common::validation_message::quoting_the_whole_submitted_value`]).
//! * a value with NO text rendering is stated as no value at all — `Value at '<member>'
//!   failed to satisfy constraint: <requirement>`. A blob's bytes are such a value: the walk
//!   has no text for them and summarises the member as `<n> bytes`, which is again text no
//!   caller sent. This is the same half a COLLECTION's own `@length` clause drops, for the
//!   same reason, and it is NOT the `Value null` half an ABSENT member is stated with — a
//!   member that was there and a member that was not are different findings.
//!
//! A member the model marks `@sensitive` states no value either, which is its own rule and
//! its own module ([`super::sensitive_members`]): there the value exists and is withheld,
//! here it does not exist at all. The restoration above is never applied to such a member, so
//! nothing this service does not disclose is materialised to be dropped again.
//!
//! # Evidence
//!
//! The refusals of this service recorded quoting a value the walk would have elided or
//! summarised, in the `simparity-wire-aws-v1` corpus: a custom-key-store update whose new
//! name is past the member's maximum carries the whole name
//! (`kms-update-custom-key-store-name-length-bound#task#2`), and an import whose token is
//! past its blob maximum carries no value at all
//! (`kms-import-key-material-import-token-length-bound#task#4`).
//!
//! # Where each half is decided
//!
//! The elision can only be undone where the REQUEST is — the per-operation layer
//! ([`super::submitted_collections`]), since the seam that words a refusal is handed the
//! violations alone — while a value with no rendering is recognised from the clause itself
//! and so is stated on both paths.

use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::{blob_byte_count, quoting_the_whole_submitted_value};
use smithy_server_runtime::{Refusal, Violation};

/// `violation` with the value half this service states for it: no value at all where the
/// framework's walk stored its summary of a value that has no text rendering.
///
/// The framework's own flag for a clause that states no value is what carries it
/// (`Violation::sensitive`, which renders `Value at '<member>' …`), so the clause itself
/// stays the framework's text and this decides only which half it has. Every other violation
/// — including an ABSENT member, whose clause states `Value null` — comes back untouched.
pub(super) fn as_this_service_states(violation: &Violation) -> Violation {
    let summarised = violation
        .value
        .as_deref()
        .is_some_and(|stored| blob_byte_count(stored).is_some());
    if !summarised {
        return violation.clone();
    }
    Violation {
        path: violation.path.clone(),
        kind: violation.kind.clone(),
        value: None,
        sensitive: true,
    }
}

/// `refusal` with every one of its violations stated as [`as_this_service_states`] states
/// one, and a refusal that carries no violations — an authentication outcome — returned as
/// it came.
pub(super) fn as_this_service_states_refusal(refusal: &Refusal) -> Refusal {
    match refusal {
        Refusal::Invalid(violations) => {
            Refusal::Invalid(violations.iter().map(as_this_service_states).collect())
        }
        other => other.clone(),
    }
}

/// `violation` with the whole value the request carried in place of the framework's elision
/// of it, for the layer that HAS the request.
///
/// A member this service does not disclose the value of is left exactly as the walk reported
/// it ([`super::sensitive_members`]): its clause states no value, so there is nothing to
/// restore and nothing to materialise. Everything else is the shared restoring rule's, which
/// touches a clause only where the stored text really is the framework's elision of the
/// submitted value.
pub(super) fn quoting_the_whole_value(violation: Violation, echo: &SubmittedEcho) -> Violation {
    if super::sensitive_members::withholds_value(&violation.path) {
        return violation;
    }
    quoting_the_whole_submitted_value(violation, echo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// One violation as the framework's walk reports it: the member, the constraint it
    /// broke and the text the walk stored in place of the value.
    fn broke(member: &str, kind: ViolationKind, stored: Option<&str>) -> Violation {
        Violation {
            path: member.to_string(),
            kind,
            value: stored.map(str::to_string),
            sensitive: false,
        }
    }

    /// A clause about a value the walk could not render states no value, and a clause about
    /// anything else keeps the half the walk wrote — including the `null` of an absent
    /// member and a caller's own text that merely READS like a byte count.
    #[test]
    fn only_a_value_with_no_rendering_loses_its_half() {
        // (case, the violation as reported, the clause this service states)
        let cases: [(&str, Violation, &str); 5] = [
            (
                "a blob past its maximum",
                broke("importToken", ViolationKind::MaxLength(6144), Some("6145 bytes")),
                "Value at 'importToken' failed to satisfy constraint: Member must have \
                 length less than or equal to 6144",
            ),
            (
                "another blob member, past its own maximum",
                broke("mac", ViolationKind::MaxLength(6144), Some("7000 bytes")),
                "Value at 'mac' failed to satisfy constraint: Member must have length less \
                 than or equal to 6144",
            ),
            (
                "a string past its maximum",
                broke(
                    "newCustomKeyStoreName",
                    ViolationKind::MaxLength(256),
                    Some("a name"),
                ),
                "Value 'a name' at 'newCustomKeyStoreName' failed to satisfy constraint: \
                 Member must have length less than or equal to 256",
            ),
            (
                // A member that was NOT there is a different finding: its clause states the
                // `null` the walk wrote, not a missing value half.
                "an absent required member",
                broke("keyId", ViolationKind::MissingRequiredMember, None),
                "Value null at 'keyId' failed to satisfy constraint: Member must not be null",
            ),
            (
                // A caller's own string that reads like a count is a value, not a summary:
                // the count a summary states always exceeds the text stating it.
                "a string whose text reads like a byte count",
                broke("description", ViolationKind::MaxLength(4), Some("5 bytes")),
                "Value '5 bytes' at 'description' failed to satisfy constraint: Member must \
                 have length less than or equal to 4",
            ),
        ];

        for (case, reported, expected) in cases {
            let stated = as_this_service_states(&reported).message();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The whole submitted value replaces the walk's elision of it, and a member this
    /// service does not disclose is left stating no value.
    #[test]
    fn an_elided_value_is_restored_and_a_withheld_one_is_not() {
        // The walk elides at its own ceiling: a prefix plus the marker naming the byte
        // count of the whole value.
        let submitted = "n".repeat(300);
        let elided = format!("{}... [{} bytes]", "n".repeat(256), submitted.len());
        let reported = broke(
            "newCustomKeyStoreName",
            ViolationKind::MaxLength(256),
            Some(&elided),
        );
        let restored = quoting_the_whole_value(
            reported.clone(),
            &SubmittedEcho::Rendered(submitted.clone()),
        );
        assert_eq!(
            restored.value.as_deref(),
            Some(submitted.as_str()),
            "case an elided value: expected the whole submitted value, got {:?}",
            restored.value
        );

        // A member whose value this service does not disclose: the walk withheld it, and
        // nothing restores it.
        let withheld = Violation {
            sensitive: true,
            ..broke("plaintext", ViolationKind::MaxLength(4096), None)
        };
        let stated = quoting_the_whole_value(
            withheld.clone(),
            &SubmittedEcho::Rendered("a plaintext".to_string()),
        );
        assert_eq!(
            stated, withheld,
            "case a withheld member: expected the violation untouched, got {stated:?}"
        );

        // A value the walk did not elide keeps the half it wrote.
        let short = broke("description", ViolationKind::MaxLength(4), Some("a value"));
        assert_eq!(
            quoting_the_whole_value(short.clone(), &SubmittedEcho::Rendered("a value".to_string())),
            short,
            "case a value that was not elided: expected the violation untouched"
        );
    }

    /// A refusal with no violations at all is not a constraint refusal and is untouched.
    #[test]
    fn a_refusal_with_no_violations_is_untouched() {
        assert_eq!(
            as_this_service_states_refusal(&Refusal::Unauthenticated),
            Refusal::Unauthenticated,
            "an authentication refusal must come back as it came"
        );
    }
}
