Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticbeanstalk.check-dns-availability-semantics elasticbeanstalk.check-dns-availability-prefix-legality-and-purity elasticbeanstalk.e2e-compose-multi-tier-application-environments
Issue-Shape-Id: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Key: elasticbeanstalk.check-dns-availability-semantics|run#7|AssertionError|assert fqdn.startswith(head) and len(fqdn) > len(head), (
Issue-Key: elasticbeanstalk.check-dns-availability-prefix-legality-and-purity|_assert_cname_takes#6|AssertionError|assert isinstance(cname, str) and cname.startswith(head) and len(cname) > len(head), (
Issue-Key: elasticbeanstalk.e2e-compose-multi-tier-application-environments|run#30|AssertionError|assert composed == {}, (
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: a48a87d1922481b4893e3b1a953db17347267036

# elasticbeanstalk: CheckDNSAvailability publishes FullyQualifiedCNAME as host:port/path, and ComposeEnvironments composes environments AWS does not create (2 causes)

> _Note: this issue was identified against the code base at commit `a48a87d1922481b4893e3b1a953db17347267036`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CheckDNSAvailability, ComposeEnvironments

## Description
This issue carries 2 net-new root causes, both in the elasticbeanstalk emulator. BOTH causes must be closed before submitting.

Cause 1 of 2: CheckDNSAvailability serializes FullyQualifiedCNAME as a dialled authority plus an internal routing path instead of a DNS name.
AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/smithy-model/com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice.json): operation CheckDNSAvailability, input CheckDNSAvailabilityMessage{CNAMEPrefix -> DNSCnamePrefix, @required, @length 4..63}, output CheckDNSAvailabilityResultMessage{Available -> CnameAvailability (boolean), FullyQualifiedCNAME -> DNSCname @length 1..255}; no modeled errors. The model documents FullyQualifiedCNAME as the fully qualified CNAME that will be reserved when CreateEnvironment is called with the provided prefix, i.e. the member is a DNS host name. Recorded behavior: for a free prefix the call answers HTTP 200 with Available=true and FullyQualifiedCNAME composed as <CNAMEPrefix>.<region>.elasticbeanstalk.com — the fixed text is the dot separators and the literal '.elasticbeanstalk.com' suffix; the variable parts are the CNAMEPrefix copied verbatim from the request (leftmost DNS label) and the region the call was signed for (second label). The particular prefix/region of any one run are per-run values and are not the requirement; the DNS-name SHAPE is. The value must contain no ':' and no '/'.
Emulator: status is right (HTTP 200, Available=true) but the member is an addressable URL fragment: '127.0.0.1:39081/_aws/elasticbeanstalk/us-west-2/sim2real-behav-eb-dns-dbe23d6e0a21' (and '127.0.0.1:34559/_aws/elasticbeanstalk/us-west-2/sim2real-behav-eb-dns-40d96ab4097f' in the second check) where AWS returns '<prefix>.us-west-2.elasticbeanstalk.com'. It carries a port, carries path segments, and places the requested prefix as the LAST path segment instead of the leftmost DNS label. The host and port digits are per-environment and are not the finding — the composition is: no value this builder can produce can ever satisfy the member's contract.
Why: FullyQualifiedCNAME is consumed as a DNS target. A client writes it into a Route 53 / external-DNS CNAME record, a certificate SAN or an ingress host; a port and slashes make that record invalid. Clients that pre-flight a prefix with CheckDNSAvailability and then compare the answer against the CNAME the environment later publishes (or against their own <prefix>.<region>.elasticbeanstalk.com) never match, so blue/green and DNS-cutover flows cannot confirm which host name they are about to reserve; code that splits the value on '.' to recover the prefix or region gets the wrong labels.
Fix: the CheckDNSAvailability handler's response serializer must compose FullyQualifiedCNAME from the request's CNAMEPrefix and the request's region as a DNS name (prefix label, region label, elasticbeanstalk.com suffix) instead of reusing the emulator's data-plane endpoint builder that emits the dialled host:port plus the internal /_aws/<service>/<region>/<name> routing path. The same helper appears to back the environment CNAME/EndpointURL publishing paths, so verify both. Failing checks: elasticbeanstalk.check-dns-availability-semantics, elasticbeanstalk.check-dns-availability-prefix-legality-and-purity (the latter aborts on this assertion before it reaches its illegal-prefix cases, so its legality rules are still unverified and must be re-replayed after the fix).
Already-open neighbour that does NOT carry these check ids: 20261211T024544Z-elasticbeanstalk-checkdnsavailability-returns-fullyqualifiedcname-as-a-host-port.md describes the same composition but is keyed to the WIRE corpus (fixture elasticbeanstalk-dns-availability-and-environment-discovery#task#2) and carries no behavioral check id, so these two behavioral checks have no replay key until now; 20261208T134727Z-elasticbeanstalk-checkdnsavailability-reports-a-cname-prefix-that-a.md is about the Available boolean for a prefix still held after SwapEnvironmentCNAMEs, not the FORM of the value for a genuinely free prefix.

Cause 2 of 2: ComposeEnvironments composes and reports environments for a doc-conformant two-tier env.yaml manifest set where AWS returns an empty Environments list and creates nothing.
AWS: Smithy: operation ComposeEnvironments, input ComposeEnvironmentsMessage{ApplicationName @length 1..100, GroupName @length 1..19, VersionLabels}, output EnvironmentDescriptionsMessage{Environments, NextToken}; modeled errors InsufficientPrivilegesException (403), TooManyEnvironmentsException (400). Recorded behavior only for the outcome: on the current solution stacks AWS accepts the call with HTTP 200 and an EMPTY Environments list and creates NEITHER environment — composition is withdrawn for this manifest set — while plain CreateEnvironment on the same solution stack and the same IAM prerequisites reaches Ready (the check runs that as its positive control, and it passes). DescribeEnvironments for the manifests' requested names subsequently finds nothing.
Emulator: the same call answers 200 with two EnvironmentDescriptions, {'front-<group>': 'front-<group>', 'worker-<group>': 'worker-<group>'} keyed VersionLabel -> EnvironmentName, i.e. one composed environment per requested version label, and creates that state. Fixed text of the assertion: 'ComposeEnvironments reported environments for a doc-conformant two-tier manifest set'; the names are per-run values derived from the request's version labels and GroupName.
Why: a client sees a multi-tier compose succeed with running components that do not exist on AWS. Teardown, quota accounting and link wiring built on the returned EnvironmentNames operate on resources real AWS never created, and a client that correctly branches on 'Environments == []' to fall back to CreateEnvironment per tier never takes that branch against the emulator, so the fallback path is never exercised and the two targets diverge permanently.
Fix: the ComposeEnvironments handler (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice/src/ops/compose_environments.rs) and the environment state it writes — for a manifest set of this shape the response must carry an empty Environments list and no environment may be created or become visible to DescribeEnvironments. Failing check: elasticbeanstalk.e2e-compose-multi-tier-application-environments.
Note on prior work: the open issue 20261207T190048Z-elasticbeanstalk-composeenvironments-is-a-successful-no-op-it.md asserts the OPPOSITE present-tense behavior (an always-empty 200 that writes nothing) and does not carry this check id, so it does not cover this; and the resolved issues 20261204T093617Z-elasticbeanstalk-elastic-beanstalk-composeenvironments-creates-and-reports-environments-but.md, 20261130T025739Z, 20261123T222354Z and 20261117T021143Z each claimed to fix exactly this over-creation. The behavior is observed again on this checkout, so whichever change landed last re-enabled composition for this manifest set; the fix must satisfy both directions at once rather than flipping between them.

Traces: the three failing behavioral checks named per cause above.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 178/192 passed (92.7%), 12 mismatched, 2 errored, 0 skipped, bootstrap_signal=false. elasticbeanstalk 170/177 (7 failed); of all 14 failures, 11 are marked OWNED by an existing open issue and were skipped. These 3 are the ones carried by no open issue.

Cause 1 (2 checks):
[mismatch] elasticbeanstalk.check-dns-availability-semantics
  File "check_elasticbeanstalk_check_dns_availability_semantics.py", line 24, in run
    assert fqdn.startswith(head) and len(fqdn) > len(head)
  AssertionError: FullyQualifiedCNAME must be <prefix>.<region>.<service domain>; expected it to start with 'sim2real-behav-eb-dns-40d96ab4097f.us-west-2.' and carry a domain, got '127.0.0.1:34559/_aws/elasticbeanstalk/us-west-2/sim2real-behav-eb-dns-40d96ab4097f'
[mismatch] elasticbeanstalk.check-dns-availability-prefix-legality-and-purity
  File "check_elasticbeanstalk_check_dns_availability_prefix_legality_and_purity.py", line 47 -> line 26 in _assert_cname_takes
  AssertionError: FullyQualifiedCNAME: expected a CNAME starting with 'sim2real-behav-eb-dns-dbe23d6e0a21.us-west-2.' followed by a domain, got '127.0.0.1:39081/_aws/elasticbeanstalk/us-west-2/sim2real-behav-eb-dns-dbe23d6e0a21'
Expected (AWS): HTTP 200, Available=true, FullyQualifiedCNAME=<CNAMEPrefix>.<region>.elasticbeanstalk.com (no ':', no '/', prefix as leftmost label, region as second label).
Actual (emulator): HTTP 200, Available=true, FullyQualifiedCNAME=<dialled host>:<port>/_aws/elasticbeanstalk/<region>/<CNAMEPrefix>.
The host 127.0.0.1 and the ports 34559/39081 and the generated prefixes are per-run values and are NOT the requirement.

Cause 2 (1 check):
[mismatch] elasticbeanstalk.e2e-compose-multi-tier-application-environments
  File "check_elasticbeanstalk_e2e_compose_multi_tier_application_environments.py", line 108, in run
    assert composed == {}
  AssertionError: ComposeEnvironments reported environments for a doc-conformant two-tier manifest set ({'front-s2ra5b7bbcc': 'front-s2ra5b7bbcc', 'worker-s2ra5b7bbcc': 'worker-s2ra5b7bbcc'}) -- if this stack's ComposeEnvironments support has been restored, this check's contract (asserting the withdrawal) is stale ...
The check's positive control (plain CreateEnvironment on the same solution stack, same instance profile and service role) reached Ready before this assertion, so the account/stack is healthy and the divergence is ComposeEnvironments' manifest path specifically.
Expected (AWS): HTTP 200 with Environments=[] and no environment created; DescribeEnvironments for the manifests' names returns [].
Actual (emulator): HTTP 200 with one EnvironmentDescription per requested VersionLabel and the corresponding environments created.

## Steps to Reproduce
Boot the emulator built from this checkout and point an AWS client at it (region us-west-2).

Cause 1:
1. eb.check_dns_availability(CNAMEPrefix=P) for any prefix of length 4..63 that no environment holds.
2. Observe HTTP 200, Available=true, FullyQualifiedCNAME='<emulator-host>:<port>/_aws/elasticbeanstalk/us-west-2/<P>'. Expected '<P>.us-west-2.elasticbeanstalk.com'.
3. Assert the shape, not a literal: the value contains no ':' and no '/', starts with '<P>.', the next label is the signed region, and it ends with '.elasticbeanstalk.com'. Call it twice and confirm the value is stable (the query reserves nothing).
4. Re-replay elasticbeanstalk.check-dns-availability-semantics and elasticbeanstalk.check-dns-availability-prefix-legality-and-purity (the second then proceeds to its illegal-prefix cases: a leading hyphen, a trailing hyphen and an underscore must be refused with InvalidParameterValue or reported unavailable, and a 64-character prefix with ValidationError — none may answer Available=true).

Cause 2:
1. eb.create_application(ApplicationName=A); bucket = eb.create_storage_location()['S3Bucket']; pick a solution stack from eb.list_available_solution_stacks().
2. Upload two source bundles whose env.yaml manifests declare EnvironmentName 'front+' / 'worker+', the WebServer/Standard and Worker/SQS-HTTP tiers, that solution stack and option settings, and create an application version for each (labels 'front-<group>', 'worker-<group>').
3. Positive control: eb.create_environment on the same solution stack and IAM setup reaches Ready.
4. eb.compose_environments(ApplicationName=A, GroupName=<group>, VersionLabels=['front-<group>','worker-<group>']).
   Emulator: 200 with two EnvironmentDescriptions (VersionLabel -> EnvironmentName 'front-<group>'/'worker-<group>') and the environments exist. Expected: 200 with Environments=[] and eb.describe_environments(ApplicationName=A, EnvironmentNames=['front-<group>','worker-<group>'], IncludeDeleted=False) returning [].
5. Re-replay elasticbeanstalk.e2e-compose-multi-tier-application-environments, and re-replay the checks listed in 20261207T190048Z (the always-empty-no-op issue) to confirm the fix does not merely flip composition off wholesale.
