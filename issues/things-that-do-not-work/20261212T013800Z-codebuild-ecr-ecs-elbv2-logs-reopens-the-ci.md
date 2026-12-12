Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|_http_get#2|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|_http_get#2|PublishedUrlRejected|_url, _route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 6c89bbfd8fa874435011185b95de2d8a5e5db661

# codebuild__ecr__ecs__elbv2__logs: REOPENS — the CI/CD chain's ALB still announces an unserved <name>-<id>.<region>.elb.localhost:<port> DNSName, so the deployed image's body is never served

> _Note: this issue was identified against the code base at commit `6c89bbfd8fa874435011185b95de2d8a5e5db661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
REOPENS 20261206T172155Z-codebuild-ecr-ecs-elbv2-logs-the-ci-cd.md: its fix left the call refused.

Cause 1 of 1: the ALB fronting the CodeBuild→ECR→ECS rollout publishes DNSName on a host the emulator does not serve, with a port glued into the authority, so neither the roll-forward (the body tracks the latest built image) nor the rollback negative control (old bytes still served after an unhealthy build) can be observed. Failing checks: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#LoadBalancer member DNSName — "The public DNS name of the load balancer." A port-less DNS host name resolving to the load balancer's node addresses; the listener answers on that host at the listener's Port and forwards to the healthy registered targets, so the body served there is the body of the currently deployed task revision. In an emulator the published authority must be one the emulator is actually reached on.
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port>, and the request is refused before it is sent: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<name>-<id>.us-west-2.elb.localhost:<port>/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<emulator port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. The refusal sentence is fixed text; the generated name, id and ports are per-run values.
Why: a deployment pipeline cannot verify what it shipped — the only externally observable result of a build+deploy (the bytes the load balancer serves) is unreachable, so both a successful roll-forward and a refused unhealthy rollout look identical to a client.
Fix: the DNSName synthesis in the CreateLoadBalancer handler and the elbv2 data-plane listener binding that must serve that name on the listener's Port.
Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

## Evidence
[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
Actual: simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-xsvc-lb-8a1e82d5b9f6-1651030893.us-west-2.elb.localhost:45773/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:34605/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Actual: same refusal for http://sim2real-xsvc-lb-a067afce5076-1941153064.us-west-2.elb.localhost:37963/
Expected (AWS): GET http://<DNSName>/ returns the body baked into the image the latest successful build produced (and, after a failed rollout, the previous image's body).
Names, ids and ports are per-run values; the defect is the unserved .elb.localhost authority with an embedded port.

## Steps to Reproduce
1. ecr.CreateRepository; codebuild.StartBuild to build and push an image whose container serves a build-specific marker body.
2. ecs: register a task definition on that image and create a Fargate service behind elbv2 (CreateTargetGroup TargetType=ip, CreateLoadBalancer Type=application, CreateListener HTTP:80 forward).
3. Read LoadBalancer.DNSName and GET http://<DNSName>/ . Observed: DNSName is <name>-<id>.<region>.elb.localhost:<port>, an authority the emulator is not reached on, so the chain's only observable output cannot be read.
4. Intended continuation: build a second image, update the service, and assert the served body tracks it; then roll out an unhealthy image and assert the previous body is still served.
