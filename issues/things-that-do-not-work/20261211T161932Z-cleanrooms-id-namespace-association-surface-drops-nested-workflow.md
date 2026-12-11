Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-collaboration-id-namespace-association-read
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-collaboration-id-namespace-association-read cleanrooms-id-namespace-association-lifecycle cleanrooms-collaboration-lookup-not-found-surface
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|CreateIdNamespaceAssociation|2xx->2xx|$.idNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[*]
Issue-Key: cleanrooms|GetCollaborationIdNamespaceAssociation|2xx->2xx|$.collaborationIdNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[*]
Issue-Key: cleanrooms|GetCollaborationIdNamespaceAssociation|4xx->2xx|$.message
Issue-Key: cleanrooms|GetCollaborationIdNamespaceAssociation|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cleanrooms|GetCollaborationIdNamespaceAssociation|4xx->2xx|status
Issue-Key: cleanrooms|ListCollaborationIdNamespaceAssociations|2xx->2xx|$.collaborationIdNamespaceAssociationSummaries[*]
Issue-Key: cleanrooms|GetCollaborationIdNamespaceAssociation|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f

# cleanrooms ID namespace association surface drops nested workflow properties, ignores deletes and re-words not-found

> _Note: this issue was identified against the code base at commit `d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCollaborationIdNamespaceAssociation

## Description
The Clean Rooms ID-namespace-association surface diverges from AWS on five independent points: the create and collaboration-scoped read truncate the ID mapping workflow document they must echo, DeleteIdNamespaceAssociation is not reflected in either collaboration-scoped view, and the ResourceNotFoundException message for an unknown association is emulator-authored. This issue bundles FIVE causes; all five must be closed before it is submitted.

Cause 1 of 5: CreateIdNamespaceAssociation truncates inputReferenceProperties.idMappingWorkflowsSupported entries.
  AWS: Smithy: CreateIdNamespaceAssociation output member `idNamespaceAssociation` is required; IdNamespaceAssociation.inputReferenceProperties targets IdNamespaceAssociationInputReferenceProperties, whose members `idNamespaceType` and `idMappingWorkflowsSupported` are BOTH required, and IdMappingWorkflowsSupported is a list of `Document` members (an opaque document, not a struct with only a type tag). Recorded response: each element is the complete ID mapping workflow descriptor of the referenced Entity Resolution ID namespace, e.g. {"idMappingType":"RULE_BASED","ruleBasedProperties":{"rules":[{"ruleName":<rule name>,"matchingKeys":[<keys>]}],"ruleDefinitionTypes":["SOURCE"],"attributeMatchingModel":"ONE_TO_ONE","recordMatchingModels":["ONE_SOURCE_TO_ONE_TARGET"]}} — the shape of the document is the requirement; the rule names, keys and models are values taken from the referenced namespace.
  Emulator: 200, but idMappingWorkflowsSupported[0] is reduced to {"idMappingType": "RULE_BASED"} — every sibling of idMappingType (ruleBasedProperties and everything under it) is dropped.
  Why: a client inspects ruleBasedProperties to learn which rules/matching keys the namespace supports before creating an ID mapping table or workflow. With only the type tag it cannot validate matching keys, and code that reads workflow[0].ruleBasedProperties.rules sees a missing member where AWS always supplies one.
  Fix: the CreateIdNamespaceAssociation handler's synthesis of inputReferenceProperties in the state layer — the workflow document from the referenced ID namespace must be stored and serialized whole, not re-minted as a one-field object.
  Traces: cleanrooms-collaboration-id-namespace-association-read#task#11 (cluster of 2 steps; also cleanrooms-id-namespace-association-lifecycle#task#10).

Cause 2 of 5: GetCollaborationIdNamespaceAssociation returns the same truncated workflow document.
  AWS: Smithy: GetCollaborationIdNamespaceAssociation output member `collaborationIdNamespaceAssociation` is required and carries the same inputReferenceProperties shape (idMappingWorkflowsSupported: required list of Document). Recorded response: the full workflow document, identical to what the create returned.
  Emulator: 200 with collaborationIdNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[0] = {"idMappingType": "RULE_BASED"}.
  Why: the collaboration-scoped read is how other members discover what a namespace supports; truncated there, no collaborator can see the rule-based configuration.
  Fix: the collaboration-scoped projection/serializer for idNamespaceAssociation (it must pass the stored document through unmodified) — the same stored value as cause 1.
  Traces: cleanrooms-collaboration-id-namespace-association-read#task#12.

Cause 3 of 5: GetCollaborationIdNamespaceAssociation still answers 200 after DeleteIdNamespaceAssociation.
  AWS: Smithy: GetCollaborationIdNamespaceAssociation declares ResourceNotFoundException (errorKind client, httpError 404) whose members `message`, `resourceId` and `resourceType` are all required; DeleteIdNamespaceAssociation is idempotent with http 204. Recorded response once the association is deleted: 404 with x-amzn-errortype set and message "The ID namespace association: <idNamespaceAssociationId> does not exist for collaboration: <collaborationId>. Confirm the ID namespace association exists and try again." — the fixed text is "The ID namespace association: ", " does not exist for collaboration: ", ". Confirm the ID namespace association exists and try again."; the two values come from the request path.
  Emulator: 200 with the deleted association's body; no message and no x-amzn-errortype header at all.
  Why: a client that deletes an association and polls for its disappearance never converges, and a client that uses 404 to decide an id is free keeps treating a removed namespace association as live.
  Fix: DeleteIdNamespaceAssociation's state mutation (the association must leave the membership/collaboration store) and/or the collaboration-scoped lookup honouring the deletion. The open issue "cleanrooms deletes are not applied: removed tables, associations and schemas stay readable" covers configured tables, configured table associations and schemas only — it does not cover ID namespace associations, so this cause is net-new.
  Traces: cleanrooms-collaboration-id-namespace-association-read#task#15.

Cause 4 of 5: ListCollaborationIdNamespaceAssociations still lists the deleted association.
  AWS: Smithy: ListCollaborationIdNamespaceAssociations output member `collaborationIdNamespaceAssociationSummaries` is a required list (paginated on nextToken/maxResults). Recorded response after the delete: 200 with NO summary for the deleted association.
  Emulator: 200 with the deleted association still present as collaborationIdNamespaceAssociationSummaries[0] (its id, arn, collaboration fields, inputReferenceConfig, name, description and timestamps).
  Why: inventory and reconciliation logic enumerating a collaboration sees a resource AWS no longer reports, so cleanup never finishes and member-visible state is wrong.
  Fix: the same delete-time state mutation as cause 3, as read by the ListCollaborationIdNamespaceAssociations projection.
  Traces: cleanrooms-collaboration-id-namespace-association-read#task#16.

Cause 5 of 5: the ResourceNotFoundException message for an unknown ID namespace association is emulator-authored.
  AWS: Smithy: GetCollaborationIdNamespaceAssociation declares ResourceNotFoundException (404) with required `message`. Recorded response for an id that never existed in the collaboration: message "The ID namespace association: <idNamespaceAssociationId> does not exist for collaboration: <collaborationId>. Confirm the ID namespace association exists and try again." — same template as cause 3: fixed text "The ID namespace association: " / " does not exist for collaboration: " / ". Confirm the ID namespace association exists and try again.", with the association id and collaboration id taken from the request path.
  Emulator: 404 (status and error class correct) but message "ID namespace association <id> not found in collaboration <collaborationId>" — different fixed text, no trailing remediation sentence, and no colon-delimited labels.
  Why: operators and tests match on AWS's sentence (and its remediation clause) to classify the failure; a re-worded message breaks message-matching clients and log-based alerting even though the code is right.
  Fix: the ResourceNotFoundException construction in the GetCollaborationIdNamespaceAssociation lookup path (message template, not the status). The open issue "cleanrooms ResourceNotFoundException messages are emulator-authored on three read and update paths" covers GetConfiguredTableAssociation, GetSchema and UpdateConfiguredTableAssociationAnalysisRule — not this operation.
  Traces: cleanrooms-collaboration-lookup-not-found-surface#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up, /__admin/health 200).

1) cleanrooms-collaboration-id-namespace-association-read#task#11 CreateIdNamespaceAssociation — 200 -> 200 but $.idNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[0]: type_mismatch; expected the document {"idMappingType":"RULE_BASED","ruleBasedProperties":{"rules":[{"ruleName":"byemail","matchingKeys":["email"]}],"ruleDefinitionTypes":["SOURCE"],"attributeMatchingModel":"ONE_TO_ONE","recordMatchingModels":["ONE_SOURCE_TO_ONE_TARGET"]}}, got {'idMappingType': 'RULE_BASED'}. Cluster of 2 steps (also cleanrooms-id-namespace-association-lifecycle#task#10).

2) cleanrooms-collaboration-id-namespace-association-read#task#12 GetCollaborationIdNamespaceAssociation — 200 -> 200 but $.collaborationIdNamespaceAssociation.inputReferenceProperties.idMappingWorkflowsSupported[0]: same truncation (got {'idMappingType': 'RULE_BASED'}).

3) cleanrooms-collaboration-id-namespace-association-read#task#15 GetCollaborationIdNamespaceAssociation after the delete — status: expected 404, got 200; $.message missing (expected "The ID namespace association: 7470e755-9c3e-484d-86d3-8d171cfe5791 does not exist for collaboration: 9fce74ab-a4d3-4592-892b-fa8486132575. Confirm the ID namespace association exists and try again."); $headers.x-amzn-errortype missing.

4) cleanrooms-collaboration-id-namespace-association-read#task#16 ListCollaborationIdNamespaceAssociations — 200 -> 200 but $.collaborationIdNamespaceAssociationSummaries[0]: extra (expected none, got the deleted association: id 7470e755-9c3e-484d-86d3-8d171cfe5791, arn .../membership/e48cdac1-e8d9-41cc-a1e0-3bf1f92904f4/idnamespaceassociation/7470e755-..., name sim2real-probe-nsassoc-257ec87c, inputReferenceProperties {'idNamespaceType': 'SOURCE'}).

5) cleanrooms-collaboration-lookup-not-found-surface#task#4 GetCollaborationIdNamespaceAssociation — 404 -> 404 but $.message: value_mismatch; expected "The ID namespace association: 00000000-0000-0000-0000-000000000000 does not exist for collaboration: 50846409-3615-4a24-b60a-8c5c60b4c4f6. Confirm the ID namespace association exists and try again.", got "ID namespace association 00000000-0000-0000-0000-000000000000 not found in collaboration 50846409-3615-4a24-b60a-8c5c60b4c4f6".

The ids, names, rule names and matching keys quoted above are this run's values; the requirements are the document shape, the HTTP status, the error class and the sentence templates.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Causes 1 and 2: POST /memberships/{membershipId}/idnamespaceassociations referencing an Entity Resolution ID namespace that supports a RULE_BASED id mapping workflow, then GET /collaborations/{collaborationId}/idnamespaceassociations/{idNamespaceAssociationId}. Inspect inputReferenceProperties.idMappingWorkflowsSupported[0]: AWS returns the whole workflow document including ruleBasedProperties.rules; the emulator returns only idMappingType.
3. Causes 3 and 4: DELETE /memberships/{membershipId}/idnamespaceassociations/{idNamespaceAssociationId}, then GET /collaborations/{collaborationId}/idnamespaceassociations/{idNamespaceAssociationId} (expect 404 ResourceNotFoundException with x-amzn-errortype and the "does not exist for collaboration" message) and GET /collaborations/{collaborationId}/idnamespaceassociations (expect no summary for the deleted association).
4. Cause 5: GET /collaborations/{collaborationId}/idnamespaceassociations/00000000-0000-0000-0000-000000000000 on an existing collaboration and compare the message text to AWS's template.
