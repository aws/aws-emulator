Issue-Source: trace-sweep-divergence
Issue-Trace: esdef-create-domain-gp3-server-defaults
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: esdef-create-domain-gp3-server-defaults es-package-version-history-lifecycle opensearch-dictionary-package-revisions opensearch-domain-dictionary-associations
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|CreateDomain|2xx->2xx|$.DomainStatus.Endpoint
Issue-Key: es|DeletePackage|2xx->2xx|$.PackageDetails.AvailablePackageVersion
Issue-Key: es|CreatePackage|2xx->2xx|$.PackageDetails.PackageID
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: b8e71fccaa30412f6c77c02ad9774573a9a732d4

# es domain and package write responses report values AWS does not serve (3 causes)

> _Note: this issue was identified against the code base at commit `b8e71fccaa30412f6c77c02ad9774573a9a732d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
Three net-new causes on the es surface, clustered into one issue because they share one fault: the values these write paths publish back to the caller (a domain's endpoint, a package's id, a package's available version) are minted by the emulator in a form or at a point AWS does not, so a client cannot use the value it is handed. 3 causes.

Cause 1 of 3: CreateDomain publishes DomainStatus.Endpoint as a host:port authority with a path prefix instead of a domain-endpoint hostname.
AWS: Smithy: CreateDomain returns DomainStatus, whose Endpoint member is the domain's search endpoint (a DNS host name, no scheme, no port, no path). The recording shows AWS publishing it as 'search-<domain-name>-<domain-id-suffix>.<region>.es.amazonaws.com' - the fixed structure is the 'search-' prefix, the domain name, a per-domain suffix label, the region label and the service's DNS suffix; the suffix label itself is a per-environment value and not a requirement.
Emulator: publishes Endpoint as '127.0.0.1:<port>/_aws/es/<domain-name>' - a bare loopback IP with a port and an HTTP path segment, which is not a host name at all.
Why: Endpoint is the address a client builds every data-plane URL from ('https://' + Endpoint + '/<index>/_search') and the host it signs SigV4 with. A value carrying a port and a path makes that URL malformed, breaks host-based signing, and cannot be put into a DNS-based client configuration - so the whole domain data plane is unreachable from the value the control plane just handed back.
Fix: the CreateDomain handler's DomainStatus projection (and the shared domain-endpoint construction in the es service crate's state) - publish a host name for the domain and serve the data plane at it, rather than echoing the emulator's listen address and a path prefix.
Traces: esdef-create-domain-gp3-server-defaults#task#3 (also task#4 in the same cluster).
Related, NOT a duplicate: open issue 20261211T174125Z-opensearch-route53-domainstatus-endpoint-is-published-as-a.md reports the same shape of value on the opensearch surface, and the es DescribeDomain read is owned by 20261211T033115Z-es-domain-reads-omit-domainstatus-catalogoptions-and-default.md; neither owns this CreateDomain cluster's replay key.

Cause 2 of 3: CreatePackage mints a PackageID in a form the recording does not accept for an account-created package.
AWS: Smithy (es): CreatePackage POST /2015-01-01/packages -> PackageDetails.PackageID, documented only as 'Internal ID of the package' and modeled as an unconstrained string, so the id's form is recorded behavior only; the sibling opensearch model constrains the same member with @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$, i.e. two populations. The recording's shape assertion for this step rejects the value the emulator returns: a package the ACCOUNT creates gets the 'F' form - the letter F followed by decimal digits - while the 'pkg-<hex>' form is what the vended/published catalog rows carry. The requirement is the form, never one run's digits.
Emulator: returns PackageDetails.PackageID 'pkg-<40 hex digits>' (e.g. 'pkg-f4dc69d4ea9bc6e7bbda38f048f4de7e4744806b') for a package created through CreatePackage.
Why: a client that validates the id, stores it at a fixed width, or routes on its form (the F form is what the console, CLI examples and the association APIs show for an account-owned package) rejects or mangles the id this emulator mints, and the ids it mints are not interchangeable with the ids the rest of the package API reports.
Fix: the id minting in the CreatePackage handler / package state of the es service crate - mint the account-created-package form and keep the pkg-<hex> form for vended catalog rows.
Traces: opensearch-dictionary-package-revisions#task#4 (cluster also covers opensearch-domain-dictionary-associations#setup#4 and #setup#5).
Related, NOT a duplicate: open issue 20261209T142226Z-opensearch-3-net-new-causes-createpackage-accepts-packageencryptionoptions.md (its cause 2) documents the same minting rule from a behavioral recording on the opensearch surface; this is the es surface's CreatePackage and this wire cluster is unowned. A fixer should reconcile both in the same place.

Cause 3 of 3: DeletePackage reports an AvailablePackageVersion one step ahead of AWS's.
AWS: Smithy (es): DeletePackage DELETE /2015-01-01/packages/{PackageID} -> PackageDetails, whose AvailablePackageVersion member carries no documentation, so this is recorded behavior only. In the recorded package-version-history lifecycle - create the package, then update it, then delete it - AWS's DeletePackage response reports AvailablePackageVersion 'v1'; the available version AWS reports is the version that was available to associate at that point, not the newest version the write sequence had minted.
Emulator: the same step answers 200 with AvailablePackageVersion 'v2'.
Why: AvailablePackageVersion is what a client pins when it associates a package with a domain. Reporting a version that AWS does not consider available makes a client pin a version that does not exist on AWS, so an association or a rollback built on the value it read back fails; and because the same step diverges in both package fixtures, any client reading the delete response's version bookkeeping is affected, not one sequence.
Hypothesis: the emulator's package version counter advances once more than AWS's over this create+update sequence, and the delete response projects that over-advanced counter.
Fix: the package version bookkeeping in the es service crate's package state, and the DeletePackage handler's PackageDetails projection that reads it.
Traces: es-package-version-history-lifecycle#task#11 (cluster also covers opensearch-dictionary-package-revisions#task#11).

## Evidence
Cause 1 (esdef-create-domain-gp3-server-defaults#task#3, CreateDomain, 200 vs 200): $.DomainStatus.Endpoint: value_mismatch - expected 'search-<domain>-<suffix>.us-west-2.es.amazonaws.com', got '127.0.0.1:<port>/_aws/es/<domain>'. Same divergence at task#4 of the same fixture.
Cause 2 (opensearch-dictionary-package-revisions#task#4, CreatePackage, 200 vs 200): $.PackageDetails.PackageID: value_mismatch - expected '<shaped-not-asserted>' (the recorded id's shape for an account-created package), got 'pkg-f4dc69d4ea9bc6e7bbda38f048f4de7e4744806b'. Same divergence at opensearch-domain-dictionary-associations#setup#4 and #setup#5.
Cause 3 (es-package-version-history-lifecycle#task#11, DeletePackage, 200 vs 200): $.PackageDetails.AvailablePackageVersion: value_mismatch - expected 'v1', got 'v2'. Same divergence at opensearch-dictionary-package-revisions#task#11.

## Steps to Reproduce
Replay the wire corpus (replay_wire_corpus) and inspect these fixtures/steps.
Cause 1: create a gp3 domain with server defaults (fixture esdef-create-domain-gp3-server-defaults, task#3) and read DomainStatus.Endpoint from the CreateDomain response - it must be a host name of the form search-<domain>-<suffix>.<region>.<service dns suffix>, with no port and no path, and the domain's data plane must answer at it.
Cause 2: CreatePackage a TXT-DICTIONARY package from an S3 object (fixture opensearch-dictionary-package-revisions, task#4) and check PackageDetails.PackageID's form against the account-created-package form (F followed by decimal digits), not pkg-<hex>.
Cause 3: run the package version lifecycle - CreatePackage, UpdatePackage, then DeletePackage (fixture es-package-version-history-lifecycle, task#11) - and compare PackageDetails.AvailablePackageVersion in the DeletePackage response with AWS's 'v1'.
