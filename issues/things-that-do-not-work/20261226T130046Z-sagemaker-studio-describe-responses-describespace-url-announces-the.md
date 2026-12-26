Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-space-describe-list-delete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-space-describe-list-delete sagemaker-space-settings-update sagemaker-studio-user-profile-create-describe-delete
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeSpace|2xx->2xx|$.Url
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings.AutoMountHomeEFS
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 0079a210a6ff887d5e76383198c3d86f7062f4df

# sagemaker Studio describe responses: DescribeSpace Url announces the emulator's own loopback host and DescribeUserProfile drops AutoMountHomeEFS

> _Note: this issue was identified against the code base at commit `0079a210a6ff887d5e76383198c3d86f7062f4df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSpace

## Description
Two net-new causes in the SageMaker Studio resource-describe path: a Space's Url is published on an address the emulator is not reached on, and a User Profile's UserSettings loses the AutoMountHomeEFS member it was created with. Both are response-projection defects on 200 responses (no status or error code involved).

Cause 1 of 2: DescribeSpace returns a Url pointing at the emulator's own loopback host/port instead of a Studio URL on the address the client reached.
AWS: Smithy: DescribeSpaceResponse.Url targets String1024 (@length min 0, max 1024); the member doc states "Returns the URL of the space. If the space is created with Amazon Web Services IAM Identity Center ... users can navigate to the URL after appending the respective redirect parameter for the application type to be federated" (e.g. &redirect=JupyterLab). Real SageMaker returns a Studio URL whose host is the domain's Studio host for the region (the per-domain studio host, not a caller-supplied or loopback address); the fixture does not assert the literal string (expected '<shaped-not-asserted>'), so the requirement exercised here is that the host in Url be the address the API is actually served on and reachable at.
Emulator: DescribeSpace answers 200 with Url = 'https://localhost:38385/_aws/sagemaker/domain/<domain-id>/studio/space/<space-name>' — a hard-coded loopback host and a port other than the data listener the replay reached the emulator on (:44113 in this run). The replay flags the field as a value mismatch on every DescribeSpace that returns a Url.
Why: a client that follows the Url to open the space dials a host/port nothing is listening on, so the space is unreachable even though the describe succeeded; any code that parses the host (to derive the domain or region, or to decide whether the URL is a Studio URL) also reads a value that is not a Studio URL at all. The exact host and port are environment-specific and are not themselves the requirement — the requirement is that it be the announced, reachable serving address with the documented Studio path/redirect shape.
Fix: the DescribeSpace handler's Url derivation in the SageMaker crate (the response projection that builds the space URL) must build it from the address the request arrived on / the service's announced endpoint rather than a fixed loopback host and port, and keep the documented '<...>/space/<SpaceName>' path so '&redirect=JupyterLab' etc. can be appended.
Traces: sagemaker-space-describe-list-delete#task#9; also sagemaker-space-settings-update#task#9, sagemaker-space-settings-update#task#12, sagemaker-space-settings-update#task#14 (same cluster).

Cause 2 of 2: DescribeUserProfile omits UserSettings.AutoMountHomeEFS, which the user profile was created with.
AWS: Smithy: UserSettings.AutoMountHomeEFS targets the AutoMountHomeEFS enum with values Enabled | Disabled | DefaultAsDomain; its doc states "Indicates whether auto-mounting of an EFS volume is supported for the user profile. The DefaultAsDomain value is only supported for user profiles." AWS echoes the setting supplied at CreateUserProfile/UpdateUserProfile back in DescribeUserProfile.UserSettings, so a profile created with AutoMountHomeEFS=DefaultAsDomain describes with that value.
Emulator: DescribeUserProfile answers 200 but $.UserSettings.AutoMountHomeEFS is absent (expected 'DefaultAsDomain', got None) — the member is dropped rather than set to another enum value.
Why: a client cannot read back the EFS auto-mount setting it configured; read-modify-write flows (describe, mutate one field, update) silently drop the setting, and any check that the profile uses the domain default sees an unset member instead of DefaultAsDomain.
Fix: the user-profile state and the UserSettings projection in the SageMaker crate — persist AutoMountHomeEFS on create/update and serialize it in the DescribeUserProfile (and List/Describe domain default-user-settings) response.
Traces: sagemaker-studio-user-profile-create-describe-delete#task#7.

## Evidence
Cause 1 — fixture sagemaker-space-describe-list-delete, step task#9, DescribeSpace, expected 200 / actual 200:
  $.Url: value_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:38385/_aws/sagemaker/domain/d-9c14fe55845d/studio/space/sim2real-probe-sagemaker-sp-5967076e')
  Cluster members: sagemaker-space-describe-list-delete#task#9, sagemaker-space-settings-update#task#9, sagemaker-space-settings-update#task#12, sagemaker-space-settings-update#task#14 (affected_count 4). The host 'localhost:38385' is not the listener the replay reached (the emulator's data listener accepted on :44113).

Cause 2 — fixture sagemaker-studio-user-profile-create-describe-delete, step task#7, DescribeUserProfile, expected 200 / actual 200:
  $.UserSettings.AutoMountHomeEFS: missing (expected 'DefaultAsDomain', got None)

Neither divergence carries a stub_path and neither is owned by an open issue (owned_by is empty for both); no open issue in issues/things-that-do-not-work/ covers SageMaker Studio space URLs or user-profile UserSettings round-tripping (the similarly named 'opensearchmemory ... CreateSpace/GetSpace' issue is a different service and resource).

## Steps to Reproduce
Cause 1:
1. Replay fixture sagemaker-space-describe-list-delete against the emulator and stop at step task#9 (CreateDomain + CreateSpace, then DescribeSpace on the new space).
2. Read $.Url in the DescribeSpace 200 response: it is 'https://localhost:<other-port>/_aws/sagemaker/domain/<domain-id>/studio/space/<space-name>', naming a host/port other than the one the request was sent to.
3. The same mismatch reproduces at sagemaker-space-settings-update#task#9, #task#12 and #task#14.

Cause 2:
1. Replay fixture sagemaker-studio-user-profile-create-describe-delete and stop at step task#7 (CreateUserProfile with UserSettings.AutoMountHomeEFS=DefaultAsDomain, then DescribeUserProfile).
2. Read $.UserSettings in the DescribeUserProfile 200 response: AutoMountHomeEFS is absent instead of being echoed as 'DefaultAsDomain'.
