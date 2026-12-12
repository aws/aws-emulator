Issue-Source: trace-sweep-divergence
Issue-Trace: es-package-version-history-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-package-version-history-lifecycle opensearch-dictionary-package-revisions opensearch-domain-dictionary-associations
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|UpdatePackage|2xx->2xx|$.PackageDetails.AvailablePackageVersion
Issue-Key: es|UpdatePackage|2xx->2xx|$.PackageDetails.CreatedAt
Issue-Key: es|UpdatePackage|2xx->2xx|$.PackageDetails.LastUpdatedAt
Issue-Key: es|DeletePackage|2xx->2xx|$.PackageDetails.AvailablePackageVersion
Issue-Key: es|DeletePackage|2xx->2xx|$.PackageDetails.CreatedAt
Issue-Key: es|DeletePackage|2xx->2xx|$.PackageDetails.LastUpdatedAt
Issue-Key: es|DeletePackage|2xx->2xx|$.PackageDetails.PackageStatus
Issue-Key: es|CreatePackage|2xx->2xx|$.PackageDetails.PackageID
Issue-Related: 20261209T121148Z-es-epoch-second-timestamps-carry-host-clock-microsecond.md
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: package version metadata omits AvailablePackageVersion, reports DELETING for a deleted package and mints a short PackageID

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdatePackage

## Description
Three defects in the es crate's package record: the current version is never reported, the terminal delete status is wrong, and the minted package id has the wrong shape. 3 causes.

Cause 1 of 3 — UpdatePackage omits PackageDetails.AvailablePackageVersion.
AWS: Smithy: PackageDetails.AvailablePackageVersion ("The package version") targets PackageVersion. AWS populates it on the UpdatePackage response — after the first revision of a package it reports the version that is currently available (the recorded response reports the pre-update version, 'v1', because the new revision is still being validated).
Emulator: omits the member entirely (null).
Why: AvailablePackageVersion is how a client learns which revision a domain association would pick up. With it absent the client cannot tell whether its update has become available and cannot pin an association to a version.
Fix: the UpdatePackage response projection in the package state/serializer — carry the available version alongside the pending one.
Traces: es-package-version-history-lifecycle#task#7 (cluster also covers opensearch-dictionary-package-revisions#task#8).

Cause 2 of 3 — DeletePackage reports PackageStatus DELETING where AWS reports DELETED.
AWS: Smithy: PackageStatus is an enum with values [COPYING, COPY_FAILED, VALIDATING, VALIDATION_FAILED, AVAILABLE, DELETING, DELETED, DELETE_FAILED]. The recorded DeletePackage response reports the terminal value DELETED (and likewise omits no AvailablePackageVersion — see cause 1, which this response also exhibits).
Emulator: reports DELETING and never advances to DELETED.
Why: a client that waits for DELETED before releasing the package name or re-creating it waits on a status the emulator never publishes, so cleanup-then-recreate workflows stall.
Fix: the DeletePackage handler's state transition and the status it serializes.
Traces: es-package-version-history-lifecycle#task#11 (cluster also covers opensearch-dictionary-package-revisions#task#11).

Cause 3 of 3 — CreatePackage mints a PackageID of the wrong shape.
AWS: Smithy: PackageID carries @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$. AWS mints "pkg-" followed by a 40-character lowercase hex digest — the published rows replayed in this same corpus look like pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673 (recorded behavior for the digest width; the pattern itself does not bound it).
Emulator: mints "pkg-" followed by a 32-character hex string (a dash-stripped UUID), e.g. pkg-486363ee32e64e739d3cd2facee56ef0 / pkg-aa08d78870cc4ddc952d9d0f8726137d. The timestamps on this same response also show the microsecond-precision defect filed separately.
Why: a client or fixture that validates the id width (or stores it in a fixed-width column) rejects the emulator's id, and an id minted here is not interchangeable with the published catalog ids the same API returns.
Fix: the package-id minting in the CreatePackage handler/state — emit a 40-hex-character digest after the pkg- prefix.
Traces: opensearch-dictionary-package-revisions#task#4 (cluster also covers opensearch-domain-dictionary-associations#setup#4, #setup#5).

## Evidence
Cause 1: $.PackageDetails.AvailablePackageVersion: missing (expected 'v1', got None) on the UpdatePackage response.
Cause 2: $.PackageDetails.PackageStatus: value_mismatch (expected 'DELETED', got 'DELETING'); the same response also omits AvailablePackageVersion (expected 'v1', got None).
Cause 3: $.PackageDetails.PackageID: expected an id of the published shape (pkg- + 40 lowercase hex, as in pkg-10b3c5c4ab016794431c100a4963d8d1e07e3673), got 'pkg-486363ee32e64e739d3cd2facee56ef0' (pkg- + 32 hex).

## Steps to Reproduce
1. CreatePackage for a TXT-DICTIONARY package and inspect PackageDetails.PackageID's hex width (opensearch-dictionary-package-revisions#task#4).
2. UpdatePackage on that package and inspect PackageDetails.AvailablePackageVersion (es-package-version-history-lifecycle#task#7).
3. DeletePackage and inspect PackageDetails.PackageStatus (es-package-version-history-lifecycle#task#11).
