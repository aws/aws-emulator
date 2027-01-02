Issue-Source: trace-sweep-divergence
Issue-Trace: cfdeep-invalidation-pagination-walk
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfdeep-invalidation-pagination-walk cloudfront-distribution-create-invalidate-monitor-webacl cloudfront-icc-caller-reference-retry-and-conflict cloudfront-icc-distribution-identifier-mistakes cloudfront-icc-path-format-mistakes cloudfront-icc-per-object-batch-too-large cloudfront-icc-readback-identifier-and-paging-mistakes cloudfront-icc-reference-invalidation-settles-completed cloudfront-icc-sdk-batch-construction-mistakes cloudfront-invalidation-create-get-list cloudfront-invalidation-lifecycle cloudfront-connection-function-publish-lifecycle cloudfront-distribution-tenant-create-and-invalidate
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateInvalidation|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateConnectionFunction|2xx->2xx|$headers.location
Issue-Key: cloudfront|CreateInvalidationForDistributionTenant|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 0790260f2b3e8d55d6f4b455b53d6266ca08134c

# CloudFront create responses return a Location URI that does not identify the created resource

> _Note: this issue was identified against the code base at commit `0790260f2b3e8d55d6f4b455b53d6266ca08134c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three causes, one shared fault: three CloudFront create handlers emit a 201 whose `Location` response header is rooted at the emulator's own endpoint (so the host half is right) but whose final path segment does not identify the resource the very same response returns in its body. The replay verdict on `$headers.location` for all three clusters is `resource_not_identified` - i.e. the URI's terminal identifier is not the created resource's identifier, so following Location does not address the resource that was just created.

This is NOT the Location-host fault already filed as the open issue 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md (verdict `host_not_own`, ten OTHER create operations, none of them the three below), nor the Location shape fault owned by 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md (CreateResponseHeadersPolicy, verdict `shape_mismatch`). Neither carries these three replay keys, and the replay reports no owner for any of them.

Hypothesis for all three (the replay output states the verdict, not the mechanism): the identifier embedded in the Location URI is minted by a second, independent call to the id generator rather than taken from the resource record that is serialized into the response body, so the header and the body disagree and the header's id names nothing in state.

Cause 1 of 3: CreateInvalidation's Location does not name the invalidation it created.
AWS: 201 with `Location: <service endpoint>/2020-05-31/distribution/<DistributionId>/invalidation/<invalidation id>`, where `<invalidation id>` is exactly the `Invalidation.Id` carried in the response payload, and a GET on that URI returns that invalidation (Smithy: CreateInvalidation output member `Location` is bound to the `Location` httpHeader; `Invalidation` is the httpPayload; http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}; Invalidation.Id is required, "The identifier for the invalidation request. For example: IDFDVBD632BHDS5").
Emulator: returns 201 and a Location whose distribution segment is correct and whose trailing invalidation segment has the right CloudFront form but does not identify the created invalidation; the step diverges with verdict `resource_not_identified` on `$headers.location`.
Why: the create->follow-Location->GetInvalidation round trip is the documented way a client picks up the new invalidation's status; pointed at an id that is not the one in the body, it gets NoSuchInvalidation (or polls a resource that never settles) for an invalidation that does exist.
Fix: CreateInvalidation's response construction in the cloudfront handler - derive the Location from the stored invalidation record's id instead of generating a fresh id for the header.
Traces: cfdeep-invalidation-pagination-walk#task#2 (12 affected steps, incl. cloudfront-invalidation-lifecycle#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-distribution-create-invalidate-monitor-webacl#task#3).

Cause 2 of 3: CreateInvalidationForDistributionTenant - same fault on the tenant route.
AWS: 201 with `Location: <service endpoint>/2020-05-31/distribution-tenant/<Id>/invalidation/<invalidation id>`, the id being the payload's `Invalidation.Id` (Smithy: CreateInvalidationForDistributionTenant, http {method POST, uri /2020-05-31/distribution-tenant/{Id}/invalidation, code 201}, output members `Location` (httpHeader) and `Invalidation` (httpPayload)).
Emulator: tenant segment correct, trailing invalidation segment does not identify the created invalidation; verdict `resource_not_identified`.
Why/Fix: as cause 1, in CreateInvalidationForDistributionTenant's response construction.
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

Cause 3 of 3: CreateConnectionFunction's Location does not name the connection function it created.
AWS: 201 with `Location: <service endpoint>/2020-05-31/connection-function/<connection function ARN>`, whose resource part is the function returned in `ConnectionFunctionSummary` (Smithy: CreateConnectionFunction output members `Location` (httpHeader), `ETag` (httpHeader) and `ConnectionFunctionSummary` (httpPayload); http {method POST, uri /2020-05-31/connection-function, code 201}; ConnectionFunctionSummary.Id and .ConnectionFunctionArn are required).
Emulator: emits a Location of the right path shape on its own endpoint whose ARN's `cf_<suffix>` resource segment does not identify the created function; verdict `resource_not_identified`.
Why: a client that follows Location to GET/PUBLISH/DELETE the new connection function addresses a function that does not exist, so publish-after-create fails even though the create succeeded.
Fix: CreateConnectionFunction's response construction - build the Location from the stored function's ARN/id.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

The concrete ids, ARNs, hosts and ports quoted in the evidence are per-run values and are not requirements; the requirement is that the Location URI's resource identifier be the identifier of the resource the same response returns, addressable at that URI.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200 and the data listener accepts; 1942 steps, 1883 passed, score 97.0%). Three unowned mismatch clusters, all expected_status 201 == actual_status 201, failing key `$headers.location` with verdict `resource_not_identified`, none carrying a stub_path or an owned_by owner:
1. CreateInvalidation - cfdeep-invalidation-pagination-walk#task#2: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/E5KTDO17KYIG81/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:46041/2020-05-31/distribution/E5KTDO17KYIG81/invalidation/IKARR6J65V7A1WUNLC1HE91KEK' (12 affected steps). Note the distribution segment matches and the host is the emulator's own, so the only diverging part is the trailing invalidation identifier.
2. CreateInvalidationForDistributionTenant - cloudfront-distribution-tenant-create-and-invalidate#task#5: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_FILHUmC8JfRdeDhAR3Pqcxnqixc/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got 'https://127.0.0.1:38455/2020-05-31/distribution-tenant/dt_FILHUmC8JfRdeDhAR3Pqcxnqixc/invalidation/IEWS1CVRSXLB73CQE7O5L1G0C0' - tenant segment matches, invalidation identifier does not.
3. CreateConnectionFunction - cloudfront-connection-function-publish-lifecycle#task#1: expected 'https://cloudfront.amazonaws.com/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got 'https://127.0.0.1:34823/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_6HSw9H48vyLNolaH9nxSPhEa4cj'.
The verdict on these three is `resource_not_identified`, distinct from the `host_not_own` verdict the replay reports for the Location clusters owned by 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md and from the `shape_mismatch` verdict on the CreateResponseHeadersPolicy Location cluster owned by 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cfdeep-invalidation-pagination-walk, step task#2 - POST /2020-05-31/distribution/{DistributionId}/invalidation, then compare the `Location` response header's last path segment with `Invalidation.Id` in the same response body, and GET the Location URI.
3. cloudfront-distribution-tenant-create-and-invalidate#task#5 - the same comparison on POST /2020-05-31/distribution-tenant/{Id}/invalidation.
4. cloudfront-connection-function-publish-lifecycle#task#1 - POST /2020-05-31/connection-function and compare the Location's ARN resource segment with ConnectionFunctionSummary.Id / .ConnectionFunctionArn in the body, then try to publish the function at that Location.
5. In each case the header's resource identifier does not name the resource the response returned, so the create->address-the-resource round trip fails.
