Issue-Source: trace-sweep-divergence
Issue-Trace: acm-certificate-domain-validations-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-certificate-domain-validations-lifecycle acm-certificate-request-and-domain-validations acm-request-dns-certificate-lifecycle acm-request-certificate-domain-validation-options-count acm-requested-certificate-pending-validation-created-at-epoch-seconds acm-search-certificates-sort-by-enum
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListCertificateDomainValidations|2xx->2xx|$.DomainValidationSummaryList[*]
Issue-Key: acm|DescribeCertificate|2xx->2xx|$.Certificate.DomainValidationOptions[*].ValidationDomain
Issue-Key: acm|ListCertificates|2xx->2xx|$.CertificateSummaryList[*]
Issue-Key: acm|SearchCertificates|2xx->2xx|$.Results[*].X509Attributes.ExtendedKeyUsages
Issue-Key: acm|SearchCertificates|2xx->2xx|$.Results[*].X509Attributes.KeyUsages
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 86148f76a627b524b4cdab1bd0d3ee4a9c507ff4

# ACM certificate and domain-validation projections misreport four modeled response fields

> _Note: this issue was identified against the code base at commit `86148f76a627b524b4cdab1bd0d3ee4a9c507ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCertificateDomainValidations

## Description
Four net-new wire divergences sharing one fault class: the emulator's certificate projections (the structures it serialises into ListCertificateDomainValidations, DescribeCertificate, ListCertificates and SearchCertificates responses) populate modeled members with values AWS does not return, and omit modeled list members AWS always returns. Every one of these steps answers HTTP 200 -- the divergence is purely in the response body, so clients break while parsing a success.

Cause 1 of 4 -- ListCertificateDomainValidations publishes a ResourceRecord inside the REQUESTED DNS validation challenge, which AWS leaves empty.
AWS: Smithy DomainValidationSummary { DomainName (required), ActiveValidationConfiguration, RequestedValidationConfiguration } -> ValidationConfiguration { ValidationMethod, ValidationStatus, ValidationChallenge }, and DnsValidationChallenge { ResourceRecord } (doc: "Contains the CNAME record that you must add to your DNS configuration..."). Recorded behavior for a freshly requested DNS-validated certificate: the summary is { DomainName: <fqdn>, RequestedValidationConfiguration: { ValidationMethod: 'DNS', ValidationStatus: 'PENDING_VALIDATION', ValidationChallenge: { DnsValidationChallenge: {} } } } -- the DnsValidationChallenge member is present but EMPTY; ACM does not repeat the CNAME here (it is served by DescribeCertificate's DomainValidationOptions[].ResourceRecord).
Emulator: the same element carries ValidationChallenge.DnsValidationChallenge.ResourceRecord = { Name: '_<hex>.<fqdn>.', Type: 'CNAME', Value: '_<hex>.<hex>.acm-validations.aws.' }.
Why: a client that treats a non-empty DnsValidationChallenge in the REQUESTED configuration as "a validation-method migration is pending and needs this new record published" acts on a record AWS never offered there, and code that diffs the two configurations sees a spurious change.
Fix: the DomainValidationSummary projection for ListCertificateDomainValidations in the ACM crate -- emit the DnsValidationChallenge member without ResourceRecord for the requested configuration.
Traces: acm-certificate-domain-validations-lifecycle#task#2 (cluster also covers acm-certificate-request-and-domain-validations#task#2 and acm-request-dns-certificate-lifecycle#task#2). Related, NOT the same cause: open issue 20261208T000000Z-acm-the-dns-validation-cname-target-names-no-host-this.md owns the CNAME target's VALUE on DescribeCertificate; this cause is about the member being emitted at all here.

Cause 2 of 4 -- DescribeCertificate's DomainValidationOptions[].ValidationDomain echoes the full requested FQDN instead of the validation domain.
AWS: Smithy DomainValidation.ValidationDomain -> DomainNameString (@length 1..253, @pattern ^(\*\.)?(((?!-)[A-Za-z0-9-]{0,62}[A-Za-z0-9])\.)+((?!-)[A-Za-z0-9-]{1,62}[A-Za-z0-9])$), doc: "The domain name that ACM used to send domain validation emails." Recorded behavior: for a certificate requested on a subdomain, ValidationDomain is the registrable parent domain of the requested name, not the name itself (for a request on '<label>.example.com' it is 'example.com'), while DomainName keeps the full FQDN.
Emulator: ValidationDomain is set to the requested FQDN, i.e. it duplicates DomainName.
Why: the validation domain is the apex a caller must control to receive validation mail / to recognise which zone the validation hangs off; reporting the leaf makes subdomain requests look as though ACM validated against the subdomain, and any client comparing ValidationDomain to a configured apex mismatches.
Fix: the DomainValidation projection in DescribeCertificate (and anywhere the same per-domain validation record is built) -- derive ValidationDomain from the requested name's registrable parent instead of copying DomainName.
Traces: acm-request-certificate-domain-validation-options-count#task#5 (cluster also covers #task#6).

Cause 3 of 4 -- ListCertificates' CertificateSummary omits the empty KeyUsages and ExtendedKeyUsages lists.
AWS: Smithy CertificateSummary members include KeyUsages -> KeyUsageNames (list) and ExtendedKeyUsages -> ExtendedKeyUsageNames (list). Recorded behavior for a PENDING_VALIDATION AMAZON_ISSUED certificate: both members are PRESENT as empty lists ([]), alongside the other summary members the emulator does emit (CertificateArn, DomainName, SubjectAlternativeNameSummaries, HasAdditionalSubjectAlternativeNames, Status, Type, KeyAlgorithm, ExportOption, InUse, Exported, RenewalEligibility, CreatedAt, CertificateKeyPairOrigin).
Emulator: the summary omits KeyUsages and ExtendedKeyUsages entirely.
Why: a client that reads summary['KeyUsages'] (or iterates it without a default) raises KeyError/NPE on a successful list call -- an absent member and an empty list are not the same wire contract, and strict/typed SDK consumers treat the absence as "unknown" rather than "none".
Fix: the CertificateSummary serializer used by ListCertificates -- always emit KeyUsages and ExtendedKeyUsages, empty when the certificate has no usages.
Traces: acm-requested-certificate-pending-validation-created-at-epoch-seconds#task#3.

Cause 4 of 4 -- SearchCertificates' X509Attributes omits the same two empty lists.
AWS: Smithy X509Attributes members include KeyUsages -> KeyUsageNames (list) and ExtendedKeyUsages -> ExtendedKeyUsageNames (list); SearchCertificates returns Results -> CertificateSearchResultList. Recorded behavior: Results[].X509Attributes carries both members as empty lists ([]) for a certificate with no key-usage extensions.
Emulator: both members are absent from X509Attributes on an HTTP 200 search result.
Why: as Cause 3, on the search projection -- and it is a separate projection from CertificateSummary, so fixing one does not fix the other.
Fix: the X509Attributes serializer used by SearchCertificates' result projection -- always emit KeyUsages and ExtendedKeyUsages.
Traces: acm-search-certificates-sort-by-enum#task#2.

## Evidence
Replay of simparity-wire-aws-v1. All four clusters: expected_status 200, actual_status 200, verdict mismatch -- successful responses with diverging bodies.

1. acm|ListCertificateDomainValidations acm-certificate-domain-validations-lifecycle#task#2 (+acm-certificate-request-and-domain-validations#task#2, acm-request-dns-certificate-lifecycle#task#2), key "...|status=200->200|keys=$.DomainValidationSummaryList[0]": expected {'DomainName': '<fqdn>', 'RequestedValidationConfiguration': {'ValidationChallenge': {'DnsValidationChallenge': {}}, 'ValidationMethod': 'DNS', 'ValidationStatus': 'PENDING_VALIDATION'}}; got the same element with 'DnsValidationChallenge': {'ResourceRecord': {'Name': '_<hex>.<fqdn>.', 'Type': 'CNAME', 'Value': '_<hex>.<hex>.acm-validations.aws.'}}.
2. acm|DescribeCertificate acm-request-certificate-domain-validation-options-count#task#5 (+#task#6), key "...|keys=$.Certificate.DomainValidationOptions[0].ValidationDomain": expected 'example.com' for a certificate requested on 'sim2real-probe-acm-e4431b74.example.com'; got 'sim2real-probe-acm-e4431b74.example.com' (the FQDN echoed).
3. acm|ListCertificates acm-requested-certificate-pending-validation-created-at-epoch-seconds#task#3, key "...|keys=$.CertificateSummaryList[0]": expected element contains 'ExtendedKeyUsages': [] and 'KeyUsages': []; the emulator's element contains neither (all other members match; CreatedAt is recorded as <shaped-not-asserted>).
4. acm|SearchCertificates acm-search-certificates-sort-by-enum#task#2, key "...|keys=$.Results[0].X509Attributes.ExtendedKeyUsages,$.Results[0].X509Attributes.KeyUsages": $.Results[0].X509Attributes.ExtendedKeyUsages expected [], got None (missing); $.Results[0].X509Attributes.KeyUsages expected [], got None (missing).

Smithy citations (com-amazonaws-acm-certificatemanager): DomainValidationSummary{DomainName required, ActiveValidationConfiguration, RequestedValidationConfiguration}; DnsValidationChallenge{ResourceRecord}; DomainValidation.ValidationDomain -> DomainNameString, doc "The domain name that ACM used to send domain validation emails."; CertificateSummary.KeyUsages -> KeyUsageNames (list), .ExtendedKeyUsages -> ExtendedKeyUsageNames (list); X509Attributes.KeyUsages/.ExtendedKeyUsages same list targets; SearchCertificates output Results -> CertificateSearchResultList.

## Steps to Reproduce
1. Boot the emulator and point an acm client at it.
2. acm.request_certificate(DomainName='<label>.example.com', ValidationMethod='DNS'); note the ARN.
3. acm.list_certificate_domain_validations(CertificateArn=<arn>) -> DomainValidationSummaryList[0].RequestedValidationConfiguration.ValidationChallenge.DnsValidationChallenge contains a ResourceRecord; AWS returns it as {}.
4. acm.describe_certificate(CertificateArn=<arn>) -> Certificate.DomainValidationOptions[0].ValidationDomain equals the full requested FQDN; AWS returns its registrable parent ('example.com').
5. acm.list_certificates() -> CertificateSummaryList[0] has no 'KeyUsages'/'ExtendedKeyUsages' keys; AWS returns both as [].
6. acm.search_certificates(FilterStatement=...) -> Results[0].X509Attributes has no 'KeyUsages'/'ExtendedKeyUsages' keys; AWS returns both as [].
7. Re-replay acm-certificate-domain-validations-lifecycle#task#2 and every fixture#step in trace_ids.
