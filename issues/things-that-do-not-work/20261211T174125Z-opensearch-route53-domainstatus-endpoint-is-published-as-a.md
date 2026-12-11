Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain
Issue-Key: opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain|run#17|AssertionError|assert re.fullmatch(r"[a-z0-9-]+(\.[a-z0-9-]+)+", endpoint), (
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 6835373e055c74a77aecc2f806b5a60aefb4e1f6

# opensearch__route53: DomainStatus.Endpoint is published as a host:port authority with a path prefix ('127.0.0.1:<port>/_aws/es/<domain>') instead of a DNS host name, so no custom-endpoint CNAME can be pointed at the domain

> _Note: this issue was identified against the code base at commit `6835373e055c74a77aecc2f806b5a60aefb4e1f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDomain

## Description
Cause 1 of 1: the OpenSearch control plane publishes a provisioned domain's data-plane address in DomainStatus$Endpoint as the emulator's own listener authority with a path prefix appended, rather than as a fully qualified DNS host name. Failing check: opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain.

Note: the previously resolved issue 20261209T142226Z-opensearch-route53-a-domain-s-domainstatus-endpoint-is.md filed exactly this check for exactly this member (then a bare '127.0.0.1:37845'). The call is not refused — DescribeDomain answers 200 — but the member's form still diverges, and it now additionally carries a URL path, so the defect is still present in a new spelling and is filed again here rather than treated as covered by that resolved issue.

AWS: Smithy (services/service-com-amazonaws-opensearch-amazonopensearchservice): DomainStatus$Endpoint targets ServiceUrl, documented as "The domain endpoint to which index and search requests are submitted. For example, search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.amazonaws.com or doc-imdb-movies-oopcnjfn6u.eu-west-1.es.amazonaws.com"; DomainStatus$Endpoint itself is "Domain-specific endpoint used to submit index, search, and data upload requests to the domain." The requirement is the FORM: a dotted, fully qualified host name — no scheme, no port, no path — which a client may hand to a resolver, use verbatim as the value of a CNAME record, and join an absolute request path onto. The same model states the partner contract: DomainEndpointOptions$CustomEndpoint targets DomainNameFqdn with pattern ^(((?!-)[A-Za-z0-9-]{0,62}[A-Za-z0-9])\.)+((?!-)[A-Za-z0-9-]{1,62}[A-Za-z0-9])$, i.e. the custom endpoint is an FQDN that is CNAME'd to the domain endpoint. The particular labels, region label, opaque per-domain suffix and domain suffix are per-domain values and are never part of the contract; the absence of a port and of a path is.

Emulator: DescribeDomain on a Created, not-Processing domain reports DomainStatus.Endpoint as an '<address>:<port>/_aws/<service>/<domain-name>' string — a host:port authority plus a URL path segment (one replay observed '127.0.0.1:37379/_aws/es/sim2real-xsvc-54a9de7d0a8e'; the address, port and domain name are per-run values, the host:port+path FORM is the defect). It fails ^[a-z0-9-]+(\.[a-z0-9-]+)+$ on two counts: it is not a host name, and it is not even an authority on its own.

Why: a client uses this member where AWS documents a host. A value carrying a port and a path is not a legal CNAME/alias target, so a Route 53 record pointing a domain's custom endpoint at the domain endpoint cannot be created at all; it cannot be placed in a URL host position, in a Host header or in SNI; a SigV4 signer deriving the signing host from it signs a host that does not exist; and joining the documented request path ('/<index>/_search') onto it produces '/_aws/es/<domain>/<index>/_search', a different request. In this check the whole custom-endpoint DNS lifecycle (the custom endpoint's CNAME answers the domain endpoint, the domain endpoint's A records are resolved, an unpublished name in the zone is answered NXDOMAIN with the apex SOA) stops before its first DNS query.

Fix: the opensearch crate's domain endpoint publication — the domain projection that fills DomainStatus$Endpoint, $EndpointV2 and the hosts in $Endpoints (Domain::published_endpoint / to_status and the address builders used by them). Those members must each carry a port-less, path-less host name that the emulator also resolves and serves; the listener port and any path-style routing prefix belong in the emulator's own addressing layer, not in a modeled ServiceUrl member.

Traces: opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain.

## Evidence
Replay of opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain:

  File "check_opensearch__route53_custom_endpoint_cname_answers_domain_endpoint_and_unpublished_name_rejected_with_nxdomain.py", line 401, in run
    assert re.fullmatch(r"[a-z0-9-]+(\.[a-z0-9-]+)+", endpoint), (
  AssertionError: the domain endpoint '127.0.0.1:37379/_aws/es/sim2real-xsvc-54a9de7d0a8e' is not a host name

Expected (AWS, ServiceUrl): DomainStatus.Endpoint is a fully qualified dotted host name with no scheme, port or path — e.g. the search-<domain>-<opaque>.<region>.es.<suffix> shape — usable verbatim as a CNAME record value. The labels and suffix are per-domain values, not requirements.
Actual (emulator): a host:port authority with a '/_aws/es/<domain-name>' path appended. Status is 200; the divergence is the value of the member, not a refusal. Host, port and the generated domain name differ per run and are not part of the requirement; the presence of a port and a path, and the absence of a host name, are the defect.
DomainEndpointOptions were echoed correctly (CustomEndpointEnabled=true, CustomEndpoint=search.<apex>, CustomEndpointCertificateArn=<acm arn>), so the divergence is isolated to the published Endpoint.

## Steps to Reproduce
1. CreateDomain with EngineVersion OpenSearch_2.19, one t3.small.search data node, 10 GiB gp3 EBS, EnforceHTTPS=true and DomainEndpointOptions{CustomEndpointEnabled: true, CustomEndpoint: search.<zone-apex>, CustomEndpointCertificateArn: <ACM cert for that name>}.
2. Poll DescribeDomain until DomainStatus.Endpoint is present and Processing is false.
3. Read DomainStatus.Endpoint: AWS answers a fully qualified host name with no port and no path (ServiceUrl). The emulator answers '<ip>:<port>/_aws/es/<domain-name>'.
4. Try to use that value as the ResourceRecords value of a CNAME in a Route 53 hosted zone for the custom endpoint — it is not a legal record value, so the custom-endpoint DNS lifecycle cannot even be set up.
5. Replay opensearch__route53.custom-endpoint-cname-answers-domain-endpoint-and-unpublished-name-rejected-with-nxdomain to confirm the CNAME answer, the A-record resolution of the endpoint and the NXDOMAIN-with-apex-SOA assertions then run.
