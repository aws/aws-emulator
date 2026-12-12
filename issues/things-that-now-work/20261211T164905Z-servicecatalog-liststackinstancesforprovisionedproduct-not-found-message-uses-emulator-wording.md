Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-provisioned-product-reads-unknown-id
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-provisioned-product-reads-unknown-id
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|ListStackInstancesForProvisionedProduct|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 05588da2bcc9282b0be3f788f67b7860cbae6e1a

# ListStackInstancesForProvisionedProduct not-found message uses emulator wording

> _Note: this issue was identified against the code base at commit `05588da2bcc9282b0be3f788f67b7860cbae6e1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStackInstancesForProvisionedProduct

## Description
ONE net-new wire divergence in the emulated AWS Service Catalog service (sdkId servicecatalog): ListStackInstancesForProvisionedProduct refuses an unknown provisioned-product id with the right status and error kind but with message text AWS never emits. One cause, to be closed before this issue is submitted.

Related-but-not-covering open issues: 20261209T145314Z-servicecatalog-service-catalog-error-paths-skip-duplicate-in-use.md bundles nine servicecatalog error-path message/validation faults, but its Issue-Keys cover AssociateBudgetWithResource, ListPortfolios, ListPortfoliosForProduct, DescribeProvisionedProduct, CreateProvisionedProductPlan, DescribeProvisioningParameters, DisassociateServiceActionFromProvisioningArtifact, DeleteServiceAction and ExecuteProvisionedProductServiceAction only — ListStackInstancesForProvisionedProduct is in none of them, and the replay reports this cluster with an EMPTY owned_by. 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md covers portfolio/product operations, not this one.

Cause 1 of 1: the provisioned-product-not-found message for ListStackInstancesForProvisionedProduct is emulator-worded.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): ListStackInstancesForProvisionedProduct input {AcceptLanguage, ProvisionedProductId (required, target Id, @length 1..100, pattern ^[a-zA-Z0-9_\-]*$), PageToken, PageSize @range 0..20}, output {StackInstances, NextPageToken}, modeled errors InvalidParametersException | ResourceNotFoundException (both errorKind client, httpError 400). The recorded response for a ProvisionedProductId that does not exist is HTTP 400 with Message "ProvisionedProduct not found: <ProvisionedProductId>". Fixed text: the CamelCase token "ProvisionedProduct not found: "; the single variable part is the ProvisionedProductId echoed from the request (the recording's pp-zzzzzzzzzzzzz is that run's probe value, not part of the template).
Emulator: same HTTP 400 and same error kind, but Message 'Provisioned product not found: <ProvisionedProductId>' — the resource is named with the two-word lowercase prose form 'Provisioned product' instead of AWS's CamelCase shape name 'ProvisionedProduct'. Note this is the phrasing AWS DOES use for DescribeProvisionedProduct, so the emulator is reusing one operation's template across an operation that words it differently.
Why: the status and error code are right, so a client's control flow reaches its not-found branch, but any client, SDK wrapper, log scraper or recorded-expectation test that matches Service Catalog's message text for this call sees text AWS never produces. It also erases the per-operation distinction AWS makes between the 'ProvisionedProduct not found: <id>' and 'Provisioned product not found: <id>' templates, so a fix that normalises both to one string is wrong.
Fix: the not-found error construction in the ListStackInstancesForProvisionedProduct handler (its provisioned-product lookup path) — emit AWS's own template for this operation rather than the shared DescribeProvisionedProduct wording.
Traces: servicecatalog-provisioned-product-reads-unknown-id#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, "/__admin/health answered 200 and the :33695 data listener accepts"; 435 steps total, 364 passed, 63 mismatched, 8 blocked, 0 errored, score 83.7%, 29 divergence clusters). This cluster is verdict=mismatch with EMPTY stub_path and EMPTY owned_by, i.e. net-new.

Cause 1 — servicecatalog-provisioned-product-reads-unknown-id#task#1, ListStackInstancesForProvisionedProduct, expected_status 400 / actual_status 400, divergence_key servicecatalog|ListStackInstancesForProvisionedProduct|status=400->400|keys=$.Message (affected_count 1):
  $.Message: value_mismatch (expected 'ProvisionedProduct not found: pp-zzzzzzzzzzzzz', got 'Provisioned product not found: pp-zzzzzzzzzzzzz')

The id pp-zzzzzzzzzzzzz is the fixture's deliberately-absent probe id filling the template's variable slot; the requirement is the fixed prefix 'ProvisionedProduct not found: ' followed by the ProvisionedProductId taken from the request. The HTTP status (400) and the error classification (ResourceNotFoundException, client, httpError 400) already match — the response body's Message is the only divergence.

Model evidence (smithy_query query=operation operation=ListStackInstancesForProvisionedProduct, model_path services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): ProvisionedProductId required (Id, @length 1..100), errors = InvalidParametersException | ResourceNotFoundException, both errorKind client with httpError 400. The model constrains the error classification but not the message wording, so the wording above is recorded behavior only, taken from the fixture's recorded response.

Bootstrap gate: servicecatalog is bootstrapped (service-com-amazonaws-servicecatalog-aws242servicecatalogservice is in get_bootstrap_status().bootstrapped; pending is empty).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout (servicecatalog is bootstrapped).
2. Replay fixture servicecatalog-provisioned-product-reads-unknown-id step task#1: call ListStackInstancesForProvisionedProduct with a ProvisionedProductId that does not exist (the fixture uses a syntactically valid but absent pp- id).
3. Observe HTTP 400 — correct — but with body Message 'Provisioned product not found: <ProvisionedProductId>' where AWS returns 'ProvisionedProduct not found: <ProvisionedProductId>'.
4. Compare with DescribeProvisionedProduct, which AWS DOES word as 'Provisioned product not found: ...'; the two templates must stay distinct.
5. Full sweep: replay_wire_corpus() reproduces this cluster. Re-replay servicecatalog-provisioned-product-reads-unknown-id#task#1 to confirm the fix.
