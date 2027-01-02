Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-container-group-definition-image-snapshot
Issue-Step: task#16
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-container-group-definition-image-snapshot gamelift-container-group-definition-source-version-and-version-delete gamelift-container-group-definition-vcpu-limit-removal gamelift-container-group-definition-versions
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->4xx|$.ContainerGroupDefinition
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->4xx|$.ContainerGroupDefinition.Status
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->4xx|status
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->2xx|$.ContainerGroupDefinition.ContainerGroupDefinitionArn
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->2xx|$.ContainerGroupDefinition.SupportContainerDefinitions[*].ImageUri
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->2xx|$.ContainerGroupDefinition.SupportContainerDefinitions[*].ResolvedImageDigest
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->2xx|$.ContainerGroupDefinition.TotalMemoryLimitMebibytes
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->2xx|$.ContainerGroupDefinition.VersionDescription
Issue-Key: gamelift|DescribeContainerGroupDefinition|2xx->2xx|$.ContainerGroupDefinition.VersionNumber
Issue-Key: gamelift|DescribeContainerGroupDefinition|4xx->2xx|$
Issue-Key: gamelift|DescribeContainerGroupDefinition|4xx->2xx|$.Message
Issue-Key: gamelift|DescribeContainerGroupDefinition|4xx->2xx|$.__type
Issue-Key: gamelift|DescribeContainerGroupDefinition|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 7d632ed982cdadc0dbc3381bccabb340da64ffd8

# gamelift container group definition versions are never created or deleted: UpdateContainerGroupDefinition mutates nothing and per-version delete is a no-op

> _Note: this issue was identified against the code base at commit `7d632ed982cdadc0dbc3381bccabb340da64ffd8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateContainerGroupDefinition

## Description
The emulator's gamelift container-group-definition resource has no version history at all: an update edits nothing and returns the original version, a read of a version the update should have produced 404s, and a delete of a single version leaves it readable. 5 causes, all on the same missing versioning state.

Cause 1 of 5: DescribeContainerGroupDefinition with an explicit VersionNumber for a version that a prior UpdateContainerGroupDefinition should have created is refused.
AWS: UpdateContainerGroupDefinition 'doesn't replace the definition. Instead, it creates a new version of the definition and saves it separately. You can access all versions that you choose to retain' (Smithy doc, UpdateContainerGroupDefinition); ContainerGroupDefinition.VersionNumber is 'incremented automatically when you update a container group definition'. DescribeContainerGroupDefinition takes an optional VersionNumber (PositiveInteger, @range min 1) and returns that version with HTTP 200.
Emulator: returns HTTP 400 with no ContainerGroupDefinition member at all; the poll for Status READY never sees a definition, because version 2 was never stored.
Why: a client that updates a definition and then reads back the version it was told to deploy cannot find it, so a container-fleet deployment pinned to a version ARN can never be built.
Fix: the UpdateContainerGroupDefinition handler and the container-group-definition state store must append a new version record instead of returning the existing one, and Describe must resolve by (Name, VersionNumber).
Traces: gamelift-container-group-definition-image-snapshot#task#16, plus the cluster members gamelift-container-group-definition-source-version-and-version-delete#task#12, gamelift-container-group-definition-source-version-and-version-delete#task#14, gamelift-container-group-definition-vcpu-limit-removal#task#14. Component: services/service-com-amazonaws-gamelift-gamelift/src/ops (container-group-definition handlers) and src/state.rs.

Cause 2 of 5: DescribeContainerGroupDefinition without a VersionNumber returns the pre-update version instead of the latest one.
AWS: per the Smithy doc, an update based on the latest version returns 'the complete properties of the new container group definition version'; its ContainerGroupDefinitionArn carries the new version suffix (ContainerGroupDefinitionArn @pattern ^arn:.*:containergroupdefinition\/[a-zA-Z0-9\-]+(:[0-9]+)?$, format arn:aws:gamelift:[region]::containergroupdefinition/[name]:[version]), and VersionNumber, VersionDescription, TotalMemoryLimitMebibytes and the support container's ImageUri reflect the update.
Emulator: answers 200 but with the creation-time state — VersionNumber 1 and the original VersionDescription, TotalMemoryLimitMebibytes and ImageUri — and an ARN whose version suffix is still :1, so the update was silently discarded.
Why: a client reads back values it did not set and deploys a stale image/memory limit while believing the update landed; there is no error to retry on.
Fix: same handler and state store — the update must persist the merged properties as a new version and the read path must return the highest version when none is requested.
Traces: gamelift-container-group-definition-image-snapshot#task#17.

Cause 3 of 5: an update that names SourceVersionNumber likewise produces no new version.
AWS: 'Update based on a specific version of the container group definition. Specify the container group definition name and a source version number ... All other values remain the same as the source version' (Smithy doc); the result is a brand-new, higher VersionNumber whose ARN ends in that version.
Emulator: the read after the source-version update still reports VersionNumber 1, the original VersionDescription and the :1 ARN suffix.
Why: the rebase-from-an-older-version workflow is unavailable and clients cannot tell it did not happen.
Fix: honour SourceVersionNumber as the merge base in the UpdateContainerGroupDefinition handler and append the result as the next version.
Traces: gamelift-container-group-definition-source-version-and-version-delete#task#20.

Cause 4 of 5: an update that changes TotalMemoryLimitMebibytes and VersionDescription does not version either.
AWS: TotalMemoryLimitMebibytes (@range 4..1024000) and VersionDescription (@length 1..1024) are updatable and 'Each version can have a unique description'; the response carries the new values under the incremented VersionNumber.
Emulator: the read reports the creation-time memory limit and description under VersionNumber 1 with the :1 ARN suffix.
Why: scaling a container group's memory appears to succeed but never takes effect.
Fix: as above — the updated scalar properties belong in the new version record written by the update handler.
Traces: gamelift-container-group-definition-versions#task#12.

Cause 5 of 5: DeleteContainerGroupDefinition with a VersionNumber does not delete that version.
AWS: DeleteContainerGroupDefinition accepts VersionNumber (PositiveInteger, @range min 1) to delete one version; a subsequent DescribeContainerGroupDefinition for the deleted version must fail with NotFoundException — modeled on Describe with httpError 400 — and body {"__type": "NotFoundException", "Message": "ContainerGroupDefinition with name <Name> and version <VersionNumber> does not exist"}, where the fixed text is 'ContainerGroupDefinition with name ... and version ... does not exist' and <Name>/<VersionNumber> come from the request.
Emulator: the later Describe still answers HTTP 200 with the full ContainerGroupDefinition for version 1 (Status READY), and the poll for the NotFoundException never converges (40 attempts).
Why: a client cannot retire a version; version-count limits and clean-up loops never make progress, and a version believed deleted stays deployable.
Fix: the DeleteContainerGroupDefinition handler must remove the named version (and honour VersionCountToRetain) in the container-group-definition state store.
Traces: gamelift-container-group-definition-image-snapshot#task#21, plus cluster members gamelift-container-group-definition-source-version-and-version-delete#task#22, gamelift-container-group-definition-vcpu-limit-removal#task#16, gamelift-container-group-definition-versions#task#16.

## Evidence
Cause 1 — DescribeContainerGroupDefinition(Name, VersionNumber=2) after an update: expected HTTP 200 with ContainerGroupDefinition {VersionNumber: 2, VersionDescription: 'second', TotalMemoryLimitMebibytes: 2048, Status: 'READY', ContainerGroupDefinitionArn ending ':2'}; got HTTP 400 and $.ContainerGroupDefinition missing; $.ContainerGroupDefinition.Status poll: not in ['READY'] after 60 attempts (got None). 4 steps in the cluster.

Cause 2 — DescribeContainerGroupDefinition(Name) after an update: $.ContainerGroupDefinition.VersionNumber expected 2, got 1; VersionDescription expected 'second', got 'first'; TotalMemoryLimitMebibytes expected 2048, got 1024; ContainerGroupDefinitionArn expected '...:containergroupdefinition/<name>:2', got '...:containergroupdefinition/<name>:1'; SupportContainerDefinitions[0].ImageUri expected the ':v2' tag, got ':v1'.

Cause 3 — after UpdateContainerGroupDefinition with SourceVersionNumber: VersionNumber expected 3, got 1; VersionDescription expected 'rebased', got 'baseline'; ARN version suffix expected ':3', got ':1'.

Cause 4 — after an update of memory limit and description: VersionNumber expected 2, got 1; TotalMemoryLimitMebibytes expected 1024, got 512; VersionDescription expected 'resized', got 'initial'; ARN suffix expected ':2', got ':1'.

Cause 5 — DescribeContainerGroupDefinition for a version that was deleted: expected HTTP 400 with $.__type 'NotFoundException' and $.Message 'ContainerGroupDefinition with name <name> and version 1 does not exist'; got HTTP 200 with the complete ContainerGroupDefinition (VersionNumber 1, Status READY) and no __type/Message; poll: error code None not in ['NotFoundException'] after 40 attempts. 4 steps in the cluster.

## Steps to Reproduce
1. CreateContainerGroupDefinition(Name=<n>, ContainerGroupType=PER_INSTANCE, OperatingSystem=AMAZON_LINUX_2023, TotalMemoryLimitMebibytes=1024, TotalVcpuLimit=0.25, SupportContainerDefinitions=[{ContainerName: sidecar, ImageUri: <image>:v1, Essential: true, MemoryHardLimitMebibytes: 256}], VersionDescription='first') and wait for Status READY.
2. UpdateContainerGroupDefinition(Name=<n>, TotalMemoryLimitMebibytes=2048, VersionDescription='second', SupportContainerDefinitions=[... ImageUri <image>:v2 ...]).
3. DescribeContainerGroupDefinition(Name=<n>, VersionNumber=2) -> emulator answers 400 with no ContainerGroupDefinition (cause 1).
4. DescribeContainerGroupDefinition(Name=<n>) -> emulator returns VersionNumber 1 with the pre-update values and a ':1' ARN (cause 2).
5. Repeat step 2 passing SourceVersionNumber=<older version>, and again changing only TotalMemoryLimitMebibytes/VersionDescription -> the read still reports VersionNumber 1 (causes 3, 4).
6. DeleteContainerGroupDefinition(Name=<n>, VersionNumber=1), then DescribeContainerGroupDefinition(Name=<n>, VersionNumber=1) -> emulator still answers 200 with the definition instead of NotFoundException (cause 5).
Replay: gamelift-container-group-definition-image-snapshot#task#16 (representative), #task#17, #task#21; gamelift-container-group-definition-source-version-and-version-delete#task#20; gamelift-container-group-definition-versions#task#12.
