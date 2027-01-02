Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-list-instance-type-details
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-list-instance-type-details opensearch-catalog-describe-reserved-instance-offerings
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Key: opensearch|DescribeReservedInstanceOfferings|2xx->2xx|$.ReservedInstanceOfferings[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 6dbbb893dc2f441b79f754169fcc98a7b124a85b

# opensearch instance-type and reserved-instance catalogs serve stale synthetic entries instead of the offered catalog

> _Note: this issue was identified against the code base at commit `6dbbb893dc2f441b79f754169fcc98a7b124a85b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
5 net-new causes, all in the opensearch service's static hardware catalogs. The two read-only catalog surfaces (per-engine-version instance-type details, and reserved-instance offerings) are answered 200 from emulator-synthesised tables whose membership does not match the catalog AWS serves: current-generation search families are absent, retired families are present, and every element index past the first divergence shifts, so a client paging or indexing the list sees entirely different hardware. Related open issue 20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md concerns WHICH engine versions the or1/om2/or2/oi2 families are offered on; it does not cover these clusters (the replay reports them unowned) — the fault here is the catalog's membership itself.

Cause 1 of 5 — ListInstanceTypeDetails omits current-generation i4i/i7i search families (fixture opensearch-catalog-list-instance-type-details, step task#1; cluster also covers task#2..task#5).
AWS: recorded behavior only for the catalog's contents. Smithy: ListInstanceTypeDetails is GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} -> 200 with InstanceTypeDetails: list<InstanceTypeDetails{InstanceType: OpenSearchPartitionInstanceType, EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole, AvailabilityZones}>, paginated by NextToken/MaxResults. The recording shows the response for the requested engine version containing the current-generation storage-optimised families, e.g. an entry {InstanceType: 'i7i.4xlarge.search', InstanceRole: ['data'], WarmEnabled: true, EncryptionEnabled: true, CognitoEnabled: true, AppLogsEnabled: true, AdvancedSecurityEnabled: true} and entries for 'i4i.xlarge.search', 'i4i.8xlarge.search' and 'i7i.xlarge.search'. Note the checked-in model's OpenSearchPartitionInstanceType enum ends at the t4g families and lists none of the i4i/i7i/i8g values, so the model is behind the recording on this point and the recording is the authority.
Emulator: answers 200 but with a different list: at the recorded positions it serves retired families instead — index 13 is 'i2.2xlarge.search' where 'i7i.4xlarge.search' is expected, index 15 'r4.large.search' where 'i4i.xlarge.search' is expected, index 18 'm3.2xlarge.search' where 'i4i.8xlarge.search' is expected, index 25 'i3.16xlarge.search' where 'i7i.xlarge.search' is expected, and 29 element slots diverge in total.
Why: a client that enumerates supported hardware for an engine version (a console picker, a Terraform/CDK validation step, a capacity planner) is told the current-generation instance types are unavailable and the retired ones are available. Any subsequent CreateDomain/UpdateDomainConfig built from that list selects hardware that differs from what AWS offers, and a paginating client indexes into a list whose offsets differ from AWS's.
Fix: the static instance-type catalog table the opensearch ListInstanceTypeDetails handler reads (the same table DescribeInstanceTypeLimits consults) — it must enumerate the families AWS offers for the engine version, not a legacy snapshot.
Traces: opensearch-catalog-list-instance-type-details#task#1 (representative; cluster members task#1..task#5).

Cause 2 of 5 — same catalog gap on the single-instance-type/AZ-retrieving request shape (fixture opensearch-catalog-list-instance-type-details, step task#6).
AWS: recorded behavior only. The recorded 200 again carries 'i7i.4xlarge.search' at index 13, 'i4i.xlarge.search' at 15, 'i4i.8xlarge.search' at 18 and 'i7i.xlarge.search' at 25 with AvailabilityZones null and InstanceRole as recorded per type.
Emulator: 200 with the legacy membership ('i2.2xlarge.search', 'r4.large.search', 'm3.2xlarge.search', 'i3.16xlarge.search' at those indices); 29 element slots diverge.
Why: as cause 1 — the divergence is not confined to one request shape, so a client cannot work around it by re-querying with different filters.
Fix: same catalog table; the fix must hold for every ListInstanceTypeDetails request shape, not just the unfiltered one.
Traces: opensearch-catalog-list-instance-type-details#task#6.

Cause 3 of 5 — same catalog gap when fine-grained access control is not in play (AdvancedSecurityEnabled false across the list) (fixture opensearch-catalog-list-instance-type-details, step task#7; cluster also covers task#8..task#12).
AWS: recorded behavior only. The recorded 200 carries {InstanceType: 'i7i.4xlarge.search', AdvancedSecurityEnabled: false, InstanceRole: ['data'], WarmEnabled: true} at index 13, 'i4i.xlarge.search' at 15, 'i4i.8xlarge.search' at 19 and 'i7i.xlarge.search' at 26.
Emulator: 200 with 'i2.2xlarge.search', 'r4.large.search', 'r7i.2xlarge.search' and 't3.xlarge.search' at those indices; 26 element slots diverge.
Why: as cause 1.
Fix: same catalog table.
Traces: opensearch-catalog-list-instance-type-details#task#7 (cluster members task#7..task#12).

Cause 4 of 5 — same catalog gap on the remaining engine-version/filter combination (fixture opensearch-catalog-list-instance-type-details, step task#13; cluster also covers task#14, task#15).
AWS: recorded behavior only. Recorded 200 again carries 'i7i.4xlarge.search' (index 13), 'i4i.xlarge.search' (15), 'i4i.8xlarge.search' (19) and 'i7i.xlarge.search' (26).
Emulator: 200 with 'i2.2xlarge.search', 'r4.large.search', 'r7i.2xlarge.search', 't3.xlarge.search'; 27 element slots diverge.
Why: as cause 1.
Fix: same catalog table.
Traces: opensearch-catalog-list-instance-type-details#task#13 (cluster members task#13..task#15).

Cause 5 of 5 — DescribeReservedInstanceOfferings returns a generated offering catalog unrelated to the offerings AWS publishes (fixture opensearch-catalog-describe-reserved-instance-offerings, step task#1).
AWS: recorded behavior only for catalog contents. Smithy: DescribeReservedInstanceOfferings is GET /2021-01-01/opensearch/reservedInstanceOfferings -> 200 with ReservedInstanceOfferings: list<ReservedInstanceOffering{ReservedInstanceOfferingId: GUID, InstanceType: OpenSearchPartitionInstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption: ReservedInstancePaymentOption, RecurringCharges}>, paginated. The recording shows a published offering catalog in which each offering is internally consistent: an ALL_UPFRONT offering carries a non-zero FixedPrice with UsagePrice 0.0 and a RecurringChargeAmount of 0.0 (e.g. a 94608000s c7i.xlarge.search offering with FixedPrice 3602.673), while a NO_UPFRONT offering carries FixedPrice 0.0, UsagePrice 0.0 and a non-zero hourly RecurringChargeAmount (e.g. a 94608000s or1.12xlarge.search offering at 2.61/hour), and a PARTIAL_UPFRONT offering carries both a FixedPrice and a non-zero hourly recurring charge.
Emulator: answers 200 with a wholly different, synthesised catalog — different instance types at every position (index 0 'oi2.16xlarge.search' where a c7i.xlarge.search offering is expected, index 1 'm4.4xlarge.search' where an or1.12xlarge.search offering is expected, index 2 'oi2.large.search' where an r8g.16xlarge.search offering is expected), with the NO_UPFRONT entries priced as UsagePrice == RecurringChargeAmount (e.g. UsagePrice 2.6624 with RecurringChargeAmount 2.6624) rather than UsagePrice 0.0, and a different offering count (1554 entries served). The specific ReservedInstanceOfferingId GUIDs are catalog data rather than per-run values, but the requirement is the catalog's membership and per-offering consistency, not any one recorded GUID literal.
Why: PurchaseReservedInstanceOffering takes a ReservedInstanceOfferingId from this list, so a client that reads the catalog cannot find an offering for the instance type it runs, and any cost estimate it computes from FixedPrice/UsagePrice/RecurringCharges is wrong — a NO_UPFRONT offering reported with a non-zero UsagePrice AND an equal recurring charge double-counts the hourly rate.
Fix: the reserved-instance offering catalog the opensearch DescribeReservedInstanceOfferings handler serves — it must come from a fixed published catalog whose per-offering price fields follow the payment option, not be generated per instance type.
Traces: opensearch-catalog-describe-reserved-instance-offerings#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 811 steps, 686 passed, score 84.6%). All five clusters answer the expected HTTP status (200 -> 200) and diverge in the response body only; none carries a stub_path or an owning open issue.

Cause 1 — opensearch-catalog-list-instance-type-details#task#1, ListInstanceTypeDetails, 200 -> 200, 5 affected steps:
  $.InstanceTypeDetails[13]: expected {'InstanceType': 'i7i.4xlarge.search', 'InstanceRole': ['data'], 'WarmEnabled': True, 'EncryptionEnabled': True, 'CognitoEnabled': True, 'AppLogsEnabled': True, 'AdvancedSecurityEnabled': True, 'AvailabilityZones': None}, got {'InstanceType': 'i2.2xlarge.search', 'InstanceRole': ['data','master'], ...}
  $.InstanceTypeDetails[15]: expected 'i4i.xlarge.search', got 'r4.large.search'
  $.InstanceTypeDetails[18]: expected 'i4i.8xlarge.search', got 'm3.2xlarge.search' (EncryptionEnabled False)
  $.InstanceTypeDetails[25]: expected 'i7i.xlarge.search', got 'i3.16xlarge.search'
  29 diverging element slots in total (indices 13,14,15,16,18,21,25,26,32,37,41,42,43,49,54,57,58,59,69,70,71,74,78,81,83,84,85,86,87).

Cause 2 — opensearch-catalog-list-instance-type-details#task#6, ListInstanceTypeDetails, 200 -> 200: same substitutions at indices 13/15/18/25 ('i7i.4xlarge.search'->'i2.2xlarge.search', 'i4i.xlarge.search'->'r4.large.search', 'i4i.8xlarge.search'->'m3.2xlarge.search', 'i7i.xlarge.search'->'i3.16xlarge.search'); 29 diverging slots.

Cause 3 — opensearch-catalog-list-instance-type-details#task#7, ListInstanceTypeDetails, 200 -> 200, 6 affected steps: expected 'i7i.4xlarge.search' at [13] got 'i2.2xlarge.search'; expected 'i4i.xlarge.search' at [15] got 'r4.large.search'; expected 'i4i.8xlarge.search' at [19] got 'r7i.2xlarge.search'; expected 'i7i.xlarge.search' at [26] got 't3.xlarge.search'; 26 diverging slots.

Cause 4 — opensearch-catalog-list-instance-type-details#task#13, ListInstanceTypeDetails, 200 -> 200, 3 affected steps: expected 'i7i.4xlarge.search' at [13] got 'i2.2xlarge.search'; 'i4i.xlarge.search' at [15] got 'r4.large.search'; 'i4i.8xlarge.search' at [19] got 'r7i.2xlarge.search'; 'i7i.xlarge.search' at [26] got 't3.xlarge.search'; 27 diverging slots.

Cause 5 — opensearch-catalog-describe-reserved-instance-offerings#task#1, DescribeReservedInstanceOfferings, 200 -> 200:
  $.ReservedInstanceOfferings[0]: expected {'InstanceType': 'c7i.xlarge.search', 'Duration': 94608000, 'FixedPrice': 3602.673, 'UsagePrice': 0.0, 'PaymentOption': 'ALL_UPFRONT', 'RecurringCharges': [{'RecurringChargeAmount': 0.0, 'RecurringChargeFrequency': 'Hourly'}], 'CurrencyCode': 'USD'}, got {'InstanceType': 'oi2.16xlarge.search', 'Duration': 94608000, 'FixedPrice': 0.0, 'UsagePrice': 2.6624, 'PaymentOption': 'NO_UPFRONT', 'RecurringCharges': [{'RecurringChargeAmount': 2.6624, 'RecurringChargeFrequency': 'Hourly'}]}
  $.ReservedInstanceOfferings[1]: expected a NO_UPFRONT 'or1.12xlarge.search' offering (FixedPrice 0.0, UsagePrice 0.0, RecurringChargeAmount 2.61), got an ALL_UPFRONT 'm4.4xlarge.search' offering (Duration 31536000, FixedPrice 7241.67)
  $.ReservedInstanceOfferings[2]: expected a PARTIAL_UPFRONT 'r8g.16xlarge.search' offering (FixedPrice 18367.6615, RecurringChargeAmount 2.097), got a NO_UPFRONT 'oi2.large.search' offering (UsagePrice 0.1248)
  every element slot up to index 1553 diverges.

Smithy evidence (services/service-com-amazonaws-opensearch-amazonopensearchservice/smithy-model/com-amazonaws-opensearch-amazonopensearchservice.json): ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} -> InstanceTypeDetailsList, paginated NextToken/MaxResults(range max 100); InstanceTypeDetails.InstanceType targets enum OpenSearchPartitionInstanceType; DescribeReservedInstanceOfferings GET /2021-01-01/opensearch/reservedInstanceOfferings -> ReservedInstanceOfferingList; ReservedInstanceOffering = {ReservedInstanceOfferingId: GUID(len 36, hex-dash pattern), InstanceType: OpenSearchPartitionInstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption: ReservedInstancePaymentOption, RecurringCharges}. The checked-in OpenSearchPartitionInstanceType enum lists no i4i/i7i/i8g/oi2/or2/om2 values at all (it ends at t4g.medium.search), i.e. the model lags both the recording and the emulator here, so the recorded catalog is the authority.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture opensearch-catalog-list-instance-type-details step task#1 — GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} — and compare $.InstanceTypeDetails element-by-element with the recorded response; indices 13/15/18/25 serve i2.2xlarge.search / r4.large.search / m3.2xlarge.search / i3.16xlarge.search instead of i7i.4xlarge.search / i4i.xlarge.search / i4i.8xlarge.search / i7i.xlarge.search.
3. Causes 2-4: replay the same fixture's steps task#6, task#7 and task#13 (the other request shapes: single instance-type filter, and the non-FGAC engine versions) and observe the same substitution at the corresponding indices.
4. Cause 5: replay fixture opensearch-catalog-describe-reserved-instance-offerings step task#1 — GET /2021-01-01/opensearch/reservedInstanceOfferings — and compare $.ReservedInstanceOfferings with the recording: the instance types, durations, payment options and prices differ at every index, and each NO_UPFRONT entry is served with UsagePrice equal to its RecurringChargeAmount instead of UsagePrice 0.0.
5. Re-replay all five keys after the fix: opensearch-catalog-list-instance-type-details#task#1, #task#6, #task#7, #task#13 and opensearch-catalog-describe-reserved-instance-offerings#task#1.
