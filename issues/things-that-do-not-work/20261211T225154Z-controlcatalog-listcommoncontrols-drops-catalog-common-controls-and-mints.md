Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-common-controls
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/1b92fc8f0f9bc2edcebaddc01"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/7hlznelc19pgpar3vet4oikw2"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/8f75176d5d2ba2437cf60e37f"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/asgdyk4huc2ld6cparhji9b9k"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/be9b34f5d312c9f7e0103e88d"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/y9o7z5n7c1ddywbqm32d7mdc"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/11616c1ae5f6cdce2c1fc938c"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/1970d10c036ce13466ea5dcce"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/265b7e1c4b5053fe66c89d042"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4gywlbmv92f1ni0q3bs9xhmfp"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6756abef2ecb8255c12a33dbd"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/70b0wfs9xvqey2um7ev7ipm5i"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/7vr7xm03nj4wqp8ihz1stt8qe"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/c7bwq3g3wz18ex8m2xqgr77lj"]
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/dpxoc5djlpbcjf7ozson9va1c"]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 493edb5423543bebc8f84889084191d549e4c473

# controlcatalog ListCommonControls drops catalog common controls and mints hex-id ARNs

> _Note: this issue was identified against the code base at commit `493edb5423543bebc8f84889084191d549e4c473`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommonControls

## Description
This issue bundles 2 causes sharing ONE fault: for a given CommonControlFilter the emulator serves a hand-made substitute page instead of the published common-control records — the catalog-assigned common controls for the filtered domain/objective are absent, and in their place the response carries elements whose Arn id is a 25-character hexadecimal string that no catalog id ever is. Both causes are 200 -> 200 mismatches confined to $.CommonControls, so the HTTP status, the envelope and the pagination shape are correct and only the catalog content diverges.

AWS: Smithy ListCommonControls -> POST /common-controls, http code 200, output member `CommonControls` REQUIRED (CommonControlSummaryList), paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults range 1..100, items CommonControls}; modeled errors AccessDeniedException 403, InternalServerException 500, ThrottlingException 429, ValidationException 400. Smithy CommonControlSummary requires `Arn` (CommonControlArn, @length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$), `Name`, `Description`, `Domain` (AssociatedDomainSummary), `Objective` (AssociatedObjectiveSummary), `CreateTime` and `LastUpdateTime`. A common control's Arn, Name, Description, Domain and Objective are catalog-published facts keyed by that Arn: nothing in them is derived from the request or from account state, so there is no variable part a run may fill in differently and any difference is a defect. The particular membership of each objective is recorded behavior only — the recorded response is the requirement. The emulator's minted ids are lexically legal under the @pattern (hex is a subset of [0-9a-z]), so the model alone does not catch them; what makes them wrong is that they identify no catalog entity.

Emulator: HTTP 200 with the filter's published common controls missing (each compares as expected-{...} / got None) and hex-id elements present that the recording never contains.

Why: ListCommonControls is the call by which a client enumerates the framework-independent control vocabulary it maps its own controls onto, then feeds those ARNs to ListControlMappings/GetControl. A client relying on AWS's behavior concludes the objective it filtered on has no common controls, so the mapping target silently disappears and the control is reported unmapped rather than erroring; and the hex-id ARNs it does receive resolve to nothing in any other controlcatalog call, so following one yields a dangling reference instead of a clean failure. Because the status is 200 both times, nothing in the client's error handling fires.

Fix: the common-control seed/state table behind the ListCommonControls handler — the rows for the filtered domain/objective are absent and must be present with their catalog-assigned ids, and the ids served must come from that table rather than being generated. The filter-resolution path in the same handler is what selects the page. The response envelope and pagination serialize correctly, so this is state, not serialization.

Traces: fixture controlcatalog-catalog-list-common-controls, steps task#3 and task#26 (one per cause, named below).

Cause 1 of 2: the data-anonymization/tokenization/masking objective page omits its three published common controls and carries three hex-id elements instead.
  AWS: the recorded response for this filter contains arn:aws:controlcatalog:::common-control/7hlznelc19pgpar3vet4oikw2 (Name 'Masking techniques', Description 'Render sensitive data useless by enforcing appropriate techniques for masking sensitive data, including when viewing or displayed on screen.'), .../common-control/asgdyk4huc2ld6cparhji9b9k (Name 'Tokenization', Description 'Render sensitive data useless by enforcing the use of tokens to represent sensitive data.') and .../common-control/y9o7z5n7c1ddywbqm32d7mdc (Name 'Data anonymization', Description 'Enforce data sanitization techniques to render sensitive information useless by de-identifying it through anonymization and minimization strategies including generalization, suppression, and pseudonymization.'), each with Domain {Arn arn:aws:controlcatalog:::domain/884eyhr622uy73h6i1mjb9lfb, Name 'Data protection'}, Objective {Arn arn:aws:controlcatalog:::objective/3azzgv15si1e2ccfnil9nev0p, Name 'Data anonymization, tokenization, masking, and redaction'} and CreateTime/LastUpdateTime 1710288000.0.
  Emulator: none of those three elements is present. The diverging key set also names arn:aws:controlcatalog:::common-control/1b92fc8f0f9bc2edcebaddc01, .../8f75176d5d2ba2437cf60e37f and .../be9b34f5d312c9f7e0103e88d — 25-character hex ids, i.e. generated rather than catalog-assigned — which the emulator serves where nothing published is.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-common-controls#task#3.

Cause 2 of 2: the identity-management objective page omits its published common controls and carries four hex-id elements instead.
  AWS: the recorded response for this filter contains arn:aws:controlcatalog:::common-control/7vr7xm03nj4wqp8ihz1stt8qe (Name 'User and system account provisioning and de-provisioning', Description 'Implement procedures for creating and removing user and system accounts using identity management to enforce unique identities with minimum necessary entitlements for duties (least privilege). Enforce user attribution and accountability. Automate de-provisioning workflows where possible. Enforce identity re-use controls.'), .../common-control/dpxoc5djlpbcjf7ozson9va1c (Name 'Identity verification and proofing', Description 'Verify the identity of users before establishing, creating, modifying, or resetting access credentials, including user identities/accounts, tokens, passwords, pins, etc.'), .../common-control/c7bwq3g3wz18ex8m2xqgr77lj (just-in-time/approved temporary access), .../common-control/4gywlbmv92f1ni0q3bs9xhmfp and .../common-control/70b0wfs9xvqey2um7ev7ipm5i, each with Domain {Arn arn:aws:controlcatalog:::domain/avh1ncrx6oyndrbsv0rfywvat, Name 'Identity and access management'}, Objective {Arn arn:aws:controlcatalog:::objective/8z4woj2af765fxhlxc1cn7u4y, Name 'Identity management'} and CreateTime/LastUpdateTime 1710288000.0.
  Emulator: none of those five elements is present. In their place the diverging key set names arn:aws:controlcatalog:::common-control/11616c1ae5f6cdce2c1fc938c, .../1970d10c036ce13466ea5dcce, .../265b7e1c4b5053fe66c89d042 and .../6756abef2ecb8255c12a33dbd — again 25-character hex ids.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-common-controls#task#26.

Relation to open issues: three ListCommonControls issues are open — 'ListCommonControls returns an empty CommonControls list for every objective filter' (20261030T021409Z-...), 'controlcatalog ListCommonControls omits published common controls and rewrites their text' (20261207T221054Z-...) and 'ListCommonControls: the invalid-filter ValidationException message omits AWS's downstream-exception envelope suffix' (20261102T095923Z-..., error path only). The replay reports BOTH clusters above as unowned: no open issue carries these two replay keys. The empty-list issue owns task#2/#7/#8/#10/#13/#14 and their clusters (wholly empty pages), and the omits-and-rewrites issue owns task#20 and task#41 (a different ARN set); the two causes here are partial-omission-plus-minted-id pages on task#3 and task#26 for two further objectives. Closing any of those open issues therefore leaves these two steps failing.

## Evidence
Both clusters are verdict=mismatch, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty. Only $.CommonControls contents diverge; status, headers and envelope match.

1. controlcatalog-catalog-list-common-controls#task#3 — six diverging keys under $.CommonControls.
   Missing (expected {...}, got None):
     $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/7hlznelc19pgpar3vet4oikw2"] = {'Arn': 'arn:aws:controlcatalog:::common-control/7hlznelc19pgpar3vet4oikw2', 'CreateTime': 1710288000.0, 'Description': 'Render sensitive data useless by enforcing appropriate techniques for masking sensitive data, including when viewing or displayed on screen.', 'Domain': {'Arn': 'arn:aws:controlcatalog:::domain/884eyhr622uy73h6i1mjb9lfb', 'Name': 'Data protection'}, 'LastUpdateTime': 1710288000.0, 'Name': 'Masking techniques', 'Objective': {'Arn': 'arn:aws:controlcatalog:::objective/3azzgv15si1e2ccfnil9nev0p', 'Name': 'Data anonymization, tokenization, masking, and redaction'}}
     $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/asgdyk4huc2ld6cparhji9b9k"] = {... 'Description': 'Render sensitive data useless by enforcing the use of tokens to represent sensitive data.', 'Name': 'Tokenization', same Domain/Objective, CreateTime/LastUpdateTime 1710288000.0}
     $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/y9o7z5n7c1ddywbqm32d7mdc"] = {... 'Description': 'Enforce data sanitization techniques to render sensitive information useless by de-identifying it through anonymization and minimization strategies including generalization, suppression, and pseudonymization.', 'Name': 'Data anonymization', same Domain/Objective}
   Present where nothing published is (hex ids, not catalog-assigned):
     $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/1b92fc8f0f9bc2edcebaddc01"], [Arn=".../8f75176d5d2ba2437cf60e37f"], [Arn=".../be9b34f5d312c9f7e0103e88d"]

2. controlcatalog-catalog-list-common-controls#task#26 — nine diverging keys under $.CommonControls.
   Missing (expected {...}, got None):
     [Arn=".../common-control/7vr7xm03nj4wqp8ihz1stt8qe"] = {'CreateTime': 1710288000.0, 'Description': 'Implement procedures for creating and removing user and system accounts using identity management to enforce unique identities with minimum necessary entitlements for duties (least privilege). Enforce user attribution and accountability. Automate de-provisioning workflows where possible. Enforce identity re-use controls.', 'Domain': {'Arn': 'arn:aws:controlcatalog:::domain/avh1ncrx6oyndrbsv0rfywvat', 'Name': 'Identity and access management'}, 'LastUpdateTime': 1710288000.0, 'Name': 'User and system account provisioning and de-provisioning', 'Objective': {'Arn': 'arn:aws:controlcatalog:::objective/8z4woj2af765fxhlxc1cn7u4y', 'Name': 'Identity management'}}
     [Arn=".../common-control/dpxoc5djlpbcjf7ozson9va1c"] = {... 'Description': 'Verify the identity of users before establishing, creating, modifying, or resetting access credentials, including user identities/accounts, tokens, passwords, pins, etc.', 'Name': 'Identity verification and proofing', same Domain/Objective}
     [Arn=".../common-control/c7bwq3g3wz18ex8m2xqgr77lj"] = {... 'Description': 'Grant temporary, minimally necessary access to resources only when explicitly requested and approved for each use. Automate the access ...' , same Domain/Objective}
     [Arn=".../common-control/4gywlbmv92f1ni0q3bs9xhmfp"], [Arn=".../common-control/70b0wfs9xvqey2um7ev7ipm5i"]
   Present where nothing published is (hex ids):
     [Arn=".../common-control/11616c1ae5f6cdce2c1fc938c"], [Arn=".../common-control/1970d10c036ce13466ea5dcce"], [Arn=".../common-control/265b7e1c4b5053fe66c89d042"], [Arn=".../common-control/6756abef2ecb8255c12a33dbd"]

Model citation: smithy_query query=operation operation=ListCommonControls (model_path services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json) -> POST /common-controls, code 200, output CommonControls required (CommonControlSummaryList), paginated items CommonControls, MaxResults range 1..100, errors AccessDeniedException 403 / InternalServerException 500 / ThrottlingException 429 / ValidationException 400. smithy_query query=shape shape=CommonControlSummary -> required Arn (@length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$), Name, Description, Domain, Objective, CreateTime, LastUpdateTime.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from this checkout, then replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus().
2. Fixture controlcatalog-catalog-list-common-controls drives POST /common-controls (controlcatalog ListCommonControls) across the common-control catalog, one step per CommonControlFilter.
3. Representative: run step task#3. The emulator answers HTTP 200. Match the returned $.CommonControls elements by Arn: the three published entries 7hlznelc19pgpar3vet4oikw2 ('Masking techniques'), asgdyk4huc2ld6cparhji9b9k ('Tokenization') and y9o7z5n7c1ddywbqm32d7mdc ('Data anonymization') are absent, and three elements whose Arn ids are the hex strings 1b92fc8f0f9bc2edcebaddc01, 8f75176d5d2ba2437cf60e37f and be9b34f5d312c9f7e0103e88d are present instead.
4. Run step task#26 of the same fixture. Same comparison: the five published identity-management entries (7vr7xm03nj4wqp8ihz1stt8qe, dpxoc5djlpbcjf7ozson9va1c, c7bwq3g3wz18ex8m2xqgr77lj, 4gywlbmv92f1ni0q3bs9xhmfp, 70b0wfs9xvqey2um7ev7ipm5i) are absent and four hex-id elements (11616c1ae5f6cdce2c1fc938c, 1970d10c036ce13466ea5dcce, 265b7e1c4b5053fe66c89d042, 6756abef2ecb8255c12a33dbd) are present.
5. Both steps return HTTP 200 with a well-formed ListCommonControlsResponse, so the divergence is only visible by matching elements on Arn against the recorded response — never from the status code. Take any hex-id Arn from step 3 or 4 and pass it to another controlcatalog read: it resolves to no catalog entity.
