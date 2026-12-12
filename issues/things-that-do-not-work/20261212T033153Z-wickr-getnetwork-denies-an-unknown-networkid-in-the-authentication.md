Issue-Source: trace-sweep-divergence
Issue-Trace: wickr-network-create-and-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wickr-network-create-and-validation
Issue-Shape-Id: com.amazonaws.wickr#WickrAdminApi
Issue-Key: wickr|GetNetwork|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.wickr#WickrAdminApi
Issue-Trace-Services: com.amazonaws.wickr#WickrAdminApi
Issue-Commit: 41df4881c0a4e097230af937c309337e1be563cd

# GetNetwork denies an unknown networkId in the authentication class (401) instead of the permission class (403)

> _Note: this issue was identified against the code base at commit `41df4881c0a4e097230af937c309337e1be563cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetNetwork

## Description
One cause.

Cause 1 of 1: a GET of /networks/{networkId} whose label is a well-formed NetworkId (8 digits, ^[0-9]{8}$) but names no network the caller's credentials resolve to is refused by the emulator as an AUTHENTICATION failure (HTTP 401, UnauthorizedError) where the recorded wire refuses it as a PERMISSION failure (HTTP 403, ForbiddenError). Fixture wickr-network-create-and-validation, step task#3.

AWS: Smithy (services/service-com-amazonaws-wickr-wickradminapi/smithy-model/com-amazonaws-wickr-wickradminapi.json) models GetNetwork as GET /networks/{networkId} with networkId @httpLabel, @required, @length min 8 max 8, @pattern ^[0-9]{8}$, and declares both refusal shapes: ForbiddenError (@httpError 403) — "Access to the requested resource is forbidden ... the authenticated user does not have the necessary permissions ... even though they are authenticated" — and UnauthorizedError (@httpError 401) — "The request was not authenticated or the authentication credentials were invalid ... lacks valid authentication credentials or the credentials have expired". The model states the status each shape carries but not which class this case takes, so WHICH class applies is recorded behavior only: the recording answers this request with status 403, i.e. the ForbiddenError shape, carrying the service's fixed denial sentence "Access Denied". That sentence is entirely fixed text for this error class — it has no variable part, naming neither the member nor the submitted id, so it discloses nothing about whether a network with that id exists; only the status and error shape around it are wrong here.

Emulator: the replayed step answered status 401 instead of 403 (replay detail: "status: expected 403, got 401"), i.e. UnauthorizedError rather than ForbiddenError. The classification is explicit in the handler: services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs maps crate::state::NetworkAccess::Unplaceable (state.rs network_access(): no live network and no deleted-network entry for the id) to GetNetworkErrorModeled::UnauthorizedError with crate::state::ACCESS_DENIED_MESSAGE ("Access Denied"). The same sentence is answered in the permission class at the ownership boundary in front of the operation (crate::service::network_ownership, reached via EmulatedService::override_operation) for a label this API will not place at all, so the emulator splits one recorded refusal across two HTTP status classes and puts this case on the wrong side.

Why: 401 and 403 are different contracts for a client. A 401 tells an SDK/credential provider that the credentials are missing, invalid or expired, so callers (and the AWS SDK's own credential-refresh and retry paths, plus proxies and browsers honoring the challenge semantics of 401) re-authenticate and retry a request that will never succeed, and error handling that branches on UnauthorizedError vs ForbiddenError — or on the 4xx status — takes the wrong branch: an access/ownership problem on one networkId is reported as a broken-identity problem for the whole session. Anything asserting the modeled ForbiddenError for a networkId the account cannot be shown to own fails against the emulator.

Fix: the refusal classification in the GetNetwork handler — the NetworkAccess::Unplaceable arm of handle() in services/service-com-amazonaws-wickr-wickradminapi/src/ops/get_network.rs — must return the permission-class refusal (ForbiddenError, 403) with the store's fixed "Access Denied" sentence, the same class the ownership boundary in src/service.rs already uses for a label it will not place, so every id this account cannot be shown to own is refused in one class. The module docs on get_network.rs that assert the 401 authentication class for this case must be corrected with it.

Traces: wickr-network-create-and-validation#task#3 (GetNetwork, expected 403, got 401; cluster size 1).

## Evidence
Replay cluster (trace set simparity-wire-aws-v1): fixture wickr-network-create-and-validation, step task#3, service wickr, operation GetNetwork, verdict mismatch, expected_status 403, actual_status 401, detail "status: expected 403, got 401", divergence_key "service=wickr|GetNetwork|status=403->401|keys=status" (only the status key diverged; the fixed "Access Denied" sentence matched).

Expected: HTTP 403 with the modeled ForbiddenError shape and the service's fixed denial sentence "Access Denied" (fixed text, no variable part).
Actual: HTTP 401 with UnauthorizedError and the same "Access Denied" sentence.

Source of the actual behavior: src/ops/get_network.rs maps NetworkAccess::Unplaceable -> UnauthorizedError(ACCESS_DENIED_MESSAGE); src/state.rs network_access() returns Unplaceable for any id neither live nor in deleted_networks; ACCESS_DENIED_MESSAGE = "Access Denied".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or replay fixture wickr-network-create-and-validation alone and watch step task#3.
2. Equivalently by hand: sigv4-sign a request to the wickr (admin.wickr) endpoint and call GET /networks/<8-digit-id> with an 8-digit networkId matching ^[0-9]{8}$ that no network of the account holds and that was never created/deleted in this emulator's state (e.g. 99999999).
3. Observe the response status: the emulator answers 401 with UnauthorizedError and message "Access Denied"; the recorded wire answers 403 with ForbiddenError and the same message.
