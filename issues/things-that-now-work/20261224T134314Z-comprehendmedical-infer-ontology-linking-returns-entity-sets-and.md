Issue-Source: trace-sweep-divergence
Issue-Trace: comprehendmedical-infer-icd10cm-conditions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: comprehendmedical-infer-icd10cm-conditions comprehendmedical-infer-rxnorm-medications comprehendmedical-infer-snomedct-concepts
Issue-Shape-Id: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Key: comprehendmedical|InferICD10CM|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferRxNorm|2xx->2xx|$.ModelVersion
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Attributes[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Category
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].EndOffset
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Code
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].SNOMEDCTConcepts[*].Description
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Text
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Traits[*]
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.Entities[*].Type
Issue-Key: comprehendmedical|InferSNOMEDCT|2xx->2xx|$.SNOMEDCTDetails.VersionDate
Issue-Finder-Service: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Trace-Services: com.amazonaws.comprehendmedical#ComprehendMedical_20181030
Issue-Commit: bb79efeda41c528db30d051f975a58a71dd96fbf

# ComprehendMedical Infer* ontology linking returns entity sets and concept lists that diverge from AWS

> _Note: this issue was identified against the code base at commit `bb79efeda41c528db30d051f975a58a71dd96fbf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InferICD10CM

## Description
The three synchronous ontology-linking operations of ComprehendMedical (InferICD10CM, InferRxNorm, InferSNOMEDCT) are now implemented over the in-process rule/lexicon pass documented at the head of services/service-com-amazonaws-comprehendmedical-comprehendmedical-20181030/src/ops/infer_icd10_cm.rs. They answer HTTP 200 with a modelled-valid body, but for the SAME clinical text that AWS was recorded answering, the body the emulator builds is a different analysis: it finds a different set of entities, numbers them differently, omits the ontology concept linking that is the entire point of these operations, decorates attributes with members AWS does not send, and reports ontology/model version metadata of its own. This is one defect in the shared linking pass and its three per-ontology lexicons, surfacing once per operation.

NOTE ON SCOPE: the open issue `20261022T000000Z-stub-text-inference-service-com-amazonaws-comprehendmedical-comprehendmedical-20181030.md` describes these operations as still answering 501 NotImplemented. That is no longer what happens — the replay shows 200 with content — so that issue does NOT cover the divergences below; they are the fidelity of the implementation that landed since. The per-entity `Score` / `RelationshipScore` floats are model probabilities that no rule engine can reproduce and are NOT what is being reported here; the reportable part is the structure: which entities are present, how they are numbered, whether the ontology concept lists are populated, which members attributes carry, and the version metadata.

Cause 1 of 3: InferICD10CM omits the recorded medical-condition entity and sends no ICD10CMConcepts (fixture comprehendmedical-infer-icd10cm-conditions, step task#1).
AWS: Smithy InferICD10CM -> InferICD10CMResponse.Entities (required, ICD10CMEntityList). Each ICD10CMEntity carries Id ("a monotonically increasing id unique within this response"), Text, Category (MEDICAL_CONDITION), Type (DX_NAME | TIME_EXPRESSION), BeginOffset/EndOffset, Traits and ICD10CMConcepts — "The ICD-10-CM concepts that the entity could refer to, along with a score indicating the likelihood of the match." ICD10CMAttribute models Category as "either of DX_NAME or TIME_EXPRESSION" and RelationshipType as "either of OVERLAP or SYSTEM_ORGAN_SITE". The recorded 200 response for this text carries the condition mention at Entities[2] with Id 9, a populated ICD10CMConcepts list (R07.9 "Chest pain, unspecified", M79.602 "Pain in left arm", R07.89, M79.632, M79.603, descending Score), a SYMPTOM trait, and attributes that carry only Type/Score/RelationshipScore/Id/BeginOffset/EndOffset/Text/Traits.
Emulator: the entity the recording has at Entities[2] is absent from that position — the emulator's list is a different set with different numbering (the same "chest pain" span comes back as Id 5 instead of Id 9, with its attributes numbered 6,7,... instead of 8,10,11,12), it carries NO ICD10CMConcepts member at all, and each attribute additionally carries `Category` and `RelationshipType` set to the attribute's own Type (e.g. a SYSTEM_ORGAN_SITE attribute is emitted with `"Category": "DX_NAME", "RelationshipType": "SYSTEM_ORGAN_SITE"`), which the recorded response does not send and which cannot be right for attribute types outside {OVERLAP, SYSTEM_ORGAN_SITE}.
Why: a client that reads entity.ICD10CMConcepts[0].Code to obtain the linked ICD-10-CM billing code gets nothing from the emulator, so any code that consumes the linking result (coding, claim assembly, review queues) silently sees an unlinked entity rather than an error; one that correlates attributes to entities by Id gets a numbering that does not match the one AWS produces for the same text; one that switches on attribute.RelationshipType sees a value outside the two the model documents.
Fix: the InferICD10CM handler's response mapping and its condition lexicon — populate ICD10CMConcepts from the lexicon entry's code list in descending Score order, emit Category/RelationshipType only where AWS does and only with modelled values, and make the shared pass number entities and attributes over one monotonically increasing sequence across the whole response.
Traces: comprehendmedical-infer-icd10cm-conditions#task#1 (diff key $.Entities[2]).

Cause 2 of 3: InferRxNorm omits the recorded medication entities, sends no RxNormConcepts, and reports a different ModelVersion (fixture comprehendmedical-infer-rxnorm-medications, step task#1).
AWS: Smithy InferRxNorm -> InferRxNormResponse.Entities (required, RxNormEntityList) plus ModelVersion. Each RxNormEntity carries RxNormConcepts, the RxNorm concept codes the medication mention links to, descending by Score; RxNormAttribute models exactly Type/Score/RelationshipScore/Id/BeginOffset/EndOffset/Text/Traits and nothing else. The recorded 200 response carries the generic-name mention at Entities[0] with Id 13, dosage/route/frequency attributes numbered 14,15,16, and an RxNormConcepts list (861007 "metformin hydrochloride 500 mg oral tablet", 860975, 6809 "metformin", 1807917, 861819), and a ModelVersion string of its own.
Emulator: Entities[0] and Entities[1] are not the recorded entities — numbering restarts at Id 1 with attributes 2,3,4 — no RxNormConcepts member is emitted for any entity, and ModelVersion differs from the recorded value.
Why: InferRxNorm exists to turn a medication mention into an RxNorm code; a client gets the mention with no code, so medication reconciliation against an RxNorm vocabulary finds nothing and reports the drug as unmatched rather than failing loudly. Clients that pin or log the analysis ModelVersion record a version AWS never served.
Fix: the InferRxNorm handler's response mapping and its medication lexicon — populate RxNormConcepts, share the response-wide id sequence, and serve the ModelVersion the service reports for this ontology.
Traces: comprehendmedical-infer-rxnorm-medications#task#1 (diff keys $.Entities[0], $.Entities[1], $.ModelVersion).

Cause 3 of 3: InferSNOMEDCT ranks the wrong SNOMED-CT concepts, truncates the concept lists, drops entities, and reports a different SNOMEDCTDetails.VersionDate (fixture comprehendmedical-infer-snomedct-concepts, step task#1).
AWS: Smithy InferSNOMEDCT -> InferSNOMEDCTResponse.Entities (required), SNOMEDCTDetails and Characters. SNOMEDCTConcept is {Description, Code, Score} — "the SNOMED-CT concepts that the entity could refer to, along with a score indicating the likelihood of the match" — and SNOMEDCTDetails.VersionDate is "the version date of the SNOMED-CT ontology used". The recorded 200 response links each entity AND each attribute to a five-element concept list in descending Score (for the diabetes mention: ..., 422014003 "Disorder due to type 2 diabetes mellitus (disorder)", 472969004 "History of diabetes mellitus type 2 (situation)", 237599002 "Insulin treated type 2 diabetes mellitus (disorder)"; for the hypertension mention: 161501007 "History of hypertension (situation)", 160357008, ...), and reports a specific ontology VersionDate.
Emulator: from rank 1 onward the concept codes and descriptions differ per rank (e.g. the entity's rank-2 concept comes back as 237599002 "Insulin treated type 2 diabetes mellitus (disorder)" where AWS ranks 422014003 "Disorder due to type 2 diabetes mellitus (disorder)", and rank 4 comes back as 46635009 "Diabetes mellitus type 1 (disorder)" — a different disease from the one in the text); the lists are short, so Entities[*].SNOMEDCTConcepts[4] and some attribute SNOMEDCTConcepts lists are missing entirely; entity 3 comes back with a different Text/Type/Category/EndOffset and no attributes, and entities 4 and 5 are absent; and SNOMEDCTDetails.VersionDate differs from the recorded one.
Why: the top-ranked concept is what a client stores as "the" linked SNOMED-CT code, so a client gets a code for a different clinical concept than AWS would have linked (type 1 vs type 2 diabetes), silently mis-coding the record; clients that read a fixed number of candidate concepts index past the end of the short list; entities present in the text are never reported at all; and the ontology VersionDate a client records does not identify the ontology AWS used.
Fix: the InferSNOMEDCT handler's concept-ranking and its SNOMED-CT lexicon/terminology table (the per-mention candidate list and its ordering), the shared clinical-text pass's entity enumeration, and the SNOMEDCTDetails serializer that fills VersionDate.
Traces: comprehendmedical-infer-snomedct-concepts#task#1 (diff keys $.Entities[0..5].SNOMEDCTConcepts[*].Code/.Description, $.Entities[0].Attributes[0].SNOMEDCTConcepts[*], $.Entities[3].*, $.Entities[4], $.Entities[5], $.SNOMEDCTDetails.VersionDate).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200): 32 steps, 27 passed, 5 mismatched, 3 divergence clusters — all three on service `comprehendmedical`, verdict `mismatch`, expected_status 200 / actual_status 200 (so the status line is right and only the body diverges). No cluster carried a `stub_path` or an `owned_by`, i.e. none of the three is covered by an already-filed issue.

Cause 1 — fixture comprehendmedical-infer-icd10cm-conditions, step task#1, operation InferICD10CM:
  expected 200, actual 200; detail: "$.Entities[2]: missing (expected {'Attributes': [...], 'BeginOffset': 139, 'Category': 'MEDICAL_CONDITION', 'EndOffset': 149, 'ICD10CMConcepts': [{'Code': 'R07.9', 'Description': 'Chest pain, unspecified', ...}, {'Code': 'M79.602', ...}, {'Code': 'R07.89', ...}, {'Code': 'M79.632', ...}, {'Code': 'M79.603', ...}], 'Id': 9, 'Text': 'chest pain', 'Traits': [{'Name': 'SYMPTOM', ...}], 'Type': 'DX_NAME'}, got {'Id': 5, 'Text': 'chest pain', 'Category': 'MEDICAL_CONDITION', 'Type': 'DX_NAME', 'BeginOffset': 139, 'EndOffset': 149, 'Attributes': [{'Type': 'SYSTEM_ORGAN_SITE', 'Id': 6, ..., 'Category': 'DX_NAME', 'RelationshipType': 'SYSTEM_ORGAN_SITE'}, {'Type': 'QUALITY', 'Id': 7, ...}, ...]})".
  Expected: entity at index 2, Id 9, with a populated ICD10CMConcepts list and attributes bearing no Category/RelationshipType.
  Actual: a differently numbered entity (Id 5, attributes 6,7,...), NO ICD10CMConcepts member, and attributes carrying Category/RelationshipType echoing the attribute's own Type.

Cause 2 — fixture comprehendmedical-infer-rxnorm-medications, step task#1, operation InferRxNorm:
  expected 200, actual 200; divergence_key keys=$.Entities[0],$.Entities[1],$.ModelVersion; detail: "$.Entities[0]: missing (expected {... 'Id': 13, 'Text': 'metformin', 'Type': 'GENERIC_NAME', 'RxNormConcepts': [{'Code': '861007', 'Description': 'metformin hydrochloride 500 mg oral tablet', ...}, {'Code': '860975', ...}, {'Code': '6809', 'Description': 'metformin', ...}, {'Code': '1807917', ...}, {'Code': '861819', ...}], 'Attributes': [{'Id': 14, 'Text': '500 mg', 'Type': 'DOSAGE'}, {'Id': 15, 'Text': 'orally', 'Type': 'ROUTE_OR_MODE'}, {'Id': 16, 'Text': 'twice daily', 'Type': 'FREQUENCY'}]}, got {'Id': 1, 'Text': 'metformin', 'Type': 'GENERIC_NAME', ... 'Attributes': [{'Type': 'DOSAGE', 'Id': 2, ...}, {'Type': 'ROUTE_OR_MODE', 'Id': 3, ...}, {'Type': 'FREQUENCY', 'Id': 4, ...}]})".
  Expected: RxNormConcepts populated, ids continuing the response-wide sequence (13..16), recorded ModelVersion.
  Actual: no RxNormConcepts member, ids restarting at 1, different ModelVersion.

Cause 3 — fixture comprehendmedical-infer-snomedct-concepts, step task#1, operation InferSNOMEDCT:
  expected 200, actual 200; detail (value_mismatch per concept rank):
    $.Entities[0].SNOMEDCTConcepts[2].Code expected '422014003' got '237599002'; .Description expected 'Disorder due to type 2 diabetes mellitus (disorder)' got 'Insulin treated type 2 diabetes mellitus (disorder)'
    $.Entities[0].SNOMEDCTConcepts[3].Code expected '472969004' got '422034002'; .Description expected 'History of diabetes mellitus type 2 (situation)' got 'Diabetic retinopathy associated with type 2 diabetes mellitus (disorder)'
    $.Entities[0].SNOMEDCTConcepts[4].Code expected '237599002' got '46635009'; .Description expected 'Insulin treated type 2 diabetes mellitus (disorder)' got 'Diabetes mellitus type 1 (disorder)'
    $.Entities[0].Attributes[0].SNOMEDCTConcepts[2]/[3] value_mismatch and [4]: missing (expected {'Code': '405751000', 'Description': 'Diabetes type (observable entity)', ...}, got None)
    $.Entities[1].SNOMEDCTConcepts[1].Code expected '161501007' ('History of hypertension (situation)') got '59621000' ('Essential hypertension (disorder)'); [2] expected '160357008' got '31992008'
    plus, per divergence_key: $.Entities[2].SNOMEDCTConcepts[1..4] and $.Entities[2].Attributes[0|1].SNOMEDCTConcepts, $.Entities[3].{Attributes[0..3],Category,EndOffset,Text,Traits[0],Type,SNOMEDCTConcepts[0..4]}, $.Entities[4], $.Entities[5], $.SNOMEDCTDetails.VersionDate.
  Expected: five candidate concepts per entity and per attribute, descending Score, the recorded codes at each rank; six entities; the recorded ontology VersionDate.
  Actual: different codes/descriptions from rank 1 onward, short lists (rank-5 element absent), entity 3 reported with different text/type/offsets and no attributes, entities 4 and 5 absent, a different VersionDate.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (/__admin/health answers 200).
2. Replay trace set simparity-wire-aws-v1. Three clusters diverge, all on service `comprehendmedical`.
3. Cause 1: replay fixture `comprehendmedical-infer-icd10cm-conditions`, step `task#1` — or POST the step's clinical text to the emulator with X-Amz-Target ComprehendMedical_20181030.InferICD10CM. The response is 200; compare $.Entities against the recording: the condition entity recorded at Entities[2] (Id 9) is not there, no entity carries an ICD10CMConcepts member, and every attribute carries an extra Category/RelationshipType pair echoing its own Type.
4. Cause 2: replay fixture `comprehendmedical-infer-rxnorm-medications`, step `task#1` (X-Amz-Target ComprehendMedical_20181030.InferRxNorm). The response is 200; $.Entities[0] and $.Entities[1] are not the recorded entities (ids restart at 1 instead of continuing at 13), no entity carries RxNormConcepts, and $.ModelVersion differs from the recorded value.
5. Cause 3: replay fixture `comprehendmedical-infer-snomedct-concepts`, step `task#1` (X-Amz-Target ComprehendMedical_20181030.InferSNOMEDCT). The response is 200; walk $.Entities[*].SNOMEDCTConcepts and $.Entities[*].Attributes[*].SNOMEDCTConcepts — the code/description at each rank from index 1 onward differs from the recording, the lists are shorter than five, $.Entities[3] has different Text/Type/Category/EndOffset and no attributes, $.Entities[4] and $.Entities[5] are absent, and $.SNOMEDCTDetails.VersionDate differs.
6. Re-replay all three fixture steps after a fix; all three must pass.
