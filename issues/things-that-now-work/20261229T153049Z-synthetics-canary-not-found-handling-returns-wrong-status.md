Issue-Source: trace-sweep-divergence
Issue-Trace: synthetics-start-canary-dry-run-base-run-id-length
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: synthetics-start-canary-dry-run-base-run-id-length synthetics-start-canary-dry-run-visual-references-count synthetics-update-canary-remove-replica-location-length synthetics-associated-groups-max-results-range
Issue-Shape-Id: com.amazonaws.synthetics#Synthetics
Issue-Key: synthetics|StartCanaryDryRun|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: synthetics|StartCanaryDryRun|4xx->4xx|status
Issue-Key: synthetics|UpdateCanary|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: synthetics|UpdateCanary|4xx->4xx|status
Issue-Key: synthetics|ListAssociatedGroups|4xx->4xx|$.Message
Issue-Related: 20261229T153049Z-synthetics-validation-error-message-renders-value-and-pattern.md
Issue-Finder-Service: com.amazonaws.synthetics#Synthetics
Issue-Trace-Services: com.amazonaws.synthetics#Synthetics
Issue-Commit: 4febe03ecbc931b5bf734b1951e2efbdf29c822c

# Synthetics canary not-found handling returns wrong status, code and message

> _Note: this issue was identified against the code base at commit `4febe03ecbc931b5bf734b1951e2efbdf29c822c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCanaryDryRun

## Description
Three defects in how the synthetics emulator resolves a canary that does not exist. In two of them an emulator-capability refusal is raised INSTEAD of the 404, so the response carries the wrong status, the wrong error code and a message AWS never emits; in the third the 404 is right but its message text is wrong.

Cause 1 of 3 - StartCanaryDryRun rejects VisualReference as 'not supported' instead of reporting the missing canary.
AWS: Smithy: StartCanaryDryRun http POST /canary/{Name}/dry-run/start; Name is an @httpLabel; modeled errors include ResourceNotFoundException (httpError 404) and ValidationException (400); VisualReference (VisualReferenceInput) is an accepted, optional input member. AWS resolves the canary named by the label BEFORE evaluating the optional body members, so a request naming a canary that does not exist answers 404 ResourceNotFoundException with Message "Canary not found." (recorded behavior; the message is entirely fixed text with no variable parts). AWS has no notion of VisualReference being unsupported.
Emulator: answers 400 with x-amzn-errortype ValidationException and Message "VisualReference is not supported: this emulator does not perform visual monitoring" - an emulator-capability refusal that is not a modeled AWS behavior, and it masks the missing canary entirely.
Why: a client that branches on ResourceNotFoundException (create-then-retry, or treating a deleted canary as benign) instead gets a non-retryable ValidationException blaming its own request, and never learns the canary is gone. It also means VisualReference can never be submitted to this emulator at all.
Fix: the StartCanaryDryRun handler - resolve the {Name} canary first and return ResourceNotFoundException(404, "Canary not found."), and accept VisualReference/VisualReferences on the request rather than refusing them.
Traces: synthetics-start-canary-dry-run-base-run-id-length#task#2, synthetics-start-canary-dry-run-visual-references-count#task#2.

Cause 2 of 3 - UpdateCanary rejects RemoveReplicaLocations as 'not supported' instead of reporting the missing canary.
AWS: Smithy: UpdateCanary http PATCH /canary/{Name}; Name is an @httpLabel; modeled errors include ResourceNotFoundException (404) and ValidationException (400); RemoveReplicaLocations is an accepted optional input member (list, @length min 1, member Location @length 1..20 + region pattern). Same ordering: the canary named by the label is resolved before optional body members, so a nonexistent canary answers 404 ResourceNotFoundException, Message "Canary not found." (recorded behavior; fixed text only).
Emulator: answers 400 ValidationException with Message "RemoveReplicaLocations is not supported: this emulator does not replicate canaries across Regions".
Why: same as cause 1 - the not-found branch never fires, and the member is permanently unusable.
Fix: the UpdateCanary handler - existence check before feature gating; accept RemoveReplicaLocations (removing a region from emulator state needs no real cross-Region replication).
Traces: synthetics-update-canary-remove-replica-location-length#task#2.

Cause 3 of 3 - ListAssociatedGroups returns the wrong not-found message.
AWS: Smithy: ListAssociatedGroups http POST /resource/{ResourceArn}/groups, ResourceArn an @httpLabel targeting CanaryArn; modeled error ResourceNotFoundException (404). For an ARN naming no canary AWS answers 404 ResourceNotFoundException with Message "Canary does not exist: <ResourceArn>" (recorded behavior): the fixed text is "Canary does not exist: " and the variable part is the ARN taken verbatim from the request path.
Emulator: right status (404) and right code, but Message "Canary not found." - it omits the fixed prefix and the ARN. Note the emulator has the two canary-not-found wordings swapped between operations: open issue 20261103T072339Z-synthetics-disassociateresource-answers-404-resourcenotfoundexception-instead-of-aws.md records DisassociateResource emitting "Canary does not exist: <arn>" where AWS wants a ValidationException; that issue does not cover ListAssociatedGroups, which is filed here.
Why: a caller surfacing the service message loses the identity of the resource that was missing.
Fix: the ListAssociatedGroups handler's not-found path - build the message from the fixed prefix plus the requested ResourceArn.
Traces: synthetics-associated-groups-max-results-range#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 3 mismatch clusters:

1) synthetics-start-canary-dry-run-base-run-id-length#task#2 (StartCanaryDryRun)
   status: expected 404, got 400
   $.Message: expected 'Canary not found.', got 'VisualReference is not supported: this emulator does not perform visual monitoring'
   $headers.x-amzn-errortype: expected (shaped, ResourceNotFoundException), got 'ValidationException'
   (also affects synthetics-start-canary-dry-run-visual-references-count#task#2)

2) synthetics-update-canary-remove-replica-location-length#task#2 (UpdateCanary)
   status: expected 404, got 400
   $.Message: expected 'Canary not found.', got 'RemoveReplicaLocations is not supported: this emulator does not replicate canaries across Regions'
   $headers.x-amzn-errortype: expected (shaped), got 'ValidationException'

3) synthetics-associated-groups-max-results-range#task#3 (ListAssociatedGroups, 404 -> 404)
   $.Message: expected 'Canary does not exist: arn:aws:synthetics:us-west-2:000000000000:canary:sim2real-absent-3b753', got 'Canary not found.'

Model evidence (services/service-com-amazonaws-synthetics-synthetics/smithy-model/com-amazonaws-synthetics-synthetics.json): StartCanaryDryRun and UpdateCanary both bind Name as an httpLabel and both model ResourceNotFoundException (404); VisualReference and RemoveReplicaLocations are modeled, accepted input members of those operations; ListAssociatedGroups models ResourceNotFoundException (404).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. POST /canary/<name-that-does-not-exist>/dry-run/start with a VisualReference body: emulator answers 400 ValidationException 'VisualReference is not supported...' instead of 404 ResourceNotFoundException 'Canary not found.'.
3. PATCH /canary/<name-that-does-not-exist> with RemoveReplicaLocations=["us-west-2"]: emulator answers 400 ValidationException 'RemoveReplicaLocations is not supported...' instead of 404 ResourceNotFoundException 'Canary not found.'.
4. POST /resource/<canary-arn-that-does-not-exist>/groups: emulator answers 404 with Message 'Canary not found.' instead of 'Canary does not exist: <that arn>'.
