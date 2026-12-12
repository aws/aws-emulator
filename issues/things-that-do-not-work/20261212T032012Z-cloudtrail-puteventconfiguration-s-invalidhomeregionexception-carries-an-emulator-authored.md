Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail.put-event-configuration-outside-home-region-rejected
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail.put-event-configuration-outside-home-region-rejected|run#19|AssertionError|assert got == want, f"PutEventConfiguration from {away} answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 8dfb5e7f54a1f5651900f186a0154384b031db30

# cloudtrail: PutEventConfiguration's InvalidHomeRegionException carries an emulator-authored sentence instead of CloudTrail's wording

> _Note: this issue was identified against the code base at commit `8dfb5e7f54a1f5651900f186a0154384b031db30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEventConfiguration

## Description
One net-new root cause, found by replaying simparity-behavioral-aws-v1 against the emulator built from this checkout (172/192 passed; service heading `### cloudtrail`, 107/112).

Cause 1 of 1: the InvalidHomeRegionException PutEventConfiguration raises for a trail addressed from a Region other than its home Region is worded by the emulator, not by CloudTrail.

AWS: PutEventConfiguration models InvalidHomeRegionException with HTTP 400 (Smithy: PutEventConfiguration errors -> InvalidHomeRegionException, errorKind client, httpError 400, awsQueryError code InvalidHomeRegion) — the error for an operation called on a trail from a Region other than the Region in which the trail was created. Recorded behavior for this error class is HTTP 400, code `InvalidHomeRegionException`, and the single fixed sentence `This operation is not supported in <called-region>. Try the operation again in your home region, <home-region>.` Its FIXED text is `This operation is not supported in `, `. Try the operation again in your home region, ` and the trailing `.`; the only VARIABLE parts are the two Region names — the Region the request was made in (taken from the request's endpoint) and the trail's home Region (taken from emulator state, i.e. the Region the trail was created in). No trail name, and no explanation clause, appears in it. The HTTP status (400) and the error code already match; only the message diverges.

Emulator: the same refusal answers `Trail <trailName> was addressed in <home-region>, but this request was made in <called-region>: event configuration is written in the Region the trail was created in`. That sentence adds the trail name, inverts the order of the two Regions relative to AWS's sentence, and drops the "Try the operation again in your home region, <home-region>." instruction entirely. A sibling branch in the same handler emits a second invented variant for the same error class, `Trail <trailName> was created in <home-region>, not in <called-region>: event configuration is written in the Region the trail was created in`; both branches must render AWS's sentence.

Why: a client, SDK-level test or operator runbook that matches CloudTrail's documented message for this widely asserted refusal sees text AWS never emits, and — more importantly — the caller is never told which Region to retry the call in, which is the only actionable content of AWS's message. Retry logic and operator tooling keyed on that instruction cannot recover from the refusal.

Fix: the PutEventConfiguration handler's InvalidHomeRegionException construction — both the addressed-in-another-Region and the homed-in-another-Region branches — must render the message AWS words for this error class, interpolating the Region the request was made in and the trail's home Region (and nothing else). The status and code are already right, so this is purely the message construction in that handler's trail branch.

Related already-filed work (does NOT cover this): open issue 20261209T163406Z-cloudtrail-geteventconfiguration-omits-an-empty-aggregationconfigurations-and-puteventselectors.md records the same wording defect for PutEventSelectors (its cause 2) and the GetEventConfiguration empty-list omission (its cause 1, which has since been fixed — that is why this check now advances past the read-back to the refusal assertion). Neither of its causes is the PutEventConfiguration handler, and the suite marks this check neither ALREADY FILED nor OWNED.

Traces: cloudtrail.put-event-configuration-outside-home-region-rejected; code: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/put_event_configuration.rs lines 492-516 (the two InvalidHomeRegionException branches of `configure_trail`).

## Evidence
Behavioral suite (simparity-behavioral-aws-v1), heading `### cloudtrail`:

[mismatch] cloudtrail.put-event-configuration-outside-home-region-rejected
  check_cloudtrail_put_event_configuration_outside_home_region_rejected.py line 151:
  AssertionError: PutEventConfiguration from us-east-1 answered
    (400, 'InvalidHomeRegionException', 'Trail sim2real-behav-ct-home-3c96054cc9cb was addressed in us-west-2, but this request was made in us-east-1: event configuration is written in the Region the trail was created in'),
  expected
    (400, 'InvalidHomeRegionException', 'This operation is not supported in us-east-1. Try the operation again in your home region, us-west-2.')

Expected vs actual:
- status 400 — matches.
- Error.Code `InvalidHomeRegionException` — matches.
- Error.Message — diverges. Required template: fixed text `This operation is not supported in ` + <Region the request was made in> + `. Try the operation again in your home region, ` + <trail's home Region> + `.`. The Region names, the trail name and the generated trail suffix in the quoted line are this run's values filling (or wrongly added to) the template, not part of the requirement.

The remainder of the check's assertions around the refusal behaved correctly in this run: the single-Region CreateTrail returned the home-Region ARN with IsMultiRegionTrail=false, GetEventConfiguration on the new trail read AggregationConfigurations == [], and the refused call changed nothing — so the only divergence is the message text of the refusal.

Smithy evidence: PutEventConfiguration errors include InvalidHomeRegionException (client, httpError 400, awsQueryError code InvalidHomeRegion); the model constrains the status and code but not the message, so the message requirement is taken from recorded behavior for this error class.

Emulator source: services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/put_event_configuration.rs lines 494-516 build two distinct hand-written sentences (`TrailForMutation::AddressedInAnotherRegion` and `TrailForMutation::HomedInAnotherRegion`), neither of which is AWS's.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. Run the behavioral suite (simparity-behavioral-aws-v1) and read the `### cloudtrail` section for cloudtrail.put-event-configuration-outside-home-region-rejected.
3. By hand against the emulator, with <home> the trail's Region and <away> any other commercial Region:
   a. Create an S3 bucket in <home> with a CloudTrail delivery policy for the trail ARN.
   b. CreateTrail(Name=<t>, S3BucketName=<b>, IsMultiRegionTrail=false) against <home>.
   c. Call PutEventConfiguration(TrailName=<the trail's home-Region ARN>, AggregationConfigurations=[{"EventCategory":"Data","Templates":["API_ACTIVITY"]}]) against the <away> endpoint.
4. Expect HTTP 400 / InvalidHomeRegionException / `This operation is not supported in <away>. Try the operation again in your home region, <home>.`
   Observe HTTP 400 / InvalidHomeRegionException / `Trail <t> was addressed in <home>, but this request was made in <away>: event configuration is written in the Region the trail was created in`.
5. For the sibling branch, address the same trail by NAME (not ARN) from <away> so the homed-in-another-Region branch is taken; it emits the second invented variant `Trail <t> was created in <home>, not in <away>: ...` where AWS emits the same single sentence as step 4.
