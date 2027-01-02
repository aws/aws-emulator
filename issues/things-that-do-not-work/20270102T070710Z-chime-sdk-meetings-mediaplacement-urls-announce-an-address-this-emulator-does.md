Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-meetings-create-meeting-media-placement-network-type-enum
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-meetings-create-meeting-media-placement-network-type-enum chime-sdk-meetings-create-meeting-sns-topic-arn-pattern chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.AudioFallbackUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.EventIngestionUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenDataUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenSharingUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenViewingUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.SignalingUrl
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MediaPlacement.TurnControlUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.AudioFallbackUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.EventIngestionUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenDataUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenSharingUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.ScreenViewingUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.SignalingUrl
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MediaPlacement.TurnControlUrl
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: 2cfeca4e42ebdabd351a64e219628e5f4a8e044f

# MediaPlacement URLs announce an address this emulator does not answer on

> _Note: this issue was identified against the code base at commit `2cfeca4e42ebdabd351a64e219628e5f4a8e044f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMeeting

## Description
Every operation that answers a `Meeting` projects its `MediaPlacement` through one composition (`src/state/media_endpoints.rs::media_placement`, fed by `announced_authority`), and that composition announces the set on an authority this process is not reached at. The replay flags all seven URL-bearing members of `MediaPlacement` on both the create and the read of a meeting. Two causes, one composition.

Cause 1 of 2: CreateMeeting (fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum, step task#3).
  AWS: `MediaPlacement` is "A set of endpoints used by clients to connect to the media service group for an Amazon Chime SDK meeting" (Smithy: shape MediaPlacement; each member targets String @length(0..4096) and the model constrains nothing further, so otherwise recorded behavior only). AWS composes each member as `<scheme>://<media-host>[:port]<that endpoint's path>` and the recording asserts exactly that shape, with the host left unasserted: `wss` + `/calls/<MeetingId>` (AudioFallbackUrl), `wss` + `/control/<MeetingId>` (SignalingUrl), `wss` + `/v2/screen/<MeetingId>` (ScreenDataUrl, ScreenSharingUrl), `wss` + `/ws/connect?passcode=null&viewer_uuid=null&X-BitHub-Call-Id=<MeetingId>` (ScreenViewingUrl), `https` + `/v2/turn_sessions` (TurnControlUrl), `https` + `/v1/client-events` (EventIngestionUrl). The scheme, the path and the query are that endpoint's fixed text; the `MeetingId` in a path or query is the value taken from the minted meeting; the host is environment-specific and is NOT a requirement. What is a requirement is the class of the host: every member is an address the answering deployment itself accepts a connection at, because the whole purpose of the set is to be dialled.
  Emulator: HTTP 200 with a `MediaPlacement` whose seven URL members all diverge from that shape. The announced authority is not the address the replayed process serves on — the replay's emulator reports its data listener accepting on port 33293, while every member is composed on `127.0.0.1:42569` (e.g. `wss://127.0.0.1:42569/calls/<MeetingId>`, `https://127.0.0.1:42569/v2/turn_sessions`). `AudioHostUrl`, the one member composed as a bare `host:port` with no scheme or path, is the only member of the set that does not diverge.
  Hypothesis: `src/state/media_endpoints.rs::announced_authority` calls `service_common::data_plane_addressing::announced_emulator_authority(ctx.parts(), ctx.endpoint())`, whose first legs read the address the REQUEST states about itself (`x-forwarded-host`/`x-forwarded-port`, then the `Host` header / absolute-form target) ahead of the base this process reports it is served at. A replayed or proxied request therefore gets its own stated `host:port` echoed back into seven URLs that somebody must dial, even when this process answers on a different port. The sibling reading `announced_bound_emulator_authority` exists for exactly the narrower case (take a stated endpoint only where this process answers on it).
  Why: a client takes these members and opens its signaling, audio-fallback, screen and viewer sessions on them and posts its client events to them. Announced on a port this emulator does not accept on, every one of those dials fails at the transport, so a meeting that was created successfully can never be joined, and the failure looks to the client like a broken network rather than like anything the API said.
  Fix: the `MediaPlacement` projection — `announced_authority`/`media_placement` in `src/state/media_endpoints.rs` — which every `Meeting`-answering handler projects through, so it must announce an authority this process accepts a connection at rather than one the request merely stated.
  Traces: chime-sdk-meetings-create-meeting-media-placement-network-type-enum#task#3 (cluster also covers chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#3, chime-sdk-meetings-create-meeting-tag-count-fifty-kept-fifty-one-refused#task#2, chime-sdk-meetings-create-meeting-tag-key-pattern-and-charset-rule#task#3).

Cause 2 of 2: GetMeeting (fixture chime-sdk-meetings-create-meeting-media-placement-network-type-enum, step task#4).
  AWS: the read of a meeting reports the same `MediaPlacement` set the create announced, in the same shapes listed above (Smithy: GetMeeting output targets Meeting -> MediaPlacement; otherwise recorded behavior only).
  Emulator: HTTP 200 with the identical divergence on the same seven members — `AudioFallbackUrl`, `EventIngestionUrl`, `ScreenDataUrl`, `ScreenSharingUrl`, `ScreenViewingUrl`, `SignalingUrl`, `TurnControlUrl` — all composed on `127.0.0.1:42569` while the process serves on :33293, because `get_meeting.rs` projects through the very same `StoredMeeting::announced_meeting`.
  Why: a second client handed a `MeetingId` reads the meeting to discover where to dial and is given the same undialable set, so the hand-off path a client uses to join a meeting it did not create is broken too.
  Fix: the same projection; no separate change in `src/ops/get_meeting.rs` beyond what the shared composition fixes.
  Traces: chime-sdk-meetings-create-meeting-media-placement-network-type-enum#task#4 (cluster also covers chime-sdk-meetings-create-meeting-sns-topic-arn-pattern#task#4).

Not covered by anything already filed: the open issue `20261227T162028Z-chime-sdk-meetings-getmeeting-wrong-behavior.md` is about a CONTRADICTORY COMMENT over the projection call in `get_meeting.rs` and explicitly states "no response changes"; this issue is about the announced values themselves diverging on the wire. The replay reports no `owned_by` for either cluster.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true ("/__admin/health answered 200 and the :33293 data listener accepts"), 124 steps, 13 mismatched, score 89.5%.

Cluster 1 — service chime-sdk-meetings, operation CreateMeeting, verdict mismatch, expected_status 200, actual_status 200, affected_count 4:
  $.Meeting.MediaPlacement.AudioFallbackUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:42569/calls/859b49c5-d242-41cb-8979-b6ab315f8813')
  $.Meeting.MediaPlacement.EventIngestionUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:42569/v1/client-events')
  $.Meeting.MediaPlacement.ScreenDataUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:42569/v2/screen/859b49c5-d242-41cb-8979-b6ab315f8813')
  $.Meeting.MediaPlacement.ScreenSharingUrl: value_mismatch (same address)
  $.Meeting.MediaPlacement.ScreenViewingUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:42569/ws/connect?passcode=null&viewer_uuid=null&X-BitHub-Call-Id=859b49c5-d242-41cb-8979-b6ab315f8813')
  $.Meeting.MediaPlacement.SignalingUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:42569/control/859b49c5-d242-41cb-8979-b6ab315f8813')
  $.Meeting.MediaPlacement.TurnControlUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:42569/v2/turn_sessions')
  (the meeting id 859b49c5-... is this run's minted value and is not part of the requirement; `$.Meeting.MediaPlacement.AudioHostUrl`, the bare `host:port` member, is NOT among the diverging keys)

Cluster 2 — service chime-sdk-meetings, operation GetMeeting, verdict mismatch, expected_status 200, actual_status 200, affected_count 2: the identical seven keys with the identical values.

Expected, in shape: each member an address this deployment answers on, carrying that endpoint's own scheme, path and query — the authority being the one the serving process accepts connections at (here :33293), not a port nothing of this emulator listens on (:42569).

Code path: services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/media_endpoints.rs:94-105 (`StoredMeeting::announced_meeting`), :132-159 (`media_placement`), :264-269 (`announced_authority` -> `announced_emulator_authority`), and services/common/src/data_plane_addressing.rs:1492-1502 / :1552-1558, whose first legs take the request's forwarded/stated address ahead of the served base (the narrower `announced_bound_emulator_authority` is at :1526-1537). The crate's own header states the requirement it misses: "An announced address composed on any other port opens no session at all, which is the one failure a set of endpoints whose whole purpose is to be dialled may not have" (media_endpoints.rs:260-262).

## Steps to Reproduce
1. Boot the emulator from this checkout and note the address its data listener accepts on (the replay reports :33293).
2. Replay fixture `chime-sdk-meetings-create-meeting-media-placement-network-type-enum`, step `task#3`: POST /meetings with a ClientRequestToken, MediaRegion and ExternalMeetingId, exactly as the fixture records it (its recorded addressing carries host 127.0.0.1:42569).
3. Read `$.Meeting.MediaPlacement` out of the 200 response: all seven URL members are composed on `127.0.0.1:42569` — e.g. `wss://127.0.0.1:42569/control/<MeetingId>` — which is not the address this process accepts connections at.
4. Try to open any one of them (for instance a WebSocket handshake on SignalingUrl, or a GET on TurnControlUrl): nothing of this emulator answers on that port.
5. Replay step `task#4` of the same fixture (GetMeeting on the created MeetingId) and read `$.Meeting.MediaPlacement`: the same seven members diverge identically, since the read projects through the same `StoredMeeting::announced_meeting`.
6. Both clusters report an empty `owned_by` and an empty `stub_path` in the replay output.
