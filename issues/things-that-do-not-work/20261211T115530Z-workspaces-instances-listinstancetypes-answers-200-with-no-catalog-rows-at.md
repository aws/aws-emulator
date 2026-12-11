Issue-Source: trace-sweep-divergence
Issue-Trace: workspaces-instances-catalog-list-instance-types
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: workspaces-instances-catalog-list-instance-types
Issue-Shape-Id: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Key: workspaces-instances|ListInstanceTypes|2xx->2xx|$.InstanceTypes[*]
Issue-Finder-Service: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Trace-Services: com.amazonaws.workspacesinstances#EUCMIFrontendAPIService
Issue-Commit: 86148f76a627b524b4cdab1bd0d3ee4a9c507ff4

# ListInstanceTypes answers 200 with no catalog rows at $.InstanceTypes

> _Note: this issue was identified against the code base at commit `86148f76a627b524b4cdab1bd0d3ee4a9c507ff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypes

## Description
One cause.

Cause 1 of 1: ListInstanceTypes answers HTTP 200 with a well-formed ListInstanceTypesResponse whose required `InstanceTypes` member carries NONE of the WorkSpace Instance types the service supports — every catalogued row the recording reports ($.InstanceTypes[0] through $.InstanceTypes[596]) is absent from the served body, and the body offers no row in their place. Fixture workspaces-instances-catalog-list-instance-types, step task#1.

AWS: Smithy (services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/smithy-model/com-amazonaws-workspacesinstances-eucmifrontendapiservice.json) — ListInstanceTypes is @readonly, documented "Retrieves a list of instance types supported by Amazon WorkSpaces Instances, enabling precise workspace infrastructure configuration"; input { MaxResults: ListInstanceTypesMaxResults @range 1..600, NextToken: NextToken @length 1..2048 @sensitive, InstanceConfigurationFilter }, output { InstanceTypes: InstanceTypes @required, NextToken }, @paginated { items: InstanceTypes, pageSize: MaxResults, inputToken/outputToken: NextToken }; errors AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400). `InstanceTypes` is a list of `InstanceTypeInfo` { InstanceType: @length 1..64 @pattern ^([a-z0-9-]+)\.([a-z0-9]+)$ — "Unique identifier for the WorkSpace Instance type"; SupportedInstanceConfigurations: list of SupportedInstanceConfiguration { BillingMode: BillingMode [MONTHLY, HOURLY], PlatformType: PlatformTypeEnum [Windows, Windows BYOL, Linux/UNIX, Ubuntu Pro Linux, Red Hat Enterprise Linux, Red Hat BYOL Linux, SUSE Linux], Tenancy: InstanceConfigurationTenancyEnum [SHARED, DEDICATED] } }, documented as "all valid combinations of tenancy, platform type, and billing mode supported for the specific WorkSpace Instance type" / "the complete set of configuration options available for this instance type". The requirement is therefore: an unfiltered ListInstanceTypes reports the service's WHOLE supported instance-type catalog — one `InstanceTypeInfo` per supported `<family>.<size>` name, each carrying the complete cross product of the platform types, tenancies and billing modes that name supports — with a page bounded by `MaxResults` (default the modelled maximum 600) and a `NextToken` only when rows remain. Membership of the catalog is recorded behavior (the model enumerates no instance type): the recording for this step reports 597 rows, the first being `c5.12xlarge` with its full set of SupportedInstanceConfigurations (MONTHLY/HOURLY x SHARED/DEDICATED x the seven PlatformTypeEnum values). The literal row count and the individual names are what AWS publishes as supported, not a per-run value — the catalog is fixed service data, so the SAME rows must come back on every call and from every build.

Emulator: at task#1 the replay reports expected_status 200 and actual_status 200, verdict mismatch, with $.InstanceTypes[0] .. $.InstanceTypes[596] all `missing` and no entry served in their place — i.e. the 200 carries an InstanceTypes list that holds none of the catalogue's rows (empty, or not present at the modelled location at all). Representative line from the detail: `$.InstanceTypes[0]: missing (expected {'InstanceType': 'c5.12xlarge', 'SupportedInstanceConfigurations': [{'BillingMode': 'MONTHLY', 'PlatformType': 'Red Hat Enterprise Linux', 'Tenancy': 'DEDICATED'}, ...]})`. No `extra` entry is reported anywhere under $.InstanceTypes, so nothing was substituted for the missing rows: the whole catalog projection is lost.

Why: ListInstanceTypes is how a client discovers what it may pass as `InstanceType` to CreateWorkspaceInstance (and which billing mode/platform/tenancy combination that type admits). A 200 with an empty list is indistinguishable from "this service supports nothing here": a console or SDK caller renders an empty instance-type picker, a provisioning script that selects a type from the catalog selects nothing and either aborts or falls through to a hard-coded type, and validation logic built on the published combinations concludes every create is unsupported. Because the status is 200 and the shape is valid, no retry or error path triggers — the data simply is not there, and the failure is silent.

Fix: the ListInstanceTypes handler's catalog projection and the state that backs it — services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/ops/list_instance_types.rs (the resume_point / page_size / paginate chain over `crate::state::instance_type_catalog()`, narrowed by `InstanceConfigurationFilter` via `InstanceTypeSpec::supports`) and services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/state.rs (`instance_type_catalog`, `published_sizes`, `PUBLISHED_INSTANCE_TYPES`, `INSTANCE_TYPE_FAMILIES`), whichever of the two yields nothing at request time. Hypothesis: the catalog expansion produces zero rows (the family-times-size expansion yields nothing from the EC2 `InstanceType` enumeration it reads sizes out of), or the request's `InstanceConfigurationFilter` combination matches no row because the row's platform/tenancy sets are compared against tokens in a different spelling from the modelled enum values — neither the model nor the recording states which, so the mechanism is a hypothesis and only the empty result is observed. Whichever it is, the fix must make an unfiltered call report every supported `<family>.<size>` with its complete SupportedInstanceConfigurations set, in a stable order, within the MaxResults page bound.

Traces: workspaces-instances-catalog-list-instance-types#task#1 (ListInstanceTypes, expected 200 / got 200, $.InstanceTypes[0..596] all missing).

Not covered by the one open issue for this service, 20261208T162017Z-workspaces-instances-getworkspaceinstance-reports-a-managed-ec2-instance.md: that is GetWorkspaceInstance reporting the wrong managed EC2 instance id, a different operation and a different cause. Earlier ListInstanceTypes issues for this service (20261029T232536Z-..., 20261116T033416Z-..., 20261130T004817Z-...) are all in the resolved folder and therefore cover nothing: the catalog is empty again on this replay.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up: /__admin/health answered 200 and the data listener accepts): 9 fixtures replayed, 32 steps, 30 passed, 2 mismatched, 0 errored, 0 blocked, score 93.8%, bootstrap_signal false.

Cluster: service=workspaces-instances | ListInstanceTypes | status=200->200 | keys=$.InstanceTypes[0] .. $.InstanceTypes[596]
  fixture_id: workspaces-instances-catalog-list-instance-types
  step_key:   task#1
  verdict:    mismatch
  expected_status: 200   actual_status: 200
  detail (first line, verbatim): "$.InstanceTypes[0]: missing (expected {'InstanceType': 'c5.12xlarge', 'SupportedInstanceConfigurations': [{'BillingMode': 'MONTHLY', 'PlatformType': 'Red Hat Enterprise Linux', 'Tenancy': 'DEDICATED'}, {'BillingMode': 'HOURLY', 'PlatformType': 'Windows BYOL', 'Tenancy': 'SHARED'}, {'BillingMode': 'HOURLY', 'PlatformType': 'Red Hat BYOL Linux', 'Tenancy': 'SHARED'}, {'BillingMode': 'MONTHLY', 'PlatformType': 'Linux/UNIX', 'Tenancy': 'DEDICATED'}, ...]})"
  affected: [workspaces-instances-catalog-list-instance-types#task#1] (1)
  stub_path: (none)   owned_by: (none)

Expected: HTTP 200 with $.InstanceTypes carrying the service's whole supported instance-type catalog on one page — 597 InstanceTypeInfo rows in the recording, the first `c5.12xlarge`, each with its complete SupportedInstanceConfigurations cross product (BillingMode MONTHLY|HOURLY x Tenancy SHARED|DEDICATED x the PlatformTypeEnum values the type carries), and no NextToken because the catalog fits the modelled maximum page (MaxResults @range 1..600).
Actual:   HTTP 200 whose $.InstanceTypes carries none of those rows — all 597 expected indices report `missing` and no `extra` row is reported at any index, so the list is empty/absent rather than merely different, reordered or short-paged.

Model evidence (smithy_query, model_path services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/smithy-model/com-amazonaws-workspacesinstances-eucmifrontendapiservice.json):
  ListInstanceTypes: @readonly; input { MaxResults (range 1..600), NextToken (len 1..2048, sensitive), InstanceConfigurationFilter }; output { InstanceTypes @required, NextToken }; @paginated items=InstanceTypes, pageSize=MaxResults; errors AccessDeniedException 403 / InternalServerException 500 / ThrottlingException 429 / ValidationException 400.
  shape InstanceTypes: list of InstanceTypeInfo.
  shape InstanceTypeInfo: { InstanceType (len 1..64, ^([a-z0-9-]+)\.([a-z0-9]+)$), SupportedInstanceConfigurations — "Lists all valid combinations of tenancy, platform type, and billing mode supported for the specific WorkSpace Instance type" }.
  shape SupportedInstanceConfiguration: { BillingMode, PlatformType, Tenancy }.
  shape BillingMode: enum [MONTHLY, HOURLY]; shape PlatformTypeEnum: enum [Windows, Windows BYOL, Linux/UNIX, Ubuntu Pro Linux, Red Hat Enterprise Linux, Red Hat BYOL Linux, SUSE Linux]; shape InstanceConfigurationTenancyEnum: enum [SHARED, DEDICATED].
  Catalog MEMBERSHIP is not modelled (no instance type is enumerated), so the row set is recorded behavior — the recording's 597 rows.

Code path (citations only): services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/ops/list_instance_types.rs:184-223 (resume_point -> page_size -> paginate over crate::state::instance_type_catalog(), filtered by InstanceTypeSpec::supports, projected by InstanceTypeSpec::info); services/service-com-amazonaws-workspacesinstances-eucmifrontendapiservice/src/state.rs:917-934 (instance_type_catalog, the OnceLock expansion of INSTANCE_TYPE_FAMILIES x published_sizes), state.rs:494-500 (published_sizes), state.rs:471-472 (PUBLISHED_INSTANCE_TYPES, read from the ec2 crate's generated InstanceType values), state.rs:522-907 (INSTANCE_TYPE_FAMILIES), state.rs:389-448 (supports / supported_configurations / info), state.rs:2376-2428 (page_size, paginate).

## Steps to Reproduce
1. git clone the project and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Replay fixture workspaces-instances-catalog-list-instance-types and stop at step task#1 — the ListInstanceTypes call for the supported instance-type catalog.
4. Inspect the 200 response body's $.InstanceTypes: count its entries and look up the first row.
5. Observed: the list carries none of the catalogued rows — the replay reports $.InstanceTypes[0] .. $.InstanceTypes[596] all `missing` and no entry served in their place, so a client sees an empty supported-instance-type catalog. Expected: every supported <family>.<size> row, starting at c5.12xlarge, each with its complete SupportedInstanceConfigurations set, on one page within MaxResults (default 600) and with no NextToken.
