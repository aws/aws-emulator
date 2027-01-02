Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-address-list-in-use-by-traffic-policy-delete
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-address-list-in-use-by-traffic-policy-delete mailmanager-archive-in-use-by-rule-set-delete mailmanager-relay-in-use-by-rule-set-delete-refused
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|DeleteAddressList|4xx->2xx|$
Issue-Key: mailmanager|DeleteAddressList|4xx->2xx|status
Issue-Key: mailmanager|GetAddressList|2xx->4xx|$.AddressListArn
Issue-Key: mailmanager|GetAddressList|2xx->4xx|$.AddressListId
Issue-Key: mailmanager|GetAddressList|2xx->4xx|$.AddressListName
Issue-Key: mailmanager|GetAddressList|2xx->4xx|$.CreatedTimestamp
Issue-Key: mailmanager|GetAddressList|2xx->4xx|$.LastUpdatedTimestamp
Issue-Key: mailmanager|GetAddressList|2xx->4xx|status
Issue-Key: mailmanager|DeleteAddressList|2xx->4xx|$
Issue-Key: mailmanager|DeleteAddressList|2xx->4xx|status
Issue-Key: mailmanager|DeleteArchive|4xx->2xx|$
Issue-Key: mailmanager|DeleteArchive|4xx->2xx|status
Issue-Key: mailmanager|GetArchive|2xx->2xx|$.ArchiveState
Issue-Key: mailmanager|GetArchive|2xx->2xx|$.Retention.RetentionPeriod
Issue-Key: mailmanager|DeleteArchive|2xx->4xx|$
Issue-Key: mailmanager|DeleteArchive|2xx->4xx|status
Issue-Key: mailmanager|DeleteRelay|4xx->2xx|$
Issue-Key: mailmanager|DeleteRelay|4xx->2xx|status
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.Authentication
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.CreatedTimestamp
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.LastModifiedTimestamp
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.RelayArn
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.RelayId
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.RelayName
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.ServerName
Issue-Key: mailmanager|GetRelay|2xx->4xx|$.ServerPort
Issue-Key: mailmanager|GetRelay|2xx->4xx|status
Issue-Key: mailmanager|DeleteRelay|2xx->4xx|$
Issue-Key: mailmanager|DeleteRelay|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: e94606dc946d6fb803e5904f2ab98121e895f6f7

# mailmanager Delete* does not refuse a resource still in use: address list, archive and relay are deleted where AWS answers ConflictException

> _Note: this issue was identified against the code base at commit `e94606dc946d6fb803e5904f2ab98121e895f6f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAddressList

## Description
Mail Manager refuses to delete a resource that another resource still references. The emulator enforces no such reference check for three resource kinds, so the delete succeeds with a hollow 200 and the resource disappears; every later step of the recorded flow then diverges too, because the resource AWS still serves is gone. Three causes. A fixer must close ALL THREE before submitting.

Cause 1 of 3: DeleteAddressList deletes an address list that a traffic policy references.
AWS: the delete is refused with ConflictException and the recorded HTTP status 400 (Smithy: DeleteAddressList errors include com.amazonaws.mailmanager#ConflictException; the model carries @httpError 409 but the recorded wire response for this refusal is 400 with `__type` `com.amazon.pancetta#ConflictException`, so 400 is the requirement). Message: `AddressList <addressListId> is in use by TrafficPolicy(s) with id(s) <comma-separated trafficPolicyIds>` — fixed text `AddressList `, ` is in use by TrafficPolicy(s) with id(s) `; the id and the referencing policy ids come from the request and from emulator state. The address list must remain readable afterwards, and deleting it once the referencing traffic policy is gone must succeed with an empty 200 body.
Emulator: answers 200 with an empty body and removes the address list. The following GetAddressList then fails (status 400 instead of 200, every output member missing) and the delete that AWS accepts after the policy is removed fails with ResourceNotFoundException `Could not find AddressList with id <id>`.
Why: a client loses an address list that is still wired into a live traffic policy — silent data loss plus a traffic policy pointing at a non-existent list — and never sees the refusal it is supposed to handle.
Fix: the reference check in services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/delete_address_list.rs, which must scan stored traffic policies for references to the id before mutating state.
Traces: mailmanager-address-list-in-use-by-traffic-policy-delete#task#4 (the refusal), #task#5 (the list must still read back), #task#9 (the delete AWS accepts afterwards).

Cause 2 of 3: DeleteArchive deletes an archive that a rule set references.
AWS: ConflictException, recorded HTTP status 400, message `Archive <a-<archiveId>> is in use by ruleset with id <<ruleSetId>>.` — fixed text `Archive <`, `> is in use by ruleset with id <`, `>.`; the two ids come from the request and from state. The archive stays ACTIVE. Only after the referencing rule set is deleted does DeleteArchive succeed (200, empty body) and move the archive to PENDING_DELETION (Smithy: com.amazonaws.mailmanager#ArchiveState values ACTIVE, PENDING_DELETION).
Emulator: answers 200, marks the archive PENDING_DELETION immediately, and then refuses the delete AWS accepts with HTTP 409 ConflictException `Archive <id> is already pending deletion.` — a refusal AWS does not emit at that point, and on the wrong status besides.
Why: an archive that a live rule set still writes to is put into pending deletion by a call AWS rejects, and the caller's retry after cleanup is refused.
Fix: the reference check in src/ops/delete_archive.rs (its handler already documents the PENDING_DELETION transition; the missing part is the in-use scan over stored rule sets, and the already-pending refusal must not shadow the accepted delete).
Traces: mailmanager-archive-in-use-by-rule-set-delete#task#3 (the refusal), #task#4 (ArchiveState must still be ACTIVE), #task#8 (the delete AWS accepts afterwards).

Cause 3 of 3: DeleteRelay deletes a relay that a rule set references.
AWS: ConflictException, recorded HTTP status 400, message `Relay <<relayId>> is in use by ruleset with id <<ruleSetId>>.` — same fixed-text/variable split as cause 2 (Smithy: DeleteRelay errors ConflictException, ResourceNotFoundException, ValidationException). The relay stays readable; the delete issued after the rule set is removed returns an empty 200.
Emulator: answers 200 and removes the relay, so the following GetRelay answers 404 with every output member missing, and the accepted delete answers 404 ResourceNotFoundException `Relay does not exist: <id>`.
Why: same silent loss of a resource a live rule set depends on, and the documented conflict never reaches the client.
Fix: the reference check in src/ops/delete_relay.rs.
Traces: mailmanager-relay-in-use-by-rule-set-delete-refused#task#4 (the refusal), #task#5 (the relay must still read back), #task#8 (the delete AWS accepts afterwards).

Note: the HTTP status these refusals must carry (400, not the modelled 409) is also what the companion issue on not-found refusals covers; the status mapping and the missing reference check are separate defects and both must be fixed for these steps to pass.

## Evidence
Cause 1 — DeleteAddressList: expected 400 with body {'__type': 'com.amazon.pancetta#ConflictException', 'Message': 'AddressList <id> is in use by TrafficPolicy(s) with id(s) <id>'}; actual 200 with an empty body. Follow-on GetAddressList: expected 200 carrying AddressListArn/AddressListId/AddressListName/CreatedTimestamp/LastUpdatedTimestamp; actual 400 with none of them. Follow-on DeleteAddressList after cleanup: expected 200 {}; actual 400 {'__type': 'ResourceNotFoundException', 'Message': 'Could not find AddressList with id <id>'}.

Cause 2 — DeleteArchive: expected 400 ConflictException 'Archive <a-...> is in use by ruleset with id <...>.'; actual 200 empty. Follow-on GetArchive: expected ArchiveState 'ACTIVE'; actual 'PENDING_DELETION'. Follow-on DeleteArchive after the rule set is deleted: expected 200 {}; actual 409 {'__type': 'ConflictException', 'Message': 'Archive <id> is already pending deletion.'}.

Cause 3 — DeleteRelay: expected 400 ConflictException 'Relay <...> is in use by ruleset with id <...>.'; actual 200 empty. Follow-on GetRelay: expected 200 with Authentication/RelayArn/RelayId/RelayName/ServerName/ServerPort/CreatedTimestamp/LastModifiedTimestamp; actual 404 with all members missing. Follow-on DeleteRelay after cleanup: expected 200 {}; actual 404 {'__type': 'ResourceNotFoundException', 'Message': 'Relay does not exist: <id>'}.

The ids in all of these messages are per-run values that fill the template; the fixed text and the reference relationship are the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and point a botocore `mailmanager` client at it.
2. Cause 1: create_address_list, create_traffic_policy with a PolicyStatements condition naming that address list, then delete_address_list(AddressListId=<id>) — observe 200 instead of ConflictException, then get_address_list(<id>) and watch it fail.
3. Cause 2: create_archive(Retention={'RetentionPeriod': 'SIX_MONTHS'}), create_rule_set with an ArchiveAction naming it, then delete_archive(ArchiveId=<id>) — observe 200 and an immediate PENDING_DELETION instead of the conflict; delete the rule set and retry delete_archive to see the 409.
4. Cause 3: create_relay, create_rule_set with a DeliverToMailbox/relay action naming it, then delete_relay(RelayId=<id>) — observe 200 and the relay gone.
5. Re-replay the fixture steps listed in trace_ids to confirm.
