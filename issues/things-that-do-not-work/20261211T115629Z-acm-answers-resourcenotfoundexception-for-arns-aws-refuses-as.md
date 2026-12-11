Issue-Source: trace-sweep-divergence
Issue-Trace: acm-add-tags-certificate-arn-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-add-tags-certificate-arn-length-bounds acm-certificate-domain-validations-arn-length-bounds acm-update-certificate-options-arn-refusals
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|AddTagsToCertificate|4xx->4xx|$.__type
Issue-Key: acm|ListCertificateDomainValidations|4xx->4xx|$.__type
Issue-Key: acm|UpdateCertificateOptions|4xx->4xx|$.__type
Issue-Key: acm|UpdateCertificateOptions|4xx->4xx|$.message
Issue-Related: 20261211T115629Z-acm-validation-error-messages-diverge-from-aws-s.md
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 86148f76a627b524b4cdab1bd0d3ee4a9c507ff4

# ACM answers ResourceNotFoundException for ARNs AWS refuses as InvalidArnException/ValidationException

> _Note: this issue was identified against the code base at commit `86148f76a627b524b4cdab1bd0d3ee4a9c507ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddTagsToCertificate

## Description
Three net-new wire divergences sharing one fault: when a request carries an ACM ARN that is syntactically well-formed enough to pass the emulator's @length/@pattern gate but is NOT a resolvable/valid ACM ARN, the emulator skips AWS's ARN-validity refusal and falls straight through to a state lookup, answering ResourceNotFoundException. Real ACM refuses these at the ARN-validation stage with InvalidArnException (or ValidationException where that operation models it), with a different error code AND a different message. The HTTP status is 400 in all cases, so only $.__type and $.message diverge -- which is exactly what a client branches on.

Cause 1 of 3 -- AddTagsToCertificate with an over-long/invalid certificate ARN.
AWS: Smithy AddTagsToCertificateRequest.CertificateArn -> com.amazonaws.acm#Arn (required, @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$); the operation models InvalidArnException (client, HTTP 400, doc: "The requested Amazon Resource Name (ARN) does not refer to an existing resource.") alongside ResourceNotFoundException. Recorded response: HTTP 400, __type InvalidArnException, message = the rejected ARN followed by AWS's fixed " is not a valid ARN" clause (fixed text: " is not a valid ARN"; variable part: the ARN exactly as submitted).
Emulator: HTTP 400 with __type ResourceNotFoundException and the certificate-lookup message instead -- the ARN-validity check never runs.
Why: a caller that catches InvalidArnException to distinguish "you sent a malformed identifier" from "the certificate is gone" takes the wrong branch -- retry/propagate logic and idempotent create-if-absent flows invert.
Fix: AddTagsToCertificate's handler/validation must perform ACM's ARN-validity check (resource type, partition/region/account segments, id form) and raise InvalidArnException BEFORE the state lookup.
Traces: acm-add-tags-certificate-arn-length-bounds#task#4.

Cause 2 of 3 -- ListCertificateDomainValidations with an invalid certificate ARN.
AWS: Smithy ListCertificateDomainValidationsRequest.CertificateArn -> CertificateArn (required, @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:certificate/[\w+=,.@-]+). This operation does NOT model InvalidArnException; the recorded refusal is HTTP 400 with __type ValidationException and a message whose variable part is the submitted ARN. So the requirement here is ValidationException, not InvalidArnException and not ResourceNotFoundException.
Emulator: HTTP 400 with __type ResourceNotFoundException.
Why: as Cause 1, and here the emulator reports a modeled-but-wrong error for an operation whose error set a strict client validates against.
Fix: ListCertificateDomainValidations' input validation -- classify a non-conforming certificate ARN as ValidationException before any state lookup.
Traces: acm-certificate-domain-validations-arn-length-bounds#task#5.

Cause 3 of 3 -- UpdateCertificateOptions with a certificate ARN in a non-existent region.
AWS: Smithy UpdateCertificateOptionsRequest.CertificateArn -> Arn (required, same @length/@pattern); operation errors include InvalidArnException, ResourceNotFoundException, InvalidStateException, ConflictException, LimitExceededException, ValidationException (all client, HTTP 400). Recorded response: HTTP 400, __type InvalidArnException, message "<arn> is not a valid ARN" -- fixed text " is not a valid ARN", variable part the ARN from the request.
Emulator: HTTP 400, __type ResourceNotFoundException, message "Could not find certificate <arn>." (fixed text "Could not find certificate " + ".").
Why: as Cause 1 -- and note this is the mirror of the acm-pca defect already filed as 20261209T131505Z-acm-pca-answers-invalidarnexception-for-a-ca-arn.md (there InvalidArnException is returned where ResourceNotFoundException is required); the two must not be 'fixed' by the same blanket rule.
Fix: UpdateCertificateOptions' ARN validation -- validate the ARN (including that its region segment is a real region form) and raise InvalidArnException ahead of the certificate lookup.
Traces: acm-update-certificate-options-arn-refusals#task#4.

## Evidence
Replay of simparity-wire-aws-v1. All three clusters: expected_status 400, actual_status 400, verdict mismatch.

1. acm|AddTagsToCertificate acm-add-tags-certificate-arn-length-bounds#task#4, divergence key "service=acm|AddTagsToCertificate|status=400->400|keys=$.__type,$.message": $.__type expected 'InvalidArnException', got 'ResourceNotFoundException'; $.message expected the submitted ARN 'arn:aws:acm::000000000000:certificate/aaaa...a' + AWS's not-a-valid-ARN clause, got the emulator's certificate-lookup text.
2. acm|ListCertificateDomainValidations acm-certificate-domain-validations-arn-length-bounds#task#5, key "...|status=400->400|keys=$.__type,$.message": $.__type expected 'ValidationException', got 'ResourceNotFoundException'; $.message expected a body carrying the submitted ARN 'arn:aws:acm::000000000000:certificate/cccc...c'.
3. acm|UpdateCertificateOptions acm-update-certificate-options-arn-refusals#task#4, key "...|status=400->400|keys=$.__type,$.message": $.__type expected 'InvalidArnException', got 'ResourceNotFoundException'; $.message expected 'arn:aws:acm:nowhere-9:000000000000:certificate/00000000-0000-0000-0000-000000000000 is not a valid ARN', got 'Could not find certificate arn:aws:acm:nowhere-9:000000000000:certificate/00000000-0000-0000-0000-000000000000.'

Smithy citations (com-amazonaws-acm-certificatemanager): InvalidArnException -> structure, errorKind client, httpError 400, member message:String, doc "The requested Amazon Resource Name (ARN) does not refer to an existing resource."; bound to AddTagsToCertificate, RemoveTagsFromCertificate, DescribeCertificate, UpdateCertificateOptions. ListCertificateDomainValidations' error set is AccessDeniedException, InvalidArgsException, ResourceNotFoundException, ThrottlingException -- plus the service-common ValidationException, which the recording selects. Arn @length 20..2048 @pattern ^arn:[\\w+=/,.@-]+:acm:[\\w+=/,.@-]*:[0-9]+:[\\w+=,.@-]+(/[\\w+=,.@-]+)*$.

## Steps to Reproduce
1. Boot the emulator and point an acm client at it.
2. acm.add_tags_to_certificate(CertificateArn='arn:aws:acm::000000000000:certificate/'+'a'*900, Tags=[{'Key':'k','Value':'v'}]) -> Error.Code is ResourceNotFoundException; AWS returns InvalidArnException with '<arn> is not a valid ARN'.
3. acm.list_certificate_domain_validations(CertificateArn='arn:aws:acm::000000000000:certificate/'+'c'*900) -> Error.Code is ResourceNotFoundException; AWS returns ValidationException.
4. acm.update_certificate_options(CertificateArn='arn:aws:acm:nowhere-9:000000000000:certificate/00000000-0000-0000-0000-000000000000', Options={}) -> Error.Code/Message are ResourceNotFoundException / 'Could not find certificate <arn>.'; AWS returns InvalidArnException / '<arn> is not a valid ARN'.
5. Re-replay acm-add-tags-certificate-arn-length-bounds#task#4 and both fixture#step entries in trace_ids.
