Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: service-quotas.default-quotas-max-results-bounds service-quotas.list-aws-default-quotas-omitted-max-results-lists-same-set service-quotas.list-service-quotas-unknown-applied-level-rejected
Issue-Shape-Id: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Key: service-quotas.default-quotas-max-results-bounds|run#20|AssertionError|assert code == "ValidationException", f"MaxResults=0 was refused with {code!r}: {msg!r}"
Issue-Key: service-quotas.list-aws-default-quotas-omitted-max-results-lists-same-set|run#5|AssertionError|assert len(implicit_sizes) > 1, (
Issue-Key: service-quotas.list-service-quotas-unknown-applied-level-rejected|run#13|AssertionError|assert got == expected, (
Issue-Finder-Service: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Trace-Services: com.amazonaws.servicequotas#ServiceQuotasV20190624
Issue-Commit: 87f82773b636815e4edb200cee43915ec655df1d

# service-quotas: MaxResults range refusal uses IllegalArgumentException with non-AWS wording, list calls apply no default page size, and the AppliedLevelEnum value set is listed in the wrong order

> _Note: this issue was identified against the code base at commit `87f82773b636815e4edb200cee43915ec655df1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAWSDefaultServiceQuotas

## Description
Three distinct defects in the service-quotas list operations, all found by replaying behavioral checks against the running emulator. None of them concerns the content of the default-quota catalog, so none is covered by the 13 open catalog issues (e.g. 20261227T071048Z-service-quotas-default-quota-catalog-diverges-for-apigateway-athena-codecatalyst.md, which touches elasticloadbalancing rows but not pagination).

Cause 1 of 3: an out-of-range MaxResults is refused with the wrong error code and the wrong message.
Failing check ids: service-quotas.default-quotas-max-results-bounds
AWS: Smithy: ListAWSDefaultServiceQuotasRequest.MaxResults targets MaxResults with @range min 1, max 100. Recorded behavior: AWS refuses a value outside that range with the framework constraint-validation error HTTP 400, error code ValidationException, and the standard message template "<N> validation error detected: Value at '<memberName>' failed to satisfy constraint: Member must have value greater than or equal to <min>" (and "... less than or equal to <max>" for the upper bound). The fixed text is "validation error detected: Value at '", "' failed to satisfy constraint: Member must have value greater than or equal to " / "... less than or equal to "; the variable parts are the error count, the wire member name taken from the request (here the lowerCamel wire name maxResults) and the bound taken from the model (1 and 100). Note that ValidationException is NOT in this operation's modeled error list — IllegalArgumentException is — but the recording shows AWS answering the constraint violation with ValidationException, so the recording governs.
Emulator: MaxResults=0 is refused with error code 'IllegalArgumentException' and message 'MaxResults failed to satisfy constraint: Member must have value greater than or equal to 1' — the wrong code, the wrong member spelling (the Smithy member name MaxResults instead of the wire name maxResults), and missing both the "1 validation error detected: " prefix and the "Value at '...'" framing. The same shape of divergence applies to the upper bound (MaxResults=101).
Why: a client that branches on Error.Code — including retry/validation wrappers and the SDK's own error shapes — sees IllegalArgumentException where AWS sends ValidationException and takes the wrong branch (or treats a client-side input bug as a server-reported illegal argument). Anything that parses the standard "N validation error detected" message to surface which member failed gets nothing.
Fix: the input-validation layer of ListAWSDefaultServiceQuotas (and the sibling list operations that share the same MaxResults member) must raise the constraint-validation error as ValidationException and render the message with AWS's standard template using the wire member name.

Cause 2 of 3: omitting MaxResults applies no default page size, so the whole listing is returned on one page with no NextToken.
Failing check ids: service-quotas.list-aws-default-quotas-omitted-max-results-lists-same-set
AWS: recorded behavior only — the model marks the operation @paginated (inputToken NextToken, outputToken NextToken, items Quotas, pageSize MaxResults) but states no default page size. The recording shows that for a service code whose default-quota set is larger than one default page, a request with MaxResults omitted returns a first page holding strictly fewer rows than the full set plus a NextToken, and walking that token yields exactly the same set of QuotaCodes with the same Value as a MaxResults=100 walk.
Emulator: with MaxResults omitted, every row of the listing comes back on a single page and no NextToken is returned (observed: all 32 'elasticloadbalancing' default quotas on one page, so the walk had one page size entry instead of more than one).
Why: a client that was written against AWS's default-page behaviour is never exercised against a continuation token on this emulator, so a pagination bug in that client stays hidden until it hits real AWS; conversely any test that asserts the emulator pages like AWS fails. It also means the emulator returns unbounded page sizes, which real AWS does not.
Fix: the pagination logic shared by the list handlers must apply a default page size when MaxResults is absent and emit a NextToken whenever rows remain, rather than defaulting to "no limit".

Cause 3 of 3: the enum-constraint validation message lists the AppliedLevelEnum value set in the wrong order.
Failing check ids: service-quotas.list-service-quotas-unknown-applied-level-rejected
AWS: Smithy: ListServiceQuotasRequest.QuotaAppliedAtLevel targets the enum AppliedLevelEnum. Recorded behavior: a value outside the set is refused with HTTP 400, error code ValidationException, message "1 validation error detected: Value at 'quotaAppliedAtLevel' failed to satisfy constraint: Member must satisfy enum value set: [ALL, ACCOUNT, RESOURCE]". The fixed text is the whole sentence including the bracketed value set in that order; the only variable parts are the error count and the wire member name from the request.
Emulator: the code and framing are right, but the value set is rendered '[ACCOUNT, RESOURCE, ALL]' — the model's declaration order — instead of AWS's '[ALL, ACCOUNT, RESOURCE]'.
Why: the message is part of the API contract; a client or test that matches AWS's refusal message verbatim (as this check does) does not match the emulator's, and operators comparing emulator and AWS logs see a text difference that is not explained by any request value.
Fix: the enum-constraint message renderer used by ListServiceQuotas input validation must emit the value set in AWS's recorded order for AppliedLevelEnum rather than the model's declaration order.

## Evidence
Behavioral suite: 41/44 passed, 3 mismatched, all under '### service-quotas'.

Cause 1 — check service-quotas.default-quotas-max-results-bounds:
  AssertionError: MaxResults=0 was refused with 'IllegalArgumentException': 'MaxResults failed to satisfy constraint: Member must have value greater than or equal to 1'
  expected code: 'ValidationException'
  expected message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1"
  (the same check then expects, for MaxResults=101: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100")
  Everything else in that check passed: MaxResults=1 and 100 are accepted, pages never exceed the cap, and a listing cut at 1 and resumed covers the same set.

Cause 2 — check service-quotas.list-aws-default-quotas-omitted-max-results-lists-same-set:
  AssertionError: without MaxResults all 32 'elasticloadbalancing' default quotas came on one page
  (assertion len(implicit_sizes) > 1 — the walk with MaxResults omitted produced exactly one page and no NextToken; expected a first page strictly smaller than the full set followed by a continuation token)

Cause 3 — check service-quotas.list-service-quotas-unknown-applied-level-rejected:
  AssertionError: an unknown QuotaAppliedAtLevel was refused with ('ValidationException', "1 validation error detected: Value at 'quotaAppliedAtLevel' failed to satisfy constraint: Member must satisfy enum value set: [ACCOUNT, RESOURCE, ALL]")
  expected: ('ValidationException', "1 validation error detected: Value at 'quotaAppliedAtLevel' failed to satisfy constraint: Member must satisfy enum value set: [ALL, ACCOUNT, RESOURCE]")
  Everything else in that check passed: ACCOUNT/RESOURCE/ALL are all accepted and ALL is a superset of ACCOUNT.

Model (services/service-com-amazonaws-servicequotas-servicequotasv20190624/smithy-model/com-amazonaws-servicequotas-servicequotasv20190624.json): MaxResults @range {min:1,max:100} on both ListAWSDefaultServiceQuotas and ListServiceQuotas; both @paginated with pageSize MaxResults; AppliedLevelEnum values declared [ACCOUNT, RESOURCE, ALL].

## Steps to Reproduce
1. Boot the emulator and point a botocore service-quotas client at it (use Config(parameter_validation=False) so client-side validation does not pre-empt the server).
2. Cause 1: call list_aws_default_service_quotas(ServiceCode='ec2', MaxResults=0) and again with MaxResults=101. Observe Error.Code == 'IllegalArgumentException' and the message 'MaxResults failed to satisfy constraint: Member must have value greater than or equal to 1'; AWS answers ValidationException with "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" (and the '... less than or equal to 100' variant for 101).
3. Cause 2: call list_aws_default_service_quotas(ServiceCode='elasticloadbalancing') with MaxResults omitted and follow NextToken to the end; then do the same walk with MaxResults=100. Observe the omitted-MaxResults walk completes in a single page with no NextToken even though the full set exceeds one AWS default page.
4. Cause 3: call list_service_quotas(ServiceCode='lambda', QuotaAppliedAtLevel='PER_RESOURCE', MaxResults=100). Observe ValidationException with the value set rendered '[ACCOUNT, RESOURCE, ALL]' instead of AWS's '[ALL, ACCOUNT, RESOURCE]'.
