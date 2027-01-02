Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-container-and-game-server-reads-refused
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-container-and-game-server-reads-refused gamelift-container-group-definition-source-version-and-version-delete gamelift-container-group-definition-image-snapshot gamelift-container-group-definition-vcpu-limit-removal gamelift-container-group-definition-versions
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DescribeContainerGroupDefinition|4xx->4xx|$.Message
Issue-Related: 20270102T072356Z-gamelift-container-group-definition-versions-are-never-created.md
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 7d632ed982cdadc0dbc3381bccabb340da64ffd8

# gamelift container group definition reads diverge: NotFoundException message wording and a fabricated ResolvedImageDigest

> _Note: this issue was identified against the code base at commit `7d632ed982cdadc0dbc3381bccabb340da64ffd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeContainerGroupDefinition

## Description
Two read-path fidelity defects on DescribeContainerGroupDefinition: the not-found refusal is worded in the emulator's own words, and ResolvedImageDigest is invented rather than derived from the container image. 2 causes.

Cause 1 of 2: the NotFoundException message for an unknown container group definition is re-worded.
AWS: DescribeContainerGroupDefinition models NotFoundException (errorKind client, httpError 400, single member Message). Recorded behavior: HTTP 400, __type 'NotFoundException', Message 'ContainerGroupDefinition with name <Name> and version <VersionNumber> does not exist'. The fixed text is 'ContainerGroupDefinition with name ' / ' and version ' / ' does not exist'; the variable parts are <Name>, taken verbatim from the request's Name member, and <VersionNumber>, taken from the request's VersionNumber — rendered as the literal 'null' when the request omits it.
Emulator: status and __type are right, but Message is 'Container group definition (<name>) not found.' — different fixed text, a parenthesised name, a trailing period, and the version omitted entirely.
Why: clients and test suites that match on AWS's refusal text (or that parse the version out of it to distinguish 'no such definition' from 'no such version') do not match, and the version the lookup actually failed on is not reported.
Fix: the not-found refusal in the DescribeContainerGroupDefinition handler's error path must render AWS's message template, including the requested version (literal null when absent).
Traces: gamelift-container-and-game-server-reads-refused#task#7, plus cluster member gamelift-container-group-definition-source-version-and-version-delete#task#18. Component: services/service-com-amazonaws-gamelift-gamelift/src/ops (container-group-definition handlers).

Cause 2 of 2: SupportContainerDefinitions[].ResolvedImageDigest is a fabricated value, not the image's manifest digest.
AWS: ResolvedImageDigest (Smithy: SupportContainerDefinition.ResolvedImageDigest, target Sha256, @pattern ^sha256:[a-fA-F0-9]{64}$) is documented as 'A unique and immutable identifier for the container image. The digest is a SHA 256 hash of the container image manifest', and ImageUri points at 'a more specific identifier, see ResolvedImageDigest'. So the digest is a function of the image content at ImageUri: definitions that reference the same image content resolve to the same digest, and the digest is stable for the life of that version. The recording bears this out — the same digest appears for every definition built over the same image across five separate fixtures.
Emulator: returns a well-formed but unrelated sha256 value that is minted per definition, so two definitions over the identical image report different digests and none of them is the digest of the referenced manifest.
Why: a client that pins or compares deployments by ResolvedImageDigest (the documented immutable identifier) cannot tell identical images apart from different ones, and cannot correlate a definition with the image in the registry it was built from.
Fix: the container-group-definition creation path must resolve the digest from the image manifest at ImageUri and store it with the version, rather than generating one in the response serializer/state.
Traces: gamelift-container-group-definition-image-snapshot#task#14, plus cluster members gamelift-container-group-definition-image-snapshot#task#18, gamelift-container-group-definition-source-version-and-version-delete#task#10, gamelift-container-group-definition-vcpu-limit-removal#task#10, gamelift-container-group-definition-versions#task#10.

## Evidence
Cause 1 — DescribeContainerGroupDefinition for a definition that does not exist: status 400 on both sides, $.__type 'NotFoundException' on both, but $.Message expected 'ContainerGroupDefinition with name <name> and version null does not exist' and got 'Container group definition (<name>) not found.' 2 steps in the cluster.

Cause 2 — DescribeContainerGroupDefinition on a READY definition: status 200 on both sides and every other member matches; $.ContainerGroupDefinition.SupportContainerDefinitions[0].ResolvedImageDigest expected 'sha256:320f84bd56ccef8efa148bb66dc118bf7ca64de717f9ecd97fb5cca6eb1b82f5' (the same value recorded for all five definitions built over that image), got 'sha256:edbbba53523ed78c2206488e8b201c5c3b501a9252cf1612e9e987cbcff7122a' — and other definitions over the same image report yet other values ('sha256:2fb01b25...', 'sha256:79f5c1d9...'), i.e. one fresh digest per definition. 5 steps in the cluster.

## Steps to Reproduce
1. DescribeContainerGroupDefinition(Name=<a name that was never created>) with no VersionNumber -> emulator answers 400 NotFoundException with Message 'Container group definition (<name>) not found.' instead of 'ContainerGroupDefinition with name <name> and version null does not exist' (cause 1).
2. CreateContainerGroupDefinition over a support container whose ImageUri is a known image, wait for Status READY, then DescribeContainerGroupDefinition(Name=<n>) -> SupportContainerDefinitions[0].ResolvedImageDigest is a freshly minted sha256 rather than the manifest digest of that image; repeat with a second definition over the identical image and the two digests differ (cause 2).
Replay: gamelift-container-and-game-server-reads-refused#task#7 (representative) and gamelift-container-group-definition-image-snapshot#task#14.
