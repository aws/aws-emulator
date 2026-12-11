Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 50f39976aca78df1598cba954673cd19b31f932e

# The "absent-or-empty NextToken means start from the beginning, anything else must decode" rule is spelled out in every listing instead of on the codec that exists to hold it

_Filed: 2026-12-11T21:11:30Z_
_Operation: ListStreams | Class: maintainability_

> _Note: this issue was identified against the code base at commit `50f39976aca78df1598cba954673cd19b31f932e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/page_token.rs` exists precisely so that each paginated listing does not re-state the token rule: its header says the per-listing marker "is the only thing that differs between the listings, so it is this type's one parameter rather than a reason for each listing to spell the codec out again." The codec itself (encode/decode) is indeed shared — but the RULE around it is not. The branch "a `None` or empty `NextToken` means start from the beginning; any other token must decode under this listing's marker or the call is refused `InvalidArgumentException` with \"The NextToken provided is not valid.\"" is written out verbatim in all four paginated handlers (`ListStreams`, `ListSignalingChannels`, `ListEdgeAgentConfigurations`, `DescribeMappedResourceConfiguration`), comment included, with only the operation's error-enum name differing.

The same rule is already written in TWO different shapes elsewhere in this crate — `ListTagsForStream` uses `is_some_and(|token| !token.is_empty())` while `ListTagsForResource` uses a `match` over `None | Some("")` — which is exactly the drift this duplication invites: six hand-written copies of one decision (what an empty token means, and what a token this listing never minted is answered with) that must stay in step by hand.

The fix is one method on `PageTokenCodec` (the type whose own doc claims to own this), e.g. a `resume_after(Option<&str>)` that answers "start from the beginning", "resume after this key" or "not a token of this listing", with each handler mapping that single failure to its own modelled `InvalidArgumentException`. Every response byte and every existing test stays the same: the wording, the error class and the accepted/refused token sets are unchanged.

## Evidence

The crate states that the per-listing spelling-out is what the codec type exists to avoid:
- src/state/page_token.rs:12-16 — "The marker is what makes a token verifiable: a string that merely happens to be base64 is not a resume point, and the marker is DISTINCT per listing, so a token one listing minted is not a resume point for another. That distinction is the only thing that differs between the listings, so it is this type's one parameter rather than a reason for each listing to spell the codec out again."

Copy 1 — src/ops/list_streams.rs:163-174:
```
        // An empty token is the modeled "start from the beginning" value (`NextToken`
        // has a minimum length of 0); anything else must decode.
        let resume_after = match input.next_token.as_deref() {
            None | Some("") => None,
            Some(token) => Some(PAGE_TOKENS.decode(token).ok_or_else(|| {
                ListStreamsError::from(ListStreamsErrorModeled::InvalidArgumentException(
                    InvalidArgumentException {
                        message: Some("The NextToken provided is not valid.".to_string()),
                    },
                ))
            })?),
        };
```

Copy 2 — src/ops/list_signaling_channels.rs:171-184: same comment ("An empty token is the modeled \"start from the beginning\" value (`NextToken` has a minimum length of 0); anything else must decode.") and the same `match input.next_token.as_deref() { None | Some("") => None, Some(token) => Some(PAGE_TOKENS.decode(token).ok_or_else(|| ListSignalingChannelsError::from(...InvalidArgumentException { message: Some("The NextToken provided is not valid.".to_string()) }))?) }`.

Copy 3 — src/ops/list_edge_agent_configurations.rs:172-185: identical, with `ListEdgeAgentConfigurationsError::from(...)`.

Copy 4 — src/ops/describe_mapped_resource_configuration.rs:178-191: identical, with `DescribeMappedResourceConfigurationError::from(...)`.

The same rule already written two different ways (the drift):
- src/ops/list_tags_for_stream.rs:168 — `if input.next_token.as_deref().is_some_and(|token| !token.is_empty()) {`
- src/ops/list_tags_for_resource.rs:173-183 — `match input.next_token.as_deref() { None | Some("") => {} Some(_) => { return Err(...InvalidArgumentException { message: Some("The NextToken provided is not valid.".to_string()) }...) } }`

Existing tests that pin all of this (so a consolidation is verifiable and must change nothing):
- tests/all/stream_lifecycle.rs:1066 `every_paginated_listing_mints_and_reads_tokens_under_its_own_marker` — "The rows are the four listings this service paginates (the streams, the signaling channels, the edge-agent configurations and a stream's mapped resources), each fed every OTHER listing's freshly minted token", asserting the sentence `"The NextToken provided is not valid."` at tests/all/stream_lifecycle.rs:1287
- tests/all/stream_lifecycle.rs:882 `list_streams_states_its_verdict_on_a_next_token`
- tests/all/stream_configuration.rs:3541 `an_edge_agent_configuration_listing_paginates_by_max_results`, with the same refusal sentence asserted at tests/all/stream_configuration.rs:3625
- src/state/page_token.rs:119 `a_token_this_listing_never_minted_is_refused` (unit coverage of the codec half that already is shared)

## Steps to Reproduce

1. Open src/state/page_token.rs and read lines 12-16: the codec type documents that the marker is the ONLY thing that differs between listings, so no listing should need to spell the codec's use out again.
2. Open src/ops/list_streams.rs:163-174, src/ops/list_signaling_channels.rs:171-184, src/ops/list_edge_agent_configurations.rs:172-185 and src/ops/describe_mapped_resource_configuration.rs:178-191 side by side: the same comment and the same five-line `match`/`decode`/`InvalidArgumentException` branch appear four times, differing only in the error enum's name.
3. Open src/ops/list_tags_for_stream.rs:168 and src/ops/list_tags_for_resource.rs:173-183: the same "absent or empty means start, anything else is not a token this listing issued" decision is already expressed in two different shapes, showing the copies drift.
4. Move the decision onto `PageTokenCodec` (one method answering start / resume-after-key / not-this-listing's-token), call it from all six handlers, and map the single failure to each operation's own `InvalidArgumentException`; run `cargo test -p service-com-amazonaws-kinesisvideo-kinesisvideo-20170930` — every_paginated_listing_mints_and_reads_tokens_under_its_own_marker, list_streams_states_its_verdict_on_a_next_token and an_edge_agent_configuration_listing_paginates_by_max_results must pass unchanged.
