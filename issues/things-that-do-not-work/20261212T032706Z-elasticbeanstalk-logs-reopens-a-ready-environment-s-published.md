Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group
Issue-Key: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group|_routed_request#20|PublishedUrlRejected|target, route = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 8dfb5e7f54a1f5651900f186a0154384b031db30

# elasticbeanstalk__logs: REOPENS — a Ready environment's published EndpointURL/CNAME is still an AWS-shaped elasticbeanstalk.com host the emulator does not serve, so the application is unreachable (1 cause)

> _Note: this issue was identified against the code base at commit `8dfb5e7f54a1f5651900f186a0154384b031db30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEnvironments

## Description
REOPENS 20261205T092653Z-elasticbeanstalk-logs-an-environment-s-published-cname-is.md: its fix left the call refused. That resolved issue carries this exact check's replay key (`elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group|_routed_request#20|PublishedUrlRejected|target, route = ctx.endpoint_route(url)`), and the check fails again on the same step, with the same PublishedUrlRejected on the published environment endpoint. This is not a new defect class — the published endpoint is still not routable to the emulator.

Cause 1 of 1: the environment endpoint identity that Elastic Beanstalk publishes (EnvironmentDescription.EndpointURL, and the CNAME behind it) names a host that is not one of the emulator's own hosts and that the emulator answers nothing on. Every Beanstalk data-plane workflow has to follow that published value to reach the deployed application, so the whole StreamLogs scenario (drive the app over HTTP, then assert its stdout line reaches the derived CloudWatch Logs group) is refused before its first application request.
Failing check ids for this cause: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group.

AWS: Smithy (elasticbeanstalk) EnvironmentDescription.EndpointURL (target EndpointURL) is documented as 'For load-balanced, autoscaling environments, the URL to the LoadBalancer. For single-instance environments, the IP address of the instance.'; EnvironmentDescription.CNAME (target DNSCname, @length 1..255) is 'The URL to the CNAME for this environment'; Status is the EnvironmentStatus enum (Aborting, Launching, LinkingFrom, LinkingTo, Updating, Ready, Terminating, Terminated). The reachability of the published value is recorded behavior only — the model states no transport requirement: on AWS, for a Ready environment an HTTP GET against the published CNAME/EndpointURL reaches the running application and returns its response. The host shape is <cname-prefix>.<token>.<region>.elasticbeanstalk.com, where '.elasticbeanstalk.com' is fixed text and the prefix, the token and the region come from the request and from Beanstalk's own allocation. Against an emulator the same contract holds with the emulator standing in for AWS: the published host must be one the emulator answers on, so that a client resolving and calling it reaches the environment's application.

Emulator: the operations answer 200 and publish a value, but the value cannot be routed to the emulator. The harness refuses it on the check's first data-plane step: `simparity.published.PublishedUrlRejected: endpoint_url was given http://<env-name>.eba-<token>.<region>.elasticbeanstalk.com/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. In that message the rejection sentence is the fixed text; the environment name, the eba- token, the region and the emulator's port are per-run values. So the emulator announced an address other than the one it is reached on: the published endpoint carries AWS's DNS spelling but the emulator neither serves that host nor registers a per-resource listener for it. No Beanstalk error code is involved — the defect is the value the response publishes.

Why: reading CNAME/EndpointURL and calling it is the only published way to reach a Beanstalk application. Against the emulator every such call leaves the emulator entirely (or fails to resolve), so deploying an application and then exercising it is impossible — post-deployment smoke tests, health probes, SwapEnvironmentCNAMEs traffic moves, and any log or metric assertion that must first drive the app over HTTP all break, and they break looking like a DNS/network fault rather than a missing data plane. Note that the resolved families 20261126T073353Z / 20261128T223121Z / 20261125T073514Z pulled the opposite way (CNAME published as an emulator host:port/path instead of a DNS name): the requirement is BOTH — an AWS-shaped DNS name that the emulator also serves. Related OPEN issues that do not carry this check's replay key, named so one fix can be shared: 20261107T192913Z-elasticbeanstalk-elastic-beanstalk-environments-have-no-data-plane-endpointurl.md, 20261202T081434Z-elasticbeanstalk-elastic-beanstalk-environment-endpoint-identity-is-published-as.md, 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md and 20261210T065502Z-elasticbeanstalk-updateenvironment-publishes-cname-and-endpointurl-as-host.md.

Fix: the elasticbeanstalk environment endpoint publication and the listener registration behind it — the CNAME and EndpointURL that CreateEnvironment/DescribeEnvironments/UpdateEnvironment serve must name a host the emulator actually answers on (its own host:port, or an AWS-shaped elasticbeanstalk.com hostname registered as an own host / per-resource listener so it can be routed), and for a Ready environment that endpoint must be served by the environment's running application.

Traces: elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group (PublishedUrlRejected raised by the harness on the published endpoint_url).

## Evidence
Suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 1284/1457 passed (88.1%), 139 mismatched, 34 errored, 0 skipped, bootstrap_signal false. Service heading '### elasticbeanstalk__logs': 0/1 (0%), 1 failed. The report marks this check neither 'ALREADY FILED' nor 'OWNED by' any open issue — the issue that carries its replay key, 20261205T092653Z-elasticbeanstalk-logs-an-environment-s-published-cname-is.md, is RESOLVED.

Failing check, verbatim from the report:
[mismatch] elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group
Error: File "context.py", line 708, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
simparity.published.PublishedUrlRejected: endpoint_url was given http://sim2real-eb-log-env-cd4392b89e80.eba-e69a8952.us-west-2.elasticbeanstalk.com/ (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:41299/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected (AWS): a Ready environment's EnvironmentDescription.CNAME is a DNS name of the form <cname-prefix>.<token>.<region>.elasticbeanstalk.com, EndpointURL names the load balancer (or the single instance), and an HTTP GET to 'http://<CNAME>/' reaches the deployed application and returns its response — here the stdlib app's nonce body, with 'http://<CNAME>/sim2real/log' making the app write 'SIM2REAL-LOG-LINE <nonce>' to stdout, which StreamLogs then delivers to the derived CloudWatch Logs group.

Actual (emulator): the published endpoint is an AWS-shaped elasticbeanstalk.com host that the emulator does not serve and has not registered as one of its own hosts, so the published value cannot be routed to the emulator at all and the check is refused before any application request is made.

Per-run values, not requirements: the environment name 'sim2real-eb-log-env-cd4392b89e80', the 'eba-e69a8952' token, the region in the host, the emulator port 41299 and the application nonce. The requirement is that the published host be one the emulator answers on and that a GET to the published value reach the environment's application.

Smithy consulted (elasticbeanstalk): EnvironmentDescription.EndpointURL ('For load-balanced, autoscaling environments, the URL to the LoadBalancer. For single-instance environments, the IP address of the instance.'), EnvironmentDescription.CNAME (target DNSCname, @length 1..255, 'The URL to the CNAME for this environment'), EnvironmentDescription.Status (EnvironmentStatus enum), plus EnvironmentArn, Health, HealthStatus, Resources, Tier. The reachability of the published endpoint is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay elasticbeanstalk__logs.eb-stream-logs-delivers-the-application-stdout-to-the-derived-log-group; it reproduces as the PublishedUrlRejected quoted in Evidence.
2. elasticbeanstalk CreateApplication, CreateStorageLocation, upload a source bundle for a stdlib HTTP application that serves a nonce on '/' and writes 'SIM2REAL-LOG-LINE <nonce>' to stdout on '/sim2real/log', then CreateApplicationVersion(Process=true) and wait for the version to be PROCESSED.
3. CreateEnvironment with that version and a web-tier solution stack; poll DescribeEnvironments until Status is 'Ready', then read CNAME and EndpointURL.
   -> AWS: CNAME is <cname-prefix>.<token>.<region>.elasticbeanstalk.com and EndpointURL names the reachable load balancer/instance.
   -> Emulator: it publishes http://<env-name>.eba-<token>.<region>.elasticbeanstalk.com/ — AWS-shaped, but not a host the emulator serves.
4. Reach 'http://<published endpoint>/' as a customer of the emulator would (resolve the published host and GET it, or route it through the harness's endpoint_route).
   -> AWS: HTTP 200 with the application's nonce body.
   -> Emulator: the host is not one of the emulator's own hosts, nothing is listening for it, and the request cannot be routed to the emulator; the harness raises PublishedUrlRejected naming the value.
5. GET 'http://<published endpoint>/sim2real/log' to make the application write its stdout line, then (with StreamLogs enabled) poll the derived CloudWatch Logs group for that line.
   -> AWS: the line is delivered to the derived log group.
   -> Emulator: unreachable, so this step never runs.
6. Fix check: DescribeEnvironments/CreateEnvironment must publish a CNAME/EndpointURL the emulator answers on, and a GET to that published value must return the deployed application's response. Re-replay the check id in trace_ids to confirm.
