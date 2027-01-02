Issue-Source: trace-sweep-divergence
Issue-Trace: cloudfront-catalog-list-origin-request-policies
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudfront-catalog-list-origin-request-policies cloudfront-catalog-list-cache-policies
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Items.OriginRequestPolicySummary[*]
Issue-Key: cloudfront|ListOriginRequestPolicies|2xx->2xx|$.OriginRequestPolicyList.Quantity
Issue-Key: cloudfront|ListCachePolicies|2xx->2xx|$.CachePolicyList.Items.CachePolicySummary[*]
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 0790260f2b3e8d55d6f4b455b53d6266ca08134c

# CloudFront managed policy catalog is incomplete and misdescribes a managed cache policy

> _Note: this issue was identified against the code base at commit `0790260f2b3e8d55d6f4b455b53d6266ca08134c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListOriginRequestPolicies

## Description
Two causes, one shared fault: the emulator seeds CloudFront's AWS-managed policy catalogs from a hand-maintained table that does not match the catalog AWS serves - one managed origin request policy is missing from it entirely, and one managed cache policy carries the wrong Comment. Managed policies are a fixed, account-independent part of the CloudFront API surface (their ids, names and comments are the same in every account), so they are a requirement and not a per-run value.

No open issue carries these replay keys (the replay reports no owner and no stub for either cluster); the neighbouring open cloudfront issues cover create-time validation, edge reachability and published host names, not the managed catalogs. Smithy does not model the catalog's contents, so both causes are grounded in recorded behavior plus the modeled list shapes.

Cause 1 of 2: ListOriginRequestPolicies omits the managed policy `Managed-HostHeaderOnly`, and the reported Quantity is short by one.
AWS: 200 with `OriginRequestPolicyList.Quantity` equal to the number of policies in `Items` (Smithy: OriginRequestPolicyList.Quantity, required, "The total number of origin request policies returned in the response"; Items targets OriginRequestPolicySummaryList), and the managed set includes `Managed-HostHeaderOnly` (id bf0718e1-ba1e-49d1-88b1-f726733018ae, Type `managed`, Comment "Policy for an origin to forward the Host header only", HeadersConfig HeaderBehavior `whitelist` with the single header `host`, CookiesConfig `none`, QueryStringsConfig `none`) - recorded behavior, reproduced identically in the fixture's recording of the unfiltered list.
Emulator: returns Quantity 7 and an Items list with eight-th summary absent; the `Managed-HostHeaderOnly` entry is missing at index 7, and every other managed entry matches.
Why: a client that resolves a managed origin request policy by name or id before referencing it from a cache behaviour (the documented way to attach Managed-HostHeaderOnly) finds no such policy and cannot build the distribution; a client that pages the catalog by Quantity also reads a count that disagrees with AWS.
Fix: the cloudfront managed origin-request-policy catalog seeded into service state (add the missing managed entry; Quantity is then derived correctly from Items).
Traces: cloudfront-catalog-list-origin-request-policies#task#1.

Cause 2 of 2: ListCachePolicies returns the wrong Comment for the managed cache policy `UseOriginCacheControlHeaders-QueryStrings`.
AWS: 200 whose summary for that managed policy (id 4cc15a8a-d715-48a4-82b8-cc0b614638fe) carries the Comment "Policy for origins that return Cache-Control headers and serve different content based on values present in the query string." - recorded behavior; the remainder of the entry (Name, TTLs, ParametersInCacheKeyAndForwardedToOrigin) matches the emulator already.
Emulator: serves the same id and name with the Comment "Policy for origins that return Cache-Control headers. Query strings are included in the cache key.", so the catalog entry at index 14 diverges on that member alone.
Why: the Comment is the human-readable description clients and consoles display and that catalog-diffing tooling asserts on to confirm it resolved the intended managed policy; a different sentence makes the emulator's catalog non-identical to AWS's for an object whose contents are fixed and globally identical.
Fix: the cloudfront managed cache-policy catalog seeded into service state (correct the Comment text for UseOriginCacheControlHeaders-QueryStrings).
Traces: cloudfront-catalog-list-cache-policies#task#1.

The managed ids and comment strings quoted above are AWS-global constants rather than per-run values, which is why they are stated literally here; the LastModifiedTime the fixtures carry (1970-01-01T00:00:00Z) already matches and is not part of either cause.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health 200; 1942 steps, 1883 passed, score 97.0%). Two unowned mismatch clusters (no stub_path, no owned_by), both expected_status 200 == actual_status 200:
1. ListOriginRequestPolicies - cloudfront-catalog-list-origin-request-policies#task#1: `$.OriginRequestPolicyList.Quantity` value_mismatch (expected '8', got '7') and `$.OriginRequestPolicyList.Items.OriginRequestPolicySummary[7]` missing - expected {'Type': 'managed', 'OriginRequestPolicy': {'Id': 'bf0718e1-ba1e-49d1-88b1-f726733018ae', 'LastModifiedTime': '1970-01-01T00:00:00Z', 'OriginRequestPolicyConfig': {'Comment': 'Policy for an origin to forward the Host header only', 'Name': 'Managed-HostHeaderOnly', 'HeadersConfig': {'HeaderBehavior': 'whitelist', 'Headers': {'Quantity': '1', 'Items': {'Name': 'host'}}}, 'CookiesConfig': {'CookieBehavior': 'none'}, 'QueryStringsConfig': {'QueryStringBehavior': 'none'}}}}, got None.
2. ListCachePolicies - cloudfront-catalog-list-cache-policies#task#1: `$.CachePolicyList.Items.CachePolicySummary[14]` differs on one member only - expected CachePolicyConfig.Comment 'Policy for origins that return Cache-Control headers and serve different content based on values present in the query string.', got 'Policy for origins that return Cache-Control headers. Query strings are included in the cache key.' for the same Id '4cc15a8a-d715-48a4-82b8-cc0b614638fe' / Name 'UseOriginCacheControlHeaders-QueryStrings' (reported as a missing+extra pair on that index).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cloudfront-catalog-list-origin-request-policies, step task#1 - GET /2020-05-31/origin-request-policy and read OriginRequestPolicyList.Quantity and Items: Quantity is 7 and there is no summary for the managed policy Managed-HostHeaderOnly (id bf0718e1-ba1e-49d1-88b1-f726733018ae).
3. cloudfront-catalog-list-cache-policies#task#1 - GET /2020-05-31/cache-policy and read the summary for id 4cc15a8a-d715-48a4-82b8-cc0b614638fe (Name UseOriginCacheControlHeaders-QueryStrings): its CachePolicyConfig.Comment is not the sentence AWS serves for that managed policy.
4. Both catalogs are otherwise identical to the recordings, so the divergence is exactly the missing managed entry (plus its effect on Quantity) and the one wrong Comment.
