Issue-Source: trace-sweep-divergence
Issue-Trace: route53-change-guardrail-occlusion-enable-disable
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53-change-guardrail-occlusion-enable-disable route53-get-dnssec-private-zone
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|ChangeResourceRecordSets|4xx->2xx|$.ErrorResponse
Issue-Key: route53|ChangeResourceRecordSets|4xx->2xx|status
Issue-Key: route53|UpdateHostedZoneFeatures|4xx->2xx|$.ErrorResponse
Issue-Key: route53|UpdateHostedZoneFeatures|4xx->2xx|status
Issue-Key: route53|ChangeResourceRecordSets|2xx->4xx|$.ChangeResourceRecordSetsResponse
Issue-Key: route53|ChangeResourceRecordSets|2xx->4xx|status
Issue-Key: route53|GetDNSSEC|4xx->2xx|$.ErrorResponse
Issue-Key: route53|GetDNSSEC|4xx->2xx|status
Issue-Commit: d6f3b8e29e297cfec5604a0b816ffdda9584a2cf

# route53 change guardrails and feature gating are never enforced

> _Note: this issue was identified against the code base at commit `d6f3b8e29e297cfec5604a0b816ffdda9584a2cf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangeResourceRecordSets

## Description
The emulator treats a zone's Change Guardrails and its feature tier as decoration: a record-set change an armed guardrail must refuse is accepted, an UpdateHostedZoneFeatures request that asks for a feature the zone's tier does not offer is accepted, a change that AWS accepts once the guardrail is disabled is refused, and GetDNSSEC answers a private hosted zone that AWS refuses outright. 4 net-new causes, all in service route53.

Cause 1 of 4: ChangeResourceRecordSets accepts a change the NS_OCCLUSION_CHECK guardrail must refuse.
AWS: Smithy: ChangeResourceRecordSets (POST /2013-04-01/hostedzone/{HostedZoneId}/rrset) models InvalidChangeBatch (400), whose doc says it "contains a list of messages that might contain one or more error messages. Each error message indicates one error in the change batch"; NS_OCCLUSION_CHECK is a value of ChangeGuardrailName. The recording shows AWS refusing a batch that creates an NS delegation occluding an existing record (and the occluded record itself) with status 400 and Error{Type=Sender, Code=InvalidChangeBatch, Message="[<per-RRSet message>, <per-RRSet message>]"}. Each per-RRSet message has the fixed frame "RRSet with DNS name <name>, type <type>. NS_OCCLUSION_CHECK: " followed by the guardrail's fixed explanation — for the NS record, that it "cannot be created because it would occlude existing record '<name>' (<type>). This record would become unreachable as queries would be delegated to the new nameservers. Verify intended records to keep exist in the delegation target zone and delete the records in this change batch or opt out once you are sure it is safe."; for the occluded record, that it "cannot be created because it would be occluded by the NS delegation at '<name>'. Records below an NS delegation are served by the delegated nameservers, not this hosted zone. Create the records in the child zone or remove the parent NS in the same batch if safe." The variable parts are the record names and types from the submitted batch; the whole list is wrapped in square brackets.
Emulator: answers 200 with a ChangeResourceRecordSetsResponse and no error (`status: expected 400, got 200`, `$.ErrorResponse: missing`), and the occluding records enter the zone (which is why GetHostedZone later reports 4 record sets instead of 2).
Why: the guardrail exists to stop a change that silently blackholes a name. A client is told the change succeeded, so it believes the records it just wrote are being served when AWS would have refused them; the resulting zone is unreachable for the occluded name and the client has no signal to roll back.
Fix: ChangeResourceRecordSets' change-batch validation must evaluate the zone's armed guardrails (starting with NS_OCCLUSION_CHECK) before applying the batch, and raise InvalidChangeBatch carrying one message per offending RRSet in AWS's bracketed list form.
Traces: route53-change-guardrail-occlusion-enable-disable#task#8.

Cause 2 of 4: UpdateHostedZoneFeatures accepts a guardrail the zone's tier does not offer.
AWS: Smithy: UpdateHostedZoneFeatures (POST /2013-04-01/hostedzone/{HostedZoneId}/features) takes ChangeGuardrails/EnableAcceleratedRecovery/EnablePublicDNSFallback and models InvalidInput (400); HostedZoneTier enumerates STANDARD and ADVANCED. The recording shows AWS refusing the request with status 400 and Error{Type=Sender, Code=InvalidInput, Message="Feature <FEATURE_NAME> is not available for tier <TIER>"} — fixed text "Feature " / " is not available for tier ", with the guardrail name (a ChangeGuardrailName value) and the zone's tier as the variable parts.
Emulator: answers 200 with an empty success body (`status: expected 400, got 200`, `$.ErrorResponse: missing`).
Why: the client believes it has armed a guardrail its zone cannot have. It then builds changes on the assumption that the guardrail will catch mistakes, and it never learns that the zone must be upgraded to ADVANCED; against real AWS the same code path fails at this call.
Fix: the UpdateHostedZoneFeatures handler must gate each requested feature on the zone's HostedZoneTier and raise InvalidInput with AWS's sentence for a feature outside the tier.
Traces: route53-change-guardrail-occlusion-enable-disable#task#9 (cluster also covers task#10).

Cause 3 of 4: ChangeResourceRecordSets refuses a change AWS accepts once the guardrail is disabled.
AWS: Smithy: same operation, success 200 returning required `ChangeInfo` -> ChangeInfo{Id, Status, SubmittedAt}; the recording shows status 200 with ChangeInfo.Status = PENDING for the batch submitted after the occlusion guardrail was turned off.
Emulator: answers 400 and no ChangeResourceRecordSetsResponse at all.
Why: this is the other half of the guardrail being decoupled from behavior — the emulator's accept/refuse decision is inverted with respect to the zone's configuration, so a client that legitimately opts out of the guardrail to make a deliberate delegation change cannot make it at all. Combined with cause 1, no client can rely on the guardrail either way.
Fix: the same change-batch validation path — the decision must be driven by the zone's current guardrail state, so a disabled guardrail must not block the batch.
Traces: route53-change-guardrail-occlusion-enable-disable#task#13.

Cause 4 of 4: GetDNSSEC answers 200 for a private hosted zone AWS refuses.
AWS: Smithy: GetDNSSEC (GET /2013-04-01/hostedzone/{HostedZoneId}/dnssec) models InvalidArgument (400, doc "Parameter name is not valid."), InvalidInput (400) and NoSuchHostedZone (404). The recording shows AWS refusing the call on a zone created with a VPC association (a private zone) with status 400 and Error{Type=Sender, Code=InvalidArgument, Message="Operation is unsupported for private hosted zones."} — the message is fixed text with no variable part.
Emulator: answers 200 with a GetDNSSECResponse.
Why: DNSSEC does not exist for a private zone, so a client is handed a DNSSEC status and key-signing-key list for a zone that can never be signed. Code that enumerates zones and signs the ones reporting a DNSSEC status will attempt to sign private zones, and the per-zone branch that should skip them on InvalidArgument never runs.
Fix: the GetDNSSEC handler must check the zone's private/VPC-associated flag after resolving it and raise InvalidArgument with AWS's sentence before serving any DNSSEC state.
Traces: route53-get-dnssec-private-zone#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (80 fixtures, 566 steps, 496 passed, 69 mismatched, score 87.6%). All 4 bundled clusters are verdict=mismatch on route53 and all four diverge on HTTP status:

1) route53-change-guardrail-occlusion-enable-disable#task#8 (ChangeResourceRecordSets): status: expected 400, got 200; $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidChangeBatch', 'Message': "[RRSet with DNS name delegated.<zone>., type NS. NS_OCCLUSION_CHECK: The NS record at 'delegated.<zone>.' cannot be created because it would occlude existing record 'host.delegated.<zone>.' (A). This record would become unreachable as queries would be delegated to the new nameservers. Verify intended records to keep exist in the delegation target zone and delete the records in this change batch or opt out once you are sure it is safe., RRSet with DNS name host.delegated.<zone>., type A. NS_OCCLUSION_CHECK: The A record 'host.delegated.<zone>.' cannot be created because it would be occluded by the NS delegation at 'delegated.<zone>.'. Records below an NS delegation are served by the delegated nameservers, not this hosted zone. Create the records in the child zone or remove the parent NS in the same batch if safe.]"}, 'RequestId': '<shaped-not-asserted>'}, got None).
2) route53-change-guardrail-occlusion-enable-disable#task#9 (UpdateHostedZoneFeatures, cluster also covers task#10): status: expected 400, got 200; $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidInput', 'Message': 'Feature ALIAS_TARGET_CHECK is not available for tier STANDARD'}, 'RequestId': '<shaped-not-asserted>'}, got None).
3) route53-change-guardrail-occlusion-enable-disable#task#13 (ChangeResourceRecordSets): status: expected 200, got 400; $.ChangeResourceRecordSetsResponse: missing (expected {'ChangeInfo': {'Id': '<shaped-not-asserted>', 'Status': 'PENDING', 'SubmittedAt': '<shaped-not-asserted>'}}, got None).
4) route53-get-dnssec-private-zone#task#3 (GetDNSSEC): status: expected 400, got 200; $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidArgument', 'Message': 'Operation is unsupported for private hosted zones.'}, 'RequestId': '<shaped-not-asserted>'}, got None).

Model evidence: ChangeResourceRecordSets errors = InvalidChangeBatch(400), InvalidInput(400), NoSuchHealthCheck(404), NoSuchHostedZone(404), PriorRequestNotComplete(400), success 200 with required ChangeInfo; InvalidChangeBatch carries both `messages` (list) and `message`; UpdateHostedZoneFeatures errors = InvalidInput(400), LimitsExceeded(400), NoSuchHostedZone(404), PriorRequestNotComplete(400), success 200 with an empty output; GetDNSSEC errors = InvalidArgument(400), InvalidInput(400), NoSuchHostedZone(404); ChangeGuardrailName includes NS_OCCLUSION_CHECK and ALIAS_TARGET_CHECK; HostedZoneTier = STANDARD | ADVANCED.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1, fixture route53-change-guardrail-occlusion-enable-disable.
3. Cause 1: step task#8 — with NS_OCCLUSION_CHECK armed on the zone, POST a ChangeBatch that creates an NS delegation at a name that already has a record below it plus that A record; the emulator answers 200 and stores the records instead of 400 InvalidChangeBatch with one message per offending RRSet.
4. Cause 2: step task#9 (also task#10) — POST /2013-04-01/hostedzone/<id>/features asking for ALIAS_TARGET_CHECK on a STANDARD-tier zone; the emulator answers 200 instead of 400 InvalidInput "Feature <name> is not available for tier <tier>".
5. Cause 3: step task#13 — disable the occlusion guardrail, then submit the same delegation batch; the emulator answers 400 where the recording is 200 with ChangeInfo.Status PENDING.
6. Cause 4: replay fixture route53-get-dnssec-private-zone, step task#3 — GET /2013-04-01/hostedzone/<private zone id>/dnssec; the emulator answers 200 with a DNSSEC body instead of 400 InvalidArgument "Operation is unsupported for private hosted zones.".
