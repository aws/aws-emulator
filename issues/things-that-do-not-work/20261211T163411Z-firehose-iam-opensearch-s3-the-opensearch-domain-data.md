Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-indexes-only-conforming-documents firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-routes-conflicts-to-s3 firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-unmapped-role-denied-all-records-to-s3
Issue-Key: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-indexes-only-conforming-documents|_wait_admin#18|Timeout|raise AssertionError(f"the IAM admin never got 200 on /_cluster/health within {timeout_s}s "
Issue-Key: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-routes-conflicts-to-s3|_wait_master#18|AssertionError|raise AssertionError(f"the IAM master never got 200 on /_cluster/health within {timeout_s}s "
Issue-Key: firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-unmapped-role-denied-all-records-to-s3|_wait_admin#20|AssertionError|raise AssertionError(f"the IAM admin role never got 200 on /_cluster/health within {timeout_s}s "
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.s3#AmazonS3
Issue-Commit: 08a857fa52526173947c6b94c9bbb9c201892abb

# firehose__iam__opensearch__s3: the OpenSearch domain data plane is reachable but unregistered — every signed REST request to the published Endpoint answers 404 UnknownService "no emulated service is registered for 'es'"

> _Note: this issue was identified against the code base at commit `08a857fa52526173947c6b94c9bbb9c201892abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ESHttpGet

## Description
Cause 1 of 1: the host published as DomainStatus.Endpoint is now routed to the emulator (the harness no longer refuses the address), but no emulated service is bound to the OpenSearch domain data plane, so every SigV4-signed OpenSearch REST request against that endpoint is answered by the emulator's front-door dispatcher with HTTP 404 and an UnknownService envelope. All three Firehose-to-OpenSearch delivery checks are cut at their first data-plane call, GET /_cluster/health.

NOTE — this is NOT the cause already filed as 20261211T003738Z-firehose-iam-opensearch-s3-the-opensearch-domain-endpoint--r2.md, which carries the same three check ids under a different replay key (PublishedUrlRejected raised inside ctx.endpoint_route, before any request left the client). That half has moved: the published host now resolves to the emulator and the request is actually sent. What the emulator answers is the new defect, and the open issue's key does not cover it, which is why the suite did not mark these checks OWNED.

AWS:      the domain data-plane endpoint serves the OpenSearch REST API over SigV4 signed for the 'es' signing name. DomainStatus$Endpoint is modeled as a ServiceUrl and documented as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain" (Smithy: com.amazonaws.opensearch#DomainStatus$Endpoint). The REST surface itself is not in the Smithy model, so for its responses this is recorded behavior only: a signed GET https://<Endpoint>/_cluster/health from a principal the domain's AccessPolicies and FGAC admit returns HTTP 200 with a cluster-health JSON document (cluster_name, status, number_of_nodes, …). On a domain with fine-grained access control whose MasterUserARN is an IAM role, that role is admitted and gets 200; a principal FGAC does not admit gets HTTP 403 with an OpenSearch 'security_exception' body — never a 404, and never an AWS-JSON '__type' envelope, which the OpenSearch data plane does not speak at all. Downstream of health, PUT /_index_template/<name>, PUT /_plugins/_security/api/roles/<name>, PUT /_plugins/_security/api/rolesmapping/<name>, GET /_cat or /<index>/_count, POST /<index>/_search and GET /<index>/_mapping all serve the index the Firehose delivery stream wrote.

Emulator: the request reaches the emulator and is rejected by service dispatch, not by the domain. Observed response: HTTP 404 with body {"__type": "UnknownService", "message": "no emulated service is registered for 'es'"}. The fixed text of that message is "no emulated service is registered for " followed by the signing name taken from the request's SigV4 credential scope — here 'es'; it is an emulator-internal dispatch error with no AWS counterpart. Because the check's admit loop retries this for up to 420 s, two checks surface it as the AssertionError "the IAM master/admin role never got 200 on /_cluster/health within 420.0s (last HTTP 404: {'__type': 'UnknownService', 'message': \"no emulated service is registered for 'es'\"})" and the third is killed by the 60 s check cap while still inside the same loop.

Why:      a client that stands up an FGAC domain, points a Firehose delivery stream at it with an AmazonopensearchserviceDestinationConfiguration plus an S3 backup, and then reads the domain to confirm what was delivered gets nothing it can act on. It cannot create the strict index template that decides which documents conform, cannot create or map the FGAC role Firehose signs as, and cannot distinguish an authorization denial (403 security_exception, the behavior under test) from a service that is not mounted (404 UnknownService). Both the strict-mapping split (conforming documents indexed, mapping conflicts routed to the AmazonOpenSearchService-failed/ S3 backup prefix) and the unmapped-role denial path are unobservable, and the 404 masquerades as a client error on a correctly signed request.

Fix:      the emulator's front-door service dispatch must route the 'es' signing name / the domain Endpoint host to an OpenSearch domain data-plane handler, and that handler must serve the OpenSearch REST surface (_cluster/health, _index_template, _plugins/_security/api/roles and rolesmapping, _cat/indices, _count, _search, _mapping, _bulk) against the opensearch domain state, applying the domain AccessPolicies and the FGAC role mapping so an admitted principal gets 200 and an unmapped one gets 403 security_exception.

Traces:   the 3 failing checks under '### firehose__iam__opensearch__s3' listed in trace_ids; all three block on the same frame, the signed GET /_cluster/health in the check's _wait_admin/_wait_master helper.

## Evidence
Expected: GET https://<DomainStatus.Endpoint>/_cluster/health, SigV4-signed for service 'es' by the domain's FGAC master IAM role, returns HTTP 200 with a cluster-health JSON document, so the check can go on to install the strict index template, create and map the FGAC writer role, and then read /<index>/_search and /<index>/_mapping to see what Firehose indexed.

Actual: HTTP 404 with the emulator's dispatch envelope:
  {"__type": "UnknownService", "message": "no emulated service is registered for 'es'"}
(the quoted signing name 'es' is the variable part, taken from the request's credential scope; the rest of the sentence is fixed emulator text). AWS answers no 404 and no '__type' envelope on a domain endpoint — an un-admitted principal would get 403 security_exception instead.

Surfaced on the three checks as:
- xsvc-opensearch-1-firehose-fgac-strict-mapping-routes-conflicts-to-s3, line 448 -> _wait_master, line 255:
  AssertionError: the IAM master never got 200 on /_cluster/health within 420.0s (last HTTP 404: {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"})
- xsvc-opensearch-1-firehose-unmapped-role-denied-all-records-to-s3, line 479 -> _wait_admin, line 256:
  AssertionError: the IAM admin role never got 200 on /_cluster/health within 420.0s (last HTTP 404: {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"})
- xsvc-opensearch-1-firehose-fgac-strict-mapping-indexes-only-conforming-documents: Check timed out after 60.0s, still retrying the same signed GET /_cluster/health inside _wait_admin (its own budget is 420 s).

Domain names, role ARNs, index-date suffixes and loopback ports differ per run and are not part of the requirement; the requirement is that the published domain endpoint is served by an OpenSearch data-plane handler rather than refused by service dispatch.

## Steps to Reproduce
1. CreateDomain with EngineVersion OpenSearch_2.11, a single t3.small.search node, EncryptionAtRest + NodeToNode encryption, DomainEndpointOptions.EnforceHTTPS=true, and AdvancedSecurityOptions.Enabled=true with InternalUserDatabaseEnabled=false and MasterUserOptions.MasterUserARN set to an IAM role ARN; AccessPolicies delegating es:ESHttp* to the account root.
2. Poll DescribeDomain until Processing=false and Endpoint is published; read DomainStatus.Endpoint.
3. sts:AssumeRole the master role and send a SigV4-signed (service 'es') GET https://<Endpoint>/_cluster/health.
Observed: HTTP 404 {"__type": "UnknownService", "message": "no emulated service is registered for 'es'"} — the request reaches the emulator but no service is bound to the domain data plane.
Expected: HTTP 200 with a cluster-health JSON document.
4. (blocked by step 3) PUT /_index_template/<name> with a dynamic:"strict" mapping, PUT the FGAC role and rolesmapping for the Firehose role, create a delivery stream with an OpenSearch destination (IndexRotationPeriod OneDay, S3BackupMode FailedDocumentsOnly) and PutRecordBatch a mix of conforming and mapping-conflicting documents, then POST /<index>-YYYY-MM-DD/_search and GET /<index>-YYYY-MM-DD/_mapping to confirm only conforming documents were indexed and the conflicts landed under the AmazonOpenSearchService-failed/ prefix in the backup bucket.
