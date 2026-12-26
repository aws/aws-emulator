Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-get-compatible-versions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-get-compatible-versions opensearch-catalog-list-versions
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|GetCompatibleVersions|2xx->2xx|$.CompatibleVersions[*]
Issue-Key: opensearch|ListVersions|2xx->2xx|$.Versions[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 108f1c16f1f7604d0255b1da0af0dae6f2701832

# opensearch engine-version catalog omits OpenSearch_3.9, so ListVersions and the GetCompatibleVersions upgrade matrix both diverge

> _Note: this issue was identified against the code base at commit `108f1c16f1f7604d0255b1da0af0dae6f2701832`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCompatibleVersions

## Description
Two net-new wire causes on the opensearch (2021-01-01) catalog surface. They share one fault: the table of engine versions the emulator believes the service offers is not the service's. The newest release the recording shows the service offering, OpenSearch_3.9, is absent from it, so both the flat supported-version list and the upgrade matrix built from that same set are wrong, and the matrix's source rows are additionally ordered differently from AWS's. Both causes must be closed before this issue is submitted.

Cause 1 of 2: GetCompatibleVersions serves an upgrade matrix that omits OpenSearch_3.9 as a target, omits the newest OpenSearch 3.x source row, and orders its rows differently from AWS.
AWS: GET /2021-01-01/opensearch/compatibleVersions returns CompatibleVersions, a list of CompatibleVersionsMap{SourceVersion : VersionString, TargetVersions : VersionList} (Smithy: GetCompatibleVersions -> GetCompatibleVersionsResponse.CompatibleVersions : CompatibleVersionsList; VersionString @length min 14 max 18 @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$; CompatibleVersionsMap.TargetVersions documented as 'The possible versions that you can upgrade the domain to'). The model constrains only the SHAPE of a version string — which versions are offered and in what order the rows appear is recorded behavior only. The recording shows a matrix whose OpenSearch 3.x source rows each carry OpenSearch_3.9 as a target and that includes a row for the second-newest release pointing only at the newest one, e.g. SourceVersion OpenSearch_3.3 -> TargetVersions [OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9]; OpenSearch_3.5 -> [OpenSearch_3.7, OpenSearch_3.9]; OpenSearch_3.1 -> [OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9]; OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7, OpenSearch_3.9]; OpenSearch_3.7 -> [OpenSearch_3.9], and these rows sit interleaved among the Elasticsearch rows at the positions shown below.
Emulator: status is 200 both sides, but nine element positions diverge. At the positions AWS holds the OpenSearch 3.x source rows the emulator serves older Elasticsearch/OpenSearch 1.x rows instead (Elasticsearch_6.2, Elasticsearch_6.4, Elasticsearch_7.1, OpenSearch_1.0, OpenSearch_1.2 where OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.1, OpenSearch_2.19 and OpenSearch_3.7 are expected), and it emits its OpenSearch 3.x rows as extra elements later in the list with OpenSearch_3.9 missing from their TargetVersions (e.g. OpenSearch_2.19 -> [OpenSearch_3.1, OpenSearch_3.3, OpenSearch_3.5, OpenSearch_3.7]). There is no source row at all for the second-newest release pointing at OpenSearch_3.9.
Why: this matrix is the documented way a client resolves which versions a domain may be upgraded to. A client looking up an OpenSearch 3.x domain finds a row whose TargetVersions never names OpenSearch_3.9, concludes the newest release is unreachable, and never issues the UpgradeDomain AWS accepts; a client that indexes the list positionally reads a displaced Elasticsearch row for an OpenSearch source and offers an upgrade target AWS would refuse.
Fix: the compatible-version table behind the opensearch GetCompatibleVersions handler — it must enumerate the same source rows, in the same order, and each row the same target set, as the service's supported-version set (the same set cause 2 reads).
Traces: opensearch-catalog-get-compatible-versions#task#1.

Cause 2 of 2: ListVersions omits the newest supported engine version.
AWS: GET /2021-01-01/opensearch/versions returns Versions : VersionList, documented as 'List of supported OpenSearch versions' (Smithy: ListVersions -> ListVersionsResponse.Versions : VersionList, member VersionString @length 14..18 with the version pattern above; paginated by MaxResults/NextToken). Membership and order are recorded behavior only; the recording shows the list ordered newest-first and beginning with OpenSearch_3.9.
Emulator: status 200 both sides, but the list's first element is OpenSearch_3.7 — OpenSearch_3.9 is absent and every element is shifted by one, so the newest release the service offers is never advertised.
Why: a client enumerates supported versions here to populate a version picker or to validate a requested version before CreateDomain/UpgradeDomain. It never offers OpenSearch_3.9, and a client that takes the first element as 'latest' pins new domains a release behind what AWS creates.
Fix: the supported-engine-version set the opensearch ListVersions handler serializes — the same set the cause 1 matrix is derived from.
Traces: opensearch-catalog-list-versions#task#1.

Related open issues that do NOT cover these causes: '20261220T110909Z-es-engine-version-catalog-diverges-phantom-opensearch-3.md' is filed against the es endpoint and asserts the opposite direction (it treats OpenSearch_3.9 as a release the service does not offer), so closing it as written would not add OpenSearch_3.9 to the opensearch catalog; '20261220T042237Z-opensearch-listinstancetypedetails-and-describereservedinstanceofferings-serve-synthesized-catalog-rows.md', '20261220T042237Z-opensearch-package-catalog-diverges-from-aws-describepackages-and.md' and '20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md' concern the instance-type, reserved-instance and package catalogs, not the engine-version set.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (135 fixtures, 811 steps, 684 passed, 126 mismatched, 18 divergence clusters; these 2 clusters are the only ones not already owned by an open issue or by an unimplemented-operation stub).

Cause 1 - opensearch GetCompatibleVersions, fixture opensearch-catalog-get-compatible-versions step task#1, expected 200 / actual 200. Diverging keys: $.CompatibleVersions[5], [7], [11], [17], [19], [29], [30], [31], [32].
  $.CompatibleVersions[5]: expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3', 'Elasticsearch_6.4', 'Elasticsearch_6.5', 'Elasticsearch_6.7', 'Elasticsearch_6.8']}
  $.CompatibleVersions[7]: expected {'SourceVersion': 'OpenSearch_3.5', 'TargetVersions': ['OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_6.4', 'TargetVersions': ['Elasticsearch_6.5', 'Elasticsearch_6.7', 'Elasticsearch_6.8']}
  $.CompatibleVersions[11]: expected {'SourceVersion': 'OpenSearch_3.1', 'TargetVersions': ['OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_7.1', 'TargetVersions': ['Elasticsearch_7.4', ... 'OpenSearch_1.3']}
  $.CompatibleVersions[17]: expected {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7', 'OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.0', 'TargetVersions': ['OpenSearch_1.1', 'OpenSearch_1.2', 'OpenSearch_1.3']}
  $.CompatibleVersions[19]: expected {'SourceVersion': 'OpenSearch_3.7', 'TargetVersions': ['OpenSearch_3.9']}, got {'SourceVersion': 'OpenSearch_1.2', 'TargetVersions': ['OpenSearch_1.3']}
  $.CompatibleVersions[29]: extra - expected {'SourceVersion': 'Elasticsearch_5.5', 'TargetVersions': ['Elasticsearch_5.6']}, got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1', 'OpenSearch_3.3', 'OpenSearch_3.5', 'OpenSearch_3.7']} (note the missing OpenSearch_3.9 target)

Cause 2 - opensearch ListVersions, fixture opensearch-catalog-list-versions step task#1, expected 200 / actual 200:
  $.Versions[0]: expected 'OpenSearch_3.9', got 'OpenSearch_3.7'

Smithy consulted (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json): GetCompatibleVersions GET /2021-01-01/opensearch/compatibleVersions -> CompatibleVersions : CompatibleVersionsList of CompatibleVersionsMap{SourceVersion : VersionString, TargetVersions : VersionList}; ListVersions GET /2021-01-01/opensearch/versions -> Versions : VersionList (paginated MaxResults/NextToken); VersionString @length min 14 max 18 @pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$; VersionList doc 'List of supported OpenSearch versions'. The model fixes only the shape of a version string, so which versions are offered - and the matrix's row order - is recorded behavior.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture opensearch-catalog-get-compatible-versions step task#1 - GET /2021-01-01/opensearch/compatibleVersions on the opensearch endpoint. Walk CompatibleVersions element by element against the recording: the OpenSearch_3.3/3.5/3.1/2.19 source rows are not at the positions AWS holds them, the OpenSearch_3.7 -> [OpenSearch_3.9] row is absent entirely, and the OpenSearch 3.x rows the emulator does emit carry no OpenSearch_3.9 in TargetVersions.
3. Cause 2: replay fixture opensearch-catalog-list-versions step task#1 - GET /2021-01-01/opensearch/versions. Versions[0] is 'OpenSearch_3.7'; the recorded newest-first list begins 'OpenSearch_3.9'.
4. After the fix, re-replay both bindings: opensearch-catalog-get-compatible-versions#task#1 and opensearch-catalog-list-versions#task#1.
