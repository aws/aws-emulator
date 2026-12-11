Issue-Source: trace-sweep-divergence
Issue-Trace: cleanrooms-collaboration-update-and-member-status-listing
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanrooms-collaboration-update-and-member-status-listing
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|UpdateCollaboration|2xx->2xx|$.collaboration.memberStatus
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f

# cleanrooms UpdateCollaboration reports memberStatus ACTIVE for a caller AWS still reports as INVITED

> _Note: this issue was identified against the code base at commit `d74221c42ce8f4c5f8ecc663d75ab9df25d78b5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCollaboration

## Description
Cause 1 of 1: UpdateCollaboration's returned collaboration reports the caller's member status as ACTIVE where AWS reports INVITED.
  AWS: Smithy: UpdateCollaboration output member `collaboration` is required; Collaboration.memberStatus is required and targets the MemberStatus enum, whose values are exactly [INVITED, ACTIVE, LEFT, REMOVED], documented as "The status of a member in a collaboration." Recorded response for this update: 200 with $.collaboration.memberStatus = "INVITED" — i.e. the value tracks the calling member's real state in the collaboration at the time of the call and is not constant across a collaboration's life.
  Emulator: 200 with $.collaboration.memberStatus = "ACTIVE".
  Hypothesis: the emulator fills memberStatus with a constant ACTIVE (or with the creator's nominal state) instead of deriving it from whether the calling account has actually joined — in Clean Rooms a member that has been added to a collaboration but has no membership yet is INVITED and only becomes ACTIVE once its membership exists; LEFT/REMOVED are the other reachable states. The enum's four values are modeled, so a projection that can only ever emit ACTIVE cannot represent the lifecycle.
  Why: memberStatus is the signal a client uses to decide whether it still has to create (or accept) a membership, and ListCollaborations filters on it. Always reporting ACTIVE makes an un-joined member look joined: onboarding flows skip CreateMembership and then fail against membership-scoped operations, and a client cannot detect a member that has left or been removed.
  Fix: the UpdateCollaboration handler's Collaboration projection (shared with the other collaboration read paths) must derive memberStatus from the caller's membership state in the collaboration state store rather than hardcoding a value.
  Traces: cleanrooms-collaboration-update-and-member-status-listing#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout.

cleanrooms-collaboration-update-and-member-status-listing#task#5 UpdateCollaboration — 200 -> 200, but $.collaboration.memberStatus: value_mismatch (expected 'INVITED', got 'ACTIVE'). Every other asserted member of the returned collaboration matched, so the divergence is the member-status derivation alone. This divergence is not covered by any open cleanrooms issue (the open "success responses omit modeled members and mis-populate derived fields" issue does not list UpdateCollaboration.memberStatus).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Create a collaboration whose calling member has not yet created a membership, then PATCH /collaborations/{collaborationIdentifier} with a new name/description.
3. Read $.collaboration.memberStatus in the 200 response: AWS returns INVITED for a member that has not joined; the emulator returns ACTIVE.
