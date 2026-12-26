// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SHAPE of the synchronous inference answers: `DetectPHI`,
//! `InferICD10CM`, `InferRxNorm` and `InferSNOMEDCT`.
//!
//! The rules under test are the ones that hold across all four operations rather than
//! inside any one of them:
//!
//! * every `Id` of one response numbers a span of the document: the ids are unique
//!   within the response, shared by entities and their attributes, counted from 1 and
//!   rising with the offsets of the spans they number;
//! * a mention is segmented at the concept's NAME: a subtype qualifier written in front
//!   of it is reported as that entity's own `QUALITY` attribute, linked to the concepts
//!   the qualifier names in its own right, and the entity keeps the concepts of the whole
//!   written form;
//! * a SNOMED CT concept's `Description` is the ontology's fully specified name — the
//!   term followed by its semantic tag in parentheses;
//! * every PHI mention an identifier class licenses is reported, a named organization
//!   included, and each one's `Score` is read off that detection rather than fixed per
//!   class;
//! * a measured amount beside a medication is the amount ordered unless the sig also
//!   counts the dose units, in which case the amount is the strength of each of them;
//! * a cue that places a mention in time reaches the mention it introduces and no
//!   further;
//! * the clinical vocabulary this service reads is ONE vocabulary: a condition is
//!   detected by every written form a record writes it with — the spelled-out name, the
//!   abbreviation, the synonym — and by every operation that reports a medical condition,
//!   and a body site written beside a mention is that mention's `SYSTEM_ORGAN_SITE`
//!   attribute in every pass whose model names that attribute type;
//! * every offset of every reported span counts the characters of the submitted text in
//!   UTF-16 code units, so slicing the text's UTF-16 encoding between a span's offsets
//!   reproduces its `Text`.
//!
//! Each table spans a CLASS of input — several written forms, several ontologies, both
//! polarities of each rule — rather than one document, so a handler that answered for one
//! note fails here. Every request goes over the wire the service actually speaks
//! (awsJson1_1, `POST /` with `X-Amz-Target: ComprehendMedical_20181030.<Operation>`).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix from the service's wire protocol.
const TARGET_PREFIX: &str = "ComprehendMedical_20181030";

/// The semantic tags a SNOMED CT fully specified name can end with, as the release writes
/// them. Source: the semantic tags of the SNOMED CT hierarchies this service's concept
/// tables draw on (disorder, finding, situation, body structure, observable entity,
/// procedure, regime/therapy, substance, qualifier value) — "situation" is the tag of the
/// situation-with-explicit-context hierarchy a recorded history of a condition lives in.
const SEMANTIC_TAGS: &[&str] = &[
    "disorder",
    "finding",
    "situation",
    "body structure",
    "observable entity",
    "procedure",
    "regime/therapy",
    "substance",
    "qualifier value",
];

/// A router carrying only this service, over its own engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_comprehendmedical_comprehendmedical_20181030::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// Call `operation` with `text` and return the parsed JSON answer, asserting it succeeded.
async fn infer(router: &MultiServiceRouter, operation: &str, text: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(bytes::Bytes::from(
            serde_json::to_vec(&json!({"Text": text})).expect("serialize the request body"),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answer: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {operation} {text:?}: expected 200, got {status} {answer}"
    );
    answer
}

/// The entities of an answer.
fn entities(case: &str, answer: &Value) -> Vec<Value> {
    answer["Entities"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: an answer carries an Entities list, got {answer}"))
}

/// The attributes of an entity.
fn attributes(entity: &Value) -> Vec<Value> {
    entity["Attributes"].as_array().cloned().unwrap_or_default()
}

/// The entity of `answer` written as `mention`.
fn mention_entity(case: &str, answer: &Value, mention: &str) -> Value {
    entities(case, answer)
        .into_iter()
        .find(|entity| entity["Text"].as_str() == Some(mention))
        .unwrap_or_else(|| panic!("case {case:?}: expected the mention {mention:?}, got {answer}"))
}

/// The characters `begin..end` of `text`, which is what a reported offset pair delimits:
/// both modelled offset members are 0-based character offsets, and a character of this
/// service's offsets is a UTF-16 code unit, so a character outside the Basic Multilingual
/// Plane advances an offset by two.
fn by_characters(text: &str, begin: usize, end: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let begin = begin.min(units.len());
    let end = end.clamp(begin, units.len());
    String::from_utf16_lossy(units.get(begin..end).unwrap_or_default())
}

/// The offsets of `span` delimit exactly the `Text` it reports.
fn assert_offsets_delimit_text(case: &str, text: &str, span: &Value) {
    let reported = span["Text"].as_str().unwrap_or_default();
    let begin = span["BeginOffset"].as_u64().unwrap_or_default() as usize;
    let end = span["EndOffset"].as_u64().unwrap_or_default() as usize;
    let written = by_characters(text, begin, end);
    assert_eq!(
        written, reported,
        "case {case:?}: the offsets {begin}..{end} must delimit the reported text, got \
         {written:?} for {reported:?} in {span}"
    );
}

/// The names of a span's traits.
fn trait_names(span: &Value) -> Vec<String> {
    span["Traits"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| entry["Name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The trait of `span` named `name`.
fn named_trait(case: &str, span: &Value, name: &str) -> Value {
    span["Traits"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|entry| entry["Name"].as_str() == Some(name))
        .unwrap_or_else(|| panic!("case {case:?}: expected the trait {name:?}, got {span}"))
}

/// One trait-confidence row: the operation, the text, the mention, and the trait the
/// mention's own written form licenses.
type TraitRow = (&'static str, &'static str, &'static str, &'static str);

/// A trait's `Score` reports the recognition of the TRAIT, not the detection it was read
/// off: a trait a mention's own written form licenses is reported BELOW that mention's own
/// confidence and never as a copy of it, and the ordering of the detections survives in
/// the traits read off them.
///
/// The two confidences answer different questions — a trait's is "the level of confidence
/// that the segment of text is correctly recognized as a trait", an entity's "the level of
/// confidence ... in the accuracy of the detection" — and the trait is the further claim of
/// the two, since the segment has to be a mention AND the kind of thing the trait names. A
/// handler that reports the entity's confidence for its trait leaves a client thresholding
/// on the trait reading the entity's number.
///
/// The rows span what the rule generalises over: both ontology-linking operations, all
/// three traits a bare mention licenses (`DIAGNOSIS`, `SIGN`, `SYMPTOM`), written forms of
/// one, two, three and four tokens, and a mention whose form carries a subtype qualifier
/// the pass splits off — so a handler that copied the detection's confidence into the
/// trait, or that fixed the trait at a constant of its own, fails here.
#[tokio::test]
async fn a_trait_confidence_is_read_off_the_trait_not_copied_from_the_detection() {
    let router = router();
    let rows: &[TraitRow] = &[
        (
            "InferICD10CM",
            "Patient has type 2 diabetes mellitus.",
            "diabetes mellitus",
            "DIAGNOSIS",
        ),
        ("InferICD10CM", "Known hypertension.", "hypertension", "DIAGNOSIS"),
        (
            "InferICD10CM",
            "Reports shortness of breath.",
            "shortness of breath",
            "SYMPTOM",
        ),
        ("InferICD10CM", "Reports a cough.", "cough", "SYMPTOM"),
        ("InferICD10CM", "Exam: wheezing.", "wheezing", "SIGN"),
        (
            "InferSNOMEDCT",
            "Patient has type 2 diabetes mellitus.",
            "diabetes mellitus",
            "DIAGNOSIS",
        ),
        (
            "InferSNOMEDCT",
            "Known hypertension.",
            "hypertension",
            "DIAGNOSIS",
        ),
        (
            "InferSNOMEDCT",
            "Reports shortness of breath.",
            "shortness of breath",
            "SYMPTOM",
        ),
        ("InferSNOMEDCT", "Reports a cough.", "cough", "SYMPTOM"),
        ("InferSNOMEDCT", "Exam: wheezing.", "wheezing", "SIGN"),
    ];

    // Per operation, the confidence of each detection beside the confidence of the trait
    // read off it, so the ordering of the two can be compared across the rows below.
    let mut ranked: Vec<(&str, &str, f64, f64)> = Vec::new();
    for (operation, text, mention, name) in rows {
        let case = format!("{operation} {text:?} {mention:?}");
        let answer = infer(&router, operation, text).await;
        let entity = mention_entity(&case, &answer, mention);
        let detection = entity["Score"].as_f64().unwrap_or_default();
        let carried = named_trait(&case, &entity, name);
        let recognized = carried["Score"].as_f64().unwrap_or_default();
        assert!(
            detection > 0.0 && detection < 1.0,
            "case {case:?}: a detection reports a confidence in (0, 1), got {detection} \
             in {entity}"
        );
        assert!(
            recognized > 0.0 && recognized < detection,
            "case {case:?}: the trait {name:?} is a further recognition of the same \
             characters, so it is reported above 0 and below the detection's own \
             {detection}, got {recognized} in {entity}"
        );
        ranked.push((operation, mention, detection, recognized));
    }

    // The trait confidences rank the detections the way the detections themselves do: a
    // more fully written mention is the more confident detection AND carries the more
    // confident trait, so the rule above lowers a confidence without reordering anything.
    for (operation, mention, detection, recognized) in &ranked {
        for (other_operation, other_mention, other_detection, other_recognized) in &ranked {
            if operation != other_operation || detection <= other_detection {
                continue;
            }
            assert!(
                recognized > other_recognized,
                "case {operation} {mention:?} against {other_mention:?}: {mention:?} is the \
                 more confident detection ({detection} against {other_detection}), so its \
                 trait is the more confident trait, got {recognized} against \
                 {other_recognized}"
            );
        }
    }
}

/// A note that names a PHI mention, two conditions with a subtype qualifier, a
/// prescription and a procedure, so each of the four operations has entities AND
/// attributes to number.
const SHARED_NOTE: &str = "Patient is a 62-year-old male with a history of type 2 diabetes \
                           mellitus and severe hypertension, seen at Boston General Hospital \
                           on 03/14/2024. He takes metformin 500 mg orally twice daily. \
                           Reach him on 617-555-0199.";

/// Every `Id` of one response numbers a span of the document: the ids are unique within
/// the response and rise with the offsets of the spans they number, entities and their
/// attributes sharing the one sequence, as the modelled `Id` members document.
///
/// The rows are all four synchronous operations, so an operation that restarted the
/// sequence per entity — or numbered from 0 — fails here.
#[tokio::test]
async fn every_id_of_one_response_numbers_the_spans_in_the_order_they_are_written() {
    let router = router();
    for operation in ["DetectPHI", "InferICD10CM", "InferRxNorm", "InferSNOMEDCT"] {
        let answer = infer(&router, operation, SHARED_NOTE).await;
        let found = entities(operation, &answer);
        assert!(
            !found.is_empty(),
            "case {operation}: the note names entities of every one of these \
             operations, got {answer}"
        );
        let mut spans: Vec<(i64, i64)> = Vec::new();
        for entity in &found {
            spans.push((
                entity["BeginOffset"].as_i64().unwrap_or_default(),
                entity["Id"].as_i64().unwrap_or_default(),
            ));
            for attribute in attributes(entity) {
                spans.push((
                    attribute["BeginOffset"].as_i64().unwrap_or_default(),
                    attribute["Id"].as_i64().unwrap_or_default(),
                ));
            }
        }
        spans.sort_unstable();
        let ids: Vec<i64> = spans.iter().map(|(_, id)| *id).collect();
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(),
            ids.len(),
            "case {operation}: every Id of one response is unique, got {ids:?} in {answer}"
        );
        assert!(
            ids.first().is_some_and(|first| *first >= 1),
            "case {operation}: the sequence is counted from 1, got {ids:?} in {answer}"
        );
        assert!(
            ids.windows(2).all(|pair| pair[0] < pair[1]),
            "case {operation}: the Ids must rise with the offsets of the spans they \
             number, got {spans:?} in {answer}"
        );
    }
}

/// One qualifier row: the text, the entity the condition NAME is reported as, the
/// qualifier reported as its `QUALITY` attribute (or `None` where the form carries none),
/// and the concept code the whole written form still links to in each ontology.
type QualifierRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
    &'static str,
);

/// A subtype qualifier written in front of a condition is reported as that entity's own
/// `QUALITY` attribute, the entity spanning only the condition NAME — and the entity
/// still links to the concepts the WHOLE written form names, because the qualifier is
/// what tells the subtype's codes from the unspecified ones.
///
/// The rows span the digit and the roman-numeral spellings of a subtype, a qualifier on a
/// one-word and on a two-word condition name, and a written form carrying no qualifier at
/// all (which must report no `QUALITY` attribute).
#[tokio::test]
async fn a_subtype_qualifier_is_the_quality_attribute_of_the_condition_name() {
    let router = router();
    // (text, the entity as written, the qualifier as written, the ICD-10-CM code, the
    // SNOMED CT code)
    let cases: Vec<QualifierRow> = vec![
        (
            "Patient has type 2 diabetes mellitus.",
            "diabetes mellitus",
            Some("type 2"),
            "E11.9",
            "44054006",
        ),
        (
            "Known type 1 diabetes.",
            "diabetes",
            Some("type 1"),
            "E10.9",
            "46635009",
        ),
        (
            "Assessment: Type II diabetes.",
            "diabetes",
            Some("Type II"),
            "E11.9",
            "44054006",
        ),
        (
            "Patient has diabetes mellitus.",
            "diabetes mellitus",
            None,
            "E11.9",
            "73211009",
        ),
    ];

    for (text, mention, qualifier, icd10cm, snomedct) in cases {
        for (operation, concepts_member, code) in [
            ("InferICD10CM", "ICD10CMConcepts", icd10cm),
            ("InferSNOMEDCT", "SNOMEDCTConcepts", snomedct),
        ] {
            let case = format!("{operation} {text}");
            let answer = infer(&router, operation, text).await;
            let entity = mention_entity(&case, &answer, mention);
            assert_offsets_delimit_text(&case, text, &entity);
            assert_eq!(
                entity["Type"].as_str(),
                Some("DX_NAME"),
                "case {case:?}: the condition name is typed DX_NAME, got {entity}"
            );
            assert_eq!(
                entity[concepts_member][0]["Code"].as_str(),
                Some(code),
                "case {case:?}: the whole written form names {code} first, got {entity}"
            );
            let quality: Vec<Value> = attributes(&entity)
                .into_iter()
                .filter(|attribute| attribute["Type"].as_str() == Some("QUALITY"))
                .collect();
            match qualifier {
                Some(written) => {
                    assert_eq!(
                        quality.len(),
                        1,
                        "case {case:?}: expected exactly the qualifier as a QUALITY \
                         attribute, got {entity}"
                    );
                    assert_eq!(
                        quality[0]["Text"].as_str(),
                        Some(written),
                        "case {case:?}: expected the QUALITY attribute {written:?}, got \
                         {entity}"
                    );
                    assert_offsets_delimit_text(&case, text, &quality[0]);
                    let relationship = quality[0]["RelationshipScore"].as_f64().unwrap_or_default();
                    assert!(
                        relationship > 0.0 && relationship <= 1.0,
                        "case {case:?}: RelationshipScore must be in (0, 1], got \
                         {relationship} in {entity}"
                    );
                }
                None => assert!(
                    quality.is_empty(),
                    "case {case:?}: nothing qualifies this mention, got {entity}"
                ),
            }
        }
    }
}

/// A SNOMED CT attribute carries the concepts it is itself linked to, ranked by
/// likelihood: a qualifier is a concept of the ontology in its own right, which is how a
/// client codes it separately from the condition it qualifies.
///
/// The rows are the subtype spellings the qualifier table holds, including the
/// roman-numeral ones.
#[tokio::test]
async fn a_snomedct_attribute_carries_its_own_ranked_concepts() {
    let router = router();
    // (text, the qualifier as written, the qualifier-value concept it names)
    let cases: Vec<(&str, &str, &str)> = vec![
        ("Patient has type 2 diabetes mellitus.", "type 2", "258195006"),
        ("Known type 1 diabetes.", "type 1", "258194007"),
        ("Assessment: Type II diabetes.", "Type II", "258195006"),
        ("History of Type I diabetes mellitus.", "Type I", "258194007"),
    ];
    for (text, written, code) in cases {
        let answer = infer(&router, "InferSNOMEDCT", text).await;
        let found = entities(text, &answer);
        let attribute = found
            .iter()
            .flat_map(attributes)
            .find(|attribute| attribute["Text"].as_str() == Some(written))
            .unwrap_or_else(|| {
                panic!("case {text:?}: expected the attribute {written:?}, got {answer}")
            });
        let concepts = attribute["SNOMEDCTConcepts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !concepts.is_empty() && concepts.len() <= 5,
            "case {text:?}: an attribute the lexicon placed carries between 1 and 5 \
             concepts, got {attribute}"
        );
        assert_eq!(
            concepts[0]["Code"].as_str(),
            Some(code),
            "case {text:?}: expected the qualifier-value concept {code}, got {attribute}"
        );
        let mut previous = f64::INFINITY;
        for concept in &concepts {
            let score = concept["Score"].as_f64().unwrap_or_default();
            assert!(
                score > 0.0 && score < previous,
                "case {text:?}: attribute concept scores must descend, got {score} after \
                 {previous} in {attribute}"
            );
            previous = score;
        }
    }
}

/// Every SNOMED CT `Description` is the ontology's FULLY SPECIFIED NAME: the concept's
/// term followed by its semantic tag in parentheses, which is the string a terminology
/// release carries — so a client joining the answer against a release matches a row.
///
/// The texts span every modelled category (a condition, a body structure, a test, a
/// procedure, a treatment) and both levels concepts are reported at (entities and their
/// attributes).
#[tokio::test]
async fn every_snomedct_description_is_a_fully_specified_name() {
    let router = router();
    let cases = [
        "Patient has type 2 diabetes mellitus and hypertension.",
        "Severe left chest pain with wheezing.",
        "Hemoglobin A1c 9.2 percent and a complete blood count were ordered.",
        "Prior appendectomy and a colonoscopy.",
        "Started on dialysis and physical therapy.",
        "Chest x-ray of the lung showed pneumonia.",
    ];
    for text in cases {
        let answer = infer(&router, "InferSNOMEDCT", text).await;
        let found = entities(text, &answer);
        assert!(
            !found.is_empty(),
            "case {text:?}: the text names clinical concepts, got {answer}"
        );
        let mut seen = 0usize;
        for entity in &found {
            let mut lists = vec![entity["SNOMEDCTConcepts"].clone()];
            lists.extend(
                attributes(entity)
                    .iter()
                    .map(|attribute| attribute["SNOMEDCTConcepts"].clone()),
            );
            for list in lists {
                for concept in list.as_array().cloned().unwrap_or_default() {
                    let description = concept["Description"].as_str().unwrap_or_default();
                    let tag = description
                        .rsplit_once(" (")
                        .and_then(|(_, tail)| tail.strip_suffix(')'))
                        .unwrap_or_default();
                    assert!(
                        SEMANTIC_TAGS.contains(&tag),
                        "case {text:?}: {description:?} must end with a SNOMED CT semantic \
                         tag in parentheses, got the tag {tag:?}"
                    );
                    assert!(
                        description.len() > tag.len() + 3,
                        "case {text:?}: a fully specified name carries a term before its \
                         tag, got {description:?}"
                    );
                    seen += 1;
                }
            }
        }
        assert!(
            seen > 0,
            "case {text:?}: the answer links its mentions to concepts, got {answer}"
        );
    }
}

/// A named organization is protected health information: the facility a note names is a
/// location identifier of the document, which is the identifier class the modelled
/// `ADDRESS` sub-type reports, so it is reported wherever it is written.
///
/// The rows span several organization designators and both a two-word and a longer
/// proper name; the negative rows are the designator written as the common noun it also
/// is, which names no organization.
#[tokio::test]
async fn a_named_organization_is_reported_as_protected_health_information() {
    let router = router();
    // (text, the organization as written, or None where the text names none)
    let cases: Vec<(&str, Option<&str>)> = vec![
        (
            "Admitted to Boston General Hospital overnight.",
            Some("Boston General Hospital"),
        ),
        (
            "Follow up at the Cedar Valley Medical Center.",
            Some("Cedar Valley Medical Center"),
        ),
        (
            "Seen in the Riverside Infirmary.",
            Some("Riverside Infirmary"),
        ),
        (
            "Specimen sent to Northside Laboratories.",
            Some("Northside Laboratories"),
        ),
        (
            "He teaches at Fairview College.",
            Some("Fairview College"),
        ),
        ("Hospital course was uneventful.", None),
        ("Discharged from the clinic in good condition.", None),
    ];
    for (text, organization) in cases {
        let answer = infer(&router, "DetectPHI", text).await;
        let found = entities(text, &answer);
        let addresses: Vec<&Value> = found
            .iter()
            .filter(|entity| entity["Type"].as_str() == Some("ADDRESS"))
            .collect();
        match organization {
            Some(written) => {
                let entity = addresses
                    .iter()
                    .find(|entity| entity["Text"].as_str() == Some(written))
                    .unwrap_or_else(|| {
                        panic!("case {text:?}: expected the organization {written:?}, got {answer}")
                    });
                assert_eq!(
                    entity["Category"].as_str(),
                    Some("PROTECTED_HEALTH_INFORMATION"),
                    "case {text:?}: a PHI entity is in the PHI category, got {entity}"
                );
                assert_offsets_delimit_text(text, text, entity);
            }
            None => assert!(
                addresses.is_empty(),
                "case {text:?}: the designator here names no organization, got {answer}"
            ),
        }
    }
}

/// A PHI `Score` is read off the detection it reports rather than fixed per identifier
/// class: two mentions established the same way but written out to different extents are
/// reported with different confidences, and every confidence stays in (0, 1).
#[tokio::test]
async fn a_phi_confidence_is_read_off_the_detection() {
    let router = router();
    // (text, the two mentions of ONE identifier class whose written forms differ)
    let cases: Vec<(&str, &str, &str)> = vec![
        (
            "Call him on 617-555-0199 or on +1 617-555-0188.",
            "617-555-0199",
            "+1 617-555-0188",
        ),
        (
            "Seen at Fairview Clinic and at the Cedar Valley Medical Center.",
            "Fairview Clinic",
            "Cedar Valley Medical Center",
        ),
    ];
    for (text, shorter, longer) in cases {
        let answer = infer(&router, "DetectPHI", text).await;
        let short_score = mention_entity(text, &answer, shorter)["Score"]
            .as_f64()
            .unwrap_or_default();
        let long_score = mention_entity(text, &answer, longer)["Score"]
            .as_f64()
            .unwrap_or_default();
        assert!(
            long_score > short_score,
            "case {text:?}: the more fully written mention carries more confidence, got \
             {long_score} for {longer:?} against {short_score} for {shorter:?}"
        );
        for entity in entities(text, &answer) {
            let score = entity["Score"].as_f64().unwrap_or_default();
            assert!(
                score > 0.0 && score < 1.0,
                "case {text:?}: a confidence is in (0, 1), got {score} in {entity}"
            );
        }
    }
}

/// One sig row: the text, the medication, and the attribute type each part of the
/// prescription must be reported with.
type SigRow = (&'static str, &'static str, Vec<(&'static str, &'static str)>);

/// A measured amount written beside a medication is the amount of medication ORDERED —
/// the modelled `DOSAGE` — unless the same prescription also counts the dose units, in
/// which case the amount is how much active ingredient each of those units holds, the
/// modelled `STRENGTH`. An amount measured per a unit of volume or mass is a strength
/// too; one measured per a unit of TIME is the `RATE` it is given at.
///
/// The rows span all four of those cases and both the spaced and the joined way an amount
/// is written.
#[tokio::test]
async fn a_measured_amount_is_the_dose_ordered_unless_the_sig_counts_dose_units() {
    let router = router();
    let cases: Vec<SigRow> = vec![
        (
            "Metformin 500 mg orally twice daily.",
            "Metformin",
            vec![("DOSAGE", "500 mg")],
        ),
        (
            "Lisinopril 10mg daily.",
            "Lisinopril",
            vec![("DOSAGE", "10mg")],
        ),
        (
            "Take 2 tablets of Tylenol 325 mg every 6 hours.",
            "Tylenol",
            vec![("DOSAGE", "2 tablets"), ("STRENGTH", "325 mg")],
        ),
        (
            "Vancomycin 15 mg/kg IV every 12 hours.",
            "Vancomycin",
            vec![("STRENGTH", "15 mg/kg")],
        ),
        (
            "Heparin drip at 1000 units/hr IV.",
            "Heparin",
            vec![("RATE", "1000 units/hr")],
        ),
    ];
    for (text, mention, expected) in cases {
        let answer = infer(&router, "InferRxNorm", text).await;
        let entity = mention_entity(text, &answer, mention);
        for (attribute_type, written) in expected {
            let attribute = attributes(&entity)
                .into_iter()
                .find(|attribute| attribute["Text"].as_str() == Some(written))
                .unwrap_or_else(|| {
                    panic!("case {text:?}: expected the part {written:?}, got {entity}")
                });
            assert_eq!(
                attribute["Type"].as_str(),
                Some(attribute_type),
                "case {text:?}: {written:?} is reported as {attribute_type}, got {attribute}"
            );
            assert_offsets_delimit_text(text, text, &attribute);
        }
    }
}

/// A cue that places a mention in TIME reaches the mention it introduces and no further:
/// "history of" says when the mention it introduces was recorded, so a mention written
/// past other content in the same clause is not placed in the past by it.
///
/// The rows span both ontologies that model such a trait, both cues (the patient's
/// history and the future) and both polarities of the government rule.
#[tokio::test]
async fn a_time_cue_scopes_only_the_mention_it_introduces() {
    let router = router();
    // (operation, text, the mention, the trait the cue licenses on it, if any)
    let cases: Vec<(&str, &str, &str, Option<&str>)> = vec![
        (
            "InferSNOMEDCT",
            "History of myocardial infarction.",
            "myocardial infarction",
            Some("PAST_HISTORY"),
        ),
        (
            "InferSNOMEDCT",
            "Prior appendectomy.",
            "appendectomy",
            Some("PAST_HISTORY"),
        ),
        // The qualifier of the condition stands between the cue and the condition name,
        // so the cue introduces the qualifier and not the name.
        (
            "InferSNOMEDCT",
            "Patient with a history of type 2 diabetes mellitus.",
            "diabetes mellitus",
            None,
        ),
        (
            "InferSNOMEDCT",
            "History of pneumonia and asthma.",
            "asthma",
            None,
        ),
        (
            "InferSNOMEDCT",
            "Scheduled for a colonoscopy.",
            "colonoscopy",
            Some("FUTURE"),
        ),
        (
            "InferRxNorm",
            "History of warfarin therapy.",
            "warfarin",
            Some("PAST_HISTORY"),
        ),
        (
            "InferRxNorm",
            "History of aspirin and warfarin.",
            "warfarin",
            None,
        ),
    ];
    for (operation, text, mention, expected) in cases {
        let case = format!("{operation} {text}");
        let answer = infer(&router, operation, text).await;
        let entity = mention_entity(&case, &answer, mention);
        let names = trait_names(&entity);
        for licensed in ["PAST_HISTORY", "FUTURE"] {
            let wanted = expected == Some(licensed);
            assert_eq!(
                names.contains(&licensed.to_string()),
                wanted,
                "case {case:?}: the trait {licensed} must be {}, got {names:?}",
                if wanted { "reported" } else { "absent" }
            );
        }
    }
}

/// The member an operation reports its ontology candidates under, as the model names it.
fn concept_member(operation: &str) -> &'static str {
    match operation {
        "InferICD10CM" => "ICD10CMConcepts",
        _ => "SNOMEDCTConcepts",
    }
}

/// The `Code` of every concept of `span`'s list under `member`.
fn concept_codes(span: &Value, member: &str) -> Vec<String> {
    span[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|concept| concept["Code"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The attribute of `answer` written exactly as `written`, wherever it is reported.
fn written_attribute(case: &str, answer: &Value, written: &str) -> Value {
    entities(case, answer)
        .into_iter()
        .flat_map(|entity| attributes(&entity))
        .find(|attribute| attribute["Text"].as_str() == Some(written))
        .unwrap_or_else(|| panic!("case {case:?}: expected the attribute {written:?}, got {answer}"))
}

/// The two operations that link a clinical mention to an ontology, which read the one
/// clinical vocabulary this service holds.
const LINKING_OPERATIONS: &[&str] = &["InferICD10CM", "InferSNOMEDCT"];

/// RULE: a condition is detected by the written form the RECORD uses — the spelled-out
/// name, the abbreviation a note writes it with, or the clinical synonym — and the
/// conditions the service reads are one vocabulary, so a mention is detected by every
/// operation that reports a medical condition, whichever ontology the caller links it to.
///
/// A form read by one pass and not the other leaves the caller of the other operation with
/// no code at all for a condition the note states: the entity is simply absent from its
/// answer, which a completeness check downstream cannot tell from a note that never
/// mentioned the condition.
///
/// The rows span what the rule generalises over: the form (an initialism, a lowercase
/// abbreviation, a multi-word spelled-out name, a one-word synonym, a hyphenated form),
/// the base trait a bare mention licenses (`DIAGNOSIS` and `SYMPTOM`), seven body systems,
/// and both polarities — the last row writes no condition at all, so a pass that answered
/// by reporting something for every note fails here.
#[tokio::test]
async fn a_condition_is_detected_by_every_written_form_a_record_writes_it_with() {
    let router = router();
    // (the note, the mention as the note writes it, or "" for a note naming no condition)
    let rows: &[(&str, &str)] = &[
        ("Assessment: CKD, stable.", "CKD"),
        ("History of CAD.", "CAD"),
        ("Admitted with DKA.", "DKA"),
        ("Known T1DM.", "T1DM"),
        ("Rhythm shows AFib.", "AFib"),
        ("Suffered a CVA.", "CVA"),
        (
            "Diagnosed with cerebrovascular accident.",
            "cerebrovascular accident",
        ),
        ("Positive for the flu.", "flu"),
        ("Reports SOB on exertion.", "SOB"),
        ("Pyrexia reported.", "Pyrexia"),
        ("Emesis after meals.", "Emesis"),
        ("Complains of acid reflux.", "acid reflux"),
        (
            "Treated for gastroesophageal reflux disease.",
            "gastroesophageal reflux disease",
        ),
        ("Reports pain in the ankle.", "pain"),
        ("Diagnosed with COVID-19.", "COVID-19"),
        ("Patient brought the discharge paperwork.", ""),
    ];

    for (text, mention) in rows {
        let mut reported_span: Option<(u64, u64)> = None;
        for operation in LINKING_OPERATIONS {
            let case = format!("{operation} {text:?} {mention:?}");
            let answer = infer(&router, operation, text).await;
            if mention.is_empty() {
                let conditions: Vec<Value> = entities(&case, &answer)
                    .into_iter()
                    .filter(|entity| entity["Category"].as_str() == Some("MEDICAL_CONDITION"))
                    .collect();
                assert!(
                    conditions.is_empty(),
                    "case {case:?}: a note naming no condition reports none, got \
                     {conditions:?}"
                );
                continue;
            }
            let entity = mention_entity(&case, &answer, mention);
            assert_offsets_delimit_text(&case, text, &entity);
            // The modelled category and type of a condition mention:
            // `ICD10CMEntityCategory`/`SNOMEDCTEntityCategory` MEDICAL_CONDITION and
            // `ICD10CMEntityType`/`SNOMEDCTEntityType` DX_NAME.
            assert_eq!(
                (
                    entity["Category"].as_str(),
                    entity["Type"].as_str()
                ),
                (Some("MEDICAL_CONDITION"), Some("DX_NAME")),
                "case {case:?}: a condition mention is a MEDICAL_CONDITION DX_NAME, got {entity}"
            );
            // The written form names the condition, so the pass links it to the candidates
            // of that condition in its own ontology rather than reporting a bare span.
            let codes = concept_codes(&entity, concept_member(operation));
            assert!(
                !codes.is_empty(),
                "case {case:?}: the mention is linked to the candidates of its condition, \
                 got {entity}"
            );
            // A bare mention licenses the trait its own written form carries.
            assert!(
                !trait_names(&entity).is_empty(),
                "case {case:?}: a condition mention carries the trait its form licenses, \
                 got {entity}"
            );
            // One vocabulary, so both passes place the SAME stretch of text.
            let span = (
                entity["BeginOffset"].as_u64().unwrap_or_default(),
                entity["EndOffset"].as_u64().unwrap_or_default(),
            );
            match reported_span {
                None => reported_span = Some(span),
                Some(first) => assert_eq!(
                    span, first,
                    "case {case:?}: every pass places the mention at the same offsets, got \
                     {span:?} against {first:?}"
                ),
            }
        }
    }
}

/// RULE: the body systems, organs and sites a record names are one vocabulary too, so a
/// site written beside a condition is reported as that entity's `SYSTEM_ORGAN_SITE`
/// attribute by every operation whose model names that attribute type — the adjective a
/// structure is written as ("renal", "cardiac") as much as the noun — and it is linked to
/// the concept the ontology holds for that structure where its data names one.
///
/// `ICD10CMAttributeType` and `SNOMEDCTAttributeType` both carry `SYSTEM_ORGAN_SITE`, so a
/// pass that read the site vocabulary and one that did not would report the same note
/// differently: the site of the finding would be missing from one answer, and with it the
/// body structure a client maps the finding onto.
///
/// The rows span what the rule generalises over: the adjectival and the noun spelling of a
/// site, a site written before and after the mention it belongs to, several body systems,
/// and both polarities of the linking — a form the SNOMED CT data this service carries
/// names a body structure for, and one it does not, which is still reported as the
/// attribute it is.
#[tokio::test]
async fn a_body_site_is_reported_as_the_site_of_a_mention_by_every_pass_that_models_it() {
    let router = router();
    // (the note, the site as the note writes it, whether the SNOMED CT data names a body
    // structure for that written form)
    let rows: &[(&str, &str, bool)] = &[
        ("Hypertension with renal involvement.", "renal", true),
        ("Edema from cardiac disease.", "cardiac", true),
        ("Cerebral edema on the scan.", "Cerebral", true),
        ("Rash on the chest.", "chest", true),
        ("Rash on the right foot.", "right foot", true),
        ("Reports pain in the ankle.", "ankle", false),
        ("Reports pain in the wrist.", "wrist", false),
    ];

    for (text, site, linked) in rows {
        for operation in LINKING_OPERATIONS {
            let case = format!("{operation} {text:?} {site:?}");
            let answer = infer(&router, operation, text).await;
            let attribute = written_attribute(&case, &answer, site);
            assert_offsets_delimit_text(&case, text, &attribute);
            assert_eq!(
                (
                    attribute["Type"].as_str(),
                    attribute["RelationshipType"].as_str()
                ),
                (Some("SYSTEM_ORGAN_SITE"), Some("SYSTEM_ORGAN_SITE")),
                "case {case:?}: a site is the SYSTEM_ORGAN_SITE of the mention it is \
                 written beside, got {attribute}"
            );
            if *operation != "InferSNOMEDCT" {
                continue;
            }
            // A body structure is in the ANATOMY category of this ontology's entity
            // categories, whatever the category of the entity it is the site of.
            assert_eq!(
                attribute["Category"].as_str(),
                Some("ANATOMY"),
                "case {case:?}: a body structure is ANATOMY, got {attribute}"
            );
            let codes = concept_codes(&attribute, "SNOMEDCTConcepts");
            assert_eq!(
                !codes.is_empty(),
                *linked,
                "case {case:?}: the site must {} its own body structure, got {attribute}",
                if *linked { "be linked to" } else { "name none of" }
            );
            let confidence = attribute["Score"].as_f64().unwrap_or_default();
            let mut previous = f64::INFINITY;
            for concept in attribute["SNOMEDCTConcepts"]
                .as_array()
                .cloned()
                .unwrap_or_default()
            {
                // Source: the SNOMED CT identifier specification — a concept id is 6 to 18
                // digits and never starts with a zero.
                let code = concept["Code"].as_str().unwrap_or_default();
                assert!(
                    (6..=18).contains(&code.chars().count())
                        && code.chars().all(|digit| digit.is_ascii_digit())
                        && !code.starts_with('0'),
                    "case {case:?}: {code:?} is not a SNOMED CT concept id, in {attribute}"
                );
                let score = concept["Score"].as_f64().unwrap_or_default();
                assert!(
                    score > 0.0 && score < previous && score <= confidence + 1.0e-4,
                    "case {case:?}: the candidates descend below the attribute's own \
                     confidence {confidence}, got {score} after {previous} in {attribute}"
                );
                previous = score;
            }
        }
    }
}

/// RULE: a body structure is named by EVERY written form a record writes it with — the
/// noun of the structure and the adjective the same structure is written as — and one
/// written form names one concept set whichever role the span it covers is reported in: as
/// the `SYSTEM_ORGAN_SITE` attribute of a mention it stands beside, and as the
/// `ANATOMY` entity it is where no mention stands beside it.
///
/// A form read in one role and not the other leaves the caller either no body structure
/// for a site the note names — the attribute comes back with no concept list a client can
/// map onto a structure — or no span at all for a structure the record states, which a
/// completeness check downstream cannot tell from a note that never named it.
///
/// `SNOMEDCTEntityCategory` carries `ANATOMY` and `SNOMEDCTAttributeType` carries
/// `SYSTEM_ORGAN_SITE`, so both roles are modelled answers for one body structure; the
/// modelled `SNOMEDCTEntityType` names only the four clinical kinds, so an anatomical
/// entity reports no type.
///
/// The rows span what the rule generalises over: both written forms of eleven structures
/// across seven body systems, both roles of each form, and both operations whose model
/// names a `SYSTEM_ORGAN_SITE` attribute.
#[tokio::test]
async fn a_body_structure_is_named_by_every_written_form_in_either_role() {
    let router = router();
    // (the noun a record writes the structure with, the adjective the same structure is
    // written as). Source: the adjectival form each `SNOMEDCTConcept$Description` of this
    // crate's body-structure data is written with ("Pharyngeal structure (body
    // structure)", "Thoracic structure (body structure)").
    let rows: &[(&str, &str)] = &[
        ("kidney", "renal"),
        ("heart", "cardiac"),
        ("lung", "pulmonary"),
        ("liver", "hepatic"),
        ("stomach", "gastric"),
        ("brain", "cerebral"),
        ("chest", "thoracic"),
        ("head", "cranial"),
        ("skin", "cutaneous"),
        ("eye", "ocular"),
        ("throat", "pharyngeal"),
    ];

    for (noun, adjective) in rows {
        let mut structures: Vec<(&str, String)> = Vec::new();
        for form in [noun, adjective] {
            // The site stands beside a mention, so it is that mention's own site.
            let beside = format!("Edema with {form} involvement.");
            let mut attribute_codes: Option<Vec<String>> = None;
            for operation in LINKING_OPERATIONS {
                let case = format!("{operation} {beside:?}");
                let answer = infer(&router, operation, &beside).await;
                let attribute = written_attribute(&case, &answer, form);
                assert_offsets_delimit_text(&case, &beside, &attribute);
                assert_eq!(
                    (
                        attribute["Type"].as_str(),
                        attribute["RelationshipType"].as_str()
                    ),
                    (Some("SYSTEM_ORGAN_SITE"), Some("SYSTEM_ORGAN_SITE")),
                    "case {case:?}: every written form of a structure is the \
                     SYSTEM_ORGAN_SITE of the mention it stands beside, got {attribute}"
                );
                if *operation == "InferSNOMEDCT" {
                    attribute_codes =
                        Some(concept_codes(&attribute, concept_member(operation)));
                }
            }
            let attribute_codes = attribute_codes.unwrap_or_default();
            assert!(
                !attribute_codes.is_empty(),
                "case InferSNOMEDCT {beside:?}: the site is linked to the body structure \
                 its written form names, got no concept"
            );

            // The same form with no mention beside it is the structure it names.
            let alone = format!("The {form} was examined.");
            let case = format!("InferSNOMEDCT {alone:?}");
            let answer = infer(&router, "InferSNOMEDCT", &alone).await;
            let entity = mention_entity(&case, &answer, form);
            assert_offsets_delimit_text(&case, &alone, &entity);
            assert_eq!(
                (entity["Category"].as_str(), entity["Type"].as_str()),
                (Some("ANATOMY"), None),
                "case {case:?}: a body structure is an ANATOMY entity of no modelled \
                 type, got {entity}"
            );
            let entity_codes = concept_codes(&entity, "SNOMEDCTConcepts");
            assert_eq!(
                entity_codes, attribute_codes,
                "case {form:?}: one written form names one concept set in either role, \
                 got {entity_codes:?} as an entity against {attribute_codes:?} as a site"
            );
            structures.push((form, entity_codes.first().cloned().unwrap_or_default()));
        }
        let (noun_form, noun_code) = &structures[0];
        let (adjective_form, adjective_code) = &structures[1];
        assert_eq!(
            noun_code, adjective_code,
            "case {noun_form:?}/{adjective_form:?}: both written forms name the SAME body \
             structure, got {noun_code:?} against {adjective_code:?}"
        );
    }
}

/// The operations whose model reports a body structure or a procedure: SNOMED CT's
/// categories carry `ANATOMY` and `TEST_TREATMENT_PROCEDURE`, where `ICD10CMEntityCategory`
/// carries `MEDICAL_CONDITION` alone.
const SNOMEDCT_ONLY: &[&str] = &["InferSNOMEDCT"];

/// One number row: a written form as the lexicons author it, the form a record writes when
/// it states more than one of the same thing, and the operations whose model reports that
/// form's category.
type NumberRow = (&'static str, &'static str, &'static [&'static str]);

/// RULE: a mention is detected in the NUMBER the record writes it in — the plural of a
/// written form names the same concept as its singular, so it is the same mention, linked
/// to the same concepts — and reading the number is one rule for every pass, not a plural
/// row written out per lexicon entry.
///
/// A record states findings in the plural as readily as in the singular ("reports
/// headaches", "denies seizures"), and the modelled `Text` of an entity is "the segment of
/// input text extracted as this entity", so the plural span is the mention. A pass reading
/// only the authored singular reports NOTHING for such a sentence — no entity, hence no
/// code — which a client cannot tell from a note that never named the finding. The sig
/// vocabulary of `InferRxNorm` is authored in both numbers for the same reason.
///
/// The rows span what the rule generalises over: the plural written with "s" and with "es",
/// a form whose plural respells its ending, an irregular plural, a form of several words
/// where the head noun carries the number, all three categories SNOMED CT reports, and a body
/// site written in the plural (read from the site vocabulary, which is how `InferICD10CM`
/// reads a site at all) — plus the negative cases, a plural of a word no clinical lexicon
/// names and a form whose last word is not its head noun, which are still no mention.
#[tokio::test]
async fn a_mention_is_detected_in_the_number_the_record_writes_it_in() {
    let router = router();
    let rows: &[NumberRow] = &[
        ("headache", "headaches", LINKING_OPERATIONS),
        ("seizure", "seizures", LINKING_OPERATIONS),
        ("rash", "rashes", LINKING_OPERATIONS),
        ("chest pain", "chest pains", LINKING_OPERATIONS),
        ("foot", "feet", SNOMEDCT_ONLY),
        ("biopsy", "biopsies", SNOMEDCT_ONLY),
        ("vaccination", "vaccinations", SNOMEDCT_ONLY),
    ];

    for (singular, plural, operations) in rows {
        for operation in *operations {
            let mut reported = Vec::new();
            for form in [singular, plural] {
                let text = format!("Documented: {form}.");
                let case = format!("{operation} {text:?}");
                let answer = infer(&router, operation, &text).await;
                let entity = mention_entity(&case, &answer, form);
                assert_offsets_delimit_text(&case, &text, &entity);
                reported.push((
                    entity["Category"].as_str().unwrap_or_default().to_string(),
                    entity["Type"].as_str().unwrap_or_default().to_string(),
                    concept_codes(&entity, concept_member(operation)),
                ));
            }
            assert_eq!(
                reported[1], reported[0],
                "case {operation} {singular:?}/{plural:?}: the plural is the same mention \
                 as the singular, so it reports the same category, type and concepts, got \
                 {:?} against {:?}",
                reported[1], reported[0]
            );
        }
    }

    // Reading the number of a form the lexicon holds admits no form it does not: a plural
    // of a word that is not a clinical mention is still not one, and a form whose last word
    // is not its head noun ("shortness of breath", counted on its first word) has no plural
    // this rule reads.
    for text in ["Documented: tablets.", "Documented: shortness of breaths."] {
        for operation in LINKING_OPERATIONS {
            let case = format!("{operation} {text:?}");
            let answer = infer(&router, operation, text).await;
            let found = entities(&case, &answer);
            assert!(
                found.is_empty(),
                "case {case:?}: a word this vocabulary does not name is no mention, whatever \
                 number it is written in, got {found:?}"
            );
        }
    }

    // A body site is read in the number the record writes it in too, by every pass whose
    // model names a `SYSTEM_ORGAN_SITE` attribute — including `InferICD10CM`, which reads
    // the site vocabulary and no lexicon of body structures.
    for (text, site) in [
        ("Rashes on both arms.", "arms"),
        ("Pain in both knees.", "knees"),
    ] {
        for operation in LINKING_OPERATIONS {
            let case = format!("{operation} {text:?}");
            let answer = infer(&router, operation, text).await;
            let attribute = written_attribute(&case, &answer, site);
            assert_offsets_delimit_text(&case, text, &attribute);
            assert_eq!(
                attribute["Type"].as_str(),
                Some("SYSTEM_ORGAN_SITE"),
                "case {case:?}: a site written in the plural is still the site of the \
                 mention it stands beside, got {attribute}"
            );
        }
    }
}

/// The traits a BARE condition mention licenses, as the modelled `ICD10CMTraitName` and
/// `SNOMEDCTTraitName` name them: a named disease stated in a record is a `DIAGNOSIS`, a
/// complaint the patient reports a `SYMPTOM`, a finding an examiner observes a `SIGN`.
const BARE_MENTION_TRAITS: &[&str] = &["DIAGNOSIS", "SIGN", "SYMPTOM"];

/// One detection row: the note, the mention as the note writes it, and whether the
/// ICD-10-CM and the SNOMED CT data this crate carries link that written form to a
/// candidate.
type DetectionRow = (&'static str, &'static str, bool, bool);

/// RULE: detecting a condition and linking it to an ontology are two stages of one
/// analysis, so a condition the service's one clinical vocabulary names is DETECTED by
/// every operation that reports a medical condition, whether or not that operation's own
/// ontology data ranks a candidate for the written form; the candidate list reports what
/// that data links, and is absent where it links nothing — a different answer from no
/// entity at all.
///
/// The published ontologies code a condition at different granularities: the ICD-10-CM
/// tabular list codes an injury by the site it is at, where a SNOMED CT release holds a
/// concept for the bare finding. A lexicon authored around the codes a pass carries
/// therefore drops the MENTION as well, and the caller of that operation reads no entity
/// for a condition the note states — which a completeness check downstream cannot tell from
/// a note that never stated it. The answer's entity list is its required member and the
/// per-entity concept list an optional one
/// (`smithy_query(query="shape",shape="ICD10CMEntity,InferICD10CMResponse")`), so a
/// detection is reported either way.
///
/// The rows span what the rule generalises over: a written form this crate's ICD-10-CM data
/// links to nothing and the plural the same form is written in, forms both ontologies link
/// (so the rule did not stop any linking), a form linked only through another written form
/// of the same condition (an abbreviation, whose candidates must survive beside the
/// unlinked entries), and both base traits a bare mention licenses.
#[tokio::test]
async fn a_condition_is_detected_whether_or_not_its_pass_links_a_candidate() {
    let router = router();
    let rows: &[DetectionRow] = &[
        ("Imaging confirmed a fracture.", "fracture", false, true),
        (
            "Imaging confirmed fractures of two ribs.",
            "fractures",
            false,
            true,
        ),
        ("Patient has hypertension.", "hypertension", true, true),
        ("Assessment: CKD, stable.", "CKD", true, true),
        ("Reports a headache.", "headache", true, true),
        ("Admitted with pneumonia.", "pneumonia", true, true),
    ];

    for (text, mention, icd10cm_links, snomedct_links) in rows {
        let mut placed: Option<(u64, u64)> = None;
        for operation in LINKING_OPERATIONS {
            let case = format!("{operation} {text:?} {mention:?}");
            let answer = infer(&router, operation, text).await;
            let entity = mention_entity(&case, &answer, mention);
            assert_offsets_delimit_text(&case, text, &entity);
            assert_eq!(
                (entity["Category"].as_str(), entity["Type"].as_str()),
                (Some("MEDICAL_CONDITION"), Some("DX_NAME")),
                "case {case:?}: a detected condition is a MEDICAL_CONDITION DX_NAME \
                 whatever its ontology data links, got {entity}"
            );
            // The detection answers in full for a mention the linking stage holds no
            // candidate for: the trait the written form licenses is reported too.
            let names = trait_names(&entity);
            assert!(
                names
                    .iter()
                    .any(|name| BARE_MENTION_TRAITS.contains(&name.as_str())),
                "case {case:?}: a detected condition carries the trait its written form \
                 licenses, got {names:?}"
            );
            let links = if *operation == "InferICD10CM" {
                *icd10cm_links
            } else {
                *snomedct_links
            };
            let codes = concept_codes(&entity, concept_member(operation));
            assert_eq!(
                !codes.is_empty(),
                links,
                "case {case:?}: the candidate list reports what this ontology's own data \
                 links (expected linked: {links}), got {codes:?}"
            );
            // One vocabulary, so both passes place the mention at the same characters.
            let span = (
                entity["BeginOffset"].as_u64().unwrap_or_default(),
                entity["EndOffset"].as_u64().unwrap_or_default(),
            );
            match placed {
                None => placed = Some(span),
                Some(first) => assert_eq!(
                    span, first,
                    "case {case:?}: every pass places the mention at the same offsets, got \
                     {span:?} against {first:?}"
                ),
            }
        }
    }

    // The attributes of a mention are read from the text written beside it, not from its
    // candidate list, so a mention a pass links to nothing still reports what the sentence
    // says about it.
    let text = "Fracture of the left hip.";
    for operation in LINKING_OPERATIONS {
        let case = format!("{operation} {text:?}");
        let answer = infer(&router, operation, text).await;
        let entity = mention_entity(&case, &answer, "Fracture");
        let types: Vec<String> = attributes(&entity)
            .iter()
            .map(|attribute| {
                attribute["Type"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        for expected in ["DIRECTION", "SYSTEM_ORGAN_SITE"] {
            assert!(
                types.iter().any(|reported| reported == expected),
                "case {case:?}: the mention reports the {expected} the sentence writes \
                 beside it, got {types:?} in {entity}"
            );
        }
    }
}

/// Every span of `answer` — entities and their attributes — as
/// `(BeginOffset, EndOffset, Text)`.
fn reported_spans(case: &str, answer: &Value) -> Vec<(usize, usize, String)> {
    let mut spans: Vec<(usize, usize, String)> = Vec::new();
    for entity in entities(case, answer) {
        let mut each = vec![entity.clone()];
        each.extend(attributes(&entity));
        for span in each {
            spans.push((
                span["BeginOffset"].as_u64().unwrap_or_default() as usize,
                span["EndOffset"].as_u64().unwrap_or_default() as usize,
                span["Text"].as_str().unwrap_or_default().to_string(),
            ));
        }
    }
    spans.sort();
    spans
}

/// RULE: both modelled offset members count the CHARACTERS of the submitted text in
/// UTF-16 code units — the unit every SDK runtime these offsets are documented for
/// indexes a string in — so slicing the UTF-16 encoding of the text between a span's
/// `BeginOffset` and `EndOffset` reproduces that span's `Text`, and a character outside
/// the Basic Multilingual Plane written ahead of a span advances both of its offsets by
/// TWO.
///
/// The rows are the prefixes a note is written with, and they span what the rule
/// generalises over: how many code points the prefix holds against how many code units it
/// encodes to — none, a pure-ASCII prefix, a multi-byte prefix inside the Basic
/// Multilingual Plane (one unit each), one astral character (two units) and several. Each
/// prefix is submitted to all four synchronous operations, and every span of the answer is
/// checked, so an offset counted in code points, in bytes or in anything else is a
/// different number for at least one row.
#[tokio::test]
async fn every_reported_offset_counts_the_characters_in_utf16_code_units() {
    let router = router();
    // (case, the prefix written in front of the note)
    let prefixes: &[(&str, &str)] = &[
        ("no prefix at all", ""),
        ("an ASCII prefix", "-- "),
        ("a multi-byte prefix inside the basic plane", "°± — "),
        ("one astral character", "\u{1f321} "),
        ("two astral characters", "\u{1f3e5}\u{1f4c5} "),
        (
            "astral characters around a multi-byte one",
            "\u{1f4cb} ° \u{1f321} — ",
        ),
    ];
    for operation in ["DetectPHI", "InferICD10CM", "InferRxNorm", "InferSNOMEDCT"] {
        let plain = infer(&router, operation, SHARED_NOTE).await;
        let plain_spans = reported_spans(operation, &plain);
        assert!(
            !plain_spans.is_empty(),
            "case {operation}: the note names spans of this operation, got {plain}"
        );
        for (case, prefix) in prefixes {
            let case = format!("{operation}: {case}");
            let text = format!("{prefix}{SHARED_NOTE}");
            let answer = infer(&router, operation, &text).await;
            let spans = reported_spans(&case, &answer);

            // Every reported pair delimits exactly the text it was reported with, in the
            // UTF-16 encoding of the submitted note.
            for (begin, end, reported) in &spans {
                let written = by_characters(&text, *begin, *end);
                assert_eq!(
                    &written, reported,
                    "case {case:?}: the offsets {begin}..{end} must delimit the reported \
                     text, got {written:?} for {reported:?}"
                );
            }

            // And the prefix moved every span of the plain note by the number of code
            // UNITS it encodes to, not by the number of characters it is written with. A
            // prefix may hold spans of its own, so what is required is that each span of
            // the plain note is reported again, moved.
            let shift = prefix.encode_utf16().count();
            for (begin, end, reported) in &plain_spans {
                let moved = (begin + shift, end + shift, reported.clone());
                assert!(
                    spans.contains(&moved),
                    "case {case:?}: a prefix of {shift} UTF-16 code units (written with {} \
                     characters) must move the span {reported:?} from {begin}..{end} to \
                     {}..{}, got {spans:?}",
                    prefix.chars().count(),
                    moved.0,
                    moved.1,
                );
            }
        }
    }
}

/// One row of the site table: the text, the mention as written, and the body site the
/// mention's own written form names.
type SiteRow = (&'static str, &'static str, &'static str);

/// RULE: a modifier modifies the mention it is written WITH, so a body site the mention's
/// OWN written form names is reported as that mention's `SYSTEM_ORGAN_SITE` attribute — an
/// attribute whose span lies INSIDE its entity's, carrying an `Id` of its own.
///
/// Both ontologies' modelled relationship-type enums carry a member for exactly that
/// relationship (`smithy_query(query="shape",shape="ICD10CMRelationshipType")` — `OVERLAP`,
/// `SYSTEM_ORGAN_SITE`, `QUALITY`), and `InferICD10CM`'s own documentation names "System,
/// Organ or Site" among the attributes it detects, so a site a condition's name states is no
/// less the site of that condition than one written beside it.
///
/// The rows span what the rule generalises over: four body sites from four body systems,
/// the site written as the noun and as the adjective of the structure, a mention written in
/// two and in three words, and a mention carrying a second modifier (an acuity) inside it as
/// well. Both operations whose model names the attribute type answer to the rule.
#[tokio::test]
async fn a_site_the_mention_itself_names_is_reported_as_its_system_organ_site() {
    let router = router();
    let rows: &[SiteRow] = &[
        ("Reports chest pain.", "chest pain", "chest"),
        ("Reports abdominal pain.", "abdominal pain", "abdominal"),
        ("Reports back pain.", "back pain", "back"),
        (
            "History of chronic kidney disease.",
            "chronic kidney disease",
            "kidney",
        ),
    ];
    for operation in LINKING_OPERATIONS {
        for (text, mention, site) in rows {
            let case = format!("{operation} {text:?}");
            let answer = infer(&router, operation, text).await;
            let entity = mention_entity(&case, &answer, mention);
            let placed = modifier_attribute(&case, &entity, "SYSTEM_ORGAN_SITE", site);
            let (entity_begin, entity_end, entity_id) = placement(&entity);
            let (site_begin, site_end, site_id) = placement(&placed);
            assert!(
                entity_begin <= site_begin && site_end <= entity_end,
                "case {case}: the site is written inside the mention \
                 {entity_begin}..{entity_end}, got {site_begin}..{site_end} in {placed}"
            );
            assert_ne!(
                site_id, entity_id,
                "case {case}: the site is a span of its own, so it is numbered on its own, \
                 got {site_id} for the site and the mention alike in {entity}"
            );
            assert_eq!(
                placed["RelationshipType"].as_str(),
                Some("SYSTEM_ORGAN_SITE"),
                "case {case}: a site relates to the mention as the site of it, got {placed}"
            );
            assert_spans_are_placed_and_numbered(&case, text, &answer);
        }
    }
}

/// One row of the phrase table: the text, the mention, the `QUALITY` attribute as written,
/// and the attributes written INSIDE that phrase, each as its modelled type and its written
/// form.
type PhraseRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// RULE: a `QUALITY` modifier states how a finding presents, which a record states over the
/// phrase the modifier governs, so the attribute's `Text` — "the segment of input text which
/// contains the detected attribute" — is that whole phrase, and the laterality and the site
/// written inside it are themselves attributes of the same mention.
///
/// The rows span what the rule generalises over: three prepositions joining the phrase and
/// three body sites it reaches, and both polarities — a modifier that governs a phrase, and
/// two that nothing is joined to (one followed by a word that joins nothing, one written in
/// front of the mention), which are reported as the single word they are written as.
#[tokio::test]
async fn a_quality_modifier_is_reported_over_the_phrase_it_governs() {
    let router = router();
    let rows: &[PhraseRow] = &[
        (
            "Reports chest pain radiating to the left arm.",
            "chest pain",
            "radiating to the left arm",
            &[("DIRECTION", "left"), ("SYSTEM_ORGAN_SITE", "left arm")],
        ),
        (
            "Reports chest pain radiating into the right shoulder.",
            "chest pain",
            "radiating into the right shoulder",
            &[("DIRECTION", "right"), ("SYSTEM_ORGAN_SITE", "right shoulder")],
        ),
        (
            "Reports chest pain radiating down the left leg.",
            "chest pain",
            "radiating down the left leg",
            &[("DIRECTION", "left"), ("SYSTEM_ORGAN_SITE", "left leg")],
        ),
        (
            "Reports chest pain radiating since yesterday.",
            "chest pain",
            "radiating",
            &[],
        ),
        ("Severe chest pain.", "chest pain", "Severe", &[]),
    ];
    for operation in LINKING_OPERATIONS {
        for (text, mention, quality, inside) in rows {
            let case = format!("{operation} {text:?}");
            let answer = infer(&router, operation, text).await;
            let entity = mention_entity(&case, &answer, mention);
            let placed = modifier_attribute(&case, &entity, "QUALITY", quality);
            let (quality_begin, quality_end, _) = placement(&placed);
            for (attribute_type, written) in *inside {
                let inner = modifier_attribute(&case, &entity, attribute_type, written);
                let (begin, end, _) = placement(&inner);
                assert!(
                    quality_begin <= begin && end <= quality_end,
                    "case {case}: the {attribute_type} {written:?} is written inside the \
                     phrase {quality_begin}..{quality_end}, got {begin}..{end} in {inner}"
                );
            }
            assert_spans_are_placed_and_numbered(&case, text, &answer);
        }
    }
}

/// The attribute of `entity` whose modelled type and written form are exactly these.
fn modifier_attribute(
    case: &str,
    entity: &Value,
    attribute_type: &str,
    written: &str,
) -> Value {
    attributes(entity)
        .into_iter()
        .find(|attribute| {
            attribute["Type"].as_str() == Some(attribute_type)
                && attribute["Text"].as_str() == Some(written)
        })
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected a {attribute_type} attribute written {written:?}, \
                 got {entity}"
            )
        })
}

/// One laterality row: the text, the mention the site belongs to, the laterality the
/// record writes the site with (none where it writes the bare structure), and the site as
/// the record writes it.
type LateralSiteRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static str,
);

/// RULE: a record states the site of a finding as the segment that NAMES the structure, so
/// the words stating which side or part of the body the structure is on, written in front
/// of it, are part of the `SYSTEM_ORGAN_SITE` span — while each of them is reported as a
/// `DIRECTION` attribute of the same mention in its own right. Of two spans of one response
/// written from the SAME character, the shorter carries the lower `Id`: the analysis
/// numbers the spans of one document by the pair of offsets it reports them with, both
/// ascending.
///
/// `ICD10CMAttributeType` and `SNOMEDCTAttributeType` both carry `DIRECTION` and
/// `SYSTEM_ORGAN_SITE` (`smithy_query(query="shape",shape="ICD10CMAttribute")`), so both
/// passes that read a site answer to this rule.
///
/// The rows span what the rule generalises over: both lateralities and a part of the body
/// (upper/lower) as well, one and two such words in front of the structure, a site written
/// inside a phrase and one written on its own, four body systems, and — the other polarity
/// — a structure written with no such word, whose site span is the bare structure.
#[tokio::test]
async fn a_site_spans_the_laterality_written_with_the_structure_and_is_numbered_after_it() {
    let router = router();
    let rows: &[LateralSiteRow] = &[
        (
            "Reports chest pain radiating to the left arm.",
            "chest pain",
            Some("left"),
            "left arm",
        ),
        ("Rash on the right foot.", "Rash", Some("right"), "right foot"),
        (
            "Left lower lung pneumonia.",
            "pneumonia",
            Some("Left"),
            "Left lower lung",
        ),
        ("Edema of the left leg.", "Edema", Some("left"), "left leg"),
        ("Rash on the chest.", "Rash", None, "chest"),
    ];

    for operation in LINKING_OPERATIONS {
        for (text, mention, laterality, site) in rows {
            let case = format!("{operation} {text:?}");
            let answer = infer(&router, operation, text).await;
            let entity = mention_entity(&case, &answer, mention);
            let placed = modifier_attribute(&case, &entity, "SYSTEM_ORGAN_SITE", site);
            let (site_begin, site_end, site_id) = placement(&placed);
            match laterality {
                Some(written) => {
                    let direction = modifier_attribute(&case, &entity, "DIRECTION", written);
                    let (begin, end, id) = placement(&direction);
                    assert_eq!(
                        begin, site_begin,
                        "case {case}: the site opens with the laterality {written:?}, so the \
                         two are written from the same character, got {begin} against \
                         {site_begin} in {placed}"
                    );
                    assert!(
                        end < site_end,
                        "case {case}: the laterality {written:?} reaches no further than the \
                         site it opens, got {end} against {site_end} in {placed}"
                    );
                    assert!(
                        id < site_id,
                        "case {case}: of two spans written from one character the shorter is \
                         numbered first, got {id} for {written:?} and {site_id} for {site:?}"
                    );
                }
                None => assert!(
                    attributes(&entity).iter().all(|attribute| {
                        attribute["Type"].as_str() != Some("DIRECTION")
                            || placement(attribute).0 != site_begin
                    }),
                    "case {case}: nothing states a laterality of {site:?}, so no DIRECTION \
                     opens its span, got {entity}"
                ),
            }
            assert_spans_are_placed_and_numbered(&case, text, &answer);
            assert_shorter_spans_are_numbered_first(&case, &answer);
        }
    }
}

/// Of two spans of one response written from the same character, the shorter carries the
/// lower `Id`.
fn assert_shorter_spans_are_numbered_first(case: &str, answer: &Value) {
    let mut spans: Vec<(usize, usize, i64)> = Vec::new();
    for entity in entities(case, answer) {
        spans.push(placement(&entity));
        spans.extend(attributes(&entity).iter().map(placement));
    }
    for (index, one) in spans.iter().enumerate() {
        for other in &spans[index + 1..] {
            if one.0 != other.0 {
                continue;
            }
            let (shorter, longer) = if one.1 <= other.1 {
                (one, other)
            } else {
                (other, one)
            };
            assert!(
                shorter.2 < longer.2,
                "case {case}: the span {shorter:?} is written inside {longer:?} from the same \
                 character, so it is numbered first, got the ids {} and {}",
                shorter.2,
                longer.2
            );
        }
    }
}

/// A span's reported `BeginOffset`, `EndOffset` and `Id`.
fn placement(span: &Value) -> (usize, usize, i64) {
    (
        span["BeginOffset"].as_u64().unwrap_or_default() as usize,
        span["EndOffset"].as_u64().unwrap_or_default() as usize,
        span["Id"].as_i64().unwrap_or_default(),
    )
}

/// Every span of `answer` — entities and their attributes alike — reports an `Id` no other
/// span of the same response reports, and its offsets delimit exactly the `Text` it is
/// reported with.
fn assert_spans_are_placed_and_numbered(case: &str, text: &str, answer: &Value) {
    let mut ids: Vec<i64> = Vec::new();
    for entity in entities(case, answer) {
        let mut spans = vec![entity.clone()];
        spans.extend(attributes(&entity));
        for span in spans {
            let (begin, end, id) = placement(&span);
            let reported = span["Text"].as_str().unwrap_or_default();
            let written = by_characters(text, begin, end);
            assert_eq!(
                written, reported,
                "case {case}: the offsets {begin}..{end} must delimit the reported text, \
                 got {written:?} for {reported:?} in {span}"
            );
            ids.push(id);
        }
    }
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(
        unique.len(),
        ids.len(),
        "case {case}: every Id of one response is unique, got {ids:?} in {answer}"
    );
}
