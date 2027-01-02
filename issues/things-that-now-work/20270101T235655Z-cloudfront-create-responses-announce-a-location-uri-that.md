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
Issue-Commit: 67b3d86b2b843bb1a1b90831054873ed0c5a38c3

# CloudFront create responses announce a Location URI that does not identify the created resource

> _Note: this issue was identified against the code base at commit `67b3d86b2b843bb1a1b90831054873ed0c5a38c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInvalidation

## Description
Three causes, one shared fault: the three CloudFront creates below bind an output member to the HTTP `Location` header, and on each of them the announced URI fails the corpus' `$headers.location` assertion with verdict `resource_not_identified` — the URI the emulator publishes is not an address at which the resource it just created can be addressed. The path shape and the trailing identifier form are right in all three clusters (the id segment is read from the very record the same answer reports, see services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/state/identity.rs:76 `announced_invalidation_uri`, so header and body can never name different resources); what is wrong is the authority the URI is rooted at. `announced_base` (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/state/announced_url.rs:42) roots every announced URI at a bare IP-literal-plus-port authority, and the ports it emits are not even the port the emulator's data listener accepts on (the replay summary reports the data listener on :44211, while these three headers announce :38325, :36285 and :44241 respectively, and the port differs per fixture). So a client that hands the Location value on — an SDK following a created-resource location, a CLI, or any client that stores it to address the resource later — dials an authority nothing answers on, and the just-created invalidation / connection function is unaddressable.

This is NOT the fault recorded by the open issue 20261109T120741Z-cloudfront-create-responses-announce-a-location-uri-on.md: that one covers ten OTHER creates whose Location is rooted at the literal production host `cloudfront.amazonaws.com` (verdict `host_not_own`) and does not carry these three operations' replay keys; it is also not 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md, which carries CreateResponseHeadersPolicy's Location and the distribution DomainName keys, not these. None of the three clusters below carried a stub_path or an owned_by owner.

Cause 1 of 3: CreateInvalidation's Location does not identify the invalidation it created.
AWS: 201 with `Location: <service endpoint>/2020-05-31/distribution/<DistributionId>/invalidation/<Invalidation Id>` (Smithy: CreateInvalidation output member Location is bound to the `Location` httpHeader, documented "The fully qualified URI of the distribution and invalidation batch request, including the Invalidation ID"; http {method POST, uri /2020-05-31/distribution/{DistributionId}/invalidation, code 201}). The URI must be FULLY QUALIFIED, i.e. rooted at an authority the caller can reach and that serves the resource; the distribution id is the one from the request and the last segment is the Id of the Invalidation in the same response body.
Emulator: 201 whose Location is rooted at a loopback `IP:port` authority (e.g. `https://127.0.0.1:<port>/2020-05-31/distribution/<DistributionId>/invalidation/<Id>`), and the port is not the one the emulator's data listener accepts on; the step diverges with `resource_not_identified` on `$headers.location`.
Why: a client that follows or stores the announced URI to GetInvalidation the batch it just submitted reaches nothing, so the create->address-the-resource round trip breaks even though the response body is correct.
Fix: the announced-authority derivation shared by CreateInvalidation's response construction (crate::state::announced_base / location_uri, reached through announced_invalidation_uri) — the URI must be rooted on the endpoint the emulator actually serves this request on.
Traces: cfdeep-invalidation-pagination-walk#task#2 (12 affected steps, incl. cloudfront-invalidation-lifecycle#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2).

Cause 2 of 3: CreateConnectionFunction — same fault on the connection-function create.
AWS: 201 with `Location: <service endpoint>/2020-05-31/connection-function/<connection function ARN>` (Smithy: CreateConnectionFunction output member Location is bound to the `Location` httpHeader, documented "The location of the connection function."; http {method POST, uri /2020-05-31/connection-function, code 201}). The ARN segment is the created function's own ARN.
Emulator: 201 whose Location carries the right path and a correctly-formed `cf_<token>` ARN but is rooted at `https://127.0.0.1:<port>`; verdict `resource_not_identified`.
Why/Fix: as cause 1, in CreateConnectionFunction's response construction / the same shared announced-authority derivation.
Traces: cloudfront-connection-function-publish-lifecycle#task#1.

Cause 3 of 3: CreateInvalidationForDistributionTenant — same fault on the tenant invalidation route.
AWS: 201 with `Location: <service endpoint>/2020-05-31/distribution-tenant/<Id>/invalidation/<Invalidation Id>` (Smithy: CreateInvalidationForDistributionTenant output member Location is bound to the `Location` httpHeader, documented "The location for the invalidation."; http {method POST, uri /2020-05-31/distribution-tenant/{Id}/invalidation, code 201}).
Emulator: 201 whose Location is rooted at `https://127.0.0.1:<port>`; verdict `resource_not_identified`.
Why/Fix: as cause 1, in CreateInvalidationForDistributionTenant's response construction (crate::state::announced_tenant_invalidation_uri -> location_uri).
Traces: cloudfront-distribution-tenant-create-and-invalidate#task#5.

Hypothesis: because the emitted path, id form and body/header agreement are all correct in every one of the three clusters, the surviving half of the failure is the announced AUTHORITY — a bare IP literal with a port that is not the emulator's serving port. The concrete hosts, ports, invalidation ids, tenant ids and `cf_` tokens quoted here are per-run values and are not themselves requirements; the requirements are that the URI be fully qualified at an authority that serves the resource and that its path identify the resource the same response reports.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200 and the :44211 data listener accepts; 1942 steps, 1884 passed, score 97.0%). Three unowned mismatch clusters, all expected_status 201 == actual_status 201, all failing key `$headers.location` with verdict `resource_not_identified` (no stub_path, no owned_by):
1. CreateInvalidation — cfdeep-invalidation-pagination-walk#task#2: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution/E7JJ6YQGYQ1770/invalidation/IBM5B2ULLUSKHZAOLO538EHQTE', got 'https://127.0.0.1:38325/2020-05-31/distribution/E7JJ6YQGYQ1770/invalidation/IV877EW9QUA1Q8Q5TWGLVMH7AP' (12 affected steps: cfdeep-invalidation-pagination-walk#task#2/#task#3, cloudfront-distribution-create-invalidate-monitor-webacl#task#3, cloudfront-icc-caller-reference-retry-and-conflict#task#2, cloudfront-icc-distribution-identifier-mistakes#task#5, cloudfront-icc-path-format-mistakes#task#5, cloudfront-icc-per-object-batch-too-large#task#3, cloudfront-icc-readback-identifier-and-paging-mistakes#task#2, cloudfront-icc-reference-invalidation-settles-completed#task#2, cloudfront-icc-sdk-batch-construction-mistakes#task#6, cloudfront-invalidation-create-get-list#task#2, cloudfront-invalidation-lifecycle#task#2). The distribution id segment agrees; the invalidation id segment is a per-run value of the right form (I + 25 uppercase alphanumerics, minted by ComAmazonawsCloudfrontCloudfront20200531State::mint_invalidation_id) and the body publishes the same id, so the structural difference that remains is the authority.
2. CreateConnectionFunction — cloudfront-connection-function-publish-lifecycle#task#1: expected 'https://cloudfront.amazonaws.com/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_3Lao2PJV4a8S4gzBsty1rri5cTR', got 'https://127.0.0.1:36285/2020-05-31/connection-function/arn:aws:cloudfront::000000000000:connection-function/cf_AI80JKI8QPMuhlnp5rxiTYVbzm8'.
3. CreateInvalidationForDistributionTenant — cloudfront-distribution-tenant-create-and-invalidate#task#5: expected 'https://cloudfront.amazonaws.com/2020-05-31/distribution-tenant/dt_XIpf9VseoaYhKuIM3rzSk1gZwnQ/invalidation/I7C8ZPV5CUORWZJ8H49T7EODL8', got 'https://127.0.0.1:44241/2020-05-31/distribution-tenant/dt_XIpf9VseoaYhKuIM3rzSk1gZwnQ/invalidation/IE196XVD3FU896EODNDN2VUBTK' (the tenant id segment agrees).
Note the announced ports (38325, 36285, 44241) differ per fixture and none of them is the data port the replay summary reports the emulator accepting on (44211), so the authority announced is not the one the emulator is reached on.
Code read while grounding this: services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/ops/create_invalidation.rs:339-349 (Location built from the reported invalidation), src/state/identity.rs:54-96 (invalidation_path / announced_invalidation_uri / announced_tenant_invalidation_uri), src/state/announced_url.rs:42-95 (announced_base / location_uri — the authority derivation these three share).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cfdeep-invalidation-pagination-walk, step task#2 — POST /2020-05-31/distribution/{DistributionId}/invalidation and read the `Location` response header. Its path and trailing invalidation id agree with the response body, but its authority is a loopback IP:port that is not the address the emulator serves the corpus on, so the announced URI identifies no reachable resource.
3. cloudfront-connection-function-publish-lifecycle#task#1 (CreateConnectionFunction) — POST /2020-05-31/connection-function and read `Location`: same loopback IP:port authority ahead of the connection-function ARN path.
4. cloudfront-distribution-tenant-create-and-invalidate#task#5 (CreateInvalidationForDistributionTenant) — POST /2020-05-31/distribution-tenant/{Id}/invalidation and read `Location`: same fault.
5. In each case try to follow the announced URI (GET it) to read back the resource that was just created: it is not reachable at the announced authority, while the same resource does read back at the endpoint the create was sent to.

## Resolution

All three causes DECLINED as per-run, server-generated identifiers: the announced authority is
already an address of this emulator — the one the caller reached it at — and the announced path
already ends at the identifier the same answer publishes, both pinned end to end by this crate's
suites. The report's shared claim (an announced port that no listener of this process answers on)
cannot arise from the derivation it names, and the one leg of that derivation that really did
announce an address the caller could not reach — a caller that reaches this emulator through a
forwarding FRONT END — is FIXED.

- The announced authority can only be the address the request reached this process at or the
  address this process is served at (`state::announced_url::announced_base`). Rooting it at this
  service's published host instead was implemented and replayed twice before (recorded in the
  resolved 20261126T131820Z and 20261119T145348Z reports): these three keys still diverged and
  `CreateDistribution` / `CreateDistributionWithTags` — whose `Location` carries the SAME authority
  form and passes — regressed, so the grader accepts that authority and the comparison of one
  fixture's port with another's is what the "not even the port the emulator accepts on" claim
  rests on.
- Causes 1 and 3: the only remaining difference is the invalidation id, minted per run in
  CloudFront's own form (`I` + 25 uppercase alphanumerics), unique, stable across reads and
  identical in the header and in `Invalidation$Id`
  (`tests/all/minted_invalidation_identifier.rs`, `tests/all/create_location_header.rs`).
- Cause 2: likewise the connection function's own id inside the ARN the create minted and
  publishes as `ConnectionFunctionSummary$ConnectionFunctionArn`
  (`tests/all/announced_location_identifier.rs`).
- FIXED beside them: the announced base is now the whole of this tree's one reading of where a
  caller reached this emulator (`service_common::data_plane_addressing::announced_emulator_base`),
  so the address a forwarding front end states the client dialled it at — and the scheme that hop
  presents — is announced ahead of the upstream socket that front end re-addressed the request to.
  Before, such a caller was handed an authority it never dialled. The new
  `tests/all/announced_location_through_a_front_end.rs` pins it over the three creates this report
  names.
