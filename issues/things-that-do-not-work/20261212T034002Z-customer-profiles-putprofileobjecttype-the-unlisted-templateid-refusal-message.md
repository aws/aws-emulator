Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: customer-profiles.put-profile-object-type-rejects-an-unlisted-template-id
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles.put-profile-object-type-rejects-an-unlisted-template-id|run#14|AssertionError|code == "BadRequestException"
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 1965a8c596e557c083b7238495ead81b9e694935

# customer-profiles PutProfileObjectType: the unlisted-TemplateId refusal message is emulator-authored ("Template <id> not found.") instead of AWS's "Template <id> is not known"

> _Note: this issue was identified against the code base at commit `1965a8c596e557c083b7238495ead81b9e694935`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutProfileObjectType

## Description
One net-new root cause in the customer-profiles crate's object-type template path.

Cause 1 of 1: PutProfileObjectType refuses a TemplateId that ListProfileObjectTypeTemplates does not hold with the correct status and error code, but with the emulator's own sentence rather than AWS's wording for that error class.

AWS:      Smithy (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json): PutProfileObjectType PUT /domains/{DomainName}/object-types/{ObjectTypeName}, success 200; TemplateId is an optional `name` (@length 1..64, @pattern ^[a-zA-Z0-9_-]+$); modeled errors AccessDeniedException(403), BadRequestException(400), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429). The model does not state the sentence, so for the message this is recorded behavior only: the recording shows a TemplateId absent from every page of ListProfileObjectTypeTemplates refused with HTTP 400, Error.Code `BadRequestException` and a message of the form `Template <templateId> is not known` — fixed text `Template ` + the TemplateId copied verbatim from the request + fixed text ` is not known`, with NO trailing period. The refused request must also store nothing (the ObjectTypeName must not appear in ListProfileObjectTypes and GetProfileObjectType must answer ResourceNotFoundException for it), and the same request naming a listed TemplateId must succeed and echo that TemplateId.
Emulator: the status and code are right but the message is the emulator's own: `Template <templateId> not found.` (recorded instance: `('BadRequestException', 'Template sim2real-tpl-7542f536e753 not found.')` — the id is the per-run value filling the template, the diverging part is the fixed text `not found.` where AWS writes `is not known`, plus the added full stop).
Why:      a client that classifies or surfaces template-resolution failures by matching the service's sentence (log scrapers, user-facing error mapping, tests asserting AWS's documented wording) does not recognise this refusal; a caller that distinguishes "the template id is unknown" from the generic not-found prose the crate reuses elsewhere cannot, because the emulator reuses the not-found wording for a BadRequestException that AWS words differently.
Fix:      belongs in the PutProfileObjectType handler's template validation and the error it builds (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/put_profile_object_type.rs): keep the BadRequestException/400 classification and emit AWS's sentence for the unknown-template class, interpolating the request's TemplateId and nothing else. Note the open issue 20261209T104327Z-customer-profiles-handlers-return-their-own-prose-instead.md covers the same family of emulator-authored sentences but does not carry this check's replay key, so this wording must be closed in addition to it.
Traces:   customer-profiles.put-profile-object-type-rejects-an-unlisted-template-id (verdict mismatch; assertion at check_customer_profiles_put_profile_object_type_rejects_an_unlisted_template_id.py line 105).

## Evidence
Suite: simparity-behavioral-aws-v1 — 73/110 passed. Failing check [mismatch] customer-profiles.put-profile-object-type-rejects-an-unlisted-template-id.

expected: HTTP 400, Error.Code = "BadRequestException", Error.Message = "Template <TemplateId> is not known" (fixed text "Template " ... " is not known"; the variable part is the TemplateId sent in the request).
actual:   HTTP 400, Error.Code = "BadRequestException", Error.Message = "Template <TemplateId> not found." — observed as ('BadRequestException', 'Template sim2real-tpl-7542f536e753 not found.').
assertion: AssertionError: putting an unlisted TemplateId gave ('BadRequestException', 'Template sim2real-tpl-7542f536e753 not found.')
           (assert code == "BadRequestException" and message.startswith("Template ") and message.endswith(" is not known") and unlisted in message)

The code and status agree with AWS; only the message's fixed text diverges. The rest of the check (no object type stored after the refusal, GetProfileObjectType answering ResourceNotFoundException, then the put with a listed TemplateId succeeding and being listed) was not reached because the assertion on the refusal message fails first.

Model citation: PutProfileObjectType errors = AccessDeniedException(403), BadRequestException(400), InternalServerException(500), ResourceNotFoundException(404), ThrottlingException(429); TemplateId target `name`, @length 1..64, @pattern ^[a-zA-Z0-9_-]+$.

## Steps to Reproduce
1. ListProfileObjectTypeTemplates (paging with MaxResults=100 until NextToken is absent) and collect every TemplateId; pick one listed id L.
2. Pick an id U that is NOT in that set (any unique name, e.g. a generated "sim2real-tpl-<suffix>").
3. CreateDomain(DomainName=<unique>, DefaultExpirationDays=1).
4. PutProfileObjectType(DomainName=<domain>, ObjectTypeName=<unique_type>, TemplateId=U, Description="records mapped by a template").
   Expect HTTP 400, Error.Code "BadRequestException", Error.Message "Template <U> is not known".
   Observe Error.Message "Template <U> not found.".
5. ListProfileObjectTypes(DomainName=<domain>) must not contain <unique_type>, and GetProfileObjectType(DomainName=<domain>, ObjectTypeName=<unique_type>) must answer ResourceNotFoundException with message "ObjectType <unique_type> not found".
6. PutProfileObjectType with TemplateId=L must succeed, echo TemplateId=L, and <unique_type> must then be listed by ListProfileObjectTypes.
