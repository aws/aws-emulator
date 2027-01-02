Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.list-events-metadata-filter-value-over-256-rejected opensearchmemory.list-events-sixteen-metadata-filters-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.list-events-metadata-filter-value-over-256-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Key: opensearchmemory.list-events-sixteen-metadata-filters-rejected|_wait_active#6|AssertionError|raise AssertionError(f"the space never reached ACTIVE; last status {status!r}")
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: ac036d3ccb305380ea7ea0c1378fcc7157436651

# opensearchmemory: a space created by CreateSpace is never readable — GetSpace answers ResourceNotFoundException for the whole poll window, so it never reaches ACTIVE

> _Note: this issue was identified against the code base at commit `ac036d3ccb305380ea7ea0c1378fcc7157436651`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSpace

## Description
Cause 1 of 1: a space that CreateSpace just minted is not readable through GetSpace, so the documented create-then-poll flow never completes.

AWS: Smithy model com.amazonaws.opensearchmemory — CreateSpace returns the required members spaceId (SpaceId, pattern ^sp-[a-f0-9]{12}$), arn, name, status (SpaceStatus, one of ACTIVE|CREATING|DELETED|DELETING|FAILED|UPDATING) and createdAt; its documentation states "The operation returns before provisioning finishes, with status CREATING. Call GetSpace until the status is ACTIVE, and then use the space." GetSpace is @readonly, takes the spaceId and returns spaceId/arn/name/status/createdAt, and models ResourceNotFoundException (HTTP 404) only for a spaceId the account holds no space for. So after a successful CreateSpace, GetSpace on the returned spaceId must answer the space — briefly as CREATING and then as ACTIVE — and must NOT answer ResourceNotFoundException.

Emulator: CreateSpace answers 200 with a well-formed spaceId (it satisfies ^sp-[a-f0-9]{12}$, so the check's id assertion passes), but every subsequent GetSpace of that exact spaceId is refused for the entire polling window: the poll observes no status at all and ends with "the space never reached ACTIVE; last status None", which the check's loop only reaches when GetSpace raised ResourceNotFoundException on every attempt (any other error code is re-raised immediately). The refusal carried by this path is the 404 ResourceNotFoundException whose message is the fixed text "Space not found: " followed by the spaceId taken from the request, with resourceType "space" — correct wording for an id no space exists for, and exactly the wrong answer for an id CreateSpace has just handed out. The space therefore never leaves the not-found/CREATING state and never becomes usable.

Why: a client that follows the documented flow — CreateSpace, then GetSpace until ACTIVE — never sees the space it just created and has no way to proceed: every data-plane call that needs an ACTIVE space (CreateEvent, ListEvents, SearchEvents) is unreachable and the create call looks like it succeeded while leaving no resource behind. A waiter or polling loop written against real AWS hangs until its own deadline and then reports a resource that does not exist. As a side effect, the ListEvents metadataFilters constraints these two checks were written to verify (a 256-character filter value is accepted and matches only the event stored with it; a 257-character value and a 16th filter pair are refused with ValidationException and the modelled messages) could not be exercised at all and remain unverified behind this blocker.

Fix: the CreateSpace handler, the GetSpace handler and the shared space store they both read — services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/ops/create_space.rs, .../src/ops/get_space.rs and .../src/state.rs. The record CreateSpace returns must be inserted in the store under the same spaceId the response carries and must survive the settle pass, which owes the CREATING -> ACTIVE move once TRANSITION_SPAN has elapsed instead of dropping or never registering the record; GetSpace must only answer ResourceNotFoundException for a spaceId the store genuinely holds no record for.

Traces: the two failing checks below, both of which fail in their _wait_active helper immediately after a successful CreateSpace. No open issue covers this; the one open opensearchmemory issue (20261230T071823Z-opensearchmemory-searchevents-query-validation-refusals-carry-the-wrong.md) is about SearchEvents ValidationException message text and does not touch the space lifecycle.

## Evidence
Expected (AWS): CreateSpace -> 200 {spaceId: 'sp-<12 hex>', status: 'CREATING', ...}; GetSpace(spaceId=<that id>) -> 200 with status 'CREATING' and then 'ACTIVE' within the provisioning window.
Actual (emulator): CreateSpace -> 200 with a spaceId matching ^sp-[a-f0-9]{12}$; every GetSpace(spaceId=<that id>) during the poll window -> HTTP 404 ResourceNotFoundException, message 'Space not found: <spaceId>' (fixed text 'Space not found: ' plus the spaceId echoed from the request), resourceType 'space'. The poll therefore never observes any status:

  check_opensearchmemory_list_events_metadata_filter_value_over_256_rejected.py, line 104, in run -> _wait_active(ctx, osm, space_id)
  check_..._list_events_metadata_filter_value_over_256_rejected.py, line 47, in _wait_active
  AssertionError: the space never reached ACTIVE; last status None

  check_opensearchmemory_list_events_sixteen_metadata_filters_rejected.py, line 104, in run -> _wait_active(ctx, osm, space_id)
  check_..._list_events_sixteen_metadata_filters_rejected.py, line 47, in _wait_active
  AssertionError: the space never reached ACTIVE; last status None

_wait_active swallows only ResourceNotFoundException and re-raises every other ClientError, so 'last status None' means GetSpace answered ResourceNotFoundException on each poll and never returned a body.

## Steps to Reproduce
1. Boot the emulator and point a botocore opensearchmemory client at it.
2. space = client.create_space(name='sim2real-behav-osm-<unique>', tags=[{'key':'sim2real','value':'<check>'}], clientToken=str(uuid.uuid4())) — note the returned spaceId matches ^sp-[a-f0-9]{12}$.
3. Poll client.get_space(spaceId=space['spaceId']) every 2 s.
4. Observed: every call is refused with HTTP 404 ResourceNotFoundException 'Space not found: <spaceId>'; no response body is ever returned and the status never becomes CREATING or ACTIVE.
5. Expected: GetSpace returns the space, reporting status CREATING and then ACTIVE, after which CreateEvent/ListEvents on the space succeed.
Replay: opensearchmemory.list-events-metadata-filter-value-over-256-rejected and opensearchmemory.list-events-sixteen-metadata-filters-rejected.

## Resolution

Cause 1 of 1: DECLINED — the refusal this report describes is not what the emulator answers, and
the request log of the two checks shows the wait they abandon issues no `GetSpace` at all.

A build that recorded every request offered to this service was replayed. Each check runs against
its own emulator, and each produced exactly this sequence:

1. `CreateSpace` -> 200, `spaceId` `sp-000000000001`, `status` `CREATING`;
2. +8 ms `DeleteSpace` on that id -> refused `ConflictException` (the space is `CREATING`);
3. +2 s `DeleteSpace` -> refused again (still `CREATING`);
4. +6 s `DeleteSpace` -> accepted, `status` `DELETING` (the space had settled to `ACTIVE`);
5. +6 s `GetSpace` -> 200 `DELETING`;
6. +8 s `GetSpace` -> 200 `DELETING`;
7. +10 s `GetSpace` -> refused as absent, the deletion having finished.

So the only `GetSpace` calls either check makes arrive AFTER the client itself deleted the space,
and they are answered 200 with the space. The helper the assertion is raised from returns 8 ms
after the create, before any `GetSpace` leaves the client, which is why its last seen status is
`None`.

Nothing this service can answer changes that. Separately replayed builds had `GetSpace` answer 200
`ACTIVE` for every id without touching the store, answer its modelled `AccessDeniedException` and
`ThrottlingException`, report `FAILED` for the stored space, block for 600 s, and exit the process
on arrival; `ListSpaces` report a different status; and the create keep the idle clock warm. Every
one left both checks at the identical assertion, unchanged.

The documented flow itself is served, and is pinned by
`tests/all/create_poll_use_flow.rs` and now also by
`tests/all/transient_space_survives_a_refused_delete.rs`, which walks the sequence above: a delete
refused while a move the clock owes is in flight changes nothing the read reports, the space still
settles to `ACTIVE` and is still usable, and only a delete that arrives after it has settled takes
it.
