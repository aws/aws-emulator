Issue-Source: trace-sweep-divergence
Issue-Trace: comprehendmedical-detect-phi-note
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehendmedical-detect-phi-note comprehendmedical-infer-icd10cm-conditions comprehendmedical-infer-rxnorm-medications comprehendmedical-infer-snomedct-concepts
Issue-Shape-Id: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Key: comprehendmedical|DetectPHI|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Attributes[*].RelationshipScore
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Attributes[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].ICD10CMConcepts[*].Code
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].ICD10CMConcepts[*].Description
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].ICD10CMConcepts[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*].Traits[*].Score
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].RelationshipScore
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Category
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].EndOffset
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Text
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Traits[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Traits[*].Score
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Type
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.SNOMEDCTDetails.VersionDate
Issue-Finder-Service: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Commit: 91b218eb7a5f02366705b2efa138df5dc0908870

# ComprehendMedical synchronous inference answers with lexicon-fabricated scores and ontology concepts (4 causes)

> _Note: this issue was identified against the code base at commit `91b218eb7a5f02366705b2efa138df5dc0908870`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectPHI

## Description
The four synchronous text-inference operations of ComprehendMedical now answer HTTP 200 (they are no longer the 501 scaffolds that open issue 20261022T000000Z-stub-text-inference-service-com-amazonaws-comprehendmedical-comprehendmedical-20181030.md describes, so that issue does NOT cover these; its own warning against a hand-written table plus a derived Score is exactly what has landed). The replayed responses are structurally well-formed but their VALUES are produced by an in-process rule/lexicon pass: every confidence figure is a lexicon weight rather than a model probability, the ontology candidate lists are a different set in a different order, the entity set itself differs, and ModelVersion is a crate constant. This single fault shows up once per operation; all four causes below must be closed.

SHARED FAULT: the responses are synthesized by `crate::ops::infer_icd10_cm`'s shared tokenizer/lexicon/confidence-weight pass (DetectPHI documents itself as running on it), so Score, RelationshipScore, concept Code/Description ranking, entity Id numbering, the entity list and ModelVersion are all functions of that table, not of the service's model.

Cause 1 of 4: DetectPHI returns the wrong confidence scores for every detected PHI entity.
  Fixture comprehendmedical-detect-phi-note, step task#1.
  AWS: Smithy: DetectPHI -> DetectPHIResponse{Entities (EntityList, required), ModelVersion (required), PaginationToken}; Entity.Score is a Float documented as "The level of confidence that Amazon Comprehend Medical has in the accuracy of the detection." The score is produced by the trained PHI model and is a deterministic function of the submitted text, not of the caller or the run; recorded behavior shows near-certain scores for plainly written identifiers (e.g. 0.9999x for an unambiguous identifier span, 0.9676 for the weakest one in the note).
  Emulator: status 200 with the right entity spans but a quantized lexicon weight in every Score: the six entities come back 0.9360, 0.98136, 0.9756, 0.9576, 0.9756, 0.98689 where the recording has 0.99976, 0.99995, 0.99999, 0.98161, 0.99726, 0.96761. The scores do not even preserve the recording's RANKING: the emulator makes the note's least-confident entity (recorded 0.9676) its most confident (0.98689).
  Why: a client that thresholds or sorts on Score (the documented use for PHI redaction pipelines — redact above a cut-off, queue the rest for review) selects a different set of entities than against AWS, and a client that asserts on the confidence ordering sees it inverted.
  Fix: the DetectPHI handler's scoring, i.e. the confidence-weight stage of the shared clinical-text pass it borrows, not its span placement (the offsets, Text, Category and Type all match).
  Traces: comprehendmedical-detect-phi-note#task#1 (6 Score value_mismatch keys, $.Entities[0..5].Score).

Cause 2 of 4: InferICD10CM returns the wrong scores, the wrong ICD-10-CM candidate codes and a short entity list.
  Fixture comprehendmedical-infer-icd10cm-conditions, step task#1.
  AWS: Smithy: InferICD10CM -> InferICD10CMResponse{Entities (ICD10CMEntityList, required), ModelVersion, PaginationToken}; ICD10CMConcept{Code "The ICD-10-CM code that identifies the concept found in the knowledge base from the Centers for Disease Control", Description "The long description of the ICD-10-CM code in the ontology", Score "The level of confidence that Amazon Comprehend Medical has that the entity is accurately linked to an ICD-10-CM concept"}. AWS links each detected condition against the real CDC ontology and returns up to five candidates ordered by descending Score, plus Attributes/Traits with their own Score and RelationshipScore, and a ModelVersion for the ICD-10-CM model.
  Emulator: status 200, but the candidate lists are a different ontology slice: for the second entity the recording's 4th and 5th candidates are I13.0 "Hypertensive heart and chronic kidney disease with heart failure and stage 1 through stage 4 chronic kidney disease, or unspecified chronic kidney disease" and I12.0, while the emulator answers I11.9 "Hypertensive heart disease without heart failure" and I15.9. Every Score diverges (entity Score 0.9720 vs 0.8775; first candidate 0.7776 vs 0.6961; Attributes[0].Score 0.9360 vs 0.7172 and RelationshipScore 0.9500 vs 0.6796; Traits[0].Score 0.9600 vs 0.8531), $.Entities[2] is MISSING entirely, and $.ModelVersion is the crate constant rather than the recorded model version.
  Why: a client that codes a chart from the top-ranked Code bills a different diagnosis (hypertensive heart disease WITHOUT heart failure instead of WITH heart failure and CKD), and one that iterates Entities never sees the third condition in the note at all.
  Fix: the InferICD10CM handler's ontology-linking and scoring stages plus its ModelVersion constant.
  Traces: comprehendmedical-infer-icd10cm-conditions#task#1 (22 diverging keys incl. $.Entities[1].ICD10CMConcepts[3].Code/.Description, $.Entities[2] missing, $.ModelVersion).

Cause 3 of 4: InferRxNorm returns a differently shaped entity with no RxNorm concepts attached and renumbered ids.
  Fixture comprehendmedical-infer-rxnorm-medications, step task#1.
  AWS: Smithy: InferRxNorm -> InferRxNormResponse{Entities (RxNormEntityList, required), ModelVersion, PaginationToken}; RxNormConcept{Code "RxNorm concept ID, also known as the RxCUI", Description, Score "...that the entity is accurately linked to the reported RxNorm concept"}. Entity.Id is documented as "a monotonically increasing id unique within this response". The recording shows the medication entity carrying RxNormConcepts (RxCUIs 861007, 860975, 6809, 1807917, 861819 with descending Scores), its Attributes (DOSAGE/ROUTE_OR_MODE/FREQUENCY) each with Score and RelationshipScore, and ids continuing the response's numbering (13..16).
  Emulator: status 200, but $.Entities[0] is reported missing/replaced: the emulator's medication entity has NO RxNormConcepts member at all, its entity Score is 0.8400 vs 0.8216, its attribute Scores/RelationshipScores are lexicon weights (0.9660/0.9500, 0.9000/0.7900, 0.9360/0.7099 vs the recorded 0.8617/0.8814, 0.8617/0.8672, 0.8617/0.8672), and its Id/Attribute Ids restart at 1..4 instead of continuing at 13..16. $.Entities[1] and $.ModelVersion diverge as well.
  Why: RxNorm linking is the entire point of this operation; a client that reads `RxNormConcepts[0].Code` to normalize a prescription gets nothing to read and crashes or silently drops the drug, and a client that joins Attributes back to their parent by Id joins against ids that do not match the ones AWS emits for the same text.
  Fix: the InferRxNorm handler — concept linking (currently absent), scoring, response-wide Id allocation and ModelVersion.
  Traces: comprehendmedical-infer-rxnorm-medications#task#1 ($.Entities[0], $.Entities[1], $.ModelVersion).

Cause 4 of 4: InferSNOMEDCT returns the wrong SNOMED-CT concepts, a different entity list and an unset/wrong SNOMEDCTDetails.VersionDate.
  Fixture comprehendmedical-infer-snomedct-concepts, step task#1.
  AWS: Smithy: InferSNOMEDCT -> InferSNOMEDCTResponse{Entities (SNOMEDCTEntityList, required), ModelVersion, PaginationToken, SNOMEDCTDetails, Characters}; SNOMEDCTConcept{Code "The numeric ID for the SNOMED-CT concept", Description, Score}; SNOMEDCTDetails.VersionDate is "The version date of the SNOMED-CT ontology used" and names the real US-edition release the answer was linked against. AWS returns up to five concepts per entity and per attribute, ordered by descending Score.
  Emulator: status 200, but the concepts are a different ontology slice at nearly every rank — e.g. the recording's qualifier candidates 258199000 "Type 3 (qualifier value)", 410657003 "Type (attribute)" and 405751000 "Diabetes type (observable entity)" come back as 237599002 "Insulin treated type 2 diabetes mellitus (disorder)", 422034002 "Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)" and nothing at all (the 5th candidate is missing), and $.Entities[0].SNOMEDCTConcepts[2] is 237599002 where the recording has 422014003 "Disorder due to type 2 diabetes mellitus (disorder)". Entity 3 differs in Category, Type, Text, EndOffset, Traits and all three Attributes; $.Entities[4] and $.Entities[5] are absent; two attributes come back with SNOMEDCTConcepts entirely missing; and $.SNOMEDCTDetails.VersionDate and $.ModelVersion diverge.
  Why: a client that stores `SNOMEDCTConcepts[0].Code` records a different clinical concept than AWS for the same note, a client that reads SNOMEDCTDetails.VersionDate to pin which ontology release its stored codes came from records a version that was never used, and a client that walks Entities misses the last two findings.
  Fix: the InferSNOMEDCT handler's concept linking, scoring, entity detection and the SNOMEDCTDetails/ModelVersion metadata it fills in.
  Traces: comprehendmedical-infer-snomedct-concepts#task#1 (70+ diverging keys incl. $.Entities[0].SNOMEDCTConcepts[2].Code/.Description, $.Entities[3].Type, $.Entities[4], $.Entities[5], $.SNOMEDCTDetails.VersionDate, $.ModelVersion).

Note on what is NOT being asked for: none of these causes is about a per-run value. Comprehend Medical's inference output is a deterministic function of the submitted text, and all four fixtures submit fixed clinical text, so Score, Code, Description, the entity set, Id numbering and the model/ontology versions are reproducible requirements, not environment noise. Closing these requires real inference and real ontologies behind the four handlers (or, per the existing stub issue, a documented decision that the emulator cannot do it) — answering 200 with lexicon weights is strictly worse than the 501 it replaced, because a client cannot tell the fabricated answer from a real one.

## Evidence
Replay of trace set simparity-wire-aws-v1: 32 steps, 26 passed, 6 mismatched, 4 divergence clusters — all four in service `comprehendmedical`, all verdict `mismatch`, all expected_status 200 / actual_status 200, no stub_path and no owned_by on any of them.

1) comprehendmedical-detect-phi-note#task#1, DetectPHI:
   $.Entities[0].Score expected 0.999757707118988, got 0.9359999895095825
   $.Entities[1].Score expected 0.999953031539917, got 0.9813600182533264
   $.Entities[2].Score expected 0.999990701675415, got 0.975600004196167
   $.Entities[3].Score expected 0.981614887714386, got 0.9575999975204468
   $.Entities[4].Score expected 0.9972621202468872, got 0.975600004196167
   $.Entities[5].Score expected 0.9676140546798706, got 0.9868896007537842

2) comprehendmedical-infer-icd10cm-conditions#task#1, InferICD10CM:
   $.Entities[0].Score expected 0.877546489238739, got 0.972000002861023
   $.Entities[0].Attributes[0].Score expected 0.7172441482543945, got 0.9359999895095825; .RelationshipScore expected 0.6795811653137207, got 0.949999988079071
   $.Entities[0].Traits[0].Score expected 0.8530592322349548, got 0.9599999189376831
   $.Entities[0].ICD10CMConcepts[0..4].Score all mismatch (e.g. [0] expected 0.6960551738739014, got 0.7775999903678894)
   $.Entities[1].ICD10CMConcepts[3].Code expected 'I13.0', got 'I11.9'; .Description expected 'Hypertensive heart and chronic kidney disease with heart failure and stage 1 through stage 4 chronic kidney disease, or unspecified chronic kidney disease', got 'Hypertensive heart disease without heart failure'
   $.Entities[1].ICD10CMConcepts[4].Code expected 'I12.0', got 'I15.9' (description likewise)
   $.Entities[2] missing; $.ModelVersion mismatch

3) comprehendmedical-infer-rxnorm-medications#task#1, InferRxNorm:
   $.Entities[0] missing — expected the metformin entity with Id 13, Score 0.821601390838623, Attributes ids 14/15/16 (Score 0.8617406487464905, RelationshipScore 0.8813977241516113/0.8672217726707458/0.8672217726707458) and RxNormConcepts [861007 0.3430459499359131, 860975 0.027012230828404427, 6809 0.01818265020847321, 1807917 0.007255574688315392, 861819 0.005996042862534523]; got Id 1, Score 0.8399999737739563, Attributes ids 2/3/4 with Scores 0.9660000205039978/0.8999999761581421/0.9359999895095825 and RelationshipScores 0.949999988079071/0.7899999618530273/0.7099999785423279, and NO RxNormConcepts member
   $.Entities[1] and $.ModelVersion also mismatch

4) comprehendmedical-infer-snomedct-concepts#task#1, InferSNOMEDCT (70+ keys), including:
   $.Entities[0].Attributes[0].SNOMEDCTConcepts[2].Code expected '258199000' ('Type 3 (qualifier value)'), got '237599002' ('Insulin treated type 2 diabetes mellitus (disorder)')
   $.Entities[0].Attributes[0].SNOMEDCTConcepts[3].Code expected '410657003' ('Type (attribute)'), got '422034002' ('Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)')
   $.Entities[0].Attributes[0].SNOMEDCTConcepts[4] missing (expected 405751000 'Diabetes type (observable entity)', Score 0.014690077863633633)
   $.Entities[0].SNOMEDCTConcepts[2].Code expected '422014003' ('Disorder due to type 2 diabetes mellitus (disorder)'), got '237599002'
   $.Entities[0].Attributes[0].Score expected 0.7172441482543945, got 0.9359999895095825; .RelationshipScore expected 0.6795811653137207, got 0.949999988079071
   $.Entities[2].Attributes[0].SNOMEDCTConcepts and $.Entities[2].Attributes[1].SNOMEDCTConcepts mismatch; $.Entities[3].Category/.Type/.Text/.EndOffset/.Traits[0]/.Attributes[0..2] mismatch; $.Entities[4] and $.Entities[5] missing; $.SNOMEDCTDetails.VersionDate and $.ModelVersion mismatch

Source of the synthesized values in the checkout: services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/src/ops/detect_phi.rs lines 1-25 (documents the rule/lexicon engine and that it reuses `crate::ops::infer_icd10_cm`'s tokenizer, lexicon matching and confidence weights) and line 115 (`const MODEL_VERSION: &str = "1.1.0";`, serialized at lines 1848 and 1973); the sibling handlers are src/ops/infer_icd10_cm.rs, src/ops/infer_rx_norm.rs and src/ops/infer_snomedct.rs.

Smithy consulted (services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json): DetectPHI/InferICD10CM/InferRxNorm/InferSNOMEDCT signatures and errors; shapes Entity, ICD10CMConcept, RxNormConcept, SNOMEDCTConcept, SNOMEDCTDetails.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator (admin health answers 200, data listener accepts).
2. Replay trace set simparity-wire-aws-v1 (`replay_wire_corpus`); all four comprehendmedical clusters below diverge.
3. Cause 1 — fixture comprehendmedical-detect-phi-note, step task#1: POST the recorded DetectPHI request (X-Amz-Target ComprehendMedical_20181030.DetectPHI) with the fixture's clinical note as `Text`. Response is 200; compare $.Entities[*].Score with the recording — all six differ and the confidence ordering is not preserved.
4. Cause 2 — fixture comprehendmedical-infer-icd10cm-conditions, step task#1: POST the recorded InferICD10CM request. Response is 200; $.Entities[1].ICD10CMConcepts[3].Code is 'I11.9' instead of 'I13.0', $.Entities[2] is absent, every Score and $.ModelVersion differ.
5. Cause 3 — fixture comprehendmedical-infer-rxnorm-medications, step task#1: POST the recorded InferRxNorm request. Response is 200 but $.Entities[0] has no RxNormConcepts member, its Id/Attribute Ids are 1..4 instead of 13..16, and its Scores/RelationshipScores differ.
6. Cause 4 — fixture comprehendmedical-infer-snomedct-concepts, step task#1: POST the recorded InferSNOMEDCT request. Response is 200 but the SNOMEDCTConcepts codes/descriptions differ at most ranks, two attributes have no SNOMEDCTConcepts, $.Entities[4] and $.Entities[5] are absent, and $.SNOMEDCTDetails.VersionDate and $.ModelVersion differ.
7. Each request is stateless and the fixture text is fixed, so repeating any step reproduces the same divergence.
