Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-container-service-deployment-and-log
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-container-service-deployment-and-log lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-created-at-epoch-seconds lightsail-key-pair-created-at-epoch-seconds
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetContainerLog|2xx->2xx|$
Issue-Key: lightsail|GetContainerLog|2xx->2xx|$.logEvents[*]
Issue-Key: lightsail|GetContainerLog|2xx->2xx|$.logEvents[*].message
Issue-Key: lightsail|GetContainerLog|2xx->2xx|$.nextPageToken
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/d828dbe1-a85b-ab08-bf3b-982a7eec322f"].location.availabilityZone
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-31768d5a"].supportCode
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-11ca94e9"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-11ca94e9"].supportCode
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: b97403af1f9f7037c507ee14469953512534345b

# lightsail read projections diverge from AWS: empty container log, snapshot zone, minted supportCode and fingerprint

> _Note: this issue was identified against the code base at commit `b97403af1f9f7037c507ee14469953512534345b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetContainerLog, GetDiskSnapshots, GetDisks, GetKeyPairs

## Description
4 net-new wire causes, all lightsail, all HTTP 200 vs 200 body divergences sharing ONE fault: a lightsail READ PROJECTION publishes a member the emulator mints or copies from the wrong place instead of the value AWS publishes, so the response is structurally valid but wrong. A fixer must close all 4 causes below before submitting.

Cause 1 of 4: GetContainerLog never returns the line the deployment's container printed (fixture lightsail-container-service-deployment-and-log, step task#6).
AWS: Smithy GetContainerLog(serviceName, containerName, startTime, endTime, filterPattern, pageToken) -> GetContainerLogResult{logEvents: ContainerServiceLogEventList of ContainerServiceLogEvent{createdAt: IsoDate, message: string}, nextPageToken: string}, success status 200. Recorded behavior: once the container service's deployment is ACTIVE and its container has printed a line to stdout, the log read answers 200 with ONE logEvent whose message is exactly the line the deployment's launch command printed, plus a nextPageToken. The printed line is determined by the deployment the request created (the fixture's container prints a single fixed line), not by anything account- or run-specific.
Emulator: 200 with {"logEvents": []} and no nextPageToken, for a container service the emulator itself reports RUNNING with an ACTIVE deployment. The fixture polls the read and never observes an event (19 attempts, capped at 180 s).
Why: container-service logs do not exist for a client of this emulator. Any workflow that confirms a deployment by reading its stdout (CI gates, health checks, log-driven assertions) hangs or fails even though the control plane claims the deployment is ACTIVE, and pagination of the log can never be exercised because nextPageToken is never issued.
Fix: the GetContainerLog handler and the container-service deployment state it reads must record, per container of the active deployment, the stdout its launch command produces (with the deployment's environment substituted) and serve those events with createdAt and a nextPageToken, honouring filterPattern as a plain-term match.
Related but NOT covering it: open behavioral issue 20261209T131143Z-lightsail-7-state-representation-divergences-disableaddon-drops-the.md (its cause 3) describes the same emptiness from the behavioral suite but carries no wire replay key, so this fixture step is not gated by it; the two open container-service issues (20261022T170908Z-lightsail-container-service-public-endpoint-answers-501-so.md and 20261107T201926Z-lightsail-container-service-public-endpoint-answers-http-501.md) are about the public endpoint answering 501, a different facet.
Traces: lightsail-container-service-deployment-and-log#task#6; handler src/ops/get_container_log.rs in services/service-com-amazonaws-lightsail-lightsail-20161128.

Cause 2 of 4: a disk snapshot is published with the source disk's Availability Zone instead of the regional scope (fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#7).
AWS: Smithy DiskSnapshot.location targets ResourceLocation{availabilityZone: string, regionName: RegionName} and is documented as "The AWS Region and Availability Zone where the disk snapshot was created". Recorded behavior: a disk snapshot read back through GetDiskSnapshots carries location.availabilityZone = 'all' with regionName the request's Region — a disk snapshot is a Region-scoped resource, so AWS publishes the non-zonal token rather than a zone. 'all' is AWS's fixed token for that scope, not a per-run value.
Emulator: location.availabilityZone is the zone of the SOURCE DISK (the recording shows 'us-west-2a', that run's disk zone), because the snapshot record inherits the disk's location when CreateDiskSnapshot writes it and GetDiskSnapshots serves that record verbatim.
Why: a client that reasons about where a snapshot can be restored treats a Region-wide snapshot as pinned to one Availability Zone — cross-zone restore and placement logic wrongly excludes it, and inventory that groups resources by zone files the snapshot under a zone AWS does not report for it.
Fix: the disk-snapshot record written by CreateDiskSnapshot (and the copy path) in the service's state module, plus the record's read view used by GetDiskSnapshots/GetDiskSnapshot, must set location.availabilityZone to the regional scope rather than copying the source disk's zone.
Related but NOT covering it: open issue 20261211T084212Z-lightsail-operation-location-reports-the-resource-zone-instead.md is about Operation.location on operation records, a different member on a different shape.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7; src/ops/get_disk_snapshots.rs serves `snapshot.view()` from the stored record.

Cause 3 of 4: GetDisks publishes supportCode as '<account id>/<resource uuid>' (fixture lightsail-disk-created-at-epoch-seconds, step task#4).
AWS: Smithy Disk.supportCode (string) — "The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information". It is an OPAQUE support-lookup code whose SHAPE the recording fixes (the fixture asserts the shape, not a literal value); it is not a composition of the caller's account id and the resource's own identifier.
Emulator: the listed disk's supportCode is the caller's 12-digit account id, a '/', and the disk's internal uuid (this run: '000000000000/826919de-d2c6-2b1a-e3f1-c8130877c306'), which fails the shape assertion.
Why: a client that stores, displays or parses the support code records a value in the wrong form, anything treating it as account-independent breaks, and the resource's internal uuid leaks into a field AWS does not key that way.
Fix: the support-code minting helper in the service's state module (shared by every resource record) must produce AWS's opaque support-code shape, and the GetDisks projection must serve it.
Already-open overlap: 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md names this same fixture step in prose, but its recorded replay keys are bound to a previous run's generated resource names (`sim2real-probe-lsdk-fb5376c1`), so this replay reports the step as unowned; fixing the minting helper closes both.
Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 4 of 4: GetKeyPairs publishes an off-shape fingerprint alongside the same minted supportCode (fixture lightsail-key-pair-created-at-epoch-seconds, step task#3).
AWS: Smithy KeyPair.fingerprint targets Base64 — "The RSA fingerprint of the key pair" — and KeyPair.supportCode is the same opaque support code as cause 3. Recorded behavior: both members' shapes are asserted by the fixture; the fingerprint is published in the modelled Base64 form, not as colon-separated hex.
Emulator: fingerprint is a colon-separated hex digest (this run: '42:83:f1:65:91:5c:4a:59:c1:77:1b:85:a7:96:0f:c2') and supportCode is '<account id>/<uuid>' (this run: '000000000000/0af2df81-4989-3269-5e2b-92d1321f4c0a'); both fail the shape assertion.
Why: a client that compares the reported fingerprint with the fingerprint it computes from the public key it holds never matches, so key identity cannot be verified; the support code is wrong as in cause 3.
Fix: the key-pair record in the service's state module, as written by CreateKeyPair/ImportKeyPair, must store the fingerprint in the modelled Base64 form and use the corrected support-code helper; the GetKeyPairs projection serves both.
Already-open overlap: the same supportCode issue above lists this fixture step in prose but its replay keys name a previous run's key-pair name (`sim2real-probe-lskp-b1198e5e`), so this replay reports it unowned.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 561 steps, 396 passed, 165 mismatched, score 70.6%. 111 divergence clusters, all service=lightsail; 107 are already owned by open issues. The 4 clusters below are the net-new ones (owned_by empty, no stub).

1. GetContainerLog — lightsail-container-service-deployment-and-log#task#6, expected 200 / actual 200. Detail: "$: poll capped at 180s (expected {'logEvents': [{'createdAt': '<shaped-not-asserted>', 'message': 'heartbeatline'}], 'nextPageToken': '<shaped-not-asserted>'}, got {'logEvents': []})"; "$.logEvents[0]: missing"; "$.nextPageToken: missing"; "$.logEvents[0].message: poll: not in ['heartbeatline'] after 19 attempt(s) (expected 'heartbeatline', got None)". 'heartbeatline' is the line that fixture's deployment prints; the requirement is that the printed line is served, not that literal in other deployments.

2. GetDiskSnapshots — lightsail-disk-and-snapshot-listing-lifecycle#task#7, expected 200 / actual 200. Detail: "$.diskSnapshots[arn=\"arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/d828dbe1-a85b-ab08-bf3b-982a7eec322f\"].location.availabilityZone: value_mismatch (expected 'all', got 'us-west-2a')". The arn and the zone literal are that run's values; the requirement is that a disk snapshot's availabilityZone is the regional token 'all'.

3. GetDisks — lightsail-disk-created-at-epoch-seconds#task#4, expected 200 / actual 200. Detail: "$.disks[name=\"sim2real-probe-lsdk-31768d5a\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/826919de-d2c6-2b1a-e3f1-c8130877c306')" — i.e. the fixture asserts the member's shape and the emulator's '<account>/<uuid>' value fails it. The account id, disk name and uuid are per-run values.

4. GetKeyPairs — lightsail-key-pair-created-at-epoch-seconds#task#3, expected 200 / actual 200. Detail: "$.keyPairs[name=\"sim2real-probe-lskp-11ca94e9\"].fingerprint: value_mismatch (expected '<shaped-not-asserted>', got '42:83:f1:65:91:5c:4a:59:c1:77:1b:85:a7:96:0f:c2')" and "...supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/0af2df81-4989-3269-5e2b-92d1321f4c0a')". Per-run names/digests fill the templates; the requirements are the Base64 fingerprint form and the opaque support-code shape.

No divergence in this sweep reported a non-200 status for these operations, and no step errored or was blocked.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at it (the data listener answered /__admin/health 200 during this sweep).
2. Replay the corpus and look at the four steps under Traces: lightsail-container-service-deployment-and-log#task#6, lightsail-disk-and-snapshot-listing-lifecycle#task#7, lightsail-disk-created-at-epoch-seconds#task#4, lightsail-key-pair-created-at-epoch-seconds#task#3.
3. Cause 1 by hand: CreateContainerService(power='nano', scale=1), wait for READY, CreateContainerServiceDeployment with one container whose command prints a line to stdout and then sleeps, wait for the service RUNNING with the deployment ACTIVE, then GetContainerLog(serviceName, containerName) — logEvents is [] and nextPageToken is absent, both with and without filterPattern.
4. Cause 2: CreateDisk in a zone (e.g. us-west-2a), CreateDiskSnapshot from it, then GetDiskSnapshots — the snapshot's location.availabilityZone is the disk's zone instead of the regional token 'all'.
5. Cause 3: CreateDisk, then GetDisks — the listed disk's supportCode is '<account id>/<disk uuid>'.
6. Cause 4: CreateKeyPair, then GetKeyPairs — the listed key pair's fingerprint is colon-separated hex rather than the modelled Base64 form, and its supportCode is '<account id>/<key-pair uuid>'.
