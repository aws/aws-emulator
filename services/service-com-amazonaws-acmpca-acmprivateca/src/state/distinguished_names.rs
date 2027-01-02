// SPDX-License-Identifier: CC0-1.0

//! The X.500 distinguished name a subject states, as the DER a certificate carries it in.
//!
//! # The rule
//!
//! "The `Subject` must contain an X.500 distinguished name (DN). A DN is a sequence of relative
//! distinguished names (RDNs)" (`ASN1Subject`), and a subject states that sequence either
//! through the members the shape declares for the standard attribute types or through
//! `CustomAttributes`, "a sequence of one or more X.500 relative distinguished names (RDNs),
//! each of which consists of an object identifier (OID) and a value"
//! (`ASN1Subject$CustomAttributes`). Either way it is a complete name once it states one RDN, so
//! a subject whose only populated member is `CustomAttributes` is a complete name and is encoded
//! as one; what a subject may NOT do is state both kinds at once
//! ([`super::MIXED_SUBJECT_MESSAGE`]).
//!
//! The encoding is RFC 5280 section 4.1.2.4's: `RDNSequence ::= SEQUENCE OF
//! RelativeDistinguishedName`, each a `SET OF AttributeTypeAndValue`, each of those the
//! attribute's object identifier and its value. One RDN per attribute the subject states, in the
//! order [`super::subject_attributes`] reads the standard ones and the order the request
//! supplies the custom ones, each holding one attribute whose value is a `UTF8String`.
//!
//! # Why the name is built and read here rather than by the typed decoder
//!
//! An attribute TYPE is named by an object identifier, whose arcs are unbounded integers — the
//! arcs under the UUID arc are 128-bit values — so the name is written straight into the DER
//! item it is ([`super::object_identifiers`]) instead of through the maintained decoder that
//! holds an identifier in machine words: that decoder cannot hold such an arc, so a subject
//! naming one could be written through it neither here nor read back when the certification
//! request carrying it comes in again. Every document this service writes therefore carries its
//! names as the DER values they are ([`super::x509_documents`]), and this module is what writes
//! one, reads its attributes back, and renders it as text.
//!
//! A name the typed decoder CAN read is still handed back through it ([`typed_name`]) wherever
//! this model's own shapes are typed by it — a general name's directory name — and is rendered
//! by it, so nothing about the names this service wrote before changes.

use super::*;

use ::x509_cert::der::{Reader, SliceReader, Tagged};
use ::x509_cert::name::Name;

/// The subject as the DER `Name` a certificate, a certification request or a revocation list
/// carries ([the module docs](self)).
///
/// `None` when an attribute cannot be encoded — a `CustomAttribute` whose `ObjectIdentifier`
/// names no object identifier, or a value the DER string type refuses.
pub fn subject_name(subject: &ASN1Subject) -> Option<EncodedName> {
    let mut rdns: Vec<u8> = Vec::new();
    for (attribute, _, value) in super::subject_attributes(subject) {
        rdns.extend(relative_distinguished_name(attribute.as_bytes(), value)?);
    }
    for attribute in subject.custom_attributes.iter().flatten() {
        let custom = encoded_object_identifier(&attribute.object_identifier)?;
        rdns.extend(relative_distinguished_name(&custom, &attribute.value)?);
    }
    Any::new(DerTag::Sequence, rdns).ok()
}

/// One relative distinguished name: the `SET OF` holding the single attribute type and its
/// `UTF8String` value, as the DER of that set.
fn relative_distinguished_name(attribute: &[u8], value: &str) -> Option<Vec<u8>> {
    let mut pair = Any::new(DerTag::ObjectIdentifier, attribute).ok()?.to_der().ok()?;
    pair.extend(
        Any::new(DerTag::Utf8String, value.as_bytes())
            .ok()?
            .to_der()
            .ok()?,
    );
    let attribute_type_and_value = Any::new(DerTag::Sequence, pair).ok()?.to_der().ok()?;
    Any::new(DerTag::Set, attribute_type_and_value).ok()?.to_der().ok()
}

/// The attributes `name` carries, in the order it states them: each attribute type as the dotted
/// decimal of the object identifier naming it, with the value the attribute holds.
///
/// Empty for a value that is no name at all ([`reads_as_a_name`]), which is what a name this
/// service did not write is held to before it is read: the documents it reads names out of are
/// refused unless every attribute of theirs is one this reads ([`super::parse_x509_certificate`],
/// [`super::parse_certification_request`]).
pub fn name_attributes(name: &EncodedName) -> Vec<(String, String)> {
    read_attributes(name).unwrap_or_default()
}

/// Whether `name` is a name this service reads: a `SEQUENCE` of relative distinguished names, each
/// a `SET` of attribute pairs, each pair a `SEQUENCE` of an object identifier this service reads
/// and a value.
///
/// The question a presented document is held to, so nothing downstream has to treat a name as
/// partly read: a document carrying a name this answers `false` for is refused as malformed, which
/// is what such a document was answered with before this service carried its own names.
pub fn reads_as_a_name(name: &EncodedName) -> bool {
    read_attributes(name).is_some()
}

/// The walk itself: `None` wherever the bytes stop being a name.
///
/// Two levels of items, each read with the maintained reader and read PAST rather than into, so a
/// value nested to any depth costs one pass of the bytes it holds and nothing recurses on a depth
/// a caller chose. Every level is held to the TAG RFC 5280 section 4.1.2.4 gives it — the name a
/// `SEQUENCE`, each relative distinguished name a `SET`, each attribute a `SEQUENCE` whose first
/// field is an `OBJECT IDENTIFIER` — so a value merely shaped like a name is no name, exactly as
/// the typed decoder held one before this service carried its own.
fn read_attributes(name: &EncodedName) -> Option<Vec<(String, String)>> {
    let mut attributes: Vec<(String, String)> = Vec::new();
    for rdn in der_items(name, DerTag::Sequence)? {
        for pair in der_items(&rdn, DerTag::Set)? {
            attributes.push(attribute_type_and_value(&pair)?);
        }
    }
    Some(attributes)
}

/// One `AttributeTypeAndValue`: the dotted decimal of its type and the text of its value.
fn attribute_type_and_value(pair: &Any) -> Option<(String, String)> {
    let items = der_items(pair, DerTag::Sequence)?;
    let [attribute, value] = items.as_slice() else {
        return None;
    };
    if attribute.tag() != DerTag::ObjectIdentifier {
        return None;
    }
    Some((
        dotted_object_identifier(attribute.value())?,
        String::from_utf8_lossy(value.value()).into_owned(),
    ))
}

/// The DER items the CONTENT of `item` holds one after another, or `None` where `item` is not of
/// `tag` or where its bytes stop being readable — the one walk this module reads a name's nesting
/// with.
fn der_items(item: &Any, tag: DerTag) -> Option<Vec<Any>> {
    if item.tag() != tag {
        return None;
    }
    let mut reader = SliceReader::new(item.value()).ok()?;
    let mut items: Vec<Any> = Vec::new();
    while !reader.is_finished() {
        items.push(reader.decode::<Any>().ok()?);
    }
    Some(items)
}

/// `name` as the typed `Name` the maintained decoder holds, or `None` when it holds none for it
/// — a name one of whose attribute types names an arc past that decoder's width.
///
/// This model declares one member that is itself a name (a general name's directory name), and
/// it is typed by that decoder, so a name bound for one is handed over through here.
pub fn typed_name(name: &EncodedName) -> Option<Name> {
    Name::from_der(&name.to_der().ok()?).ok()
}

/// `name` as the text a report states it in: RFC 4514's rendering, which is what the typed
/// decoder writes for a name it holds, and the attributes it states — each type by the object
/// identifier naming it — for one it does not.
pub fn name_text(name: &EncodedName) -> String {
    match typed_name(name) {
        Some(typed) => typed.to_string(),
        None => name_attributes(name)
            .into_iter()
            .map(|(attribute, value)| format!("{attribute}={value}"))
            .collect::<Vec<String>>()
            .join(","),
    }
}

#[cfg(test)]
mod tests {
    //! The rule over the subjects a name is stated by, against the DER it becomes.

    use super::*;

    use crate::ops::types::CustomAttribute;

    /// A subject stating `CommonName` and nothing else.
    fn common_name(name: &str) -> ASN1Subject {
        ASN1Subject {
            common_name: Some(name.to_string()),
            ..Default::default()
        }
    }

    /// A subject stating `attributes` as its custom attributes and nothing else.
    fn custom(attributes: &[(&str, &str)]) -> ASN1Subject {
        ASN1Subject {
            custom_attributes: Some(
                attributes
                    .iter()
                    .map(|(identifier, value)| CustomAttribute {
                        object_identifier: (*identifier).to_string(),
                        value: (*value).to_string(),
                    })
                    .collect(),
            ),
            ..Default::default()
        }
    }

    /// One row of the table below: the case, the subject stated, and the attributes its name must
    /// carry. Named so the row type stays simple enough to read.
    type EncodedSubject = (&'static str, ASN1Subject, &'static [(&'static str, &'static str)]);

    /// RULE: a subject that states at least one relative distinguished name is a complete name,
    /// and the name carries exactly the attributes it states, in order — whatever arcs their
    /// types name.
    ///
    /// The rows differ along what the rule generalises over: which kind of attribute the subject
    /// states, how many, and the magnitude of a custom attribute's arcs (a standard type, a type
    /// past 32 bits and the 128-bit arc of a privately registered identifier).
    #[test]
    fn a_subject_is_encoded_as_the_attributes_it_states() {
        // (case, the subject, the attributes the name must carry)
        let rows: &[EncodedSubject] = &[
            (
                "one standard attribute",
                common_name("one.example.test"),
                &[("2.5.4.3", "one.example.test")],
            ),
            (
                "one custom attribute of a standard type",
                custom(&[("2.5.4.3", "custom.example.test")]),
                &[("2.5.4.3", "custom.example.test")],
            ),
            (
                "custom attributes in the order supplied",
                custom(&[("2.5.4.10", "An Organization"), ("2.5.4.3", "leaf")]),
                &[("2.5.4.10", "An Organization"), ("2.5.4.3", "leaf")],
            ),
            (
                "a custom attribute past a machine word",
                custom(&[("2.25.193442198623176124724948186584614102219", "private")]),
                &[("2.25.193442198623176124724948186584614102219", "private")],
            ),
            (
                "a private arc beside standard types",
                custom(&[
                    ("2.5.4.3", "mixed.example.test"),
                    ("1.3.6.1.4.1.4294967296", "wide"),
                    ("2.25.340282366920938463463374607431768211455", "widest"),
                ]),
                &[
                    ("2.5.4.3", "mixed.example.test"),
                    ("1.3.6.1.4.1.4294967296", "wide"),
                    ("2.25.340282366920938463463374607431768211455", "widest"),
                ],
            ),
        ];
        for (case, subject, expected) in rows {
            let name = subject_name(subject)
                .unwrap_or_else(|| panic!("case {case:?}: the subject states a name"));
            let carried = name_attributes(&name);
            let expected: Vec<(String, String)> = expected
                .iter()
                .map(|(attribute, value)| ((*attribute).to_string(), (*value).to_string()))
                .collect();
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the name to carry {expected:?}, got {carried:?}"
            );
        }
    }

    /// RULE: the name a subject is encoded as survives the DER it travels in — the document it
    /// is written into is read back carrying the same attributes.
    #[test]
    fn a_name_read_out_of_its_der_is_the_name_that_went_in() {
        let subject = custom(&[
            ("2.5.4.3", "round.example.test"),
            ("2.25.193442198623176124724948186584614102219", "private"),
        ]);
        let name = subject_name(&subject).expect("the subject states a name");
        let der = name.to_der().expect("the name encodes");
        let read = Any::from_der(&der).expect("the name decodes");
        assert_eq!(
            name_attributes(&read),
            name_attributes(&name),
            "expected the name read out of its DER to carry what went in"
        );
    }

    /// RULE: a subject stating no attribute at all states no name, and neither does one whose
    /// custom attribute names no object identifier.
    #[test]
    fn a_subject_that_states_no_attribute_states_no_name() {
        // (case, the subject, whether it states a name)
        let rows: &[(&str, ASN1Subject, bool)] = &[
            ("no attribute at all", ASN1Subject::default(), true),
            (
                "a custom attribute naming no identifier",
                custom(&[("2.5.4.3", "named"), ("not.an.identifier", "value")]),
                false,
            ),
            (
                "a custom attribute whose second arc is past the span",
                custom(&[("1.40.1", "value")]),
                false,
            ),
        ];
        for (case, subject, states) in rows {
            let name = subject_name(subject);
            assert_eq!(
                name.is_some(),
                *states,
                "case {case:?}: expected the subject to state a name: {states}, got {name:?}"
            );
        }
        // The empty subject states a name of no attributes, which is what the operations refuse
        // as a subject carrying no distinguished name at all ([`super::subject_is_empty`]).
        let empty = subject_name(&ASN1Subject::default()).expect("an empty sequence encodes");
        assert!(
            name_attributes(&empty).is_empty(),
            "expected the empty subject to carry no attribute, got {:?}",
            name_attributes(&empty)
        );
    }

    /// RULE: a name the typed decoder holds is handed back through it and rendered by it; one it
    /// does not hold is rendered from the attributes it states.
    #[test]
    fn a_name_is_rendered_as_the_decoder_that_holds_it_renders_one() {
        let standard = subject_name(&common_name("text.example.test")).expect("a name");
        assert!(
            typed_name(&standard).is_some(),
            "expected the typed decoder to hold a name of standard attribute types"
        );
        assert_eq!(
            name_text(&standard),
            "CN=text.example.test",
            "expected the typed decoder's own rendering"
        );

        let wide = subject_name(&custom(&[(
            "2.25.193442198623176124724948186584614102219",
            "private",
        )]))
        .expect("a name");
        assert!(
            typed_name(&wide).is_none(),
            "expected the typed decoder to hold no name of a 128-bit arc"
        );
        assert_eq!(
            name_text(&wide),
            "2.25.193442198623176124724948186584614102219=private",
            "expected the attributes the name states"
        );
    }

    /// RULE: a name this reads is read with the maintained DER reader and nothing is built from
    /// bytes it cannot read — a document that is not a name states no attribute, and never a
    /// panic, an unbounded read or a value invented for an item that was not there.
    ///
    /// The rows span what an ill-formed value can be: no bytes, a truncated item, an item whose
    /// declared length runs past what it was given, a value where a name's nesting is expected,
    /// an attribute pair of the wrong arity, a pair whose levels carry the wrong ASN.1 tags, and a
    /// name far deeper than any request can state — the walk is two levels of items, reading PAST
    /// each one rather than into it, so a document nested to any depth costs one pass of the bytes
    /// it holds.
    #[test]
    fn bytes_that_are_no_name_state_no_attribute() {
        // (case, the bytes the value carries, the tag it carries them under)
        let rows: &[(&str, Vec<u8>)] = &[
            ("no bytes at all", Vec::new()),
            ("a truncated item", vec![0x31]),
            ("an item longer than its bytes", vec![0x31, 0x7f, 0x06]),
            ("text where a relative distinguished name belongs", vec![
                0x0c, 0x02, b'h', b'i',
            ]),
            (
                "an attribute pair of one field",
                // SET { SEQUENCE { OID 2.5.4.3 } }: no value beside the type.
                vec![0x31, 0x07, 0x30, 0x05, 0x06, 0x03, 0x55, 0x04, 0x03],
            ),
            (
                "an attribute type that is not an object identifier",
                // SET { SEQUENCE { Utf8String "UP", Utf8String "v" } }: shaped like a pair, with
                // a type field of the wrong ASN.1 tag.
                vec![
                    0x31, 0x0b, 0x30, 0x09, 0x0c, 0x02, b'U', b'P', 0x0c, 0x01, b'v',
                ],
            ),
            (
                "a relative distinguished name that is not a set",
                // SEQUENCE { SEQUENCE { OID 2.5.4.3, Utf8String "v" } }.
                vec![
                    0x30, 0x0a, 0x30, 0x08, 0x06, 0x03, 0x55, 0x04, 0x03, 0x0c, 0x01, b'v',
                ],
            ),
            (
                "a name nested far past any request",
                ::std::iter::repeat_n(0x31_u8, 64)
                    .chain(::std::iter::repeat_n(0x00_u8, 64))
                    .collect(),
            ),
        ];
        for (case, bytes) in rows {
            let Ok(name) = Any::new(DerTag::Sequence, bytes.clone()) else {
                panic!("case {case:?}: the case's own bytes form an item");
            };
            let attributes = name_attributes(&name);
            assert!(
                attributes.is_empty(),
                "case {case:?}: expected no attribute to be read, got {attributes:?}"
            );
            assert!(
                !reads_as_a_name(&name) || bytes.is_empty(),
                "case {case:?}: expected the value to be no name this service reads"
            );
            assert!(
                name_text(&name).is_empty(),
                "case {case:?}: expected no text to be rendered, got {:?}",
                name_text(&name)
            );
        }
    }
}
