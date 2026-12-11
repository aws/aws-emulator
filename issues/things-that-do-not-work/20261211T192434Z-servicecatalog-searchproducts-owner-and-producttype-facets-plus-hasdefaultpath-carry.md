Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-product-view-describe-and-search-for-launch-path-holder
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|SearchProducts|2xx->2xx|$.ProductViewSummaries[Name="sim2real-probe-scview-prod-d149449f"].HasDefaultPath
Issue-Related: 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: e2bb0a83fdfe66ea795fa9b0492f829fed711c04

# SearchProducts Owner and ProductType facets plus HasDefaultPath carry emulator-internal values

> _Note: this issue was identified against the code base at commit `e2bb0a83fdfe66ea795fa9b0492f829fed711c04`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchProducts

## Description
ONE net-new wire divergence in the emulated AWS Service Catalog service (service token `servicecatalog`): SearchProducts answers 200 with a well-formed body, but every value the response is consulted for is an emulator-internal value rather than the one AWS computes — both product-view aggregation facet values and the HasDefaultPath flag on the returned ProductViewSummary. One cause, to be closed before this issue is submitted.

Related-but-not-covering open issues (named as required, none of them owns this replay key — the replay reports this cluster with an EMPTY owned_by): 20261209T145314Z-servicecatalog-service-catalog-read-responses-omit-aws-managed-tags.md, 20261209T184125Z-servicecatalog-searchproducts-returns-wrong-productviewaggregations-vocabulary-and-hasdefaultpath.md, 20261210T001336Z-servicecatalog-searchproducts-returns-non-aws-product-view-aggregation-values.md and 20261210T082122Z-servicecatalog-searchproducts-aggregation-values-and-summary-hasdefaultpath-diverge-from.md all describe this same SearchProducts response, but each one's Issue-Key pins the summary path to a per-run GENERATED product name (e.g. ProductViewSummaries[Name="sim2real-probe-scview-prod-b9ca7178"].HasDefaultPath), while this run's cluster key carries a different generated name (…prod-d149449f). Because the ownership match is on the divergence key, none of those keys ever matches a later run and the cluster keeps coming back as net-new. Whoever fixes this should treat the generated product name as a per-environment value, not part of the key: fixing the behavior below closes all four.

Cause 1 of 1: SearchProducts reports non-AWS aggregation facet values and a constant default-path flag.
AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json) — SearchProducts input {AcceptLanguage @length 0..100, Filters: ProductViewFilters (map), PageSize: PageSizeMax100 @range 0..100 default 0, SortBy, SortOrder, PageToken}, output {ProductViewSummaries: list<ProductViewSummary>, ProductViewAggregations: map<ProductViewAggregationType, list<ProductViewAggregationValue>>, NextPageToken}, single modeled error InvalidParametersException (client, httpError 400). ProductViewAggregationValue = {Value: AttributeValue, ApproximateCount: integer default 0}; ProductViewSummary.HasDefaultPath = boolean, default false, documented "Indicates whether the product has a default path. If the product does not have a default path, call ListLaunchPaths to disambiguate between paths." The model places no constraint on the facet VALUES, so for the two facets this is recorded behavior only: the recording shows the Owner facet's Value being the 12-digit AWS account id that owns the catalog, and the ProductType facet's Value being the fixed token 'ServiceCatalog' (the service-level product type), not the artifact's template-type token. In the same response, a product reachable only through an explicit portfolio launch path has HasDefaultPath false, so AWS COMPUTES the flag from whether the product actually has a default launch path. This cause is a 200-vs-200 value divergence: no HTTP status, error code or error message is involved on either side.
Emulator: the Owner facet Value is the product's Owner display string ('Example Owner' in this recording), the ProductType facet Value is the provisioning-artifact template type ('CLOUD_FORMATION_TEMPLATE'), and the matching ProductViewSummaries entry reports HasDefaultPath true. Status 200 as expected.
Why: the aggregations are search facets a client renders and then feeds straight back as Filters on a follow-up SearchProducts call; facet values the service will not accept as filter values make faceted search unusable, and an Owner facet keyed on a free-text display string instead of the owning account id makes cross-account grouping wrong. HasDefaultPath is a branch instruction: told true, a client skips ListLaunchPaths and calls ProvisionProduct with no PathId, which AWS refuses for a product that has no default path — so the emulator steers callers into a request real AWS rejects.
Fix: the aggregation construction in the SearchProducts handler (aggregate Owner by the owning account id and ProductType by the catalog's service-level product-type token) plus the shared HasDefaultPath computation in the ProductViewSummary projection the handler reuses, which must derive the flag from the product's launch-path state instead of emitting a constant.
Traces: servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true ("/__admin/health answered 200 and the :39467 data listener accepts"), 435 steps total — 364 passed, 63 mismatched, 8 blocked, score 83.7%, 29 divergence clusters, bootstrap_signal false. This cluster is verdict=mismatch, expected_status 200 / actual_status 200, stub_path EMPTY and owned_by EMPTY, i.e. net-new; every other cluster in the sweep was already owned by an open issue.

Cause 1 — fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder, step task#12, operation SearchProducts, divergence_key servicecatalog|SearchProducts|status=200->200|keys=$.ProductViewAggregations.Owner[0].Value,$.ProductViewAggregations.ProductType[0].Value,$.ProductViewSummaries[Name="sim2real-probe-scview-prod-d149449f"].HasDefaultPath (affected_count 1):
  $.ProductViewAggregations.Owner[0].Value: value_mismatch (expected '000000000000', got 'Example Owner')
  $.ProductViewAggregations.ProductType[0].Value: value_mismatch (expected 'ServiceCatalog', got 'CLOUD_FORMATION_TEMPLATE')
  $.ProductViewSummaries[Name="sim2real-probe-scview-prod-d149449f"].HasDefaultPath: value_mismatch (expected False, got True)

Per-run values vs requirements: '000000000000' is this environment's account id and 'sim2real-probe-scview-prod-d149449f' is a generated product name — neither is a requirement. The requirements are that the Owner facet value IS the owning account id of the calling account, that the ProductType facet value is the fixed token 'ServiceCatalog', and that HasDefaultPath is false for a product with no default launch path.

Model evidence (smithy_query query=operation operation=SearchProducts; query=shape shape=ProductViewSummary,ProductViewAggregationValue,ProductViewAggregationType against services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): SearchProductsOutput = ProductViewSummaries + ProductViewAggregations (map<ProductViewAggregationType, list<ProductViewAggregationValue>>) + NextPageToken; ProductViewAggregationValue = Value (AttributeValue) + ApproximateCount (integer, default 0); ProductViewSummary.HasDefaultPath = boolean, default false, documented against ListLaunchPaths. The model constrains neither facet value, hence "recorded behavior only" for the two facets.

Bootstrap gate: servicecatalog is bootstrapped (get_bootstrap_status lists service-com-amazonaws-servicecatalog-aws242servicecatalogservice under bootstrapped; pending is empty), so this fidelity finding is filed rather than deferred.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout (servicecatalog is bootstrapped).
2. Replay fixture servicecatalog-product-view-describe-and-search-for-launch-path-holder up to step task#12: create a product, attach it to a portfolio so the product is reachable only through an explicit launch path, then call SearchProducts with a filter that selects that product.
3. Inspect the 200 response:
   - ProductViewAggregations.Owner[0].Value is the product's Owner display string instead of the 12-digit owning account id.
   - ProductViewAggregations.ProductType[0].Value is 'CLOUD_FORMATION_TEMPLATE' instead of the fixed token 'ServiceCatalog'.
   - The ProductViewSummaries entry for that product reports HasDefaultPath true where AWS reports false (the product has no default launch path).
4. Full sweep: replay_wire_corpus() reproduces this cluster. Re-replay servicecatalog-product-view-describe-and-search-for-launch-path-holder#task#12 to confirm the fix.
