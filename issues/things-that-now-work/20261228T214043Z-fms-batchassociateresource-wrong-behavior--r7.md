Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 2bafb4afc164f1f6a51548ab472655f770bdc40d

# BatchAssociateResource re-classifies resources the set ALREADY holds, reporting a current member as failed-to-associate while leaving it associated

_Filed: 2026-12-28T21:40:43Z_
_Operation: BatchAssociateResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2bafb4afc164f1f6a51548ab472655f770bdc40d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchAssociateResource` classifies every item of the batch against the resource set's current `ResourceTypeList` / Region / organization roster, with no short-circuit for a URI the set ALREADY holds. The membership written back is `held` (everything the set holds now) plus the items that classified cleanly, so a URI that is already a member but no longer classifies — because `PutResourceSet` rewrote the set's `ResourceTypeList` after it was associated, or because the account that owns it has left the organization — is pushed into `FailedItems` while STAYING a member of the set.

The response then contradicts the store: `FailedItems` is "the resources that failed to associate to the resource set", yet `ListResourceSetResources` / `GetResourceSet` report the very same URI as a member both before and after the call, and this handler's own module doc says "the set's membership is a SET of URIs, so associating the same URI twice is the same association" — i.e. the call changed nothing rather than failing.

The sibling handler in the same crate decides this case the other way and says why: `BatchDisassociateResource` short-circuits on `held.contains(uri)` precisely because "it became a member when it was associated, and the set's `ResourceTypeList` can be rewritten afterwards, so classifying a member again could otherwise leave it stuck in the set". The associate side skips the check the disassociate side was written to apply, so the two halves of one membership API disagree about whether a held member is re-classified.

## Evidence

The classification loop with no held-member short-circuit — `services/service-com-amazonaws-fms-awsfms-20180101/src/ops/batch_associate_resource.rs:326-342`:
```
        let mut failed_items = Vec::new();
        let mut associated = Vec::new();
        for uri in &input.items {
            match crate::state::resource_set_item_failure_reason(
                uri,
                &region,
                &partition,
                &accounts,
                &resource_types,
            ) {
                Some(reason) => failed_items.push(FailedItem {
                    uri: Some(uri.clone()),
                    reason: Some(reason.to_string()),
                }),
                None => associated.push(uri.clone()),
            }
        }
```
and the membership that is written back regardless — `batch_associate_resource.rs:352-354`:
```
        let holding = held.len();
        let mut membership = held;
        membership.extend(associated);
```
(`held` is the set's current membership, `crate::state::ResourceSetBatchBasis::held`, so a failed-but-held URI is still in `membership`.)

The same file's own reading of a re-association — `batch_associate_resource.rs:5-7`:
```
//! Associates resource URIs with a Firewall Manager resource set. A MUTATING
//! operation: the set's membership is a SET of URIs, so associating the same URI
//! twice is the same association.
```
and `batch_associate_resource.rs:348-350`: "re-associating a resource the set holds changes nothing, and naming one resource twice in one call is the same association as naming it once".

The sibling handler, which DOES short-circuit a held member and states the rule — `services/service-com-amazonaws-fms-awsfms-20180101/src/ops/batch_disassociate_resource.rs:300-307`:
```
            // A resource the set already holds is removable whatever it is: it
            // became a member when it was associated, and the set's
            // `ResourceTypeList` can be rewritten afterwards, so classifying a
            // member again could otherwise leave it stuck in the set.
            if held.contains(uri) {
                disassociated.push(uri.clone());
                continue;
            }
```

What the member the associate side fills means, from the model (`smithy_query(query="doc", shape="com.amazonaws.fms#BatchAssociateResourceResponse", member="FailedItems")`):
> "The resources that failed to associate to the resource set."

and `com.amazonaws.fms#FailedItem$Reason`: "The reason the resource's association could not be updated."

Test coverage: no existing test drives a held member whose classification has since changed. `tests/all/resource_set_batch_basis.rs:467-521` (`both_membership_writers_write_only_what_changed`) re-associates members whose type is still declared (no failure expected), and `tests/all/administrator_gated_operations.rs:1372` asserts only that "re-associating the same items must fail nothing" while the set's `ResourceTypeList` is unchanged; `tests/all/resource_set_disassociation_membership_invariants.rs:13-18` pins the disassociate side's held-member rule.

## Steps to Reproduce

1. Boot the emulator and call AssociateAdminAccount so the account/Region has a Firewall Manager default administrator.
2. Call PutResourceSet to create a set with ResourceTypeList ["AWS::EC2::Instance"], noting its Id and UpdateToken.
3. Call BatchAssociateResource with Items = [an EC2 instance ARN in the set's Region and an account of the organization] — 200 with FailedItems empty; ListResourceSetResources reports the URI as a member.
4. Call PutResourceSet again with the same Id and Name, the current UpdateToken, and ResourceTypeList ["AWS::EC2::VPC"] — 200 (the membership is kept: put_resource_set.rs:316 copies `existing.resources`).
5. Call BatchAssociateResource again with the SAME instance ARN.
6. Observe 200 with FailedItems = [{"URI": <the instance ARN>, "Reason": "NOT_VALID_RESOURCE_TYPE"}], while ListResourceSetResources still reports that URI as a member of the set — the response says the resource "failed to associate" for a resource the same service holds associated.
7. Call BatchDisassociateResource with the same URI and observe it is removed with no FailedItems, confirming the two batch handlers classify a held member differently.
