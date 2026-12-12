Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected
Issue-Shape-Id: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Key: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection|_wait_stack#39|Timeout|time.sleep(interval_s)
Issue-Key: elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected|_poll_until#27|Timeout|time.sleep(interval_s)
Issue-Commit: 5beeb9e2798f3a66e3cdc9b066ca39ad29362816

# elbv2: 2 net-new causes — the CFN rule-update/TG-replace/deletion-protection lifecycle and the listener response-header attributes (Server removal + HSTS injection) both reach no verdict inside the 60 s check budget

> _Note: this issue was identified against the code base at commit `5beeb9e2798f3a66e3cdc9b066ca39ad29362816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyListenerAttributes

## Description
Two elbv2 behavioral checks are killed at the harness's 60 s per-check budget with no step observed. Both checks budget far longer for their own convergence (900 s for a stack operation, 300-420 s for data-plane convergence), so the 60 s kill means the emulator produced no observable progress at all: nothing in the flow returned the state the check waits for, and the check spun in its poll loop until the run budget ended. Neither failure is owned by an open issue in the suite report. They are filed together because they share one service and one shape of outcome, but they are TWO distinct root causes and must both be closed.

Cause 1 of 2: the CloudFormation-driven ELBv2 rule-update / target-group-replacement / deletion-protection lifecycle never reaches its first observable step.
AWS: the stack (VPC + IGW + SG + internet-facing ALB + HTTP listener + two fixed-response rules at priority 10 and 50 + an empty target group as the listener default) reaches CREATE_COMPLETE; DescribeRules reports Priority "10" and "50" as strings; the ALB serves the lower priority number as the winner, so GET http://<DNSName>/a answers 200 with body "v1" and GET http://<DNSName>/unmatched answers 503 from the ALB itself because the default target group has no targets. An in-place rule update keeps the same RuleArn and re-serves the new body; changing a TargetGroup's Name forces replacement, so the new ARN differs, the listener's default action forwards to the new group, the listener ARN is unchanged, and DescribeTargetGroups on the old ARN is refused 400 TargetGroupNotFound with the fixed message "One or more target groups not found" (Smithy: DescribeTargetGroups error TargetGroupNotFoundException, awsQueryError code TargetGroupNotFound, httpError 400). With deletion_protection.enabled=true (Smithy: ModifyLoadBalancerAttributes / DescribeLoadBalancerAttributes), DeleteLoadBalancer is refused with OperationNotPermitted (Smithy: DeleteLoadBalancer error OperationNotPermittedException, awsQueryError code OperationNotPermitted, httpError 400), so the stack delete ends DELETE_FAILED with the Alb resource DELETE_FAILED while the load balancer stays State.Code=active and keeps the attribute; an UpdateStack on that stack is then refused ValidationError whose message is the fixed text "Stack:" + the stack id + " is in DELETE_FAILED state and can not be updated." (the stack id is the only variable part); after clearing the attribute on the resource, the retried delete reaches DELETE_COMPLETE and every owned resource is gone (DescribeLoadBalancers -> LoadBalancerNotFound "One or more load balancers not found", DescribeTargetGroups -> TargetGroupNotFound "One or more target groups not found", DescribeVpcs -> InvalidVpcID.NotFound "The vpc ID '<vpc-id>' does not exist").
Emulator: the check is cut off at 60 s having asserted nothing — no stack status, no rule priority, no served body, no refusal. Hypothesis: the flow stalls either on the stack never leaving *_IN_PROGRESS or on the ALB data plane never answering at the DNSName it publishes (the same unserved-authority family as open issue 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md, which does NOT cover this check).
Why: a client cannot verify in-place rule updates, replacement semantics of a renamed target group, or deletion protection; a deploy pipeline that relies on DELETE_FAILED + OperationNotPermitted to protect a production ALB gets no signal at all, and a tool that waits on stack/data-plane convergence hangs instead of succeeding or being refused.
Fix: the ELBv2 load-balancer/listener/rule state and its data-plane serving path, plus the CloudFormation ELBv2 resource handlers for in-place update, replacement and delete, and the DeleteLoadBalancer handler's deletion_protection.enabled refusal.
Traces: elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection.

Cause 2 of 2: the HTTPS listener's response-header attributes are never observable on the wire.
AWS: a new HTTPS listener's DescribeListenerAttributes reports routing.http.response.server.enabled="true" and routing.http.response.strict_transport_security.header_value="" (Smithy: DescribeListenerAttributes/ModifyListenerAttributes, Attributes list of key/value; errors ListenerNotFoundException -> ListenerNotFound 400 and InvalidConfigurationRequestException -> InvalidConfigurationRequest 400). By default the ALB adds Server: awselb/2.0 to responses it generates and to target responses that carry no Server header, passes a target's own Server header through unchanged, and adds no HSTS header. After ModifyListenerAttributes sets routing.http.response.server.enabled=false and strict_transport_security.header_value to an HSTS value, every response (target-generated and ALB fixed-response alike) carries that exact HSTS value once and carries no ALB-added Server header, while a target's own Server and own HSTS headers still pass through beside it. Restoring both attributes restores the defaults.
Emulator: the check is cut off at 60 s with no leg asserted — not even leg 0, the default-header positive control, which only needs DescribeListenerAttributes plus three HTTPS GETs. Hypothesis: the HTTPS listener never answers at the published load-balancer host, so the leg-0 convergence poll never satisfies its predicate (related in family to open issue 20261116T083232Z-elbv2-2-net-new-causes-the-alb-data.md, which does NOT cover this check or these attributes).
Why: a client that turns off the ALB Server header or mandates HSTS at the load balancer cannot confirm either, and a security control that is configured but not applied silently fails; responses also cannot be distinguished between ALB-generated and target-generated.
Fix: the listener-attributes state (ModifyListenerAttributes/DescribeListenerAttributes) and the ALB response-header mutation in the HTTPS data-plane serving path.
Traces: elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected.

## Evidence
Suite report, service heading `### elbv2`:

#### [mismatch] elbv2.deploy-elbv2-1-rule-update-tg-replace-deletion-protection
Error: Check timed out after 60.0s

#### [mismatch] elbv2.elbv2attr-deep-elbv2-1-server-header-removed-and-hsts-injected
Error: Check timed out after 60.0s

Neither line carries an "ALREADY FILED" or "OWNED by" marker, so both are net-new.

Expected (cause 1): CREATE_COMPLETE; DescribeRules Priority "10"/"50"; GET http://<DNSName>/a -> 200 "v1"; GET http://<DNSName>/unmatched -> 503; after an in-place update the same RuleArn serves "v1b" at priority "5"; after the TargetGroup Name change the old group answers 400 TargetGroupNotFound "One or more target groups not found"; with deletion_protection.enabled=true the delete ends DELETE_FAILED (Alb resource DELETE_FAILED, load balancer still active) and UpdateStack is refused ValidationError "Stack:<stack-id> is in DELETE_FAILED state and can not be updated."; after clearing the attribute the retried delete ends DELETE_COMPLETE.
Actual (cause 1): no step reached; the check is killed at the 60 s budget with nothing asserted.

Expected (cause 2): DescribeListenerAttributes on a fresh HTTPS listener -> routing.http.response.server.enabled="true", routing.http.response.strict_transport_security.header_value=""; defaults leg: /bare -> 200 "TARGET:/bare" with Server: awselb/2.0 and no HSTS, /own -> 200 "TARGET:/own" with the target's own Server and own HSTS, /fixed -> 200 "ALB-FIXED" with Server: awselb/2.0 and no HSTS; after setting server.enabled=false and the HSTS header value: no ALB Server header anywhere, the configured HSTS value present exactly once on every path, the target's own Server/HSTS still passed through; restoring both attributes restores the defaults.
Actual (cause 2): no leg reached; the check is killed at the 60 s budget with nothing asserted.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and run the behavioral suite.
2. Re-replay the two elbv2 checks listed in trace_ids.
3. Cause 1: create the check's CloudFormation stack (own VPC/IGW/SG, internet-facing ALB, HTTP:80 listener with an empty default target group, fixed-response rules "v1" at priority 10 and priority 50 both matching /a); wait for CREATE_COMPLETE, DescribeRules, then GET http://<AlbDns>/a (expect 200 "v1") and http://<AlbDns>/unmatched (expect 503). Then UpdateStack changing only the first rule (priority 10->5, body v1->v1b) and confirm the RuleArn is unchanged; UpdateStack changing the TargetGroup Name and confirm the group is replaced, the listener ARN is unchanged and the old group answers TargetGroupNotFound; UpdateStack enabling deletion protection, DeleteStack and confirm DELETE_FAILED plus the ValidationError refusal of a further UpdateStack; finally ModifyLoadBalancerAttributes deletion_protection.enabled=false and confirm the retried delete reaches DELETE_COMPLETE.
4. Cause 2: import a server certificate, create a Lambda-target group whose handler sets Server/Strict-Transport-Security only on /own, create an ALB with an HTTPS:443 listener forwarding to it plus a priority-10 fixed-response rule on /fixed; read DescribeListenerAttributes (expect server.enabled=true, HSTS value empty); GET /bare, /own and /fixed over TLS at the published host and compare Server/Strict-Transport-Security headers; ModifyListenerAttributes with routing.http.response.server.enabled=false and routing.http.response.strict_transport_security.header_value="max-age=31536000; includeSubDomains; preload", re-probe all three paths, then restore both attributes and re-probe.
