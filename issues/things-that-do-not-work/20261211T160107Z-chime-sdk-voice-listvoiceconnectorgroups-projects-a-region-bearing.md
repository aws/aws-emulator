Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|ListVoiceConnectorGroups|2xx->2xx|$.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-c1cb337f"].VoiceConnectorGroupArn
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f

# chime-sdk-voice ListVoiceConnectorGroups projects a Region-bearing Voice Connector group ARN

> _Note: this issue was identified against the code base at commit `d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVoiceConnectorGroups

## Description
Cause 1 of 1: the Voice Connector group ARN reported by the LIST projection carries a Region field.

AWS: Smithy: ListVoiceConnectorGroups is GET /voice-connector-groups with modelled success 200 and output VoiceConnectorGroups: VoiceConnectorGroupList (member VoiceConnectorGroup), NextToken: String. VoiceConnectorGroup$VoiceConnectorGroupArn is only a NonEmptyString, so the ARN's internal form is not constrained by the model and is recorded behavior only. The recording shows every projection of a group reporting an ARN whose REGION field is EMPTY: arn:aws<partition-suffix>:chime::<account-id>:vcg/<VoiceConnectorGroupId>. That is consistent with the shape's own documentation, which states a group may contain Voice Connectors from different AWS Regions, so a group is not pinned to one Region; a per-Region Voice Connector ARN (resource type vc/<id>) does carry its Region, a group ARN (vcg/<id>) does not. Fixed text of the ARN is the arn:<partition>:chime:: prefix and the :vcg/ resource-type segment; the account id and the group id are values taken from the caller's account and the emulator's state.

Emulator: ListVoiceConnectorGroups answers 200 but reports the group with a populated Region field — six non-empty ARN fields where AWS has an empty one — i.e. arn:aws:chime:<region>:<account-id>:vcg/<group-id> instead of arn:aws:chime::<account-id>:vcg/<group-id>. The listed entry is produced from the same stored group record as the single-resource reads, so the wrong ARN is minted once at record-construction time (the group record's ARN derivation uses the service's default Region) and surfaces on this list route too.

Why: a client that parses or matches a group ARN — IAM resource matching, a tagging call keyed on the listed ARN, cross-Region fallback tooling, or an equality check against an ARN the client assembled itself from account id plus group id — fails against the emulator, and the ARN wrongly asserts that the group lives in a single Region. Because this is the LIST route, discovery flows (enumerate groups, then act on each ARN) are broken even when the caller never issues a Get.

Fix: the group record's ARN derivation in the service's state module (the record constructor shared by every projection), so the vcg resource type is minted with an empty Region while the vc resource type keeps its Region. No change is needed in the ListVoiceConnectorGroups handler's pagination or filtering.

Related but NOT covering this: the open issue "chime-sdk-voice Voice Connector group writes mint a Region-bearing ARN and mishandle CallDistributionType" (20261209T160008Z-chime-sdk-voice-voice-connector-group-writes-mint.md) describes the same ARN fault, but its replay keys cover only CreateVoiceConnectorGroup, GetVoiceConnectorGroup and UpdateVoiceConnectorGroup; the ListVoiceConnectorGroups step below is owned by no open issue and is exercised by no existing fix gate.

## Evidence
chime-sdk-voice-voice-connector-group-member-lifecycle#task#5 [mismatch, expected 200 / actual 200, affected_count 1]
  operation: ListVoiceConnectorGroups (GET /voice-connector-groups)
  detail: $.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-<suffix>"].VoiceConnectorGroupArn: value_mismatch
    expected 'arn:aws:chime::000000000000:vcg/1618cab408c3ae9a54afa'
    got      'arn:aws:chime:us-east-1:000000000000:vcg/1618cab408c3ae9a54afa'
  The account id, the Region token and the group id above are this run's values; the requirement is the EMPTY Region field between 'chime:' and ':<account-id>', with the account id and group id taken from the request context and the emulator's state.
  Status, headers and every other member of the listed group matched; the ARN member is the sole divergence.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Fixture chime-sdk-voice-voice-connector-group-member-lifecycle: CreateVoiceConnector, then CreateVoiceConnectorGroup, then GET /voice-connector-groups (step task#5).
3. In the 200 answer, locate the entry whose Name is the group just created and read its VoiceConnectorGroupArn.
4. AWS reports arn:aws:chime::<account-id>:vcg/<group-id> (empty Region field). The emulator reports arn:aws:chime:<region>:<account-id>:vcg/<group-id>, so the listed ARN does not round-trip against an ARN a client builds from account id plus group id.
