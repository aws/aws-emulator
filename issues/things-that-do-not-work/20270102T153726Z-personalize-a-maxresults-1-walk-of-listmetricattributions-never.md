Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.list-metric-attributions-max-results-outside-range-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.list-metric-attributions-max-results-outside-range-rejected|_walk#18|AssertionError|raise AssertionError(f"paging at maxResults={size} outran the check's time")
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 8b11cb0204bdb970422619f48d59211d128d1438

# personalize: a maxResults=1 walk of ListMetricAttributions never reaches its last page within the check's budget, so the maxResults bound refusals are never reached

> _Note: this issue was identified against the code base at commit `8b11cb0204bdb970422619f48d59211d128d1438`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMetricAttributions

## Description
Cause 1 of 1: ListMetricAttributions cannot be paged to its end at the smallest page size the model admits.

AWS: Smithy (services/service-com-amazonaws-personalize-amazonpersonalize/smithy-model/com-amazonaws-personalize-amazonpersonalize.json) models ListMetricAttributions as @paginated {inputToken: nextToken, outputToken: nextToken, items: metricAttributions, pageSize: maxResults}, with maxResults targeting MaxResults @range min 1 max 100 and nextToken targeting NextToken (@length 0..1500, pattern ^\p{ASCII}{0,1500}$); errors InvalidInputException (400) and InvalidNextTokenException (400). A paginated AWS listing TERMINATES: each page carries at most maxResults summaries, a page hands back nextToken only while summaries remain beyond it, and that token resumes strictly after the summary its page ended on — so an account holding N attributions is walked in exactly ceil(N / maxResults) pages at every admitted page size, each attribution reported exactly once. A maxResults outside 1..100 is refused before any page is served, with ValidationException and the message whose fixed text is "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value " followed by the bound that was broken ("greater than or equal to 1" for 0 and below, "less than or equal to 100" for 101 and above) — the member name 'maxResults' and the bound are the requirement; the rejected number itself is not echoed.

Emulator: the replayed check creates an IAM role trusted by personalize.amazonaws.com, an Interactions schema, two dataset groups each with an Interactions dataset, and one metric attribution per group (all read back ACTIVE), then walks the unfiltered account-wide listing at maxResults=1. That walk never reaches a page without a nextToken inside the time the check has left: the walk's own guard fires with `AssertionError: paging at maxResults=1 outran the check's time` (check_personalize_list_metric_attributions_max_results_outside_range_rejected.py line 103, reached from _walk_until line 116). The emulator is serving pages but the loop does not end, so the check never reaches its later phases at all: the per-dataset-group filtered listings and, critically, the two out-of-range refusals (maxResults=0 and maxResults=101) are never exercised, and their ValidationException status/code/message are therefore unverified. Hypothesis (neither the model nor the recording states the mechanism): the cursor the handler mints does not strictly advance past the summary its page ended on — services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_metric_attributions.rs encodes the token from `summary.metric_attribution_arn` and falls back to the EMPTY string when that member is absent (`.as_deref().unwrap_or_default()`, line 202), and an empty resume key re-admits every record through the `*arn > after` filter (line 195), which re-serves page one forever; alternatively the walk is merely too slow because every page rebuilds and filters the whole collection before `take_page` truncates it (state.rs take_page, lines 832-843), which is O(N) per page and O(N^2) per walk at maxResults=1.

Why: a client paginating its metric attributions — which is what the SDK paginators and `aws personalize list-metric-attributions` do by default — never terminates against this emulator: it either loops on a cursor that keeps coming back or hangs long enough to trip its own timeouts, and never sees the last page. Because the walk does not end, the refusal side is unobservable too, so a client that sends maxResults=0 or 101 has no verified ValidationException behaviour behind it.

Fix: the ListMetricAttributions handler and the paging it shares — services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_metric_attributions.rs (cursor minting and the resume filter) and the shared page/token codec in services/service-com-amazonaws-personalize-amazonpersonalize/src/state.rs (page_size / encode_next_token / take_page). A cursor must be minted from a key that is always present and must resume strictly after the last summary emitted, and a page must not be offered a cursor when no summary remains beyond it, so ceil(N / maxResults) pages end the walk at every page size 1..100. Note: the in-crate suite src/ops/list_metric_attributions/paging_is_terminal_in_one_session.rs already asserts exactly this rule (MAX_PAGES bound, ceil(N/size) pages, no cursor on the last page) against a freshly built store, so the divergence shows up only against the store the served emulator accumulates — the fix should hold for a store holding many attributions, not just three.

No open issue covers this: the nearest filed paging work item is 20270101T174102Z-bedrock-agentcore-3-net-new-causes-the-listbrowsersessions.md, which is a different service and different operations.

Traces: personalize.list-metric-attributions-max-results-outside-range-rejected.

## Evidence
Failing check: personalize.list-metric-attributions-max-results-outside-range-rejected — verdict [mismatch].

Expected (AWS): the account-wide ListMetricAttributions walk at maxResults=1 ends after ceil(N/1) pages, the last of which carries no nextToken, reporting every one of the check's two attributions exactly once and no page longer than 1; then maxResults=0 and maxResults=101 are each refused with HTTP 400, error code ValidationException and the messages "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1" and "...Member must have value less than or equal to 100" respectively (fixed text plus the member name and the broken bound; no page served).

Actual (emulator): the walk never reaches a cursor-free page. Replay output:

  File "check_personalize_list_metric_attributions_max_results_outside_range_rejected.py", line 116, in _walk_until
      pages = _walk(ctx, pz, size)
  File "check_personalize_list_metric_attributions_max_results_outside_range_rejected.py", line 103, in _walk
      raise AssertionError(f"paging at maxResults={size} outran the check's time")
  AssertionError: paging at maxResults=1 outran the check's time

Consequence: the group-filtered listings and both out-of-range refusals (maxResults=0, maxResults=101) are never reached, so the ValidationException status, code and message for the maxResults bound are unverified for this operation.

Per-service context from the same run: personalize 17/20 (85%), this being one of its three failures.

## Steps to Reproduce
1. Boot the emulator and point a botocore/AWS SDK personalize client at it.
2. CreateRole (IAM) trusting personalize.amazonaws.com with cloudwatch:PutMetricData, CreateSchema (Interactions), then two dataset groups, each with an Interactions dataset, each read back ACTIVE.
3. CreateMetricAttribution in each group with metrics=[{eventType: click, metricName: CLICKS, expression: SAMPLECOUNT()}] and metricsOutputConfig={roleArn: <role>}; poll DescribeMetricAttribution until ACTIVE.
4. Walk the unfiltered listing: call ListMetricAttributions(maxResults=1), then repeatedly re-call it passing the nextToken from the previous reply, until a reply carries no nextToken. Observe that the loop does not terminate (or does not terminate in any bounded time) — on AWS it ends after ceil(N/1) pages with the last page carrying no nextToken.
5. With parameter validation disabled client-side, call ListMetricAttributions(datasetGroupArn=<group>, maxResults=0) and maxResults=101 and compare the HTTP status, error code and message to the ValidationException wording above.
