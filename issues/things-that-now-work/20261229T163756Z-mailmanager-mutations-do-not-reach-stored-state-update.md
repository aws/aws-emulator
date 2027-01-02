Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-traffic-policy-update-replaces-statements
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-traffic-policy-update-replaces-statements mailmanager-traffic-policy-update-changes-only-the-members-it-names mailmanager-rule-set-update-replaces-rules-and-keeps-omitted-ones mailmanager-rule-set-ip-operator-enum mailmanager-ingress-point-read-reflects-create-members mailmanager-public-auth-ingress-point-tls-policy-is-fixed
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|GetTrafficPolicy|2xx->2xx|$.DefaultAction
Issue-Key: mailmanager|GetTrafficPolicy|2xx->2xx|$.MaxMessageSizeBytes
Issue-Key: mailmanager|GetTrafficPolicy|2xx->2xx|$.PolicyStatements[*]
Issue-Key: mailmanager|GetTrafficPolicy|2xx->2xx|$.PolicyStatements[*].Action
Issue-Key: mailmanager|GetTrafficPolicy|2xx->2xx|$.PolicyStatements[*].Conditions[*].IpExpression.Operator
Issue-Key: mailmanager|GetRuleSet|2xx->2xx|$.RuleSetName
Issue-Key: mailmanager|GetRuleSet|2xx->2xx|$.Rules[*]
Issue-Key: mailmanager|GetRuleSet|2xx->2xx|$.Rules[*].Conditions[*].IpExpression.Operator
Issue-Key: mailmanager|GetIngressPoint|4xx->2xx|$
Issue-Key: mailmanager|GetIngressPoint|4xx->2xx|$.Message
Issue-Key: mailmanager|GetIngressPoint|4xx->2xx|$.__type
Issue-Key: mailmanager|GetIngressPoint|4xx->2xx|status
Issue-Key: mailmanager|GetIngressPoint|2xx->2xx|$.IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion
Issue-Key: mailmanager|GetIngressPoint|2xx->2xx|$.IngressPointName
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: e94606dc946d6fb803e5904f2ab98121e895f6f7

# mailmanager mutations do not reach stored state: Update* ignores the members it names and DeleteIngressPoint never removes the endpoint

> _Note: this issue was identified against the code base at commit `e94606dc946d6fb803e5904f2ab98121e895f6f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTrafficPolicy

## Description
A read-after-write against the Mail Manager emulator returns the pre-mutation resource: accepted Update* calls leave stored state untouched, and DeleteIngressPoint never removes the endpoint. Four causes. A fixer must close ALL FOUR before submitting.

Cause 1 of 4: UpdateTrafficPolicy does not apply the members it names.
AWS: UpdateTrafficPolicy is a partial update — each member present in the request replaces the stored value and each omitted member is left alone — and the following GetTrafficPolicy reflects it (Smithy: UpdateTrafficPolicy input carries DefaultAction -> AcceptAction, MaxMessageSizeBytes, PolicyStatements -> PolicyStatementList; GetTrafficPolicy is @readonly and returns the same members). A PolicyStatements list in the request REPLACES the stored list wholesale, including replacing it with an empty list.
Emulator: GetTrafficPolicy after the update still answers the values the create stored — DefaultAction stays at its created value, MaxMessageSizeBytes stays at its created value, and the created PolicyStatements remain where the update replaced them (an element the update removed is still served, and an element the update added is missing).
Why: a client that updates a traffic policy and re-reads it sees its change silently lost; worse, the ingress points bound to that policy keep enforcing the old verdicts, so the data plane disagrees with every API consumer.
Fix: the state write in services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/update_traffic_policy.rs — it must merge the present members into the stored traffic policy (reached via crate::state::service_state) instead of returning 200 without touching it.
Traces: mailmanager-traffic-policy-update-replaces-statements#task#4 (DefaultAction, MaxMessageSizeBytes and the whole statement list stale), mailmanager-traffic-policy-update-changes-only-the-members-it-names#task#4 and #task#6 (DefaultAction stale; a statement the update removed still served).

Cause 2 of 4: UpdateRuleSet does not apply RuleSetName or replace Rules.
AWS: UpdateRuleSet replaces the named members and GetRuleSet reflects them — a Rules list in the request REPLACES the stored list (Smithy: UpdateRuleSet input RuleSetId, RuleSetName -> RuleSetName @pattern ^[a-zA-Z0-9_.-]+$, Rules -> Rules @length max 40; GetRuleSet output Rules is required).
Emulator: GetRuleSet after an accepted UpdateRuleSet still answers the created RuleSetName and the created single rule; the rules the update installed are absent.
Why: rule-set edits are silently dropped, so mail is evaluated against the rules the client believes it replaced.
Fix: the state write in src/ops/update_rule_set.rs.
Traces: mailmanager-rule-set-update-replaces-rules-and-keeps-omitted-ones#task#4 (and #task#6).

Cause 3 of 4: a REFUSED UpdateRuleSet leaves the stored rule different from what the last accepted request named.
AWS: a request refused with ValidationException changes nothing — a subsequent GetRuleSet answers exactly the rule the last accepted call stored (here IpExpression.Operator = CIDR_MATCHES, from com.amazonaws.mailmanager#IpOperator values CIDR_MATCHES, NOT_CIDR_MATCHES).
Emulator: after an UpdateRuleSet refused for an out-of-enum operator, GetRuleSet answers Operator = NOT_CIDR_MATCHES — neither the stored value nor the rejected one.
Why: a client cannot trust that a rejected call was a no-op, and the rule that is actually enforced is one no request ever asked for (an IP condition inverted from CIDR_MATCHES to NOT_CIDR_MATCHES reverses the match on every message).
Hypothesis: the refused update mutates state before validation completes, or the operator enum is mis-mapped on the state round-trip.
Fix: ordering of validation vs. state mutation in src/ops/update_rule_set.rs, and the IpOperator projection in the rule-set state/serializer.
Traces: mailmanager-rule-set-ip-operator-enum#task#5.

Cause 4 of 4: DeleteIngressPoint does not remove the ingress point.
AWS: after DeleteIngressPoint the endpoint stops resolving — GetIngressPoint answers ResourceNotFoundException with `Message` = `Resource <<ingressPointId>> does not exist` (fixed text `Resource <` / `> does not exist`, id from the request), reached within the recorded poll window (Smithy: GetIngressPoint errors include ResourceNotFoundException).
Emulator: GetIngressPoint keeps answering 200 with the full ingress point at Status ACTIVE for the whole poll window (37 attempts, capped at 180s) — the resource is never removed and never transitions out of ACTIVE.
Why: a client that deletes an endpoint and waits for it to disappear waits forever; teardown loops never terminate and names/ids are never released.
Fix: src/ops/delete_ingress_point.rs must remove (or transition) the stored ingress point so the read path stops resolving it.
Traces: mailmanager-ingress-point-read-reflects-create-members#task#6.

Also in this bundle: GetIngressPoint answers the ingress point's created IngressPointName where the recording expects the renamed one, which is the same stale-state defect on the ingress-point update path (mailmanager-public-auth-ingress-point-tls-policy-is-fixed#task#8). Open issue 20261229T143122Z-mailmanager-updateingresspoint-stub.md tracks UpdateIngressPoint as an unimplemented scaffold stub; it carries no replay key for this step, so the step is filed here and should be re-replayed with that fix.

## Evidence
Cause 1 — GetTrafficPolicy after UpdateTrafficPolicy: expected DefaultAction 'ALLOW', actual 'DENY'; expected MaxMessageSizeBytes 2097152, actual 1048576; expected PolicyStatements[0].Action 'DENY' and Conditions[0].IpExpression.Operator 'NOT_CIDR_MATCHES', actual 'ALLOW' / 'CIDR_MATCHES'; expected a second PolicyStatement, actual none. In the partial-update fixture: expected DefaultAction 'ALLOW', actual 'DENY', and a PolicyStatements[0] the update removed is still served.

Cause 2 — GetRuleSet after UpdateRuleSet: expected RuleSetName 'sim2real-probe-mm-rsu2-<suffix>', actual the created 'sim2real-probe-mm-rsu-<suffix>'; expected Rules[0] {'Name': 'drop-listed', Conditions: [StringExpression RECIPIENT EQUALS ...], Actions: [{'Drop': {}}]} and Rules[1] {'Name': 'drop-subject', ...}, actual a single Rules[0] {'Name': 'drop-everything', 'Actions': [{'Drop': {}}]} (the created rule). The names/suffixes are per-run values; the requirement is that the read reflects the accepted update.

Cause 3 — GetRuleSet after a refused UpdateRuleSet: expected Rules[0].Conditions[0].IpExpression.Operator 'CIDR_MATCHES', actual 'NOT_CIDR_MATCHES' (status 200 both sides).

Cause 4 — GetIngressPoint after DeleteIngressPoint: expected 400 {'__type': 'com.amazon.pancetta#ResourceNotFoundException', 'Message': 'Resource <<id>> does not exist'}; actual 200 with the full ingress point (Status 'ACTIVE') after 37 poll attempts / 180s — 'poll: error code None not in [ResourceNotFoundException]'.

Stale ingress-point name — expected IngressPointName 'sim2real-probe-mm-tlsren-<suffix>', actual the created 'sim2real-probe-mm-tlsip-<suffix>'.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore `mailmanager` client at it.
2. Cause 1: create_traffic_policy(DefaultAction='DENY', MaxMessageSizeBytes=1048576, PolicyStatements=[<one statement>]), then update_traffic_policy(TrafficPolicyId=<id>, DefaultAction='ALLOW', MaxMessageSizeBytes=2097152, PolicyStatements=[<two different statements>]), then get_traffic_policy(<id>) — every member still reads back as created.
3. Cause 2: create_rule_set with one rule, update_rule_set(RuleSetId=<id>, RuleSetName=<new name>, Rules=[<two different rules>]), then get_rule_set(<id>).
4. Cause 3: create_rule_set with an IpExpression Operator 'CIDR_MATCHES', send an update_rule_set with Operator 'CIDR_IN' (refused 400), then get_rule_set — the stored operator reads 'NOT_CIDR_MATCHES'.
5. Cause 4: create an ingress point, poll until ACTIVE, delete_ingress_point(<id>), then poll get_ingress_point(<id>) — it keeps answering 200/ACTIVE.
6. Re-replay the fixture steps listed in trace_ids to confirm.
