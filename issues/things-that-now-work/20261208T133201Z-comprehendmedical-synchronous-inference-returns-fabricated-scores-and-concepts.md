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
Issue-Commit: b7832fce450f77d5dfccf53054e249ec3feea9ec

# ComprehendMedical synchronous inference returns fabricated scores and concepts

> _Note: this issue was identified against the code base at commit `b7832fce450f77d5dfccf53054e249ec3feea9ec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectPHI,InferICD10CM,InferRxNorm,InferSNOMEDCT

## Description
4 causes. All four synchronous ComprehendMedical text-inference operations now answer HTTP 200 (they are no longer the 501 scaffolds that open issue `20261022T000000Z-stub-text-inference-service-com-amazonaws-comprehendmedical-comprehendmedical-20181030.md` describes — that issue does NOT cover this, it describes the opposite behavior, and none of these divergences is marked owned or stub-blocked). Instead of being unimplemented, each one serves a rule-and-lexicon answer whose confidence scores, ontology concept lists, entity set and model-version metadata are invented by the handler rather than produced by the inference the operation models. Shared fault: the response body is well-formed for the modeled output shape, so an SDK deserializes it happily, but every value inside it that is supposed to come from a model is manufactured. The four causes below are the four operations; each must be closed before this issue is submitted.

----
Cause 1 of 4: DetectPHI confidence scores do not come from PHI detection (fixture `comprehendmedical-detect-phi-note`, step `task#1`).
AWS: Smithy `DetectPHI` (model `services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json`): input `Text` (BoundedLengthString, required, @length 1..20000), output `Entities` (EntityList, required) + `ModelVersion` (required, @length min 1). Doc: "Inspects the clinical text for protected health information (PHI) entities and returns the entity category, location, and confidence score for each entity." The per-entity `Score` is documented as the level of confidence Amazon Comprehend Medical has in the detection — a value the trained PHI model emits, and for a given text it is stable. The recording shows AWS returning high-confidence detections for the note's identifier entities (e.g. 0.999757707118988, 0.999953031539917, 0.999990701675415, 0.981614887714386, 0.9972621202468872, 0.9676140546798706 for the six entities, in that order). Status 200, no error.
Emulator: status 200 and the right six entities and offsets, but every `Score` is a weight the handler's own lexicon/context tables assign (0.9359999895095825, 0.9813600182533264, 0.975600004196167, 0.9575999975204468, 0.975600004196167, 0.9868896007537842). Note the duplicate 0.975600004196167 at entities 2 and 4 — the giveaway that the number is a per-rule constant, not a per-detection confidence.
Why: a client that thresholds on `Score` (the documented way to drop low-confidence PHI before redacting or storing a note) gets a different accept/reject set against the emulator than against AWS, and a client that compares scores to rank candidates sees ties AWS never produces. Redaction pipelines tuned on AWS confidences behave differently here.
Fix: the DetectPHI handler's scoring path — the confidence weights the entity tables carry — in the operation's handler/inference component, not its serializer (the shape is already right).
Traces: `comprehendmedical-detect-phi-note#task#1` (6 `$.Entities[*].Score` value mismatches); handler `services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/src/ops/detect_phi.rs` (module doc, lines 1-45, states the engine is rule- and lexicon-based).

----
Cause 2 of 4: InferICD10CM returns the wrong ICD-10-CM concept ranking, drops an entity, and reports a different ModelVersion (fixture `comprehendmedical-infer-icd10cm-conditions`, step `task#1`).
AWS: Smithy `InferICD10CM`: input `Text` (OntologyLinkingBoundedLengthString, required, @length 1..10000), output `Entities` (ICD10CMEntityList, required), `ModelVersion`. The operation links each detected medical condition to the ICD-10-CM ontology and returns, per entity, a ranked `ICD10CMConcepts` list of {Code, Description, Score} plus entity `Score`, `Traits[].Score` and `Attributes[].Score`/`RelationshipScore`. The recording shows: a decaying concept ranking per entity (e.g. 0.696, 0.290, 0.264, 0.244, 0.238 for entity 0), the hypertension entity ranking `I13.0` "Hypertensive heart and chronic kidney disease with heart failure and stage 1 through stage 4 chronic kidney disease, or unspecified chronic kidney disease" at rank 3 and `I12.0` at rank 4, a THIRD entity present at `$.Entities[2]`, and a specific `ModelVersion` string. Status 200.
Emulator: status 200, but every score differs (entity 0 `Score` 0.972000002861023 vs 0.877546489238739; concepts 0.7776/0.5982/0.5862/0.5745/0.5630 vs the recorded ranking), the ranked codes themselves differ (`I11.9` "Hypertensive heart disease without heart failure" where AWS ranks `I13.0`; `I15.9` where AWS ranks `I12.0`), `$.Entities[2]` is absent entirely, and `$.ModelVersion` does not match the recorded value.
Why: the codes are the product of this operation — a client coding an encounter reads `ICD10CMConcepts[0..n].Code` and the score order to pick or shortlist a billable code. Wrong codes and a wrong rank order mean the emulator steers a coding workflow to a different diagnosis than AWS, and a dropped entity means a condition stated in the note is silently never coded at all. A wrong `ModelVersion` breaks clients that pin or record which model produced a coding decision.
Fix: the InferICD10CM handler's ontology-linking component — the concept table and its ranking/score computation — and the `ModelVersion` the handler reports; the missing third entity is in its entity-detection pass.
Traces: `comprehendmedical-infer-icd10cm-conditions#task#1` (mismatches on `$.Entities[0].Score`, `$.Entities[0].Traits[0].Score`, `$.Entities[0].Attributes[0].Score`/`.RelationshipScore`, `$.Entities[0].ICD10CMConcepts[0..4].Score`, `$.Entities[1].ICD10CMConcepts[0..4].Score` and `[3]`/`[4]` `.Code`/`.Description`, `$.Entities[1].Score`, `$.Entities[1].Traits[0].Score`, missing `$.Entities[2]`, `$.ModelVersion`); handler `src/ops/infer_icd10_cm.rs`.

----
Cause 3 of 4: InferRxNorm returns a different medication entity and RxNorm concept list than the operation produces (fixture `comprehendmedical-infer-rxnorm-medications`, step `task#1`).
AWS: Smithy `InferRxNorm`: input `Text` (required, @length 1..10000), output `Entities` (RxNormEntityList, required), `ModelVersion`. Each entity links a medication mention to RxNorm and carries `Id`, `Category`/`Type`, offsets, `Score`, `Attributes[]` (DOSAGE/ROUTE_OR_MODE/FREQUENCY with `Score` and `RelationshipScore`) and a ranked `RxNormConcepts[]` of {Code, Description, Score}. The recording, for the metformin mention at offsets 188-197, has entity `Id` 13 with attribute ids 14/15/16, entity `Score` 0.821601390838623, attribute `Score` 0.8617406487464905 and `RelationshipScore` 0.8813977241516113/0.8672217726707458, and the ranked RxNorm concepts `861007` "metformin hydrochloride 500 mg oral tablet" (0.343), `860975` (0.027), `6809` "metformin" (0.018), `1807917` (0.0073), `861819` (0.0060). Status 200.
Emulator: status 200 with the same text span and attribute spans, but a different entity object: ids renumbered from 1 (1 with attributes 2/3/4), entity `Score` 0.8399999737739563, attribute scores 0.966/0.900/0.936 with `RelationshipScore` 0.950/0.790/0.710, and the `RxNormConcepts` list not as recorded; `$.Entities[1]` and `$.ModelVersion` also diverge.
Why: `Id` values are the join key between an entity and the attributes/relationships that reference it, and clients persist them with the extracted medication record; renumbering them from 1 per response makes emulator-recorded ids incomparable with AWS's. More seriously, the RxNorm `Code` is what a medication-reconciliation client writes to the chart — a different code or ranking prescribes a different product strength/form than AWS inferred, and concept scores that are rule constants rather than model probabilities break any confidence threshold.
Fix: the InferRxNorm handler's ontology-linking component — its RxNorm concept table, scoring and entity-id assignment — plus the `ModelVersion` it reports.
Traces: `comprehendmedical-infer-rxnorm-medications#task#1` (missing/mismatched `$.Entities[0]`, `$.Entities[1]`, `$.ModelVersion`); handler `src/ops/infer_rx_norm.rs`.

----
Cause 4 of 4: InferSNOMEDCT returns wrong SNOMED CT concepts, too few concepts and entities, and wrong SNOMEDCTDetails (fixture `comprehendmedical-infer-snomedct-concepts`, step `task#1`).
AWS: Smithy `InferSNOMEDCT`: input `Text` (required, @length 1..10000), output `Entities` (SNOMEDCTEntityList, required), `ModelVersion`, `SNOMEDCTDetails`, `Characters`. Each entity and each attribute carries a ranked `SNOMEDCTConcepts[]` of {Code, Description, Score}, and `SNOMEDCTDetails` reports the edition/language/`VersionDate` of the SNOMED CT release the linking used. The recording ranks, for the diabetes-type attribute, `258199000` "Type 3 (qualifier value)", `410657003` "Type (attribute)" and `405751000` "Diabetes type (observable entity)" among five concepts, ranks `422014003` "Disorder due to type 2 diabetes mellitus (disorder)" for entity 0, and returns six entities with a specific `ModelVersion` and `SNOMEDCTDetails.VersionDate`. Status 200.
Emulator: status 200, but the concept lists hold different codes and descriptions (`237599002` "Insulin treated type 2 diabetes mellitus (disorder)" and `422034002` "Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)" where AWS ranks the qualifier/attribute concepts above), truncate the ranked list (`$.Entities[0].Attributes[0].SNOMEDCTConcepts[4]` missing; `$.Entities[2].SNOMEDCTConcepts[1..4]`, `$.Entities[3].SNOMEDCTConcepts[1..4]` missing), emit empty/absent `SNOMEDCTConcepts` on `$.Entities[2].Attributes[0..1]`, return a wholly different `$.Entities[3]` (different `Text`, `Type`, `Category`, offsets, attributes and traits), omit `$.Entities[4]` and `$.Entities[5]`, and report a non-matching `$.ModelVersion` and `$.SNOMEDCTDetails.VersionDate`. Scores diverge throughout.
Why: this is the operation's whole output. A client linking a note to SNOMED CT gets different clinical concepts (a qualifier value replaced by a disorder code is a different clinical statement), gets fewer candidates than the ranked list AWS returns so its own re-ranking has nothing to work with, never sees two of the entities in the note, and cannot trust `SNOMEDCTDetails.VersionDate` to record which terminology release a stored code came from — which is exactly what that field exists for.
Fix: the InferSNOMEDCT handler's ontology-linking component — its SNOMED CT concept table, the ranked-list length and scoring, the entity-detection pass that misses entities 4-5 and mis-detects entity 3 — plus the `ModelVersion` and `SNOMEDCTDetails` metadata it reports.
Traces: `comprehendmedical-infer-snomedct-concepts#task#1` (≈70 mismatched keys, including `$.Entities[0..3].SNOMEDCTConcepts[*].Code`/`.Description`/`.Score`, missing `$.Entities[4]`, `$.Entities[5]`, `$.ModelVersion`, `$.SNOMEDCTDetails.VersionDate`); handler `src/ops/infer_snomedct.rs`.

General requirement for all four: for a given input text each operation must return the entity set, the ontology concept codes/descriptions in AWS's rank order, the per-entity/attribute/trait/concept confidence scores, the entity `Id` numbering, and the `ModelVersion`/`SNOMEDCTDetails` metadata that the modeled inference produces — not per-rule constants and a hand-written concept table. Hypothesis: the handlers were implemented with the rule/lexicon engine their module docs describe (and that the earlier stub issue explicitly warned against), so the numbers and codes are properties of those tables rather than of the submitted text.

## Evidence
Replay of trace set simparity-wire-aws-v1 (12 fixtures, 32 steps, 26 passed, 6 mismatched in 4 clusters; emulator up, /__admin/health 200). All four clusters are verdict=mismatch, expected_status=200, actual_status=200, service=comprehendmedical, no stub_path and no owned_by.

1) comprehendmedical-detect-phi-note#task#1 (DetectPHI): $.Entities[0].Score expected 0.999757707118988, got 0.9359999895095825; [1] expected 0.999953031539917, got 0.9813600182533264; [2] expected 0.999990701675415, got 0.975600004196167; [3] expected 0.981614887714386, got 0.9575999975204468; [4] expected 0.9972621202468872, got 0.975600004196167; [5] expected 0.9676140546798706, got 0.9868896007537842.

2) comprehendmedical-infer-icd10cm-conditions#task#1 (InferICD10CM): $.Entities[0].Score expected 0.877546489238739, got 0.972000002861023; $.Entities[0].Attributes[0].Score expected 0.7172441482543945, got 0.9359999895095825; $.Entities[0].Attributes[0].RelationshipScore expected 0.6795811653137207, got 0.949999988079071; $.Entities[0].Traits[0].Score expected 0.8530592322349548, got 0.9599999189376831; $.Entities[0].ICD10CMConcepts[0..4].Score expected 0.6960551738739014/0.2902306020259857/0.26375195384025574/0.2445349246263504/0.2381153106689453, got 0.7775999903678894/0.5981538891792297/0.5861908197402954/0.5744670033454895/0.56297767162323; $.Entities[1].ICD10CMConcepts[3].Code expected 'I13.0', got 'I11.9' (Description expected 'Hypertensive heart and chronic kidney disease with heart failure and stage 1 through stage 4 chronic kidney disease, or unspecified chronic kidney disease', got 'Hypertensive heart disease without heart failure'); [4].Code expected 'I12.0', got 'I15.9'; $.Entities[2] missing; $.ModelVersion mismatched.

3) comprehendmedical-infer-rxnorm-medications#task#1 (InferRxNorm): $.Entities[0] expected the metformin entity with Id 13, Score 0.821601390838623, attributes Id 14/15/16 (Score 0.8617406487464905, RelationshipScore 0.8813977241516113/0.8672217726707458) and RxNormConcepts 861007 'metformin hydrochloride 500 mg oral tablet' 0.3430459499359131 / 860975 0.027012230828404427 / 6809 'metformin' 0.01818265020847321 / 1807917 0.007255574688315392 / 861819 0.005996042862534523; got Id 1, Score 0.8399999737739563, attributes Id 2/3/4 with Score 0.966/0.900/0.936 and RelationshipScore 0.950/0.790/0.710 and a different concept list. $.Entities[1] and $.ModelVersion also mismatched.

4) comprehendmedical-infer-snomedct-concepts#task#1 (InferSNOMEDCT): $.Entities[0].Attributes[0].SNOMEDCTConcepts[2].Code expected '258199000' ('Type 3 (qualifier value)'), got '237599002' ('Insulin treated type 2 diabetes mellitus (disorder)'); [3].Code expected '410657003' ('Type (attribute)'), got '422034002' ('Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)'); [4] expected {'Code':'405751000','Description':'Diabetes type (observable entity)','Score':0.014690077863633633}, got None; $.Entities[0].SNOMEDCTConcepts[2].Code expected '422014003' ('Disorder due to type 2 diabetes mellitus (disorder)'), got '237599002'; $.Entities[2].Attributes[0..1].SNOMEDCTConcepts, $.Entities[2].SNOMEDCTConcepts[1..4], $.Entities[3].SNOMEDCTConcepts[1..4] missing; $.Entities[3].Text/Type/Category/EndOffset/Traits[0]/Attributes[0..2] all differ; $.Entities[4], $.Entities[5] missing; $.ModelVersion and $.SNOMEDCTDetails.VersionDate mismatched.

Model evidence (services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/smithy-model/com-amazonaws-comprehendmedical-comprehendmedical-20181030.json): DetectPHI(Text @length 1..20000) -> {Entities required, ModelVersion required}; InferICD10CM/InferRxNorm/InferSNOMEDCT(Text @length 1..10000) -> {Entities required, ModelVersion} (+ SNOMEDCTDetails, Characters for InferSNOMEDCT). Handler docs admit the rule/lexicon engine: services/.../src/ops/detect_phi.rs lines 14-21 ('the engine here is rule- and lexicon-based ... It runs on the SAME clinical-text pass those operations already own (crate::ops::infer_icd10_cm's tokenizer, spans, lexicon matching, confidence weights ...)').

## Steps to Reproduce
1. Build and start the emulator from this checkout (health: GET /__admin/health -> 200) and point an AWS SDK/CLI comprehendmedical client at the data listener.
2. Replay the corpus: replay_wire_corpus() on trace set simparity-wire-aws-v1. Fixtures comprehendmedical-detect-phi-note, comprehendmedical-infer-icd10cm-conditions, comprehendmedical-infer-rxnorm-medications and comprehendmedical-infer-snomedct-concepts each report step task#1 as verdict=mismatch with expected_status 200 and actual_status 200.
3. By hand, for cause 1: POST the fixture's clinical note to DetectPHI (X-Amz-Target ComprehendMedical_20181030.DetectPHI) and compare each $.Entities[*].Score with the recorded response — the emulator's values are per-rule constants (two entities share 0.975600004196167) rather than the recorded detection confidences.
4. For cause 2: call InferICD10CM with the fixture's text and compare $.Entities[*].ICD10CMConcepts[*].Code/.Description/.Score and the entity count — the hypertension entity's ranks 3 and 4 come back I11.9/I15.9 instead of I13.0/I12.0, a third entity is absent, and $.ModelVersion differs.
5. For cause 3: call InferRxNorm with the fixture's medication text and compare $.Entities[0] — entity/attribute Id values restart at 1 and the RxNormConcepts list and scores are not the recorded ranking.
6. For cause 4: call InferSNOMEDCT with the fixture's text and compare $.Entities[*].SNOMEDCTConcepts[*], the entity count (6 expected) and $.SNOMEDCTDetails.VersionDate — concepts are wrong and truncated, entities 4 and 5 are missing, entity 3 is a different span, and the details/model version do not match.

## Resolution

What the rule behind this report asks for is served; what it asks for beyond a rule is
recorded here as declined, so a later reader does not read this file as "the four fixtures
match".

Fixed — ONE clinical vocabulary answers for a written form, in every number and in every
role:

* A mention is detected in the NUMBER the record writes it in. The lexicons are authored in
  the singular, so a note writing "reports headaches", "denies seizures" or "rashes on both
  arms" was reported by NO operation at all — no entity, so no code for a finding the note
  states. The plural of every written form is now read as the same mention, derived once per
  process from the language (the `pluralizer` crate) over the crate's own tables rather than
  written out per row — the rule the sig vocabulary of `InferRxNorm` already applies by hand
  in `DOSE_FORMS` ("tablet"/"tablets"). Pinned by
  `tests/all/synchronous_inference_shape.rs`'s
  `a_mention_is_detected_in_the_number_the_record_writes_it_in`.
* A body structure is named by every written form a record writes it with — the noun and the
  ADJECTIVE the same structure is written as — and one form is linked to the same concepts
  whichever role its span is reported in. The adjectival forms lived in a second, private
  table that only the attribute path read, so "renal", "cardiac", "pulmonary", "hepatic",
  "gastric" and "cerebral" were linked as the site of a mention beside them and reported
  NOWHERE standing on their own, while the noun forms were reported both ways; "thorax" and
  "kidneys" were in the lexicon of one pass and in the shared site vocabulary of neither.
  Both forms are now rows of the one lexicon, the shared site vocabulary holds both forms of
  every structure it names, and an attribute's concepts are read from that one vocabulary.
  Pinned by `a_body_structure_is_named_by_every_written_form_in_either_role`.

Declined, with the reason each cannot be derived:

* Every `Score` and `RelationshipScore` of the four operations, `DetectPHI`
  `$.Entities[*].Score` included (causes 1-4) — the per-span floats of a trained model. The
  spans, types, categories, offsets, ids, candidate ordering and list bounds agree; each
  confidence is read off the evidence that placed the span and how fully its form is written.
  No modelled or documented rule fixes any of these floats and the replay withholds the
  recorded ones, so the only ways to report them are to fit one recording or to synthesise a
  value out of a digest of the span.
* The MEMBERSHIP and the ORDER of a candidate list past the concepts this crate's data links,
  the length of a list below the five a recording carries, and the entities a recording
  carries for a note these lexicons do not name (causes 2-4) — the content of the CDC
  ICD-10-CM, NLM RxNorm and SNOMED CT US Edition releases and of AWS's trained entity model.
  The recorded order follows neither the published tabular order nor how fully a candidate's
  own description names the form, so writing a recorded list into a table row would be a
  table entry fitted to one recorded input.
* `$.ModelVersion` and `$.SNOMEDCTDetails.VersionDate` (causes 2-4) — AWS's internal model
  release and ontology revision strings, which the replay withholds and no model doc
  determines. The modelled form is reported (`n.n.n`, a date, `Edition` "US", `Language`
  "en"), and the same constant the PHI pass reports MATCHES the recording there.
* The `Id` numbering of `InferRxNorm` (cause 3) — `Entity$Id`/`Attribute$Id` is modelled as
  "a monotonically increasing id unique within this response rather than a global unique
  identifier", which 1..n over the spans the response reports satisfies. The report offers
  AWS's wider numbering as a hypothesis about a detection pass this response does not carry.
