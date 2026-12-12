Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__elbv2.alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui
Issue-Key: cognito-idp__elbv2.alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui|_https_request#47|PublishedUrlRejected|with socket.create_connection(ctx.endpoint_host(dns_name, 443), timeout=15) as raw:
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 48ae0eed4340d693478e96828da83a59573779de

# cognito-idp__elbv2: the ALB's published DNSName is an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so the authenticate-cognito hosted-UI redirect / deny / open-rule differential is never exercised

> _Note: this issue was identified against the code base at commit `48ae0eed4340d693478e96828da83a59573779de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
One net-new root cause, grounded in the single failing behavioral check of the `cognito-idp__elbv2` suite.

NOTE: open issue 20261206T204249Z-elbv2-3-net-new-causes-createloadbalancer-publishes-dnsname.md (Cause 1) describes the same emulator defect for the `elbv2` suite, and 20261206T204249Z-acm-elbv2-the-alb-s-https-endpoint-host.md, 20261206T204249Z-ec2-elbv2-the-alb-publishes-dnsname-as-an.md, 20261206T204249Z-cloudformation-ecs-elbv2-the-stack-s-alb-publishes.md, 20261206T204249Z-elbv2-lambda-the-alb-publishes-dnsname-as-an.md and 20261128T031516Z-ec2-elbv2-an-internal-scheme-alb-s-406201.md describe neighbouring symptoms — but NONE of them carries the replay key of the check listed below, so the Cognito/ALB authenticate-cognito path is left unverified when those are closed.

Cause 1 of 1: CreateLoadBalancer/DescribeLoadBalancers publish LoadBalancer.DNSName as a host:port authority on a host the emulator does not serve, so the ALB data plane cannot be dialled at all and the whole `authenticate-cognito` listener/rule behaviour behind it is unobservable.

AWS: Smithy (elasticloadbalancingv2 LoadBalancer.DNSName, String) documents it as "The public DNS name of the load balancer" — a bare DNS host name with NO port, of the shape `<lb-name>-<id>.<region>.elb.amazonaws.com` for an Application Load Balancer, which resolves to the load balancer nodes' interface addresses. The listener created by CreateListener (here HTTPS/443) answers on that host, and a client composes `https://<DNSName>:<listener port><path>` — sending its own `Host:`/SNI — to reach the listener. Per AWS's documented authenticate-cognito behaviour (https://docs.aws.amazon.com/elasticloadbalancing/latest/application/listener-authenticate-users.html), that listener then answers an unauthenticated request with HTTP 302 to `https://<user-pool-domain>/oauth2/authorize?...` and an `AWSALBAuthNonce*` cookie, answers 401 when OnUnauthenticatedRequest=deny, and serves the rule's fixed response when the rule has no auth action.

Emulator: the DNSName handed back for the Application Load Balancer is `<lb-name>-<id>.<region>.elb.localhost:<port>` — a host the emulator does not serve, with a port already glued onto what is modelled as a host name. The very first HTTPS request the check makes against it is refused before a byte reaches the emulator: `simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-cipalb-eb5906bfb116-5843746306.us-west-2.elb.localhost:38295 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address`. The generated load-balancer name, id and port differ per run; the defect is the SHAPE — a port-bearing name on a host the emulator announces but is not reached on.

Why: a client that reads DNSName and connects to it cannot reach the load balancer at all, and a client that parses DNSName as a host name receives a value containing a colon and a port. Concretely for this scenario, an ALB fronting a Cognito user pool is unusable: the 302 to the hosted UI (with its derived client_id, response_type=code, redirect_uri built from the incoming Host header, scope and state), the AWSALBAuthNonce cookie, the rejection of a forged `AWSALBAuthSessionCookie-0`, the 401 from OnUnauthenticatedRequest=deny and the un-authenticated pass-through of a rule with no auth action are ALL unreachable, so an application relying on ALB-terminated Cognito sign-in cannot be exercised or validated against the emulator.

Fix: the DNSName synthesis in the ELBv2 CreateLoadBalancer handler (and the value DescribeLoadBalancers serializes from state), plus the ELBv2 data-plane listener publishing — DNSName must be a host name only, with no port, on an address the emulator actually answers on, and the port must come from the listener. The authenticate-cognito action evaluation in the ALB listener/rule data path is only observable once that is fixed.

Traces: cognito-idp__elbv2.alb-authenticate-cognito-redirects-an-unauthenticated-request-to-the-hosted-ui.

## Evidence
Cause 1 — Expected: DescribeLoadBalancers/CreateLoadBalancer return `LoadBalancer.DNSName` as a port-less DNS host name that the emulator serves, so a TLS connection to `https://<DNSName>:443/` with `Host: <cert SAN>` reaches the HTTPS listener and the three verdicts are observable: `GET /open` -> 200 with the fixed-response body; `GET /` -> 302 with `Location: https://<user-pool-domain>/oauth2/authorize?client_id=<app client id>&response_type=code&redirect_uri=<the registered callback built from the request's Host header>&scope=<the configured scope>&state=<opaque>` plus a `Set-Cookie: AWSALBAuthNonce...`; `GET /deny` -> 401 with no AWSALBAuthNonce cookie. (The domain prefix, client id, callback host and state value are request/state-derived; the status codes, the `/oauth2/authorize` path, the parameter names and the cookie-name prefix are the fixed requirements.)

Actual: no request is made at all, because the address the emulator published is not one it is reached on:
```
File "context.py", line 772, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(f"{message}: {problem[1]}", problem[0], value_class(value))
simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-cipalb-eb5906bfb116-5843746306.us-west-2.elb.localhost:38295 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
```
The host label `sim2real-cipalb-eb5906bfb116-5843746306`, the port `38295` and the region label are per-run values filling the template `<lb-name>-<id>.<region>.elb.localhost:<port>`; the divergence is that the name (a) carries a `:<port>` where AWS's DNSName is a bare host and (b) names a host the emulator does not answer on.

The check reaches this before any assertion on the Cognito side: CreateUserPool, CreateUserPoolDomain (polled to ACTIVE), CreateUserPoolClient, CreateListener(HTTPS/443) and both CreateRule calls succeed, and DescribeRules correctly echoes UserPoolArn / UserPoolClientId / UserPoolDomain / OnUnauthenticatedRequest=deny. The load balancer also reaches State.Code `active`. Only the data-plane dial at the published DNSName is impossible.

## Steps to Reproduce
1. ACM ImportCertificate for a self-signed leaf covering `<host>.example.com`; poll DescribeCertificate to Status ISSUED.
2. EC2: create a VPC with a public subnet in each of two AZs and a security group open on 443.
3. ELBv2 CreateLoadBalancer (Type=application, Scheme=internet-facing, the two subnets, that security group). Read `LoadBalancers[0].DNSName`.
4. Cognito: CreateUserPool, CreateUserPoolDomain (poll DescribeUserPoolDomain to ACTIVE), CreateUserPoolClient with GenerateSecret, AllowedOAuthFlows=[code], AllowedOAuthScopes=[openid,email], CallbackURLs=[https://<host>.example.com/oauth2/idpresponse].
5. ELBv2 CreateListener (Protocol=HTTPS, Port=443, the imported certificate) with DefaultActions = [authenticate-cognito(OnUnauthenticatedRequest=authenticate) order 1, fixed-response 200 order 2]; CreateRule priority 1 path `/deny*` with authenticate-cognito(OnUnauthenticatedRequest=deny)+fixed-response; CreateRule priority 2 path `/open*` with fixed-response only.
6. Poll DescribeLoadBalancers until State.Code == `active`.
7. Open a TLS connection to the DNSName from step 3 on port 443 with SNI/Host `<host>.example.com` and GET `/open`, `/`, `/` with a forged `AWSALBAuthSessionCookie-0`, and `/deny`.
8. Observe that step 7 cannot be performed: DNSName is `<name>-<id>.<region>.elb.localhost:<port>` — an authority (not a host name) whose host the emulator does not serve — so every dial is refused and none of the 200 / 302 / 401 authenticate-cognito verdicts is reachable.
