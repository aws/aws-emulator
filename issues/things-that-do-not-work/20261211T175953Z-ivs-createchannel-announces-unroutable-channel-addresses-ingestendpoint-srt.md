Issue-Source: trace-sweep-divergence
Issue-Trace: ivs-channel-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ivs-channel-lifecycle ivs-viewer-session-revocation
Issue-Shape-Id: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Key: ivs|CreateChannel|2xx->2xx|$.channel.ingestEndpoint
Issue-Key: ivs|CreateChannel|2xx->2xx|$.channel.playbackUrl
Issue-Related: 20261128T133221Z-ivs-createchannel-announces-channel-addresses-no-out-of.md
Issue-Finder-Service: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Trace-Services: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Commit: 94e2e6a61fe4dff35b3a1a5b59abd32ed23b4128

# IVS CreateChannel announces unroutable channel addresses: ingestEndpoint/srt.endpoint a bare loopback IP literal and playbackUrl an https URL on that literal plus a port the emulator is not reached on

> _Note: this issue was identified against the code base at commit `94e2e6a61fe4dff35b3a1a5b59abd32ed23b4128`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Replaying the wire corpus simparity-wire-aws-v1 against this checkout leaves exactly ONE net-new divergence cluster for IVS (replay reports owned_by [] and stub_path "" for it); the other IVS failures in the same replay are stub-blocked and already filed. This issue therefore has ONE cause, and the fixer must close it and re-replay its step (plus the cluster's other member) before submitting.

Cause 1 of 1 — CreateChannel's 200 fills all three of a channel's announced address members with values no client of the emulator can dial: `$.channel.ingestEndpoint` and `$.channel.srt.endpoint` with a bare loopback IP LITERAL, and `$.channel.playbackUrl` with an `https://` URL whose authority is that same literal plus a port that is not the port this emulator is reached on. Fixture ivs-channel-lifecycle, step task#1; the cluster also covers ivs-viewer-session-revocation#setup#1.

AWS: recorded behavior only — the model fixes no form, so the recording is the authority for the form and the Smithy model only for the status and the member set. Smithy (services/service-com-amazonaws-ivs-amazoninteractivevideoservice/smithy-model/com-amazonaws-ivs-amazoninteractivevideoservice.json, com.amazonaws.ivs, restJson1; smithy_query query="operation" operation="CreateChannel", query="shape" shape="Channel,Srt"): CreateChannel is POST /CreateChannel -> 200 with output {channel: Channel, streamKey: StreamKey} and modeled errors AccessDeniedException 403 / PendingVerification 403 / ResourceNotFoundException 404 / ServiceQuotaExceededException 402 / ValidationException 400. `Channel$ingestEndpoint` -> IngestEndpoint, `Channel$playbackUrl` -> PlaybackURL and `Srt$endpoint` -> SrtEndpoint are plain strings with NO @length and NO @pattern; their docs are "Channel ingest endpoint, part of the definition of an ingest server, used when you set up streaming software", "Channel playback URL" and "The endpoint to be used when streaming with IVS using the SRT protocol". The corpus does not pin these three values literally — it reports them `<shaped-not-asserted>`, because label, Region, account, channel id and port are per-run — it pins their CLASS: (a) ingestEndpoint, and the srt.endpoint that equals it, is an ingest-server HOST, resolvable by the client that holds it, carrying NO port, because the client supplies the protocol's own port when it composes `rtmps://<ingestEndpoint>:443/app/<streamKey>` or `rtmp://<ingestEndpoint>:1935/...` or an `srt://<endpoint>:<port>`; (b) playbackUrl is an absolute `https://` URL laid out `/api/video/v1/<region>.<account>.channel.<channel-id>.m3u8` that a player FETCHES exactly as it stands, so its authority must be one that resolves, FOR A CLIENT OF THE SERVICE, to something serving that path. The scheme, the port-less ingest host shared by ingestEndpoint and srt.endpoint, and the playback path layout are the requirement; one run's label, zone, IP, port, account and channel id are not. No status or error code diverges here: the response is a correct 200, so there is no error code or error message in this cause.

Emulator: the replay reports verdict mismatch on an otherwise correct 200 (expected_status 200, actual_status 200) with three divergent keys — `$.channel.ingestEndpoint` value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1'), `$.channel.srt.endpoint` value_mismatch (same value), and `$.channel.playbackUrl` value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:39393/api/video/v1/<region>.<account>.channel.<id>.m3u8'). So both ingest members are announced as the loopback ADDRESS LITERAL of the machine the emulator happens to run on, and the playback URL is composed on that same literal with a port that is not even the data listener the replay reached (the replay's emulator_detail reports the accepting data listener as :38845, while the announced playback authority carries :39393). Hypothesis: the port divergence is the announced-authority reading picking a configured endpoint port rather than the port the request was actually served on; the model and the recording state nothing about it, and the loopback-literal host diverges regardless of which port is attached.

Why: a client does not treat either member as an opaque string. 127.0.0.1 resolves, for EVERY client that holds it, to the CLIENT's own machine — it names no address of the emulator — so streaming software handed it composes `rtmps://127.0.0.1:443/app/<streamKey>` and dials its own loopback, where no IVS contribute plane answers: ingest never starts and the channel never goes LIVE even though the plane this deployment bound would have accepted the publish. This is the same defect the module's own rule already rejects for the loopback NAME, reached by the literal instead. On the playback side the player GETs the URL verbatim; an authority of '127.0.0.1:<port>' sends that GET to the player's own machine, and the port announced is additionally not the one this emulator accepts on, so even a same-machine client gets a connection failure where AWS serves the HLS master playlist. A control-plane 200 reports success while both halves of the IVS data plane are unreachable, and any out-of-process tooling (ffmpeg publish, HLS player, conformance harness) that follows the announced addresses fails with a dial/fetch error rather than a service error.

Fix: the announced-address projection in services/service-com-amazonaws-ivs-amazoninteractivevideoservice/src/state/channel_endpoints.rs — `announced_host`, which returns a host EXACTLY as the addressing spells it and refuses only an empty host and an AWS-published endpoint, so a loopback address literal passes through; `announced_ingest_endpoint`/`announced_channel`, which fill ingestEndpoint and the srt block from it; and `announced_authority`/`named_authority`/`announced_playback_url`, which compose the playback authority and keep its port. Both members must be announced as an address an OUT-OF-PROCESS client can route to the plane that answers it, and the playback authority must be the host:port this emulator actually accepts the playlist fetch on; a member for which no such address can be stated must be left ABSENT rather than filled with a loopback literal, as that module's own rule already requires for the loopback name. Not the serializer and not the store: the create handler persists none of the three members and delegates all of them to this projection.

Traces: ivs-channel-lifecycle#task#1 (representative), ivs-viewer-session-revocation#setup#1.

Related open issue, which the replay reports does NOT own this cluster (owned_by []): 20261128T133221Z-ivs-createchannel-announces-channel-addresses-no-out-of.md describes an earlier emulator state in which the ingest members were a bare IP WITH a port and playbackUrl was a minted `*.playback.ivs.<zone>` hostname. The class of all three values has since changed — the port is now gone from the ingest members and the playback host is now the IP literal with a non-serving port — so that issue is named for context, not as coverage.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, bootstrap_signal false, emulator_up true ("/__admin/health answered 200 and the :38845 data listener accepts"), fixtures_replayed 15, steps_total 84, steps_passed 72, steps_mismatched 7, steps_diverged 2, steps_blocked 5, steps_errored 0, not_implemented 5, score_pct 85.7, divergence_count 1.

Cause 1 cluster (net-new; owned_by [], stub_path ""):
  divergence_key: service=ivs|CreateChannel|status=200->200|keys=$.channel.ingestEndpoint,$.channel.playbackUrl,$.channel.srt.endpoint
  verdict mismatch; expected_status 200, actual_status 200 (the status is CORRECT; no error code is involved)
  fixture_id ivs-channel-lifecycle, step_key task#1; affected_count 2, other member ivs-viewer-session-revocation#setup#1
  detail:
    $.channel.ingestEndpoint: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1')
    $.channel.playbackUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:39393/api/video/v1/us-west-2.000000000000.channel.3eb21657a1e6.m3u8')
    $.channel.srt.endpoint: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1')

Per-run values vs requirement: the port '39393', the listener port '38845', the account '000000000000', the Region 'us-west-2' and the channel id '3eb21657a1e6' are ONE run's values and change every run — they are not the finding. What diverges is the CLASS of each member: an ingest host, equal for ingestEndpoint and srt.endpoint, carrying no port and routable by the client that holds it to the plane that accepts the publish; and an https URL whose authority that same client can fetch, carrying the /api/video/v1/<region>.<account>.channel.<id>.m3u8 path. The emulator announces the loopback address literal for all three (plus, for playback, a port other than the one the replay's own data listener accepts on), and a loopback literal names the client's machine for every holder of the value.

Smithy used: CreateChannel POST /CreateChannel -> 200, output {channel: Channel, streamKey: StreamKey}, errors AccessDeniedException 403 / PendingVerification 403 / ResourceNotFoundException 404 / ServiceQuotaExceededException 402 / ValidationException 400; Channel$ingestEndpoint -> IngestEndpoint, Channel$playbackUrl -> PlaybackURL, Srt$endpoint -> SrtEndpoint, all plain strings with no @length and no @pattern — hence "recorded behavior only" for the form.

Source read for the fix location: src/state/channel_endpoints.rs — `announced_channel` (lines 128-148) fills `ingest_endpoint` from `announced_ingest_endpoint` and copies it into the `srt` block; `announced_ingest_endpoint` (lines 162-164) is `announced_host`; `announced_host` (lines 268-275) refuses only an empty host and a host AWS publishes its own endpoints at, returning any address literal — including the loopback one — verbatim, although the module's own rule (lines 7-20, 246-258) rejects the reserved loopback NAME for exactly the reason that applies to the literal; `announced_playback_url` (lines 195-205) composes 'https://' + `announced_authority` + `playback_path`, and `named_authority` (lines 232-244) keeps the port carried by the announced authority.

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or exercise the cause by hand against the data listener in region us-west-2:

1. POST /CreateChannel with a body naming only `name` (fixture ivs-channel-lifecycle, step task#1; ivs-viewer-session-revocation#setup#1 issues the same call in its setup phase). The response is 200.
2. Read `$.channel.ingestEndpoint`, `$.channel.srt.endpoint` and `$.channel.playbackUrl` from the response body.
3. Observe both ingest members are the loopback address literal 127.0.0.1 — an address that, for any holder of the value, names the holder's own machine rather than any address of the emulator.
4. Compose the publish URL the way a client does: `ffmpeg ... -f flv "rtmps://<ingestEndpoint>:443/app/<streamKey.value>"` (and `srt://<srt.endpoint>:<port>`). The dial goes to the client's own loopback, where nothing serves IVS ingest, so no stream ever goes LIVE.
5. From OUTSIDE the emulator process (and, better, from another machine), GET `$.channel.playbackUrl` exactly as it stands (`curl "<playbackUrl>"`). The fetch targets the client's own loopback on the announced port; compare that announced port with the data listener the replay reports accepting — they differ, so even a same-machine client is sent to a port this emulator does not answer on. AWS serves the HLS master playlist at that URL.
6. Re-run: the port, account, Region and channel id all change while the divergence persists — the per-run values are not the finding.

After a fix, re-replay ivs-channel-lifecycle#task#1 and its cluster member ivs-viewer-session-revocation#setup#1.
