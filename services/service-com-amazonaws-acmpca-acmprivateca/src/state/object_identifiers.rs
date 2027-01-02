// SPDX-License-Identifier: CC0-1.0

//! The object identifier a request NAMES, and the DER it is carried as.
//!
//! The ONE place this service turns caller-supplied text into an object identifier: every
//! member that carries one — a subject's custom attribute type, a certificate policy, a key
//! purpose, a general name's type, a custom extension, an access method — is read through
//! here, so one rule decides what a caller may name.
//!
//! # The rule
//!
//! An object identifier is a sequence of arcs, each a non-negative integer written in decimal
//! with a full stop between them, and an arc's MAGNITUDE is not bounded: the arcs under the
//! `2.25` arc are the 128-bit values of a UUID, which every register of privately assigned
//! identifiers uses. So the arcs are read as arbitrary-precision integers and encoded as the
//! base-128 subidentifiers X.690 section 8.19 defines — the leading bit of every byte but the
//! last of a subidentifier set — with the first two arcs sharing one subidentifier,
//! `40 * first + second` (section 8.19.4). That encoding is the identifier: it is what a
//! certificate, a certification request and a revocation list carry, and what this service
//! hands the DER writer.
//!
//! What is refused is a text that names no identifier at all, which is its FORM rather than the
//! magnitude of an arc under the first two: an arc that is not decimal digits, fewer than three
//! arcs, a root arc past 2 (the encoding admits 0, 1 and 2) and a second arc of 40 or more (the
//! forty the shared subidentifier leaves room for under each root, which is also the span the
//! model's own expression for such a value admits). A value refused here names no attribute,
//! policy, purpose or extension, which is what the caller that read it is answered for.
//!
//! One reader of this model is a maintained decoder that holds an identifier as a value of its
//! own ([`parse_object_identifier`]) rather than as the encoding above, and its arcs are machine
//! words: the members it types — a policy identifier, an extension identifier, a registered id —
//! are therefore bounded by that width, where a distinguished name, which is written from the
//! encoding itself ([`super::distinguished_names`]), is not.
//!
//! # What bounds the work a caller can ask for
//!
//! An arc is read and written as an arbitrary-precision integer, whose cost grows faster than the
//! digits it is spelled with, so the TEXT is bounded before any of that arithmetic runs: every
//! member of this model that carries an object identifier targets `CustomObjectIdentifier`
//! (`ASN1Subject$CustomAttributes`' attribute type, `PolicyInformation$CertPolicyId`,
//! `CustomExtension$ObjectIdentifier`, `AccessMethod$CustomObjectIdentifier`,
//! `GeneralName$RegisteredId`, `OtherName$TypeId`, from
//! `smithy_query(query="shape",shape="CustomAttribute,PolicyInformation,CustomExtension,AccessMethod,GeneralName")`),
//! whose own `@length 0..64` bounds the text to [`MAX_IDENTIFIER_TEXT`] characters — and so bounds
//! every arc's digits and the number of arcs with it. The reverse direction is bounded the same
//! way and for the same reason ([`MAX_SUBIDENTIFIER_OCTETS`]): an encoding arrives from a document
//! a caller presented as well as from this service's own state, and one wider than those
//! characters can spell names no identifier this service reads.

use super::*;

/// The object identifier `text` names, AS THE TYPED VALUE the maintained decoder holds, or
/// `None` when that decoder holds none for it.
///
/// Every member typed by that decoder is read through here — a certificate policy, a key
/// purpose, a general name's registered id, a custom extension, an access method. Its arcs are
/// machine words, so it holds no identifier with an arc past that width; a distinguished name,
/// whose attribute types a caller may name from any arc at all, is written from the encoding
/// below instead and never through this.
pub fn parse_object_identifier(text: &str) -> Option<ObjectIdentifier> {
    let encoded = encoded_subidentifiers(text)?;
    match ObjectIdentifier::from_bytes(&encoded) {
        Ok(identifier) => Some(identifier),
        // That decoder counts the BYTES of an encoding where it means its arcs, so it refuses
        // one of fewer than three bytes however many arcs that encoding carries. Those two bytes
        // hold no arc wider than 14 bits, so such an identifier is read back through the
        // decoder's own reading of the text instead, which counts the arcs.
        Err(_) if encoded.len() < MIN_SUBIDENTIFIER_BYTES => ObjectIdentifier::new(text).ok(),
        Err(_) => None,
    }
}

/// How many subidentifier bytes the decoder an identifier is held in takes before it reports
/// too few arcs, whatever the arcs those bytes carry.
const MIN_SUBIDENTIFIER_BYTES: usize = 3;

/// The subidentifiers the object identifier `text` names encodes as, or `None` when it names
/// none ([the module docs](self)).
///
/// These are the CONTENT octets of the ASN.1 item — what a DER writer puts after the tag and
/// the length — so this is the one route a name, a policy or an extension of an arbitrary
/// object identifier is written through.
pub fn encoded_object_identifier(text: &str) -> Option<Vec<u8>> {
    encoded_subidentifiers(text)
}

/// The longest object-identifier TEXT this service reads, which is the longest any member of
/// this model carries: `CustomObjectIdentifier`'s own `@length 0..64` ([the module docs](self)).
///
/// It bounds the arcs as well as the digits: a text of this many characters spells at most half
/// that many arcs, which is well inside the `{0,126}` further components that member's own
/// expression admits.
pub const MAX_IDENTIFIER_TEXT: usize = 64;

/// The most subidentifier octets an identifier this service reads is encoded in.
///
/// A text of [`MAX_IDENTIFIER_TEXT`] characters encodes into fewer octets than it has characters —
/// every arc spends at least two characters per octet past the first, and a single arc of 64
/// decimal digits is 32 octets — so this bounds the encoding to what that text can spell, with no
/// legitimate identifier anywhere near it.
pub const MAX_SUBIDENTIFIER_OCTETS: usize = MAX_IDENTIFIER_TEXT;

/// The object identifier the subidentifier octets `encoded` carry, as the dotted decimal text
/// it is named by — the reverse of [`encoded_object_identifier`], for reading a name back out
/// of the DER that holds it.
///
/// `None` for an encoding no identifier this service reads is written in: one past
/// [`MAX_SUBIDENTIFIER_OCTETS`], and one whose last subidentifier is left continuing.
pub fn dotted_object_identifier(encoded: &[u8]) -> Option<String> {
    if encoded.is_empty() || encoded.len() > MAX_SUBIDENTIFIER_OCTETS {
        return None;
    }
    // The last octet of an encoding closes its subidentifier; one still marked as continuing
    // leaves an arc unfinished, so the octets name no identifier.
    if encoded.last().is_some_and(|byte| byte & CONTINUES != 0) {
        return None;
    }
    let mut arcs: Vec<String> = Vec::new();
    let mut value = ::num_bigint::BigUint::from(0u32);
    let mut first = true;
    for byte in encoded {
        value = value * ::num_bigint::BigUint::from(SUBIDENTIFIER_RADIX)
            + ::num_bigint::BigUint::from(byte & !CONTINUES);
        if byte & CONTINUES != 0 {
            continue;
        }
        if first {
            // The first subidentifier holds the first two arcs: the root is the whole number of
            // spans it covers, capped at the last root the encoding admits, and the arc under it
            // is what remains (X.690 section 8.19.4).
            let root = (&value / ::num_bigint::BigUint::from(ARCS_UNDER_A_ROOT))
                .min(::num_bigint::BigUint::from(LAST_ROOT_ARC));
            arcs.push(root.to_str_radix(10));
            arcs.push(
                (&value - root * ::num_bigint::BigUint::from(ARCS_UNDER_A_ROOT)).to_str_radix(10),
            );
            first = false;
        } else {
            arcs.push(value.to_str_radix(10));
        }
        value = ::num_bigint::BigUint::from(0u32);
    }
    (!first).then(|| arcs.join("."))
}

/// How many arcs the first subidentifier of an identifier carries, and the span the arc under
/// each root arc is one of: "the first subidentifier is `40 * value1 + value2`" (X.690 section
/// 8.19.4).
const ARCS_UNDER_A_ROOT: u32 = 40;

/// The last root arc the encoding admits: "the value of the first subidentifier is determined
/// […] where `value1` is 0, 1 or 2" (X.690 section 8.19.4).
const LAST_ROOT_ARC: u32 = 2;

/// How many bits one encoded subidentifier byte carries (X.690 section 8.19.2).
const SUBIDENTIFIER_RADIX: u32 = 128;

/// The byte that marks a subidentifier as continuing into the next byte.
const CONTINUES: u8 = 0x80;

/// The subidentifiers `text` encodes as, or `None` when it names no object identifier
/// ([the module docs](self)).
///
/// The text's own size is weighed FIRST, before any arbitrary-precision arithmetic runs over it:
/// a text longer than [`MAX_IDENTIFIER_TEXT`] is not one any member of this model carries, so it
/// names no identifier and nothing is computed from it.
fn encoded_subidentifiers(text: &str) -> Option<Vec<u8>> {
    if text.len() > MAX_IDENTIFIER_TEXT {
        return None;
    }
    let mut arcs = text.split('.');
    let root = arc_value(arcs.next()?)?;
    let second = arc_value(arcs.next()?)?;
    if root > ::num_bigint::BigUint::from(LAST_ROOT_ARC)
        || second >= ::num_bigint::BigUint::from(ARCS_UNDER_A_ROOT)
    {
        return None;
    }
    let mut encoded = Vec::new();
    push_subidentifier(
        &mut encoded,
        &(root * ::num_bigint::BigUint::from(ARCS_UNDER_A_ROOT) + second),
    );
    for arc in arcs {
        push_subidentifier(&mut encoded, &arc_value(arc)?);
    }
    Some(encoded)
}

/// One dotted component of an object identifier as the arc it names: decimal digits, and
/// nothing else — no sign, no spacing, and no empty component. The VALUE is unbounded, so it
/// is read as an arbitrary-precision integer.
fn arc_value(arc: &str) -> Option<::num_bigint::BigUint> {
    if arc.is_empty() || !arc.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    ::num_bigint::BigUint::parse_bytes(arc.as_bytes(), 10)
}

/// Append `value` to `encoded` as the subidentifier it is: its base-128 digits, most
/// significant first, every one but the last marked as continuing (X.690 section 8.19.2).
fn push_subidentifier(encoded: &mut Vec<u8>, value: &::num_bigint::BigUint) {
    let digits = value.to_radix_be(SUBIDENTIFIER_RADIX);
    let last = digits.len().saturating_sub(1);
    for (position, digit) in digits.into_iter().enumerate() {
        encoded.push(if position == last {
            digit
        } else {
            digit | CONTINUES
        });
    }
}

#[cfg(test)]
mod tests {
    //! The rule over the forms an object identifier is named in, and the DER it becomes.

    use super::*;

    /// A privately assigned identifier under the UUID arc: `2.25` followed by the decimal of a
    /// 128-bit value, which is how that arc's own registration rule spells one and which no
    /// 32-bit arc holds. Not the value any one recording carries — what matters is its width.
    const UUID_ARC_IDENTIFIER: &str = "2.25.193442198623176124724948186584614102219";

    /// RULE: every text the form admits encodes as the arcs it names, whatever they are worth,
    /// and those arcs are what the encoding is read back as.
    ///
    /// The rows differ along what the rule generalises over: how many arcs, each root the
    /// encoding admits, the magnitude of an arc (one that fits a machine word, one past 32 bits
    /// and one past 64), and where the wide arc sits.
    #[test]
    fn an_identifier_is_named_by_its_arcs_whatever_they_are_worth() {
        // (case, the text, the arcs the encoding must carry back)
        let rows: &[(&str, &str, &[&str])] = &[
            ("a standard attribute type", "2.5.4.3", &["2", "5", "4", "3"]),
            ("three arcs of one byte each", "1.2.3", &["1", "2", "3"]),
            ("the last arc under a root", "1.39.1", &["1", "39", "1"]),
            ("the same arc under the last root", "2.39.1", &["2", "39", "1"]),
            ("the ITU-T root", "0.9.2342.19200300.100.1.25", &[
                "0", "9", "2342", "19200300", "100", "1", "25",
            ]),
            ("the ISO root", "1.2.840.113549.1.9.14", &[
                "1", "2", "840", "113549", "1", "9", "14",
            ]),
            ("an arc past 32 bits", "1.3.6.1.4.1.4294967296", &[
                "1", "3", "6", "1", "4", "1", "4294967296",
            ]),
            ("an arc past 64 bits", "2.25.18446744073709551616", &[
                "2", "25", "18446744073709551616",
            ]),
            ("a 128-bit arc under the UUID arc", UUID_ARC_IDENTIFIER, &[
                "2", "25", "193442198623176124724948186584614102219",
            ]),
            ("a wide arc followed by another", "2.25.340282366920938463463374607431768211455.7", &[
                "2", "25", "340282366920938463463374607431768211455", "7",
            ]),
        ];
        for (case, text, arcs) in rows {
            let carried = encoded_object_identifier(text)
                .as_deref()
                .and_then(dotted_object_identifier)
                .map(|dotted| {
                    dotted.split('.').map(str::to_string).collect::<Vec<String>>()
                });
            assert_eq!(
                carried.as_deref(),
                Some(&arcs.iter().map(|arc| (*arc).to_string()).collect::<Vec<String>>()[..]),
                "case {case:?}: expected the arcs {arcs:?}, got {carried:?}"
            );
        }
    }

    /// RULE: a text that names no identifier is refused on its FORM — a component that is not
    /// decimal digits, too few arcs, a root past the last one, a second arc past the span a root
    /// leaves for it, or a size past what any member of this model carries.
    #[test]
    fn a_text_that_names_no_identifier_is_refused() {
        // (case, the text)
        let rows: &[(&str, String)] = &[
            ("no separator at all", "2".to_string()),
            ("the empty text", String::new()),
            ("an empty component", "2.5..3".to_string()),
            ("a trailing stop", "2.5.4.".to_string()),
            ("a signed arc", "2.5.-4".to_string()),
            ("a non-decimal arc", "2.5.4.x".to_string()),
            ("a spaced arc", "2.5. 4".to_string()),
            ("a root past the last one", "3.1.1".to_string()),
            ("a wide root", "18446744073709551616.1".to_string()),
            ("a second arc at the span under root 0", "0.40.1".to_string()),
            ("a second arc at the span under root 1", "1.40.1".to_string()),
            ("a second arc at the span under root 2", "2.40.1".to_string()),
            ("a wide second arc", "1.4294967296.1".to_string()),
            // Past the size any member of this model carries, weighed before any
            // arbitrary-precision arithmetic runs over the text.
            (
                "one character past the length any member carries",
                format!("2.5{}", ".9".repeat(MAX_IDENTIFIER_TEXT / 2)),
            ),
            (
                "more characters than any member carries",
                format!("2.5{}", ".9".repeat(MAX_IDENTIFIER_TEXT)),
            ),
        ];
        for (case, text) in rows {
            let encoded = encoded_object_identifier(text);
            assert!(
                encoded.is_none(),
                "case {case:?}: expected {text:?} to name no identifier, got {encoded:02x?}"
            );
        }
    }

    /// RULE: the text AT the size any member of this model carries still names an identifier —
    /// the bound above starts one character past what a request may state.
    #[test]
    fn a_text_at_the_size_a_member_carries_names_an_identifier() {
        // 63 characters, the longest odd length inside `CustomObjectIdentifier`'s own `@length
        // 0..64`, spelled as the arcs that expression admits.
        let text = format!("2.5{}", ".9".repeat((MAX_IDENTIFIER_TEXT - 4) / 2));
        assert_eq!(
            text.len(),
            MAX_IDENTIFIER_TEXT - 1,
            "the case's own text is the size it claims"
        );
        let encoded = encoded_object_identifier(&text);
        assert!(
            encoded.is_some(),
            "expected {text:?} to name an identifier, got {encoded:02x?}"
        );
        let octets = encoded.map(|encoded| encoded.len()).unwrap_or_default();
        assert!(
            octets <= MAX_SUBIDENTIFIER_OCTETS,
            "expected the encoding to stay inside the octets this service reads, got {octets}"
        );
    }

    /// RULE: an encoding no identifier this service reads is written in is read back as none —
    /// one past the octets such a text can spell, and one left continuing.
    #[test]
    fn an_encoding_no_identifier_is_written_in_is_read_back_as_none() {
        // (case, the subidentifier octets, whether they name an identifier)
        let rows: &[(&str, Vec<u8>, bool)] = &[
            ("the shortest encoding", vec![0x2a, 0x03], true),
            (
                "the most octets this service reads",
                ::std::iter::repeat_n(CONTINUES | 0x01, MAX_SUBIDENTIFIER_OCTETS - 1)
                    .chain(::std::iter::once(0x01))
                    .collect(),
                true,
            ),
            (
                "one octet past them",
                ::std::iter::repeat_n(CONTINUES | 0x01, MAX_SUBIDENTIFIER_OCTETS)
                    .chain(::std::iter::once(0x01))
                    .collect(),
                false,
            ),
            ("no octets at all", Vec::new(), false),
            ("a subidentifier left continuing", vec![0x2a, 0x81], false),
        ];
        for (case, encoded, named) in rows {
            let read = dotted_object_identifier(encoded);
            assert_eq!(
                read.is_some(),
                *named,
                "case {case:?}: expected {encoded:02x?} to name an identifier: {named}, got \
                 {read:?}"
            );
        }
    }

    /// RULE: the maintained decoder that holds an identifier as a value of its own reads at
    /// least three arcs and no arc wider than a machine word, so a text outside that is named by
    /// its encoding alone.
    #[test]
    fn the_typed_decoder_holds_what_its_own_rules_admit() {
        // (case, the text, whether the typed decoder holds it)
        let rows: &[(&str, &str, bool)] = &[
            ("three arcs", "2.5.4.3", true),
            ("two arcs alone", "2.5", false),
            ("the shortest possible text", "0.0", false),
            ("an arc past 64 bits", UUID_ARC_IDENTIFIER, false),
        ];
        for (case, text, held) in rows {
            let parsed = parse_object_identifier(text);
            assert_eq!(
                parsed.is_some(),
                *held,
                "case {case:?}: expected the typed decoder to hold {text:?}: {held}, got \
                 {parsed:?}"
            );
            // Whatever that decoder does with it, the encoding is the identifier: a text it
            // holds encodes to exactly the bytes that decoder carries.
            if let Some(parsed) = parsed {
                assert_eq!(
                    encoded_object_identifier(text).as_deref(),
                    Some(parsed.as_bytes()),
                    "case {case:?}: expected one encoding of {text:?}"
                );
            }
        }
    }

    /// RULE: the encoding is the one X.690 section 8.19 defines — the first two arcs in one
    /// subidentifier, and every subidentifier base 128 with the leading bit set on all but its
    /// last byte.
    #[test]
    fn the_subidentifiers_are_the_base_128_encoding() {
        // (case, the text, the subidentifier bytes)
        let rows: &[(&str, &str, &[u8])] = &[
            ("one byte per arc", "1.2.3", &[0x2a, 0x03]),
            ("the largest one-byte subidentifier", "2.39", &[0x77]),
            ("a two-byte arc", "2.5.29.17", &[0x55, 0x1d, 0x11]),
            ("a three-byte arc", "1.2.840.113549", &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d]),
            (
                "the first two-byte subidentifier of an arc",
                "1.2.128",
                &[0x2a, 0x81, 0x00],
            ),
        ];
        for (case, text, expected) in rows {
            let encoded = encoded_subidentifiers(text);
            assert_eq!(
                encoded.as_deref(),
                Some(*expected),
                "case {case:?}: expected the subidentifiers {expected:02x?}, got {encoded:02x?}"
            );
        }
    }

    /// RULE: the subidentifiers a text encodes as and the text they are read back as are one
    /// identifier: every text the form admits round-trips through the DER it is carried in,
    /// whatever its arcs are worth.
    ///
    /// The rows differ along what the rule generalises over: the magnitude of the wide arc and
    /// where it sits.
    #[test]
    fn the_encoding_and_the_text_name_one_identifier() {
        // (case, the text)
        let rows: &[(&str, &str)] = &[
            ("a standard attribute type", "2.5.4.3"),
            ("an arc past 32 bits", "1.3.6.1.4.1.4294967296"),
            ("an arc past 64 bits", "2.25.18446744073709551616"),
            ("a 128-bit arc under the UUID arc", UUID_ARC_IDENTIFIER),
            ("a wide arc followed by another", "2.25.340282366920938463463374607431768211455.7"),
        ];
        for (case, text) in rows {
            let encoded = encoded_object_identifier(text);
            let read = encoded.as_deref().and_then(dotted_object_identifier);
            assert_eq!(
                read.as_deref(),
                Some(*text),
                "case {case:?}: expected the encoding of {text:?} to be read back as itself, got \
                 {read:?}"
            );
        }
    }
}
