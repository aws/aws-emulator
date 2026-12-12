Issue-Source: trace-sweep-divergence
Issue-Trace: es-package-filter-and-commit-message-bounds
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-package-filter-and-commit-message-bounds es-update-package-commit-message-length-bound
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|UpdatePackage|2xx->2xx|$.PackageDetails.CreatedAt
Issue-Key: es|UpdatePackage|2xx->2xx|$.PackageDetails.LastUpdatedAt
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: a2f70973c340706c63ac8b0bcf1819db3ad85de5

# es UpdatePackage serializes PackageDetails.CreatedAt/LastUpdatedAt at host-clock sub-millisecond precision

> _Note: this issue was identified against the code base at commit `a2f70973c340706c63ac8b0bcf1819db3ad85de5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePackage

## Description
The UpdatePackage response writes its two epoch-second timestamps at the raw host clock's precision instead of the granularity AWS serializes. 1 cause.

Cause 1 of 1: UpdatePackage.PackageDetails.CreatedAt and UpdatePackage.PackageDetails.LastUpdatedAt.

AWS: Smithy (com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015): UpdatePackage POST /2015-01-01/packages/update -> 200, output UpdatePackageResponse with member PackageDetails (shape PackageDetails); its CreatedAt and LastUpdatedAt members target the service's timestamp shape and are serialized by the restJson epoch-seconds rule. The model states no precision, so this is recorded behavior only: every epoch-second timestamp in the recorded es package responses in this corpus carries at most three fractional digits (millisecond granularity) -- e.g. the replayed catalog rows serialize CreatedAt as 1745506273.179 and LastUpdatedAt as 1753272650.518. The requirement is the granularity of the number, never a particular instant: an instant from one run is a per-run value, not part of the contract. It is also correct and expected that CreatedAt and LastUpdatedAt differ after an update -- only the precision diverges.

Emulator: emits the host clock verbatim, producing seven fractional digits: $.PackageDetails.CreatedAt = 1797041831.1423109 and $.PackageDetails.LastUpdatedAt = 1797041836.1948333, against a recorded shape class of millisecond-granularity epoch seconds. Status is 200 as recorded and no other member diverges, so this is purely a serialization-precision defect.

Why: a client that round-trips the value through a millisecond-precision time type (the JVM Instant/Date path, JavaScript Date, most SQL TIMESTAMP columns) truncates or rounds it, so the value it writes back no longer equals the value it read. Equality-based change detection and conditional updates keyed on a package's last-updated timestamp therefore fire spuriously, and a client that compares the UpdatePackage reply's LastUpdatedAt with the value a subsequent DescribePackages/GetPackageVersionHistory read returns can see them disagree in the low-order digits.

Fix: the UpdatePackage handler's response serializer in the es crate -- round/format epoch-second timestamps to millisecond granularity at the serialization boundary, the same boundary the sibling package responses go through.

Related but NOT covering this: open issue 20261209T121148Z-es-epoch-second-timestamps-carry-host-clock-microsecond.md ("es: epoch-second timestamps carry host-clock microsecond precision on eight package and application reads") reports the same serializer defect, but its eight enumerated causes are CreateApplication, GetApplication, CreatePackage, DescribePackages, GetPackageVersionHistory (x2), ListDomainsForPackage and DissociatePackage. UpdatePackage is not among them and carries no replay key in that issue, which is why this cluster replays unowned and is filed separately.

Traces: es-package-filter-and-commit-message-bounds#task#8 (representative); the same cluster also covers es-update-package-commit-message-length-bound#task#7.

## Evidence
Divergence cluster service=es|UpdatePackage|status=200->200|keys=$.PackageDetails.CreatedAt,$.PackageDetails.LastUpdatedAt (verdict mismatch, affected_count 2, owned_by empty).

Expected (recorded): status 200; $.PackageDetails.CreatedAt and $.PackageDetails.LastUpdatedAt epoch seconds at millisecond granularity (shape-asserted, at most three fractional digits -- the same corpus's published rows read 1745506273.179 / 1753272650.518).
Actual (emulator): status 200; $.PackageDetails.CreatedAt = 1797041831.1423109, $.PackageDetails.LastUpdatedAt = 1797041836.1948333 -- seven fractional digits.

The specific instants above are per-run host-clock values and are not themselves the requirement; the diverging property is the fractional precision.

Fixtures/steps: es-package-filter-and-commit-message-bounds#task#8, es-update-package-commit-message-length-bound#task#7.

## Steps to Reproduce
1. Replay the simparity-wire-aws-v1 corpus against the emulator.
2. Take fixture es-package-filter-and-commit-message-bounds, step task#8 (an UpdatePackage call on a package created earlier in the same fixture); the second example is es-update-package-commit-message-length-bound#task#7.
3. Inspect the 200 response body's $.PackageDetails.CreatedAt and $.PackageDetails.LastUpdatedAt.
4. Each fractional part must have at most three digits (millisecond granularity). The emulator returns seven, e.g. 1797041831.1423109 / 1797041836.1948333.
