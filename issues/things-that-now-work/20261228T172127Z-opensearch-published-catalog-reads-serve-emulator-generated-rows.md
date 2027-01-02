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
Issue-Commit: c1c9bb04c812848d9b645cf98c2ae1c2cfef81ef

# opensearch published catalog reads serve emulator-generated rows for instance types and reserved-instance offerings

> _Note: this issue was identified against the code base at commit `c1c9bb04c812848d9b645cf98c2ae1c2cfef81ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
Five net-new wire divergences on the `opensearch` surface share ONE root cause: the two read-only catalog operations answer from rows the emulator generates (synthesised instance-type rows and synthesised offering rows with minted ids and prices) instead of AWS's published catalogs. The response shapes are right; the membership, the ordering and the per-row attribute values are not. There are 5 causes to close.

Cause 1 of 5: ListInstanceTypeDetails membership and ordering diverge for the default (RetrieveAZs-less, unfiltered) read (fixture opensearch-catalog-list-instance-type-details, step task#1).
AWS: Smithy ListInstanceTypeDetails -> GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, 200; output InstanceTypeDetails: InstanceTypeDetailsList of InstanceTypeDetails {InstanceType, EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole, AvailabilityZones}; paginated on NextToken/MaxResults (MaxResults @range max 100). The model does not enumerate the catalog, so the rows are recorded behavior only: AWS serves the published per-engine-version instance-type catalog, in a stable order, and each row's InstanceRole and *Enabled flags are that instance type's real capability set.
Emulator: answers 200 with a list of the right shape but the wrong contents - rows the recording contains are absent (e.g. the 'i2.2xlarge.search' and 'i2.xlarge.search' rows), rows the recording does not contain are present (e.g. an 'ultrawarm1.xlarge.search' row with InstanceRole ['ultra_warm'] and WarmEnabled false, and an 'r5.24xlarge.search' row), and rows that do appear in both land at different positions with different InstanceRole sets (e.g. 'c5.4xlarge.search' served with InstanceRole ['data','master','coordinator']). 24 list positions diverge on this one step.
Why: a client that reads this catalog to validate or offer an instance type for a domain is offered a type AWS will refuse at CreateDomain, and is not offered a type AWS accepts; a client that reads InstanceRole to decide whether a type can serve as a dedicated master or a coordinator gets the wrong answer for types that do appear.
Fix: the instance-type catalog the ListInstanceTypeDetails handler reads (the service crate's static catalog data), not the handler's serializer - the row shape is already correct.

Cause 2 of 5: the same divergence on the second engine-version/filter combination in the fixture (fixture opensearch-catalog-list-instance-type-details, step task#6).
AWS: as Cause 1; for this combination the recording's row at the diverging positions is again the 'i2.2xlarge.search' / 'i2.xlarge.search' pair, and the row ordering differs from Cause 1's because the catalog AWS serves is per-engine-version.
Emulator: 200 with 23 diverging positions - 'c4.xlarge.search' and 'r5.2xlarge.search' stand where 'i2.2xlarge.search' and 'i2.xlarge.search' belong, and extra 'r5.24xlarge.search' / 'i2.2xlarge.search' rows appear (the latter with EncryptionEnabled false where the recording has it true).
Why: same as Cause 1, and additionally the emulator does not vary the catalog per engine version the way AWS does, so a client cannot discover that a type is unavailable on an older engine version.
Fix: same catalog as Cause 1, keyed by the requested EngineVersion.

Cause 3 of 5: the same divergence on the AdvancedSecurityEnabled=false slice (fixture opensearch-catalog-list-instance-type-details, step task#7).
AWS: as Cause 1; the recording's rows for this slice carry AdvancedSecurityEnabled false and still include 'i2.2xlarge.search' and 'i2.xlarge.search'.
Emulator: 200 with 19 diverging positions - 'c4.xlarge.search' and 'r5.4xlarge.search' occupy those slots, plus extra 'r5.24xlarge.search' and 'i2.2xlarge.search' rows.
Why: same as Cause 1.
Fix: same catalog as Cause 1.

Cause 4 of 5: the same divergence on the remaining slice of the fixture (fixture opensearch-catalog-list-instance-type-details, step task#13).
AWS: as Cause 1.
Emulator: 200 with 20 diverging positions - 'c4.xlarge.search' and 'd2.xlarge.search' stand where 'i2.2xlarge.search' and 'i2.xlarge.search' belong, plus the same extra 'r5.24xlarge.search' and 'i2.2xlarge.search' rows.
Why: same as Cause 1.
Fix: same catalog as Cause 1.

Cause 5 of 5: DescribeReservedInstanceOfferings serves minted offering ids, instance types and prices (fixture opensearch-catalog-describe-reserved-instance-offerings, step task#1).
AWS: Smithy DescribeReservedInstanceOfferings -> GET /2021-01-01/opensearch/reservedInstanceOfferings, 200; output ReservedInstanceOfferings: ReservedInstanceOfferingList of {ReservedInstanceOfferingId (GUID, @length 36, @pattern ^\p{XDigit}{8}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{12}$), InstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption, RecurringCharges}; paginated. The model does not enumerate offerings, so the catalog is recorded behavior only: AWS serves its published reserved-instance offering catalog - one row per (InstanceType, Duration, PaymentOption) the service actually sells, with that offering's real FixedPrice/UsagePrice/RecurringCharges and its stable offering id.
Emulator: answers 200 but every offering row is generated. The ids are version-5-style deterministic UUIDs minted by the emulator rather than the catalog's ids, and the (InstanceType, Duration, PaymentOption, price) tuples do not match: where the recording's first rows are an ALL_UPFRONT 'c7i.xlarge.search' 94608000s offering at FixedPrice 3602.673 / UsagePrice 0.0 and a NO_UPFRONT 'or1.12xlarge.search' 94608000s offering at RecurringChargeAmount 2.61, the emulator serves a NO_UPFRONT 'oi2.16xlarge.search' offering at UsagePrice 2.6624 and an ALL_UPFRONT 'm4.4xlarge.search' 31536000s offering at FixedPrice 7241.67. Over 1500 list positions diverge.
Why: the offering id is the handle PurchaseReservedInstanceOffering takes, so a client that lists offerings and purchases the one it chose passes an id AWS has never issued; and a client that reads FixedPrice/UsagePrice/RecurringCharges to size a reservation computes a cost from invented numbers. The per-row prices and ids are the whole point of this operation.
Fix: the reserved-instance offering catalog the DescribeReservedInstanceOfferings handler reads - replace the generated rows with AWS's published offering catalog; the id generator must not mint ids for catalog rows.

Note on prior art: 20261224T013056Z-opensearch-catalog-reads-serve-generated-rows-listinstancetypedetails-and.md and 20261127T163416Z-es-describereservedinstanceofferings-omits-nexttoken-so-a-truncated-offerings.md are both already RESOLVED and therefore cover none of these; the replay reports owned_by empty for all five clusters. The open issue 20261227T085101Z-opensearch-package-catalog-reads-serve-emulator-authored-metadata.md covers the opensearch PACKAGE catalog (DescribePackages / GetPackageVersionHistory) and does not reach the instance-type or reserved-instance catalogs reported here.

## Evidence
Cause 1 - fixture opensearch-catalog-list-instance-type-details step task#1, ListInstanceTypeDetails, expected 200 / actual 200, 24 diverging positions (cluster also covers task#2..task#5):
  $.InstanceTypeDetails[14]: missing - expected InstanceType 'i2.2xlarge.search' (InstanceRole ['data','master']), got 'c5.4xlarge.search' (InstanceRole ['data','master','coordinator'])
  $.InstanceTypeDetails[64]: missing - expected 'i2.xlarge.search', got 'i3.4xlarge.search'
  $.InstanceTypeDetails[1]: extra - expected 'm7i.2xlarge.search', got 'ultrawarm1.xlarge.search' (InstanceRole ['ultra_warm'], WarmEnabled false)
  $.InstanceTypeDetails[3]: extra - expected 'c4.2xlarge.search', got 'r5.24xlarge.search'

Cause 2 - same fixture step task#6, 23 diverging positions:
  $.InstanceTypeDetails[14]: missing - expected 'i2.2xlarge.search', got 'c4.xlarge.search'
  $.InstanceTypeDetails[62]: missing - expected 'i2.xlarge.search', got 'r5.2xlarge.search'
  $.InstanceTypeDetails[2]: extra - expected 'r4.2xlarge.search', got 'r5.24xlarge.search'
  $.InstanceTypeDetails[6]: extra - expected 'r7i.12xlarge.search', got 'i2.2xlarge.search' with EncryptionEnabled false

Cause 3 - same fixture step task#7, 19 diverging positions (cluster also covers task#8..task#12):
  $.InstanceTypeDetails[14]: missing - expected 'i2.2xlarge.search', got 'c4.xlarge.search'
  $.InstanceTypeDetails[65]: missing - expected 'i2.xlarge.search', got 'r5.4xlarge.search'
  $.InstanceTypeDetails[2]: extra - expected 'r4.2xlarge.search', got 'r5.24xlarge.search'

Cause 4 - same fixture step task#13, 20 diverging positions (cluster also covers task#14, task#15):
  $.InstanceTypeDetails[14]: missing - expected 'i2.2xlarge.search', got 'c4.xlarge.search'
  $.InstanceTypeDetails[63]: missing - expected 'i2.xlarge.search', got 'd2.xlarge.search'
  $.InstanceTypeDetails[6]: extra - expected 'r7i.12xlarge.search', got 'i2.2xlarge.search'

Cause 5 - fixture opensearch-catalog-describe-reserved-instance-offerings step task#1, DescribeReservedInstanceOfferings, expected 200 / actual 200, >1500 diverging positions:
  $.ReservedInstanceOfferings[0]: expected {InstanceType 'c7i.xlarge.search', Duration 94608000, FixedPrice 3602.673, UsagePrice 0.0, PaymentOption 'ALL_UPFRONT', RecurringChargeAmount 0.0, ReservedInstanceOfferingId '00787c52-292d-465f-81d8-beb2fca1e90b'}, got {InstanceType 'oi2.16xlarge.search', Duration 94608000, FixedPrice 0.0, UsagePrice 2.6624, PaymentOption 'NO_UPFRONT', RecurringChargeAmount 2.6624, ReservedInstanceOfferingId '0002502b-2194-514b-8318-652bc23750c4'}
  $.ReservedInstanceOfferings[1]: expected {InstanceType 'or1.12xlarge.search', Duration 94608000, PaymentOption 'NO_UPFRONT', RecurringChargeAmount 2.61}, got {InstanceType 'm4.4xlarge.search', Duration 31536000, FixedPrice 7241.67, PaymentOption 'ALL_UPFRONT'}
  (the specific ids/prices above are the recording's fill of the catalog, cited to show the row tuples do not correspond; the requirement is that the rows BE AWS's published catalog, not these literals)

All five clusters reported verdict=mismatch with stub_path empty and owned_by empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Causes 1-4: replay fixture opensearch-catalog-list-instance-type-details steps task#1, task#6, task#7 and task#13 - GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} with the fixture's filters - and compare InstanceTypeDetails position by position with the recorded response. On every one of the four steps the 'i2.2xlarge.search' and 'i2.xlarge.search' rows are absent and an 'r5.24xlarge.search' row (and, on task#1, an 'ultrawarm1.xlarge.search' row) is present that the recording does not have.
3. Cause 5: replay fixture opensearch-catalog-describe-reserved-instance-offerings step task#1 - GET /2021-01-01/opensearch/reservedInstanceOfferings - and compare ReservedInstanceOfferings position by position; every row's ReservedInstanceOfferingId, InstanceType, Duration, PaymentOption and price fields differ from the recording's, confirming the rows are generated rather than read from AWS's published offering catalog.

## Resolution (causes 1-4 fixed as far as the rules go; their residual membership and cause 5 declined)

Three defects of the instance-type catalog were derivable and are fixed:

* a release's published catalog is held in a table of ITS OWN, filled with that release's
  entries and no others, so the width the walk reduces a key's hash to follows that
  release's entry count. The listing was the walk of a table sized for the WHOLE catalog,
  narrowed to the release, which put the entries of every release in the wrong order;
* a storage-optimized instance generation is offered from the release that GENERATION
  arrived on, whichever processor a half of it runs; only a hot-tier family's scope follows
  the engine build its processor needs. The Intel halves of the fourth NVMe generation and
  of the current fleet's own storage generation carried the hot-tier x86 fleet's
  prerequisite, so releases that predate those generations published them;
* a family is published in the sizes its own published ladder carries and in no other, so a
  value of the stale modelled snapshot naming a size above that ladder names no instance
  type; the fifth generation's general-purpose and memory-optimized families published a
  size above theirs.

The recorded page now matches entry for entry where it did not before. What remains open is
WHICH instance types each release offers, row for row: the model does not enumerate the
catalog, no published source states the per-release set, and the recording is its only
statement of it.

Cause 5 (DescribeReservedInstanceOfferings) - DECLINED, for the reason the earlier report of
the same cluster records: each row is identified by `ReservedInstanceOfferingId`, a GUID the
service mints per published offering, and priced with published figures; no rule produces
either, so matching the recorded page would mean transcribing it. Everything the model and
the documented pricing semantics fix is served - one offering per published instance type for
each term and payment option, ids of the modelled GUID shape that are stable across calls and
accepted by `PurchaseReservedInstanceOffering`, the catalog in ascending id order, and the
price members each payment option implies.
