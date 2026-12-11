Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-osc-dashboards-client-callback-diagnosis
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-osc-dashboards-client-callback-diagnosis cognito-idp-user-pool-domain-prefix-length-bound delete-user-pool-domain-prefix-character-set
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|DescribeUserPoolDomain|2xx->2xx|$.DomainDescription.CloudFrontDistribution
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 8126d7c13dfaaa1d2c62731920e213ae6b6d5364

# cognito-idp DescribeUserPoolDomain publishes a CloudFrontDistribution host the emulator does not serve

> _Note: this issue was identified against the code base at commit `8126d7c13dfaaa1d2c62731920e213ae6b6d5364`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeUserPoolDomain

## Description
Single cause (Cause 1 of 1): DescribeUserPoolDomain returns DomainDescription.CloudFrontDistribution as a fabricated '<token>.cloudfront.net' name that is not an address the emulator answers on, and whose label does not have AWS's CloudFront distribution-domain form.

AWS: DescribeUserPoolDomain returns DomainDescription (Smithy: DescribeUserPoolDomain input Domain -> DomainType @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$; output DomainDescription -> DomainDescriptionType). DomainDescriptionType.CloudFrontDistribution is documented as 'The Amazon CloudFront endpoint that hosts your custom domain.' The model places no pattern on the member, so the exact value is recorded behavior only: AWS returns the real CloudFront distribution domain name that fronts the pool's hosted UI — a label of 13 lowercase alphanumeric characters followed by the fixed suffix '.cloudfront.net' (the recording shows 'dpp0gtxikpq3y.cloudfront.net': 'dpp0gtxikpq3y' is the per-distribution generated label and '.cloudfront.net' is the fixed text). The defining requirement is not the literal label — that is generated per distribution and differs on every run — but that the announced endpoint is the host that actually serves the pool's hosted-UI/OAuth2 endpoints, i.e. a host the serving implementation answers on.

Emulator: the replay reports verdict mismatch on $.DomainDescription.CloudFrontDistribution classified host_not_own — status 200 is correct, but the emulator announced 'd21188ce11a164.cloudfront.net' where the recording has 'dpp0gtxikpq3y.cloudfront.net'. The announced host is neither the recorded CloudFront endpoint nor an address the emulator is reached on, and its label (14 hex-looking characters) is not of the CloudFront distribution-domain form. The same value is served across the whole domain read path: the cluster covers DescribeUserPoolDomain after CreateUserPoolDomain at a prefix-length bound and after domain deletion/recreation with varied prefix character sets.

Why: a client that takes CloudFrontDistribution as the hosted-UI edge — to build a login/logout URL, to point a CNAME or alias record at the distribution, or to probe that the hosted UI is reachable before switching traffic — resolves or dials a name the emulator does not serve and gets nothing back. Because the call still answers 200 with a plausible-looking '.cloudfront.net' string, the failure surfaces only later as an unreachable hosted UI rather than as an error on the API call, so domain-provisioning flows appear to succeed and then dead-end.

Fix: the DescribeUserPoolDomain / CreateUserPoolDomain response projection for DomainDescriptionType.CloudFrontDistribution — the user-pool-domain state that records the distribution endpoint and the serializer that emits it. It must publish an endpoint the emulator actually serves for that pool's hosted UI, and its generated label must have AWS's CloudFront form (13 lowercase alphanumeric characters) ahead of the fixed '.cloudfront.net' suffix, rather than an arbitrary token. Note the open cognito-idp hosted-UI family (20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md, 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md) describes the <domain>.auth.<region>.amazoncognito.com announcement; neither covers DomainDescription.CloudFrontDistribution, and the replay reports this cluster as unowned.

Traces: cognito-idp-osc-dashboards-client-callback-diagnosis#task#7 (representative), cognito-idp-user-pool-domain-prefix-length-bound#task#5, delete-user-pool-domain-prefix-character-set#task#3, delete-user-pool-domain-prefix-character-set#task#5 — all members of the one divergence cluster service=cognito-idp|DescribeUserPoolDomain|status=200->200|keys=$.DomainDescription.CloudFrontDistribution.

## Evidence
Replay cluster service=cognito-idp|DescribeUserPoolDomain|status=200->200|keys=$.DomainDescription.CloudFrontDistribution, verdict mismatch, expected_status 200 / actual_status 200, affected_count 4.

Detail: "$.DomainDescription.CloudFrontDistribution: host_not_own (expected 'dpp0gtxikpq3y.cloudfront.net', got 'd21188ce11a164.cloudfront.net')".

Expected (AWS, per recording + DomainDescriptionType.CloudFrontDistribution doc 'The Amazon CloudFront endpoint that hosts your custom domain.'): a CloudFront distribution domain name of the form <13 lowercase alphanumeric chars>.cloudfront.net that serves the pool's hosted UI; the label is a per-distribution generated value, '.cloudfront.net' is fixed text.

Actual (emulator): 'd21188ce11a164.cloudfront.net' — a host the emulator does not answer on (classified host_not_own), with a 14-character hex-style label that is not of the CloudFront form.

Status (200) and the rest of DomainDescription match; the divergence is confined to the announced endpoint host.

## Steps to Reproduce
1. Replay fixture cognito-idp-osc-dashboards-client-callback-diagnosis against the emulator and stop at step task#7 (DescribeUserPoolDomain, cognito-idp).
2. Read DomainDescription.CloudFrontDistribution from the 200 response.
3. Observe it is 'd21188ce11a164.cloudfront.net'-style: a '.cloudfront.net' name whose label is not AWS's 13-character lowercase-alphanumeric distribution label, and which the emulator does not serve (no hosted-UI endpoint answers on that host).
4. Same observation at cognito-idp-user-pool-domain-prefix-length-bound#task#5 and delete-user-pool-domain-prefix-character-set#task#3 / #task#5, after CreateUserPoolDomain / DeleteUserPoolDomain with varied prefix lengths and character sets.
