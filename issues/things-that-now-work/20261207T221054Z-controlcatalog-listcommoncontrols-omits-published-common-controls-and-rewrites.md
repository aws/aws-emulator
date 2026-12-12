Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-common-controls
Issue-Step: task#20
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6mn0c6gjithof5ehkf20ot45"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/8h6ihjjoy6hwwk7sba1ex4yr4"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/9z28p820q5jdcbs4l6u0jrbjs"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/1iqk9nq631bzekw37u2lltruq"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/415gx5sriza6sq2jtmxdkby1u"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6t8w2wjlti9bo06g9ouomz7al"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/avq8a325v0wcin32ggdolysoc"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/b8915d977654c090bc21833d9"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/c2h49as2hqd6saatmiba3zle8"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"]
Issue-Commit: 416227b247223a884a35613073be6f81f1f65271

# controlcatalog ListCommonControls omits published common controls and rewrites their text

> _Note: this issue was identified against the code base at commit `416227b247223a884a35613073be6f81f1f65271`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommonControls

## Description
This issue bundles 2 causes sharing ONE fault: the common-control records the emulator serves for a given CommonControlFilter are not the published catalog records. In one cause the right ARNs come back but their `Description` text is replaced with a short paraphrase; in the other the published common controls for the filter are absent altogether and an element with a synthesised hex id is served in their place. Both are 200 -> 200 mismatches on `$.CommonControls`, so status and envelope are correct and only the catalog content diverges.

AWS: Smithy `ListCommonControls` -> POST /common-controls, output `CommonControls` REQUIRED (list of CommonControlSummary). `CommonControlSummary` requires `Arn` (pattern `^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$`), `Name` "The name of the common control", `Description` "The description of the common control", `Domain`, `Objective`, `CreateTime` and `LastUpdateTime`. A common control's Name and Description are fixed catalog-published text for its ARN — there is no request- or state-derived variable part in them — so any wording difference is a defect, and the ARN must be the catalog-assigned id, not a generated one. The specific published strings and the set of common controls under a given objective are recorded behavior only; the recorded response is the requirement.
Emulator: HTTP 200 with paraphrased Description strings (Cause 1) and with the filter's published common controls missing plus a hex-id element present (Cause 2).
Why: ListCommonControls is how a client enumerates the framework-independent control vocabulary it maps its own controls onto. Paraphrased descriptions make every poll look like the catalog changed and cause wrong control text to be re-published to auditors; missing common controls make the mapping target disappear, and a hex-id entry is a reference that no other controlcatalog call resolves, so a client following it gets a dangling link rather than an error.
Fix: the ListCommonControls handler's common-control state/seed table (the Description column of the affected rows, and the rows missing for the filtered domain/objective) plus the filter-resolution path in that handler; ARNs must come from the catalog-assigned ids rather than being minted. The envelope serializes correctly, so this is state, not serialization.
Traces: the 2 fixture steps named per cause below, both on fixture `controlcatalog-catalog-list-common-controls`.

Cause 1 of 2: encryption-related common controls returned with rewritten Description text.
  AWS: recorded response gives, for `arn:aws:controlcatalog:::common-control/6mn0c6gjithof5ehkf20ot45`, Description 'Define appropriate standards and algorithms for encrypting and decrypting data. This involves identification of authorized encryption protocols based on data sensitivity, security requirements, and implementation considerations.'; for `.../8h6ihjjoy6hwwk7sba1ex4yr4`, 'Define, document, and implement encryption processes and solutions to protect data at rest with appropriate cryptographic methods, strengths, and key management practices. This includes the use of both logical and disk-level encryption mechanisms.'; for `.../9z28p820q5jdcbs4l6u0jrbjs`, 'Define, document, and implement encryption policies, processes, and solutions to secure data in transit via any communication mechanisms, and enforce the use of secure platforms, applications, and tools when transmitting or sharing data between systems and parties, and over trusted and untrusted networks.'
  Emulator: the same three ARNs come back with one-sentence substitutes — 'Require current protocol versions and cipher suites, and refuse the ones that are no longer considered safe.', 'Require server-side encryption for data held by storage services.' and 'Require TLS for connections that carry data between endpoints.' respectively. These are not abbreviations of the published text; they state narrower, different requirements (e.g. the published at-rest control covers logical AND disk-level encryption and key management, while the substitute covers only server-side encryption by storage services).
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-common-controls#task#20.

Cause 2 of 2: the cryptographic-key-management common controls are missing from the filtered page, with a hex-id element in their place.
  AWS: recorded response for this filter contains the published key-management common controls, including `.../common-control/c2h49as2hqd6saatmiba3zle8` ('Key generation' — 'Create new cryptographic keys based on established criteria, such as key length and randomness. Use appropriate cryptographic methods to generate strong and unique keys.'), `.../1iqk9nq631bzekw37u2lltruq` ('Key distribution'), `.../415gx5sriza6sq2jtmxdkby1u` ('Key storage'), plus `.../2yc35ur3imug41z6r0vzz6oap`, `.../6t8w2wjlti9bo06g9ouomz7al`, `.../avq8a325v0wcin32ggdolysoc` and `.../e3f0gb7mtp8fs0b81vqx882w1`, each with Domain 'Data protection' (arn .../domain/884eyhr622uy73h6i1mjb9lfb) and Objective 'Cryptographic key management' (arn .../objective/bfdbiwlvw3h0qvaeom9s1hrha) and CreateTime/LastUpdateTime 1710288000.0.
  Emulator: none of those seven elements is present (each compares as missing/None), while an element under `arn:aws:controlcatalog:::common-control/b8915d977654c090bc21833d9` — a 25-character hex id, not a catalog-assigned common-control id — is served instead.
  Why / Fix: as above; a client enumerating the key-management objective finds it empty while holding a reference nothing resolves.
  Traces: controlcatalog-catalog-list-common-controls#task#41.

Relation to open issues: two ListCommonControls issues are open — "ListCommonControls returns an empty CommonControls list for every objective filter" and "controlcatalog ListCommonControls rewrites published common-control Name and Description text" — and a third, "ListCommonControls: the invalid-filter ValidationException message omits AWS's downstream-exception envelope suffix", covers the error path. The replay reported BOTH clusters above as unowned: neither open issue carries these replay keys (the rewrite issue owns task#5 of this fixture, the empty-list issue owns task#2/#7/#8/#10/#13/#14 and their clusters). Cause 1 here is a distinct set of ARNs from the rewrite issue's, and Cause 2 is a partial-omission-plus-hex-id case rather than a wholly empty list, so closing either open issue leaves these two failing.

## Evidence
Both clusters are verdict=mismatch with expected_status 200 and actual_status 200, affected_count 1 each; only `$.CommonControls` contents diverge.

1. task#20 — three Description value_mismatches:
   $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6mn0c6gjithof5ehkf20ot45"].Description: expected 'Define appropriate standards and algorithms for encrypting and decrypting data. This involves identification of authorized encryption protocols based on data sensitivity, security requirements, and implementation considerations.', got 'Require current protocol versions and cipher suites, and refuse the ones that are no longer considered safe.'
   $.CommonControls[Arn=".../8h6ihjjoy6hwwk7sba1ex4yr4"].Description: expected 'Define, document, and implement encryption processes and solutions to protect data at rest with appropriate cryptographic methods, strengths, and key management practices. This includes the use of both logical and disk-level encryption mechanisms.', got 'Require server-side encryption for data held by storage services.'
   $.CommonControls[Arn=".../9z28p820q5jdcbs4l6u0jrbjs"].Description: expected 'Define, document, and implement encryption policies, processes, and solutions to secure data in transit via any communication mechanisms, and enforce the use of secure platforms, applications, and tools when transmitting or sharing data between systems and parties, and over trusted and untrusted networks.', got 'Require TLS for connections that carry data between endpoints.'
2. task#41 — eight divergent keys. Missing (expected {...}, got None): $.CommonControls[Arn=".../c2h49as2hqd6saatmiba3zle8"] (Name 'Key generation', Domain 'Data protection', Objective 'Cryptographic key management', CreateTime/LastUpdateTime 1710288000.0), [Arn=".../1iqk9nq631bzekw37u2lltruq"] (Name 'Key distribution'), [Arn=".../415gx5sriza6sq2jtmxdkby1u"] (Name 'Key storage'), [Arn=".../2yc35ur3imug41z6r0vzz6oap"], [Arn=".../6t8w2wjlti9bo06g9ouomz7al"], [Arn=".../avq8a325v0wcin32ggdolysoc"], [Arn=".../e3f0gb7mtp8fs0b81vqx882w1"]. Present where nothing published is: $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/b8915d977654c090bc21833d9"].

Model citation: smithy_query operation=ListCommonControls -> POST /common-controls, http code 200, output `CommonControls` required (CommonControlSummaryList), paginated {NextToken, MaxResults range 1..100, items CommonControls}, errors AccessDeniedException 403 / InternalServerException 500 / ThrottlingException 429 / ValidationException 400. smithy_query shape=CommonControlSummary -> required `Arn` (pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$, length 41..2048), required `Name`, required `Description`, required `Domain`, required `Objective`, required `CreateTime`, required `LastUpdateTime`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus().
2. Fixture `controlcatalog-catalog-list-common-controls` drives POST /common-controls (controlcatalog ListCommonControls) across the common-control catalog, one step per CommonControlFilter.
3. For the representative, run step `task#20`. The emulator answers HTTP 200; match the returned `$.CommonControls` elements by `Arn` and compare `Description` against the recorded response for `6mn0c6gjithof5ehkf20ot45`, `8h6ihjjoy6hwwk7sba1ex4yr4` and `9z28p820q5jdcbs4l6u0jrbjs`. Each comes back as a single short sentence in place of the published multi-sentence text.
4. Run step `task#41` of the same fixture. The seven published key-management common controls listed in the evidence are absent from the returned list, and an element whose Arn id is the hex string `b8915d977654c090bc21833d9` is present instead.
5. Both steps return HTTP 200 with a well-formed ListCommonControlsResponse, so the divergence is only visible by matching elements on `Arn` and comparing the record contents — never by status.
