Issue-Source: trace-sweep-divergence
Issue-Trace: acm-pca-describe-audit-report-id-length-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-pca-describe-audit-report-id-length-bounds
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|DescribeCertificateAuthorityAuditReport|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: ff5fc99746af85804b15e0d872d86fc5113eb2b1

# DescribeCertificateAuthorityAuditReport emits AuditReportId constraint violations in the wrong order

> _Note: this issue was identified against the code base at commit `ff5fc99746af85804b15e0d872d86fc5113eb2b1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCertificateAuthorityAuditReport

## Description
Cause 1 of 1: when a single input member violates BOTH its @length and its @pattern constraint, the emulator lists the violations in the opposite order from AWS inside the aggregated `ValidationException`-style 400 message.

AWS: Smithy (services/service-com-amazonaws-acmpca-acmprivateca) models DescribeCertificateAuthorityAuditReportRequest.AuditReportId as required, @length(min:36, max:36) and @pattern(^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$). The AWS framework pre-validator collects every constraint failure across the request into ONE 400 response whose message is the fixed prefix "<N> validation errors detected: " followed by the per-failure clauses joined with "; ". Each clause has the fixed form "Value at '<memberName>' failed to satisfy constraint: " plus the constraint-specific sentence — "Member must have length less than or equal to <max>" (or "greater than or equal to <min>") for a @length failure and "Member must satisfy regular expression pattern: <pattern>" for a @pattern failure. The recorded AWS response for an over-long, non-conforming AuditReportId emits the LENGTH clause first and the PATTERN clause second for that member; the member name, the limit and the pattern text are the variable parts, taken from the request and the model, and the clause ordering (length before pattern, per member) is part of the fixed form. The status (400) and error code already match; only the clause ordering diverges.

Emulator: for the same request the emulator returns 400 with the same error code and the same two clauses, but ordered pattern-first: "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}; Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36", where AWS returns "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}". The divergence is confined to $.message.

Why: the aggregated validation message is a documented, stable requirement, and clients, SDK test suites and log-scrapers that assert on it (exact-match assertions, golden-file comparisons, or parsers that read the first clause as the primary reason) see the wrong leading reason — an input rejected for being too long is reported first as a pattern violation. Any consumer that keys remediation off the first clause mis-reports which constraint the caller must correct.

Fix: the operation's input validation — specifically the order in which the shared constraint pre-validator appends per-member violations to the aggregated message. Length (and range) violations must be appended before pattern violations for the same member, before the clauses are joined and the "<N> validation errors detected: " prefix is applied. This is validator-wide behavior, not specific to this operation's handler or serializer.

Traces: acm-pca-describe-audit-report-id-length-bounds#task#3 and acm-pca-describe-audit-report-id-length-bounds#task#4 (2 steps, one cluster) are examples of the defect. The one open acm-pca issue (20261221T094756Z-acm-acm-pca-the-ca-audit-report-row, about requestedByServicePrincipal in audit-report rows) does not cover this.

## Evidence
Replay cluster divergence_key=service=acm-pca|DescribeCertificateAuthorityAuditReport|status=400->400|keys=$.message; verdict=mismatch; expected_status=400, actual_status=400; affected_count=2.

Expected $.message (AWS, recorded): "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36; Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}"

Actual $.message (emulator): "2 validation errors detected: Value at 'auditReportId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}; Value at 'auditReportId' failed to satisfy constraint: Member must have length less than or equal to 36"

Fixed text vs variable parts: fixed — "<N> validation errors detected: ", "Value at '<member>' failed to satisfy constraint: ", "Member must have length less than or equal to <max>", "Member must satisfy regular expression pattern: <pattern>", the "; " join, and the length-before-pattern ordering. Variable — the member name (auditReportId, from the request), the limit 36 and the pattern string (both from the Smithy model's @length/@pattern on AuditReportId), and N (the count of collected violations).

Model citation: smithy_query operation=DescribeCertificateAuthorityAuditReport on services/service-com-amazonaws-acmpca-acmprivateca/smithy-model/com-amazonaws-acmpca-acmprivateca.json — AuditReportId: required, length {min:36,max:36}, pattern ^[a-z0-9]{8}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{12}$.

## Steps to Reproduce
1. Clone the repo and boot the emulator from this checkout.
2. Replay fixture acm-pca-describe-audit-report-id-length-bounds, step task#3 (step task#4 exercises the same cause).
3. The step calls acm-pca DescribeCertificateAuthorityAuditReport with a valid CertificateAuthorityArn and an AuditReportId that both exceeds the 36-character @length maximum and fails the @pattern.
4. Observe the 400 response body: the emulator's $.message lists the regular-expression clause before the length clause, while the recorded AWS response lists the length clause first. Status and error code match; only the clause ordering in $.message differs.
