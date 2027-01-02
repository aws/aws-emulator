Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize.list-metric-attributions-max-results-outside-range-rejected
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize.list-metric-attributions-max-results-outside-range-rejected|_walk#18|AssertionError|raise AssertionError(f"paging at maxResults={size} outran the check's time")
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 74a3906367ff4d74ee9b18dc60502d872791b091

# ListMetricAttributions paging at maxResults=1 never ends — the unfiltered listing keeps handing back a nextToken

> _Note: this issue was identified against the code base at commit `74a3906367ff4d74ee9b18dc60502d872791b091`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListMetricAttributions

## Description
Cause 1 of 1: an unfiltered ListMetricAttributions walked with maxResults=1 never exhausts its pages, so a client paginating to the end loops forever.
AWS: Smithy: ListMetricAttributions is @paginated with inputToken=nextToken, outputToken=nextToken, items=metricAttributions, pageSize=maxResults; maxResults @range 1..100; metricAttributions @length 0..100. A paginated listing terminates: each page serves at most maxResults summaries and the LAST page carries no nextToken, so walking an account that holds N attributions at maxResults=1 ends after N pages. (The same check also asserts that maxResults=0 and maxResults=101 are refused with ValidationException '1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 1' / '... less than or equal to 100' — fixed text with the bound as its only variable part — but the run never reached those calls.)
Emulator: the walk at maxResults=1 consumes the check's entire time budget and is aborted — 'AssertionError: paging at maxResults=1 outran the check's time' — while the same walk at the other bound and the datasetGroupArn-filtered reads in the same check behave. The listing therefore keeps answering with a nextToken instead of ending. Hypothesis (neither the model nor the recording states the mechanism): the token is emitted unconditionally, or the token does not advance the offset, so every page serves the same first item. Note the open issue 20261229T112424Z-personalize-listmetricattributions-stub.md claims this operation is an unimplemented stub — it is NOT what is observed here: the operation answers pages (other checks in this suite list attributions successfully), so this is a pagination defect in a serving handler, not that stub.
Why: a client using the AWS SDK paginator (get_paginator('list_metric_attributions')) or any hand-written nextToken loop hangs or spins without end against the emulator, and never observes the end of a listing — against AWS the same loop finishes.
Fix: the ListMetricAttributions handler's pagination — emit nextToken only when summaries remain after the page, and resume strictly after the token's position (services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_metric_attributions.rs).
Traces: personalize.list-metric-attributions-max-results-outside-range-rejected.

## Evidence
Expected (AWS / Smithy @paginated contract): walking ListMetricAttributions(maxResults=1) over an account holding N attributions returns N pages of at most one summary each, the last page carrying no nextToken, so the walk terminates and every created attribution is seen once. Actual (emulator): the walk does not terminate — the harness aborts it with 'File "check_personalize_list_metric_attributions_max_results_outside_range_rejected.py", line 103, in _walk / raise AssertionError(f"paging at maxResults={size} outran the check's time") / AssertionError: paging at maxResults=1 outran the check's time'. The maxResults=100 walk and the datasetGroupArn-filtered reads in the same check return normally, so the emulator is serving the operation; only the maxResults=1 walk fails to reach a page without a nextToken.

## Steps to Reproduce
Create a role trusting personalize.amazonaws.com with cloudwatch:PutMetricData, an Interactions schema, and two dataset groups each with an Interactions dataset and one metric attribution (metrics=[{eventType:'click', metricName:'CLICKS', expression:'SAMPLECOUNT()'}], metricsOutputConfig={roleArn: <role>}), all ACTIVE. Then walk the UNFILTERED listing: token=None; loop { reply = personalize.list_metric_attributions(maxResults=1, **({'nextToken': token} if token else {})); token = reply.get('nextToken') } until token is falsy. Against AWS the loop ends after one page per attribution; against the emulator it never ends. Repeat with maxResults=100 for contrast (that walk ends).

## Resolution

No emulator behaviour needed changing: `ListMetricAttributions` already pages to an end, and
the recorded assertion does not depend on what it answers.

- Measured on the production router with the control plane and IAM on one engine, the WHOLE
  recorded session — the role trusting `personalize.amazonaws.com`, the interactions schema,
  a dataset group per attribution with its interactions dataset, the attributions whose
  `metricsOutputConfig` names only a `roleArn`, each read back `ACTIVE`, then every walk at
  every page size the member's range admits and both out-of-range refusals — runs in 0.05 s,
  and each walk ends in exactly ceil(N / page size) pages with every attribution reported
  once, the last page carrying no cursor.
- The recorded assertion is INSENSITIVE to the listing's answer. Serving the whole listing in
  one page with no cursor at any `maxResults`, and refusing every `ListMetricAttributions`
  call outright, each left the replay verdict byte-identical ("paging at maxResults=1 outran
  the check's time"), while the same probes placed on the calls of the check's prefix
  (`CreateMetricAttribution`, `DescribeDatasetGroup`, `DescribeDataset`, and
  `DescribeMetricAttribution` gated on the store already holding both attributions) each
  surfaced immediately as that call's refusal — so the prefix completes with wall clock to
  spare, both attributions exist, and no answer of the listing ever reaches the verdict.
- The cause is therefore DECLINED as a per-run value: the wall clock the check had left. The
  replay key stays failing and nothing about the emulator's answers differs from the modelled
  ones.
- Added with this resolution:
  `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/list_metric_attributions/paging_is_terminal_in_one_session.rs`,
  which drives that session and then grades, in the same session, the paging contract, the
  cursor's resumption point, the cursors this listing refuses and the page-size bounds.
