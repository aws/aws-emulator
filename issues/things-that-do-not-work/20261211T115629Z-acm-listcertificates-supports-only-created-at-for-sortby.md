Issue-Source: trace-sweep-divergence
Issue-Trace: acm-list-certificates-sort-by-enum
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-list-certificates-sort-by-enum
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|ListCertificates|2xx->4xx|$.CertificateSummaryList
Issue-Key: acm|ListCertificates|2xx->4xx|status
Issue-Key: acm|ListCertificates|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 86148f76a627b524b4cdab1bd0d3ee4a9c507ff4

# ACM ListCertificates supports only CREATED_AT for sortBy, rejecting the sort keys AWS accepts

> _Note: this issue was identified against the code base at commit `86148f76a627b524b4cdab1bd0d3ee4a9c507ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCertificates

## Description
Two net-new wire divergences sharing one fault: the emulator's ListCertificates recognises exactly ONE sortBy value (CREATED_AT) where live ACM accepts sixteen, so a valid sort key is refused with HTTP 400, and the refusal it emits for a genuinely invalid key advertises the wrong value set.

Cause 1 of 2 -- a sortBy value AWS accepts is rejected with HTTP 400.
AWS: Smithy ListCertificatesRequest.SortBy -> com.amazonaws.acm#SortBy (enum) and SortOrder -> SortOrder; the operation is @paginated (inputToken NextToken, items CertificateSummaryList, pageSize MaxItems) with errors InvalidArgsException and ValidationException. The ON-DISK model's SortBy enum lists only ["CREATED_AT"], but the recorded AWS behavior contradicts it: the recorded refusal for an invalid key enumerates the accepted set as [EXPORT_OPTION, CERTIFICATE_TYPE, RENEWAL_ELIGIBILITY, DOMAIN_NAME, ISSUED_AT, CREATED_AT, NOT_BEFORE, IN_USE, IMPORTED_AT, NOT_AFTER, STATUS, EXPORTED, REVOKED_AT, CERTIFICATE_ARN, MANAGED_BY, KEY_TYPE], and the fixture's earlier step sorts by one of those non-CREATED_AT keys and gets HTTP 200 with CertificateSummaryList: [] (an empty account, nothing to sort). So the model here is behind the service; recorded behavior is the requirement.
Emulator: that same request answers HTTP 400 and no CertificateSummaryList at all ($.CertificateSummaryList expected [], got absent) -- it validates sortBy against the one-value model enum and refuses.
Why: every client that lists certificates ordered by DomainName, Status, NotAfter, CertificateArn etc. -- including console-style and expiry-report flows -- fails outright against the emulator on a request AWS serves, and the failure is a 400 that looks like the caller's fault.
Fix: ListCertificates' input validation and listing/sort implementation -- accept all sixteen sort keys and sort the summary projection by the requested key (honouring SortOrder) rather than gating on the stale enum.
Traces: acm-list-certificates-sort-by-enum#task#2.

Cause 2 of 2 -- the invalid-sortBy refusal advertises the wrong enum value set (and echoes the value).
AWS: for a sortBy value outside the accepted set the recorded response is HTTP 400 ValidationException with message "1 validation error detected: Value of the input at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [EXPORT_OPTION, CERTIFICATE_TYPE, RENEWAL_ELIGIBILITY, DOMAIN_NAME, ISSUED_AT, CREATED_AT, NOT_BEFORE, IN_USE, IMPORTED_AT, NOT_AFTER, STATUS, EXPORTED, REVOKED_AT, CERTIFICATE_ARN, MANAGED_BY, KEY_TYPE]". Fixed text: "1 validation error detected: Value of the input at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: "; variable part: the service's accepted value list, in that order. The submitted value does not appear.
Emulator: HTTP 400 ValidationException with "1 validation error detected: Value 'COMMON_NAME' at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_AT]" -- it echoes the rejected value (the shared-builder fault separately filed in the "ACM validation-error messages diverge from AWS's ValidationException envelope across ten operations" bundle) AND, uniquely here, publishes a one-element value set, telling the caller that fifteen keys AWS supports do not exist.
Why: the advertised set is how a client discovers the legal sort keys; a caller (or a generated test) that reads it concludes ACM can only sort by CREATED_AT. Fixing the message builder alone leaves this cause open -- the value list itself is wrong.
Fix: the ListCertificates sortBy enum used by its validation and by the refusal message (the value set must be the sixteen recorded keys, in the recorded order), in the ACM service crate's ListCertificates validation.
Traces: acm-list-certificates-sort-by-enum#task#3 (cluster also covers #task#4).

## Evidence
Replay of simparity-wire-aws-v1, service acm, operation ListCertificates, fixture acm-list-certificates-sort-by-enum.

1. #task#2, divergence key "service=acm|ListCertificates|status=200->400|keys=$.CertificateSummaryList,status": status expected 200, got 400; $.CertificateSummaryList expected [], got None (no body member). A sortBy value from AWS's accepted set is refused.
2. #task#3 (+#task#4), key "service=acm|ListCertificates|status=400->400|keys=$.message": expected $.message "1 validation error detected: Value of the input at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [EXPORT_OPTION, CERTIFICATE_TYPE, RENEWAL_ELIGIBILITY, DOMAIN_NAME, ISSUED_AT, CREATED_AT, NOT_BEFORE, IN_USE, IMPORTED_AT, NOT_AFTER, STATUS, EXPORTED, REVOKED_AT, CERTIFICATE_ARN, MANAGED_BY, KEY_TYPE]"; got "1 validation error detected: Value 'COMMON_NAME' at 'sortBy' failed to satisfy constraint: Member must satisfy enum value set: [CREATED_AT]". Status 400 and code ValidationException are correct.

Smithy citations (com-amazonaws-acm-certificatemanager): com.amazonaws.acm#SortBy is an enum whose on-disk values are ["CREATED_AT"] only -- the model is behind the recorded service, which enumerates sixteen keys; ListCertificatesRequest members CertificateStatuses, CertificateKeyPairOrigins (@length 1..3), RootHierarchyTypes (@length 1..5), Includes:Filters, NextToken (@length 1..10000), MaxItems (@range 1..1000), SortBy (enum), SortOrder (enum); output CertificateSummaryList; errors InvalidArgsException (400) and ValidationException (400); @paginated items=CertificateSummaryList.

## Steps to Reproduce
1. Boot the emulator and point an acm client at it.
2. acm.list_certificates(SortBy='DOMAIN_NAME', SortOrder='ASCENDING') on an account with no certificates -> the emulator answers HTTP 400 instead of AWS's HTTP 200 with CertificateSummaryList: []. Repeat for STATUS, NOT_AFTER, CERTIFICATE_ARN: all refused.
3. acm.list_certificates(SortBy='COMMON_NAME') -> Error.Message advertises "enum value set: [CREATED_AT]" where AWS advertises all sixteen keys (and AWS does not echo 'COMMON_NAME').
4. Re-replay acm-list-certificates-sort-by-enum#task#2 and acm-list-certificates-sort-by-enum#task#3.
