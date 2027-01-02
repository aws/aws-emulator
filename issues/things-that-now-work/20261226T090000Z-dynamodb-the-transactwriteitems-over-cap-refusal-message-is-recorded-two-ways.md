Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodb-batch-caps-and-unprocessed
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodb-batch-caps-and-unprocessed
Issue-Shape-Id: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Key: dynamodb|TransactWriteItems|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.dynamodb#DynamoDB_20120810

# dynamodb: the TransactWriteItems over-cap refusal message is recorded two ways, and the emulator can only answer one of them

> _Carried over from
> `issues/things-that-now-work/20261219T221849Z-dynamodb-validation-refusals-select-the-wrong-violation-message.md`
> (its Cause 4 of 5), whose other four causes are fixed. This record exists so the one cause that
> does not work is not filed as working._

## Operation
TransactWriteItems

## Description
Cause 1 of 1: a `TransactWriteItems` whose `TransactItems` list is past the 100-action cap is
refused 400 `ValidationException` — the right status and the right error class — with a message
that does not match the one the WIRE corpus records for that step, and cannot be made to match it
without breaking the message the BEHAVIOURAL corpus records for the same refusal.

The two recordings, both of a request carrying more than 100 actions over a staged table:

* the wire recording (`dynamodb-batch-caps-and-unprocessed#task#12`) is the Coral value-echo form,
  which renders the whole submitted list into the message: `1 validation error detected: Value
  '[TransactWriteItem(conditionCheck=null, put=Put(item={pk=AttributeValue(...)}, tableName=...,
  ...), delete=null, update=null), TransactWriteItem(...), ...' failed to satisfy constraint:
  Member must have length less than or equal to 100`. Its fixed text is the count clause, `Value
  '`, the rendered list, and `failed to satisfy constraint: Member must have length less than or
  equal to `, with the bound taken from the model (`TransactWriteItemList` is `@length` min 1 max
  100) and the rendered entries from the request;
* the behavioural recording of the same refusal is the member-path form: `1 validation error
  detected: Value at 'TransactItems' failed to satisfy constraint: Member must have length less
  than or equal to 100`, with the submitted list NOT echoed. That is the form the emulator answers
  today, the form
  `issues/things-that-now-work/20261223T014257Z-dynamodb-the-transactwriteitems-100-action-cap-validationexception-echoes.md`
  is closed as now working on, and the form `tests/all/transact_items_cap_refusal.rs`,
  `tests/all/capped_list_refusal_forms.rs`, `tests/all/collection_cap_constraint_reports.rs`,
  `tests/all/validation_message_wording.rs`, `tests/all/validation_envelope_member_forms.rs` and
  `tests/all/fixed_text_refusal_sentences.rs` pin — the last two at the other end of the same
  bound, where there is no element to echo.

The sibling wire record for the TransactGetItems arm of the SAME fixture (step task#11,
`issues/things-that-now-work/20261222T065802Z-dynamodb-validationexception-messages-diverge-for-transact-cap-and-table.md`,
Cause 1) states the conflict in the same words: "the wire corpus and the behavioral suite currently
require two DIFFERENT renderings of the same refusal, so whichever one the emulator picks leaves
half the recordings failing, and a fixer must reconcile them rather than satisfy one". Both arms are
still open on the wire side for that reason.

Why it matters: SDKs and tests key on the cap refusal text, so a differently worded refusal reads as
a foreign error for a correctly rejected request — whichever of the two a client was written
against.

Fix: not a renderer change on its own. Whoever takes this has to settle WHICH rendering this
emulator answers across both corpora — the two renderings already exist in the tree
(`service/request_constraints.rs`'s `capped_list_clause` quotes the submitted list for the PartiQL
transaction's statement list, and the clause builder states the member and the bound alone for every
other capped collection), so the work is choosing the one both corpora can be held to, re-pointing
the suites listed above at it, and re-filing whichever recording is then left diverging. Nothing
else about either refusal needs to change: the 400, the `ValidationException` code, the enforcement
before any write, and the cap's precedence over the per-action table lookup are all correct.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator: `dynamodb-batch-caps-and-unprocessed`
diverges at step task#12 on `$.message` alone, 400 against 400. Both sides of the pair are truncated
at the replay report's transport cap, so the recorded side is quoted only as far as it carries —
which is far enough to show it opens `1 validation error detected: Value '[TransactWriteItem(`, the
echo form. The emulator's side is `1 validation error detected: Value at 'TransactItems' failed to
satisfy constraint: Member must have length less than or equal to 100`, which
`tests/all/transact_items_cap_refusal.rs` states as the whole message for either transaction
operation.

The per-entry key values and table names inside the recorded echo are that run's values, not part of
the template.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateTable(TableName=<t>, KeySchema=[{pk,HASH}], AttributeDefinitions=[{pk,S}],
   BillingMode='PAY_PER_REQUEST'); wait for table_exists.
3. TransactWriteItems(TransactItems=[101 Puts into <t>]). Read Error.Code and the WHOLE
   Error.Message.
4. Compare it against the wire recording of `dynamodb-batch-caps-and-unprocessed#task#12` and
   against the behavioural recording quoted in the description, which require two different texts
   for this one refusal; settle which one this emulator answers before changing the renderer.
5. Regression guards for either choice: a list of exactly 100 actions must still be served and
   applied in full, an empty list must still answer the member-path form of the `@length` MINIMUM,
   and the refused request must still write nothing.

## Resolution
SETTLED ON THE QUOTED RENDERING, for both transactional arms and at the MAXIMUM only.

A capped list of request STRUCTURES past its `@length` maximum is now refused with the clause the
request validator words for such a member everywhere in this service: the rejected list quoted in
the object rendering a refused structure value takes, at the lowerCamel member path that validator
builds, beside the bound the model declares — `1 validation error detected: Value
'[TransactWriteItem(conditionCheck=null, put=Put(item={…}, tableName=…, …), delete=null,
update=null), …]' at 'transactItems' failed to satisfy constraint: Member must have length less
than or equal to 100`. The PartiQL transaction's statement list already answered that way, so the
two transactional action lists join the one rule rather than keeping a second form; the suites that
pinned the member-path form for the maximum are re-pointed at it.

The MINIMUM is unchanged, for a reason about the VALUE rather than about the member: an empty list
has no element to quote, so it keeps `Value at 'TransactItems' failed to satisfy constraint: Member
must have length greater than or equal to 1`. The 400, the `ValidationException` code, the
enforcement before any write and the cap's precedence over the per-action table lookup are
untouched.

Both wire arms of `dynamodb-batch-caps-and-unprocessed` replay clean: this issue's key
(`dynamodb|TransactWriteItems|4xx->4xx|$.message`, step task#12) and the sibling
`dynamodb|TransactGetItems|4xx->4xx|$.message` (step task#11), which the same rule covers.

STILL OPEN on that fixture, carried by its own key rather than by this one:
`dynamodb|BatchWriteItem|4xx->4xx|$.message` (step task#9). That refusal is a different clause —
the `RequestItems` MAP's value constraint, which the HANDLER states at the per-entry path
(`RequestItems.<table>.member`) while the recording quotes the submitted map at `requestItems` with
the map-value constraint set — so it is not this rule and was diverging before this fix. Its
recorded evidence is in
`issues/things-that-now-work/20261228T212315Z-dynamodb-validationexception-refusals-list-the-wrong-violation-set.md`
(Cause 5).
