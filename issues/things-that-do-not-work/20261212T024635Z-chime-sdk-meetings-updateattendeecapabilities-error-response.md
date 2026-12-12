Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: f7c77341f9aac9bd0a6e42aa7944fa4477b38463

# UpdateAttendeeCapabilities resolves the AttendeeId before judging the capability set, so a forbidden set is answered 403 instead of the documented 400

_Filed: 2026-12-12T02:46:35Z_
_Operation: UpdateAttendeeCapabilities | Class: error-response_

> _Note: this issue was identified against the code base at commit `f7c77341f9aac9bd0a6e42aa7944fa4477b38463`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE rule for when a request-supplied capability set is judged: it is judged from the request and the meeting's features alone, BEFORE the store is asked what it holds for the identity the request names. `CreateAttendee`, `BatchCreateAttendee` and `CreateMeetingWithAttendees` all follow it through `crate::state::attendee_capability_refusal` / `admit_attendee` (the set is judged at step 2, the identity's stored attendee only at step 3), and a test pins that ordering for the creation routes.

`UpdateAttendeeCapabilities` does the opposite: its handler settles the (MeetingId, AttendeeId) pair FIRST and returns that pair's refusal, so the capability verdict is never reached when the `AttendeeId` names no attendee of the meeting. A request that carries a capability set the meeting's features forbid AND an AttendeeId the meeting does not hold is answered `ForbiddenException` (HTTP 403, "Attendee <id> is not in the meeting <id>") instead of the `BadRequestException` (HTTP 400) the same forbidden set earns on every other route — including the create route for an identity the meeting already holds an attendee for, which is the case the crate deliberately refuses with 400.

The model's own documentation for this operation states the 400 unconditionally ("all API requests that include ... will be rejected with ValidationError 400"), which is the sentence the crate quotes as the reason the set is judged ahead of anything the store holds. No comment, doc or test in the crate claims the update route is exempt: the only test covering absent ids on this route (`attendee_capabilities.rs:448`) uses the admissible set `capability_set("Send", "Send", "None")`, so it pins nothing about this precedence.

## Evidence

The rule, stated once in this crate on the helper every route reads — `services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state.rs:1041-1045`:

    /// Every caller judges the set it was GIVEN before it resolves what the store already
    /// holds for that identity: the documentation refuses every request that includes a
    /// forbidden value ("all API requests that include …"), so the refusal follows from the
    /// request and the meeting's features alone — never from whether the identity named
    /// already has an attendee.
    pub fn capability_problem(

Restated for the creation routes — `src/state/attendee_admission.rs:221-224`:

    /// Reads neither the store nor the identity the item names: the documentation refuses every
    /// request that includes a forbidden value ("all API requests that include …"), so the
    /// verdict follows from the set and the meeting alone

and implemented that way in `src/state/attendee_admission.rs:391-413` ((2) the capability verdict, then (3) "The identity's stored attendee, when the meeting already holds one").

The handler that breaks it — `src/ops/update_attendee_capabilities.rs:241-245` (identity resolved and refused first):

        if let Some(refusal) =
            store.addressed_attendee_refusal(&input.meeting_id, &input.attendee_id)
        {
            return Err(refused(refusal));
        }

with the capability verdict only afterwards, at `src/ops/update_attendee_capabilities.rs:265-272`:

        if let Some(problem) =
            crate::state::capability_problem(&input.capabilities, meeting.meeting.meeting_features.as_ref())
        { ... BadRequestException ... }

The refusal the earlier return produces is HTTP 403 — `src/state.rs:460-463`: `pub fn attendee_not_in_meeting(attendee_id: &str, meeting_id: &str) -> ForbiddenException`.

Model text for this very operation (`smithy_query(query="doc",shape="UpdateAttendeeCapabilities")`): "If you specify MeetingFeatures:Video:MaxResolution:None when you create a meeting, all API requests that include SendReceive, Send, or Receive for AttendeeCapabilities:Video will be rejected with ValidationError 400."

Test coverage: the creation-route ordering is pinned by `tests/all/capability_refusal_message.rs:541` (`a_capability_set_is_judged_before_the_external_user_id_replay`) and `tests/all/attendee_admission_one_rule.rs:622`; the update route's absent-id rows use an ADMISSIBLE set (`tests/all/attendee_capabilities.rs:468`: `let requested = capability_set("Send", "Send", "None");`), so no test pins the case described here.

## Steps to Reproduce

1. CreateMeeting with `MeetingFeatures.Video.MaxResolution = "None"` — note the returned `MeetingId` M.
2. CreateAttendee in M with no `Capabilities` (admitted, takes the meeting's documented defaults).
3. Call `PUT /meetings/M/attendees/00000000-0000-4000-8000-000000000000/capabilities` (a well-formed GuidString naming no attendee of M) with `Capabilities = {Audio: "SendReceive", Video: "SendReceive", Content: "None"}`.
4. Expected per the crate's own rule (src/state.rs:1041-1045) and the operation's model doc: HTTP 400 `BadRequestException`, "Attendee's video capability must be None if MeetingFeatures is configured with Video:MaxResolution:None".
5. Actual: HTTP 403 `ForbiddenException`, "Attendee <00000000-...> is not in the meeting <M>" — the capability verdict is never reached.
6. Contrast: `POST /meetings/M/attendees` with the same forbidden set for an `ExternalUserId` the meeting already holds an attendee for is refused 400 (pinned by tests/all/capability_refusal_message.rs:541), so one forbidden set gets two different classes of answer depending on the route.
