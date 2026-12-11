Issue-Source: trace-sweep-divergence
Issue-Trace: lightsail-disk-and-snapshot-listing-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lightsail-disk-and-snapshot-listing-lifecycle lightsail-disk-created-at-epoch-seconds lightsail-key-pair-created-at-epoch-seconds
Issue-Shape-Id: com.amazonaws.lightsail#Lightsail_20161128
Issue-Key: lightsail|GetDiskSnapshots|2xx->2xx|$.diskSnapshots[arn="arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/8fe1ab93-3be4-c866-d99b-643d28f6022f"].location.availabilityZone
Issue-Key: lightsail|GetDisks|2xx->2xx|$.disks[name="sim2real-probe-lsdk-5cef9f2c"].supportCode
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-a391f0d9"].fingerprint
Issue-Key: lightsail|GetKeyPairs|2xx->2xx|$.keyPairs[name="sim2real-probe-lskp-a391f0d9"].supportCode
Issue-Finder-Service: com.amazonaws.lightsail#Lightsail_20161128
Issue-Trace-Services: com.amazonaws.lightsail#Lightsail_20161128
Issue-Commit: 2ce6e170f80f7b960b02be6cbe66ad6ddaad0991

# lightsail disk-snapshot zone, supportCode and key-pair fingerprint remain off-shape in list reads

> _Note: this issue was identified against the code base at commit `2ce6e170f80f7b960b02be6cbe66ad6ddaad0991`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDiskSnapshots, GetDisks, GetKeyPairs

## Description
3 net-new wire causes, all service=lightsail, all HTTP 200 vs 200 body divergences sharing ONE fault: a lightsail LIST-READ projection publishes a member the emulator mints locally or copies from the wrong record instead of the value AWS publishes, so the response is structurally valid but carries a value of the wrong form. A fixer must close all 3 causes below before submitting.

Cause 1 of 3: GetDiskSnapshots publishes the source disk's Availability Zone instead of the snapshot's regional scope (fixture lightsail-disk-and-snapshot-listing-lifecycle, step task#7).
AWS: Smithy DiskSnapshot.location targets ResourceLocation{availabilityZone: string, regionName: RegionName} and is documented as "The AWS Region and Availability Zone where the disk snapshot was created"; ResourceLocation.availabilityZone is documented as "The Availability Zone. Follows the format us-east-2a (case-sensitive)". Recorded behavior: a disk snapshot read back through GetDiskSnapshots carries location.availabilityZone = 'all' with regionName the Region the request is signed for — a disk snapshot is Region-scoped, so AWS publishes the fixed non-zonal token 'all' rather than a zone. 'all' is AWS's fixed token for that scope, not a per-run value.
Emulator: location.availabilityZone is the zone of the SOURCE DISK (this run: 'us-west-2a', that run's disk zone), because the snapshot record inherits the disk's location when it is written and the list read serves the stored record verbatim.
Why: a client that reasons about where a snapshot may be restored treats a Region-wide snapshot as pinned to one Availability Zone, so cross-zone restore and placement logic wrongly excludes it, and inventory that groups resources by zone files the snapshot under a zone AWS never reports for it.
Fix: the disk-snapshot record written by CreateDiskSnapshot (and the snapshot-copy path) in the service's state module, plus the record's read view served by GetDiskSnapshots/GetDiskSnapshot, must set location.availabilityZone to the regional token rather than copying the source disk's zone.
Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7; the projection is served by services/service-com-amazonaws-lightsail-lightsail-20161128/src/ops/get_disk_snapshots.rs from the stored snapshot record.

Cause 2 of 3: GetDisks publishes supportCode as '<account id>/<resource uuid>' (fixture lightsail-disk-created-at-epoch-seconds, step task#4).
AWS: Smithy Disk.supportCode (string) — "The support code. Include this code in your email to support when you have questions about an instance or another resource in Lightsail. This code enables our support team to look up your Lightsail information". It is an OPAQUE support-lookup code whose SHAPE the recording fixes (the fixture asserts the member's shape, not a literal value); it is not a composition of the caller's account id and the resource's own identifier.
Emulator: the listed disk's supportCode is the caller's 12-digit account id, a '/', and the disk's internal uuid (this run: '000000000000/4e9207d0-e7aa-380c-b6c7-3cadc6a227c3'), which fails the shape assertion. The account id, the disk name in the assertion path and the uuid are per-run values; the requirement is the form of the code.
Why: a client that stores, displays or parses the support code records a value in the wrong form; anything that treats the code as account-independent breaks, and the resource's internal uuid leaks into a field AWS does not key that way.
Fix: the support-code minting helper in the service's state module (shared by every resource record) must produce AWS's opaque support-code form, and the GetDisks projection must serve it.
Traces: lightsail-disk-created-at-epoch-seconds#task#4.

Cause 3 of 3: GetKeyPairs publishes an off-shape fingerprint alongside the same minted supportCode (fixture lightsail-key-pair-created-at-epoch-seconds, step task#3).
AWS: Smithy KeyPair.fingerprint targets Base64 and is documented as "The RSA fingerprint of the key pair"; KeyPair.supportCode is the same opaque support code as cause 2. Recorded behavior: both members' shapes are asserted by the fixture; the fingerprint is published in the modelled Base64 form, not as colon-separated hex.
Emulator: fingerprint is a colon-separated hex digest (this run: '96:ce:2c:65:8c:b6:4a:20:e3:b6:72:75:57:80:4b:08') and supportCode is '<account id>/<uuid>' (this run: '000000000000/d3b28afe-92c1-328d-8d19-43135acf6f1e'); both fail the shape assertion. Both literals are per-run values.
Why: a client that compares the reported fingerprint with the fingerprint it computes from the public key it holds never matches, so key identity cannot be verified; the support code is wrong as in cause 2.
Fix: the key-pair record in the service's state module, as written by CreateKeyPair/ImportKeyPair, must store the fingerprint in the modelled Base64 form and use the corrected support-code helper; the GetKeyPairs projection serves both members from that record.
Traces: lightsail-key-pair-created-at-epoch-seconds#task#3.

Already-open issues that look similar but do NOT carry these replay keys, so none of them gates these three steps: 20261211T102908Z-lightsail-read-projections-diverge-from-aws-empty-container.md and 20261211T084212Z-lightsail-resource-reads-publish-an-emulator-minted-supportcode.md both describe this fault family in prose, but their recorded replay keys embed a previous run's generated resource names (e.g. DiskSnapshot arn .../d828dbe1-..., 'sim2real-probe-lsdk-31768d5a', 'sim2real-probe-lskp-11ca94e9', 'sim2real-probe-lskp-b1198e5e'), so this replay reports all three clusters as unowned (owned_by empty) and they would otherwise be fixed-and-closed without being re-run. Fixing the snapshot-location write and the support-code/fingerprint helpers closes those issues' corresponding causes too. 20261211T084212Z-lightsail-operation-location-reports-the-resource-zone-instead.md concerns Operation.location on operation records — a different member on a different shape — and does not cover cause 1.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout: 561 steps, 396 passed, 164 mismatched, 1 errored, score 70.6%, emulator_up true ("/__admin/health answered 200 and the :39115 data listener accepts"), bootstrap_signal false. 110 divergence clusters, every one service=lightsail; 107 are reported owned by open issues. The 3 clusters below are the net-new ones (owned_by empty, stub_path empty).

1. GetDiskSnapshots — lightsail-disk-and-snapshot-listing-lifecycle#task#7, expected 200 / actual 200, verdict mismatch. Detail: "$.diskSnapshots[arn=\"arn:aws:lightsail:us-west-2:000000000000:DiskSnapshot/8fe1ab93-3be4-c866-d99b-643d28f6022f\"].location.availabilityZone: value_mismatch (expected 'all', got 'us-west-2a')". The arn and the zone literal are that run's values; the requirement is that a disk snapshot's location.availabilityZone is the regional token 'all' while regionName stays the request's Region.

2. GetDisks — lightsail-disk-created-at-epoch-seconds#task#4, expected 200 / actual 200, verdict mismatch. Detail: "$.disks[name=\"sim2real-probe-lsdk-5cef9f2c\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/4e9207d0-e7aa-380c-b6c7-3cadc6a227c3')" — the fixture asserts the member's SHAPE and the emulator's '<account id>/<uuid>' value fails it.

3. GetKeyPairs — lightsail-key-pair-created-at-epoch-seconds#task#3, expected 200 / actual 200, verdict mismatch. Detail: "$.keyPairs[name=\"sim2real-probe-lskp-a391f0d9\"].fingerprint: value_mismatch (expected '<shaped-not-asserted>', got '96:ce:2c:65:8c:b6:4a:20:e3:b6:72:75:57:80:4b:08')" and "$.keyPairs[name=\"sim2real-probe-lskp-a391f0d9\"].supportCode: value_mismatch (expected '<shaped-not-asserted>', got '000000000000/d3b28afe-92c1-328d-8d19-43135acf6f1e')".

No cluster in this sweep reported a diverging HTTP status, error code or error message for these three operations: all three are 200 vs 200 body-value divergences. No step was blocked and no step for these operations errored.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a lightsail client at its data listener (the sweep's health probe answered 200).
2. Replay corpus simparity-wire-aws-v1 and inspect the three steps under Traces: lightsail-disk-and-snapshot-listing-lifecycle#task#7, lightsail-disk-created-at-epoch-seconds#task#4, lightsail-key-pair-created-at-epoch-seconds#task#3.
3. Cause 1 by hand: CreateDisk in an Availability Zone (e.g. us-west-2a), CreateDiskSnapshot from that disk, wait for the snapshot to become available, then GetDiskSnapshots — the snapshot's location.availabilityZone is the source disk's zone instead of the regional token 'all'. GetDiskSnapshot on the same snapshot shows the same value.
4. Cause 2 by hand: CreateDisk, then GetDisks — the listed disk's supportCode is the caller's account id, '/', and the disk's internal uuid.
5. Cause 3 by hand: CreateKeyPair, then GetKeyPairs — the listed key pair's fingerprint is a colon-separated hex digest rather than the modelled Base64 form, and its supportCode has the same '<account id>/<uuid>' form; computing the RSA fingerprint of the returned public key never matches the reported value.
