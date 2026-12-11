Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.trained-model-export-without-model-output-ability-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.trained-model-export-without-model-output-ability-rejected|run#12|AssertionError|assert refused == (
Issue-Commit: ef38f86e1ad79d6059732bf97fed9b1ad647487c

# StartTrainedModelExportJob refuses a member without CAN_RECEIVE_MODEL_OUTPUT with AccessDeniedException (403) instead of ValidationException (400) naming the account and membership

> _Note: this issue was identified against the code base at commit `ef38f86e1ad79d6059732bf97fed9b1ad647487c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTrainedModelExportJob

## Description
Cause 1 of 1: the first gate of StartTrainedModelExportJob — the CAN_RECEIVE_MODEL_OUTPUT ML member ability — is refused with the wrong modeled error, the wrong HTTP status, and a generic message that names neither the account nor the membership. Failing check: cleanroomsml.trained-model-export-without-model-output-ability-rejected.

AWS: Smithy (services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/smithy-model/com-amazonaws-cleanroomsml-awsstarkcontrolservice.json) models StartTrainedModelExportJob with errors AccessDeniedException (403), ConflictException (409), ResourceNotFoundException (404), ThrottlingException (429) and ValidationException (400), POST /memberships/{membershipIdentifier}/trained-models/{trainedModelArn}/export-jobs. The model does not say which error class covers a missing ML member ability, so for that choice this is recorded behavior only: the recording shows AWS refusing an export started under a membership whose collaboration granted no custom ML member abilities with the modeled ValidationException (HTTP 400) and the message template `Account <accountId> with membership ID <membershipId> does not have CAN_RECEIVE_MODEL_OUTPUT member ability.` Fixed text: `Account `, ` with membership ID `, ` does not have CAN_RECEIVE_MODEL_OUTPUT member ability.`; variable parts: `<accountId>` is the calling account and `<membershipId>` is the request's `membershipIdentifier` — never the literal account or UUID of one recorded run. The gate is decided from the CALLER's membership/collaboration grant, before any trained-model lookup, and it names the caller rather than withholding the reason.

Emulator: the handler answers the modeled AccessDeniedException (HTTP 403) with the message `You do not have sufficient access to perform this action.` — the generic sentence the error shape documents about itself — so neither the account nor the membership nor the ability name appears. It also decides the gate from each member listed in `outputConfiguration.members` holding the ability in the membership's collaboration, rather than from the caller's own membership grant.

Why: a client cannot distinguish "this collaboration never granted my membership CAN_RECEIVE_MODEL_OUTPUT" (a fix-the-collaboration condition AWS reports as a 400 ValidationException with the ability named) from a genuine authorization denial. botocore raises AccessDeniedException instead of ValidationException, so except/retry logic keyed on the modeled error class takes the wrong branch, 403 is classified as a credentials/IAM problem, and the message gives no ability or membership to act on. Because this is the first gate of the operation, the later gates (missing ML configuration → ValidationException naming `does not have a valid ML Configuration setup.`, then the model lookup → ResourceNotFoundException `Trained Model: <arn> not found.`) are never reached by a client in this state and remain unverified.

Fix: the ability gate in the StartTrainedModelExportJob handler's validation — it must raise the modeled ValidationException (400) with the account/membership/ability message above, and evaluate the grant against the caller's own membership before resolving the trained model. File and line citations are under Traces.

## Evidence
Check cleanroomsml.trained-model-export-without-model-output-ability-rejected, assertion at check_cleanroomsml_trained_model_export_without_model_output_ability_rejected.py:123.

Expected (AWS, recorded): ('ValidationException', 'Account <account> with membership ID <membership-id> does not have CAN_RECEIVE_MODEL_OUTPUT member ability.') with HTTP 400, where <account> is the calling account and <membership-id> is the request's membershipIdentifier.

Actual (emulator): ('AccessDeniedException', 'You do not have sufficient access to perform this action.') with HTTP 403.

AssertionError: export by a member without the model output ability answered ('AccessDeniedException', 'You do not have sufficient access to perform this action.')

Source of the emulator behavior: services/service-com-amazonaws-cleanroomsml-awsstarkcontrolservice/src/ops/start_trained_model_export_job.rs lines 245-260 — the loop over `input.output_configuration.members` returning `AccessDeniedException { message: crate::state::resource_authorization::INSUFFICIENT_ACCESS }`.

## Steps to Reproduce
1. CreateCollaboration (cleanrooms) with members=[], creatorMemberAbilities=[CAN_QUERY, CAN_RECEIVE_RESULTS], queryLogStatus=DISABLED and NO creatorMLMemberAbilities, then CreateMembership for it; note the membership id.
2. Call cleanroomsml StartTrainedModelExportJob with that membershipIdentifier, any syntactically valid trainedModelArn under that membership, name=<any valid name>, outputConfiguration={"members":[{"accountId": <calling account>}]}.
3. Observe the refusal: the emulator returns AccessDeniedException/403 'You do not have sufficient access to perform this action.'; AWS returns ValidationException/400 'Account <calling account> with membership ID <membership id> does not have CAN_RECEIVE_MODEL_OUTPUT member ability.'
4. Re-replay check cleanroomsml.trained-model-export-without-model-output-ability-rejected to confirm; it then proceeds to the ML-configuration and trained-model-lookup gates.
