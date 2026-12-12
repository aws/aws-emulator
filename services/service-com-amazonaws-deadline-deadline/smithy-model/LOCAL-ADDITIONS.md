# Local additions to the Smithy model snapshot

`com-amazonaws-deadline-deadline.json` in this directory is a snapshot of the published AWS
Deadline Cloud model and is kept EXACTLY as shipped: it is a third-party artefact consumed at
build time by `#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of
the crate's source and lost on the next refresh of the snapshot.

One shape of this service differs on the wire from what the snapshot declares. The
declaration that carries it lives in this crate's own source and names a small overlay model
beside the snapshot (`local-additions.json`), so it is generated the same way every modelled
shape is — one member list, one set of constraint traits, no hand-written schema, serializer
or validator. The same mechanism is used by
`services/service-com-amazonaws-cloudwatchlogs-logs-20140328`
(`smithy-model/local-additions.json` + `src/ops/types/shared_types.rs`) and by
`services/service-com-amazonaws-codedeploy-codedeploy-20141006`.

## A `ConflictException`'s `context` carries a list, not only strings

- **What AWS does**: the 409 the worker-facing data plane answers when the status a worker is
  in does not permit the call states, in `context`, both the status the worker is in and
  `validStatuses` — the `WorkerStatus` values the call WOULD have been accepted in — and the
  recorded body carries that second entry as a JSON LIST, so a client reads the statuses as
  values rather than parsing them out of one string.
- **What the snapshot declares**: `ExceptionContext` as `map<String, String>`, whose value can
  carry no list at all, so the entry could not be stated in the shape the wire carries.
- **Where it is declared**: `src/ops/types/shared_types.rs`, naming `local-additions.json`,
  which restates `ConflictException` against the snapshot's own member targets and
  `@required` markings — `message`, `reason`, `resourceId`, `resourceType` and `context`,
  under `@error("client")` and `@httpError(409)` — with the map's value a `Document`. The
  crate's other exception shapes keep the snapshot's string-valued `context`, which is all
  their recorded refusals carry.

## What else is in the overlay

Only the shapes that member list targets, and only as much of each as codegen reads:
`ExceptionContext` (restated with a `Document` value), `ConflictExceptionReason` with the five
values the snapshot spells, and `String`.

`tests/all/worker_scheduler_lifecycle.rs` pins it on the wire — the refusal of each
worker-facing call in each status that does not permit it, asserted against the status and the
list of accepted statuses the handlers decide on. If the snapshot is ever refreshed with a
`context` the wire's values fit, the local declaration should give way to it: drop the
`model = …` argument from that declaration and delete this file with the overlay.
