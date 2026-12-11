Issue-Source: trace-sweep-divergence
Issue-Trace: acm-acme-list-accounts-max-results-range
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-acme-list-accounts-max-results-range acm-list-acme-endpoints-max-results-range acme-eab-list-max-results-range acme-domain-validation-subdomains-scope-enum
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListAcmeAccounts|4xx->4xx|$.message
Issue-Key: acm|ListAcmeEndpoints|4xx->4xx|$.message
Issue-Key: acm|ListAcmeExternalAccountBindings|4xx->4xx|$.message
Issue-Key: acm|CreateAcmeDomainValidation|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: f7c8da1ab36187b76adaa2fb347f25b092ff62b2

# ACM ACME operations' ValidationException message omits the rejected value AWS echoes

> _Note: this issue was identified against the code base at commit `f7c8da1ab36187b76adaa2fb347f25b092ff62b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAcmeAccounts

## Description
Four net-new wire divergences, all on the SAME shared fault: on the newer ACME-family operations of ACM, the constraint-violation ValidationException body AWS returns ECHOES the rejected value -- "Value '<submitted value>' at '<member path>' failed to satisfy constraint: ..." -- while the emulator renders the classic-ACM, redacted form "Value of the input at '<member path>' failed to satisfy constraint: ...". In every one of the four causes the HTTP status (400) and the error code (ValidationException) are CORRECT and the member path, the violation count and the constraint clause are CORRECT; only the value-echo clause of $.message diverges. Three causes are the integer @range refusal on the shared `maxResults` page-size member of three different list operations, and the fourth is the enum refusal on a deeply nested union/structure member of CreateAcmeDomainValidation -- i.e. one message builder reached from four call sites. All four must be closed.

The general AWS message rule for a constraint violation on an ACME-family ACM operation (not one run's values) is exactly:
  "<N> validation error(s) detected: Value '<submitted value>' at '<member path>' failed to satisfy constraint: <constraint clause>"
with, for multiple violations, the clauses joined by "; ". FIXED TEXT: "validation error detected: " / "validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: ", and the constraint clauses "Member must have value greater than or equal to <min>", "Member must have value less than or equal to <max>" and "Member must satisfy enum value set: [<values>]". VARIABLE PARTS: the violation count N and the member's SUBMITTED value, both taken from the request; the lowerCamel member path (nested members dotted, e.g. 'prevalidationOptions.dnsPrevalidation.domainScope.subdomains'); and the modeled limit or enum value list, taken from the model. The emulator's "of the input" phrasing appears NOWHERE in these bodies.

IMPORTANT, so the fix does not regress the classic operations: the redacted "Value of the input at '<path>'" form IS correct for the classic certificate/tagging operations (that is the subject of the already-open issues 20261211T115629Z-acm-validation-error-messages-diverge-from-aws-s.md and 20261211T084101Z-acm-constraint-violation-validationexception-still-echoes-the-rejected.md, where the emulator wrongly echoes the value). The two families use DIFFERENT envelopes and the emulator currently uses one builder for both: it echoes where AWS redacts (classic ops, those issues) and redacts where AWS echoes (ACME ops, this issue). Neither open issue covers these four causes and neither carries these four fixtures' replay keys; Cause 10 of 20261211T115629Z notes the same split as a hypothesis for CreateAcmeExternalAccountBinding only.

Cause 1 of 4 -- ListAcmeAccounts, maxResults below its modeled @range min.
AWS: Smithy com.amazonaws.acm#ListAcmeAccountsRequest.MaxResults -> Integer, @range min 1 max 100; error ValidationException (client, httpError 400). Recorded message: "1 validation error detected: Value '<submitted maxResults>' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" -- the submitted integer is rendered between "Value '" and "' at 'maxResults'".
Emulator: same status 400 and same code, message "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" -- the value is replaced by the fixed phrase "of the input".
Why: a client or test that matches this operation's refusal envelope byte-for-byte never matches, so an out-of-range page-size refusal is misclassified or surfaces as an unknown error; and a caller that parses the offending value out of the message to report which page size it must correct gets nothing.
Fix: the shared constraint-violation message builder for the ACME-family operations in the ACM service crate's request-validation layer (render the submitted value, not "of the input"), reached from ListAcmeAccounts' maxResults range check.
Traces: acm-acme-list-accounts-max-results-range#task#5 (cluster also covers #task#6).

Cause 2 of 4 -- ListAcmeEndpoints, maxResults below its modeled @range min.
AWS: Smithy ListAcmeEndpointsRequest.MaxResults -> Integer, @range min 1 max 100; ValidationException 400. Recorded message: "1 validation error detected: Value '<submitted maxResults>' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Emulator: 400 ValidationException with "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Why: as Cause 1. This is an independent call site: it is the unauthenticated-listing operation and has no AcmeEndpointArn member, so it must be fixed even if the arn-bearing list operations are.
Fix: same builder, ListAcmeEndpoints' maxResults range check.
Traces: acm-list-acme-endpoints-max-results-range#task#1 (cluster also covers #task#2).

Cause 3 of 4 -- ListAcmeExternalAccountBindings, maxResults below its modeled @range min.
AWS: Smithy ListAcmeExternalAccountBindingsRequest.MaxResults -> Integer, @range min 1 max 100; ValidationException 400. Recorded message: "1 validation error detected: Value '<submitted maxResults>' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Emulator: 400 ValidationException with "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
Why: as Cause 1.
Fix: same builder, ListAcmeExternalAccountBindings' maxResults range check.
Traces: acme-eab-list-max-results-range#task#5 (cluster also covers #task#6).

Cause 4 of 4 -- CreateAcmeDomainValidation, out-of-enum value on a nested union member (enum clause, not a range clause).
AWS: Smithy CreateAcmeDomainValidationRequest.PrevalidationOptions -> PrevalidationOptions (required union) -> DnsPrevalidation -> DnsPrevalidationOptions.DomainScope -> DomainScope.Subdomains -> com.amazonaws.acm#DomainScopeOption, an enum whose value set is [ENABLED, DISABLED]; ValidationException 400. Recorded message: "1 validation error detected: Value '<submitted enum value>' at 'prevalidationOptions.dnsPrevalidation.domainScope.subdomains' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]" -- the submitted token is echoed, the path is the dotted lowerCamel walk through the union and both structures, and the value set is printed in model declaration order.
Emulator: 400 ValidationException, correct dotted member path and correct enum value set, but "1 validation error detected: Value of the input at 'prevalidationOptions.dnsPrevalidation.domainScope.subdomains' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]".
Why: as Cause 1, and it shows the divergence is in the message template rather than in the range check: the same wrong clause appears on the enum constraint and on a deeply nested path, so fixing only the page-size checks leaves this refusal diverging.
Fix: same builder, reached through CreateAcmeDomainValidation's nested-member (union -> structure -> structure) validation walk.
Traces: acme-domain-validation-subdomains-scope-enum#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator booted from this checkout: 96 fixtures, 535 steps, 504 passed, 31 mismatched, score 94.2%, emulator_up true, bootstrap_signal false. All four clusters below are verdict=mismatch with expected_status 400 and actual_status 400, divergence key "service=acm|<Operation>|status=400->400|keys=$.message", stub_path empty and owned_by empty (no open issue carries their replay keys).

1. acm|ListAcmeAccounts -- acm-acme-list-accounts-max-results-range#task#5 (cluster also covers #task#6, affected_count 2): $.message value_mismatch -- expected "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", got "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1". ('0' is the maxResults the step submitted; the fixed text is everything else.)
2. acm|ListAcmeEndpoints -- acm-list-acme-endpoints-max-results-range#task#1 (also #task#2, affected_count 2): expected "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", got "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
3. acm|ListAcmeExternalAccountBindings -- acme-eab-list-max-results-range#task#5 (also #task#6, affected_count 2): expected "1 validation error detected: Value '0' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1", got "1 validation error detected: Value of the input at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1".
4. acm|CreateAcmeDomainValidation -- acme-domain-validation-subdomains-scope-enum#task#3 (affected_count 1): expected "1 validation error detected: Value 'PARTIAL' at 'prevalidationOptions.dnsPrevalidation.domainScope.subdomains' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]", got "1 validation error detected: Value of the input at 'prevalidationOptions.dnsPrevalidation.domainScope.subdomains' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]". ('PARTIAL' is the value the step submitted; the member path and the enum value set are the model's and both already match.)

In all four: status, error code (__type ValidationException), member path, violation count and constraint clause match; the sole difference is "Value '<submitted value>' at" (AWS) vs "Value of the input at" (emulator).

Smithy citations (services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json): ListAcmeAccountsRequest.MaxResults / ListAcmeEndpointsRequest.MaxResults / ListAcmeExternalAccountBindingsRequest.MaxResults -> Integer with @range min 1 max 100; ValidationException bound to all four operations as errorKind client, httpError 400; CreateAcmeDomainValidationRequest.PrevalidationOptions -> union PrevalidationOptions { DnsPrevalidation: DnsPrevalidationOptions }, DnsPrevalidationOptions.DomainScope -> DomainScope, DomainScope.Subdomains -> enum DomainScopeOption.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an acm client at its data listener.
2. acm.list_acme_endpoints(MaxResults=0) -> read Error.Message: it says "Value of the input at 'maxResults'" where AWS says "Value '0' at 'maxResults'". Status 400 / ValidationException are already correct.
3. acm.create_acme_endpoint(...) to mint an endpoint ARN, then acm.list_acme_accounts(AcmeEndpointArn=<arn>, MaxResults=0) and acm.list_acme_external_account_bindings(AcmeEndpointArn=<arn>, MaxResults=0) -> same divergence on 'maxResults'.
4. acm.create_acme_domain_validation(AcmeEndpointArn=<arn>, DomainName='x.example.com', PrevalidationOptions={'DnsPrevalidation': {'DomainScope': {'Subdomains': 'PARTIAL'}}}) -> Error.Message says "Value of the input at 'prevalidationOptions.dnsPrevalidation.domainScope.subdomains'" where AWS echoes the submitted token: "Value 'PARTIAL' at '...subdomains'".
5. Confirm the classic operations still REDACT after the fix (e.g. acm.describe_certificate(CertificateArn='not-an-acm-arn-0123456789') must say "Value of the input at 'certificateArn'"), so the two envelopes stay distinct.
6. Re-replay acm-acme-list-accounts-max-results-range#task#5 plus every fixture#step in trace_ids.
