Issue-Source: trace-sweep-divergence
Issue-Trace: braket-search-and-inspect-devices
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: braket-search-and-inspect-devices
Issue-Shape-Id: com.amazonaws.braket#Braket
Issue-Key: braket|GetDevice|2xx->2xx|$.deviceCapabilities
Issue-Finder-Service: com.amazonaws.braket#Braket
Issue-Trace-Services: com.amazonaws.braket#Braket
Issue-Commit: a3fa80b779fa3781386864b46583eeb3103558d7

# GetDevice deviceCapabilities tail diverges: exported deviceParameters schema carries no descriptions

> _Note: this issue was identified against the code base at commit `a3fa80b779fa3781386864b46583eeb3103558d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDevice

## Description
Cause 1 of 1: GetDevice answers HTTP 200 for a published device with the correct envelope, the correct status and the correct media type, but the `deviceCapabilities` member it carries is not that device's published device-schema document, so the member compares unequal as a whole text. Fixture braket-search-and-inspect-devices, step task#2 - GetDevice on the Amazon Braket state-vector simulator (arn:aws:braket:::device/quantum-simulator/amazon/sv1). Replay reports `$.deviceCapabilities: value_mismatch`, expected status 200 / actual status 200, divergence key `service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities`, affected_count 1, stub_path empty and owned_by empty (so neither stub-blocked nor owned by an open issue).

AWS: Smithy (services/service-com-amazonaws-braket-braket/smithy-model/com-amazonaws-braket-braket.json) models GetDevice as GET /device/{deviceArn} with success code 200 (codeDefaulted: true) and errors AccessDeniedException 403, InternalServiceException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400. Its output member `deviceCapabilities` targets `JsonValue`, is @required and carries @mediaType("application/json"); the model fixes only that the member is present and is a JSON document and says NOTHING about the document inside it, so the document's contents are RECORDED BEHAVIOR ONLY. What the recording shows is the device's published Braket device-schema capability document carried verbatim as that member's string value: a `service` section (braketSchemaHeader `braket.device_schema.device_service_properties` v1, executionWindows, shotsRange, deviceCost {price, unit}, deviceDocumentation {imageUrl, summary, externalDocumentationUrl}, updatedAt), an `action` map keyed by action type whose entries carry that action schema's members, a `deviceParameters` section holding the device's published device-parameters schema EXPORTED from the schema package's model, the document-level `braketSchemaHeader` naming the capability schema of the device's family, and the device's own computing-properties section (`paradigm` for a gate-model device). Because the member is published TEXT that clients cache, fingerprint and diff, its member set, its member ORDER and the framing between its tokens are all part of what AWS serves. In the recorded document the schema names, section keys, the action-schema vocabulary (gate catalog, the two pragma lists, maximumQubitArrays/maximumClassicalArrays, forbiddenArrayOperations) and the exported schema's own documentation text are the document's FIXED text, while the per-device values (shot range, deviceCost price and unit, summary, imageUrl, updatedAt, qubit count) are taken from the catalog row of the device the request names. No status, error code or error message is at issue here: both sides answer 200 with no error and every other member of the response matches.

Emulator: answers 200 with a `deviceCapabilities` string whose TEXT is not that document. The handler does not compose anything per request - it copies the stored string through unchanged (src/ops/get_device.rs, the GetDeviceResponse construction) - and the string is composed per seed row by `crate::state::capabilities_document` (src/state.rs:1756-1815), which renders `service`, one `action` entry per action type (`action_properties`, src/state.rs:1916-1971), `deviceParameters` (`device_parameters_schema`, src/state.rs:1892-1897), the document-level `braketSchemaHeader` and then the computing-properties section, all written out through src/state/published_capability_framing.rs (one space after every member-name colon and every separating comma, nothing else between tokens - which is the framing the recorded text shows). serde_json's preserve_order is on for this crate, so insertion order is the published order.

Where the difference is NOT: the replay prints the expected document's leading text and the current composer reproduces that prefix - the whole `service` section in the recorded order (this device's seeded shotsRange [0, 100000], deviceCost {price 0.075, unit "minute"}, the summary, the fingerprinted imageUrl, the externalDocumentationUrl built from the developer-guide device page and the simulator anchor, updatedAt "2022-06-22T10:18:00"), and the `braket.ir.openqasm.program` entry's `version` ["1.0"], `actionType`, `supportedOperations`, `supportedPragmas`, `forbiddenPragmas`, `maximumQubitArrays` 1, `maximumClassicalArrays` 1 and `forbiddenArrayOperations`. The replay detail clips the expected text inside `forbiddenArrayOperations` and never prints the actual document, so the divergence lies in the sections the printed prefix stops before: the remainder of each action entry, the second (`braket.ir.jaqcd.program`) action entry, the exported `deviceParameters` schema, the document-level `braketSchemaHeader` and the `paradigm` section.

Hypothesis (not stated by the model and not printed by the replay, so a fixer must diff the tail against the recording rather than take it as given): the exported `deviceParameters` schema omits the `description` text a schema exported from a Braket device-schema model carries. src/state/published_device_parameters.rs:76-125 composes the section as an exported model schema (title / type / properties / required / definitions, each described member titled from its own name by `member_title`, a member described by a reference alone carrying that reference alone, and no JSON Schema dialect declared) but carries NO `description` for the exported model, for either model under `definitions`, or for any described member. That documentation text belongs to the device-schema PACKAGE, so it is fixed text of the published document and identical for every device, not a per-run or per-account value. The immediately preceding, now-resolved report on this member recorded exactly this as the residue it deliberately did not invent text for after it corrected the action entry's member order. The other unverified tail sections, in the order a diff should check them, are: the constraint flags now emitted directly after `forbiddenArrayOperations` in the order requiresAllQubitsMeasurement, supportPhysicalQubits, requiresContiguousQubitIndices, supportsPartialVerbatimBox, supportsUnassignedMeasurements, disabledQubitRewiringSupported followed by `supportedResultTypes` closing the entry (src/state.rs:1946-1969); the legacy `braket.ir.jaqcd.program` entry; the document-level `braketSchemaHeader` (`capabilities_schema`, src/state.rs:1840-1847); and the `paradigm` section (`device_properties`, `device_properties_schema`).

Why: the capability document is the contract a Braket client reads BEFORE it submits anything. The Braket SDK and any client that validates locally decide from it which operations, pragmas and result types a program may use, how many shots each result type needs, and whether its own `deviceParameters` document will be accepted - the `deviceParameters` section in particular is what a client validates its parameters document against. A section that is not the published exported schema makes a client build a parameters document the service then refuses, or refuse one it would have accepted; and because the member is published text, a client that caches, fingerprints or diffs the document sees a document nobody published.

Fix: the capability-document composer in the braket service's state module - `capabilities_document` and the section helpers it calls (`action_properties`, `supported_result_types`, `action_result_types`, `published_operations`, `pragmas`, `device_parameters_schema`, `device_properties`, `capabilities_schema`, `device_properties_schema`), the exported-schema builder in src/state/published_device_parameters.rs, and the seed rows they read. Every published device's document must be reproduced as published - member set, member order, the exported schema's documentation text and the framing included. This is not a handler, serializer or state-mutation defect: the handler serves the stored string verbatim and the response envelope, status and media type are already correct.

History: every earlier issue on this member is RESOLVED, so none covers this failure - 20261225T080956Z-braket-getdevice-devicecapabilities-tail-after-forbiddenarrayoperations-is-not-the.md (fixed; its resolution note took the member-order hypothesis, states the `description` residue still diverges and asks for a later report to reopen it), and before it 20261221T155127Z, 20261220T095920Z, 20261216T010551Z, 20261211T151057Z, 20261208T124138Z, 20261128T191634Z, 20261124T121559Z, 20261103T044954Z and 20261022T061137Z. The one OPEN braket issue, 20261119T014646Z-braket-204-no-content-answers-omit-the-content.md, is about the `content-length` header on the 204 tag mutations and does not touch this document.

Traces: braket-search-and-inspect-devices#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up: /__admin/health answered 200 and the :37693 data listener accepts): 39 steps total, 37 passed, 2 mismatched, 0 errored, 0 blocked, score 94.9%, 1 divergence cluster, bootstrap_signal false, 1 not-implemented operation whose issue is filed separately.

Cluster (net-new; stub_path empty, owned_by empty):
  fixture_id: braket-search-and-inspect-devices
  step_key:   task#2
  service:    braket
  operation:  GetDevice
  verdict:    mismatch
  expected_status 200 / actual_status 200
  divergence_key: service=braket|GetDevice|status=200->200|keys=$.deviceCapabilities
  detail: $.deviceCapabilities: value_mismatch
  affected: braket-search-and-inspect-devices#task#2 (affected_count 1)

Expected (recorded), as the replay detail prints it before clipping, is the published capability document beginning:
'{"service": {"braketSchemaHeader": {"name": "braket.device_schema.device_service_properties", "version": "1"}, "executionWindows": [{"executionDay": "Everyday", "windowStartHour": "00:00:00", "windowEndHour": "23:59:59"}], "shotsRange": [0, 100000], "deviceCost": {"price": 0.075, "unit": "minute"}, "deviceDocumentation": {"imageUrl": "https://d1.awsstatic.com/about-aws/whats-new/lpm-assets/services/SiteMerch_Qx_Editorial-reInvent.d5a91c3e3fa666a2c33b8a912c21d1cb4ef270fb.png", "summary": "Amazon Braket state vector simulator", "externalDocumentationUrl": "https://docs.aws.amazon.com/braket/latest/developerguide/braket-devices.html#choose-a-simulator"}, "updatedAt": "2022-06-22T10:18:00"}, "action": {"braket.ir.openqasm.program": {"version": ["1.0"], "actionType": "braket.ir.openqasm.program", "supportedOperations": ["barrier", "ccnot", "cnot", "cphaseshift", "cphaseshift00", "cphaseshift01", "cphaseshift10", "cswap", "cy", "cz", "ecr", "h", "i", "iswap", "pswap", "phaseshift", "rx", "ry", "rz", "s", "si", "swap", "t", "ti", "v", "vi", "x", "xx", "xy", "y", "yy", "z", "zz", "gpi", "gpi2", "ms"], "supportedPragmas": ["braket_unitary_matrix", "braket_basis_rotation", "braket_result_type_sample", "braket_result_type_expectation", "braket_result_type_variance", "braket_result_type_probability", "braket_result_type_amplitude", "braket_result_type_adjoint_gradient"], "forbiddenPragmas": ["braket_result_type_state_vector", "braket_result_type_density_matrix", "braket_noise_amplitude_damping", "braket_noise_bit_flip", "braket_noise_depolarizing", "braket_noise_kraus", "braket_noise_pauli_channel", "braket_noise_generalized_amplitude_damping", "braket_noise_phase_flip", "braket_noise_phase_damping", "braket_noise_two_qubit_dephasing", "braket_noise_two_qubit_depolarizing"], "maximumQubitArrays": 1, "maximumClassicalArrays": 1, "forbiddenArrayOperations": ["concatenation", "negativeIndex", "range", "rangeWithStep", "slicing", "sel...'
and continues with the remaining published sections. The detail clips there and never prints the actual document, so the tail must be diffed against the recording itself.

Actual (emulator): HTTP 200, correct response shape, correct @mediaType, but $.deviceCapabilities carries a different document text, so the whole member compares unequal.

Code evidence that the quoted prefix is not where the difference is, and that the composer is the component at fault (paths relative to services/service-com-amazonaws-braket-braket/):
- src/ops/get_device.rs - the handler copies `device.device_capabilities` through verbatim; nothing is composed per request.
- src/state.rs:1756-1815 - `capabilities_document` composes service / action / deviceParameters / braketSchemaHeader / computing-properties in the recorded section order and writes the result through the published framing.
- src/state.rs:1916-1971 - `action_properties`: version, actionType, supportedOperations, supportedPragmas, forbiddenPragmas, maximumQubitArrays, maximumClassicalArrays, forbiddenArrayOperations (all matching the recorded prefix), then the six constraint flags directly after the array limits in the order requiresAllQubitsMeasurement, supportPhysicalQubits, requiresContiguousQubitIndices, supportsPartialVerbatimBox, supportsUnassignedMeasurements, disabledQubitRewiringSupported, then `supportedResultTypes` last - the order the previous, now-resolved report's fix installed.
- src/state.rs:1985-2014 (`published_operations`) and :2039-2059 (`supported_result_types`) - the operation catalog and the per-result-type observables/minShots/maxShots.
- src/state.rs:1892-1897 (`device_parameters_schema`) and src/state/published_device_parameters.rs:76-125 (`published_schema`) - the exported `deviceParameters` schema: title per model, a title per described member, a default beside a reference where the model carries one, a bare `$ref` where it does not, no dialect - and NO `description` on the exported model, on either defined model (BraketSchemaHeader, GateModelParameters) or on any described member. That absence is the standing hypothesis.
- src/state.rs:1840-1847 (`capabilities_schema`), :1823-1831 (`device_properties_section`) and :1853-1859 (`device_properties_schema`) - the document-level header and the still-unverified computing-properties section.
- src/state/published_capability_framing.rs - the published framing (one space after each colon and comma, nothing else between tokens), which the recorded text shows.

Every value quoted here is this device's published catalog value or the schema package's fixed text; no request id, clock time, host, port, generated name or per-run id takes part in the comparison.

## Steps to Reproduce
1. git_clone the repository and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus). One divergence cluster is reported.
3. Fixture braket-search-and-inspect-devices, step task#2: GET /device/arn%3Aaws%3Abraket%3A%3A%3Adevice%2Fquantum-simulator%2Famazon%2Fsv1 (GetDevice on the published Amazon Braket state-vector simulator), after the SearchDevices step that precedes it.
4. The emulator answers HTTP 200. Take the response body's `deviceCapabilities` string as TEXT (not as a parsed document) and compare it with the recorded one; replay reports `$.deviceCapabilities: value_mismatch` with both statuses 200.
5. Diff the two documents from the first byte AFTER the `forbiddenArrayOperations` member of the `braket.ir.openqasm.program` entry - everything up to and including that member already agrees with the printed expected prefix. Check, in order: the remainder of the OpenQASM entry (the constraint flags and `supportedResultTypes`); the `braket.ir.jaqcd.program` entry; the `deviceParameters` exported schema - its member set, its titles, and whether the exported model, each model under `definitions` and each described member carry a `description` the emulator never emits; then the document-level `braketSchemaHeader`; then the `paradigm` section.
6. Compare the raw text, not parsed values: member ORDER and the inter-token framing are part of the published document.
7. Expected after a fix: the body's `deviceCapabilities` text equals the published document for that device byte for byte, and step task#2 passes (39/39 steps, no divergence cluster).

## Resolution (what was fixed, and what the replay still withholds)

The hypothesis this report names was taken, over EVERY published device rather than the
cited one: the `deviceParameters` section is a schema exported from a Braket device-schema
model, and an exported schema publishes the DOCUMENTATION the schema package carries for
every model it states — the exported model and each model under `definitions` — directly
after that model's title. The section used to carry titles, types, properties, required and
definitions and no documentation at all
(`src/state/published_device_parameters.rs`, `published_schema`); it now carries, beside
each title, the package's text for that model: a summary, the `Attributes:` block naming the
members a document of the model carries, and an `Examples:` block showing a document of that
model being read back. The exported model's text names the device's OWN parameters-schema
name and the model that name designates, so it differs per device, while the text of the two
models the section defines (`BraketSchemaHeader`, `GateModelParameters`) is the package's and
identical in every device's section. No described member carries documentation: the package
documents a model's members in the model's own `Attributes:` block, not per member.

Pinned by `an_exported_schema_carries_the_documentation_of_every_model_it_states`
(`src/state/published_device_parameters.rs`), which walks every model of every published
device's section, asserts each carries the documentation of the model it describes, that the
documentation names every member a document of the model cannot leave out, that the exported
model's example states that device's own parameters-schema name, and that the text of a
model the package defines is one text across the whole inventory.

Residue: the replay withholds the recorded `deviceCapabilities` text and this report's
printed expected text is clipped inside `forbiddenArrayOperations`, so byte equality of the
whole member cannot be confirmed from the replay — the key
`braket|GetDevice|2xx->2xx|$.deviceCapabilities` is still reported as diverging. The other
tail sections (the OpenQASM constraint flags and `supportedResultTypes`, the legacy
`braket.ir.jaqcd.program` entry, the document-level `braketSchemaHeader` and the `paradigm`
section) were re-read against the published device-schema layout and left unchanged: nothing
in the recording is printed that contradicts them. A later report that carries more of the
recorded tail should reopen this one.
