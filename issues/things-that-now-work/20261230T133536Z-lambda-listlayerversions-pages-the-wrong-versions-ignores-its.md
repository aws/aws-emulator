Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-list-layer-versions-filters-page-sizes-and-markers
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-list-layer-versions-filters-page-sizes-and-markers
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|ListLayerVersions|2xx->2xx|$.LayerVersions[*]
Issue-Key: lambda|ListLayerVersions|2xx->2xx|$.LayerVersions[*].CompatibleArchitectures[*]
Issue-Key: lambda|ListLayerVersions|2xx->2xx|$.LayerVersions[*].CompatibleRuntimes[*]
Issue-Key: lambda|ListLayerVersions|2xx->2xx|$.LayerVersions[*].LayerVersionArn
Issue-Key: lambda|ListLayerVersions|2xx->2xx|$.LayerVersions[*].Version
Issue-Key: lambda|ListLayerVersions|2xx->2xx|$.NextMarker
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 57329af06e512859cfe5d3c203fb13e95dfae9d5

# lambda: ListLayerVersions pages the wrong versions, ignores its compatibility filters and omits NextMarker

> _Note: this issue was identified against the code base at commit `57329af06e512859cfe5d3c203fb13e95dfae9d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLayerVersions

## Description
10 causes, all in ListLayerVersions' result assembly. AWS returns layer versions newest-first, applies Marker as an exclusive start after the named version, applies CompatibleRuntime/CompatibleArchitecture as filters over that ordered set, truncates to MaxItems and returns NextMarker when more remain. The emulator's result set is built differently on each of these axes, so the page a client receives is a different set of versions from AWS's.

AWS (shared, all causes): Smithy: ListLayerVersions input Marker (httpQuery), MaxItems (httpQuery, @range 1..50), CompatibleRuntime -> Runtime, CompatibleArchitecture -> Architecture; output {NextMarker, LayerVersions}; @paginated inputToken=Marker, outputToken=NextMarker, pageSize=MaxItems, items=LayerVersions. Beyond that the per-page content is recorded behavior only: the recordings show versions in descending Version order, Marker interpreted as 'start after this version', the filters narrowing that ordered set, and NextMarker present whenever the filtered set was truncated.

Cause 1 of 10: a page that AWS returns empty comes back carrying the newest version. Emulator: `LayerVersions[0]` = the layer's newest version (an 'extra' entry) where AWS returns no element at that index. Why: a client paging to the end receives a duplicate of a version it already consumed. Fix: the ListLayerVersions handler's marker/filter application. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#7 (cluster of 8: also task#9, task#10, task#11, task#21, task#24, task#27, task#40).

Cause 2 of 10: the second element of a page is an extra entry AWS does not return. Emulator: `LayerVersions[1]` present (version 3) where AWS's page has one element. Why: page sizes do not match AWS's, so offset arithmetic by the caller slips. Fix: same handler - MaxItems truncation after filtering. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#8.

Cause 3 of 10: the page is ordered oldest-first and loses its last element. Emulator: `LayerVersions[0]` is version 3 where AWS returns version 4, `LayerVersions[1]` is version 1 where AWS returns version 3, and AWS's third element (version 1) is missing; each element's CompatibleRuntimes/CompatibleArchitectures therefore belong to the wrong version. Why: a client that reads 'the newest version' from the first element gets a stale one. Fix: the handler's sort - descending by Version. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#12.

Cause 4 of 10: a marker-started page starts at the wrong version. Emulator: first element is version 1 where AWS returns version 3, and AWS's second element is missing. Why: as cause 3; the caller skips versions entirely. Fix: the handler's Marker resolution. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#13 (cluster of 3: also task#20, task#25).

Cause 5 of 10: an architecture-filtered page starts at the wrong version. Emulator: first element is version 2 (CompatibleArchitectures ['arm64']) where AWS returns version 3 (['x86_64','arm64']); AWS's second element is missing. Why: a caller filtering by architecture sees versions that do not match the filter and misses ones that do. Fix: the handler - apply CompatibleArchitecture over the ordered set. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#14 (cluster of 2: also task#29).

Cause 6 of 10: a two-element architecture-filtered page is shifted by one on both elements and loses the third. Emulator: elements are versions 2 and 1 where AWS returns 3 and 2, and AWS's third element (version 1) is absent. Why: as cause 5. Fix: same handler. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#15 (cluster of 2: also task#23).

Cause 7 of 10: a runtime-filtered page returns the wrong newest element and drops AWS's second. Emulator: first element is version 3 with CompatibleRuntimes ['python3.12','nodejs22.x'] where AWS returns version 4 with ['nodejs22.x']; AWS's second element (version 3) is missing. Why: the caller cannot tell which version actually carries the requested runtime. Fix: same handler. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#16.

Cause 8 of 10: the same shift on a page AWS returns without a second element. Emulator: first element is version 3 where AWS returns version 4 (runtimes and architectures shifted with it). Why: as cause 7. Fix: same handler. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#18 (cluster of 2: also task#30).

Cause 9 of 10: a truncated page returns an extra element and no NextMarker. Emulator: `LayerVersions[0]` = version 2 where AWS returns none at that index, and `NextMarker` is absent where AWS returns '3'. Why: with no NextMarker the client stops paging and silently loses the remaining versions. Fix: the handler must emit NextMarker whenever the filtered set was truncated. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#19 (cluster of 3: also task#26, task#41).

Cause 10 of 10: a MaxItems-truncated page is both shifted and missing NextMarker. Emulator: first element is version 3 where AWS returns version 4, and `NextMarker` is absent where AWS returns '3'. Why: combines causes 7 and 9 - the client reads the wrong newest version and then stops paging. Fix: the handler's truncation + NextMarker emission. Traces: lambda-list-layer-versions-filters-page-sizes-and-markers#task#22.

## Evidence
Representative (cause 1): expected no `$.LayerVersions[0]`; actual {'LayerVersionArn': 'arn:aws:lambda:us-west-2:000000000000:layer:<layer>:4', 'Version': 4, ...} — status 200 both sides.
Ordering causes (3-8): expected `$.LayerVersions[0].Version` 4 (or 3); actual 3 (or 1/2), with CompatibleRuntimes/CompatibleArchitectures shifted onto the wrong element and AWS's final element reported missing.
Pagination causes (9-10): expected `$.NextMarker` '3'; actual absent.

## Steps to Reproduce
Replay fixture lambda-list-layer-versions-filters-page-sizes-and-markers and compare steps task#7, task#8, task#12, task#13, task#14, task#15, task#16, task#18, task#19 and task#22 — each issues ListLayerVersions with a different Marker/MaxItems/CompatibleRuntime/CompatibleArchitecture combination over the same four-version layer.
