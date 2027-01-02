Issue-Source: trace-sweep-divergence
Issue-Trace: agent-registry-control-publisher-domain-lifecycle
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: agent-registry-control-publisher-domain-lifecycle
Issue-Shape-Id: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Key: agent-registry-control|CreatePublisher|2xx->2xx|$.publisherArn
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Trace-Services: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: b28acdf423f7c12ef57891d6bd16a2ab8bcf3875

# CreatePublisher publisherArn unique suffix is 12 hex characters instead of the 16-hex publisher id

> _Note: this issue was identified against the code base at commit `b28acdf423f7c12ef57891d6bd16a2ab8bcf3875`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePublisher

## Description
One root cause in the agent-registry-control publisher identity layer, grounded in one replayed wire fixture step.

Cause 1 of 1: the per-publisher unique id that terminates publisherArn is generated with the wrong width — 12 lowercase hex characters where AWS emits 16.

AWS: Smithy (services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/smithy-model/com-amazonaws-agentregistrycontrol-agentregistrycontrol.json): CreatePublisher (POST /publishers, success code 201) output member publisherArn targets PublisherIdentifierArn, required, @length min 1 max 2048, @pattern ^arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+$ — a region-less, account-qualified ARN whose resource part names the publisher. The model does not pin the resource part's internal shape, so for that: recorded behavior only. The recording shows the resource part is the fixed literal segments `publisher/domain/`, then the request's domain, then `/`, then a per-publisher unique id of EXACTLY 16 lowercase hex characters ([0-9a-f]{16}) — i.e. arn:aws:agent-registry::<12-digit account>:publisher/domain/<domain>/<16 lowercase hex>. The account id, the domain and the id itself are values taken from the request and from state; the segment literals and the id's 16-hex width are the fixed part of the template. The same 16-hex form is independently recorded by the open behavioral issue 20261216T210738Z-agent-registry-control-publisher-surface-unvalidated-domain-malformed.md (its Cause 2 expects ^arn:aws[a-z-]*:agent-registry::<account>:publisher/domain/<domain>/[0-9a-f]{16}$).

Emulator: the prefix and domain segments are now correct, but the terminating id is only 12 lowercase hex characters, so publisherArn is one segment short of AWS's id width on every CreatePublisher success. Replay of agent-registry-control-publisher-domain-lifecycle step task#1 returned HTTP 201 (correct) with $.publisherArn = arn:aws:agent-registry::000000000000:publisher/domain/<domain>/<12 lowercase hex> where the recording has .../<16 lowercase hex>. No other field of the 201 body diverged, and no status or error code diverged.

Why: publisherArn is the publisher's resource identity — it is the httpLabel input of GetPublisher (GET /publishers/{publisherArn}) and the resource half of IAM policy statements and CloudFormation physical ids. A client, policy, or fixture that matches publisher ARNs against AWS's documented/recorded id width (a [0-9a-f]{16} terminal segment, or any fixed-width resource-id regex derived from it) fails to match every ARN this emulator mints, so authorization matching and ARN-shaped parsers reject valid-looking publishers. It also shrinks the id space by four hex digits, raising collision probability between publishers created for the same domain after delete/recreate.

Fix: the publisher id generator used when the CreatePublisher handler constructs the ARN (the publisher state/identity layer that mints the unique suffix) — it must emit 16 lowercase hex characters, and whatever GetPublisher/ListPublishers echo back must reuse the stored value rather than re-deriving a shorter one. This is the same component the open behavioral issue above names, but that issue's Cause 2 describes an ARN with NO publisher/domain/ prefix and NO hex suffix at all, a state the emulator has since moved past; it does not cover the suffix WIDTH, and this wire step is not carried by its replay keys (the replay reports no owning issue for it).

Traces: agent-registry-control-publisher-domain-lifecycle#task#1 (CreatePublisher, HTTP 201, $.publisherArn value_mismatch).

## Evidence
Replay of fixture agent-registry-control-publisher-domain-lifecycle, step task#1 (operation CreatePublisher, service agent-registry-control):
- verdict: mismatch; expected_status 200-class 201, actual_status 201 (status matches).
- detail: $.publisherArn: value_mismatch (expected 'arn:aws:agent-registry::000000000000:publisher/domain/sim2real-probe-arc-pub-ad0fd9cb.example.com/19093a432be92373', got 'arn:aws:agent-registry::000000000000:publisher/domain/sim2real-probe-arc-pub-ad0fd9cb.example.com/0313b08abf70').
- Reading the two as a template rather than as literals: the fixed text 'arn:aws:agent-registry::', the account id, ':publisher/domain/', the request's domain and the '/' separator all agree; only the terminal unique id differs, and it differs in WIDTH — recorded 19093a432be92373 is 16 lowercase hex characters, emulated 0313b08abf70 is 12. The id's VALUE is per-run state and is not a requirement; its 16-hex form is.
- Affected cluster members: agent-registry-control-publisher-domain-lifecycle#task#1 (affected_count 1).
- Model backing the fixed part: publisherArn @pattern ^arn:(aws|aws-cn|aws-us-gov):[a-z0-9-]+::[0-9]{12}:[a-zA-Z0-9._/-]+$, @length 1..2048, required.

## Steps to Reproduce
1. git_clone, then replay_wire_corpus (the emulator boots from the checkout and serves agent-registry-control; /__admin/health answers 200).
2. Replay fixture agent-registry-control-publisher-domain-lifecycle; step task#1 is CreatePublisher (POST /publishers) with value={'domain': '<label>.example.com'} and a clientToken.
3. The call returns HTTP 201. Read $.publisherArn from the body.
4. Match it against ^arn:aws[a-z-]*:agent-registry::[0-9]{12}:publisher/domain/<the requested domain>/[0-9a-f]{16}$. It fails: the terminal id segment is 12 lowercase hex characters, not 16. Every other segment matches.
5. Equivalently, count the characters after the final '/': the emulator yields 12 on every CreatePublisher success, independent of the domain or client token, so this reproduces on any CreatePublisher call rather than only on this fixture's values.
