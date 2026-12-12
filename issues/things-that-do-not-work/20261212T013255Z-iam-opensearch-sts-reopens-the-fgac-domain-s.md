Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden
Issue-Key: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden|_wait_admin#11|TimeoutError|raise TimeoutError("the IAM admin role getting 200 on /_cluster/health: the run budget ended first; not graded")
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 6e1aaa54901fd6eebebfdd892149622fcce0489b

# iam__opensearch__sts: REOPENS — the FGAC domain's IAM master role still cannot reach the domain REST endpoint; the signed GET /_cluster/health is now refused 404 UnknownService "no emulated service is registered for 'es'"

> _Note: this issue was identified against the code base at commit `6e1aaa54901fd6eebebfdd892149622fcce0489b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
REOPENS 20261201T094813Z-iam-opensearch-sts-the-fgac-domain-s-iam.md: its fix left the call refused. That issue carries this exact check id and the same replay key (_wait_admin, TimeoutError 'the IAM admin role getting 200 on /_cluster/health: the run budget ended first; not graded'), and is marked fixed; the check fails again with the same key. Only the refusal underneath changed: where the master role's signed health read was previously answered 401 'Unauthorized', it is now answered HTTP 404 with the AWS-protocol body {"__type": "UnknownService", "message": "no emulated service is registered for 'es'"} — the domain REST data plane is not registered at all at the address the control plane publishes, so authentication never even gets a chance to run.

1 cause.

Cause 1 of 1: on a domain created with AdvancedSecurityOptions {Enabled: true, InternalUserDatabaseEnabled: false, MasterUserOptions.MasterUserARN: <IAM role ARN>}, no signed request to DomainStatus.Endpoint is served, so neither the master role's admission nor the unmapped role's refusal can be observed.
Failing check id for this cause: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden.
AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService) documents DomainStatus$Endpoint as the "Domain-specific endpoint used to submit index, search, and data upload requests to the domain", and models MasterUserOptions$MasterUserARN as the ARN of the master user, to be specified only when InternalUserDatabaseEnabled is false. Data-plane wire shapes are recorded behavior only: a SigV4-signed ('es') GET /_cluster/health issued as that master role answers HTTP 200 with the cluster-health document, and a request from an IAM role fine-grained access control has no role mapping for is refused HTTP 403 with OpenSearch's security_exception envelope {"error":{"root_cause":[{"type":"security_exception","reason":"..."}],"type":"security_exception","reason":"..."},"status":403} — 'security_exception' and the 403 status are the fixed parts; the reason names the attempted action/index and the principal from the request.
Emulator: every signed request to the published endpoint is answered HTTP 404 {"__type": "UnknownService", "message": "no emulated service is registered for 'es'"} — the signing name 'es' resolves to no registered service. The check polls the master role's GET /_cluster/health for a 200 until its budget is gone and reports 'the IAM admin role getting 200 on /_cluster/health: the run budget ended first; not graded'; the identical poll, graded in this run's firehose__iam__opensearch__s3 siblings, reports 'never got 200 on /_cluster/health within 420.0s (last HTTP 404: {\'__type\': \'UnknownService\', \'message\': "no emulated service is registered for \'es\'"})'.
Why: an FGAC domain whose master user is an IAM role is unusable end to end — the master cannot read health, create an index or install a role mapping — and a client cannot make the one distinction this scenario exists for: a 404 UnknownService is neither 'your credential was not accepted' (401/403 from the security plugin) nor 'this principal is not permitted' (403 security_exception), so an authorization regression is indistinguishable from a missing route.
Fix: the domain REST data-plane routing/registration component must register the 'es' signing name on the host/port and path the control plane publishes in DomainStatus.Endpoint, and then its FGAC authentication/authorization path must resolve the SigV4 principal, admit MasterUserOptions.MasterUserARN as all-access (200 + cluster-health JSON) and refuse an unmapped IAM role with 403 and OpenSearch's security_exception body.
Related: 20261211T015037Z-iam-opensearch-sts-the-domain-endpoint-published-to.md (open) describes the earlier, now-superseded failure of this same check, where the published host was unserved; the host is reachable now and the route is missing. 20261211T163411Z-firehose-iam-opensearch-s3-the-opensearch-domain-data.md (open) carries the same unregistered-'es' cause from the firehose checks.
Traces: iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden.

## Evidence
[error] iam__opensearch__sts.xsvc-opensearch-1-unmapped-iam-role-search-forbidden
  File "check_iam__opensearch__sts_xsvc_opensearch_1_unmapped_iam_role_search_forbidden.py", line 325, in run: _wait_admin(ctx, host, admin)
  File "...", line 263, in _wait_admin: raise TimeoutError("the IAM admin role getting 200 on /_cluster/health: the run budget ended first; not graded")
  TimeoutError: the IAM admin role getting 200 on /_cluster/health: the run budget ended first; not graded

What that poll is reading, from the graded siblings of the same scenario family in this same replay:
  firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-fgac-strict-mapping-routes-conflicts-to-s3: "the IAM master never got 200 on /_cluster/health within 420.0s (last HTTP 404: {'__type': 'UnknownService', 'message': \"no emulated service is registered for 'es'\"})"
  firehose__iam__opensearch__s3.xsvc-opensearch-1-firehose-unmapped-role-denied-all-records-to-s3: "the IAM admin role never got 200 on /_cluster/health within 420.0s (last HTTP 404: ...same body...)"

Expected (AWS): 200 + the cluster-health JSON for the master role; 403 + {"error":{..."type":"security_exception"...},"status":403} for an IAM role with no FGAC role mapping.
Actual (emulator): 404 + {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"} for every signed request, so the unmapped-role arm is never reached. Role names, domain names, the loopback port and the endpoint's per-run suffix differ per run and are not part of the requirement.

## Steps to Reproduce
1. Create two IAM roles (one intended as the FGAC master, one deliberately left unmapped), both assumable by this account's root and both allowing es:ESHttp* on the domain ARN; AssumeRole each via STS.
2. CreateDomain with EngineVersion OpenSearch_2.11, ClusterConfig {t3.small.search, 1, DedicatedMasterEnabled false, ZoneAwarenessEnabled false}, EBSOptions {gp3, 10}, EncryptionAtRestOptions and NodeToNodeEncryptionOptions enabled, DomainEndpointOptions.EnforceHTTPS=true, AdvancedSecurityOptions {Enabled true, InternalUserDatabaseEnabled false, MasterUserOptions {MasterUserARN: <master role ARN>}}, AccessPolicies allowing arn:aws:iam::<account>:root to es:* on the domain.
3. Poll DescribeDomain until Processing=false with an Endpoint; read DomainStatus.Endpoint.
4. Send a SigV4-signed ('es') GET https://<Endpoint>/_cluster/health as the master role. Expect HTTP 200 with the cluster-health document; observe HTTP 404 {'__type': 'UnknownService', 'message': "no emulated service is registered for 'es'"}, sustained, so the readiness poll never completes.
5. Then send a signed GET https://<Endpoint>/<index>/_search as the unmapped role and confirm it is refused 403 with error.type 'security_exception' rather than the same 404.
6. Re-replay exactly the check id in trace_ids to confirm a fix.
