Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision
Issue-Key: codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision|_await_alb_body#17|PublishedUrlRejected|url = ctx.endpoint_url(f"http://{dns_name}") + "/"
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# codedeploy__ec2__ecs__elbv2__iam: REOPENS — the blue/green ALB still publishes DNSName as an unserved <name>-<id>.<region>.elb.localhost:<port> authority, so the all-at-once cutover is never observable

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T192812Z-codedeploy-ec2-ecs-elbv2-iam-the-blue-green.md: its fix left the call refused.

Cause 1 of 1: the load balancer used by the ECS blue/green deployment publishes DNSName on a host the emulator does not serve, with a port glued into the authority, so the only externally observable effect of pinning the primary task set to the new revision — which revision's body the load balancer serves — cannot be read. Failing check: codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name resolving to the node addresses, with the listener answering on that host at the listener's Port; after an AllAtOnce blue/green cutover the production listener forwards to the new (PRIMARY) task set, so the body served at DNSName is the new revision's. In an emulator the published authority must be one the emulator is actually reached on.
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port> and the request is refused before being sent: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; the name, id and ports are per-run values.
Why: a deployer cannot confirm a cutover — traffic shifting between task sets is invisible, so a successful promotion and a stalled one are indistinguishable to any client of this emulator.
Fix: the DNSName synthesis in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that name on the listener's Port.
Traces: codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision.

## Evidence
[mismatch] codedeploy__ec2__ecs__elbv2__iam.ecs-all-at-once-blue-green-pins-primary-task-set-to-new-revision
Expected (AWS): after the AllAtOnce deployment succeeds, GET http://<DNSName>/ returns the new revision's body and DescribeTaskSets reports it PRIMARY.
Actual (emulator): simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-xsvc-alb-8c03fbfbd8f5-5067855145.us-west-2.elb.localhost:43289 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:44313/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
The name, id and ports are per-run values; the defect is the unserved .elb.localhost authority with an embedded port.

## Steps to Reproduce
1. ecs: create a cluster, task definitions for the origin and new revisions, and an EXTERNAL-deployment-controller service; elbv2: CreateTargetGroup (blue and green), CreateLoadBalancer(Type=application), CreateListener(HTTP:80).
2. codedeploy: create the application/deployment group (ECSAllAtOnce) and CreateDeployment to shift to the new revision.
3. Read LoadBalancer.DNSName and GET http://<DNSName>/ before and after the cutover. Observed: DNSName is <name>-<id>.<region>.elb.localhost:<port>, an authority the emulator is not reached on, so neither request can be made.
