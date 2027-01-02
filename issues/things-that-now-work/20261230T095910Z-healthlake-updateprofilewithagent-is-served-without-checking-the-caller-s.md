Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: healthlake.agent-turn-needs-update-profile-with-agent-action
Issue-Shape-Id: com.amazonaws.healthlake#HealthLake
Issue-Key: healthlake.agent-turn-needs-update-profile-with-agent-action|_denial#19|AssertionError|raise AssertionError(f"the call was authorized instead of refused: {answer!r}")
Issue-Finder-Service: com.amazonaws.healthlake#HealthLake
Issue-Trace-Services: com.amazonaws.healthlake#HealthLake
Issue-Commit: bf92dc84ee211a6b2678c354deb979d100c41c9d

# UpdateProfileWithAgent is served without checking the caller's IAM authorization — an unauthorized principal gets a full agent turn instead of AccessDeniedException

> _Note: this issue was identified against the code base at commit `bf92dc84ee211a6b2678c354deb979d100c41c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProfileWithAgent

## Description
Cause 1 of 1: the HealthLake data-transformation agent endpoint performs no authorization check on the calling principal, so any principal that can reach the emulator is served a complete agent turn on any existing profile.

AWS: UpdateProfileWithAgent is an IAM-authorized action. Smithy (com-amazonaws-healthlake-healthlake.json): operation UpdateProfileWithAgent, input {ProfileId (required, @length 32/32, @pattern ^[a-f0-9]{32}$), InputMessage (required), ConversationId}, output AgentResponse (event stream, @httpPayload, @streaming), errors [AccessDeniedException (client, httpError 403), InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429, ValidationException 400]. A caller whose identity-based policy does not allow healthlake:UpdateProfileWithAgent — in the recorded check, an assumed role whose only inline grant is healthlake:GetDataTransformationProfile on Resource "*" — is refused before any model work happens: HTTP 403 with error code AccessDeniedException and the standard IAM implicit-deny message. That message's fixed text is the template "User: <principal-arn> is not authorized to perform: <action> on resource: <resource-arn> because no identity-based policy allows the <action> action"; its variable parts come from the request and state, namely <principal-arn> = the caller's assumed-role ARN arn:<partition>:sts::<account>:assumed-role/<role-name>/<session-name>, <action> = healthlake:UpdateProfileWithAgent (appearing twice), and <resource-arn> = arn:<partition>:healthlake:<region>:<account>:dataTransformationProfile/<ProfileId> built from the request's ProfileId. The role name, session name, account, region and profile id in any one recording are values filled into that template, not part of it. Being refused, the call is also inert: the profile's ProfileMapping and Version are unchanged afterwards.

Emulator: the call is authorized rather than refused. The reader-only role's UpdateProfileWithAgent returns HTTP 200 and streams a normal turn — event kinds ['ProgressEvent', 'TextMessageEvent', 'EndOfOutputEvent'] with an EndOfOutputEvent carrying FinalResponseMessage, Options and a freshly minted ConversationId — so no ClientError is raised at all and no AccessDeniedException is produced. The check fails at its assertion "the call was authorized instead of refused". The grant that was actually attached to the session (healthlake:GetDataTransformationProfile) is honored for GetDataTransformationProfile, so credentials and role assumption do reach the emulator; it is the per-operation authorization decision for UpdateProfileWithAgent that is absent. Note the preceding positive leg of the same check passes: a role granted only healthlake:UpdateProfileWithAgent completes a turn — consistent with the handler allowing every caller unconditionally rather than evaluating the policy.

Why: a client relying on AWS's behavior gets least-privilege wrong in the direction that matters. Tests and deployment gates that assert a read-only or narrowly scoped role cannot mutate a data transformation profile through the agent path pass against the emulator and fail (or, worse, silently succeed as an unintended privilege) against real AWS; error-handling code paths keyed on AccessDeniedException/403 are never exercised; and because the emulator's turn is a real turn, it can advance conversation state on behalf of a principal AWS would have rejected outright, diverging the profile/conversation state from what real AWS would hold.

Fix: the UpdateProfileWithAgent handler, in its authorization step ahead of the agent/event-stream body — it must evaluate the signing principal's identity-based policy for healthlake:UpdateProfileWithAgent on the profile's dataTransformationProfile ARN and, on implicit deny, return AccessDeniedException (403) with the message template above, leaving the profile's ProfileMapping and Version untouched, instead of unconditionally entering the turn. Unlike the other healthlake issues already open (20261024T000307Z-healthlake-transformdata-missing.md, which is a missing TransformData handler, and 20261229T113502Z-healthlake-listtagsforresource-on-a-missing-data-transformation-profile-returns.md, which is a not-found message text defect), neither covers this authorization gap.

Traces: healthlake.agent-turn-needs-update-profile-with-agent-action (mismatch).

## Evidence
Expected (real AWS): the reader role's UpdateProfileWithAgent raises a ClientError with Error.Code == "AccessDeniedException" (HTTP 403) and Error.Message == "User: arn:<partition>:sts::<account>:assumed-role/<reader-role>/profile-reader is not authorized to perform: healthlake:UpdateProfileWithAgent on resource: arn:<partition>:healthlake:<region>:<account>:dataTransformationProfile/<ProfileId> because no identity-based policy allows the healthlake:UpdateProfileWithAgent action" — fixed text as shown, with principal ARN, action, partition/region/account and ProfileId substituted from the caller's session and the request; the profile's ProfileMapping and Version are identical before and after.

Actual (emulator): no error is raised. The call returns a 200 agent stream. Replay output:
  AssertionError: the call was authorized instead of refused: (['ProgressEvent', 'TextMessageEvent', 'EndOfOutputEvent'], {'FinalResponseMessage': "Profile '<profile-name>' is at version 0, holding 1 mapping file(s). I can record this change against that DRAFT and stamp it as the profile's latest update. Send a 'confirmation_response' message naming one of the options to decide.", 'Options': ['Yes, record this change on the DRAFT', 'No, leave the DRAFT unchanged'], 'ConversationId': '<uuid>'})
  at check_healthlake_agent_turn_needs_update_profile_with_agent_action.py line 137 -> _denial(lambda: _turn(reader, profile_id)), line 25.
(The profile name and ConversationId above are per-run values, not requirements; the divergence is the absence of any AccessDeniedException/403.)

Smithy support: UpdateProfileWithAgent models AccessDeniedException with errorKind "client" and httpError 403.

## Steps to Reproduce
1. Boot the emulator and create a data transformation profile: healthlake.create_data_transformation_profile(SourceFormat="CCDA", ProfileName=<name>, Source={"ProfileMapping": {"ProfileMapping": {"Resources/Observation.vm": '{"resourceType": "Observation"}'}}}) -> ProfileId.
2. Create an IAM role trusted by the account root whose only inline policy allows Action "healthlake:GetDataTransformationProfile" on Resource "*".
3. sts.assume_role on that role with RoleSessionName "profile-reader" and build a healthlake client from the returned temporary credentials.
4. Confirm the grant is live: reader.get_data_transformation_profile(ProfileId=<ProfileId>) succeeds and echoes the ProfileId.
5. Call reader.update_profile_with_agent(ProfileId=<ProfileId>, InputMessage={"Body": "List the FHIR resource types this mapping emits.", "Type": "normal"}) and iterate AgentResponse.
   Expected: ClientError, HTTP 403, Code "AccessDeniedException", Message per the template above; profile ProfileMapping/Version unchanged.
   Observed: HTTP 200 and a full event stream ['ProgressEvent', 'TextMessageEvent', 'EndOfOutputEvent'] with a new ConversationId; no error raised.
Replay: run_behavioral_suite -> healthlake.agent-turn-needs-update-profile-with-agent-action.
