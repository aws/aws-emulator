Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-scan-total-segments-4096-pins-number-partition-keys
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-scan-total-segments-4096-pins-number-partition-keys dynamodb-scan-filter-count-paging-and-segments dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not dynamodb-scan-unfiltered-number-hash-key-returns-stable-order dynamodb-scan-unfiltered-string-hash-key-returns-stable-order dynamodb-trajwf-parallel-scan-segment-contract
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|Scan|2xx->2xx|$.Count
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.ScannedCount
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].l.L[*]
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].n.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].ns
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].s.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].pk.N
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].id.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].status.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].timestamp.S
Issue-Key: dynamodb|Scan|2xx->2xx|$.Items[*].workflowId.S
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 216357c97186ac76d1beae7442f2f86a0001e621

# dynamodb: Scan returns items in key order instead of DynamoDB's partition-hash order and assigns parallel-scan segments from a different distribution (7 causes)

> _Note: this issue was identified against the code base at commit `216357c97186ac76d1beae7442f2f86a0001e621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution: all seven causes are DECLINED — the sixth re-file of these same fixtures, after
> `20261204T135837Z-dynamodb-scan-serves-items-in-the-wrong-order.md`,
> `20261228T023451Z-dynamodb-scan-item-enumeration-order-diverges-from-the.md`,
> `20261219T221849Z-dynamodb-scan-enumerates-items-in-an-order-other.md`,
> `20261216T234538Z-dynamodb-scan-and-partiql-select-return-items-in.md` and
> `20261120T225636Z-dynamodb-scan-partition-ordering-and-parallel-scan-segment.md`, each of which
> reached the same conclusion. All seven ask for WHERE a given partition key sits in the key space:
> which POSITION of the served sequence it takes (causes 4-7) and which SEGMENT of a fan-out reads it
> (causes 1-3) are two readings of that one placement. The issue states itself that neither is
> modelled, and the only published statement about the placement is that it is the output of the
> service's INTERNAL hash function over the partition key — published nowhere and derivable from
> neither the request, the model nor the stored state. This round searched for that function again
> rather than asserting it cannot be found: 11 hash families (md5, sha1, the whole sha2 family,
> fnv-1a, the Java word hash, murmur3 at two seeds, crc32) over five serializations of a key value,
> four readings of each digest, both directions, and — for the hypothesis that the recorded order is
> a Java-style bucket walk — twelve bucket widths, about 5,300 candidate placements in all, scored
> against the relative order the two ordering fixtures pin for the keys they name. Not one
> reproduced both of them; the handful that reproduced either are the false positives a search this
> wide expects. Choosing a variant until one fixture's keys landed as recorded would be fitting that
> recording, not a rule a client can hold the service to. What a paging or parallel-scan client CAN
> hold it to is implemented (`src/ops/scan.rs`: the walk ordered by `state::partition_hash`, and
> `Segmentation::owns` dividing that same space into one contiguous block per segment, applied
> before the `Limit` cut, the filter and the projection) and is pinned by
> `tests/all/scan_unfiltered_walk_order.rs`, `scan_filtered_walk_order_and_limit.rs`,
> `scan_key_space_walk.rs`, `scan_segment_partitions.rs`, `scan_segment_key_types_and_fan_out.rs`,
> `scan_segment_drawn_partitions.rs`, `scan_parallel_paging_contract.rs` and — added here, over the
> dimension none of them read — `tests/all/scan_placement_follows_the_key_alone.rs`, which pins that
> both readings of the placement are a function of the partition key VALUE and of nothing else about
> the table that holds it. A later sweep that re-files these steps should read this paragraph and
> close the re-file instead of re-deriving it._

## Operation
Scan

## Description
THIS BUNDLE CONTAINS 7 CAUSES. All seven must be closed before submitting; each has its own fixture and step and none is owned by an open issue or blocked by a stub. They share one root: the emulator enumerates a table's items in an order derived from the partition-key VALUE (sorted/insertion order) rather than from the hash of the partition key the way DynamoDB distributes items across partitions, and it derives parallel-scan segment membership from that same wrong distribution. Every cause is a 200/200 body divergence — the status and shape are right and the CONTENT or ORDER of Items (and of Count/ScannedCount) is wrong.

Cause 1 of 7: a parallel Scan with a large TotalSegments does not place a number partition key in the segment that answers it (fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys, step task#6; 3 steps in the cluster).
  AWS: Smithy (services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Scan.TotalSegments targets ScanTotalSegments @range 1..1000000 and Scan.Segment targets ScanSegment @range 0..999999; the Segment documentation states that segment IDs are zero-based and that Segment must be >= 0 and < TotalSegments, i.e. each item belongs to EXACTLY ONE segment and the union of all segments is the whole table. Which segment a given item lands in is a function of its partition key (recorded behavior only — the model does not state the function), and the recording pins it: with TotalSegments=4096 a specific number-keyed item is answered by a specific Segment with Count 1 / ScannedCount 1 / that item in Items.
  Emulator: 200 as expected, but that segment answers Count 0, ScannedCount 0 and no Items — the item is not in the segment AWS puts it in.
  Why: a parallel-scan worker pool partitions work by segment; if an item is not in the segment its key hashes to, that worker never sees it, and since the emulator's distribution differs from AWS's an application that pins a key to a worker (or asserts on a segment's contents) silently loses rows. With a high TotalSegments the mis-assignment also makes most segments answer empty.
  Fix: the Scan handler's segment-selection predicate in the dynamodb service crate — derive segment membership from the hash of the item's partition key so that it matches the recorded distribution, and keep the partition/union invariant over all TotalSegments.
  Traces: dynamodb-scan-total-segments-4096-pins-number-partition-keys#task#6 (plus #task#8, #task#9).

Cause 2 of 7: a parallel Scan returns every item in one segment instead of spreading them (fixture dynamodb-trajwf-parallel-scan-segment-contract, step task#6).
  AWS: as cause 1 — each segment answers only the items whose partition key belongs to it. The recording shows the segment under test answering Count 2 / ScannedCount 2 with two specific items of one workflow partition.
  Emulator: 200 with Count 0, ScannedCount 0 and no Items for that segment.
  Why: together with cause 3 this means a worker pool that unions all segments can still see every item, but no individual segment matches AWS, so any test or application that asserts per-segment results, or that sizes work by segment, diverges; a pool that stops after one segment's pages sees nothing.
  Fix: same segment-selection predicate as cause 1.
  Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#6.

Cause 3 of 7: the sibling segment of the same parallel Scan returns the WHOLE table (fixture dynamodb-trajwf-parallel-scan-segment-contract, step task#7).
  AWS: that Segment answers exactly one item (Count 1, ScannedCount 1) — the one whose partition key belongs to it.
  Emulator: 200 with Count 3 and ScannedCount 3, returning all three items of the table in this one segment (the two that belong to the sibling segment appear here as extras, and the item AWS answers here appears at the wrong index).
  Why: one segment covering the entire table means a parallel scan double-counts every row once the other segments are also scanned, so aggregations over a parallel scan (sums, counts, exports) are wrong, and Count/ScannedCount per segment cannot be used for progress accounting.
  Fix: same segment-selection predicate as cause 1 — a segment must be a strict partition of the table, not an unfiltered enumeration.
  Traces: dynamodb-trajwf-parallel-scan-segment-contract#task#7.

Cause 4 of 7: an unfiltered Scan over a NUMBER partition key returns items in numeric key order rather than the recorded hash order (fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order, step task#4; 2 steps in the cluster).
  AWS: Scan returns Items in the order the items are laid out across partitions, which follows the hash of the partition key, not the key's natural ordering — the fixture name records that this order is STABLE and reproducible for a given key set. Recorded behavior only (no ordering trait is modeled). The recording pins a specific permutation of the number keys.
  Emulator: 200 with the same items in a different, numerically ascending order (the keys appear sorted by value instead of in the recorded permutation).
  Why: a client that pages an unfiltered Scan and asserts on positions, or that relies on a Scan's order being the same as a real table's (test fixtures recorded against AWS, snapshot comparisons, ordered exports), sees a different sequence; combined with Limit, a page boundary falls between different items than on AWS, so the first page of a Scan contains the wrong rows.
  Fix: the Scan handler's item enumeration / the item store's iteration order in the dynamodb service crate — enumerate by the partition-key hash used for segment assignment (cause 1) so both derive from the same distribution, instead of iterating the key-sorted or insertion-ordered map.
  Traces: dynamodb-scan-unfiltered-number-hash-key-returns-stable-order#task#4 (plus #task#5).

Cause 5 of 7: the same for a STRING partition key (fixture dynamodb-scan-unfiltered-string-hash-key-returns-stable-order, step task#4; 2 steps in the cluster).
  AWS: as cause 4 — the recording pins a specific stable permutation of the string keys, which is neither lexicographic nor insertion order.
  Emulator: 200 with the items present but several positions transposed relative to the recorded order.
  Why: as cause 4; the string arm is the common case (string partition keys), so this is what most Scan-order assertions hit.
  Fix: same enumeration order as cause 4 — the hash must be computed over the AttributeValue of the partition key for S as well as N keys.
  Traces: dynamodb-scan-unfiltered-string-hash-key-returns-stable-order#task#4 (plus #task#5).

Cause 6 of 7: a filtered, counted, paged Scan returns the matching items in the wrong order (fixture dynamodb-scan-filter-count-paging-and-segments, step task#11).
  AWS: filtering does not reorder — Items keeps the underlying scan order, so the recorded page begins with a specific item and the next one follows it.
  Emulator: 200 with the matching set present but the page's items in a different order (the recorded first item is not first; another matching item appears in its place).
  Why: with Limit/paging, the order decides which items fall on which page, so a client reading only the first page of a filtered Scan gets different rows than AWS returns; Count and ScannedCount accounting per page follows the same wrong split.
  Fix: the same Scan enumeration order, applied before the filter is evaluated and before the Limit/page cut in the Scan handler.
  Traces: dynamodb-scan-filter-count-paging-and-segments#task#11.

Cause 7 of 7: a Scan exercising size/IN/BETWEEN/contains/attribute_type/NOT filters returns its two matching items transposed (fixture dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not, step task#6).
  AWS: the recording pins which of the two matching items is Items[0] and which is Items[1], including their nested members (the list attribute's elements and the number-set attribute appear on the item AWS puts in that position).
  Emulator: 200 with both items returned but swapped, so every member assertion at Items[0]/Items[1] reads the other item's values and the nested list/number-set members appear under the wrong index.
  Why: as causes 4-6; the transposition makes per-index assertions on a filtered Scan wrong even though the matched SET is right, which is the hardest form for a client to detect.
  Fix: the same Scan enumeration order — the filter-expression evaluation path must preserve it rather than rebuilding the result list.
  Traces: dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 1065 fixtures replayed, 11516/11656 steps passed (score 98.8%), bootstrap_signal false, emulator_up true ('/__admin/health answered 200 and the :45713 data listener accepts'), so dynamodb answers and these are fidelity defects. 23 clusters reported; the seven below all carry empty owned_by and empty stub_path, and every one has expected_status == actual_status == 200 — only the body diverges.

Cause 1 — divergence_key service=dynamodb|Scan|status=200->200|keys=$.Count,$.Items[0],$.ScannedCount, fixture dynamodb-scan-total-segments-4096-pins-number-partition-keys step task#6, affected_count 3:
  $.Count: expected 1, got 0; $.ScannedCount: expected 1, got 0; $.Items[0]: expected the number-keyed item, got absent.

Cause 2 — divergence_key service=dynamodb|Scan|status=200->200|keys=$.Count,$.Items[0],$.Items[1],$.ScannedCount, fixture dynamodb-trajwf-parallel-scan-segment-contract step task#6, affected_count 1:
  $.Count: expected 2, got 0; $.ScannedCount: expected 2, got 0; $.Items[0] and $.Items[1]: expected two items of one workflow partition, got absent.

Cause 3 — divergence_key service=dynamodb|Scan|status=200->200|keys=$.Count,$.Items[0].id.S,$.Items[0].status.S,$.Items[0].timestamp.S,$.Items[0].workflowId.S,$.Items[1],$.Items[2],$.ScannedCount, fixture dynamodb-trajwf-parallel-scan-segment-contract step task#7, affected_count 1:
  $.Count: expected 1, got 3; $.ScannedCount: expected 1, got 3; $.Items[0].* : the expected item's members replaced by another item's; $.Items[1], $.Items[2]: extra (expected None).

Cause 4 — divergence_key service=dynamodb|Scan|status=200->200|keys=$.Items[0].pk.N ... $.Items[9].pk.N, fixture dynamodb-scan-unfiltered-number-hash-key-returns-stable-order step task#4, affected_count 2:
  positions 0,1,2,3,4,9 of $.Items[*].pk.N differ — expected the recorded hash-order permutation, got the numerically ascending one (e.g. position 0 expected '8', got '150'; position 9 expected '99', got '255').

Cause 5 — divergence_key service=dynamodb|Scan|status=200->200|keys=$.Items[1].pk.S ... $.Items[9].pk.S, fixture dynamodb-scan-unfiltered-string-hash-key-returns-stable-order step task#4, affected_count 2:
  positions 1,2,3,6,7,9 of $.Items[*].pk.S are transposed against the recorded order (e.g. position 1 expected 'pluto', got 'earth'; position 9 expected 'saturn', got 'jupiter').

Cause 6 — divergence_key service=dynamodb|Scan|status=200->200|keys=$.Items[0],$.Items[1], fixture dynamodb-scan-filter-count-paging-and-segments step task#11, affected_count 1:
  $.Items[0]: expected the 'r3' item, got the 'r4' item; $.Items[1]: expected the 'r0' item, got the 'r1' item.

Cause 7 — divergence_key service=dynamodb|Scan|status=200->200|keys=$.Items[0].l.L[0],$.Items[0].l.L[1],$.Items[0].n.N,$.Items[0].pk.S,$.Items[0].s.S,$.Items[1].*, fixture dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not step task#6, affected_count 1:
  the two matching items are swapped — $.Items[0].pk.S expected 'b' got 'a', $.Items[1].pk.S expected 'a' got 'b', with their s/n/l/ns members following them, so $.Items[0].l.L[*] is extra and $.Items[1].l.L[*] / $.Items[1].ns are missing.

(The specific key values, item ids and permutations above are that recording's data and fill the template; the requirement is the distribution/order relation, not these literals.)

Model used (smithy_query, model_path services/service-com-amazonaws-dynamodb-dynamodb-20120810/smithy-model/com-amazonaws-dynamodb-dynamodb-20120810.json): Scan.Segment -> ScanSegment @range 0..999999, Scan.TotalSegments -> ScanTotalSegments @range 1..1000000, ScanOutput.Items -> ItemList, Count/ScannedCount -> Integer @default 0, LastEvaluatedKey -> Key; Scan @paginated {inputToken: ExclusiveStartKey, outputToken: LastEvaluatedKey, items: Items, pageSize: Limit}. ScanInput.Segment documentation: 'Segment IDs are zero-based ... The value for Segment must be greater than or equal to 0, and less than the value provided for TotalSegments ... If you provide Segment, you must also provide TotalSegments.' The hash function itself is recorded behavior only.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the wire corpus simparity-wire-aws-v1. Re-replay EVERY fixture#step in Issue-Trace/Issue-Step and Issue-Trace-Ids before closing — the ordering arm and the segment arm must both be verified.
1. Causes 4 and 5 (enumeration order): CreateTable(<t>, PAY_PER_REQUEST, pk HASH) and put ~10 items with number partition keys, then Scan(TableName=<t>) with no filter and no Limit. Assert the sequence of $.Items[*].pk.N equals the recorded permutation position by position (not the ascending one). Repeat with string partition keys for cause 5. Then re-run with Limit set so the page cut falls mid-sequence and assert the first page contains the recorded rows. Replay dynamodb-scan-unfiltered-number-hash-key-returns-stable-order task#4/#5 and dynamodb-scan-unfiltered-string-hash-key-returns-stable-order task#4/#5.
2. Causes 6 and 7 (order survives filtering): Scan the same table with a FilterExpression (size/IN/BETWEEN/contains/attribute_type/NOT, and the open/closed 'state' filter of the paging fixture) and assert the matching items appear at the recorded indices with their nested L/NS members attached to the right item, and that Count/ScannedCount split across pages as recorded. Replay dynamodb-scan-filter-size-in-between-contains-attribute-type-and-not#task#6 and dynamodb-scan-filter-count-paging-and-segments#task#11.
3. Causes 1-3 (segment assignment): with the same table, Scan(TableName=<t>, TotalSegments=N, Segment=i) for every i in 0..N-1 and assert (a) each segment returns exactly the recorded items with the recorded Count/ScannedCount, (b) the union over all segments is the whole table with no item appearing twice, and (c) no single segment returns the full table. Exercise both the small-N case (the workflow fixture) and TotalSegments=4096, where a specific number key must be answered by its recorded segment. Replay dynamodb-trajwf-parallel-scan-segment-contract task#6/#7 and dynamodb-scan-total-segments-4096-pins-number-partition-keys task#6/#8/#9.
4. Regression guards: Segment >= TotalSegments and Segment without TotalSegments must STILL be refused as they are today; Query ordering (which follows the sort key, not the partition hash) must not change; and paging an unfiltered Scan by LastEvaluatedKey must still visit every item exactly once under the new order.
