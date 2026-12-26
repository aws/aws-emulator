Issue-Source: trace-sweep-divergence
Issue-Trace: cloudwatchomni-omni-slo-lifecycle
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudwatchomni-omni-slo-lifecycle cloudwatchomni-slo-batch-report cloudwatchomni-slo-partial-update-and-revision
Issue-Shape-Id: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Key: cloudwatchomni|CreateOmniSlo|2xx->2xx|$.slo.sloArn
Issue-Key: cloudwatchomni|GetOmniSlo|2xx->2xx|$.slo.sloArn
Issue-Key: cloudwatchomni|GetOmniSlo|2xx->2xx|$.slo.state.noDataReason
Issue-Key: cloudwatchomni|ListOmniSlos|2xx->2xx|$.items[*].sloArn
Issue-Key: cloudwatchomni|ListOmniSlos|2xx->2xx|$.items[*].state.noDataReason
Issue-Key: cloudwatchomni|GetOmniSlo|4xx->4xx|$.message
Issue-Key: cloudwatchomni|UpdateOmniSlo|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Trace-Services: com.amazonaws.cloudwatchomni#CloudWatchOmniFrontend
Issue-Commit: 07804ab69080caee43ef01ed3930b00bf10ecb9b

# cloudwatchomni OmniSlo ARNs use resource type slo instead of omni-slo, state omits noDataReason, and not-found messages are reworded

> _Note: this issue was identified against the code base at commit `07804ab69080caee43ef01ed3930b00bf10ecb9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOmniSlo

## Description
Seven distinct causes in the cloudwatchomni emulator's OmniSlo surface, all grounded in replayed wire fixture steps: the ARN this service mints for an SLO names the wrong resource type on every writer and every reader, the SLO state structure drops its noDataReason member on read, and the ResourceNotFoundException message for an absent SLO is reworded. Each must be closed before this issue is done.

Shared background. Smithy: the service's awsService.arnNamespace is `cloudwatch` and its sdkId is `CloudWatchOmni`; OmniSlo.sloArn and OmniSloSummary.sloArn are both required, target Arn (@length 1..2048, pattern ^arn:.+$), documented as "The Amazon Resource Name (ARN) of the SLO". The recordings show this service's SLO ARN is of the form `arn:aws:cloudwatch:<region>:<account>:omni-slo/<sloId>` — fixed text `arn:aws:cloudwatch:`, then the region and the 12-digit account of the caller, then the literal resource type `omni-slo/`, then the 32-hex sloId (SloId: @length 32, pattern ^[0-9a-f]{32}$) of the SLO being addressed. The emulator instead emits the resource type `slo/`, which is the resource type of the separate CloudWatch Application Signals SLO resource, not of an Omni SLO.

Cause 1 of 7: CreateOmniSlo returns an sloArn whose resource type is not the Omni SLO resource type.
AWS: Smithy: CreateOmniSlo output CreateOmniSloOutput {slo: OmniSlo, required}, whose sloArn is required; the ARN's resource type is `omni-slo` as described above.
Emulator: the create succeeds (HTTP 200) but `$.slo.sloArn` is emitted with resource type `slo/` — the shape assertion on the ARN fails, since the returned value has the form arn:aws:cloudwatch:<region>:<account>:slo/<sloId> where the Omni resource type is required.
Why: the ARN is the handle a client stores, tags, passes to resource-group and tagging APIs, and writes into IAM policies and CloudFormation outputs. An ARN naming the wrong resource type does not resolve, and an IAM policy written from it authorizes a different resource class, so authorization decisions and any cross-service reference built from the create response are wrong from the first call.
Fix: the ARN construction for Omni SLOs in CreateOmniSlo's handler/state write for services/service-com-amazonaws-cloudwatchomni-cloudwatchomnifrontend — the resource-type segment, which must be shared by every reader below.
Traces: cloudwatchomni-omni-slo-lifecycle#task#4 (cluster also covers cloudwatchomni-slo-batch-report#task#4 and cloudwatchomni-slo-partial-update-and-revision#task#4).

Cause 2 of 7: GetOmniSlo returns the wrong-resource-type sloArn and omits state.noDataReason.
AWS: Smithy: GetOmniSlo (@readonly) output {slo: OmniSlo, required}; OmniSlo.state targets SloStateInfo {value (required, SloState enum OK|WARNING|CRITICAL|NODATA), noDataReason (SloNoDataReason), transitionedAt, stateTransitionMeasurement}. SloStateInfo.noDataReason is documented "Why the SLO cannot be measured. Set only when the state is NODATA", and SloNoDataReason is documented as an open string whose current values include `INITIALIZING` ("the SLO, or its updated SLI, has not produced its first measurement yet") and `NO_SLI_DATA`. A freshly created SLO is in state NODATA and so reports a noDataReason alongside it.
Emulator: HTTP 200, but `$.slo.sloArn` carries the `slo/` resource type instead of `omni-slo/`, and `$.slo.state.noDataReason` is missing (None) even though the state is NODATA.
Why: a client cannot distinguish an SLO that has simply not been measured yet from one whose SLI is returning no data — the two are the documented INITIALIZING and NO_SLI_DATA reasons and they call for opposite responses (wait vs. fix the SLI). Dashboards and alarm suppression keyed on the reason show nothing at all.
Fix: the OmniSlo serializer/state read for GetOmniSlo — the ARN resource type (shared with cause 1) and the population of SloStateInfo.noDataReason whenever the state is NODATA.
Traces: cloudwatchomni-omni-slo-lifecycle#task#5.

Cause 3 of 7: ListOmniSlos summaries carry the same wrong-resource-type ARN and also drop state.noDataReason.
AWS: Smithy: ListOmniSlos (@readonly, @paginated) output {items: OmniSloSummaryList, required; nextToken}; OmniSloSummary.sloArn is required and OmniSloSummary.state targets the same SloStateInfo, documented "The current state of the SLO. Absent when the SLO has not been evaluated yet" — so a summary of an evaluated-as-NODATA SLO reports the reason exactly as GetOmniSlo does.
Emulator: HTTP 200, but `$.items[0].sloArn` uses resource type `slo/` and `$.items[0].state.noDataReason` is missing (None).
Why: the list page is the cheap read a client uses to avoid a GetOmniSlo per item, so a summary that neither carries a resolvable ARN nor explains a NODATA state forces a per-item GetOmniSlo that is itself wrong (cause 2), and list-then-act workflows act on unusable ARNs.
Fix: the OmniSloSummary serializer for ListOmniSlos — same ARN resource type and same noDataReason population as cause 2.
Traces: cloudwatchomni-omni-slo-lifecycle#task#6.

Cause 4 of 7: GetOmniSlo's ResourceNotFoundException message is reworded, so it no longer matches AWS's not-found wording for an SLO.
AWS: Smithy: GetOmniSlo models ResourceNotFoundException at HTTP 404 ("The specified resource does not exist", members message (required), resourceType, resourceId, errorCode). The recording shows the message as `SLO '<sloId>' does not exist.` — the fixed text is `SLO '`, `' does not exist.` including the single quotes and the trailing period; the only variable part is the 32-hex sloId taken from the request.
Emulator: the status is right (404) but `$.message` reads `SLO not found: <sloId>` — different fixed text, different punctuation, and the id placed after a colon rather than quoted.
Why: clients and operators match on these messages (log alerting, test assertions, user-facing error surfacing). A reworded message means a caller's not-found detection by message does not fire, and a message surfaced to an end user differs from every other AWS not-found error of the same class.
Fix: the ResourceNotFoundException message construction in GetOmniSlo's handler/error mapping.
Traces: cloudwatchomni-omni-slo-lifecycle#task#8 (cluster also covers cloudwatchomni-slo-batch-report#task#11 and cloudwatchomni-slo-partial-update-and-revision#task#12).

Cause 5 of 7: a second GetOmniSlo read path returns the wrong-resource-type sloArn.
AWS: as cause 2 — every GetOmniSlo response carries sloArn with the `omni-slo` resource type, regardless of which space or which SLO is read.
Emulator: HTTP 200 with `$.slo.sloArn` of the form arn:aws:cloudwatch:<region>:<account>:slo/<sloId> instead of :omni-slo/<sloId>.
Why: as cause 1 — this is the read a client actually stores the ARN from after a batch report or a partial update, so the unusable ARN propagates into tagging, IAM and downstream references even when the client never looked at the create response.
Fix: same ARN resource-type construction as cause 1, verified on the GetOmniSlo read path for every space.
Traces: cloudwatchomni-slo-batch-report#task#6 (cluster also covers cloudwatchomni-slo-partial-update-and-revision#task#6 and #task#8).

Cause 6 of 7: UpdateOmniSlo's ResourceNotFoundException message is reworded the same way.
AWS: Smithy: UpdateOmniSlo (@idempotent, input {spaceId required, sloId required @length 32 pattern ^[0-9a-f]{32}$, name, description, serviceAttributes, sli, objective}, empty output) models ResourceNotFoundException at HTTP 404. Updating an SLO that does not exist is refused with the same wording as cause 4: `SLO '<sloId>' does not exist.`, fixed text around a quoted sloId taken from the request.
Emulator: 404 with `$.message` = `SLO not found: <sloId>`.
Why: as cause 4, and worse for an update: a reconciler that classifies "does not exist" from the message to decide between creating and updating cannot classify this refusal, so it neither creates the missing SLO nor reports a clean error.
Fix: the ResourceNotFoundException message construction in UpdateOmniSlo's handler/error mapping — it should share the single not-found formatter with GetOmniSlo rather than carry its own text.
Traces: cloudwatchomni-slo-partial-update-and-revision#task#9 (cluster also covers that fixture's task#13).

Cause 7 of 7: a second ListOmniSlos path returns the wrong-resource-type ARN in its summaries.
AWS: as cause 3 — OmniSloSummary.sloArn is required and uses the `omni-slo` resource type on every list page, including the page read back after a partial update bumps the SLO's revision.
Emulator: HTTP 200 with `$.items[0].sloArn` carrying resource type `slo/`.
Why: as cause 1/3 — listing after an update is the natural way to confirm a change landed, and the ARN it reports cannot be used against any other API.
Fix: same ARN resource-type construction as cause 3, on the post-update list path.
Traces: cloudwatchomni-slo-partial-update-and-revision#task#10.

## Evidence
Cause 1: CreateOmniSlo 200/200 — $.slo.sloArn: value_mismatch (expected an ARN of the documented Omni SLO shape, got 'arn:aws:cloudwatch:us-west-2:000000000000:slo/<sloId>'; the resource type is 'slo' where 'omni-slo' is required). 3 steps.
Cause 2: GetOmniSlo 200/200 — $.slo.sloArn: expected 'arn:aws:cloudwatch:<region>:<account>:omni-slo/<sloId>', got 'arn:aws:cloudwatch:us-west-2:000000000000:slo/<sloId>'; $.slo.state.noDataReason: missing (expected present, got None).
Cause 3: ListOmniSlos 200/200 — $.items[0].sloArn: expected ':omni-slo/<sloId>', got ':slo/<sloId>'; $.items[0].state.noDataReason: missing (got None).
Cause 4: GetOmniSlo 404/404 — $.message: expected "SLO '<sloId>' does not exist.", got 'SLO not found: <sloId>'. 3 steps.
Cause 5: GetOmniSlo 200/200 — $.slo.sloArn: expected ':omni-slo/<sloId>', got ':slo/<sloId>'. 3 steps.
Cause 6: UpdateOmniSlo 404/404 — $.message: expected "SLO '<sloId>' does not exist.", got 'SLO not found: <sloId>'. 2 steps.
Cause 7: ListOmniSlos 200/200 — $.items[0].sloArn: expected ':omni-slo/<sloId>', got ':slo/<sloId>'.
(The concrete region 'us-west-2', account '000000000000' and the 32-hex sloIds above are this run's values filling the template; the requirement is the resource-type segment and the message's fixed text, not those values.)

## Steps to Reproduce
1. Replay fixture cloudwatchomni-omni-slo-lifecycle. At task#4 CreateOmniSlo returns slo.sloArn with resource type 'slo' instead of 'omni-slo' (cause 1). At task#5 GetOmniSlo returns the same wrong ARN and omits slo.state.noDataReason for a NODATA SLO (cause 2). At task#6 ListOmniSlos repeats both defects in items[0] (cause 3). At task#8 GetOmniSlo for a deleted/absent sloId answers 404 with message 'SLO not found: <sloId>' instead of "SLO '<sloId>' does not exist." (cause 4).
2. Replay cloudwatchomni-slo-batch-report and read task#6: GetOmniSlo returns slo.sloArn with the 'slo' resource type (cause 5).
3. Replay cloudwatchomni-slo-partial-update-and-revision: task#9 UpdateOmniSlo against an absent sloId answers 404 'SLO not found: <sloId>' instead of "SLO '<sloId>' does not exist." (cause 6); task#10 ListOmniSlos after the partial update returns items[0].sloArn with the 'slo' resource type (cause 7).
4. Re-replay the fixture#step bindings in Issue-Trace/Issue-Step and trace_ids to confirm all seven causes.
