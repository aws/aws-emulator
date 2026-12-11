Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: gamelift.search-game-sessions-unknown-filter-operand-rejected
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift.search-game-sessions-unknown-filter-operand-rejected|run#20|AssertionError|message.startswith("Invalid Filter Expression: ")
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 8db820a181e464426352c09093f6049183606f5e

# GameLift SearchGameSessions refuses an unknown filter operand with an invented trailer instead of AWS's "Error is Invalid operand <operand>"

> _Note: this issue was identified against the code base at commit `8db820a181e464426352c09093f6049183606f5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchGameSessions

## Description
Cause 1 of 1: SearchGameSessions refuses a FilterExpression whose operand is not a game session attribute with the correct status and error code, but with a message trailer the service never emits.

AWS: SearchGameSessions binds InvalidRequestException (Smithy: services/service-com-amazonaws-gamelift-gamelift/smithy-model/com-amazonaws-gamelift-gamelift.json, SearchGameSessions errors include InvalidRequestException, client, httpError 400 — "One or more parameter values in the request are invalid. Correct the invalid parameter values before retrying."; FilterExpression -> NonZeroAndMaxString @length 1..1024, documented operands "gameSessionName, gameSessionId, gameSessionProperties, maximumSessions, creationTimeMillis, playerSessionCount, hasAvailablePlayerSessions"). The message TEXT for an unreadable expression is recorded behavior only — the model documents no wording. The recorded behavior is a 400 InvalidRequestException whose Message is composed of fixed text "Invalid Filter Expression: ", then the request's own FilterExpression text verbatim, then the fixed text ". Error is Invalid operand ", then the offending operand token taken from that expression. For the recorded request (FilterExpression "playerLimit = 8") that renders as "Invalid Filter Expression: playerLimit = 8. Error is Invalid operand playerLimit" — the expression and the operand are values from the request, only "Invalid Filter Expression: " and ". Error is Invalid operand " are fixed text.

Emulator: answers 400 InvalidRequestException (code matches) with Message "Invalid Filter Expression: <expression>. Unknown operand: <operand>" — for the recorded request "Invalid Filter Expression: playerLimit = 8. Unknown operand: playerLimit". The leading sentence and the two variable parts are right; the trailer clause is the emulator's own invention ("Unknown operand: X" instead of "Error is Invalid operand X"). The legal-neighbour call (FilterExpression "maximumSessions = 8") and the SortExpression call in the same check both behave correctly, so the defect is confined to the refusal trailer, not to expression parsing.

Why: InvalidRequestException is shared by every input fault of this operation, so the Message is the ONLY discriminator a client or operator has for "this operand is not a game session attribute". Code that matches or logs GameLift's sentence (or asserts on it, as this check does) never fires against the emulator, and a developer reading the emulator's text learns a trailer AWS never produces.

Fix: the refusal-message builder for search expressions — crate::state::session_search's unknown_operand/unknown_operand_message helper, which formats the trailer as "Unknown operand: {operand}" and is reached from the SearchGameSessions handler's FilterExpression parse. The sibling trailers in the same builder ("Invalid value: …", "Invalid comparator: …") are also this module's own wording and should be checked against recorded GameLift text while that file is open; only the unknown-operand trailer is grounded in a failing check here.

Traces: gamelift.search-game-sessions-unknown-filter-operand-rejected.

No open issue covers this: 20261209T091903Z-gamelift-game-session-placement-conflict-and-state-errors.md covers invented messages on the game-session-PLACEMENT operations, and 20261210T115815Z-gamelift-5-net-new-behavioral-defects-acceptance-required.md covers the five other gamelift behavioral defects in this suite run; neither names SearchGameSessions filter-expression refusals.

## Evidence
Behavioral suite simparity-behavioral-aws-v1, check gamelift.search-game-sessions-unknown-filter-operand-rejected, [mismatch]:

  AssertionError: unknown operand: message 'Invalid Filter Expression: playerLimit = 8. Unknown operand: playerLimit' does not name the expression and operand

The check asserts, after SearchGameSessions(FleetId=<own ANYWHERE fleet>, FilterExpression="playerLimit = 8") is refused:
  - Error.Code == "InvalidRequestException"  -> MATCHED
  - Message.startswith("Invalid Filter Expression: ")  -> MATCHED
  - FilterExpression text present in Message  -> MATCHED
  - Message.endswith("Error is Invalid operand playerLimit")  -> FAILED; emulator ends the message with "Unknown operand: playerLimit".

Expected Message (template): "Invalid Filter Expression: " + <FilterExpression from the request> + ". Error is Invalid operand " + <the operand token from that expression>
Actual Message (template):   "Invalid Filter Expression: " + <FilterExpression> + ". Unknown operand: " + <operand>

Same check, calls that PASSED and bound the scope of the defect: SearchGameSessions with FilterExpression "maximumSessions = 8" returns 200 with GameSessions == []; SearchGameSessions with SortExpression "maximumSessions DESC" returns 200 with GameSessions == [].

Emulator source carrying the wording: services/service-com-amazonaws-gamelift-gamelift/src/state/session_search.rs lines 145-166 (unknown_operand_message / unknown_operand formats Some(format!("Unknown operand: {operand}"))) and lines 128-138 (invalid_search_expression joins it to the leading sentence); reached from services/service-com-amazonaws-gamelift-gamelift/src/ops/search_game_sessions.rs lines 246-251, which maps the refusal to InvalidRequestException.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite simparity-behavioral-aws-v1.
2. Replay gamelift.search-game-sessions-unknown-filter-operand-rejected, or by hand:
   a. CreateLocation(LocationName=<custom-...>) and CreateFleet(ComputeType="ANYWHERE", Locations=[{Location: <that site>}]); wait for the fleet to reach ACTIVE.
   b. SearchGameSessions(FleetId=<fleet>, FilterExpression="maximumSessions = 8") -> expect 200, GameSessions == [] (passes today).
   c. SearchGameSessions(FleetId=<fleet>, FilterExpression="playerLimit = 8") -> the call is refused 400 InvalidRequestException. Read Error.Message.
3. The Message must end with "Error is Invalid operand playerLimit" (fixed text ". Error is Invalid operand " plus the operand token from the request's own expression). The emulator ends it with "Unknown operand: playerLimit" instead.
