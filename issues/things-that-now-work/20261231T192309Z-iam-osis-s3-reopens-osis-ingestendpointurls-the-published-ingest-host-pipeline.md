Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied
Issue-Key: iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied|run#25|PublishedUrlRejected|url = ctx.endpoint_url(hosts[0]) + _PATH
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.osis#AmazonOpenSearchIngestionService com.amazonaws.s3#AmazonS3
Issue-Commit: 4bcfaf5f72b85aef249e9888fb3100a380edb7dd

# REOPENS osis IngestEndpointUrls: the published ingest host (<pipeline>-<id>.<region>.osis.localhost) is still not an address the emulator serves, so the signed-POST authorization check never reaches the data plane

> _Note: this issue was identified against the code base at commit `4bcfaf5f72b85aef249e9888fb3100a380edb7dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPipeline

## Description
REOPENS 20261226T210434Z-osis-the-ingestendpointurls-the-emulator-publishes-for-an.md: its fix left the call refused.

Cause 1 of 1: Pipeline$IngestEndpointUrls is published as a per-pipeline DNS host the emulator never answers on, so every client that does what AWS documents (read IngestEndpointUrls, POST records to it) is unreachable, and the osis:Ingest authorization behavior the check grades is never exercised. Failing check id: iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied.

AWS: Smithy (com.amazonaws.osis#AmazonOpenSearchIngestionService, restJson1) models Pipeline$IngestEndpointUrls -> IngestEndpointUrlsList, documented as "The ingestion endpoints for the pipeline, which you can send data to"; CreatePipeline, GetPipeline and ListPipelines all report it. Each entry is a bare host of the form <pipeline-name>-<id>.<region>.osis.<domain> — the fixed text is the dot separators and the literal `osis` label, the variable parts are the pipeline name from the CreatePipeline request, the id the service mints, the Region and the service's endpoint domain. In real AWS that host RESOLVES and terminates TLS for the pipeline's Data Prepper http source: a SigV4-signed POST to https://<host><source path> from a principal holding osis:Ingest is accepted, and one signed by a role WITHOUT osis:Ingest is refused with 403 AccessDeniedException. Recorded behavior only for the status/body of the data-plane refusal (the model declares no data-plane operation); the shape of the published value is the model's.

Emulator: GetPipeline on the ACTIVE pipeline returns one IngestEndpointUrls entry whose shape is right but whose HOST is not one of the emulator's own hosts — in this replay `https://sim2real-xsvc-13521815771e-97cc2ac51f.us-west-2.osis.localhost:34713` (the pipeline name, the id and the port are per-run values; the DEFECT is that the announced host is not an address the emulator is reached on). No listener, alias or per-resource route is registered for that host, so a client that resolves and connects to it never reaches the emulator at all. The replay stops before any request is sent, with `simparity.published.PublishedUrlRejected: endpoint_url was given https://<pipeline>-<id>.<region>.osis.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. This is the same published-value refusal that 20261226T210434Z-osis-the-ingestendpointurls-the-emulator-publishes-for-an.md recorded and that 20261213T160601Z-osis-pipeline-ingestendpointurls-publishes-an-unresolvable-pipeline-id.md recorded before it; both are marked fixed, and the value is again an unserved `*.osis.localhost` host.

Why: a client relying on AWS's behavior reads IngestEndpointUrls and sends its events there. Against this emulator the connection goes nowhere (name resolution/connect failure), so no ingest round trip can succeed or be refused: the whole ingestion data path is unreachable while the control plane reports the pipeline ACTIVE. In particular the behavior this check grades — a POST signed by a role that does NOT hold osis:Ingest being refused rather than accepted — cannot be observed at all. Note also the open issue 20261229T143122Z-iam-osis-s3-opensearch-ingestion-pipeline-ingest-accepts-a-post-from.md, which records that when the endpoint WAS reachable the unauthorized POST was accepted; that cause is a different one and is not what this replay now fails on.

Fix: the ingest-endpoint resolution in this service's state (the module that computes the published value CreatePipeline stores and GetPipeline/ListPipelines answer from) together with the emulator's host/route registration for per-resource listeners: the published host must be an address the emulator actually answers on — either a per-resource route on the emulator's own host/port, or the pipeline-named host registered as one of the emulator's own hosts — and that route must serve the pipeline's http source path with SigV4 and osis:Ingest enforcement.

Traces: iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied (asserts that a POST to the published ingest URL signed by a role lacking osis:Ingest is refused and that nothing reaches the sink); it fails at ctx.endpoint_route(IngestEndpointUrls[0]) before a request is sent, so the refusal is the published value's, not the request's.

## Evidence
Check iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied, verdict mismatch:

  File "context.py", line 740, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 756, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
  simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-xsvc-13521815771e-97cc2ac51f.us-west-2.osis.localhost:34713 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:32995/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected (AWS): Pipeline.IngestEndpointUrls[0] is a host that resolves to the service and serves the pipeline's http source, so https://<host>/events can be POSTed to; a SigV4 POST signed by a role without osis:Ingest is refused with 403 AccessDeniedException and nothing lands in the pipeline's S3 sink.
Actual (emulator): IngestEndpointUrls[0] is `sim2real-xsvc-<id>-<id>.us-west-2.osis.localhost:<port>` — a host the emulator does not serve (names, ids and port are per-run values; the invariant defect is the unserved host). No POST is ever sent, so the osis:Ingest authorization is ungraded.

Prior filings of the identical published-value refusal, both marked fixed: 20261226T210434Z-osis-the-ingestendpointurls-the-emulator-publishes-for-an.md and 20261213T160601Z-osis-pipeline-ingestendpointurls-publishes-an-unresolvable-pipeline-id.md.

## Steps to Reproduce
1. CreatePipeline with MinUnits=1, MaxUnits=1 and a Data Prepper configuration whose source is `http` (path /events) and whose sink is an S3 bucket written with a pipeline role; poll GetPipeline until Status=ACTIVE.
2. Read Pipeline.IngestEndpointUrls from GetPipeline: a single entry shaped <pipeline-name>-<id>.<region>.osis.localhost(:<port>).
3. Resolve/connect to https://<that host>/events — the host is not an address the emulator serves, so the connection never reaches the emulator (the replay harness raises PublishedUrlRejected for the same reason).
4. Consequently the graded behavior cannot be observed: a SigV4 POST signed by a role WITHOUT osis:Ingest must be refused 403 AccessDeniedException and must leave the pipeline's S3 sink empty.
5. Equivalently: replay behavioral check iam__osis__s3.ingest-signed-by-role-without-osis-ingest-denied.
