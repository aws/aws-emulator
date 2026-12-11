Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: 10f9501bd1a0eddcb3b514d27f32b2fd91173104

# The tagging operations never ask the gateway instance-authorization step, so a namespace/dataset ARN under an unknown instance answers the resource's 404 instead of the gateway's 403

_Filed: 2026-12-08T20:54:06Z_
_Operation: ListTagsForResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `10f9501bd1a0eddcb3b514d27f32b2fd91173104`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The three tagging handlers resolve the request's `resourceArn` straight against the store and answer `ResourceNotFoundException` (404) when nothing is held under it. For an ARN that names a resource WITHIN an instance — a namespace ARN or a dataset ARN — whose `instanceId` names no instance this store holds, that produces the NAMESPACE's (or DATASET's) not-found sentence ("Namespace orders not exist" / "Dataset x not exist in namespace y"), because `resource_not_found_message` words the refusal from the ARN's last segments alone and never looks at whether the instance exists.

That is the one case where the crate's own stated gateway rule and the crate's own stated parity claim disagree with the code:

* `src/service/instance_authorization.rs` states the order every call "addressed to a resource inside an AWS Supply Chain instance" is answered in, and step 2 is that an `instanceId` naming no instance of the account is `AccessDeniedException` (403) with the one gateway sentence — the step that module says is asked by "every instance-scoped handler of this service" (`instance_refusal`). All fifteen instance-scoped resource routes ask it; the three tagging handlers ask it nowhere (grep for `instance_refusal` finds no hit in `tag_resource.rs`, `untag_resource.rs`, `list_tags_for_resource.rs`).
* `crate::state::resource_not_found_message` justifies its per-kind sentences with "The sentence is the one this service answers a read of THAT KIND of resource with, so a tag call and a read of the same resource report one not-found rather than two". For an unknown instance that is false: a READ of that same namespace (`GetDataLakeNamespace`) answers 403 `AccessDeniedException` with the gateway sentence, never the namespace's 404 — so the tag call and the read of the same resource report two different refusals, which is exactly what the comment says cannot happen.

Consequence: `ListTagsForResource`, `TagResource` and `UntagResource` answer 404 with a sentence asserting that a namespace/dataset does not exist inside an instance that itself does not exist, where every other operation addressing a resource inside that instance answers 403 about the instance. The ARN-for-an-instance case is already consistent (an instance ARN gets `Instance not found.`, as `GetInstance` does); only the resource-within-an-instance ARNs diverge.

## Evidence

The stated gateway rule — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs:6-17:
```
//! RULE, as the recorded data-plane responses of this service show it: a call addressed to
//! a resource inside an AWS Supply Chain instance is answered in this order —
...
//! 2. the addressed INSTANCE is authorized, and an `instanceId` that names no instance of
//!    the calling account is `AccessDeniedException` (HTTP 403) carrying the one sentence
//!    this service states for that refusal
//!    ([`crate::state::instance_authorization_failure_message`]);
```
and instance_authorization.rs:70-71: "This is step 2 of the order above, asked by every instance-scoped handler of this service before it looks the addressed resource up."

The parity claim the tag path rests on — src/state.rs:1456-1459:
```
/// The sentence is the one this service answers a read of THAT KIND of resource with, so a
/// tag call and a read of the same resource report one not-found rather than two: an
/// instance ARN gets [`INSTANCE_NOT_FOUND_MESSAGE`], a namespace ARN
/// [`namespace_not_found_message`], a dataset ARN [`dataset_not_found_message`].
```
and its body, src/state.rs:1464-1473, which keys the sentence on `tagged_resource(arn)` alone — the instance half of the key (`TaggedResource::Namespace((_, name))`, `TaggedResource::Dataset((_, namespace, name))`) is deliberately discarded.

The tag read, src/ops/list_tags_for_resource.rs:185-199 — no `instance_refusal`, straight to the store:
```
match store.resource_tags(input.resource_arn.as_str()) {
    Some(tags) => Ok(ListTagsForResourceOutput { ... }),
    None => Err(ListTagsForResourceErrorModeled::ResourceNotFoundException(
        ResourceNotFoundException {
            message: Some(crate::state::resource_not_found_message(
                input.resource_arn.as_str(),
            )),
```
the same shape in src/ops/tag_resource.rs:185-193 and src/ops/untag_resource.rs:187-195.

The read of the SAME resource, src/ops/get_data_lake_namespace.rs:173-182:
```
if let Some(message) =
    crate::service::instance_authorization::instance_refusal(&store, &input.instance_id)
{
    return Err(GetDataLakeNamespaceErrorModeled::AccessDeniedException(
        AccessDeniedException { message: Some(message) },
    )
    .into());
}
```

Test coverage: tests/all/resource_tagging.rs:704-728 (`an_arn_naming_no_stored_resource_is_a_not_found`) has rows for "an instance no store holds", "a namespace that was never created", "a dataset that was never created" and "an instance ARN of another account" — the namespace and dataset rows are built with `instance_arn(&instance_id)` of the LIVE instance created at line 698, so no case pins the answer for a namespace/dataset ARN whose instance does not exist. Nothing in the suite pins the current 404 for that case.

## Steps to Reproduce

1. CreateInstance and wait until GetInstance reports `Active`; note its instanceId.
2. GET /api/datalake/instance/00000000-0000-4000-8000-000000000000/namespaces/orders — observe 403 AccessDeniedException "Authorization Failed (Public). The instanceId 00000000-0000-4000-8000-000000000000 does not exist, or does not belong to the account <account>" (the gateway step).
3. GET /api/tags/arn%3Aaws%3Ascn%3Aus-east-1%3A<account>%3Ainstance%2F00000000-0000-4000-8000-000000000000%2Fnamespaces%2Forders — observe 404 ResourceNotFoundException "Namespace orders not exist" instead of the same gateway 403, even though the ARN addresses a resource inside an instance that does not exist.
4. POST and DELETE on the same /api/tags/{resourceArn} (TagResource / UntagResource) answer the same 404.
5. Repeat with a dataset ARN (…/namespaces/default/datasets/shipments) under the absent instance: 404 "Dataset shipments not exist in namespace default", where GetDataLakeDataset for the same triple answers the gateway 403.
