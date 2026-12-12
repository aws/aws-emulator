Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-common-controls
Issue-Step: task#41
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/1iqk9nq631bzekw37u2lltruq"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/415gx5sriza6sq2jtmxdkby1u"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6t8w2wjlti9bo06g9ouomz7al"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6t8w2wjlti9bo06g9ouomz7al"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/avq8a325v0wcin32ggdolysoc"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Name
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 1cb1a9744c3c436d40b7ccdb0193403ca351d3f2

# controlcatalog ListCommonControls serves reworded Descriptions and misassigned Names for the key-management objective page

> _Note: this issue was identified against the code base at commit `1cb1a9744c3c436d40b7ccdb0193403ca351d3f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommonControls

## Description
One cause (Cause 1 of 1). For the cryptographic-key-management CommonControlFilter, controlcatalog ListCommonControls answers HTTP 200 with the right page shape and the right catalog ARNs, but the Name and Description carried on those ARNs are not the published catalog text: every Description is a paraphrase of the published one, and on three of the ARNs the Name belongs to a different common control, so the ARN-to-record association itself is wrong.

Cause 1 of 1: $.CommonControls[].Name / $.CommonControls[].Description diverge on six catalog-assigned common-control ARNs in one ListCommonControls page (fixture controlcatalog-catalog-list-common-controls, step task#41). Nine keys diverge, all value_mismatch, status 200 -> 200.

AWS: Smithy ListCommonControls -> POST /common-controls, http code 200; output member CommonControls REQUIRED (CommonControlSummaryList); paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults @range 1..100, items CommonControls}; modeled errors AccessDeniedException 403, InternalServerException 500 (retryable), ThrottlingException 429, ValidationException 400. Smithy CommonControlSummary requires Arn (CommonControlArn, @length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$), Name, Description, Domain (AssociatedDomainSummary), Objective (AssociatedObjectiveSummary), CreateTime and LastUpdateTime; the member docs state Name is "The name of the common control" and Description is "The description of the common control". A common control's Name and Description are catalog-published facts keyed by its Arn: they are not derived from the request, from account state or from a clock, so there is no variable part a run may fill in differently and any textual difference is a defect. The exact per-ARN text is recorded behavior only - the recorded response for this filter is the requirement; for ARN arn:aws:controlcatalog:::common-control/6t8w2wjlti9bo06g9ouomz7al the recording publishes Name 'Key rotation' with Description 'Replace old or expired cryptographic keys with new ones to prevent unauthorized data access or compromise. Establish key rotation policies and procedures and selecting appropriate key rotation methods and schedule.', for .../1iqk9nq631bzekw37u2lltruq Description 'Securely distribute cryptographic keys to authorized users and devices. Select appropriate key distribution methods including secure protocols to prevent unauthorized access.', for .../415gx5sriza6sq2jtmxdkby1u Description 'Store cryptographic keys securely to prevent loss or theft. Select appropriate key storage mechanisms, such as hardware security modules or key management systems, and implement access controls to protect keys from unauthorized access.' and for .../avq8a325v0wcin32ggdolysoc Description 'Securely destroy cryptographic keys when they are expired, no longer needed, or have been compromised. Implement appropriate key destruction methods, such as phy...' (the recorded text continues). Name and Description also diverge on .../2yc35ur3imug41z6r0vzz6oap and .../e3f0gb7mtp8fs0b81vqx882w1.

Emulator: HTTP 200, correct envelope and pagination, correct ARN set - and substituted text on those ARNs. It serves .../6t8w2wjlti9bo06g9ouomz7al as Name 'Key backup and recovery' with Description 'Keep protected copies of cryptographic keys so that the data they protect can be recovered, and restrict the recovery of key material to the parties authorized to perform it.' (that is the backup-and-recovery control's record published under the key-rotation ARN); .../1iqk9nq631bzekw37u2lltruq as 'Deliver cryptographic keys to the parties and systems authorized to hold them over protected channels, and confirm the identity of the recipient before key material is released.'; .../415gx5sriza6sq2jtmxdkby1u as 'Hold cryptographic keys in protected key stores, separated from the data they protect, with access restricted to the parties authorized to use them.'; and likewise reworded text on .../avq8a325v0wcin32ggdolysoc, .../2yc35ur3imug41z6r0vzz6oap and .../e3f0gb7mtp8fs0b81vqx882w1. The rewritten strings are generic re-statements of each control's intent rather than the catalog's published sentences.

Why: ListCommonControls is how a client enumerates the framework-independent control vocabulary and maps its own controls onto it, keying everything by the common-control ARN. A client relying on AWS's behavior renders, indexes or diffs these records and gets the wrong label for a known ARN - a compliance mapping that stores 'Key backup and recovery' against the key-rotation common control is silently mis-attributed, and text-matching or hash-based reconciliation against the published catalog fails for every row in the page. Because the status is 200 and the shape is valid, nothing in the client's error handling or schema validation fires; the corruption is only visible by comparing the text per ARN.

Fix: the common-control seed/state table behind the ListCommonControls handler - the Name/Description columns for these rows hold hand-written substitute prose and, for at least .../6t8w2wjlti9bo06g9ouomz7al, .../2yc35ur3imug41z6r0vzz6oap and .../e3f0gb7mtp8fs0b81vqx882w1, the record is keyed onto the wrong ARN. The published text must be stored verbatim per catalog ARN and the handler must serve it unmodified. The status, envelope and pagination serialize correctly, so this is state/seed data, not serialization or validation.

Relation to open issues: three ListCommonControls issues are open and none covers this - 'ListCommonControls returns an empty CommonControls list for every objective filter' (20261030T021409Z-controlcatalog-listcommoncontrols-returns-an-empty-commoncontrols-list-for-every--r2.md) covers wholly empty pages, 'controlcatalog ListCommonControls drops catalog common controls and mints hex-id ARNs' (20261211T225154Z-controlcatalog-listcommoncontrols-drops-catalog-common-controls-and-mints.md) covers missing rows plus generated hex ids on task#3/task#26, and 'ListCommonControls: the invalid-filter ValidationException message omits AWS's downstream-exception envelope suffix' (20261102T095923Z-...) is the error path only. Here the rows are present with their real catalog ARNs and only the published text is wrong. The replay reports this cluster with owned_by empty and stub_path empty: no open issue carries its replay key, so closing any of the above leaves task#41 failing.

Traces: controlcatalog-catalog-list-common-controls#task#41.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200): verdict=mismatch, service=controlcatalog, operation=ListCommonControls, fixture_id=controlcatalog-catalog-list-common-controls, step_key=task#41, expected_status 200, actual_status 200, affected_count 1, stub_path empty, owned_by empty.

Diverging keys reported by the replay (divergence_key service=controlcatalog|ListCommonControls|status=200->200), nine in all, every one a value_mismatch:
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/1iqk9nq631bzekw37u2lltruq"].Description
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Description
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2yc35ur3imug41z6r0vzz6oap"].Name
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/415gx5sriza6sq2jtmxdkby1u"].Description
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6t8w2wjlti9bo06g9ouomz7al"].Description
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/6t8w2wjlti9bo06g9ouomz7al"].Name
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/avq8a325v0wcin32ggdolysoc"].Description
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Description
  $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/e3f0gb7mtp8fs0b81vqx882w1"].Name

Expected vs actual, verbatim from the replay detail:
1. [Arn=.../1iqk9nq631bzekw37u2lltruq].Description
   expected 'Securely distribute cryptographic keys to authorized users and devices. Select appropriate key distribution methods including secure protocols to prevent unauthorized access.'
   got      'Deliver cryptographic keys to the parties and systems authorized to hold them over protected channels, and confirm the identity of the recipient before key material is released.'
2. [Arn=.../415gx5sriza6sq2jtmxdkby1u].Description
   expected 'Store cryptographic keys securely to prevent loss or theft. Select appropriate key storage mechanisms, such as hardware security modules or key management systems, and implement access controls to protect keys from unauthorized access.'
   got      'Hold cryptographic keys in protected key stores, separated from the data they protect, with access restricted to the parties authorized to use them.'
3. [Arn=.../6t8w2wjlti9bo06g9ouomz7al].Description
   expected 'Replace old or expired cryptographic keys with new ones to prevent unauthorized data access or compromise. Establish key rotation policies and procedures and selecting appropriate key rotation methods and schedule.'
   got      'Keep protected copies of cryptographic keys so that the data they protect can be recovered, and restrict the recovery of key material to the parties authorized to perform it.'
4. [Arn=.../6t8w2wjlti9bo06g9ouomz7al].Name
   expected 'Key rotation'
   got      'Key backup and recovery'
   -> the record served under this ARN is a different common control, not merely reworded text.
5. [Arn=.../avq8a325v0wcin32ggdolysoc].Description
   expected 'Securely destroy cryptographic keys when they are expired, no longer needed, or have been compromised. Implement appropriate key destruction methods, such as phy...' (replay detail truncated at this point; the emulator's value likewise diverges)
6. [Arn=.../2yc35ur3imug41z6r0vzz6oap] and [Arn=.../e3f0gb7mtp8fs0b81vqx882w1]: both .Name and .Description diverge (values beyond the replay detail's truncation point).

Which parts of the diverging values are fixed text and which are variable: none of them is variable. Name and Description are catalog-published constants keyed by the common-control ARN - they contain no request parameter, no account id, no generated id and no timestamp - so the whole string is the requirement, and the Name/Description pair must be the one the catalog publishes for that exact ARN. Nothing in the divergence involves a host, port, request id or clock value.

Model citation: smithy_query query=operation operation=ListCommonControls (model_path services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json) -> POST /common-controls, code 200, output CommonControls required (CommonControlSummaryList), paginated items CommonControls, MaxResults @range 1..100, errors AccessDeniedException 403 / InternalServerException 500 / ThrottlingException 429 / ValidationException 400. smithy_query query=shape shape=CommonControlSummary -> required Arn (@length 41..2048, @pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$), Name ("The name of the common control"), Description ("The description of the common control"), Domain, Objective, CreateTime, LastUpdateTime.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. Replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus(). Fixture controlcatalog-catalog-list-common-controls drives POST /common-controls (controlcatalog ListCommonControls) once per CommonControlFilter.
3. Run step task#41 of fixture controlcatalog-catalog-list-common-controls - the page for the cryptographic-key-management objective. The emulator answers HTTP 200 with a well-formed ListCommonControlsResponse and the expected set of common-control ARNs.
4. Match the returned $.CommonControls elements to the recorded response by Arn and compare Name and Description field by field. Nine (Arn, member) pairs differ; the status code never reveals it.
5. Clearest single check: locate the element whose Arn is arn:aws:controlcatalog:::common-control/6t8w2wjlti9bo06g9ouomz7al. The recording publishes Name 'Key rotation'; the emulator returns Name 'Key backup and recovery' and the matching backup/recovery Description, i.e. a different common control's record under that ARN.
6. Next, compare .../1iqk9nq631bzekw37u2lltruq and .../415gx5sriza6sq2jtmxdkby1u: the ARNs and the Domain/Objective/CreateTime/LastUpdateTime fields match the recording, but each Description is a paraphrase instead of the published sentence.
7. A fix is confirmed when replaying controlcatalog-catalog-list-common-controls#task#41 reports no diverging keys under $.CommonControls - i.e. every element's Name and Description equal the recorded catalog text for its own Arn.
