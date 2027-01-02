Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: grafana.empty-network-allow-lists-refuse-workspace-http-api grafana.grafana-http-api-native-round-trip grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected grafana.workspace-api-key-lifecycle-round-trip
Issue-Shape-Id: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Key: grafana.empty-network-allow-lists-refuse-workspace-http-api|run#10|PublishedUrlRejected|url = f"{ctx.endpoint_url(host)}/api/org"
Issue-Key: grafana.grafana-http-api-native-round-trip|run#9|PublishedUrlRejected|org = _poll_grafana_api(f"{ctx.endpoint_url(endpoint)}/api/org", key, timeout_s=180.0)
Issue-Key: grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected|run#15|PublishedUrlRejected|url = ctx.endpoint_url(host) + "/"
Issue-Key: grafana.workspace-api-key-lifecycle-round-trip|run#11|PublishedUrlRejected|org = _poll_grafana_api(f"{ctx.endpoint_url(endpoint)}/api/org", secret, timeout_s=180.0)
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Trace-Services: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: f5b3297bc87515ed5f03952e64b05d1253031153

# Workspace endpoint is announced at a host the emulator is not reached on, so the workspace's Grafana HTTP API is unreachable

> _Note: this issue was identified against the code base at commit `f5b3297bc87515ed5f03952e64b05d1253031153`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeWorkspace

## Description
Cause 1 of 1: the `endpoint` a workspace projection publishes is not an address a customer of this emulator can dial, so every data-plane use of a workspace is blocked at the first dial. Failing checks: grafana.grafana-http-api-native-round-trip, grafana.workspace-api-key-lifecycle-round-trip, grafana.empty-network-allow-lists-refuse-workspace-http-api, grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected.

AWS: Smithy: WorkspaceDescription$endpoint (and WorkspaceSummary$endpoint) is documented as "The URL that users can use to access the Grafana console in the workspace" — i.e. an address a client FOLLOWS, not a label. On the real service the value is the workspace's own DNS name `<workspaceId>.grafana-workspace.<region>.<suffix>`, that name resolves, and the native Grafana HTTP API answers under it: `GET <endpoint>/api/org` with a workspace API key or a service-account token as `Authorization: Bearer <key>` returns the org payload, and a workspace whose networkAccessControl allow lists are empty answers the same call with 403. The model states no constraint on the member beyond its documentation; the reachability half is recorded behavior only.

Emulator: CreateWorkspace/DescribeWorkspace publish the real-service DNS name verbatim — e.g. `https://g-0000000001.grafana-workspace.us-west-2.amazonaws.com` — which is not one of the hosts this emulator is reached on and not registered as a per-resource listener of it. Replay refuses the published value before any data-plane request is sent: `simparity.published.PublishedUrlRejected: endpoint_url was given https://g-0000000001.grafana-workspace.us-west-2.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. All four data-plane checks fail at exactly that point, none of them having exercised the Grafana API, the API-key lifecycle, or the network-access gating they test.

Why: a client that reads `endpoint` and dials it — which is the only thing the member is for — reaches nothing: name resolution lands outside this emulator (or at the real AWS zone). Service-account tokens and workspace API keys can be minted but never used, the native Grafana HTTP API this emulator does implement (`crate::service::workspace_api`) is unreachable through the address the control plane handed out, and the networkAccessControl 403/200 gating cannot be observed at all. The control plane announces an address other than the one it is reached on.

Fix: the announced-endpoint composition and its publication for this service — `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state/announced_endpoint.rs` (`workspace_endpoint`, which composes the AWS name, while `announced_authority`/`workspace_endpoint_path` compose the reachable one) together with `src/state/published_names.rs` and the mount in `src/service.rs`. Either bind/declare the announced workspace host as a per-resource listener host of this emulator, so the published name IS one of its own hosts while keeping the `<workspaceId>.grafana-workspace.<region>.<suffix>` label structure clients parse, or have the workspace projections announce this emulator's own reached authority plus the workspace endpoint path it already serves. Whatever is chosen, the one value `endpoint` carries must be dialable by a customer of the emulator.

Traces: the four failing checks listed above, each aborting in the harness's published-URL check on the value taken from `DescribeWorkspace`/`CreateWorkspace` `workspace.endpoint`.

## Evidence
Expected: `workspace.endpoint` from CreateWorkspace/DescribeWorkspace is an address a client of this emulator can dial; `GET <endpoint>/api/org` with a freshly minted service-account token or workspace API key returns a Grafana org payload containing `id` and `name`, and the same call returns 403 while the workspace's prefix-list and VPC-endpoint allow lists are empty.

Actual: `endpoint` is `g-0000000001.grafana-workspace.us-west-2.amazonaws.com`, a host this emulator is not reached on and registers no listener for. Replay never issues the data-plane request; it fails with `simparity.published.PublishedUrlRejected: endpoint_url was given https://g-0000000001.grafana-workspace.us-west-2.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. (The workspace id, region and port in that line are per-run values; the requirement is that the published host be one the emulator answers on, with the documented label structure.)

Same failure in all four data-plane checks: grafana.grafana-http-api-native-round-trip, grafana.workspace-api-key-lifecycle-round-trip, grafana.empty-network-allow-lists-refuse-workspace-http-api, grafana.network-access-control-prefix-list-gates-workspace-endpoint-rejected.

## Steps to Reproduce
1. CreateWorkspace with an authenticationProviders value and a role the service may assume; wait until DescribeWorkspace reports status ACTIVE.
2. Read `workspace.endpoint` from the DescribeWorkspace response.
3. CreateWorkspaceServiceAccount + CreateWorkspaceServiceAccountToken (or CreateWorkspaceApiKey) for that workspace and keep the key.
4. GET `https://<endpoint>/api/org` with header `Authorization: Bearer <key>`.
   Observed: the published host is not an address this emulator answers on, so the request reaches nothing (replay refuses the endpoint as not one of the emulator's own hosts).
   Expected: 200 with a Grafana org payload carrying `id` and `name`.
5. UpdateWorkspaceConfiguration/UpdateWorkspace to set networkAccessControl with empty prefixListIds and vpceIds, then repeat step 4 and expect 403, then remove the configuration and expect the call through again.
