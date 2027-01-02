Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeconnections.get-connection-not-found codeconnections.list-tags-for-resource-not-found codeconnections.connection-delete-removes-and-not-found codeconnections.connection-arn-never-reused-after-delete codeconnections.concurrent-delete-connection-exactly-one-succeeds cloudformation__codeconnections.deploy-cfn-codeconnections-connection-and-host-round-trip-and-delete
Issue-Key: codeconnections.get-connection-not-found|run#11|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: codeconnections.list-tags-for-resource-not-found|run#10|AssertionError|assert message == "No connection exists with the ARN", f"message: {message!r}"
Issue-Key: codeconnections.connection-delete-removes-and-not-found|run#10|AssertionError|assert get_message == expected, f"expected message {expected!r}, got {get_message!r}"
Issue-Key: codeconnections.connection-arn-never-reused-after-delete|run#14|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: codeconnections.concurrent-delete-connection-exactly-one-succeeds|run#16|AssertionError|assert all(msg == expected for _, (_code, msg) in errors), (
Issue-Key: cloudformation__codeconnections|GetConnection|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.codeconnections#CodeConnections_20231201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.codeconnections#CodeConnections_20231201
Issue-Commit: 694f5b24bc5446b0195cc53f6d1cd45058c7ec27

# codeconnections: ResourceNotFoundException for an unknown connection ARN returns an emulator-authored message instead of the service's fixed text "No connection exists with the ARN"

> _Note: this issue was identified against the code base at commit `694f5b24bc5446b0195cc53f6d1cd45058c7ec27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnection

## Description
Cause 1 of 1: every CodeConnections operation that addresses a CONNECTION by ARN refuses an ARN that resolves to no stored connection with a `ResourceNotFoundException` whose `Message` the emulator wrote itself, instead of the fixed sentence the service emits for that error class. The error CODE and the 404 classification are correct; the message text is not. This affects at least `GetConnection`, `DeleteConnection` (the losing racers of a concurrent delete) and `ListTagsForResource` on a connection ARN, because all three render the same helper.

AWS: `ResourceNotFoundException` is modeled for `GetConnection`, `DeleteConnection` and `ListTagsForResource` (Smithy: com.amazonaws.codeconnections#ResourceNotFoundException, errorKind client, @httpError 404, member `Message` -> ErrorMessage @length 0..600; doc "Resource not found. Verify the connection resource ARN and try again."). The MESSAGE text itself is recorded behavior only: the recordings show the service answers one FIXED sentence with NO variable part at all — `No connection exists with the ARN` — for a well-formed connection ARN that names no connection, whether it was never minted or has since been deleted. There is no ARN, id, account or request id interpolated into it; the whole string is fixed text.

Emulator: answers code `ResourceNotFoundException` (correct) with the message `Connection with ARN <connectionArn> was not found` — a different sentence that additionally interpolates the request's `ConnectionArn`. Observed, e.g., `Connection with ARN arn:aws:codeconnections:us-west-2:000000000000:connection/abc436be-9470-44a4-9228-4092c813bc5e was not found` from `GetConnection`, and the same sentence from `ListTagsForResource` and from the losing `DeleteConnection` racers. (The ARN inside the observed strings is a per-run value and is NOT part of any requirement — the defect is that an ARN is interpolated at all and that the surrounding wording differs.)

Why: a client, operator runbook or test that matches CodeConnections' refusal sentence for a missing connection never matches the emulator's prose, so not-found handling that keys on the message text (rather than only on the code) takes the wrong branch. The interpolated ARN also makes the emulator's refusal distinguishable per ARN where the service's is uniform, which is exactly what keeps a deleted connection from being probed through its refusal text.

Fix: the connection not-found message template in the codeconnections service state — the one helper every connection-addressed operation renders — so `GetConnection`, `DeleteConnection`, `ListTagsForResource` and the ARN-addressed tagging surface all word this absence as the service does: the fixed text `No connection exists with the ARN`, with no substitutions. The host and repository-link not-found sentences are separate templates and are NOT in scope here. Related but distinct: open issue 20261029T175842Z-codeconnections-refusal-messages-are-emulator-authored-instead-of.md covers the host / repository-link / sync-blocker refusal sentences; it does not name the connection not-found message, so this is net-new.

Traces: codeconnections.get-connection-not-found, codeconnections.list-tags-for-resource-not-found, codeconnections.connection-delete-removes-and-not-found, codeconnections.connection-arn-never-reused-after-delete, codeconnections.concurrent-delete-connection-exactly-one-succeeds, and the multi-service check cloudformation__codeconnections.deploy-cfn-codeconnections-connection-and-host-round-trip-and-delete (whose only failure is the same post-delete `GetConnection` message assertion). Code citation: services/service-com-amazonaws-codeconnections-codeconnections-20231201/src/state.rs:967-969 (`connection_not_found_message`), reached from src/ops/get_connection.rs:172-184 and from `tagging_resource_not_found_message` at src/state.rs:1115-1121.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout:
- codeconnections.get-connection-not-found (GetConnection on a well-formed, never-created connection ARN): code `ResourceNotFoundException` matched; message expected 'No connection exists with the ARN', got 'Connection with ARN arn:aws:codeconnections:us-west-2:000000000000:connection/abc436be-9470-44a4-9228-4092c813bc5e was not found'.
- codeconnections.list-tags-for-resource-not-found (ListTagsForResource on a connection ARN of no resource): expected 'No connection exists with the ARN', got 'Connection with ARN arn:aws:codeconnections:us-west-2:000000000000:connection/55bf9b7e-b578-4c4e-8800-7983c5f1e951 was not found'.
- codeconnections.connection-delete-removes-and-not-found (GetConnection after DeleteConnection): expected 'No connection exists with the ARN', got 'Connection with ARN arn:aws:codeconnections:us-west-2:000000000000:connection/32e7984e-eacb-c4d3-949b-7974abf7aef1 was not found'.
- codeconnections.connection-arn-never-reused-after-delete: expected 'No connection exists with the ARN', got 'Connection with ARN arn:aws:codeconnections:us-west-2:000000000000:connection/6a1512bd-15da-88cc-3ba4-4de5db775ed4 was not found'.
- codeconnections.concurrent-delete-connection-exactly-one-succeeds: exactly one DeleteConnection succeeded (correct), but all 7 losing racers returned 'Connection with ARN arn:aws:codeconnections:us-west-2:000000000000:connection/3f94fbc0-b0f8-afb8-f04d-d12d3ee29622 was not found' where every losing racer must see 'No connection exists with the ARN'.
- cloudformation__codeconnections.deploy-cfn-codeconnections-connection-and-host-round-trip-and-delete: after the CloudFormation stack delete, expect_error(GetConnection) expected ('ResourceNotFoundException', 'No connection exists with the ARN'), got ('ResourceNotFoundException', 'Connection with ARN arn:aws:codeconnections:us-west-2:000000000000:connection/ae534e3c-ee36-0a5b-ec40-c8a61c535c0e was not found').

Fixed text vs variable parts: AWS's message is entirely fixed text — 'No connection exists with the ARN' — with no request- or state-derived substitution. The emulator's message is 'Connection with ARN ' + <ConnectionArn from the request> + ' was not found'; the ARNs and connection UUIDs quoted above are per-run values, not requirements.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a botocore `codeconnections` client at it.
2. CreateConnection(ConnectionName=<unique>, ProviderType='GitHub') and keep the returned ConnectionArn; confirm GetConnection on it succeeds (positive control).
3. Build a sibling ARN by replacing the UUID after 'connection/' with a fresh uuid4 and call GetConnection(ConnectionArn=<bogus arn>). Observe code `ResourceNotFoundException` but Message 'Connection with ARN <bogus arn> was not found'; AWS answers Message 'No connection exists with the ARN'.
4. Call ListTagsForResource(ResourceArn=<bogus connection arn>) — same divergent sentence.
5. DeleteConnection the real connection, then GetConnection it again — same divergent sentence. Fire several concurrent DeleteConnection calls for one ARN: the losers all carry the divergent sentence.
6. Replay the suite checks codeconnections.get-connection-not-found, codeconnections.list-tags-for-resource-not-found, codeconnections.connection-delete-removes-and-not-found, codeconnections.connection-arn-never-reused-after-delete, codeconnections.concurrent-delete-connection-exactly-one-succeeds and cloudformation__codeconnections.deploy-cfn-codeconnections-connection-and-host-round-trip-and-delete to confirm the fix.
