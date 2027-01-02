Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-control-mappings
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-control-mappings
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControlMappings|2xx->2xx|$.ControlMappings[*]
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 077982bf9c848fcf6fec2bee51b304c4ab631621

# ListControlMappings drops every mapping past the first few per control

> _Note: this issue was identified against the code base at commit `077982bf9c848fcf6fec2bee51b304c4ab631621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControlMappings

## Description
ListControlMappings returns HTTP 200 with a ControlMappings list that stops short: for a request filtered to one control ARN the emulator serves only the first N mappings it holds and silently drops the rest, instead of the control's full published mapping set. The shared fault is the seeded control-mapping dataset / the handler's assembly of it, not any one control. This bundle carries 10 distinct causes, one per control (one replayed step each); a sibling issue titled "ListControlMappings serves an incomplete and misordered ControlMappings list" carries the remaining 6.

General shape of every cause below —
AWS: Smithy model com.amazonaws.controlcatalog#ListControlMappings — POST /list-control-mappings, output ControlMappings (required list of ControlMapping{ControlArn required, MappingType required enum FRAMEWORK|COMMON_CONTROL|RELATED_CONTROL, Mapping required}), paginated with inputToken/outputToken NextToken and pageSize MaxResults (range 1..1000); ControlMappingFilter.ControlArns selects one control ARN. The model requires that, absent a NextToken in the response, the returned list is the complete mapping set for the filtered control. The recorded responses show AWS returning the whole set in one 200. Catalog content itself is recorded behavior only (the control catalog is static AWS-published data).
Emulator: answers 200 but with a strictly shorter ControlMappings array; every expected element from some index onward compares as missing (got None). No NextToken is offered in place of the dropped tail, so the response claims to be complete.
Why: a client enumerating a control's compliance-framework coverage (FRAMEWORK items), its COMMON_CONTROL links and its RELATED_CONTROL links sees only a prefix of them and has no token to ask for more, so audit/mapping tooling reports a control as uncovered by frameworks it is in fact mapped to, and graph-walking tools miss related/common controls entirely.
Fix: the controlcatalog crate's seeded control-mapping catalog data and the ListControlMappings handler that pages over it (services/service-com-amazonaws-controlcatalog-controlcatalog) — the dataset must hold every published mapping per control, and the handler must either return them all or emit a NextToken.

Cause 1 of 10: control arn:aws:controlcatalog:::control/1038h7d21e6g8i10g6v3xsssi — 33 mappings expected, 28 served; ControlMappings[28..32] missing (FRAMEWORK FedRAMP-r5/AC-3, AWS-WAF-v10/SEC02-BP01, CRI-Profile-v2.2/PR.AA-01.01, NIST-SP-800-171-r2/3.1.1, CMMC-Level2/AC.L2-3.1.1). Fixture controlcatalog-catalog-list-control-mappings step task#1.
Cause 2 of 10: control arn:aws:controlcatalog:::control/1ks6hwrtiiia8t2djn1iys62x — ControlMappings[24..43] missing (20 entries, mixed FRAMEWORK and COMMON_CONTROL, e.g. CRI-Profile-v2.2/PR.AA-05.01, PCI-DSS-v4.0.1/1.4.2, common-control/epec2gl08tc9h34eje10vywyo). Step task#2.
Cause 3 of 10: control arn:aws:controlcatalog:::control/39o509cq5imkyls30q7qc6ynd — ControlMappings[16..45] missing (30 entries, e.g. ACSC-ISM-02-Mar-2023/ISM-1627, CIS-AWS-Benchmark-v1.2/4.1, common-control/9b2ix5ogwa1b85c81k028juod). Step task#4.
Cause 4 of 10: control arn:aws:controlcatalog:::control/5w9ie29h0nydz0kiqjaw8f5wg — ControlMappings[14..15] missing (RELATED_CONTROL COMPLEMENTARY to control/dw4ny8jtkvna1j52wkfahm0c5, FRAMEWORK NIST-CSF-v1.1/PR.DS-4). Step task#7.
Cause 5 of 10: control arn:aws:controlcatalog:::control/6m6ffltyr8ddio6ocdabw8xak — ControlMappings[16..17] missing (CRI-Profile-v2.2/PR.IR-03.01, CCCS-Medium-Cloud-Control-May-2019/CP-10(2)). Step task#8.
Cause 6 of 10: control arn:aws:controlcatalog:::control/84nv76hw5unav96w8dhvnx5pw — ControlMappings[8..17] missing (COMMON_CONTROL, RELATED_CONTROL ALTERNATIVE and FRAMEWORK entries such as NIST-SP-800-53-r5/CP-10(2)). Step task#10.
Cause 7 of 10: control arn:aws:controlcatalog:::control/8s5b7drmv03d0viy7kzxzzy0y — ControlMappings[16..24] missing (e.g. AWS-WAF-v10/COST04-BP01, NIST-SP-800-53-r5/CM-8, ISO-IEC-27001:2013-Annex-A/A.8.1.1). Step task#11.
Cause 8 of 10: control arn:aws:controlcatalog:::control/9ie52b5sd3nrjl5lu7j0bxrwm — ControlMappings[8..38] missing (31 entries, e.g. FedRAMP-r4/SC-8, NIST-SP-800-171-r2/3.13.15, RELATED_CONTROL to control/aazzef7lptl5umta6690p6u5c). Step task#12.
Cause 9 of 10: control arn:aws:controlcatalog:::control/a9mpmzqyklwdbinywnq7eyq7j — ControlMappings[8..25] missing (e.g. ACSC-Essential-Eight-Nov-2022/ACSC-EE-ML3-8.3, NIST-SP-800-53-r5/CP-9(5), common-control/69j1wukdrzz7wubby8863bwed). Step task#13.
Cause 10 of 10: control arn:aws:controlcatalog:::control/azjkoa34w6evavp2e88hk9tds — ControlMappings[8..23] missing (e.g. CCCS-Medium-Cloud-Control-May-2019/SC-28, FedRAMP-r5/SC-28, RELATED_CONTROL to control/9h9u2q1fy9ie3h6o6x0gmyes9). Step task#14.

Related but NOT covering: open issues "ListCommonControls returns an empty CommonControls list for every objective filter" and "controlcatalog GetControl serves a catalog that omits published controls and over-broad DeployableRegions" report the same family of catalog-completeness gaps on other operations; neither carries a ListControlMappings replay key.

## Evidence
Replay of fixture controlcatalog-catalog-list-control-mappings, 10 clusters (divergence_key service=controlcatalog|ListControlMappings|status=200->200|...), each verdict=mismatch, expected_status 200 / actual_status 200, owned_by empty, stub_path empty.
Expected (recorded AWS): the control's complete ControlMappings array, e.g. 33 elements for control/1038h7d21e6g8i10g6v3xsssi, ending with {'ControlArn': 'arn:aws:controlcatalog:::control/1038h7d21e6g8i10g6v3xsssi', 'MappingType': 'FRAMEWORK', 'Mapping': {'Framework': {'Name': 'CMMC-Level2', 'Item': 'AC.L2-3.1.1'}}}.
Actual (emulator): array truncated — every element from the cited index onward reports "missing (expected {...}, got None)", with no NextToken in the response. Per-cause first-missing index: task#1 -> 28, task#2 -> 24, task#4 -> 16, task#7 -> 14, task#8 -> 16, task#10 -> 8, task#11 -> 16, task#12 -> 8, task#13 -> 8, task#14 -> 8.
Status and error code do not diverge (200 in both); the divergence is purely response-body completeness.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture controlcatalog-catalog-list-control-mappings, step task#1 (and task#2, task#4, task#7, task#8, task#10, task#11, task#12, task#13, task#14).
3. Each step POSTs /list-control-mappings with ControlMappingFilter.ControlArns = [the control ARN named in the cause] and compares the ControlMappings array against the recorded AWS response.
4. Observe HTTP 200 with fewer ControlMappings elements than recorded and no NextToken: the expected tail elements come back missing.
