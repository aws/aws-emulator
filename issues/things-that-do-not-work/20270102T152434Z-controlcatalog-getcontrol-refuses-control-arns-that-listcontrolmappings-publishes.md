Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: controlcatalog.control-mapping-control-arn-resolves-via-get-control
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|GetControl|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: e5163d495ad70a292a7d73422a4de199b6f5cacb

# controlcatalog GetControl refuses control ARNs that ListControlMappings publishes, so the mapping -> control join is broken

> _Note: this issue was identified against the code base at commit `e5163d495ad70a292a7d73422a4de199b6f5cacb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetControl

## Description
REOPENS 20261206T113223Z-controlcatalog-getcontrol-serves-an-incomplete-control-catalog-unknown.md: its fix left the call refused. That issue (resolution PARTIAL) claimed to make GetControl resolve the published control set; GetControl still answers 404 ResourceNotFoundException for control ARNs this very emulator hands the caller out of ListControlMappings, so the call is still refused for controls the catalog itself advertises. This is not reported as a new defect class.

This issue carries 1 cause, on service controlcatalog.

Cause 1 of 1: every ControlArn that ListControlMappings returns must resolve through GetControl; the emulator serves mapping rows naming controls GetControl says do not exist.
  Failing check ids: controlcatalog.control-mapping-control-arn-resolves-via-get-control.
  AWS: Smithy (services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json): ListControlMappings -> POST /list-control-mappings, output ListControlMappingsResponse.ControlMappings (target ControlMappings, list) @required, each ControlMapping carrying a required ControlArn (pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$). GetControl -> POST /get-control, http code 200, input ControlArn @required, output Arn/Name/Description/Behavior/RegionConfiguration @required plus Aliases, Severity, Implementation, ParameterRequirementSummary, Parameters, CreateTime, GovernedResources, GovernedProviders; errors AccessDeniedException(403), ValidationException(400), ResourceNotFoundException(404), ThrottlingException(429), InternalServerException(500). The Control Catalog is one published, account- and Region-independent catalog: a mapping row is a published fact ABOUT a control in that same catalog, and ResourceNotFoundException is modeled only for an ARN the catalog holds no control under. So in AWS every ControlArn read out of ListControlMappings answers GetControl with HTTP 200 and that control's record; referential integrity between the mapping collection and the control collection holds for every row.
  Emulator: the check harvests ControlArn values from ListControlMappings pages (200, rows served) and calls GetControl on each; at least one of them is refused with HTTP 404 ResourceNotFoundException, message "AWS Control Tower cannot find a control with the ControlArn value that you provided." (that sentence is the handler's one fixed not-found text and carries no variable part; it is the right wording only for an ARN the catalog genuinely holds no control under, which is not the case for an ARN the emulator itself just published in a mapping row). The checkout shows the refusal is designed in rather than accidental: services/service-com-amazonaws-controlcatalog-controlcatalog/src/state/published_control_mappings.rs (module doc, "A mapping set is published per control ARN, not per control record", lines 32-46) records mapping sets under bare opaque identifiers via PublishedControlRef::Identifier for controls the crate holds no record of, and services/service-com-amazonaws-controlcatalog-controlcatalog/src/state.rs exposes exactly that set as mapping_only_control_arns() (lines 65-78) — "the ARN of every control this catalog records a published mapping set for but holds no published record of". GetControl's lookup (src/ops/get_control.rs, the state.resolve_control(&input.control_arn) else-branch; resolve_control at src/state.rs lines 341-353) therefore falls through to the 404 for those ARNs.
  Why: the mapping collection is how a client discovers which controls satisfy a framework requirement or implement a common control; the normal flow is list mappings, then GetControl each ControlArn to read Behavior, Implementation, Parameters and RegionConfiguration before enabling it. Against the emulator that flow raises ResourceNotFoundException mid-walk: a client concludes the control was removed from the catalog, prunes it from its inventory, or aborts the enablement run. No retry helps, and nothing in the mapping response warns the caller that some of the ARNs it returns are unresolvable.
  Fix: the seeded catalog behind both handlers — the control table in src/state/published_controls.rs, read by GetControl through src/state.rs::resolve_control — must hold a published record for every control ARN the published mapping table names, i.e. src/state.rs::mapping_only_control_arns() must be empty, so that the 404/ResourceNotFoundException path in src/ops/get_control.rs is reached only for an ARN the catalog genuinely publishes no control under. GetControl's lookup and its not-found wording need no change; what is missing is the control records for the ARNs ListControlMappings already serves.
  Traces: behavioral check controlcatalog.control-mapping-control-arn-resolves-via-get-control.

Related open issue, which does NOT cover this cause: 20261226T183645Z-controlcatalog-getcontrol-serves-a-catalog-that-omits-published.md is bound to the wire fixture controlcatalog-catalog-get-control (its own hard-coded ARN list and DeployableRegions keys) and carries no behavioral replay key for the mapping->control join; it would be closed by seeding only the ARNs that fixture addresses, which leaves the mapping-only ARNs of this cause still refused. The earlier GetControl 404 issue 20261130T100517Z-controlcatalog-getcontrol-returns-404-resourcenotfoundexception-for-every-published.md is marked fixed.

## Evidence
Behavioral check controlcatalog.control-mapping-control-arn-resolves-via-get-control (group data-integrity), verdict [error]:

  botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetControl operation: AWS Control Tower cannot find a control with the ControlArn value that you provided.
  raised at client.py:1100 _make_api_call, i.e. the emulator answered HTTP 404 with error code ResourceNotFoundException.

What the check did, in order:
  1. ListControlMappings, paging with MaxResults=100 until NextToken is exhausted or 25 distinct ControlArn values are collected -> HTTP 200, rows returned (the mapping list is served).
  2. GetControl(ControlArn=<each collected ControlArn>) -> one of those ARNs is answered HTTP 404 ResourceNotFoundException instead of 200 with the control record.

Expected (AWS): HTTP 200 for every ControlArn surfaced by ListControlMappings, with the response echoing the requested ARN in Arn and carrying a non-empty Name (both @required output members).
Actual (emulator): HTTP 404, error code ResourceNotFoundException, message "AWS Control Tower cannot find a control with the ControlArn value that you provided." The message's text is entirely fixed — it interpolates nothing from the request — and matches AWS's wording for a genuinely unknown ARN; the divergence is the refusal itself, for an ARN the same emulator published in a mapping row.

Not an environment artifact: no host, port, request id, generated identifier or clock value is involved. The control ARNs are global published catalog identifiers the emulator itself emitted moments earlier in the same run, and the diverging values are a modeled HTTP status and a modeled error code.

Corroborating code in the checkout (citations, not a patch):
  services/service-com-amazonaws-controlcatalog-controlcatalog/src/state.rs:65-78 — mapping_only_control_arns(): "The ARN of every control this catalog records a published mapping set for but holds no published record of ... ListControlMappings answers these ARNs from their recorded rows while ListControls and GetControl, which report a control's published record, do not reach them."
  services/service-com-amazonaws-controlcatalog-controlcatalog/src/state/published_control_mappings.rs:32-46 — a mapping set is recorded per control ARN (PublishedControlRef::Identifier) even where the crate holds no control record.
  services/service-com-amazonaws-controlcatalog-controlcatalog/src/state.rs:341-353 — resolve_control returns None for such an ARN, which src/ops/get_control.rs turns into the 404.

## Steps to Reproduce
Prerequisite: the emulator is built and serving, and controlcatalog is bootstrapped (it answers 76/78 behavioral checks).

1. Replay behavioral check controlcatalog.control-mapping-control-arn-resolves-via-get-control.
2. Equivalently, by hand against the emulator's controlcatalog endpoint:
   a. POST /list-control-mappings with {"MaxResults": 100}, following NextToken, and collect every ControlMappings[*].ControlArn value (HTTP 200).
   b. For each collected ARN, POST /get-control with {"ControlArn": "<arn>"}.
3. Observe that at least one ARN from step (a) is answered HTTP 404 ResourceNotFoundException ("AWS Control Tower cannot find a control with the ControlArn value that you provided.") instead of HTTP 200 with Arn echoing the requested ARN and a non-empty Name.
4. Cross-check against the checkout: the refused ARNs are exactly those reported by src/state.rs::mapping_only_control_arns() — mapping sets recorded with no corresponding control record.

After a fix, re-replay controlcatalog.control-mapping-control-arn-resolves-via-get-control; it must pass before the issue is submitted.
