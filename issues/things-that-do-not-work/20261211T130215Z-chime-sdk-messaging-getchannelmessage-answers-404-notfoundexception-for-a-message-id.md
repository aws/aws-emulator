Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: chime-sdk-messaging.deleted-message-read-back-forbidden-rejected chime-sdk-messaging.non-persistent-message-read-back-rejected
Issue-Shape-Id: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Key: chime-sdk-messaging.deleted-message-read-back-forbidden-rejected|run#16|AssertionError|assert got == _DENIED, (
Issue-Key: chime-sdk-messaging.non-persistent-message-read-back-rejected|run#11|AssertionError|assert refused == "ForbiddenException", (
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Trace-Services: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: e0ff0b13bc28e8e8b72437bbfbf9ae648575a695

# GetChannelMessage answers 404 NotFoundException for a message id a readable channel holds no message for, where AWS answers 403 ForbiddenException

> _Note: this issue was identified against the code base at commit `e0ff0b13bc28e8e8b72437bbfbf9ae648575a695`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetChannelMessage

## Description
One root cause, reached by two behavioral checks.

Cause 1 of 1: GetChannelMessage classifies "the channel resolved and the caller may read it, but it holds no message under this MessageId" as the modelled NotFoundException (404). Real Chime SDK messaging refuses that lookup with ForbiddenException (403) and the message "You do not have sufficient access to perform this action." — a message id the service will not serve is reported as an access refusal, never as an absent resource, so a caller cannot distinguish "never existed / not persisted / deleted" from "not yours". The two ways a readable channel ends up holding no message for an id both land on this one branch: (a) an AppInstanceAdmin deleted the message with DeleteChannelMessage, and (b) the message was sent with Persistence=NON_PERSISTENT, so its acknowledged MessageId was never stored. Failing checks: chime-sdk-messaging.deleted-message-read-back-forbidden-rejected, chime-sdk-messaging.non-persistent-message-read-back-rejected.

AWS: Smithy GetChannelMessage (GET /channels/{ChannelArn}/messages/{MessageId}) models both ForbiddenException (403) and NotFoundException (404); the recorded behavior of the service is that an unservable MessageId inside a resolvable, readable channel is the 403 ForbiddenException with the fixed sentence "You do not have sufficient access to perform this action." (that sentence is the whole message — it interpolates nothing from the request or from state). The same refusal is what the recordings show for GetChannelMessageStatus on such an id, which is consistent with the model: GetChannelMessageStatus declares NO NotFoundException at all (errors: BadRequestException 400, ForbiddenException 403, ServiceFailureException 500, ServiceUnavailableException 503, ThrottledClientException 429, UnauthorizedClientException 401), and neither does UpdateChannelMessage or DeleteChannelMessage. Recorded behavior only for which of the two modelled errors GetChannelMessage picks; the model does not state it.

Emulator: both checks got ('NotFoundException', 'The specified message was not found.') from GetChannelMessage where they expected ('ForbiddenException', 'You do not have sufficient access to perform this action.'). The choice is deliberate in the handler: the message lookup maps the miss to not_found(MESSAGE_NOT_FOUND_MESSAGE), reasoning by analogy with DescribeChannelBan / DescribeChannelModerator. That analogy is what diverges — a message is not reported like the other sub-resources of a readable channel. Both the HTTP status (404 vs 403), the error code (NotFoundException vs ForbiddenException) and the message text diverge.

Why: a client that probes a message id gets a 404 that reads as "this id is free / the channel is fine" instead of the 403 AWS uses to deny the read. Error-handling code branching on ForbiddenException (retry after an admin grant lands, surface "no access", stop polling a deleted or ephemeral message) never fires, while NotFoundException handlers — which on real AWS are unreachable for this case — fire instead. It also leaks existence information AWS deliberately hides: the emulator tells an unauthorized or ephemeral-id caller that the message is specifically absent.

Fix: the message-resolution branch of the GetChannelMessage handler (the ok_or_else on the channel's message lookup, after the readable_channel gate) must answer the modelled ForbiddenException with AWS's access sentence instead of NotFoundException; the sibling read GetChannelMessageStatus must answer the same way for the same condition, since it models no 404. Deletion and NON_PERSISTENT storage themselves behave correctly (the deletion lands, the history keeps only the surviving/persistent id) — only the read-back classification is wrong.

Traces: chime-sdk-messaging.deleted-message-read-back-forbidden-rejected (GetChannelMessage of a message an AppInstanceAdmin deleted, asked by its author); chime-sdk-messaging.non-persistent-message-read-back-rejected (GetChannelMessage on the MessageId returned by a NON_PERSISTENT SendChannelMessage). Handler citation: services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/get_channel_message.rs:201-211.

## Evidence
Check chime-sdk-messaging.deleted-message-read-back-forbidden-rejected:
  AssertionError: GetChannelMessage of a deleted message by the author got ('NotFoundException', 'The specified message was not found.'), expected ('ForbiddenException', 'You do not have sufficient access to perform this action.')

Check chime-sdk-messaging.non-persistent-message-read-back-rejected:
  AssertionError: GetChannelMessage on a NON_PERSISTENT message's id got 'NotFoundException', expected 'ForbiddenException'

Expected (AWS): HTTP 403, Error.Code = ForbiddenException, Error.Message = "You do not have sufficient access to perform this action." — entirely fixed text, no request- or state-derived parts.
Actual (emulator): HTTP 404, Error.Code = NotFoundException, Error.Message = "The specified message was not found." — also fixed text, but the wrong error class and status.

Model support: smithy_query(operation="GetChannelMessageStatus") lists no NotFoundException among its errors, so the emulator's own sibling path cannot even express the 404 it chose here; GetChannelMessage's 404 exists but is not the refusal AWS uses for an unservable MessageId.

Note: the open issue 20261209T154507Z-chime-sdk-messaging-getchannelmessage-wrong-behavior.md (targeted-message visibility) touches the same handler but covers a different rule (Target visibility on a message that IS returned) and does not cover this mis-classified refusal.

## Steps to Reproduce
Scenario A (deleted message):
1. CreateAppInstance; create AppInstanceUsers `admin` and `author`; CreateAppInstanceAdmin for `admin`.
2. As `admin`, CreateChannel (Mode=RESTRICTED, Privacy=PRIVATE); BatchCreateChannelMembership to add `author`.
3. As `author`, SendChannelMessage (Type=STANDARD, Persistence=PERSISTENT) twice; keep both MessageIds.
4. As `admin`, DeleteChannelMessage on the first MessageId (retry while the admin grant lands).
5. As `author` (and again as `admin`), GET /channels/{ChannelArn}/messages/{deletedMessageId}.
   Observed: 404 NotFoundException "The specified message was not found."
   Expected: 403 ForbiddenException "You do not have sufficient access to perform this action."
6. Same expectation for GetChannelMessage?scope=message-status (GetChannelMessageStatus) on that id, and for UpdateChannelMessage by its sender; the surviving message must still read back and still be editable.

Scenario B (non-persistent message):
1. CreateAppInstance; create AppInstanceUser `sender`; as `sender` CreateChannel (RESTRICTED/PRIVATE).
2. As `sender`, SendChannelMessage with Persistence=NON_PERSISTENT; it returns Status.Value=SENT and a MessageId.
3. GET /channels/{ChannelArn}/messages/{thatMessageId} as `sender`.
   Observed: 404 NotFoundException "The specified message was not found."
   Expected: 403 ForbiddenException "You do not have sufficient access to perform this action."
4. Control that must keep passing: a PERSISTENT message through the same channel reads back, and ListChannelMessages lists only the persistent id.
