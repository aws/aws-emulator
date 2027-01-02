Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-catalog-describe-engine-default-parameters
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-catalog-describe-engine-default-parameters elasticache-catalog-describe-reserved-cache-nodes-offerings elasticache-catalog-describe-service-updates
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*]
Issue-Key: elasticache|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: elasticache|DescribeReservedCacheNodesOfferings|2xx->2xx|$.DescribeReservedCacheNodesOfferingsResponse.DescribeReservedCacheNodesOfferingsResult.ReservedCacheNodesOfferings.ReservedCacheNodesOffering[*]
Issue-Key: elasticache|DescribeServiceUpdates|2xx->2xx|$.DescribeServiceUpdatesResponse.DescribeServiceUpdatesResult.ServiceUpdates.ServiceUpdate[*]
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 4fb64ab8b8753ab014a8dae185579d096a2eb33c

# ElastiCache read-only catalog describes serve synthesized data: engine defaults, reserved-node offerings and service updates all diverge

> _Note: this issue was identified against the code base at commit `4fb64ab8b8753ab014a8dae185579d096a2eb33c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultParameters

## Description
The emulator answers ElastiCache's three read-only catalog describes with locally synthesized content instead of the service's published catalog. Each of the three operations below returns HTTP 200 with a well-formed awsQuery envelope, so the failure is purely in the BODY the catalog provider hands the serializer: entries are invented, re-ordered, or whole modeled lists are omitted. This bundle carries 3 distinct causes, one per operation; all three must be closed.

Cause 1 of 4 — wait, 3 causes total. Cause 1 of 3: DescribeEngineDefaultParameters omits CacheNodeTypeSpecificParameters and diverges on the tail of Parameters.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9): DescribeEngineDefaultParameters -> EngineDefaults, whose members are CacheParameterGroupFamily, Marker, Parameters (ParametersList) and CacheNodeTypeSpecificParameters (CacheNodeTypeSpecificParametersList, "A list of parameters specific to a particular cache node type"). For every engine-default family AWS returns BOTH lists: the per-node-type list carries one CacheNodeTypeSpecificParameter per node-type-sensitive parameter (e.g. maxmemory), each with AllowedValues, MinimumEngineVersion and a CacheNodeTypeSpecificValues list holding one {CacheNodeType, Value} pair for every supported node type (the recording shows 4 such parameters for the family under test, MinimumEngineVersion '7.0.0', AllowedValues '0-', and values covering cache.c7gn.*, cache.m4.*, cache.m5.*, cache.m6g.*, cache.m7g.* and the rest of the family's node types).
  Emulator: CacheNodeTypeSpecificParameters is absent entirely — all four expected CacheNodeTypeSpecificParameter entries are reported 'missing' — and the last stretch of EngineDefaults.Parameters (indices 47..61 in the recording) does not match the family's catalog entries.
  Why: a client that sizes a cache by reading the node-type-specific engine defaults (the standard way to learn the per-node-type maxmemory/limit values before choosing a node type) gets an empty list and concludes the family exposes no node-type-sensitive parameters at all, and the tail of the flat parameter list names/values it does get are not the family's real defaults.
  Fix: the ElastiCache engine-default catalog provider that backs DescribeEngineDefaultParameters — it must populate EngineDefaults.CacheNodeTypeSpecificParameters from the per-family catalog instead of leaving it unset, and the flat Parameters list must come from the same catalog rather than being extended with synthesized entries. This is the DescribeEngineDefaultParameters sibling of the already-open DescribeCacheParameters defects (20261230T043059Z-elasticache-per-family-describecacheparameters-catalogs-are-synthesized-cachenodetypespecificparameters.md and 20261231T002417Z-elasticache-describecacheparameters-on-a-created-cache-parameter-group-serves.md); neither of those covers this operation, and the replay reports this cluster as unowned.
  Traces: elasticache-catalog-describe-engine-default-parameters#task#1.

Cause 2 of 3: DescribeReservedCacheNodesOfferings serves an invented offering catalog.
  AWS: Smithy: DescribeReservedCacheNodesOfferings -> ReservedCacheNodesOfferingMessage.ReservedCacheNodesOfferings, each ReservedCacheNodesOffering carrying ReservedCacheNodesOfferingId, CacheNodeType, Duration, FixedPrice, UsagePrice, ProductDescription, OfferingType and RecurringCharges. The offering list is a published, region-wide price catalog: for a given (CacheNodeType, Duration, ProductDescription) AWS returns one offering per OfferingType, and the price fields are fixed by the catalog — a 'No Upfront' offering has FixedPrice 0.0 and a non-zero hourly RecurringCharge, an 'All Upfront' offering has a non-zero FixedPrice and RecurringChargeAmount 0.0. The offering id is a stable catalog identifier for that tuple, not a per-call value. Recorded behavior: 6 offerings for the queried filter, ordered as the service returns them.
  Emulator: every one of the 6 expected offerings is reported 'missing' — the emulator returns a differently composed list. At index 0 the recording has OfferingType 'No Upfront' / FixedPrice '0.0' / RecurringChargeAmount '0.141'; the emulator returns 'All Upfront' / FixedPrice '1261.44' / RecurringChargeAmount '0.0'. The offering ids it emits are freshly generated per boot rather than stable per tuple, so no id a client stores can be used again.
  Why: PurchaseReservedCacheNodesOffering takes a ReservedCacheNodesOfferingId obtained from this call; with a regenerated id the round trip cannot be replayed, and a cost-planning client reads price points that are not the catalog's.
  Fix: the DescribeReservedCacheNodesOfferings handler's offering catalog/state — the offering set, its ordering and the FixedPrice/UsagePrice/OfferingType/RecurringCharges tuple must come from the fixed catalog, and each offering's id must be derived deterministically from its (CacheNodeType, Duration, ProductDescription, OfferingType) tuple so it survives a restart. The concrete UUID and the exact prices in one recording are catalog values, not a per-run artifact of the environment.
  Traces: elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1 (cluster also covers task#2, task#3).

Cause 3 of 3: DescribeServiceUpdates serves a synthesized service-update catalog.
  AWS: Smithy: DescribeServiceUpdates -> ServiceUpdatesMessage.ServiceUpdates, each ServiceUpdate carrying ServiceUpdateName, ServiceUpdateReleaseDate, ServiceUpdateEndDate, ServiceUpdateSeverity, ServiceUpdateRecommendedApplyByDate, ServiceUpdateStatus, ServiceUpdateDescription, ServiceUpdateType, Engine, EngineVersion, AutoUpdateAfterRecommendedApplyByDate and EstimatedUpdateTime. The update list is an account-independent published catalog of every update the service has released, newest first; names follow the service's own release naming (e.g. 'elasticache-dec-patch-update-202612', 'elasticache-20261106-intel') with the release/end/recommended-apply-by dates that release actually carries.
  Emulator: all 78 expected ServiceUpdate entries are reported 'missing'. Where the recording's first entry is ServiceUpdateName 'elasticache-dec-patch-update-202612' (released 2026-12-04T15:00:00Z, ends 2027-12-04T14:59:59Z, recommended apply-by 2027-01-03T14:59:59Z), the emulator returns a single hand-written placeholder named 'elasticache-apr-patch-update-202604' with its own dates and a description AWS never emits ('Cache engine patch update. Applying this update carries the nodes onto the latest patch release of the engine they run; ...'), and the rest of the catalog is absent.
  Why: a client that enumerates updates to drive BatchApplyUpdateAction/DescribeUpdateActions sees one update name that does not exist in the service and cannot find the update it means to apply; compliance tooling reading ServiceUpdateRecommendedApplyByDate gets a date unrelated to any real release.
  Fix: the DescribeServiceUpdates handler's catalog source — it must serve the full recorded service-update catalog (names, types, severities, engine/engine-version scoping and the three dates per entry) in the service's ordering, not one synthesized stand-in. The specific names and dates are catalog content, not per-run values.
  Traces: elasticache-catalog-describe-service-updates#task#1.

## Evidence
Replay of simparity-wire-aws-v1 (70 fixtures, 589 steps, 553 passed, 35 mismatched, score 93.9%%) — 3 unowned divergence clusters, all HTTP 200 vs 200 with body mismatches:

1) fixture elasticache-catalog-describe-engine-default-parameters step task#1, DescribeEngineDefaultParameters:
   $.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0..3]: missing.
   Expected [0] = {'AllowedValues': '0-', 'MinimumEngineVersion': '7.0.0', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.c7gn.12xlarge', 'Value': '8435798600'}, {'CacheNodeType': 'cache.c7gn.16xlarge', 'Value': '11360986522'}, ... {'CacheNodeType': 'cache.m7g.12xlarge', 'Value': '16871597199'}, ...]}}; actual: member absent.
   Also EngineDefaults.Parameters.Parameter[47] through [61] diverge.

2) fixture elasticache-catalog-describe-reserved-cache-nodes-offerings step task#1 (cluster: task#1, task#2, task#3), DescribeReservedCacheNodesOfferings:
   ReservedCacheNodesOffering[0]: missing — expected {'Duration': '31536000', 'ReservedCacheNodesOfferingId': '27302640-2dbe-415a-9cd7-f437b57f0ee4', 'UsagePrice': '0.0', 'CacheNodeType': 'cache.r6g.large', 'OfferingType': 'No Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeFrequency': 'Hourly', 'RecurringChargeAmount': '0.141'}}, 'FixedPrice': '0.0', 'ProductDescription': 'redis'};
   got {'ReservedCacheNodesOfferingId': 'c02f16fe-6ebd-b685-7d85-ccce1b894c88', 'CacheNodeType': 'cache.r6g.large', 'Duration': '31536000', 'FixedPrice': '1261.44', 'UsagePrice': '0.0', 'ProductDescription': 'redis', 'OfferingType': 'All Upfront', 'RecurringCharges': {'RecurringCharge': {'RecurringChargeAmount': '0.0', 'RecurringChargeFrequency': 'Hourly'}}}.
   Offerings [0] through [5] all reported missing.

3) fixture elasticache-catalog-describe-service-updates step task#1, DescribeServiceUpdates:
   ServiceUpdate[0]: missing — expected {'ServiceUpdateName': 'elasticache-dec-patch-update-202612', 'ServiceUpdateReleaseDate': '2026-12-04T15:00:00Z', 'ServiceUpdateEndDate': '2027-12-04T14:59:59Z', 'ServiceUpdateRecommendedApplyByDate': '2027-01-03T14:59:59Z', 'ServiceUpdateSeverity': 'important', 'ServiceUpdateStatus': 'available', 'ServiceUpdateType': 'engine-update', 'Engine': 'valkey, redis', 'EngineVersion': 'redis 4.x and onwards', 'AutoUpdateAfterRecommendedApplyByDate': 'false', 'EstimatedUpdateTime': '30 minutes per node', 'ServiceUpdateDescription': 'ElastiCache Valkey/Redis patch update. This patch includes important security and stability fixes.'};
   got {'ServiceUpdateName': 'elasticache-apr-patch-update-202604', 'ServiceUpdateReleaseDate': '2026-04-01T00:00:00Z', 'ServiceUpdateEndDate': '2027-04-01T00:00:00Z', 'ServiceUpdateRecommendedApplyByDate': '2026-07-01T00:00:00Z', ... 'ServiceUpdateDescription': 'Cache engine patch update. Applying this update carries the nodes onto the latest patch release of the engine they run; it does not change the engine version the resource is configured with.'}.
   Expected entries ServiceUpdate[0] through ServiceUpdate[77] are all reported missing.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture elasticache-catalog-describe-engine-default-parameters, step task#1 — DescribeEngineDefaultParameters for the recorded CacheParameterGroupFamily; compare EngineDefaults.CacheNodeTypeSpecificParameters (absent) and Parameters[47..61] against the recording.
4. Cause 2: replay fixture elasticache-catalog-describe-reserved-cache-nodes-offerings, step task#1 (also task#2, task#3) — DescribeReservedCacheNodesOfferings with the recorded filter; compare the 6 offerings' OfferingType/FixedPrice/RecurringCharges tuples and ordering, then call it twice across a restart and observe the offering ids change.
5. Cause 3: replay fixture elasticache-catalog-describe-service-updates, step task#1 — DescribeServiceUpdates with no filter; compare the returned catalog against the 78 recorded ServiceUpdate entries.
