Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-fleet-events-and-ec2-limits
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-fleet-events-and-ec2-limits gamelift-search-game-sessions-unknown-sort-order-rejected
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|DescribeFleetEvents|2xx->2xx|$.Events[*]
Issue-Key: gamelift|SearchGameSessions|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 98e781356a8433b19c8770bb8ebd0f5d08d4eef3

# GameLift fleet event log and sort-expression refusal carry emulator-authored text

> _Note: this issue was identified against the code base at commit `98e781356a8433b19c8770bb8ebd0f5d08d4eef3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeFleetEvents

## Description
Two net-new causes in the gamelift emulator, both cases of the emulator composing its OWN prose (and its own ordering) where GameLift has a fixed sentence. 2 causes; both must be closed.

Cause 1 of 2: DescribeFleetEvents reports a fleet's event log oldest-first, words both of its entries in the emulator's own sentences, and records the location entry against the fleet's home region instead of the location the request named. (Operation: DescribeFleetEvents; fixture gamelift-fleet-events-and-ec2-limits step task#3.)

AWS: Smithy (services/service-com-amazonaws-gamelift-gamelift/smithy-model/com-amazonaws-gamelift-gamelift.json) models DescribeFleetEvents -> DescribeFleetEventsOutput$Events : EventList of Event{EventId, ResourceId, EventCode (enum EventCode), Message (NonEmptyString), EventTime (Timestamp), PreSignedLogUrl, Count (1..101)}; the operation doc says only "a collection of event log entries matching the request are returned" and Event$EventCode documents FLEET_CREATED as "A fleet resource was successfully created ... Event messaging includes the fleet ID." The ORDER of the collection and the exact Message text are recorded behavior only - the model states neither. The recording for an ANYWHERE fleet created with one custom location shows a two-entry log returned NEWEST FIRST: Events[0] is the LOCATION_CREATED entry (the later EventTime) and Events[1] is the FLEET_CREATED entry (the earlier EventTime), each with its own distinct EventTime. The FLEET_CREATED Message is the fixed text "Fleet " + the fleet id from the request/state + " has been created with state " + the fleet's status + "." (recorded: "Fleet fleet-418cc276-e011-d144-5d4b-787229b031af has been created with state ACTIVE."). The LOCATION_CREATED Message is the fixed text "Location " + the location name the fleet was created with/added for + " has been created with status as NEW", with NO trailing period and no mention of the fleet (recorded: "Location custom-sim2real-probe-gamelift-loc-ev-daee4e9d has been created with status as NEW"). Only the quoted fixed text is the requirement; the fleet id, the location name, the status and the EventTime are values from the request and the service's state. Note the location entry is about the LOCATION THE REQUEST NAMED (the custom site the Anywhere fleet was created with), not about the fleet's home region.

Emulator: answers 200 with the same two event codes but in the opposite order and with different text - Events[0] = {EventCode: "FLEET_CREATED", Message: "Fleet <fleetId> was created with a status of ACTIVE."} and Events[1] = {EventCode: "LOCATION_CREATED", Message: "Location us-west-2 was created for fleet <fleetId>."}, both carrying the SAME EventTime. So three things diverge at once: (i) the list is oldest-first, (ii) each Message is the emulator's own sentence ("was created with a status of <status>." instead of "has been created with state <status>."; "Location <loc> was created for fleet <fleetId>." instead of "Location <loc> has been created with status as NEW"), and (iii) the LOCATION_CREATED entry names the fleet's home region (us-west-2) rather than the custom location the CreateFleet request listed, so the entry a caller uses to track the location it asked for is about a location it never named. Both entries also share one timestamp, so even a client that re-sorts on EventTime cannot recover AWS's order.

Why: DescribeFleetEvents is the troubleshooting surface for fleet and location bring-up - CreateFleetLocations' own doc tells callers to "track the status of each new location by monitoring location creation events using DescribeFleetEvents". A client that reads Events[0] as the most recent entry (the documented, recorded shape of a paginated newest-first log) gets the oldest entry instead, and a client that waits for or greps the LOCATION_CREATED entry for the location it created never finds it, because the emulator's entry names a different location. Any operator or test matching GameLift's sentences ("has been created with state", "has been created with status as NEW") never matches.

Fix: the fleet-event log in state and the operation's read of it - the ordering belongs in crate::state::fleet_events (the log read must hand entries back newest-first for this operation, and distinct changes must not share one instant), the two Message templates belong in the same module's message builders, and the location entry must be recorded for the location the CreateFleet/CreateFleetLocations request named rather than for the fleet's home region.

Traces: fixture gamelift-fleet-events-and-ec2-limits step task#3 (DescribeFleetEvents, 200->200, $.Events[0] and $.Events[1] both mismatched). Emulator source carrying the behavior: services/service-com-amazonaws-gamelift-gamelift/src/ops/describe_fleet_events.rs lines 222-231 (reads state.fleet_events_in_order(..) and pages it as-is), services/service-com-amazonaws-gamelift-gamelift/src/state/fleet_events.rs lines 228-241 (fleet_events_in_order documents and returns "oldest first"), lines 128-132 (fleet_created_message formats "Fleet {fleet_id} was created with a status of {status}.") and lines 158-162 (location_created_message formats "Location {location} was created for fleet {fleet_id}.").

Cause 2 of 2: SearchGameSessions refuses a SortExpression whose order keyword is neither ASC nor DESC with the wrong lead-in sentence and an invented trailer clause. (Operation: SearchGameSessions; fixture gamelift-search-game-sessions-unknown-sort-order-rejected step task#3.)

AWS: Smithy binds InvalidRequestException (client, httpError 400) to SearchGameSessions, and SearchGameSessionsInput$SortExpression is NonZeroAndMaxString @length 1..1024 whose doc gives the two documented orders, "ASC (ascending) and DESC (descending)". The message TEXT is recorded behavior only - the model documents no wording. The recorded refusal is a 400 InvalidRequestException whose Message is the fixed text "Invalid Sort Expression given: " followed by the request's own SortExpression text verbatim, and NOTHING else - no clause naming the offending order token (recorded: "Invalid Sort Expression given: playerSessionCount SIDEWAYS" for SortExpression "playerSessionCount SIDEWAYS"). Fixed text: "Invalid Sort Expression given: "; variable part: the SortExpression value from the request.

Emulator: answers 400 with the right error code but Message "Invalid Sort Expression: <expression>. Invalid order: <order>" - for the recorded request "Invalid Sort Expression: playerSessionCount SIDEWAYS. Invalid order: SIDEWAYS". Two divergences in one sentence: the lead-in drops AWS's "given" ("Invalid Sort Expression: " instead of "Invalid Sort Expression given: "), and the whole trailing clause ". Invalid order: <order>" is the emulator's own invention - GameLift ends the sentence at the expression.

Why: InvalidRequestException is shared by every input fault of SearchGameSessions, so the Message is the only discriminator a client, log scraper or test has for "your sort expression is not readable". Code that matches GameLift's sentence never fires against the emulator, and a developer reading the emulator's text learns a sentence AWS never produces.

Fix: the search-expression refusal builder - the SORT member's refusal must be the expression alone under the "Invalid Sort Expression given: " lead-in, so the sort-order branch must stop supplying a reason clause and the lead-in for the Sort member must carry "given". This is NOT covered by the open issue 20261211T121200Z-gamelift-searchgamesessions-refuses-an-unknown-filter-operand-with.md: that issue is about the FILTER member's trailer ("Unknown operand: X" vs "Error is Invalid operand X") and explicitly records that the SortExpression call in its check PASSED; it says nothing about the Sort lead-in needing "given" or about the sort-order refusal carrying no trailer at all, so fixing it would leave this refusal diverging.

Traces: fixture gamelift-search-game-sessions-unknown-sort-order-rejected step task#3 (SearchGameSessions, 400->400, $.Message mismatched). Emulator source carrying the wording: services/service-com-amazonaws-gamelift-gamelift/src/state/session_search.rs lines 537-548 (SessionSort::parse returns invalid_search_expression(.., Some(format!("Invalid order: {order}")))) and lines 128-138 (invalid_search_expression formats "Invalid {member} Expression: {expression}. {reason}"), reached from services/service-com-amazonaws-gamelift-gamelift/src/ops/search_game_sessions.rs where the refusal is mapped to InvalidRequestException.

No other open gamelift issue covers either cause: 20261209T091903Z-gamelift-fleet-and-alias-bodies-omit-modeled-members.md covers omitted/mis-rendered fleet and alias members, 20261209T091903Z-gamelift-game-session-placement-conflict-and-state-errors.md covers invented messages on the game-session-PLACEMENT operations, 20261209T091903Z-gamelift-input-constraint-violations-answer-validationexception-with-no.md covers input-constraint ValidationException bodies, and 20261209T091903Z-gamelift-flexmatch-tickets-never-leave-searching-and-matchmaking.md covers FlexMatch. None names DescribeFleetEvents or the sort-expression refusal.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator_up=true, 617 steps, 377 passed, score 61.1%). Two divergence clusters are owned by no open issue and blocked by no stub:

Cause 1 - fixture gamelift-fleet-events-and-ec2-limits, step task#3, operation DescribeFleetEvents, verdict mismatch, expected_status 200 / actual_status 200:
  $.Events[0]: missing (expected {'Count': 1, 'EventCode': 'LOCATION_CREATED', 'EventId': 'abba571b-fabc-40d6-91b4-8af079e2bcfb', 'EventTime': 1788718139.973, 'Message': 'Location custom-sim2real-probe-gamelift-loc-ev-daee4e9d has been created with status as NEW', 'ResourceId': 'fleet-418cc276-e011-d144-5d4b-787229b031af'}, got {'EventId': 'bbcf77b3-3b0a-b741-0950-e2f114eca08b', 'ResourceId': 'fleet-418cc276-e011-d144-5d4b-787229b031af', 'EventCode': 'FLEET_CREATED', 'Message': 'Fleet fleet-418cc276-e011-d144-5d4b-787229b031af was created with a status of ACTIVE.', 'EventTime': 1797024375.9129915, 'Count': 1})
  $.Events[1]: missing (expected {'Count': 1, 'EventCode': 'FLEET_CREATED', 'EventId': '053f8567-718e-4d00-9239-b927d1b3998b', 'EventTime': 1788718139.961, 'Message': 'Fleet fleet-418cc276-e011-d144-5d4b-787229b031af has been created with state ACTIVE.', 'ResourceId': 'fleet-418cc276-e011-d144-5d4b-787229b031af'}, got {'EventId': '4b4f44d0-9f37-228a-ad89-d1f5c6fa19e6', 'ResourceId': 'fleet-418cc276-e011-d144-5d4b-787229b031af', 'EventCode': 'LOCATION_CREATED', 'Message': 'Location us-west-2 was created for fleet fleet-418cc276-e011-d144-5d4b-787229b031af.', 'EventTime': 1797024375.9129915, 'Count': 1})

  Reading that as templates (EventIds and EventTimes are per-run values and are NOT the finding):
    expected Events[0].EventCode = LOCATION_CREATED, Events[1].EventCode = FLEET_CREATED   (newest entry first)
    actual   Events[0].EventCode = FLEET_CREATED,    Events[1].EventCode = LOCATION_CREATED (oldest entry first)
    expected FLEET_CREATED Message  = "Fleet " + <fleetId> + " has been created with state " + <status> + "."
    actual   FLEET_CREATED Message  = "Fleet " + <fleetId> + " was created with a status of " + <status> + "."
    expected LOCATION_CREATED Message = "Location " + <location named by the request> + " has been created with status as NEW"   (no trailing period)
    actual   LOCATION_CREATED Message = "Location " + <fleet's home region> + " was created for fleet " + <fleetId> + "."
    expected EventTimes differ per entry (1788718139.973 vs 1788718139.961); actual EventTimes are identical for both entries.

Cause 2 - fixture gamelift-search-game-sessions-unknown-sort-order-rejected, step task#3, operation SearchGameSessions, verdict mismatch, expected_status 400 / actual_status 400:
  $.Message: value_mismatch (expected 'Invalid Sort Expression given: playerSessionCount SIDEWAYS', got 'Invalid Sort Expression: playerSessionCount SIDEWAYS. Invalid order: SIDEWAYS')

  As templates:
    expected Message = "Invalid Sort Expression given: " + <SortExpression from the request>
    actual   Message = "Invalid Sort Expression: " + <SortExpression> + ". Invalid order: " + <order token>
  The HTTP status (400) and the error code (InvalidRequestException) already match; only the message text diverges.

## Steps to Reproduce
Prerequisite: boot the emulator built from this checkout and replay the wire corpus simparity-wire-aws-v1.

Cause 1 (DescribeFleetEvents) - replay fixture gamelift-fleet-events-and-ec2-limits, step task#3, or by hand:
1. CreateLocation(LocationName="custom-<name>").
2. CreateFleet(Name=<fleet name>, ComputeType="ANYWHERE", Locations=[{Location: "custom-<name>"}]) and note FleetAttributes.FleetId.
3. DescribeFleetEvents(FleetId=<that fleet id>) -> 200.
4. Read Events. AWS returns the log newest-first: Events[0] is the LOCATION_CREATED entry for "custom-<name>" with Message "Location custom-<name> has been created with status as NEW", Events[1] is the FLEET_CREATED entry with Message "Fleet <fleetId> has been created with state ACTIVE.", and the two EventTimes differ. The emulator returns Events[0] = FLEET_CREATED with Message "Fleet <fleetId> was created with a status of ACTIVE." and Events[1] = LOCATION_CREATED for the fleet's home region (us-west-2) with Message "Location us-west-2 was created for fleet <fleetId>.", both stamped with the same EventTime.

Cause 2 (SearchGameSessions) - replay fixture gamelift-search-game-sessions-unknown-sort-order-rejected, step task#3, or by hand:
1. CreateLocation + CreateFleet(ComputeType="ANYWHERE") as above; wait for the fleet to reach ACTIVE.
2. SearchGameSessions(FleetId=<fleet>, SortExpression="playerSessionCount DESC") -> 200 with GameSessions == [] (this already passes).
3. SearchGameSessions(FleetId=<fleet>, SortExpression="playerSessionCount SIDEWAYS") -> the call is refused 400 InvalidRequestException. Read Error.Message.
4. The Message must be exactly the fixed text "Invalid Sort Expression given: " followed by the request's own SortExpression and nothing more ("Invalid Sort Expression given: playerSessionCount SIDEWAYS"). The emulator answers "Invalid Sort Expression: playerSessionCount SIDEWAYS. Invalid order: SIDEWAYS" - missing "given" in the lead-in and adding a trailer clause AWS does not emit.
