Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry
Issue-Key: events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry|run#32|AssertionError|assert statuses == {by_hours: want, by_days: want}, (
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents com.amazonaws.ssm#AmazonSSM
Issue-Commit: beebc67b926e93b4cd9851d2931dd76bf6aa0ab4

# ssm: an ExpirationNotification parameter policy stays PolicyStatus "Pending" after its action has fired instead of moving to "Finished"

> _Note: this issue was identified against the code base at commit `beebc67b926e93b4cd9851d2931dd76bf6aa0ab4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeParameters

## Description
Cause 1 of 1: the PolicyStatus of an enforced ExpirationNotification parameter policy is never advanced from Pending to Finished.

AWS: Smithy (com-amazonaws-ssm-amazonssm) ParameterInlinePolicy.PolicyStatus documents the status vocabulary explicitly: "Policies report the following statuses: Pending (the policy hasn't been enforced or applied yet), Finished (the policy was applied), Failed (the policy wasn't applied), or InProgress (the policy is being applied now)." So PolicyStatus is a per-policy lifecycle field, not a constant. An Advanced-tier parameter written with an Expiration policy (Attributes.Timestamp in the future) plus an ExpirationNotification policy (Attributes.Before/Unit giving a lead time) has, once the notification lead time is reached and the Parameter Store Policy Action event has been emitted on the default event bus, that ExpirationNotification policy reported as "Finished" by DescribeParameters, while the Expiration policy, whose timestamp has not yet arrived, is still reported "Pending". The parameter itself still exists and still reads back its value, because the notification is only a lead-time warning. This holds for any lead-time unit (the check exercises Unit=Hours and Unit=Days). The event payload itself is recorded behavior only (parameter-name/policy-type/parameter-type/action-status/policy-content on detail-type "Parameter Store Policy Action", source "aws.ssm"), and the emulator already satisfies that part — the check gets past every envelope and detail assertion, including detail["action-status"] == "SUCCESS" and the policy-content round-trip, for both parameters.

Emulator: after the emulator has itself emitted the Parameter Store Policy Action event for both parameters (so it has internally decided the ExpirationNotification policy was enforced and succeeded), DescribeParameters keeps reporting that same policy as PolicyStatus "Pending". Replay output: the policy statuses read back as {'/<base>/days': {'Expiration': 'Pending', 'ExpirationNotification': 'Pending'}, '/<base>/hours': {'Expiration': 'Pending', 'ExpirationNotification': 'Pending'}} where {'ExpirationNotification': 'Finished', 'Expiration': 'Pending'} was expected for each parameter. The check polls for up to two minutes after the event arrives, so this is a status that never transitions, not a slow transition. Expiration staying Pending is correct — only the ExpirationNotification entry is wrong. (The parameter names and the base prefix above are per-run values; the requirement is the status mapping, not those names.)

Why: a client that reads a parameter's Policies to learn which policies have already acted cannot distinguish a notification that has fired from one still waiting. Operational tooling that drives off PolicyStatus — dashboards listing parameters whose expiry warning has already gone out, reconciliation loops that re-send or suppress a notification based on whether it is Finished, and tests that assert a notification was enforced without subscribing to EventBridge — all read the wrong state and either re-act on an already-delivered notification or report that no notification has been sent. Because PolicyStatus is the only API-visible evidence that a policy ran, the emulator's event emission is unobservable through the control plane.

Fix: the SSM parameter-policy enforcement path, in the component that already evaluates ExpirationNotification due-times and publishes the Parameter Store Policy Action event: when a policy's action is enforced, that policy's stored status must be transitioned (Finished on success, Failed when the action could not be applied) in the parameter's persisted policy list, so DescribeParameters' serialization of ParameterInlinePolicy.PolicyStatus reflects it. The read side (DescribeParameters) appears to be faithfully serializing whatever status state holds, so the defect is in the enforcement/state update rather than in the serializer.

Traces: events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry (both the Unit=Hours and the Unit=Days parameter in that one check show it).

## Evidence
Check: events__ssm.expiration-notification-policy-emits-policy-action-event-before-expiry [mismatch]

AssertionError (check_events__ssm_expiration_notification_policy_emits_policy_action_event_before_expiry.py, line 156):
  after the notification the policy statuses were
  {'/sim2real-xsvc-exp-54fcaf2b1531/days':  {'Expiration': 'Pending', 'ExpirationNotification': 'Pending'},
   '/sim2real-xsvc-exp-54fcaf2b1531/hours': {'Expiration': 'Pending', 'ExpirationNotification': 'Pending'}},
  expected {'ExpirationNotification': 'Finished', 'Expiration': 'Pending'} each

Expected (AWS), per parameter, from DescribeParameters -> Parameters[].Policies[]:
  PolicyType=ExpirationNotification -> PolicyStatus="Finished"   (its action has been applied)
  PolicyType=Expiration             -> PolicyStatus="Pending"   (its timestamp is still in the future)

Actual (emulator), per parameter:
  PolicyType=ExpirationNotification -> PolicyStatus="Pending"
  PolicyType=Expiration             -> PolicyStatus="Pending"

The emulator reached this point only by passing the preceding assertions, i.e. it DID put a
"Parameter Store Policy Action" event (source "aws.ssm") on the default bus for BOTH parameters,
with detail.policy-type == "ExpirationNotification", detail.action-status == "SUCCESS",
detail.parameter-type == "String", resources == [parameter ARN], and a policy-content that
round-trips the written policy. So the action fired and only the status field did not move.

No error code or HTTP status is involved: DescribeParameters answers 200 with a wrong member value.
The '/sim2real-xsvc-exp-54fcaf2b1531/...' names are the run's generated parameter names and are not
part of the requirement; the requirement is the PolicyType -> PolicyStatus mapping above.

Model citation: Smithy ParameterInlinePolicy.PolicyStatus doc — "Policies report the following
statuses: Pending (the policy hasn't been enforced or applied yet), Finished (the policy was
applied), Failed (the policy wasn't applied), or InProgress (the policy is being applied now)."

## Steps to Reproduce
1. events.PutRule with an EventPattern matching {"source": ["aws.ssm"], "detail-type": ["Parameter Store Policy Action"], "detail": {"parameter-name": [<the two parameter names below>]}}, State=ENABLED; create an SQS queue, grant events.amazonaws.com sqs:SendMessage on it scoped to the rule ARN, and PutTargets the queue onto the rule.
2. ssm.PutParameter Name="/<base>/hours", Value="lead-time", Type=String, Tier=Advanced, Policies=[{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":<now + 1h + 60s, ISO-8601 Z>}},{"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":"1","Unit":"Hours"}}] — i.e. the notification falls due ~60 s from now.
3. Same again for Name="/<base>/days" with Timestamp=<now + 1d + 60s> and Attributes {"Before":"1","Unit":"Days"}.
4. Poll ReceiveMessage on the queue until a "Parameter Store Policy Action" event has arrived for BOTH parameter names (the emulator does deliver these, with detail.action-status=="SUCCESS").
5. Call ssm.DescribeParameters with ParameterFilters=[{"Key":"Name","Values":["/<base>/hours","/<base>/days"]}] and read Parameters[].Policies[].{PolicyType,PolicyStatus}. Re-poll for up to two minutes.
6. Observe for each parameter: ExpirationNotification -> "Pending" (emulator) where AWS reports "Finished"; Expiration correctly remains "Pending". The parameters still read back Value="lead-time" via GetParameter, which is correct.
