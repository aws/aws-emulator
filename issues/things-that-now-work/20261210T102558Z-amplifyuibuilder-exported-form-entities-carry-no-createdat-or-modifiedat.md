Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-export-forms-reflects-environment-set
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm7f4cf8b4"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realContactForm7f4cf8b4"].modifiedAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteForm816bf0d9"].createdAt
Issue-Key: amplifyuibuilder|ExportForms|2xx->2xx|$.entities[name="Sim2realNoteForm816bf0d9"].modifiedAt
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: d38d58ebc7331955246246b6943c15bf67450338

# Exported form entities carry no createdAt or modifiedAt timestamps

> _Note: this issue was identified against the code base at commit `d38d58ebc7331955246246b6943c15bf67450338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExportForms

## Description
This issue carries ONE cause.

Cause 1 of 1: the ExportForms 200 page projects every exported form without the createdAt/modifiedAt pair the recorded wire returns, for every entity on the page (the replay addresses each entity by its generated form name, but the rule is name-independent: EVERY exported entity is missing both members).

AWS: recorded behavior only. The on-disk Smithy model cannot state this requirement - smithy_query query=shape shape=Form on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json declares only appId, environmentName, id, name, formActionType, style, dataType, fields, sectionalElements, schemaVersion, tags, cta and labelDecorator, with no timestamp member at all; ExportForms itself is GET /export/app/{appId}/environment/{environmentName}/forms returning entities: FormList (@required) with code 200. The recording nevertheless shows every entity of an ExportForms 200 carrying a createdAt and a modifiedAt rendered as date-time strings. Only the PRESENCE and the date-time shape of those two members is the requirement; the recorded instants (and the recorded form names) are per-run values and are not part of it. Status is 200 on both sides and no error code or message is involved.

Emulator: the 200 page is served with both members absent from each exported entity. Replay reports, once per form on the page, '$.entities[name="<formName>"].createdAt: missing (expected <shaped-not-asserted>, got None)' and the same line for .modifiedAt - four assertions for the two forms the fixture exported.

Why: an export is what a client checks into a project, diffs against a previous export or orders by age. With no createdAt/modifiedAt a client reading the export cannot tell a freshly created form from one untouched for weeks, cannot sort or filter an export by time, and gets a null/absent field where AWS hands it a timestamp - so any client that reads form provenance off an export breaks against the emulator while working against AWS.

Fix: the form record and its projection - StoredForm and StoredForm::to_form in services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs, which hold no created_at/modified_at for a form at all (the record's own doc states that Form models no timestamps 'so none is held') - must keep and project a created instant stamped at CreateForm and a modified instant restamped at UpdateForm, and the Form output schema the ExportForms page serializer walks must emit both as date-time members. The ExportForms handler itself only needs to report what the projection carries.

Relation to open issues (none of which carries this step's replay key - this cluster's owned_by came back empty, so this failure is gated by nothing): 20261209T132111Z-amplifyuibuilder-form-and-component-projections-omit-the-createdat-and.md, 20261209T174521Z-amplifyuibuilder-exportforms-entities-omit-createdat-and-modifiedat-for-every.md, 20261209T213429Z-amplifyuibuilder-exportforms-page-projects-every-exported-form-without-createdat.md, 20261209T225940Z-amplifyuibuilder-storedform-keeps-no-timestamps-so-exported-forms-lack.md, 20261210T043226Z-amplifyuibuilder-exportforms-omits-both-form-timestamps-because-to-form.md and 20261210T084617Z-amplifyuibuilder-exportforms-named-entity-page-omits-createdat-and-modifiedat.md all describe this same root cause, but their recorded replay keys pin the PER-RUN form names of earlier runs (entities[name="Sim2realContactForma934bded"], entities[name="Sim2realContactForm1270b039"], ...), so this run's cluster - whose generated form names are Sim2realNoteForm816bf0d9 and Sim2realContactForm7f4cf8b4 - matched none of them and was reported un-owned again. One fix to StoredForm plus the Form projection closes this issue and all of those; key the fix on the entity-name-independent rule (every exported form entity carries both timestamps), never on a recorded form name, otherwise the next run re-opens it under new names.

Traces: amplifyuibuilder-export-forms-reflects-environment-set#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, score_pct 59.4). Cluster divergence_key service=amplifyuibuilder|ExportForms|status=200->200|keys=$.entities[name="Sim2realContactForm7f4cf8b4"].createdAt,$.entities[name="Sim2realContactForm7f4cf8b4"].modifiedAt,$.entities[name="Sim2realNoteForm816bf0d9"].createdAt,$.entities[name="Sim2realNoteForm816bf0d9"].modifiedAt; verdict mismatch; expected_status 200 / actual_status 200; affected_count 1; stub_path empty; owned_by empty.

detail, verbatim:
  $.entities[name="Sim2realNoteForm816bf0d9"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realNoteForm816bf0d9"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm7f4cf8b4"].createdAt: missing (expected '<shaped-not-asserted>', got None)
  $.entities[name="Sim2realContactForm7f4cf8b4"].modifiedAt: missing (expected '<shaped-not-asserted>', got None)

The two form names above are per-run generated values that only identify WHICH entity of the page each assertion addresses; the requirement is that every entity of the page carries createdAt and modifiedAt, not these names and not any particular instant.

Expected (AWS, recorded): each ExportForms entity carries createdAt and modifiedAt as date-time strings.
Actual (emulator): each entity carries neither member (both resolve to None).

Model evidence: smithy_query query=shape shape=Form -> no createdAt/modifiedAt member declared, hence 'recorded behavior only'. Code evidence: services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/src/state.rs - StoredForm (struct at ~line 656) holds no created_at/modified_at field, its doc states Form models no timestamps 'so none is held', and StoredForm::to_form (~line 688) projects appId, environmentName, id, name, formActionType ... and no timestamp.

## Steps to Reproduce
1. POST /app/{appId}/environment/{environmentName}/forms twice with valid formToCreate bodies naming two different forms -> two 200s.
2. GET /export/app/{appId}/environment/{environmentName}/forms -> 200 with both forms in entities[].
3. Inspect each entity of the page: neither carries createdAt nor modifiedAt, where the recorded AWS response carries both date-time members on every entity.
Or: replay fixture amplifyuibuilder-export-forms-reflects-environment-set and inspect step task#4.
