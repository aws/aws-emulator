Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.update-hosted-zone-features-limits-exceeded-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.update-hosted-zone-features-limits-exceeded-rejected|run#5|AssertionError|assert baseline is None, f"expected a fresh zone to report no status yet, got {baseline!r}"
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 6275964a817ad8ebf1931ca7c44ce63715e571dd

# route53: GetHostedZone reports Features.AcceleratedRecoveryStatus=DISABLED on a brand-new hosted zone, where AWS reports no accelerated-recovery status at all until the feature is configured

> _Note: this issue was identified against the code base at commit `6275964a817ad8ebf1931ca7c44ce63715e571dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetHostedZone

## Description
ONE net-new cause in service route53.

Cause 1 of 1: a hosted zone that was just created with CreateHostedZone (no feature configuration in the request) is read back with GetHostedZone, and the emulator projects a Features structure that already carries an AcceleratedRecoveryStatus of DISABLED. On AWS the accelerated-recovery status is not reported for a zone whose features were never configured: HostedZone.Features either is absent or carries no AcceleratedRecoveryStatus member, and the member only appears once UpdateHostedZoneFeatures has moved the feature through ENABLING/DISABLING into a settled state.
Failing check id: route53.update-hosted-zone-features-limits-exceeded-rejected.

AWS:      Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZone.Features -> HostedZoneFeatures is an OPTIONAL member ('The features configuration for the hosted zone, including accelerated recovery settings and status information'), and HostedZoneFeatures.AcceleratedRecoveryStatus -> AcceleratedRecoveryStatus (enum ENABLING | ENABLE_FAILED | ENABLING_HOSTED_ZONE_LOCKED | ENABLED | DISABLING | DISABLE_FAILED | DISABLED | DISABLING_HOSTED_ZONE_LOCKED) is likewise optional and documented as 'The current status of accelerated recovery for the hosted zone' — the model gives it no default and no initial value, exactly as HostedZone.Config is documented to be omitted when it was not supplied. Recorded behavior: the check's recorded AWS run reads a freshly created zone and finds no AcceleratedRecoveryStatus (the value it compares against is None), i.e. a zone whose accelerated recovery was never configured reports no status for it. The feature is nevertheless implicitly off at that point, which is why UpdateHostedZoneFeatures with EnableAcceleratedRecovery=false on such a zone is refused as redundant (modeled error InvalidInput, HTTP 400; the operation also models LimitsExceeded 400, NoSuchHostedZone 404, PriorRequestNotComplete 400).
Emulator: GetHostedZone on the brand-new zone returns 200 with HostedZone.Features.AcceleratedRecoveryStatus = 'DISABLED'. Replay detail: AssertionError: expected a fresh zone to report no status yet, got 'DISABLED'. The status is therefore synthesized as a constant at zone-creation time rather than being left unset until the feature is configured.
Why:      a client cannot distinguish 'accelerated recovery has never been configured on this zone' from 'accelerated recovery was explicitly disabled', which are different states on AWS and which drive different call paths: from the never-configured state a redundant disable is refused with InvalidInput, and an enable is the first legal transition. Client code that reads the status as a baseline before toggling sees a settled DISABLED, concludes a disable is already in effect, and skips or mis-sequences the UpdateHostedZoneFeatures call; generated clients that branch on Option::None for the member take the wrong branch on every zone. Because the emulator reports the same constant for every zone, the read path can never be used to audit a zone's accelerated-recovery configuration.
Fix:      the hosted-zone Features projection shared by the GetHostedZone handler and the zone feature state initialised by CreateHostedZone: do not initialise an accelerated-recovery status when the create request did not configure the feature, and omit AcceleratedRecoveryStatus (and Features itself when nothing else populates it) from the read projection while that state is unset; populate it only from an actual UpdateHostedZoneFeatures transition.
Related, NOT covering this: several resolved issues describe the same DISABLED-on-a-fresh-zone projection (20261126T121225Z-..., 20261206T015145Z-...-r2, 20261212T174729Z-...-r3, 20261216T081800Z-...-r4, 20261227T164646Z-route53-3-net-new-causes-..., and 20261201T204157Z-route53-hosted-zone-features-projection-...), and they are all marked fixed, so none of them covers this failure — the behavior is back. Note the directly conflicting resolved wire issue 20270101T120006Z-route53-hostedzone-features-projection-omits-acceleratedrecoverystatus-changehistory-and.md, whose Causes 1/2 asked for AcceleratedRecoveryStatus to be ALWAYS present as DISABLED on the create and read paths; whatever reconciles the two must key the member's presence on whether the feature was configured for that zone rather than emitting a constant either way, so that a zone created with no feature configuration reports no status.
Traces:   route53.update-hosted-zone-features-limits-exceeded-rejected (the only failing check this issue is grounded in; it aborts at the baseline read, so the later UpdateHostedZoneFeatures refusal assertions in that check — InvalidInput 'Accelerated recovery is already disabled for this hosted zone' and NoSuchHostedZone 'No hosted zone found with ID: <requested zone id>' — were never exercised and are NOT claimed here, but they will be exercised once the baseline read is correct).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 341/377 checks passed (90.5%), bootstrap_signal=false. Of the 36 failures, 35 are marked OWNED by an open issue; this is the only surviving one.

Failing check: [mismatch] route53.update-hosted-zone-features-limits-exceeded-rejected (GROUP error-semantics, SERVICES [route53]).

Replay detail (from the suite report):
  File "check_route53_update_hosted_zone_features_limits_exceeded_rejected.py", line 32, in run
    assert baseline is None, f"expected a fresh zone to report no status yet, got {baseline!r}"
  AssertionError: expected a fresh zone to report no status yet, got 'DISABLED'

Sequence the check performs:
  1. CreateHostedZone(Name="<generated>.zone-features-test.com", CallerReference=<uuid>) -> zone id.
  2. GetHostedZone(Id=<that zone id>) and read HostedZone.Features.AcceleratedRecoveryStatus.

Expected (recorded AWS): HostedZone.Features carries no AcceleratedRecoveryStatus — the check's helper returns None for a freshly created zone.
Actual (emulator): HTTP 200 with HostedZone.Features.AcceleratedRecoveryStatus = 'DISABLED'.

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): HostedZone { Id required, Name required, CallerReference required, Config (optional, documented as omitted when not supplied), ResourceRecordSetCount, LinkedService, Features (optional) }; HostedZoneFeatures { AcceleratedRecoveryStatus (optional, enum AcceleratedRecoveryStatus), PublicDNSFallbackStatus, ChangeHistory, FailureReasons, ChangeGuardrails @length min 1 }; AcceleratedRecoveryStatus values ENABLING, ENABLE_FAILED, ENABLING_HOSTED_ZONE_LOCKED, ENABLED, DISABLING, DISABLE_FAILED, DISABLED, DISABLING_HOSTED_ZONE_LOCKED — no default and no modeled initial value. UpdateHostedZoneFeatures POST /2013-04-01/hostedzone/{HostedZoneId}/features, input { HostedZoneId required, EnableAcceleratedRecovery, EnablePublicDNSFallback, ChangeGuardrails, DryRun default false }, errors InvalidInput 400, LimitsExceeded 400, NoSuchHostedZone 404, PriorRequestNotComplete 400.

The generated zone name, the CallerReference uuid and the assigned zone id differ on every run and are not part of the requirement; the requirement is that a zone created with no feature configuration reports no AcceleratedRecoveryStatus.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and locate check route53.update-hosted-zone-features-limits-exceeded-rejected under the 'route53' service heading.
3. Or reproduce directly against the emulator with a route53 client:
   a. CreateHostedZone(Name="<any unique name>.zone-features-test.com", CallerReference=<fresh uuid>) — do not pass any feature configuration.
   b. GetHostedZone(Id=<the returned HostedZone.Id>).
4. Inspect HostedZone.Features in the 200 response: it must NOT contain an AcceleratedRecoveryStatus member (the check reads None there). The emulator currently returns AcceleratedRecoveryStatus='DISABLED'.
5. After the fix, re-replay route53.update-hosted-zone-features-limits-exceeded-rejected: it must get past the baseline read and then observe UpdateHostedZoneFeatures(HostedZoneId=<the zone>, EnableAcceleratedRecovery=False) refused with InvalidInput / 'Accelerated recovery is already disabled for this hosted zone', UpdateHostedZoneFeatures against a nonexistent id refused with NoSuchHostedZone / 'No hosted zone found with ID: <the requested id>', and the zone's feature status unchanged after each refusal.
