Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 14d1d9f515e794d08e961e894b700c4cebba0d79

# Tagging a link changes the link but not its lockToken, so a precondition read before the tag write stays current

_Filed: 2026-12-08T17:35:51Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `14d1d9f515e794d08e961e894b700c4cebba0d79`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The tagging surface writes straight into a link record's own `tags` map and never records that a change to the link was accepted, so the link's concurrency precondition (`lockToken`) does not move. `lockToken` is COMPUTED from `Link::revision`, which only `AcceptLink`, `RejectLink`, `UpdateLink`, `UpdateLinkModuleFlow` and the `PutLinkFlows` application bump; `TagResource` and `UntagResource` mutate the same record (and `GetLink` reports that record's `tags` in the very same response as the token) without calling `accept_change`.

Consequences, all on a link `GetLink` reports differently before and after the tagging call:

* two `GetLink` reads that straddle a `TagResource`/`UntagResource` call hand out the SAME `lockToken`, although the link they describe changed between them;
* a `PutLinkFlows` presenting the pre-tagging token is accepted (200) instead of refused with `ConflictException`, which is the whole point of the precondition: the writer's view of the link is stale and the service cannot tell.

The crate already has the one call this needs and its sibling handlers use it (`Link::accept_change`, plus `InboundExternalLink::accept_change` / `OutboundExternalLink::accept_change` for the external-link records the same tagging surface can address), so this is a skipped existing helper rather than new behaviour.

## Evidence

Smithy — the member doc on the token itself, `smithy_query(query="doc", shape="GetLinkResponse", member="lockToken")`:
  "The link's concurrency token. Pass it to PutLinkFlows unchanged; it changes whenever the link does."
Smithy — the documented trigger on the write that presents it back, `smithy_query(query="doc", shape="PutLinkFlowsRequest", member="lockToken")`:
  "The concurrency token that you read from GetLink. If the link changed since that read, by any operation, the call fails with ConflictException."

The crate's OWN statement of the same rule — services/service-com-amazonaws-rtbfabric-rtbfabric/src/state.rs:520-526:
```
    /// Record that a change to this link has been accepted, which is what makes
    /// the precondition a caller read before it go stale. Called by EVERY
    /// operation that accepts a change on a link, because the modelled
    /// `LockToken` goes stale on a change accepted by any of them.
    pub fn accept_change(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }
```
and src/ops/get_link.rs:225-229, which hands the token out in the same response as the tags:
```
            // The concurrency precondition a change to this link presents back,
            // computed from the record: this reading hands out the token of the
            // state it reports, and a change accepted by any operation makes it
            // stale.
            lock_token: Some(link.lock_token()),
```
(the tags it reports, from the same record: src/ops/get_link.rs:219 `tags: (!link.tags.is_empty()).then(|| link.tags.clone()),`).

The handler that breaks it — src/ops/tag_resource.rs:182-185:
```
        for (key, value) in input.tags {
            tags.insert(key, value);
        }
        Ok(TagResourceOutput {})
```
and src/ops/untag_resource.rs:169-172:
```
        for key in &input.tag_keys {
            tags.remove(key);
        }
        Ok(UntagResourceOutput {})
```
Neither reaches `accept_change`; `grep -n 'accept_change()' src/` returns only src/ops/accept_link.rs:234, src/ops/reject_link.rs:217, src/ops/update_link.rs:254 and src/ops/update_link_module_flow.rs:286 (`PutLinkFlows` bumps the same counter inline at src/state/link_flows.rs:115 `*self.revision = self.revision.saturating_add(1);`).

What the tagging write actually touches is the link record itself — src/state/tagging.rs:374-377:
```
        TaggedResourceId::Link {
            gateway_id,
            link_id,
        } => link_tags_mut(state, gateway_id, link_id),
```
with src/state/tagging.rs:248-252 returning `&mut link.tags` of the stored `Link`.

Test coverage: tests/all/link_flows.rs pins both halves of the rule for the operations that do bump it — :404-408 "expected a read that changed nothing to hand out the same token" and :435-439 "expected the accepted change to make the presented token stale" — and `tests/all/resource_tagging.rs` / `tests/all/link_flows.rs` contain no case that tags a link and re-reads its `lockToken`, so nothing pins the current behaviour (`grep -n lockToken tests/` lists no hit in any tagging suite).

## Steps to Reproduce

1. Create a requester and a responder gateway, then POST /gateway/{requesterId}/create-link with the responder as peerGatewayId and POST /gateway/{responderId}/link/{linkId}/accept; poll GET /gateway/{requesterId}/link/{linkId} until status is ACTIVE.
2. GET /gateway/{requesterId}/link/{linkId} and keep the reported `lockToken` as T (and note the reported `tags`).
3. POST /tags/arn:aws:rtbfabric:<region>:<account>:gateway/{requesterId}/link/{linkId} with body {"tags":{"team":"ads"}} — answered 204.
4. GET /gateway/{requesterId}/link/{linkId} again: the response now reports `tags` {"team":"ads"} — the link changed — but `lockToken` is still T, although the member's own documentation says it "changes whenever the link does".
5. PUT /gateway/{requesterId}/link/{linkId}/flows with {"lockToken":"T","flows":[]}: observed HTTP 200 with a minted updateId, where the lockToken documentation says a link that changed since that read, by any operation, fails with ConflictException.
6. Repeat with DELETE /tags/<same arn>?tagKeys=team for UntagResource: same divergence, same cause.
