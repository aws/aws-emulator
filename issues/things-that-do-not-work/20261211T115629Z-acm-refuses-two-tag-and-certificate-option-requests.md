Issue-Source: trace-sweep-divergence
Issue-Trace: acm-remove-tags-from-certificate-arn-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: acm-remove-tags-from-certificate-arn-refusals update-certificate-options-empty-options-accepted-on-pending-certificate
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm|RemoveTagsFromCertificate|2xx->4xx|$
Issue-Key: acm|RemoveTagsFromCertificate|2xx->4xx|status
Issue-Key: acm|UpdateCertificateOptions|2xx->4xx|$
Issue-Key: acm|UpdateCertificateOptions|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 86148f76a627b524b4cdab1bd0d3ee4a9c507ff4

# ACM refuses two tag and certificate-option requests AWS accepts with HTTP 200

> _Note: this issue was identified against the code base at commit `86148f76a627b524b4cdab1bd0d3ee4a9c507ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RemoveTagsFromCertificate

## Description
Two net-new wire divergences sharing one fault class: the emulator applies a precondition real ACM does not apply, turning a request AWS answers with HTTP 200 and an empty body into an HTTP 400 refusal. Both are over-strict gates on operations whose AWS semantics are permissive/idempotent.

Cause 1 of 2 -- RemoveTagsFromCertificate rejects an 'aws:'-prefixed tag value with InvalidTagException, where AWS succeeds.
AWS: Smithy RemoveTagsFromCertificateRequest { CertificateArn -> Arn (required, @length 20..2048, @pattern ^arn:[\w+=/,.@-]+:acm:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$), Tags -> TagList (required, @length 1..50) }, output Unit; modeled errors InvalidArnException, InvalidParameterException, InvalidTagException, ResourceNotFoundException, TagPolicyException, ThrottlingException, ValidationException. InvalidTagException's doc is "One or both of the values that make up the key-value pair is not valid. For example, you cannot specify a tag value that begins with aws:." -- that reserved-prefix rule guards tag CREATION; recorded behavior for REMOVAL with such a tag is HTTP 200 with an empty body {} (removal of a tag the caller does not own is a no-op, and ACM does not pre-screen the removal list against the reserved prefix).
Emulator: HTTP 400 with __type InvalidTagException and message 'Invalid Tag Value: "aws:reserved". AWS internal tags cannot be changed with this API.' (fixed text 'Invalid Tag Value: "' + '". AWS internal tags cannot be changed with this API.'; variable part the submitted value) -- a status, an error code and a message AWS does not produce for this call.
Why: untag/cleanup paths are written to be idempotent -- a client removing a list of tags, or a teardown that re-sends the same removal, gets a hard 400 that aborts the whole batch where AWS reports success; and it surfaces as a tag-validity error the caller cannot act on.
Fix: RemoveTagsFromCertificate's handler/validation in the ACM crate -- drop the reserved-prefix screen from the removal path (keep it on AddTagsToCertificate/TagResource) and treat removal of an absent tag as a successful no-op.
Traces: acm-remove-tags-from-certificate-arn-refusals#task#4.

Cause 2 of 2 -- UpdateCertificateOptions rejects an empty Options payload on a PENDING_VALIDATION certificate with InvalidStateException, where AWS succeeds.
AWS: Smithy UpdateCertificateOptionsRequest { CertificateArn -> Arn (required), Options -> CertificateOptions (required) }, output Unit; CertificateOptions members are CertificateTransparencyLoggingPreference (deprecated since 12th June 2026), Export and ValidationMethod -- all optional, so Options={} is a well-formed request. Modeled errors include InvalidStateException (doc "Processing has reached an invalid state."). Recorded behavior: on a certificate still in PENDING_VALIDATION, UpdateCertificateOptions with an empty Options returns HTTP 200 with an empty body {} -- ACM does not require the certificate to be ISSUED to accept an options update that changes nothing.
Emulator: HTTP 400 with __type InvalidStateException and message 'The selected certificate is not Issued and/or Valid.' -- it gates the operation on certificate status before inspecting the request.
Why: a client that sets or re-asserts certificate options right after requesting a certificate (the normal order: request, then configure, then wait for validation) is blocked on a request AWS accepts, and the InvalidStateException it gets back tells it to wait for ISSUED -- advice that is wrong and can loop until the caller's timeout.
Fix: UpdateCertificateOptions' handler in the ACM crate -- reserve the status precondition for option changes that actually require an issued certificate, and accept an options update (notably an empty one) on a PENDING_VALIDATION certificate, returning 200 with an empty body.
Traces: update-certificate-options-empty-options-accepted-on-pending-certificate#task#3.

## Evidence
Replay of simparity-wire-aws-v1. Both clusters: expected_status 200, actual_status 400, verdict mismatch.

1. acm|RemoveTagsFromCertificate acm-remove-tags-from-certificate-arn-refusals#task#4, divergence key "service=acm|RemoveTagsFromCertificate|status=200->400|keys=$,status": status expected 200, got 400; body expected {} (empty success), got {'__type': 'InvalidTagException', 'message': 'Invalid Tag Value: "aws:reserved". AWS internal tags cannot be changed with this API.'}.
2. acm|UpdateCertificateOptions update-certificate-options-empty-options-accepted-on-pending-certificate#task#3, key "service=acm|UpdateCertificateOptions|status=200->400|keys=$,status": status expected 200, got 400; body expected {} (empty success), got {'__type': 'InvalidStateException', 'message': 'The selected certificate is not Issued and/or Valid.'}.

Smithy citations (com-amazonaws-acm-certificatemanager): RemoveTagsFromCertificate input CertificateArn->Arn required + Tags->TagList required @length 1..50, output Unit, errors InvalidArnException/InvalidParameterException/InvalidTagException/ResourceNotFoundException/TagPolicyException/ThrottlingException/ValidationException; InvalidTagException errorKind client httpError 400 doc "One or both of the values that make up the key-value pair is not valid. For example, you cannot specify a tag value that begins with aws:."; UpdateCertificateOptions input CertificateArn->Arn required + Options->CertificateOptions required, output Unit, errors ConflictException/InvalidArnException/InvalidStateException/LimitExceededException/ResourceNotFoundException/ValidationException; CertificateOptions{CertificateTransparencyLoggingPreference (deprecated), Export, ValidationMethod} -- no required member.

## Steps to Reproduce
1. Boot the emulator and point an acm client at it.
2. acm.request_certificate(DomainName='<label>.example.com', ValidationMethod='DNS'); note the ARN (status PENDING_VALIDATION).
3. acm.remove_tags_from_certificate(CertificateArn=<arn>, Tags=[{'Key': 'sim2real-probe', 'Value': 'aws:reserved'}]) -> the emulator raises InvalidTagException ('Invalid Tag Value: "aws:reserved". AWS internal tags cannot be changed with this API.') at HTTP 400; AWS returns HTTP 200 with an empty body.
4. acm.update_certificate_options(CertificateArn=<arn>, Options={}) while the certificate is still PENDING_VALIDATION -> the emulator raises InvalidStateException ('The selected certificate is not Issued and/or Valid.') at HTTP 400; AWS returns HTTP 200 with an empty body.
5. Re-replay acm-remove-tags-from-certificate-arn-refusals#task#4 and update-certificate-options-empty-options-accepted-on-pending-certificate#task#3.
