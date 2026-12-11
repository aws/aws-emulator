Issue-Source: trace-sweep-divergence
Issue-Trace: devops-agent-delete-asset-file-path-validation
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: devops-agent-delete-asset-file-path-validation devops-agent-get-asset-content-version-bounds devops-agent-get-asset-file-input-bounds
Issue-Shape-Id: com.amazonaws.devopsagent#DevOpsAgent
Issue-Key: devops-agent|GetAssetFile|2xx->2xx|$.file.metadata.mimeType
Issue-Commit: 31e95cf4a3064f599ccea4179ae20d6b20c8a49b

# Asset file metadata mimeType is derived from storage form instead of the file's media type

> _Note: this issue was identified against the code base at commit `31e95cf4a3064f599ccea4179ae20d6b20c8a49b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssetFile

## Description
One cause, covering every replayed GetAssetFile read of an asset file whose served metadata document carries a `mimeType` member.

Cause 1 of 1: GetAssetFile serves `$.file.metadata.mimeType` computed from the FORM the emulator stored the body in (text vs. blob), so every text-bodied file of every asset is reported with the same single media type, regardless of what the file actually is.

AWS: recorded behavior only. The Smithy model (services/service-com-amazonaws-devopsagent-devopsagent/smithy-model/com-amazonaws-devopsagent-devopsagent.json) leaves `AssetFile$metadata` an untyped `Document` (smithy_query GetAssetFile closure: AssetFile.metadata -> Document, document:true) and names no `mimeType` member at all, so the model states no rule and the recording is the only authority. The recording shows GetAssetFile answering HTTP 200 (GetAssetFile @http code 200, GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}) with a per-file `metadata.mimeType` that is the media type of THAT file's content — the replayed step expected `"mimeType": "application/json"` for the file it read, while other files of the same asset in the same recordings do not share that value. The requirement is therefore per-file: `mimeType` is a value derived from the individual file, not a constant. `application/json` is this recording's value for that one file and is NOT part of the requirement — the fixed part is the member name `mimeType` and the fact that its value tracks the file being read; the variable part is the media type itself, which must come from the request's `path`/the stored file rather than from a global.

Hypothesis: the real service types a file by the suffix of its stored `path` (the `AssetFilePath` the create/update wrote it under, e.g. a `.json` path -> `application/json`), falling back to a generic type for a suffix it does not recognise. An alternative hypothesis is that it reports a media type the caller declared when the file was written. The recording does not state which, so neither is asserted as the rule — only that the value is per-file.

Emulator: `mimeType` is a function of the stored body variant alone. `state.rs` `file_media_type` maps `AssetFileBody::Text(_)` -> `"text/markdown"` (MEDIA_TYPE_MARKDOWN) and `AssetFileBody::Bytes(_)` -> `"application/octet-stream"` (MEDIA_TYPE_OCTET_STREAM), and `AssetFileRecord::metadata_to_api` injects that pair into the served document via `metadata_with_maintained`. The emulator's own doc comment makes this an explicit choice ("a text-bodied file stored at a `.json` path is still the text it was authored as"), which is exactly the behavior the corpus contradicts. Replay result: expected `application/json`, actual `text/markdown`, with the response otherwise matching at status 200, so only this member diverges. Because the same renderer backs `AssetFileRecord::to_summary`, ListAssetFiles reports the same wrong value.

Why: a client that branches on `file.metadata.mimeType` — choosing a parser, deciding whether to render or download, setting a Content-Type when it re-serves the file, or asserting on the field in a test — sees every text asset file as markdown. JSON, YAML and plain-text asset files are indistinguishable, so a caller that parses according to the reported type fails on content it should have parsed, and a caller that round-trips a file through this field mislabels it downstream.

Fix: the state layer's metadata renderer, not the handler. `file_media_type` must derive the media type from the file itself (its stored `path` suffix, and/or a caller-declared type) rather than from the `AssetFileBody` variant, and `AssetFileRecord::metadata_to_api` must serve that per-file value for both the read and the listing projection so GetAssetFile and ListAssetFiles cannot disagree. No change is needed in the GetAssetFile handler's lookup, authorization or version-selection logic — those steps match the recording.

Traces: devops-agent-delete-asset-file-path-validation#task#6 (representative), devops-agent-get-asset-content-version-bounds#task#6, devops-agent-get-asset-content-version-bounds#task#7, devops-agent-get-asset-file-input-bounds#task#3. All four are GetAssetFile, verdict `mismatch`, status 200 -> 200, diverging key `$.file.metadata.mimeType`.

Not covered by any open issue: the only other open devops-agent issue (20261109T130414Z-cloudformation-devops-agent-3-net-new-causes-aws.md) is about unregistered AWS::DevOpsAgent::* CloudFormation resource types and does not touch the asset-file plane.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, data listener :38025; 209 steps, 199 passed, score 95.2%).

Divergence cluster, divergence_key `service=devops-agent|GetAssetFile|status=200->200|keys=$.file.metadata.mimeType`:
  verdict:         mismatch
  service:         devops-agent
  operation:       GetAssetFile
  expected_status: 200
  actual_status:   200
  detail:          $.file.metadata.mimeType: value_mismatch (expected 'application/json', got 'text/markdown')
  affected_count:  4
  affected:        devops-agent-delete-asset-file-path-validation#task#6,
                   devops-agent-get-asset-content-version-bounds#task#6,
                   devops-agent-get-asset-content-version-bounds#task#7,
                   devops-agent-get-asset-file-input-bounds#task#3
  stub_path:       (empty — not blocked by an unimplemented operation)
  owned_by:        (empty — not owned by an existing issue)

Expected (recorded AWS, HTTP 200): $.file.metadata.mimeType is the media type of the file that was read — `application/json` for the file these steps read.
Actual (emulator, HTTP 200):       $.file.metadata.mimeType is `text/markdown` for every text-bodied file.

Model evidence (smithy_query, services/service-com-amazonaws-devopsagent-devopsagent/smithy-model/com-amazonaws-devopsagent-devopsagent.json):
  GetAssetFile: GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/{path+}, success 200, output { file: AssetFile (required) }
  AssetFile.metadata -> Document (document: true) — untyped, no modeled `mimeType` member, no constraints. So the model imposes no media-type rule and the recording is the authority.
  AssetFileBody is a union of { bytes: AssetFileBytes (blob, max 6291456), text: AssetFileText (max 6291456) } — two storage forms only, which is why keying the media type off the union variant can only ever yield two values.

Code evidence (source of the wrong value):
  services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:1939-1951 — `file_media_type(body)` returns MEDIA_TYPE_MARKDOWN ("text/markdown") for `AssetFileBody::Text` and MEDIA_TYPE_OCTET_STREAM ("application/octet-stream") for `AssetFileBody::Bytes`.
  services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:1703-1708 — `AssetFileRecord::metadata_to_api` injects `(METADATA_MIME_TYPE_FIELD, file_media_type(&self.body))` into the served document through `metadata_with_maintained` (state.rs:1965-1980).
  services/service-com-amazonaws-devopsagent-devopsagent/src/state.rs:1674-1683 and :1689-1697 — `to_api` (read) and `to_summary` (listing) both call `metadata_to_api`, so ListAssetFiles serves the same wrong value.
  services/service-com-amazonaws-devopsagent-devopsagent/src/ops/get_asset_file.rs:208-210 — the handler returns `file.to_api()` unmodified; the handler's lookup/authorization/version selection all matched the recording.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 corpus (replay_wire_corpus). No arguments; the corpus is bound.
3. Observe the single divergence cluster with divergence_key `service=devops-agent|GetAssetFile|status=200->200|keys=$.file.metadata.mimeType`.
4. Replay fixture `devops-agent-delete-asset-file-path-validation`, step `task#6` on its own: the GetAssetFile call answers HTTP 200 but `$.file.metadata.mimeType` is `text/markdown` where the recording has the file's own media type (`application/json` for that file).
5. Same divergence on `devops-agent-get-asset-content-version-bounds#task#6`, `devops-agent-get-asset-content-version-bounds#task#7` and `devops-agent-get-asset-file-input-bounds#task#3`.
6. Equivalently, by hand: CreateAgentSpace, then CreateAsset with content containing a text-bodied file stored at a non-markdown path (e.g. `config.json`), then GET /asset/agent-space/{agentSpaceId}/assets/{assetId}/files/config.json — the response's `file.metadata.mimeType` is `text/markdown` regardless of the path. ListAssetFiles on the same asset reports the same value, since both projections go through `AssetFileRecord::metadata_to_api`.
