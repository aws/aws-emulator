Issue-Source: trace-sweep-divergence
Issue-Trace: acm-add-tags-certificate-arn-length-bounds
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-add-tags-certificate-arn-length-bounds certificate-tag-value-character-set acm-acme-external-account-binding-role-arn-length acm-certificate-domain-validations-arn-length-bounds acm-certificate-list-and-search-error-paths acm-multi-certificate-listing-and-search acm-search-certificates-sort-by-enum acm-generic-tag-operations-malformed-arn-errors acm-remove-tags-from-certificate-constraint-violations acm-request-certificate-with-malformed-ca-arn acm-request-public-certificate-dns-validation-lifecycle acm-tagging-and-validation-errors
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|AddTagsToCertificate|4xx->4xx|$.message
Issue-Key: acm|CreateAcmeExternalAccountBinding|4xx->4xx|$.message
Issue-Key: acm|ListCertificateDomainValidations|4xx->4xx|$.message
Issue-Key: acm|SearchCertificates|4xx->4xx|$.message
Issue-Key: acm|ListTagsForResource|4xx->4xx|$.message
Issue-Key: acm|UntagResource|4xx->4xx|$.message
Issue-Key: acm|RemoveTagsFromCertificate|4xx->4xx|$.message
Issue-Key: acm|RequestCertificate|4xx->4xx|$.message
Issue-Key: acm|DescribeCertificate|4xx->4xx|$.message
Issue-Key: acm|PutAccountConfiguration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 86148f76a627b524b4cdab1bd0d3ee4a9c507ff4

# ACM validation-error messages diverge from AWS's ValidationException envelope across ten operations

> _Note: this issue was identified against the code base at commit `86148f76a627b524b4cdab1bd0d3ee4a9c507ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTagsToCertificate

## Description
Ten net-new wire divergences, all on the SAME shared fault: ACM's constraint-violation ValidationException body is built by one message builder in the ACM crate, and that builder renders text real ACM does not produce. In every cause the HTTP status (400) and the error code (ValidationException) are CORRECT; only $.message diverges. Nine of the ten diverge the same way -- the builder splices the submitted value into the message and drops AWS's "of the input" clause -- and the tenth (Cause 10) diverges on the same member-path message for a newer ACME operation. Each cause below names its own operation, member and fixture step; all ten must be closed.

The general AWS message rule (not one run's values) for a constraint violation on this service is exactly:
  "<N> validation error(s) detected: Value of the input at '<member path>' failed to satisfy constraint: <constraint clause>"
with, for multiple violations, the clauses joined by "; ". FIXED TEXT: "validation error detected: " / "validation errors detected: ", "Value of the input at '", "' failed to satisfy constraint: ", and the constraint clauses "Member must have length greater than or equal to <min>", "Member must have length less than or equal to <max>", "Member must satisfy regular expression pattern: <pattern>", "Member must satisfy enum value set: [<values>]". VARIABLE PARTS, taken from the REQUEST SHAPE and the MODEL -- never from the submitted value: the violation count N, the lowerCamel member path (nested list/map members as 'tags.<1-based index>.member.key'), the modeled limit/pattern (pattern quoted WITHOUT the model's ^...$ anchors) and the modeled enum value list. The submitted value appears NOWHERE in the message.

Cause 1 of 10 -- AddTagsToCertificate, certificateArn below @length min.
AWS: Smithy com.amazonaws.acm#AddTagsToCertificateRequest.CertificateArn -> com.amazonaws.acm#Arn, required, @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$ ; error ValidationException (HTTP 400, service-common). Recorded message: "1 validation error detected: Value of the input at 'certificateArn' failed to satisfy constraint: Member must have length greater than or equal to 20".
Emulator: same status/code, message "1 validation error detected: Value 'arn:aws:acm::1:cert' at 'certificateArn' failed to satisfy constraint: Member must have length greater than or equal to 20" -- the rejected ARN is interpolated and "of the input" is missing.
Why: a client matching ACM's validation envelope never matches, so a too-short-ARN refusal is misclassified; and the submitted value leaks into error bodies and logs, which real ACM deliberately avoids.
Fix: the shared constraint-violation message builder used by the ACM request-validation layer (render "Value of the input at '<path>'", never the value).
Traces: acm-add-tags-certificate-arn-length-bounds#task#2 (cluster also covers #task#3 and certificate-tag-value-character-set#task#2).

Cause 2 of 10 -- ListCertificateDomainValidations, certificateArn violating BOTH @pattern and @length, including the clause ORDER.
AWS: Smithy ListCertificateDomainValidationsRequest.CertificateArn -> com.amazonaws.acm#CertificateArn, required, @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:certificate/[\w+=,.@-]+ . Recorded message: "2 validation errors detected: Value of the input at 'certificateArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:certificate/[\w+=,.@-]+.*; Value of the input at 'certificateArn' failed to satisfy constraint: Member must have length greater than or equal to 20" -- the PATTERN clause precedes the LENGTH clause.
Emulator: "2 validation errors detected: Value 'arn:aws:acm:certifi' at 'certificateArn' failed to satisfy constraint: Member must have length greater than or equal to 20; Value 'arn:aws:acm:certifi' at 'certificateArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:certificate/[\w+=,.@-]+" -- value echoed, and the two clauses are emitted in the opposite order.
Why: both the redaction and the clause order are part of the byte-exact message a client/test matches; the ordering alone breaks equality even once the echo is fixed.
Fix: same shared builder -- plus the ordering of accumulated violations (pattern before length) in the ACM request-validation layer.
Traces: acm-certificate-domain-validations-arn-length-bounds#task#3 (cluster also covers #task#4).

Cause 3 of 10 -- SearchCertificates, nested enum member in the filter statement.
AWS: Smithy SearchCertificatesRequest.FilterStatement -> CertificateFilterStatement; the metadata filter's type member is an enum whose value set is [PRIVATE, IMPORTED, AMAZON_ISSUED]; error ValidationException 400. Recorded message: "1 validation error detected: Value of the input at 'filterStatement.filter.acmCertificateMetadataFilter.type' failed to satisfy constraint: Member must satisfy enum value set: [PRIVATE, IMPORTED, AMAZON_ISSUED]".
Emulator: "1 validation error detected: Value 'NOT_A_REAL_TYPE' at 'filterStatement.filter.acmCertificateMetadataFilter.type' failed to satisfy constraint: Member must satisfy enum value set: [PRIVATE, IMPORTED, AMAZON_ISSUED]" -- member path and enum set are right, the value is echoed and "of the input" is missing.
Why: as Cause 1; a filter-validation refusal is unmatchable and echoes caller input.
Fix: same shared builder, reached through the nested-member (deep path) validation of SearchCertificates' filter statement.
Traces: acm-certificate-list-and-search-error-paths#task#4 (cluster also covers acm-multi-certificate-listing-and-search#task#5, acm-search-certificates-sort-by-enum#task#3 and #task#4).

Cause 4 of 10 -- ListTagsForResource, resourceArn @pattern.
AWS: resourceArn targets the ACM generic resource ARN shape, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$ ; ValidationException 400. Recorded message: "1 validation error detected: Value of the input at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*" (pattern unanchored).
Emulator: identical except "Value 'not-a-valid-arn-at-all' at 'resourceArn'".
Why: as Cause 1.
Fix: same shared builder.
Traces: acm-generic-tag-operations-malformed-arn-errors#task#1.

Cause 5 of 10 -- UntagResource, resourceArn @pattern (a second, independent call site of the same builder).
AWS: same resourceArn constraint and ValidationException 400; recorded message "1 validation error detected: Value of the input at 'resourceArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*".
Emulator: "1 validation error detected: Value 'not-a-valid-arn-at-all' at 'resourceArn' failed to satisfy constraint: ...".
Why: as Cause 1.
Fix: same shared builder, UntagResource's resourceArn validation.
Traces: acm-generic-tag-operations-malformed-arn-errors#task#2.

Cause 6 of 10 -- RemoveTagsFromCertificate, nested tag key over @length max.
AWS: Smithy com.amazonaws.acm#TagKey @length 1..128; RemoveTagsFromCertificateRequest.Tags -> TagList (required, @length 1..50). Recorded message: "1 validation error detected: Value of the input at 'tags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128" -- note the 1-based list index in the path.
Emulator: "1 validation error detected: Value '<the 129-char key>' at 'tags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128" -- the whole oversized key is spliced into the body.
Why: as Cause 1, and the echo here reproduces an entire over-long caller-supplied tag key in the error body.
Fix: same shared builder, nested list-member path.
Traces: acm-remove-tags-from-certificate-constraint-violations#task#4 (cluster also covers #task#6).

Cause 7 of 10 -- RequestCertificate, certificateAuthorityArn @pattern.
AWS: Smithy RequestCertificateRequest.CertificateAuthorityArn -> PcaArn, @pattern ^arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$ ; ValidationException 400. Recorded message: "1 validation error detected: Value of the input at 'certificateAuthorityArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w+=/,.@-]+:acm-pca:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*".
Emulator: same with "Value 'not-a-valid-certificate-authority-arn-at-all' at 'certificateAuthorityArn'".
Why: as Cause 1.
Fix: same shared builder, RequestCertificate's CA-ARN validation.
Traces: acm-request-certificate-with-malformed-ca-arn#task#1.

Cause 8 of 10 -- DescribeCertificate, certificateArn @pattern (ARN missing the account-id segment).
AWS: DescribeCertificateRequest.CertificateArn -> Arn, required, @length 20..2048, @pattern as in Cause 1; ValidationException 400. Recorded message: "1 validation error detected: Value of the input at 'certificateArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*".
Emulator: same with "Value 'arn:aws:acm:us-east-1:certificate/nope' at 'certificateArn'".
Why: as Cause 1.
Fix: same shared builder.
Traces: acm-request-public-certificate-dns-validation-lifecycle#task#6.

Cause 9 of 10 -- PutAccountConfiguration, idempotencyToken violating BOTH @length max and @pattern.
AWS: Smithy com.amazonaws.acm#IdempotencyToken @length 1..32, @pattern ^\w+$ ; ValidationException 400. Recorded message: "2 validation errors detected: Value of the input at 'idempotencyToken' failed to satisfy constraint: Member must have length less than or equal to 32; Value of the input at 'idempotencyToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \w+".
Emulator: same two clauses in the same order, but each echoes the submitted UUID: "Value 'b0382e4c-3753-4909-b604-c85dcfad06c0' at 'idempotencyToken' ...".
Why: as Cause 1; the leaked value is a client-generated idempotency token.
Fix: same shared builder.
Traces: acm-tagging-and-validation-errors#task#4.

Cause 10 of 10 -- CreateAcmeExternalAccountBinding, roleArn over its modeled length.
AWS (recorded behavior): the operation answers HTTP 400 with the service's ValidationException-class body, and the recorded message for an over-long roleArn is of the form "1 validation error detected: Value '<the submitted roleArn>' at 'roleArn' failed to satisfy constraint: ..." -- i.e. for THIS newer ACME operation the recorded AWS body does include the submitted value, unlike Causes 1-9. Hypothesis: the ACME operations are served by a different (standard Smithy server-side) validation layer than the classic certificate operations, so the two envelopes are genuinely different and the emulator must not use one builder for both.
Emulator: answers 400 for the same request, but $.message does not equal the recorded body (the replay reports a $.message value_mismatch; the emulator's text was elided from the replay detail by the recorded message's length). The status is correct; the message is not.
Why: a client that branches on, or asserts, the ACME binding's refusal text gets a body AWS never sends; and if the fix for Causes 1-9 is applied blindly service-wide it will make this operation diverge further, because here the value IS part of the recorded message.
Fix: the CreateAcmeExternalAccountBinding handler's roleArn validation and the message envelope it selects (keep the ACME operations' envelope distinct from the classic ValidationException builder).
Traces: acm-acme-external-account-binding-role-arn-length#task#5.

Related open issues (neither covers these ten; both are named here for context, and neither carries these wire fixtures' replay keys): 20261211T084101Z-acm-constraint-violation-validationexception-still-echoes-the-rejected.md records the same redaction rule from BEHAVIORAL checks on DescribeCertificate/ListTagsForCertificate/TagResource only; 20261022T143245Z-acm-certificate-representation-dns-validation-and-error-message.md Cause 7 records it for three other members.

## Evidence
Replay of simparity-wire-aws-v1 (96 fixtures, 535 steps, 35 mismatched). All ten clusters: expected_status 400, actual_status 400, verdict mismatch, divergence keys "...|status=400->400|keys=$.message".

1. acm|AddTagsToCertificate acm-add-tags-certificate-arn-length-bounds#task#2 (+#task#3, certificate-tag-value-character-set#task#2): expected $.message "1 validation error detected: Value of the input at 'certificateArn' failed to satisfy constraint: Member must have length greater than or equal to 20"; got "1 validation error detected: Value 'arn:aws:acm::1:cert' at 'certificateArn' failed to satisfy constraint: Member must have length greater than or equal to 20".
2. acm|ListCertificateDomainValidations acm-certificate-domain-validations-arn-length-bounds#task#3 (+#task#4): expected "2 validation errors detected: Value of the input at 'certificateArn' ... Member must satisfy regular expression pattern: arn:[\\w+=/,.@-]+:acm:[\\w+=/,.@-]*:[0-9]+:certificate/[\\w+=,.@-]+.*; Value of the input at 'certificateArn' ... Member must have length greater than or equal to 20"; got "2 validation errors detected: Value 'arn:aws:acm:certifi' at 'certificateArn' ... length greater than or equal to 20; Value 'arn:aws:acm:certifi' at 'certificateArn' ... regular expression pattern: ..." (value echoed AND clause order reversed).
3. acm|SearchCertificates acm-certificate-list-and-search-error-paths#task#4 (+acm-multi-certificate-listing-and-search#task#5, acm-search-certificates-sort-by-enum#task#3, #task#4): expected "1 validation error detected: Value of the input at 'filterStatement.filter.acmCertificateMetadataFilter.type' failed to satisfy constraint: Member must satisfy enum value set: [PRIVATE, IMPORTED, AMAZON_ISSUED]"; got the same with "Value 'NOT_A_REAL_TYPE' at ...".
4. acm|ListTagsForResource acm-generic-tag-operations-malformed-arn-errors#task#1: expected "... Value of the input at 'resourceArn' ... pattern: arn:[\\w+=/,.@-]+:acm:[\\w+=/,.@-]*:[0-9]+:[\\w+=,.@-]+(/[\\w+=,.@-]+)*"; got "... Value 'not-a-valid-arn-at-all' at 'resourceArn' ...".
5. acm|UntagResource acm-generic-tag-operations-malformed-arn-errors#task#2: same expected/got pair as (4).
6. acm|RemoveTagsFromCertificate acm-remove-tags-from-certificate-constraint-violations#task#4 (+#task#6): expected "1 validation error detected: Value of the input at 'tags.2.member.key' failed to satisfy constraint: Member must have length less than or equal to 128"; got the same with "Value 'kkkk...k' (129 chars) at 'tags.2.member.key'".
7. acm|RequestCertificate acm-request-certificate-with-malformed-ca-arn#task#1: expected "... Value of the input at 'certificateAuthorityArn' ... pattern: arn:[\\w+=/,.@-]+:acm-pca:[\\w+=/,.@-]*:[0-9]+:[\\w+=,.@-]+(/[\\w+=,.@-]+)*"; got "... Value 'not-a-valid-certificate-authority-arn-at-all' at 'certificateAuthorityArn' ...".
8. acm|DescribeCertificate acm-request-public-certificate-dns-validation-lifecycle#task#6: expected "... Value of the input at 'certificateArn' ... pattern: arn:[\\w+=/,.@-]+:acm:..."; got "... Value 'arn:aws:acm:us-east-1:certificate/nope' at 'certificateArn' ...".
9. acm|PutAccountConfiguration acm-tagging-and-validation-errors#task#4: expected "2 validation errors detected: Value of the input at 'idempotencyToken' ... length less than or equal to 32; Value of the input at 'idempotencyToken' ... pattern: \\w+"; got both clauses with "Value 'b0382e4c-3753-4909-b604-c85dcfad06c0' at 'idempotencyToken'".
10. acm|CreateAcmeExternalAccountBinding acm-acme-external-account-binding-role-arn-length#task#5: $.message value_mismatch at status 400->400; the recorded expected body begins "1 validation error detected: Value 'arn:aws:iam::000000000000:role/sim2real-acm-eab-rrrr...' " (an over-long role ARN, echoed by AWS here).

Smithy citations (services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json): Arn @length 20..2048 @pattern ^arn:[\\w+=/,.@-]+:acm:[\\w+=/,.@-]*:[0-9]+:[\\w+=,.@-]+(/[\\w+=,.@-]+)*$ ; CertificateArn @pattern ^arn:...:certificate/[\\w+=,.@-]+ ; TagKey @length 1..128; TagList @length 1..50 required on AddTagsToCertificate/RemoveTagsFromCertificate; ValidationException is a client error, httpError 400, bound to AddTagsToCertificate, RemoveTagsFromCertificate, DescribeCertificate, SearchCertificates, ListCertificates.

## Steps to Reproduce
1. Boot the emulator from this checkout and point an acm client at its data listener.
2. acm.add_tags_to_certificate(CertificateArn='arn:aws:acm::1:cert', Tags=[{'Key':'k','Value':'v'}]) -> read Error.Message: it says "Value 'arn:aws:acm::1:cert' at 'certificateArn'" where AWS says "Value of the input at 'certificateArn'".
3. acm.list_certificate_domain_validations(CertificateArn='arn:aws:acm:certifi') -> two clauses, value echoed and length-before-pattern instead of AWS's pattern-before-length.
4. acm.search_certificates(FilterStatement={'Filter':{'AcmCertificateMetadataFilter':{'Type':'NOT_A_REAL_TYPE'}}}) -> value echoed at 'filterStatement.filter.acmCertificateMetadataFilter.type'.
5. acm.list_tags_for_resource(ResourceArn='not-a-valid-arn-at-all') and acm.untag_resource(ResourceArn='not-a-valid-arn-at-all', Tags=[...]) -> value echoed at 'resourceArn'.
6. acm.remove_tags_from_certificate(CertificateArn=<valid cert arn>, Tags=[{...},{...},{'Key':'k'*129,'Value':'v'}]) -> value echoed at 'tags.2.member.key'.
7. acm.request_certificate(DomainName='x.example.com', CertificateAuthorityArn='not-a-valid-certificate-authority-arn-at-all') -> value echoed at 'certificateAuthorityArn'.
8. acm.describe_certificate(CertificateArn='arn:aws:acm:us-east-1:certificate/nope') -> value echoed at 'certificateArn'.
9. acm.put_account_configuration(IdempotencyToken=str(uuid4())) -> both clauses echo the token.
10. acm.create_acme_external_account_binding(... RoleArn='arn:aws:iam::000000000000:role/'+'r'*300 ...) -> compare the whole message against the fixture's recorded body.
11. Re-replay acm-add-tags-certificate-arn-length-bounds#task#2 plus every fixture#step in trace_ids.
