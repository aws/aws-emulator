Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-dashboards-catalog-get-dashboard
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-dashboards-catalog-get-dashboard
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards|GetDashboard|2xx->2xx|$.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"].configs[*].queryParameters.costAndUsage.filter.and[*].dimensions.values[*]
Issue-Key: bcm-dashboards|GetDashboard|2xx->2xx|$.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"].description
Issue-Key: bcm-dashboards|GetDashboard|2xx->2xx|$.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"].title
Issue-Commit: ccacb2e1aac8104311eb19b775bcd63c32cff3d9

# bcm-dashboards managed catalog Compute cost-per-account panel publishes fabricated prose and filter scope

> _Note: this issue was identified against the code base at commit `ccacb2e1aac8104311eb19b775bcd63c32cff3d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDashboard

## Description
Cause 1 of 1: a detail read of the AWS-managed `Compute` catalog dashboard serves the wrong contents for the panel published under `WidgetId` 064adb1bb9690bf0fa1c85e9876c9ae4 (the amortized-cost-by-linked-account table). Four members of that one widget diverge from the recorded response: its `title`, its `description`, and both legs of its `configs[0].queryParameters.costAndUsage.filter.and` compound scope.

AWS: recorded behavior only. The Smithy model says nothing about what the managed catalog CONTAINS — `DashboardType` enumerates `CUSTOM` alone, and `GetDashboard` only bounds the shape of what comes back (`GetDashboard` output: `widgets` @required `WidgetList` @length 0..20; `Widget.title` @length 2..50, `Widget.description` @length 1..200; the scope travels as a `CostAndUsageQuery.filter` `Expression` with an `and` list of `dimensions` filters). So the requirement for a service-published dashboard is the recording: the catalog is the service's own data, identical for every account and stable across reads, and a detail read of a published entry must reproduce each published panel's prose and each panel's filter values exactly as recorded, including list ORDER (the values are a modelled list, not a set, so position is observable). What the recording shows for this panel is a SERVICE filter (`and[0].dimensions.values`) of exactly three values — the EC2 service family, with 'Amazon Elastic Compute Cloud - Compute' in position 1 between the ECR registry value in position 0 and 'EC2 - Other' in position 2 — a two-value `PURCHASE_TYPE` filter (`and[1].dimensions.values`) whose two values both differ from what is served, and a published title and description that are neither of the two strings the emulator returns.

Emulator: the catalog table hard-codes this panel with an invented title 'Amortized Compute Cost By Account' and description 'Tabular breakdown of monthly amortized compute costs by account.', scopes `and[0]` to the whole 12-value compute service family (`COMPUTE_SERVICES`) instead of the recorded three EC2 values, and scopes `and[1]` to ['Reserved Instances', 'Savings Plans'] instead of the two recorded `PURCHASE_TYPE` values. The handler itself is innocent: `GetDashboard` projects the stored record verbatim, so the whole divergence is in the seeded catalog data. The source comment for this panel asserts the record 'discloses neither its prose nor the values of either part of that scope' and substitutes this emulator's own reading — the replayed recording does disclose all three, so that assumption is what produces the divergence.

Why: a client that reads a published AWS dashboard gets a panel describing a different measurement than AWS publishes. Anything that keys off the panel's prose (a console or report rendering the title/description) shows text no AWS account would show, and anything that reads the filter — a scheduled report that reports this widget by id, or a client that copies the published query into its own dashboard or into a Cost Explorer call — runs the query over nine extra services and the wrong purchase types, so the cost figure it computes is larger than the panel's and is not reproducible against the real service. Because the catalog is identical for every account, this is a permanent, deterministic difference rather than an account-specific one.

Fix: the service's seeded state, not a handler — the published catalog table for the Compute entry (`services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/state/managed_catalog/compute.rs`, the `wide_panel(WIDGET_ID_COST_PER_ACCOUNT, ...)` row) must carry this panel's recorded title and description and the recorded values of both legs of its `and` scope, taken from the recorded detail read rather than invented; the three-value EC2 service list and the two recorded purchase-type values belong in the shared scope table (`.../src/state/managed_catalog/scopes.rs`) in the recorded order. No other catalog entry or panel diverged in this replay, so the fix is this row's data only.

Note: this is NOT covered by either open bcm-dashboards issue — 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md (DashboardName pattern and error-message wording) and 20261207T181254Z-bcm-dashboards-listdashboards-range-validationexception-message-omits-the--r3.md (ListDashboards @range message) are both about validation refusals, neither carries this replay key, and neither touches the managed catalog's contents.

## Evidence
Fixture bcm-dashboards-catalog-get-dashboard, step task#2 (GetDashboard on the AWS-managed Compute dashboard). Status matches (expected 200, actual 200); the body diverges on exactly four members of widget 064adb1bb9690bf0fa1c85e9876c9ae4, all under `$.widgets[id="064adb1bb9690bf0fa1c85e9876c9ae4"]`:

1. `.configs[0].queryParameters.costAndUsage.filter.and[0].dimensions.values[1]`: value_mismatch — expected 'Amazon Elastic Compute Cloud - Compute', got 'Amazon Elastic Container Service for Kubernetes'.
2. same list, `values[3]`..`values[11]`: nine EXTRA entries the recording does not have — got 'Amazon Elastic Compute Cloud - Compute', 'Amazon Elastic Container Service', 'AWS Lambda', 'AWS App Runner', 'Amazon Lightsail', 'Amazon Elastic Container Registry Public', 'AWS Parallel Computing Service', 'Amazon EKS Anywhere', 'AWS Outposts' (expected None for each). The recorded list is three values long; the served list is twelve — the full `COMPUTE_SERVICES` family.
3. `.configs[0].queryParameters.costAndUsage.filter.and[1].dimensions.values[0]` and `values[1]`: value_mismatch on both — the served PURCHASE_TYPE pair ['Reserved Instances', 'Savings Plans'] is not the recorded pair (no extra/missing entries reported, so the recorded leg is also two values long).
4. `.title` and `.description`: value_mismatch — the served strings 'Amortized Compute Cost By Account' and 'Tabular breakdown of monthly amortized compute costs by account.' are not the published ones.

Everything else in the response matched, including the dashboard's own arn/name/description/type/createdAt/updatedAt, the widget id set and every other widget — so this is one panel's data, not a projection or serializer fault. Emulator source that produces it: compute.rs `wide_panel(WIDGET_ID_COST_PER_ACCOUNT, "Amortized Compute Cost By Account", "Tabular breakdown of monthly amortized compute costs by account.", ..., all_of(vec![dimension_filter(DIMENSION_SERVICE, &COMPUTE_SERVICES), dimension_filter(DIMENSION_PURCHASE_TYPE, &PURCHASE_TYPE_COMMITTED)]))` with `COMPUTE_SERVICES` (12 values) and `PURCHASE_TYPE_COMMITTED = ["Reserved Instances", "Savings Plans"]` in scopes.rs; `src/ops/get_dashboard.rs` clones the stored widgets unchanged.

## Steps to Reproduce
1. Boot the emulator from this checkout (fresh store, so it holds the seeded AWS-managed catalog and nothing else).
2. Replay fixture bcm-dashboards-catalog-get-dashboard, step task#2: GetDashboard with `arn` = the managed Compute entry's published ARN (`arn:aws:bcm-dashboards::<account>:dashboard/managed-b0e4f3ab71454cf48a7d148287222f9d`).
3. In the 200 response, find the widget whose `id` is 064adb1bb9690bf0fa1c85e9876c9ae4 and compare its `title`, `description` and `configs[0].queryParameters.costAndUsage.filter.and[0]/and[1].dimensions.values` against the recorded response: the SERVICE leg comes back with 12 values instead of the recorded 3 (and with position 1 holding the wrong value), the PURCHASE_TYPE leg's two values both differ, and the title and description are the emulator's own text.
4. Equivalently: `replay_wire_corpus()` reports this one mismatch cluster (score 98%, 48/49 steps passing).

## Resolution

Both legs of the panel's compound scope now carry the published values, value for value and
position for position: the SERVICE leg is the three EC2 charges in this panel's own published
order and the PURCHASE_TYPE leg the two discounted purchase types, seeded in
`src/state/managed_catalog/scopes.rs` and used by the panel's row in `compute.rs`. The replay
key for `configs[*].queryParameters.costAndUsage.filter.and[*].dimensions.values[*]` is fixed.

Residual divergence, declined for want of a recording: the `.title` and `.description` keys of
this panel still differ. Those two members are free prose the service publishes for its own
panel — the replay withholds the recorded strings, the Smithy model says nothing about the
catalog's contents and only bounds the text (`WidgetTitle` 2..50, `Description` 1..200), and no
rule derives them, so they can only be transcribed from a recording this checkout cannot read.
The prose the panel now carries is this emulator's, written to the reading the record does
disclose (amortized EC2 cost bought as Savings Plans or Spot, by linked account), as the
catalog modules' own convention for undisclosed prose states.
