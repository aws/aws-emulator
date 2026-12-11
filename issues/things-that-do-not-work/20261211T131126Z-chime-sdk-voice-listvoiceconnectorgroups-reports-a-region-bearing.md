Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-voice-voice-connector-group-member-lifecycle
Issue-Shape-Id: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Key: chime-sdk-voice|ListVoiceConnectorGroups|2xx->2xx|$.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-c8c91af5"].VoiceConnectorGroupArn
Issue-Finder-Service: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Trace-Services: com.amazonaws.chimesdkvoice#ChimeSDKTelephonyService
Issue-Commit: 86efbbafce1d3a4f48b2d4f4fd14d2c3ce7dbd1a

# chime-sdk-voice ListVoiceConnectorGroups reports a Region-bearing Voice Connector group ARN

> _Note: this issue was identified against the code base at commit `86efbbafce1d3a4f48b2d4f4fd14d2c3ce7dbd1a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListVoiceConnectorGroups

## Description
One root cause on the Voice Connector group LIST projection.

=== Cause 1 of 1: the group ARN returned by ListVoiceConnectorGroups carries a Region ===
AWS: Smithy: ListVoiceConnectorGroups is GET /voice-connector-groups, success 200, output ListVoiceConnectorGroupsResponse { VoiceConnectorGroups: VoiceConnectorGroupList, NextToken }, paginated (MaxResults @range 1..100). Each list element is the same VoiceConnectorGroup shape the single-resource reads return, and VoiceConnectorGroup$VoiceConnectorGroupArn is only NonEmptyString, so the ARN's internal form is recorded behavior only. A Voice Connector GROUP is not pinned to one Region (the shape's documentation states a group may include Voice Connectors from different AWS Regions), so its ARN leaves the Region field EMPTY: arn:aws<partition-suffix>:chime::<account-id>:vcg/<VoiceConnectorGroupId>. In that template 'arn', the partition, the service namespace 'chime', the empty Region field and the 'vcg/' resource-type prefix are fixed text; the account id and the group id are values taken from the caller's account and from the created group. A per-Region Voice Connector (resource type vc/) does carry its Region; a group does not.
Emulator: every element of VoiceConnectorGroups is serialized with a populated Region field, e.g. arn:aws:chime:<region>:<account-id>:vcg/<group-id> -- six non-empty ARN fields where AWS has an empty Region. Status and every other member of the list element match; only the ARN diverges.
Why: a client that matches or parses the group ARN -- an IAM resource match, a tagging/ListTagsForResource call keyed on an ARN discovered by listing, or an equality check against an ARN the client assembled itself from account id + group id -- fails against the emulator, because the ARN discovered via the list does not equal the ARN AWS would mint. The populated Region also wrongly tells the client the group is confined to a single Region, which is the opposite of the resource's documented multi-Region nature.
Fix: the group record's ARN derivation shared by all group projections (the service's state module, where the VoiceConnectorGroup record is constructed and projected to its wire shape), so that the vcg resource type uses the Region-less form while the vc resource type keeps its Region. The ListVoiceConnectorGroups handler itself only re-serializes that stored value, so nothing operation-local needs changing once the derivation is right.
Traces: chime-sdk-voice-voice-connector-group-member-lifecycle#task#5 (ListVoiceConnectorGroups 200).

Related but NOT covering this: the open issue "chime-sdk-voice Voice Connector group writes mint a Region-bearing ARN and mishandle CallDistributionType" (20261209T160008Z-chime-sdk-voice-voice-connector-group-writes-mint.md) describes the same Region-bearing ARN, but its replay keys name only CreateVoiceConnectorGroup, GetVoiceConnectorGroup and UpdateVoiceConnectorGroup; the ListVoiceConnectorGroups step below is exercised by no open issue's fix gate, which is why it is filed here. The two should be closed by the same derivation change, but this step must be replayed to confirm the list projection.

## Evidence
chime-sdk-voice-voice-connector-group-member-lifecycle#task#5 [mismatch, expected 200 / actual 200, affected_count 1]
  detail: $.VoiceConnectorGroups[Name="sim2real-probe-cvcgrp-<suffix>"].VoiceConnectorGroupArn: value_mismatch
    expected 'arn:aws:chime::<account-id>:vcg/<group-id>'   (EMPTY Region field)
    got      'arn:aws:chime:<region>:<account-id>:vcg/<group-id>'   (Region populated)
  Recorded run values for reference: expected 'arn:aws:chime::000000000000:vcg/1618cab408c3ae9a54afa', got 'arn:aws:chime:us-east-1:000000000000:vcg/1618cab408c3ae9a54afa'. The account id, the Region, the group id and the group name are this run's values; the requirement is the EMPTY Region field in the vcg ARN, not those literals.
  Status, VoiceConnectorGroups element count and the element's other members all matched; the ARN is the only diverging field.
  divergence_key: service=chime-sdk-voice|ListVoiceConnectorGroups|status=200->200|keys=$.VoiceConnectorGroups[...].VoiceConnectorGroupArn
  Smithy consulted: ListVoiceConnectorGroups (GET /voice-connector-groups, 200, output VoiceConnectorGroups: VoiceConnectorGroupList, NextToken; MaxResults @range 1..100), VoiceConnectorGroup$VoiceConnectorGroupArn: NonEmptyString.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Fixture chime-sdk-voice-voice-connector-group-member-lifecycle: create a Voice Connector, then CreateVoiceConnectorGroup, then step task#5 -- GET /voice-connector-groups (ListVoiceConnectorGroups).
3. In the 200 answer, find the VoiceConnectorGroups element whose Name is the created group's and read its VoiceConnectorGroupArn.
4. AWS returns arn:aws:chime::<account-id>:vcg/<group-id> with an EMPTY Region field; the emulator returns the same ARN with the Region field populated.
5. Re-replay this fixture step after the fix: the list projection, not just the create/get/update ones, must report the Region-less vcg ARN.
