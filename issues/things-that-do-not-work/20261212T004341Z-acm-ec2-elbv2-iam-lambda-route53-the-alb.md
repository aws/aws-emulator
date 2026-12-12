Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header
Issue-Key: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header|_https_get#31|PublishedUrlRejected|with socket.create_connection(ctx.endpoint_host(published_host, 443), timeout=15) as raw:
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: a0e925e9bbac0dae5db8de7947cf0a4e0ae898c6

# acm__ec2__elbv2__iam__lambda__route53: the ALB's DNSName is published as an unserved "<name>-<id>.<region>.elb.localhost:<port>" authority, so the HTTPS listener on the issued certificate is never reachable

> _Note: this issue was identified against the code base at commit `a0e925e9bbac0dae5db8de7947cf0a4e0ae898c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoadBalancer

## Description
Cause 1 of 1: the load balancer's published endpoint host is not a host the emulator serves, and it carries a port, so no HTTPS request against the load balancer ever happens and the listener's header-gated answers cannot be observed.
AWS: Smithy (ELBv2 LoadBalancer.DNSName, String) — "The public DNS name of the load balancer". DNSName is a BARE host name with NO port, of the shape <lb-name>-<id>.<region>.elb.amazonaws.com, that resolves to the load balancer's nodes; the HTTPS listener created by CreateListener terminates TLS on that host with the ACM certificate bound to it and then applies its rules (here: a fixed 200 for a request carrying the secret header, the listener's fixed default refusal otherwise). Recorded behavior only for the fixed-response bodies, which are the listener configuration the check installs.
Emulator: DNSName is published as <lb-name>-<id>.<region>.elb.localhost:<port> — an authority (host plus port) whose host the emulator does not serve; it answers only on its own host/loopback address. The check is refused before any connection is attempted: "simparity.published.PublishedUrlRejected: endpoint_host was given <name>-<id>.us-west-2.elb.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address". The generated name and the port differ per run; the defect is that the announced host is not one the emulator is reached on and that the value is an authority rather than a host name.
Why: a client that requests an ACM certificate, binds it to an HTTPS listener and then drives traffic at the load balancer's DNS name (directly or through a Route 53 alias) cannot complete a handshake at all, so neither the certificate presented nor any listener rule — secret-header gating, the fixed default refusal, forwarding to an EC2/Lambda target — is exercisable. Every ALB data-plane behavior behind the published name is unreachable.
Fix: the DNSName synthesis in the ELBv2 CreateLoadBalancer handler plus the load-balancer HTTPS data-plane listener publishing — the announced host must be a host the emulator serves, and DNSName must carry no port.
Traces: acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header. Same root cause as the already-open per-suite issue 20261206T204249Z-acm-elbv2-the-alb-s-https-endpoint-host.md (and the sibling cloudwatch/cognito-idp filings it names), none of which carries this check's replay key.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: acm__ec2__elbv2__iam__lambda__route53 0/1 (0%).
Expected: DescribeLoadBalancers returns DNSName as a port-less host name the emulator serves; an HTTPS request to <DNSName>:443 presents the ACM certificate bound to the listener and returns the listener's fixed 200 when the secret header X-Sim2real-Origin-Token is present and the listener's fixed refusal otherwise.
Actual: the published DNSName is an authority on an unserved host, so the harness refuses it before any socket is opened — "File \"context.py\", line 772, in endpoint_host ... simparity.published.PublishedUrlRejected: endpoint_host was given sim2real-albdom-7aa57689f282-1869478668.us-west-2.elb.localhost:42335 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address". The generated load-balancer name, id and port in that line are per-run values; the requirement is the shape and the servedness of the host.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. acm.request_certificate for a domain and drive it to ISSUED (or ImportCertificate).
3. elbv2.create_load_balancer (internet-facing ALB over two subnets), elbv2.create_target_group, elbv2.create_listener on port 443 with the issued certificate and a fixed-response default action, then elbv2.create_rule gating a fixed 200 on the header X-Sim2real-Origin-Token.
4. elbv2.describe_load_balancers and read DNSName: it is "<name>-<id>.<region>.elb.localhost:<port>" — a host the emulator does not serve, plus a port AWS never includes.
5. Attempt an HTTPS request to that DNS name on 443: the published host cannot be reached (the harness refuses the published endpoint host), so neither the presented certificate nor the header-gated 200 / default refusal can be observed.
6. Re-replay acm__ec2__elbv2__iam__lambda__route53.alb-https-listener-on-an-issued-certificate-gates-a-fixed-200-on-a-secret-header.
