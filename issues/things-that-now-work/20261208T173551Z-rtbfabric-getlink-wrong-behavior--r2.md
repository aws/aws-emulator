Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 14d1d9f515e794d08e961e894b700c4cebba0d79

# GetLink omits `flows` for a link that has no modules, where the member documents an EMPTY list and reserves absence for modules set with UpdateLinkModuleFlow

_Filed: 2026-12-08T17:35:51Z_
_Operation: GetLink | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `14d1d9f515e794d08e961e894b700c4cebba0d79`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `flows` member of the three link readers is documented to distinguish two different states: an EMPTY list when the link has no modules, and an ABSENT member when the link's modules were set with `UpdateLinkModuleFlow`. The crate collapses both into absence: `Flows::reported()` answers `None` whenever nothing is in service, so `flows` is omitted for

* a freshly created link that nobody has configured, and
* a link whose flows `PutLinkFlows` removed by stating the empty list (the documented way to remove every flow),

both of which are "the link has no modules" and must be reported as `[]`. The member is then never served as an empty list by any reading of this service, so a client cannot tell "no modules" from "modules set through the module-flow surface" — the one distinction the member exists to make.

The state needed is already on the record: `Link::flow_modules` / `pending_module_flow` hold what `UpdateLinkModuleFlow` set (and the external-link records hold the same two fields), so the absent case is decidable from the record the handler already borrows. The same `reported()` helper feeds `GetLink`, `GetInboundExternalLink` and `GetOutboundExternalLink`, whose `flows` members carry the identical sentence, so all three readings diverge the same way.

## Evidence

Smithy — `smithy_query(query="doc", shape="GetLinkResponse", member="flows")`, verbatim (identical on `GetOutboundExternalLinkResponse` and `GetInboundExternalLinkResponse`):
  "The link's active flows, in the form PutLinkFlows takes. Empty when the link has no modules, and absent when its modules were set with UpdateLinkModuleFlow."

What the crate serves — services/service-com-amazonaws-rtbfabric-rtbfabric/src/state/flows.rs:28-33:
```
    /// The flows in service, as a reader reports them: nothing at all when none
    /// is, since a configuration the link has taken and not yet put in service is
    /// not what the link serves.
    pub fn reported(&self) -> Option<Vec<Flow>> {
        (!self.in_service.is_empty()).then(|| self.in_service.clone())
    }
```
— `None` (member omitted) for every link whose in-service configuration is empty, which is exactly the "has no modules" case the model says is reported EMPTY.

The readers that take it — src/ops/get_link.rs:230-233:
```
            // The flows the link SERVES, read exactly as the other link readers
            // read them. A configuration it has taken and not yet put in service
            // is not what it serves, so it is not reported here until it commits.
            flows: link.flows.reported(),
```
and the identical `flows: link.flows.reported(),` in src/ops/get_inbound_external_link.rs:217 and src/ops/get_outbound_external_link.rs:217.

The fact that would decide the documented ABSENT case is already stored — src/ops/update_link_module_flow.rs:282 `link.pending_module_flow = Some(input.modules);`, committed into `flow_modules` at src/state.rs:492-496:
```
                    // The link is in service now, so the module flow awaiting it
                    // is the flow it runs, and nothing is awaiting it any more.
                    if let Some(taken) = self.pending_module_flow.take() {
                        self.flow_modules = taken;
                    }
```
so "modules were set with UpdateLinkModuleFlow" is readable off the same record; nothing consults it when building `flows`.

Test coverage: nothing pins absence versus empty, because the wire suite's own helper conflates them — tests/all/link_flows.rs:121-125:
```
fn reported_flows(body: &Value) -> ReportedFlows {
    body["flows"]
        .as_array()
        .cloned()
        .unwrap_or_default()
```
(an omitted member and `[]` both become an empty vector), and the only assertion about an unconfigured link is tests/all/link_flows.rs:540-543 "expected a link nothing configured to report no flows". `grep -n '"flows"' tests/` shows no case asserting the member is present-and-empty or absent.

## Steps to Reproduce

1. Create a requester and a responder gateway, POST /gateway/{requesterId}/create-link, POST /gateway/{responderId}/link/{linkId}/accept, and poll GET /gateway/{requesterId}/link/{linkId} until status is ACTIVE.
2. GET /gateway/{requesterId}/link/{linkId} on this link, which has no modules at all: observed response body carries NO `flows` member, where the member's documentation says it is "Empty when the link has no modules".
3. Read the `lockToken` from that response and PUT /gateway/{requesterId}/link/{linkId}/flows with {"lockToken":"<token>","flows":[{"name":"F1","pipeline":{"sequential":{"modules":[{"name":"Observe","moduleVersionArn":"arn:aws:rtbfabric:<region>::modules/module-observe/versions/2.0.0","selectedActions":["OBSERVE"]}]}}}]}; poll until the link is ACTIVE again and confirm `flows` is now reported.
4. Remove every flow the documented way: read the current `lockToken` and PUT the same path with {"lockToken":"<token>","flows":[]} (the `flows` member documents "An empty list removes every flow"); poll until ACTIVE.
5. GET the link again: observed `flows` absent, expected `[]` — the link now has no modules and its modules were not set with UpdateLinkModuleFlow.
6. Repeat steps 2 and 5 against GET /responder-gateway/{responderId}/inbound-external-link/{linkId} and GET /requester-gateway/{requesterId}/outbound-external-link/{linkId}, whose `flows` members carry the same sentence: same divergence, same helper.
