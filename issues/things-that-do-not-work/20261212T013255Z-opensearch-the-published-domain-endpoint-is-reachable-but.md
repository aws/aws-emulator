Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch.osm-integer-field-mapping-conflict-rejected opensearch.osm-refresh-gates-search-while-get-by-id-is-realtime opensearch.osq-deep-paging-past-result-window-rejected opensearch.osq-terms-aggregation-and-sorted-pagination opensearch.query-dsl-malformed-queries-rejected-with-parse-errors opensearch.search-sort-missing-last-multi-value-mode-and-exact-long-order opensearch.fgac-document-level-security-hides-document-from-results-and-get opensearch.fgac-field-level-security-hides-field-from-hit-and-from-query opensearch.opensearch-native-search-roundtrip opensearch.osm-fgac-role-pattern-read-outside-pattern-denied
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch.osm-integer-field-mapping-conflict-rejected|run#5|AssertionError|assert status == 200, f"creating index {_INDEX!r} returned HTTP {status!r}: {created!r}"
Issue-Key: opensearch.osm-refresh-gates-search-while-get-by-id-is-realtime|run#5|AssertionError|assert status == 200, f"creating index {_INDEX!r} returned HTTP {status!r}: {created!r}"
Issue-Key: opensearch.osq-deep-paging-past-result-window-rejected|_wait_data_plane_authorized#3|AssertionError|assert status == 200, f"signed GET / on the domain endpoint returned {status}: {body!r}"
Issue-Key: opensearch.osq-terms-aggregation-and-sorted-pagination|_wait_data_plane_authorized#3|AssertionError|assert status == 200, f"signed GET / on the domain endpoint returned {status}: {body!r}"
Issue-Key: opensearch.query-dsl-malformed-queries-rejected-with-parse-errors|_wait_data_plane_authorized#3|AssertionError|assert status == 200, f"signed GET / on the domain endpoint returned {status}: {body!r}"
Issue-Key: opensearch.search-sort-missing-last-multi-value-mode-and-exact-long-order|_wait_data_plane_authorized#3|AssertionError|assert status == 200, f"signed GET / on the domain endpoint returned {status}: {body!r}"
Issue-Key: opensearch.fgac-document-level-security-hides-document-from-results-and-get|_wait_admin_auth#6|Timeout|time.sleep(2)
Issue-Key: opensearch.fgac-field-level-security-hides-field-from-hit-and-from-query|_wait_admin_auth#6|Timeout|time.sleep(2)
Issue-Key: opensearch.opensearch-native-search-roundtrip|_native_roundtrip_with_retry#4|Timeout|time.sleep(2)
Issue-Key: opensearch.osm-fgac-role-pattern-read-outside-pattern-denied|_wait_admin_auth#6|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 6e1aaa54901fd6eebebfdd892149622fcce0489b

# opensearch: the published domain endpoint is reachable but serves no data plane — every signed index/search/cluster request is refused 404 UnknownService "no emulated service is registered for 'es'"

> _Note: this issue was identified against the code base at commit `6e1aaa54901fd6eebebfdd892149622fcce0489b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
REOPENS 20261201T094813Z-opensearch-3-net-new-causes-the-domain-rest.md: its fix left the call refused. That issue's Cause 1 was resolved with "the published endpoint resolves the principal the request's credential speaks for and evaluates the domain's AccessPolicies for every route"; in this replay the published endpoint is now dialable (the earlier PublishedUrlRejected on an unserved '*.es.localhost' host is gone) but nothing is mounted behind it — every SigV4-signed ('es') data-plane request is refused HTTP 404 with a non-OpenSearch body.

1 cause.

Cause 1 of 1: the domain REST data plane is unregistered at the address DescribeDomain publishes, so no index/document/search/cluster request on a ready domain can be served.
Failing check ids for this cause: opensearch.osm-integer-field-mapping-conflict-rejected, opensearch.osm-refresh-gates-search-while-get-by-id-is-realtime, opensearch.osq-deep-paging-past-result-window-rejected, opensearch.osq-terms-aggregation-and-sorted-pagination, opensearch.query-dsl-malformed-queries-rejected-with-parse-errors, opensearch.search-sort-missing-last-multi-value-mode-and-exact-long-order, opensearch.fgac-document-level-security-hides-document-from-results-and-get, opensearch.fgac-field-level-security-hides-field-from-hit-and-from-query, opensearch.opensearch-native-search-roundtrip, opensearch.osm-fgac-role-pattern-read-outside-pattern-denied.

AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService) documents DomainStatus$Endpoint as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." The contract is therefore not only that the value is dialable, but that the OpenSearch REST API is what answers on it. The wire shapes of that API are recorded behavior only (the Smithy model covers the control plane, not the engine): a signed GET / on a ready domain answers HTTP 200 with the cluster-info document (name, cluster_name, cluster_uuid, version{number,...}, tagline "The OpenSearch Project: https://opensearch.org/"); PUT /<index> with a settings/mappings body answers HTTP 200 {"acknowledged":true,"shards_acknowledged":true,"index":"<index>"}; GET /_cluster/health answers 200 with the health document; a malformed query answers HTTP 400 with {"error":{"root_cause":[...],"type":"<engine error type>","reason":"..."},"status":400}; an unknown path answers HTTP 404 with OpenSearch's own index_not_found_exception/no handler JSON. In every case the body is the engine's JSON envelope, and a 404 only ever carries an OpenSearch error object — never an AWS-protocol error document.
Emulator: every signed request to the published endpoint is answered HTTP 404 with the AWS-protocol envelope {"__type": "UnknownService", "message": "no emulated service is registered for 'es'"} — i.e. the request is routed by signing name 'es' to a service registry that has no entry, so it never reaches a domain at all. Observed on the first data-plane call of each failing check: a signed GET / on the domain endpoint (osq-deep-paging-past-result-window-rejected, osq-terms-aggregation-and-sorted-pagination, query-dsl-malformed-queries-rejected-with-parse-errors, search-sort-missing-last-multi-value-mode-and-exact-long-order) and a PUT /<index> to create an index (osm-integer-field-mapping-conflict-rejected, osm-refresh-gates-search-while-get-by-id-is-realtime). The four FGAC/native-search checks in the list never return a graded assertion: their readiness poll loops on the same endpoint until the harness's per-check cap ('Check timed out after 60.0s'); the identical poll is graded in two sibling checks of this same run (firehose__iam__opensearch__s3) and reports 'never got 200 on /_cluster/health within 420.0s (last HTTP 404: {"__type": "UnknownService", "message": "no emulated service is registered for \'es\'"})', which is the same 404 and the same cause.
Why: a client that follows exactly what AWS documents — CreateDomain, poll DescribeDomain to Processing=false, read DomainStatus.Endpoint, then sign and send _doc/_search/_bulk/_cluster traffic to it — gets a 404 that is not even an OpenSearch error, so it cannot index or search a single document, and its error handling cannot classify the answer (it parses an AWS JSON-protocol error where the engine's {"error":{...},"status":n} is required). Mapping conflicts, refresh semantics, deep-paging refusals, aggregations, sort modes, query-DSL parse errors and document/field-level security are all unobservable, including the refusal paths these checks assert, so a client cannot distinguish "my request was invalid" from "the domain does not exist".
Fix: the data-plane routing/registration component — the domain REST listener must be registered for the 'es' signing name (and for the host/port and path prefix DescribeDomain/CreateDomain publish in DomainStatus.Endpoint and Endpoints["vpc"]) and must dispatch /, /_cluster/*, /<index>, /<index>/_doc/*, /<index>/_search, /_bulk, /_mget, /_msearch to the domain's index state, answering with the engine's JSON envelopes.
Related open issues describe neighbouring symptoms but do not carry these replay keys: 20261211T163411Z-firehose-iam-opensearch-s3-the-opensearch-domain-data.md (the same unregistered 'es' data plane, filed from the firehose checks, which the report marks OWNED), and 20261211T081650Z-opensearch-2-net-new-causes-domainstatus-endpoint-is.md (the earlier, now-superseded failure mode where the same checks were cut by the unserved '*.es.localhost' host).
Traces: the ten check ids listed above; representative evidence below.

## Evidence
All ten checks fail at their first data-plane request to the endpoint read from DomainStatus.Endpoint. Expected: HTTP 200 and an OpenSearch JSON body (cluster info for GET /, {"acknowledged":true,...} for PUT /<index>). Actual: HTTP 404 with the AWS-protocol body {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"}.

- opensearch.osm-integer-field-mapping-conflict-rejected: AssertionError: creating index 'sim2real-osm-mapping' returned HTTP 404: {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"}
- opensearch.osm-refresh-gates-search-while-get-by-id-is-realtime: AssertionError: creating index 'sim2real-osm-refresh' returned HTTP 404: {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"}
- opensearch.osq-deep-paging-past-result-window-rejected: AssertionError: signed GET / on the domain endpoint returned 404: {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"}
- opensearch.osq-terms-aggregation-and-sorted-pagination: same assertion, same 404 body.
- opensearch.query-dsl-malformed-queries-rejected-with-parse-errors: same assertion, same 404 body (so the 400 parse-error envelope under test is never produced).
- opensearch.search-sort-missing-last-multi-value-mode-and-exact-long-order: same assertion, same 404 body.
- opensearch.fgac-document-level-security-hides-document-from-results-and-get, opensearch.fgac-field-level-security-hides-field-from-hit-and-from-query, opensearch.osm-fgac-role-pattern-read-outside-pattern-denied, opensearch.opensearch-native-search-roundtrip: 'Check timed out after 60.0s' — their data-plane readiness poll (which returns on the first 200) never sees one. The graded form of that same poll in this run's firehose__iam__opensearch__s3 checks reads: 'the IAM master never got 200 on /_cluster/health within 420.0s (last HTTP 404: {\'__type\': \'UnknownService\', \'message\': "no emulated service is registered for \'es\'"})'.

Index names, domain names, the loopback port and the per-run suffix in the published endpoint differ per run and are not part of the requirement; the unregistered 'es' route and the 404 AWS-protocol body are.

## Steps to Reproduce
1. CreateDomain with EngineVersion OpenSearch_2.11 (or 2.19), ClusterConfig {InstanceType t3.small.search, InstanceCount 1, DedicatedMasterEnabled false, ZoneAwarenessEnabled false}, EBSOptions {EBSEnabled true, VolumeType gp3, VolumeSize 10} and an AccessPolicies document allowing this account's root es:* on the domain ARN.
2. Poll DescribeDomain until DomainStatus.Processing is false and DomainStatus.Endpoint is published; read that endpoint.
3. Send a SigV4-signed ('es') GET / to it. Expect HTTP 200 with the OpenSearch cluster-info JSON; observe HTTP 404 {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"}.
4. Send a signed PUT /<index> with a settings/mappings body. Expect 200 {"acknowledged": true, "shards_acknowledged": true, "index": "<index>"}; observe the same 404.
5. Send a signed GET /_cluster/health (the readiness poll the FGAC and native-search checks use). Expect 200 with the health document; observe the same 404, sustained, so the poll never completes.
6. Re-replay exactly the ten check ids in trace_ids to confirm a fix.
