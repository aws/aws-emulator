// SPDX-License-Identifier: CC0-1.0

//! What the multi-item paths share: `BatchWriteItem`, `BatchGetItem`,
//! `TransactWriteItems` and `TransactGetItems`.
//!
//! The documented ceilings and refusal wordings those four operations hold a request
//! to, the per-table capacity and item-collection ledgers each of them reports from,
//! what a `ClientRequestToken` stands for, and the canonical encoding a repeated token
//! is compared through. They live beside [`super`] rather than inside it because they
//! are about a REQUEST that spans several items, while the parent module is the table
//! and item store itself; `super` re-exports them, so every caller still names them
//! `crate::state::…`.

use super::*;
// The shapes the renderings of the multi-item members walk — one `BatchGetItem`
// `RequestItems` entry ([`rendered_batch_get_request_items`]), the write requests of a
// `BatchWriteItem` map ([`rendered_batch_write_request_items`]), the statements of a
// PartiQL transaction ([`rendered_parameterized_statements`]) and the actions of either
// transactional surface ([`rendered_transact_write_items`],
// [`rendered_transact_get_items`]);
// `super` reaches only the shapes it names itself.
use crate::ops::types::{
    KeysAndAttributes, ParameterizedStatement, TransactGetItem, TransactWriteItem, WriteRequest,
};

/// How many put-or-delete operations one `BatchWriteItem` may carry: "up to 25 item
/// put or delete operations" (the `BatchWriteItem` doc), which is also the length the
/// model gives `BatchWriteItemRequestMap`. The ceiling is on the OPERATIONS, counted
/// across every table the request groups them under, not on the tables.
pub const MAX_BATCH_WRITE_REQUESTS: usize = 25;

/// How many keys one `BatchGetItem` may address: "A single operation can retrieve up
/// to 16 MB of data, which can contain as many as 100 items" (the `BatchGetItem`
/// doc), again counted across every table in the request.
pub const MAX_BATCH_GET_KEYS: usize = 100;

/// The most item data ONE `BatchGetItem` response carries, 16 MB: "A single operation
/// can retrieve up to 16 MB of data, which can contain as many as 100 items.
/// BatchGetItem returns a partial result if the response size limit is exceeded [...]
/// If a partial result is returned, the operation returns a value for UnprocessedKeys"
/// (the `BatchGetItem` doc). The two ceilings are independent: a batch of 100 small
/// items is answered whole, while "if you ask to retrieve 100 items, but each
/// individual item is 300 KB in size, the system returns 52 items (so as not to exceed
/// the 16 MB limit)".
///
/// A batch that reaches it stops on a WHOLE-item boundary and hands the keys it did not
/// read back under `UnprocessedKeys`, so no item is ever truncated and one request
/// cannot amplify into a response no client of the real service would ever receive.
pub const MAX_BATCH_GET_RESPONSE_BYTES: i64 = 16 * 1024 * 1024;

/// How a batch that addresses one key twice is refused: AWS's FIXED sentence for that
/// case, naming neither the key nor the table — "you cannot put and delete the same
/// item in the same BatchWriteItem request" (the `BatchWriteItem` doc), and
/// `BatchGetItem` refuses a repeated key the same way.
pub const DUPLICATE_BATCH_KEYS_MESSAGE: &str = "Provided list of item keys contains duplicates";

/// How a batched READ that addresses one table twice is refused: the rule the model states,
/// "Each table name or ARN can be used only once per BatchGetItem request"
/// (`BatchGetItem$RequestItems`) — two map entries that resolve to the same table are one
/// table addressed twice, whichever spelling each used.
///
/// The batched WRITE states no such rule: its own recorded behaviour SERVES a map whose two
/// keys resolve to one table, applying exactly one of the entries
/// ([`applied_batch_write_entries`]), so this sentence is the read's alone.
pub const DUPLICATE_BATCH_TABLE_MESSAGE: &str =
    "Each table name or ARN can be used only once per request";

/// The member path the batched operations' `RequestItems` map is reported under: the
/// lowerCamel path the request validator builds, which is what the recorded refusals of
/// that member state.
pub const REQUEST_ITEMS_MEMBER_PATH: &str = "requestItems";

/// How a `BatchWriteItem` that asks for NO WRITE AT ALL is refused: the sentence
/// `BatchWriteItem` states for the parameter it requires of its own accord, naming that
/// parameter and the operation that requires it
/// ([`parameter_required_for_operation_message`]) and echoing nothing of the request.
///
/// The batched WRITE words this absence itself, where the batched READ's map of the same
/// name keeps the generic `@length`-minimum clause the validating walk states for it: one
/// member name, one declared bound, two sentences. So the wording is stated HERE, once, and
/// reached from both seams that can answer for the absence — this handler's own bound check
/// ([`batch_write_requests_outside_bound`]), and the refusal seam a request the validating
/// walk stopped ahead of the handler reaches (`src/service.rs`, which records which
/// operations require which parameter this way).
pub fn batch_write_request_items_required() -> String {
    parameter_required_for_operation_message(REQUEST_ITEMS_MEMBER_PATH, BATCH_WRITE_CALL)
}

/// The table one entry of a `RequestItems` map addresses, or how a key that addresses
/// none is refused.
///
/// The key accepts the same two spellings the `TableName` member does — "each table name
/// or ARN can be used only once per BatchGetItem request"
/// (`BatchGetItem$RequestItems`) — so it is resolved through the one function that reads
/// either in the region the request reached ([`resolve_table_name_in`]).
///
/// What differs is the REFUSAL of a key that is neither. A map key is not a member of the
/// request: the validating walk treats it as a path segment, so there is no `tableName`
/// member to report a bound against, and the constraint that was broken is the one the
/// map's KEYS are held to. The clause therefore names the MAP member and lists the whole
/// set a key must satisfy, which is how every service states a refused map key
/// (`service_common::validation_message::map_key_refusal`, the tree's one rendering of
/// that clause).
///
/// The VALUE half of that clause is the map the offending key was held in, quoted as the
/// request carried it, and `quoted_map` is what renders it: a request-validator clause
/// states the value it refused (`Value '<the submitted map>' at 'requestItems' …`), so the
/// caller can see WHICH map its rejected key sat in. WHICH rendering each batched operation
/// quotes is the one its own recorded refusals carry, whichever constraint of the member was
/// broken: the batched WRITE quotes the DESERIALIZED REQUEST MODEL of its map — the request
/// structures named, `=` between a map key and its value and a member the request left unset
/// rendered `null` ([`rendered_batch_write_request_items`]) — and the batched READ the JSON
/// the request carried ([`rendered_batch_get_request_items`]).
///
/// It is a closure rather than a value because it is needed only by the refusal: a served
/// batch renders nothing.
pub fn batch_table_key(
    key: &str,
    region: &str,
    quoted_map: impl FnOnce() -> Option<String>,
) -> Result<String, RequestError> {
    // A key OUTSIDE the bound the KEY SHAPE itself declares (`smithy_query(query="shape",
    // shape="com.amazonaws.dynamodb#BatchGetRequestMap")` gives a key targeting `TableArn`,
    // `@length` 1..1024) is refused by that bound, which is a different fact from a key inside
    // it that addresses no table: the refusal states the bound the key left, at the ENTRY's own
    // path — the map as the model spells it on the wire and the key the caller wrote, left
    // exactly as written — with NOTHING echoed, the form every table-naming member outside that
    // same declared bound is refused in (`crate::service`'s selector check for the single
    // members, and the walk's own clause for an element of a transaction). Either end of the
    // bound, because either end leaves an entry addressing no table: the one value below the
    // minimum is the key of no characters. A key the shape ADMITS is held to the form a key
    // addressing a table takes, which is the clause below.
    let length = key.chars().count();
    let declared = if length > MAX_TABLE_ARN_LENGTH {
        Some(max_length_requirement(MAX_TABLE_ARN_LENGTH))
    } else if length < MIN_TABLE_ARN_LENGTH {
        Some(min_length_requirement(MIN_TABLE_ARN_LENGTH))
    } else {
        None
    };
    if let Some(requirement) = declared {
        let clause = constraint_clause(&request_items_key_path(key), None, &requirement);
        return Err(RequestError::Validation(
            validation_message([clause.clone()]).unwrap_or(clause),
        ));
    }
    resolve_table_name_in(key, region).map_err(|_| {
        RequestError::Validation(
            ::service_common::validation_message::map_key_refusal_quoting(
                REQUEST_ITEMS_MEMBER_PATH,
                quoted_map().as_deref(),
                i64::try_from(MIN_TABLE_NAME_LENGTH).unwrap_or(0),
                i64::try_from(MAX_TABLE_NAME_LENGTH).unwrap_or(0),
                // The expression a key must satisfy, without the anchoring that makes the
                // match total — the tree's one rendering of that, which the clause above
                // comes from too (`service_common::validation::unanchored`).
                Some(&::service_common::validation::unanchored(
                    TABLE_NAME_PATTERN,
                )),
            ),
        )
    })
}

/// The member path a clause about ONE ENTRY of the `RequestItems` map names: the map as the
/// model spells it on the wire and the KEY the caller held that entry under, written exactly
/// as the request wrote it — a map key is the caller's own text and is never re-cased.
///
/// Used where the entry's own key breaks a bound the key SHAPE declares ([`batch_table_key`]),
/// which is reported against that entry rather than against the map as a whole: the map itself
/// is well formed, one of its keys is not.
fn request_items_key_path(key: &str) -> String {
    format!("{REQUEST_ITEMS_WIRE_MEMBER}.{key}")
}

/// Whether `key` is outside the bound the `RequestItems` KEY SHAPE declares, which is the
/// fact [`batch_table_key`] reports against the ENTRY rather than against the map: a key the
/// shape itself turns down is not held to the FORM a key it admits must take, so the reader
/// that states the form's clause beside the other members' (`crate::service`'s
/// request-constraint reader) leaves it to that one.
pub fn key_outside_its_bound(key: &str) -> bool {
    let length = key.chars().count();
    !(MIN_TABLE_ARN_LENGTH..=MAX_TABLE_ARN_LENGTH).contains(&length)
}

/// Whether `key` addresses a table at all: the FORM a `RequestItems` key must take — a bare
/// name of the documented shape, or a table ARN — asked of the text alone, so a reader that
/// has no region to resolve the key against can ask it ([`batch_table_key`] resolves the key
/// the handler then writes through, which also holds an ARN to the region the request
/// reached).
pub fn names_a_table(key: &str) -> bool {
    resolve_table_name(key).is_ok()
}

/// That same clause ON ITS OWN, for the layer that reads the key off the BODY and counts the
/// clause beside the clauses of the other members the same request broke
/// (`crate::service`'s request-constraint reader).
///
/// One wording for the two readings of one key, so they cannot drift apart: the requirement
/// set is the one [`batch_table_key`] states, and `quoted_map` is the map as the reading that
/// states the clause renders it — `None` where that reading has no map to render, which is a
/// body no input could be built from at all.
pub fn batch_table_key_clause(quoted_map: Option<&str>) -> String {
    let requirements = [
        max_length_requirement(MAX_TABLE_NAME_LENGTH),
        min_length_requirement(MIN_TABLE_NAME_LENGTH),
        pattern_requirement(TABLE_NAME_PATTERN),
    ];
    constraint_clause(
        REQUEST_ITEMS_MEMBER_PATH,
        quoted_map,
        &::service_common::validation_message::map_key_set_requirement(&requirements),
    )
}

/// How many write requests one `BatchWriteItem` must carry at least: the other end of
/// the bound [`MAX_BATCH_WRITE_REQUESTS`] closes. "A map of one or more table names"
/// (`BatchWriteItem$RequestItems`), and the model gives that member `@length` min 1, so a
/// call that carries no operation at all — an empty map, or a map whose every table was
/// given an empty list — asks for nothing and is refused rather than answered with an
/// empty residue.
pub const MIN_BATCH_WRITE_REQUESTS: usize = 1;

/// The member path a clause about what ONE TABLE was given names, built from the key the
/// request held it under.
///
/// The path the request validator builds down to that entry — the map as the model spells it
/// on the wire, the KEY the caller held the entry under, and the `member` segment that path
/// uses for what a collection holds, exactly as the nested key list of the batched READ is
/// named (`RequestItems.<table>.member.Keys`).
fn request_items_entry_path(key: &str) -> String {
    format!("{REQUEST_ITEMS_WIRE_MEMBER}.{key}.member")
}

/// That member as the model spells it on the wire, which is how the path above names it.
const REQUEST_ITEMS_WIRE_MEMBER: &str = "RequestItems";

/// The clause a `RequestItems` map whose VALUES left the bound their own shape declares
/// earns.
///
/// The `@length` 1..25 is declared on the map's VALUE shape
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")`
/// gives a value target of `WriteRequests`, `@length{min:1,max:25}`), so what it constrains is
/// the MAP MEMBER and not any one entry: the clause is stated ONCE, at that member's path,
/// quoting the map the request submitted, over the WHOLE requirement set the value shape
/// declares — both ends of the bound, whichever end a list left and however many of the map's
/// lists left it. It is the VALUE counterpart of the clause the same member's KEYS earn
/// ([`batch_table_key_clause`]), which names that member and lists the key shape's set the
/// same way.
///
/// `quoted_map` is the map as the reading that states the clause renders it — the DESERIALIZED
/// REQUEST MODEL of it ([`rendered_batch_write_request_items`]), the rendering every clause
/// about that member carries — and `None` where that reading has no map to render, which is a
/// body no input could be built from at all.
///
/// Stated ALONE by the layer that reads a list carrying no write off the BODY
/// (`crate::service`'s request-constraint reader): a request that states no write for one of
/// its tables is refused by that and nothing else. The HANDLER states the identical clause for
/// a list outside either end of that bound ([`batch_write_requests_outside_bound`]), so one
/// member's bound is worded one way whichever layer answered and whichever end was left.
pub fn batch_write_request_value_bound_clause(quoted_map: Option<&str>) -> String {
    let requirements = [
        max_length_requirement(MAX_BATCH_WRITE_REQUESTS),
        min_length_requirement(MIN_BATCH_WRITE_REQUESTS),
    ];
    constraint_clause(
        REQUEST_ITEMS_MEMBER_PATH,
        quoted_map,
        &::service_common::validation_message::map_value_set_requirement(&requirements),
    )
}

/// The fewest keys the batched READ must be given for one table: the `@length` minimum the
/// shape that list targets declares (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#KeysAndAttributes")` gives `Keys` targeting `KeyList`,
/// `@length` 1..100) — so a list of no keys asks that table for nothing.
pub const MIN_BATCH_GET_KEYS: usize = 1;

/// The member a `KeysAndAttributes` carries that list under, as the model spells it on the
/// wire — the ONE spelling of it, which the layer that reads an entry's keys off the body reads
/// from here (`crate::service`'s request-constraint reader).
pub const KEYS_WIRE_MEMBER: &str = "Keys";

/// The clause the KEY LIST held under `key` earns for carrying no key at all: the `@length`
/// minimum its shape declares, at the path down to that list, echoing nothing.
///
/// Stated at that path and ALONE, exactly as the batched write's empty request list is
/// ([`empty_write_request_list_clause`]): a request that asks one of its tables for nothing is
/// refused by that and nothing else, which is the precedence the layer that reads it off the
/// body answers for (`crate::service`'s request-constraint reader).
pub fn empty_batch_get_keys_clause(key: &str) -> String {
    constraint_clause(
        &format!("{}.{KEYS_WIRE_MEMBER}", request_items_entry_path(key)),
        None,
        &min_length_requirement(MIN_BATCH_GET_KEYS),
    )
}

/// How a `BatchWriteItem` whose `RequestItems` carries a number of write requests outside
/// its declared bound is refused.
///
/// The `@length` 1..25 the model declares is on the write-request LIST one table was given,
/// and on the map's own entries (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#BatchWriteItemRequestMap")`).
///
/// A list OUTSIDE that bound — PAST the maximum and carrying NO WRITE at all alike — breaks the
/// constraint the map's VALUE shape declares, which is a fact of the MAP MEMBER rather than of
/// any one entry, and is reported as one: ONE clause at that member's path, quoting the map the
/// request submitted and stating the whole requirement set that value shape declares
/// ([`batch_write_request_value_bound_clause`]) — exactly as the layer that reads a list
/// carrying no write off the BODY states its own clause, so one member's bound is worded one way
/// whichever layer answered, whichever end was left and however many of the map's lists left it.
///
/// The map's own KEYS are the other half of that member, and a key naming no table is reported
/// at that same member with the same map quoted ([`batch_table_key_clause`]): both halves are
/// constraints of the map rather than of one entry, and each states the set the shape it belongs
/// to declares.
///
/// The ceiling on the OPERATIONS, "up to 25 item put or delete operations" counted across
/// every table the request grouped them under, is the CALL's own quota rather than a bound
/// on any one member it carries, so a request whose every list is inside its bound and whose
/// operations still sum past that ceiling is refused with the fixed sentence this service
/// states for a batch that asks for more than one call may carry
/// ([`too_many_batch_items`]) — which is how the batched READ refuses its own aggregate
/// ceiling, and which echoes nothing of the request.
///
/// A map carrying NO ENTRY AT ALL is the third refusal, and the only one a map whose every
/// entry is inside the value bound can still break. It is not stated as a clause about the
/// bound at all: this operation requires the parameter of its own accord, so a request that
/// carries nothing for it is refused with the required-parameter sentence that operation
/// states ([`batch_write_request_items_required`]) rather than with the `@length` minimum the
/// map's own shape declares. The batched READ states the generic clause for the same absence
/// of its own map, so the two are worded apart rather than together.
///
/// WHY THE HANDLER STATES IT. The bound on the write REQUESTS is the handler's to apply — the
/// validating walk ahead of it length-checks the map's ENTRIES, which is a different count —
/// and the handler has the request in hand, so it can quote the map the clause states.
pub fn batch_write_requests_outside_bound(
    request_items: &HashMap<String, Vec<WriteRequest>>,
    requested: usize,
) -> Option<RequestError> {
    // ONE clause for the member however many of its lists left the bound: the constraint is
    // declared on the map's VALUE shape, so the map is the member that was violated, and the
    // clause quotes the map the request submitted
    // ([`batch_write_request_value_bound_clause`]).
    if request_items
        .values()
        .any(|requests| !write_requests_inside_the_bound(requests.len()))
    {
        let clause = batch_write_request_value_bound_clause(Some(
            &rendered_batch_write_request_items(request_items),
        ));
        let message = validation_message([clause.clone()]).unwrap_or(clause);
        return Some(RequestError::Validation(message));
    }
    // A request that asks for no write at all, which only a map carrying no entry reaches
    // here: the parameter this operation requires itself carries nothing.
    if requested < MIN_BATCH_WRITE_REQUESTS {
        return Some(RequestError::Validation(
            batch_write_request_items_required(),
        ));
    }
    if requested > MAX_BATCH_WRITE_REQUESTS {
        return Some(too_many_batch_items(BATCH_WRITE_CALL));
    }
    None
}

/// Whether a write-request list of `requests` of them is inside the bound its own shape
/// declares, which is the one reading of that bound: `@length{min:1,max:25}` on `WriteRequests`.
fn write_requests_inside_the_bound(requests: usize) -> bool {
    (MIN_BATCH_WRITE_REQUESTS..=MAX_BATCH_WRITE_REQUESTS).contains(&requests)
}

/// Which entries of a `BatchWriteItem` `RequestItems` map are APPLIED, given every entry
/// with the table its key RESOLVED to: exactly one entry per table, in the order the
/// entries were resolved in.
///
/// The map is keyed by TABLE and a key takes a table's name or its ARN
/// (`BatchWriteItem$RequestItems` is keyed by `TableArn`, and "You can also provide the
/// Amazon Resource Name (ARN) of the table in this parameter"), so two keys can name ONE
/// table — and one table is written once: of the entries that name the same table exactly
/// one is applied IN FULL and the others are applied not at all, so the table never ends up
/// holding a mix of two entries' writes. Every entry's requests are nevertheless counted
/// against the ceiling on the operations one call may carry
/// ([`batch_write_requests_outside_bound`]), which is a quota on what the CALL asked for
/// rather than on what it applied.
///
/// WHICH entry wins is the one spelled as the table's own NAME where the map carries it,
/// because that is the key form the response reports the applied entry's capacity and
/// residue under; a table addressed by one key is that key's entry, whichever form it took.
///
/// `resolved` pairs each entry's resolved table name with the key the request spelled and
/// the requests it carried. Nothing is cloned but the name, and the entries keep the order
/// they were handed in, so a map's entries are applied in the order the caller's keys sort
/// in rather than in the order a hash map iterates.
pub fn applied_batch_write_entries<'requests>(
    resolved: &[(String, &str, &'requests Vec<WriteRequest>)],
) -> Vec<(String, &'requests Vec<WriteRequest>)> {
    let mut applied: Vec<(String, &'requests Vec<WriteRequest>)> = Vec::new();
    for (name, key, requests) in resolved {
        match applied.iter_mut().find(|(entered, _)| entered == name) {
            Some(entry) => {
                if *key == name.as_str() {
                    entry.1 = requests;
                }
            }
            None => applied.push((name.clone(), requests)),
        }
    }
    applied
}

/// A `BatchWriteItem`'s `RequestItems` map as the refusal of that member quotes it.
///
/// This is the OBJECT rendering the service's own request validator states a refused
/// structure value with — `{<table>=[WriteRequest(putRequest=PutRequest(item={<attribute>=
/// AttributeValue(…)}, …), deleteRequest=null)]}` — which is the form the recorded
/// refusals of this member carry, whichever constraint of it was broken: the bound its
/// values are held to ([`batch_write_requests_outside_bound`]) and the form its KEYS must
/// take ([`batch_table_key`]) alike. It is NOT the JSON the request arrived as (that is what
/// `BatchGetItem`'s own member is quoted as — [`rendered_batch_get_request_items`]).
/// Every value in it comes from the request; the field names and their order are the
/// renderer's fixed frame ([`CORAL_ATTRIBUTE_VALUE_FIELDS`]).
///
/// A map arrives as a `HashMap`, whose iteration order is not the request's, so the table
/// entries and an item's attributes are written in NAME order: one submitted map renders
/// one way, whatever order its JSON arrived in. Each table's requests keep the order the
/// request listed them in, which is the order they would have been applied in.
///
/// WHAT THE REQUEST CANNOT GROW. The map, its tables, its write requests, its items'
/// attributes and the nesting inside them are all the caller's, so the rendering is
/// written straight into one [`BoundedText`] — every byte goes through a buffer that stops
/// at [`MAX_RENDERED_VALUE_BYTES`], so the clamp PRECEDES the bytes rather than clipping
/// them afterwards, and no part of this walk collects a value or a rendering of its own on
/// the side. The nesting is walked over an explicit stack bounded by
/// [`MAX_RENDER_STEPS`] rather than by recursion, so neither the stack nor the heap this
/// rendering uses is a function of the request.
pub fn rendered_batch_write_request_items(
    request_items: &HashMap<String, Vec<WriteRequest>>,
) -> String {
    let mut out = BoundedText::default();
    out.push("{");
    for (at, (table, requests)) in request_items
        .iter()
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .enumerate()
    {
        if !out.has_room() {
            break;
        }
        if at > 0 {
            out.push(", ");
        }
        out.push(table);
        out.push("=[");
        for (at, request) in requests.iter().enumerate() {
            if !out.has_room() {
                break;
            }
            if at > 0 {
                out.push(", ");
            }
            push_write_request(&mut out, request);
        }
        out.push("]");
    }
    out.push("}");
    out.into_text()
}

/// How much of a refused collection a clause echoes at most.
///
/// A clause of AWS's request validator quotes the value the request carried, so the ceiling
/// is not a wording choice: it is the bound that keeps one request from amplifying into a
/// response of its own choosing. The map, its tables, its write requests, its items'
/// attributes and the nesting inside them are all the caller's, and the rendering writes a
/// field frame per attribute value in it, so a message carrying all of a very large one
/// would grow faster than the request that asked for it. It is far above what the refusals
/// of these members earn it in practice — a batch at the documented 25 operations of a few
/// attributes each renders a few kilobytes, and a transaction one action past its own cap a
/// few tens of them — so what it bounds is the amplification and not the clause. A rendering
/// that does reach it is quoted as far as it goes, which is why the suites that assert a
/// quoted collection read the ceiling from here.
pub const MAX_RENDERED_VALUE_BYTES: usize = 64 * 1024;

/// The bytes one rendering is written into, holding at most
/// [`MAX_RENDERED_VALUE_BYTES`] of them.
///
/// EVERY byte of a rendering goes through [`Self::push`], and a walk stops as soon as
/// [`Self::has_room`] answers `false`, so what the clause quotes is bounded BEFORE it is
/// produced: nothing in this module renders a value in full and then cuts it down.
#[derive(Debug, Default)]
struct BoundedText {
    text: String,
}

impl BoundedText {
    /// Whether the rendering has room for more.
    fn has_room(&self) -> bool {
        self.text.len() < MAX_RENDERED_VALUE_BYTES
    }

    /// Append what of `fragment` fits, cut on a character boundary so the message stays
    /// valid UTF-8.
    fn push(&mut self, fragment: &str) {
        let room = MAX_RENDERED_VALUE_BYTES.saturating_sub(self.text.len());
        if room == 0 {
            return;
        }
        if fragment.len() <= room {
            self.text.push_str(fragment);
            return;
        }
        let mut end = room;
        while end > 0 && !fragment.is_char_boundary(end) {
            end -= 1;
        }
        self.text.push_str(&fragment[..end]);
    }

    /// The rendering.
    fn into_text(self) -> String {
        self.text
    }
}

/// One `WriteRequest` of that map: both members, the one it carries rendered and the
/// other `null`, in the order the model declares them (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#WriteRequest")` gives `PutRequest DeleteRequest`).
fn push_write_request(out: &mut BoundedText, request: &WriteRequest) {
    out.push("WriteRequest(putRequest=");
    match request.put_request.as_ref() {
        Some(put) => {
            out.push("PutRequest(item=");
            push_coral_item(out, &put.item);
            out.push(", ");
            out.push(TRAILING_REQUEST_FIELDS);
            out.push(")");
        }
        None => out.push(NULL_FIELD),
    }
    out.push(", deleteRequest=");
    match request.delete_request.as_ref() {
        Some(delete) => {
            out.push("DeleteRequest(key=");
            push_coral_item(out, &delete.key);
            out.push(", ");
            out.push(TRAILING_REQUEST_FIELDS);
            out.push(")");
        }
        None => out.push(NULL_FIELD),
    }
    out.push(")");
}

/// How the rendering writes a field the request left unset.
const NULL_FIELD: &str = "null";

/// The fields a `PutRequest`/`DeleteRequest` carries BESIDE the item or key it addresses,
/// as the refusals of this member render them: the service's own request objects carry a
/// workload-profile field this model does not declare, and no request this emulator is
/// sent can set it, so it renders unset.
const TRAILING_REQUEST_FIELDS: &str = "workloadProfileName=null";

/// An `Item` or a `Key` map in that rendering: `{<attribute>=<value>}`, the attributes in
/// name order for the reason the tables are, each value over every field of the service's
/// own attribute value object ([`CORAL_ATTRIBUTE_VALUE_FIELDS`]).
fn push_coral_item(out: &mut BoundedText, item: &Item) {
    // Nothing is walked once the rendering is full: the budget that stops the walk is the
    // one shared by the WHOLE map, so what one item can make this module hold is the step
    // stack below and nothing else.
    if !out.has_room() {
        return;
    }
    let mut work: Vec<RenderStep<'_>> = Vec::new();
    let mut pushed = 0usize;
    push_map_steps(&mut work, &mut pushed, item, None);
    render(out, work, pushed);
}

/// One step of the walk the rendering above runs.
///
/// `M` and `L` nest as deep as the REQUEST chose to nest them, so the walk is ITERATIVE
/// over this explicit stack rather than recursive — the same rule, and for the same
/// reason, as the canonical item encoding below ([`canonical_item_text`]): recursing on
/// caller-chosen depth would make STACK use a function of the request, and a stack that
/// runs out aborts the process rather than refusing the request. Every step BORROWS what
/// it writes, so the stack itself is as many steps as it holds and nothing more
/// ([`MAX_RENDER_STEPS`] is how many that is).
enum RenderStep<'a> {
    /// Write one fixed fragment of the rendering.
    Text(&'static str),
    /// Write `<name>=` for an attribute the request named.
    Name(&'a str),
    /// Write the frame's fields up to `field`, ending in `<field>=`, so what comes next is
    /// written as that field's value.
    FramePrefix(&'static str),
    /// Write the frame's fields after `field`, closing the frame.
    FrameSuffix(&'static str),
    /// Write one value: a scalar writes its own frame, a composite writes its frame around
    /// the steps for its children.
    Value(&'a AttributeValue),
}

/// How many steps one rendering walks at most.
///
/// Derived from the ceiling on what a clause quotes ([`MAX_RENDERED_VALUE_BYTES`]) and the
/// fewest bytes one value writes ([`MIN_RENDERED_VALUE_BYTES`]): a walk past this many
/// steps is a walk whose text that ceiling has already cut. A map or a list stops adding
/// entries once the budget is spent, and a composite the budget cannot hold the children of
/// is written as the EMPTY collection instead of walked into, so every value still
/// contributes its frame and the walk's own memory is a constant of this module rather
/// than a function of the request.
const MAX_RENDER_STEPS: usize = MAX_RENDERED_VALUE_BYTES / MIN_RENDERED_VALUE_BYTES;

/// The fewest bytes one value's rendering writes: the attribute-value frame's own field
/// names, the `=` and `, ` between them and the `null`s for the fields it leaves unset come
/// to several times this, so it is a conservative floor rather than a measurement.
const MIN_RENDERED_VALUE_BYTES: usize = 64;

/// The steps of one MAP, pushed onto `work` so they run in order: the frame around it when
/// `field` names one, the braces, and each entry's name and value in name order.
///
/// Entries are added while the step budget holds them, so a map with more entries than one
/// rendering can carry is written as far as it goes — which is past the byte ceiling in
/// every case the budget is reached at all.
fn push_map_steps<'a>(
    work: &mut Vec<RenderStep<'a>>,
    pushed: &mut usize,
    entries: &'a Item,
    field: Option<&'static str>,
) {
    let ordered: BTreeMap<&'a String, &'a AttributeValue> = entries.iter().collect();
    let mut sequence: Vec<RenderStep<'a>> = Vec::new();
    if let Some(field) = field {
        sequence.push(RenderStep::FramePrefix(field));
    }
    sequence.push(RenderStep::Text("{"));
    for (at, (name, value)) in ordered.into_iter().enumerate() {
        if !within_step_budget(*pushed, sequence.len() + 3) {
            break;
        }
        if at > 0 {
            sequence.push(RenderStep::Text(", "));
        }
        sequence.push(RenderStep::Name(name.as_str()));
        sequence.push(RenderStep::Value(value));
    }
    sequence.push(RenderStep::Text("}"));
    if let Some(field) = field {
        sequence.push(RenderStep::FrameSuffix(field));
    }
    extend_in_order(work, pushed, sequence);
}

/// The steps of one LIST, pushed the same way and bounded the same way: the frame around
/// it, the brackets, and each element in the order the request listed them.
fn push_list_steps<'a>(
    work: &mut Vec<RenderStep<'a>>,
    pushed: &mut usize,
    values: &'a [AttributeValue],
    field: &'static str,
) {
    let mut sequence: Vec<RenderStep<'a>> = Vec::new();
    sequence.push(RenderStep::FramePrefix(field));
    sequence.push(RenderStep::Text("["));
    for (at, value) in values.iter().enumerate() {
        if !within_step_budget(*pushed, sequence.len() + 2) {
            break;
        }
        if at > 0 {
            sequence.push(RenderStep::Text(", "));
        }
        sequence.push(RenderStep::Value(value));
    }
    sequence.push(RenderStep::Text("]"));
    sequence.push(RenderStep::FrameSuffix(field));
    extend_in_order(work, pushed, sequence);
}

/// Push `sequence` so the walk runs it in the order it was built, counting the steps
/// against [`MAX_RENDER_STEPS`].
fn extend_in_order<'a>(
    work: &mut Vec<RenderStep<'a>>,
    pushed: &mut usize,
    sequence: Vec<RenderStep<'a>>,
) {
    *pushed = pushed.saturating_add(sequence.len());
    work.extend(sequence.into_iter().rev());
}

/// Whether the walk may push `steps` more steps.
fn within_step_budget(pushed: usize, steps: usize) -> bool {
    pushed.saturating_add(steps) <= MAX_RENDER_STEPS
}

/// Run that walk into `out`, stopping as soon as the rendering has no room left.
fn render(out: &mut BoundedText, mut work: Vec<RenderStep<'_>>, mut pushed: usize) {
    while let Some(step) = work.pop() {
        if !out.has_room() {
            return;
        }
        match step {
            RenderStep::Text(text) => out.push(text),
            RenderStep::Name(name) => {
                out.push(name);
                out.push("=");
            }
            RenderStep::FramePrefix(field) => push_frame_prefix(out, field),
            RenderStep::FrameSuffix(field) => push_frame_suffix(out, field),
            RenderStep::Value(value) => match value {
                // A composite is walked into while the step budget holds its children,
                // and written as the empty collection it would otherwise be walked into
                // once it does not.
                AttributeValue::M(entries)
                    if within_step_budget(pushed, entries.len() * 3 + 4) =>
                {
                    push_map_steps(&mut work, &mut pushed, entries, Some("m"));
                }
                AttributeValue::L(values)
                    if within_step_budget(pushed, values.len() * 2 + 4) =>
                {
                    push_list_steps(&mut work, &mut pushed, values, "l");
                }
                AttributeValue::M(_) => push_field(out, "m", "{}"),
                AttributeValue::L(_) => push_field(out, "l", "[]"),
                AttributeValue::S(text) => push_field(out, "s", text),
                AttributeValue::N(text) => push_field(out, "n", text),
                AttributeValue::B(bytes) => {
                    push_frame_prefix(out, "b");
                    push_coral_blob(out, bytes);
                    push_frame_suffix(out, "b");
                }
                AttributeValue::Ss(texts) => push_text_list(out, "sS", texts),
                AttributeValue::Ns(texts) => push_text_list(out, "nS", texts),
                AttributeValue::Bs(blobs) => {
                    push_frame_prefix(out, "bS");
                    out.push("[");
                    for (at, bytes) in blobs.iter().enumerate() {
                        if !out.has_room() {
                            break;
                        }
                        if at > 0 {
                            out.push(", ");
                        }
                        push_coral_blob(out, bytes);
                    }
                    out.push("]");
                    push_frame_suffix(out, "bS");
                }
                AttributeValue::Null(flag) => push_field(out, "nULL", bool_text(*flag)),
                AttributeValue::Bool(flag) => push_field(out, "bOOL", bool_text(*flag)),
            },
        }
    }
}

/// How the rendering writes a boolean.
fn bool_text(flag: bool) -> &'static str {
    if flag {
        "true"
    } else {
        "false"
    }
}

/// One value's whole frame, with `field` carrying `value`.
fn push_field(out: &mut BoundedText, field: &'static str, value: &str) {
    push_frame_prefix(out, field);
    out.push(value);
    push_frame_suffix(out, field);
}

/// One `SS`/`NS` value: its frame around the texts the request listed.
fn push_text_list(out: &mut BoundedText, field: &'static str, texts: &[String]) {
    push_frame_prefix(out, field);
    out.push("[");
    for (at, text) in texts.iter().enumerate() {
        if !out.has_room() {
            break;
        }
        if at > 0 {
            out.push(", ");
        }
        out.push(text);
    }
    out.push("]");
    push_frame_suffix(out, field);
}

/// The frame's fields up to `field`, ending in `<field>=`: every field before it unset.
fn push_frame_prefix(out: &mut BoundedText, field: &str) {
    out.push("AttributeValue(");
    for declared in CORAL_ATTRIBUTE_VALUE_FIELDS {
        out.push(declared);
        out.push("=");
        if *declared == field {
            return;
        }
        out.push(NULL_FIELD);
        out.push(", ");
    }
}

/// The frame's fields AFTER `field`, each unset, closing the frame.
fn push_frame_suffix(out: &mut BoundedText, field: &str) {
    let mut past = false;
    for declared in CORAL_ATTRIBUTE_VALUE_FIELDS {
        if past {
            out.push(", ");
            out.push(declared);
            out.push("=");
            out.push(NULL_FIELD);
        }
        past = past || *declared == field;
    }
    out.push(")");
}

/// The fields the service's own attribute value object states, in the order it states
/// them. Six of them (`iNT`, `dECIMAL`, `dOUBLE` and the three set fields beside them)
/// belong to no member this model declares, so nothing a request sends can fill one; they
/// are part of the frame all the same, because the frame is what the refusal states.
const CORAL_ATTRIBUTE_VALUE_FIELDS: &[&str] = &[
    "s", "n", "b", "iNT", "dECIMAL", "dOUBLE", "sS", "nS", "bS", "iNTSET", "dECIMALSET",
    "dOUBLESET", "m", "l", "nULL", "bOOL",
];

/// A binary value in that rendering: the base64 the wire carries it as, which is the
/// value the request sent. Written through the bounded text, so the rendering of one blob
/// is the only encoding this walk holds at a time.
fn push_coral_blob(out: &mut BoundedText, bytes: &[u8]) {
    out.push(&::aws_smithy_types::base64::encode(bytes));
}

/// An `ExecuteTransaction`'s `TransactStatements` list as the refusal of that member
/// quotes it.
///
/// The same OBJECT rendering [`rendered_batch_write_request_items`] states a refused
/// structure value in, over the
/// statements this operation carries —
/// `[ParameterizedStatement(statement=<the statement the request sent>, parameters=null,
/// returnValuesOnConditionCheckFailure=null)]`. Every value in it comes from the request;
/// the field names and their order are the model's own
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ParameterizedStatement")`
/// gives `Statement Parameters ReturnValuesOnConditionCheckFailure`), and a member the
/// request left out renders as the unset field it is. A parameter is an `AttributeValue`,
/// so each one is written in the attribute-value frame every value of this rendering is
/// written in.
///
/// Bounded exactly as those renderings are: every byte goes through one [`BoundedText`], so
/// what the clause quotes is clamped before it is produced rather than clipped afterwards.
pub fn rendered_parameterized_statements(statements: &[ParameterizedStatement]) -> String {
    let mut out = BoundedText::default();
    out.push("[");
    for (at, statement) in statements.iter().enumerate() {
        if !out.has_room() {
            break;
        }
        if at > 0 {
            out.push(", ");
        }
        out.push("ParameterizedStatement(statement=");
        out.push(&statement.statement);
        push_rendered_value_list(&mut out, "parameters", statement.parameters.as_deref());
        push_rendered_text(
            &mut out,
            "returnValuesOnConditionCheckFailure",
            statement.return_values_on_condition_check_failure.as_deref(),
        );
        out.push(")");
    }
    out.push("]");
    out.into_text()
}

/// One field carrying a LIST of attribute values: the bracketed form a list takes, each
/// element in the attribute-value frame, and the unset field for a member the request left
/// out.
fn push_rendered_value_list(
    out: &mut BoundedText,
    field: &str,
    values: Option<&[AttributeValue]>,
) {
    out.push(", ");
    out.push(field);
    out.push("=");
    let Some(values) = values else {
        out.push(NULL_FIELD);
        return;
    };
    out.push("[");
    for (at, value) in values.iter().enumerate() {
        if !out.has_room() {
            break;
        }
        if at > 0 {
            out.push(", ");
        }
        render(out, vec![RenderStep::Value(value)], 1);
    }
    out.push("]");
}

/// One field of such a frame carrying TEXT: `, <field>=<the text the request sent>`, and
/// the unset field for a member the request left out.
fn push_rendered_text(out: &mut BoundedText, field: &str, value: Option<&str>) {
    out.push(", ");
    out.push(field);
    out.push("=");
    match value {
        Some(text) => out.push(text),
        None => out.push(NULL_FIELD),
    }
}

/// One field carrying a map of NAMES: `, <field>={<token>=<name>}`, the entries in name
/// order for the reason every map of this rendering is, and the unset field for a member the
/// request left out.
fn push_rendered_name_map(
    out: &mut BoundedText,
    field: &str,
    entries: Option<&HashMap<String, String>>,
) {
    out.push(", ");
    out.push(field);
    out.push("=");
    let Some(entries) = entries else {
        out.push(NULL_FIELD);
        return;
    };
    out.push("{");
    for (at, (token, name)) in entries
        .iter()
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .enumerate()
    {
        if !out.has_room() {
            break;
        }
        if at > 0 {
            out.push(", ");
        }
        out.push(token);
        out.push("=");
        out.push(name);
    }
    out.push("}");
}

/// One field carrying a map of attribute VALUES: `, <field>={<token>=AttributeValue(…)}`,
/// each value in the attribute-value frame every value of this rendering is written in, and
/// the unset field for a member the request left out.
fn push_rendered_value_map(out: &mut BoundedText, field: &str, entries: Option<&Item>) {
    out.push(", ");
    out.push(field);
    out.push("=");
    match entries {
        Some(entries) => push_coral_item(out, entries),
        None => out.push(NULL_FIELD),
    }
}

/// ONE action of a transactional request as this rendering states it: the request structure
/// the model declares for that action, over the members it carries.
///
/// The members are the model's own, in the order it declares them
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#Put,com.amazonaws.dynamodb#Delete,
/// com.amazonaws.dynamodb#Update,com.amazonaws.dynamodb#ConditionCheck,com.amazonaws.dynamodb#Get")`),
/// so the four actions of a WRITE and the one of a READ differ in the structure's name, in the
/// member each addresses its item or key by and in the expression members each declares, and in
/// nothing else.
struct TransactAction<'a> {
    /// The request structure's name.
    name: &'static str,
    /// The member this action addresses an item or a key by, and the map the request carried
    /// under it.
    addressed: (&'static str, &'a Item),
    /// The expression member this action declares between that address and the table it
    /// names, where it declares one — the update's own.
    expression: Option<(&'static str, &'a str)>,
    /// The table the action named, as the request spelled it.
    table_name: &'a str,
}

/// One of those trailing members: the text, the substitution table or the value table the
/// request carried under it.
enum TransactActionMember<'a> {
    /// A text member, unset where the request carried none.
    Text(Option<&'a str>),
    /// A map of substitution tokens to attribute names.
    Names(Option<&'a HashMap<String, String>>),
    /// A map of substitution tokens to attribute values.
    Values(Option<&'a Item>),
}

/// That action's whole frame: the structure's name, the item or key it addresses, the table
/// it names and the `trailing` members it carries after it.
fn push_transact_action(
    out: &mut BoundedText,
    action: TransactAction<'_>,
    trailing: &[(&'static str, TransactActionMember<'_>)],
) {
    out.push(action.name);
    out.push("(");
    out.push(action.addressed.0);
    out.push("=");
    push_coral_item(out, action.addressed.1);
    if let Some((member, expression)) = action.expression {
        push_rendered_text(out, member, Some(expression));
    }
    push_rendered_text(out, TABLE_NAME_FIELD, Some(action.table_name));
    for (member, held) in trailing {
        match held {
            TransactActionMember::Text(text) => push_rendered_text(out, member, *text),
            TransactActionMember::Names(names) => push_rendered_name_map(out, member, *names),
            TransactActionMember::Values(values) => push_rendered_value_map(out, member, *values),
        }
    }
    out.push(", ");
    out.push(TRAILING_REQUEST_FIELDS);
    out.push(")");
}

/// The member every transactional action names its table by, as this rendering spells it.
const TABLE_NAME_FIELD: &str = "tableName";

/// The expression members a WRITE action carries after the table it names, as this rendering
/// spells them: the condition it is held to, its two substitution tables and what it reports
/// when that condition is not met.
fn write_action_trailing<'a>(
    condition_expression: Option<&'a str>,
    names: Option<&'a HashMap<String, String>>,
    values: Option<&'a Item>,
    return_values: Option<&'a str>,
) -> [(&'static str, TransactActionMember<'a>); 4] {
    [
        (
            "conditionExpression",
            TransactActionMember::Text(condition_expression),
        ),
        (
            "expressionAttributeNames",
            TransactActionMember::Names(names),
        ),
        (
            "expressionAttributeValues",
            TransactActionMember::Values(values),
        ),
        (
            "returnValuesOnConditionCheckFailure",
            TransactActionMember::Text(return_values),
        ),
    ]
}

/// A transactional WRITE's `TransactItems` list as the refusal of that member quotes it.
///
/// The same OBJECT rendering [`rendered_batch_write_request_items`] states a refused
/// structure value in, over the actions this operation carries —
/// `[TransactWriteItem(conditionCheck=null, put=Put(item={<attribute>=AttributeValue(…)},
/// tableName=<the table the action named>, conditionExpression=null,
/// expressionAttributeNames=null, expressionAttributeValues=null,
/// returnValuesOnConditionCheckFailure=null, workloadProfileName=null), delete=null,
/// update=null)]`. Every value in it comes from the request; the four members one element may
/// state and their order are the model's own (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TransactWriteItem")` gives `ConditionCheck Put Delete
/// Update`), as are the members of each action ([`TransactAction`]), and a member the request
/// left out renders as the unset field it is.
///
/// Bounded exactly as the renderings above are: every byte goes through one [`BoundedText`],
/// so what the clause quotes is clamped before it is produced rather than clipped afterwards.
pub fn rendered_transact_write_items(items: &[TransactWriteItem]) -> String {
    let mut out = BoundedText::default();
    out.push("[");
    for (at, element) in items.iter().enumerate() {
        if !out.has_room() {
            break;
        }
        if at > 0 {
            out.push(", ");
        }
        out.push("TransactWriteItem(conditionCheck=");
        match element.condition_check.as_ref() {
            Some(check) => push_transact_action(
                &mut out,
                TransactAction {
                    name: "ConditionCheck",
                    addressed: ("key", &check.key),
                    expression: None,
                    table_name: &check.table_name,
                },
                &write_action_trailing(
                    Some(&check.condition_expression),
                    check.expression_attribute_names.as_ref(),
                    check.expression_attribute_values.as_ref(),
                    check.return_values_on_condition_check_failure.as_deref(),
                ),
            ),
            None => out.push(NULL_FIELD),
        }
        out.push(", put=");
        match element.put.as_ref() {
            Some(put) => push_transact_action(
                &mut out,
                TransactAction {
                    name: "Put",
                    addressed: ("item", &put.item),
                    expression: None,
                    table_name: &put.table_name,
                },
                &write_action_trailing(
                    put.condition_expression.as_deref(),
                    put.expression_attribute_names.as_ref(),
                    put.expression_attribute_values.as_ref(),
                    put.return_values_on_condition_check_failure.as_deref(),
                ),
            ),
            None => out.push(NULL_FIELD),
        }
        out.push(", delete=");
        match element.delete.as_ref() {
            Some(delete) => push_transact_action(
                &mut out,
                TransactAction {
                    name: "Delete",
                    addressed: ("key", &delete.key),
                    expression: None,
                    table_name: &delete.table_name,
                },
                &write_action_trailing(
                    delete.condition_expression.as_deref(),
                    delete.expression_attribute_names.as_ref(),
                    delete.expression_attribute_values.as_ref(),
                    delete.return_values_on_condition_check_failure.as_deref(),
                ),
            ),
            None => out.push(NULL_FIELD),
        }
        out.push(", update=");
        match element.update.as_ref() {
            Some(update) => push_transact_action(
                &mut out,
                TransactAction {
                    name: "Update",
                    addressed: ("key", &update.key),
                    expression: Some(("updateExpression", &update.update_expression)),
                    table_name: &update.table_name,
                },
                &write_action_trailing(
                    update.condition_expression.as_deref(),
                    update.expression_attribute_names.as_ref(),
                    update.expression_attribute_values.as_ref(),
                    update.return_values_on_condition_check_failure.as_deref(),
                ),
            ),
            None => out.push(NULL_FIELD),
        }
        out.push(")");
    }
    out.push("]");
    out.into_text()
}

/// A transactional READ's `TransactItems` list as the refusal of that member quotes it.
///
/// The same rendering, over the one member an element of THIS list states
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TransactGetItem")` gives
/// `Get`, `@required`) and the members that action declares —
/// `[TransactGetItem(get=Get(key={<attribute>=AttributeValue(…)}, tableName=<the table the
/// action named>, projectionExpression=null, expressionAttributeNames=null,
/// workloadProfileName=null))]`.
pub fn rendered_transact_get_items(items: &[TransactGetItem]) -> String {
    let mut out = BoundedText::default();
    out.push("[");
    for (at, element) in items.iter().enumerate() {
        if !out.has_room() {
            break;
        }
        if at > 0 {
            out.push(", ");
        }
        out.push("TransactGetItem(get=");
        push_transact_action(
            &mut out,
            TransactAction {
                name: "Get",
                addressed: ("key", &element.get.key),
                expression: None,
                table_name: &element.get.table_name,
            },
            &[
                (
                    "projectionExpression",
                    TransactActionMember::Text(element.get.projection_expression.as_deref()),
                ),
                (
                    "expressionAttributeNames",
                    TransactActionMember::Names(element.get.expression_attribute_names.as_ref()),
                ),
            ],
        );
        out.push(")");
    }
    out.push("]");
    out.into_text()
}

/// A `BatchGetItem`'s `RequestItems` map as the request carried it: the JSON rendering of
/// that member, which is the value a refusal of one of its KEYS quotes
/// ([`batch_table_key`]).
///
/// It is the request's own value re-rendered rather than the request bytes, which no
/// handler is handed: every member the request sent is written and no member it left out
/// is, each under the name the model spells it on the wire, with the entry members in the
/// order the model declares them (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#KeysAndAttributes")`). A map arrives as a `HashMap`, whose
/// iteration order is not the request's, so the table entries and an entry's substitution
/// names are written in NAME order: one submitted map renders one way, whatever order its
/// JSON arrived in.
///
/// Every VALUE is rendered by `serde_json` — which is also what escapes every string here —
/// and each KEY by the one renderer this crate states DynamoDB JSON with ([`item_json`],
/// which orders an item's attributes by name and encodes a blob the way the wire form does),
/// so a key quoted back in a refusal and an item written out by an export read the same way.
/// What is assembled here rather than by `serde_json` is the ORDER of an entry's members: a
/// `serde_json::Map` keeps insertion order only where the build resolves that crate's
/// `preserve_order` feature, which this crate's does not, so the five members would come out
/// alphabetically instead of as the model declares them.
pub fn rendered_batch_get_request_items(
    request_items: &HashMap<String, KeysAndAttributes>,
) -> String {
    let entries: Vec<String> = request_items
        .iter()
        .collect::<BTreeMap<_, _>>()
        .into_iter()
        .map(|(table, entry)| rendered_json_member(table, &rendered_keys_and_attributes(entry)))
        .collect();
    format!("{{{}}}", entries.join(","))
}

/// One `RequestItems` entry, as the JSON object the request carried: its members in the
/// order the model declares them, and only the ones it sent.
fn rendered_keys_and_attributes(entry: &KeysAndAttributes) -> String {
    let mut members: Vec<String> = vec![rendered_json_member(
        "Keys",
        &::serde_json::Value::Array(entry.keys.iter().map(item_json).collect()).to_string(),
    )];
    if let Some(attributes) = entry.attributes_to_get.as_deref() {
        members.push(rendered_json_member(
            "AttributesToGet",
            &::serde_json::json!(attributes).to_string(),
        ));
    }
    if let Some(consistent) = entry.consistent_read {
        members.push(rendered_json_member(
            "ConsistentRead",
            &::serde_json::json!(consistent).to_string(),
        ));
    }
    if let Some(projection) = entry.projection_expression.as_deref() {
        members.push(rendered_json_member(
            "ProjectionExpression",
            &::serde_json::json!(projection).to_string(),
        ));
    }
    if let Some(names) = entry.expression_attribute_names.as_ref() {
        // In name order, for the reason the entries above are: the map does not keep the
        // order the request wrote it in.
        let aliases: BTreeMap<&String, &String> = names.iter().collect();
        members.push(rendered_json_member(
            "ExpressionAttributeNames",
            &::serde_json::json!(aliases).to_string(),
        ));
    }
    format!("{{{}}}", members.join(","))
}

/// One member of a JSON object: `"<name>":<the rendered value>`, with the name escaped the
/// way `serde_json` escapes a string, so nothing here restates the escaping rules.
fn rendered_json_member(name: &str, rendered_value: &str) -> String {
    format!(
        "{}:{rendered_value}",
        ::serde_json::Value::String(name.to_string())
    )
}

/// How a batch that asks for more operations than it may carry is refused: AWS's
/// FIXED sentence for that quota, naming the call and neither the ceiling nor the
/// number asked for ([`MAX_BATCH_WRITE_REQUESTS`]/[`MAX_BATCH_GET_KEYS`] are internal
/// to the check).
pub fn too_many_batch_items(call: &str) -> RequestError {
    RequestError::Validation(format!("Too many items requested for the {call} call"))
}

/// The name the sentence above calls the batched WRITE by, which is the operation's own.
pub const BATCH_WRITE_CALL: &str = "BatchWriteItem";

/// The same for the batched READ.
pub const BATCH_GET_CALL: &str = "BatchGetItem";

/// How a `WriteRequest` that states NEITHER of its two operation members, or BOTH, is
/// refused: the sentence this service words for a value held to the exactly-one-member
/// constraint ([`crate::state::write_request_operation_choice`]), stated BARE — the constraint
/// is a fact of the element the request carried rather than a bound reported against one of
/// the request's own members, so it carries no envelope and no member path, exactly as the
/// same sentence about a value does.
///
/// `stated` is how many of the two the element carried. The one count the constraint admits
/// cannot reach here — the element it describes is the one this service serves — so it is
/// answered by the sentence for an element that breaks the choice.
pub fn write_request_operation_count(stated: usize) -> RequestError {
    RequestError::Validation(
        crate::state::write_request_operation_choice(stated)
            .unwrap_or(crate::state::AMBIGUOUS_ATTRIBUTE_VALUE_MESSAGE)
            .to_string(),
    )
}

/// How an element of a transactional write that states MORE THAN ONE of the four actions is
/// refused: AWS's fixed sentence for that element, naming the member the actions arrive in as
/// the API spells it and the four an element may state — the check action by the short name
/// that sentence calls it — with nothing of the element echoed.
///
/// It is a refusal about ONE ELEMENT of the list rather than about the request's own members,
/// so it is stated bare, the way every other refusal about an element is
/// ([`DUPLICATE_TRANSACT_ITEM_MESSAGE`], [`too_many_batch_items`]) — unlike the element that
/// states NO action at all, which breaks the constraint the list member itself is held to and
/// is counted as a clause of the request's envelope
/// ([`transact_item_states_no_action_clause`]).
pub const SEVERAL_TRANSACT_ACTIONS_MESSAGE: &str =
    "TransactItems can only contain one of Check, Put, Update or Delete";

/// That refusal, for the element that states several of them.
pub fn several_transact_actions() -> RequestError {
    RequestError::Validation(SEVERAL_TRANSACT_ACTIONS_MESSAGE.to_string())
}

/// The member a transaction's actions arrive in, as the request validator spells a member
/// in the paths it reports (lowerCamel) — the member a `TransactWriteItem` that states no
/// action at all violates.
pub const TRANSACT_ITEMS_MEMBER_PATH: &str = "transactItems";

/// The member a PartiQL transaction's statements arrive in, spelled the same way — the
/// member whose own `@length` maximum a list of more statements than the model admits
/// breaks (`smithy_query(query="operation", operation="ExecuteTransaction")` gives
/// `TransactStatements` with `@length{min:1,max:100}`).
pub const TRANSACT_STATEMENTS_MEMBER_PATH: &str = "transactStatements";

/// The constraint an element of a transactional write that names NONE of the four actions
/// broke, as AWS's request validator words the requirement: the shape that must carry one
/// of them and the four it may carry, in the order AWS lists them.
///
/// It is a constraint on the `TransactItems` MEMBER — a `TransactWriteItem` is a choice of
/// four optional members with nothing in the model to say one must be present
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TransactWriteItem")` gives
/// `ConditionCheck Put Delete Update`, none of them `@required`) — so an element that
/// states none of them is an input-constraint violation this service finds itself and
/// reports as a clause like any other, counted in the `<N> validation error(s) detected: `
/// envelope beside every violation the model's own traits find
/// ([`transact_item_states_no_action_clause`]).
pub const TRANSACT_ITEM_ACTION_REQUIREMENT: &str =
    "TransactWriteRequest should contain Delete or Put or Update or ConditionCheck";

/// That violation as ONE clause of the envelope: the member the walk names it under, with
/// the empty value AWS echoes for an element that states nothing.
///
/// The one place the sentence is written, for both sides that can report it — the
/// aggregate the request's own constraint refusal counts, and the handler's refusal of a
/// request whose only violation this is — so the two cannot drift.
pub fn transact_item_states_no_action_clause() -> String {
    constraint_clause(
        TRANSACT_ITEMS_MEMBER_PATH,
        Some(""),
        TRANSACT_ITEM_ACTION_REQUIREMENT,
    )
}

/// That violation as the whole refusal, for the request whose ONLY violation it is: the
/// envelope over that one clause.
pub fn transact_item_states_no_action() -> RequestError {
    refused(transact_item_states_no_action_clause())
}

/// How a transaction that addresses one item twice is refused: "Transaction requests
/// cannot include multiple operations on one item" (the `TransactWriteItems` doc).
pub const DUPLICATE_TRANSACT_ITEM_MESSAGE: &str =
    "Transaction request cannot include multiple operations on one item";

impl Substitutions<'_> {
    /// Hold ONE ELEMENT's expressions and its substitution tables to each other — every
    /// token its expressions dereference defined, every entry it defines referenced — and
    /// state what is wrong with them as a refusal about an element is stated.
    ///
    /// The CHECK is the request-level one
    /// ([`Substitutions::check_referenced_within_element`]), because the rule is the same
    /// wherever the members sit and stating it twice would let the two drift. What differs
    /// is the ENVELOPE: `<N> validation error(s) detected: ` reports violations of the
    /// REQUEST's own members, which is what the request validator is handed, and the
    /// expression members of one `TransactItems` action or one `RequestItems` entry are
    /// members of that element — so the sentence an element earns is stated on its own,
    /// like every other refusal this service raises about an element
    /// ([`DUPLICATE_TRANSACT_ITEM_MESSAGE`], [`too_many_batch_items`]). What else differs
    /// is the one rule that is the REQUEST's: a table an element sends with no expression
    /// of its own is admitted, because it is the request validator that holds a call's own
    /// expression members to the tables beside them.
    pub fn check_all_referenced_in_element(
        &self,
        expressions: &[(&str, Option<&str>)],
    ) -> Result<(), RequestError> {
        self.check_referenced_within_element(expressions)
            .map_err(stated_outside_the_envelope)
    }
}

/// One refusal the expressions of ONE ELEMENT of a multi-item request earn when they are
/// PARSED, APPLIED or EVALUATED, as that element states it: outside the
/// `<N> validation error(s) detected: ` envelope.
///
/// The same rule [`Substitutions::check_all_referenced_in_element`] states, over the
/// refusals that come after that check — an expression past the documented size ceiling,
/// one the grammar cannot complete, an operand of the wrong type, two actions writing one
/// location: the envelope reports violations of the REQUEST's own members, and the
/// expression members of one `TransactItems` action are members of that element, so an
/// element's refusal is stated on its own whichever member it names. The members a READ
/// narrows its result with are already stated on their own wherever they sit
/// (`crate::state`'s enveloped-members rule), so this changes nothing for them.
pub fn refused_in_element(error: RequestError) -> RequestError {
    stated_outside_the_envelope(error)
}

/// The documented value rules one element of a BATCH WRITE carries is held to, stated in the
/// FORM that surface states a clause in.
///
/// Every RULE is the one any value a write carries is held to, stated by the one owner of it
/// ([`check_written_value_as`]) — the nesting depth, the collection ceiling, the numeric
/// domain and the set rules, over the item a put stores and the key a delete addresses alike.
/// What is this surface's own is the FORM, in the one way this service lets a surface differ
/// here: the clause is stated ON ITS OWN, outside the `<N> validation error(s) detected: `
/// envelope, because the value is a member of the `RequestItems` entry that carried it rather
/// than of the request the validator was handed — the rule every refusal about an element of a
/// multi-item request follows ([`refused_in_element`]).
///
/// The clause that INTRODUCES a rejected text names the text behind its separator exactly as
/// the item API's own reads and writes name it, the text of NO characters included: the
/// sentence and its separator are the fixed half of that template and the text the request
/// carried is the variable one ([`not_numeric_message`]). Only the statement surface, which
/// echoes a value as the statement would spell it, ends such a sentence at its fixed half
/// ([`naming_only_a_text_the_request_carried`]).
///
/// THE one owner of that form for this surface, so the item a put stores and the key a delete
/// addresses cannot state one value rule two ways.
pub fn check_batch_written_value(name: &str, value: &AttributeValue) -> Result<(), RequestError> {
    stated_as_a_batch_write_states_it(check_written_value_as(
        name,
        value,
        DuplicateCollectionForm::Bare,
    ))
}

/// The canonicalizing walk a BATCH WRITE's item goes through before it lands, with whatever it
/// refuses stated in the FORM that surface states a clause in.
///
/// The walk states the same value rules [`check_batch_written_value`] holds a value to, so what
/// it refuses is worded through the same owner: the item is canonicalized a second time when the
/// write is applied, and neither pass may word one value rule differently from the admission
/// that preceded it.
pub fn canonicalize_batch_written_item(item: &mut Item) -> Result<(), RequestError> {
    stated_as_a_batch_write_states_it(canonicalize_item_as(item, DuplicateCollectionForm::Bare))
}

/// What a batch write refused, in the one way this surface's form is its own: the clause on its
/// own, outside the counting envelope.
fn stated_as_a_batch_write_states_it(outcome: Result<(), RequestError>) -> Result<(), RequestError> {
    outcome.map_err(refused_in_element)
}

/// One refusal, stated outside the `<N> validation error(s) detected: ` envelope.
///
/// The envelope over an EMPTY clause is exactly the text it puts in front of a clause, so
/// the prefix comes from the one function that writes it ([`validation_message`]) rather than
/// being spelled a second time here. A refusal that carries no envelope is already stated on
/// its own and is left exactly as it came.
fn stated_outside_the_envelope(error: RequestError) -> RequestError {
    match error {
        RequestError::Validation(message) => {
            let envelope = validation_message([String::new()]).unwrap_or_default();
            let clause = message.strip_prefix(&envelope).map(str::to_string);
            RequestError::Validation(clause.unwrap_or(message))
        }
        other => other,
    }
}

/// How a transaction that no item of could be applied is reported: the
/// `TransactionCanceledException` message, which lists the per-action reason codes the
/// `CancellationReasons` member carries in the same order ("Cancellation reason codes
/// and possible error messages" in the `TransactWriteItems` doc).
pub fn transaction_cancelled_message(codes: &[&str]) -> String {
    format!(
        "Transaction cancelled, please refer cancellation reasons for specific reasons [{}]",
        codes.join(", ")
    )
}

/// The `CancellationReason$Code` an action that nothing was wrong with carries: "None
/// - No conditions ... were violated" (the `CancellationReason` doc).
pub const CANCELLATION_CODE_NONE: &str = "None";

/// The `CancellationReason$Code` an action whose condition was not met carries.
pub const CANCELLATION_CODE_CONDITION_FAILED: &str = "ConditionalCheckFailed";

/// The `CancellationReason$Code` an action the transaction refused on its own merits
/// carries: "ValidationError - Code: ValidationError, Message: One or more parameter
/// values were invalid" ("Cancellation reason codes and possible error messages", the
/// `TransactWriteItems` doc). A failure the transaction decides PER ACTION is reported
/// this way rather than as a bare `ValidationException`, which is how a malformed
/// REQUEST — one addressing an item twice, or an entry naming no operation — is
/// refused.
pub const CANCELLATION_CODE_VALIDATION_ERROR: &str = "ValidationError";

/// The `CancellationReason$Code` an action whose own table could not be resolved carries:
/// the element names a resource the service does not hold, which is a failure of that
/// element and not of the request, so the transaction is cancelled with this reason rather
/// than answered a top-level lookup failure ([`cancelled_element_reasons`]).
pub const CANCELLATION_CODE_RESOURCE_NOT_FOUND: &str = "ResourceNotFound";

/// The `CancellationReason$Code` an action whose item ANOTHER transaction is committing
/// carries: "there is an ongoing `TransactWriteItems` operation that conflicts with a
/// concurrent `TransactWriteItems` request. In this case the `TransactWriteItems` operation
/// fails with a `TransactionCanceledException`" (that error's own doc), reported per action
/// as the documented reason code for it ("Cancellation reason codes and possible error
/// messages" in the `TransactWriteItems` doc).
pub const CANCELLATION_CODE_TRANSACTION_CONFLICT: &str = "TransactionConflict";

/// The sentence a write refused for an item a transaction is already committing states,
/// whichever surface refuses it: the per-action cancellation reason of a transaction
/// ([`CANCELLATION_CODE_TRANSACTION_CONFLICT`]) and the message of the
/// `TransactionConflictException` a single-item write earns — "operation was rejected
/// because there is an ongoing transaction for the item" is what that error means, and this
/// is the sentence DynamoDB states it with.
pub const TRANSACTION_ONGOING_MESSAGE: &str = "Transaction is ongoing for the item";

/// The code a statement that would store an item at a key ALREADY HOLDING one reports:
/// a PartiQL `INSERT` is a put that must not replace, so its failure is a duplicate
/// primary key rather than a condition the statement stated.
///
/// It is the code whichever PartiQL surface ran the statement — a slot's
/// `BatchStatementError$Code` in a batch and a `CancellationReason$Code` in a transaction
/// — so the two cannot disagree about what a key collision IS.
pub const DUPLICATE_ITEM_CODE: &str = "DuplicateItem";

/// The sentence that collision is stated with, beside [`DUPLICATE_ITEM_CODE`].
pub const DUPLICATE_ITEM_MESSAGE: &str = "Duplicate primary key exists in table";

/// The clause every refusal of a parameter value in this service opens with, which the
/// documented `ValidationError` cancellation reason also states ("Message: One or more
/// parameter values were invalid").
pub const INVALID_PARAMETER_CLAUSE: &str = "One or more parameter values were invalid";

/// WHICH side decided a key the request carried is no key of the table it addressed.
///
/// A transactional element's key is read against the TABLE it names, so which of the two
/// answers a transaction gives for a bad key follows from WHAT was wrong with it:
///
/// * [`Self::Schema`] — the value is a well-formed attribute value and the table's KEY
///   SCHEMA is what does not admit it: a type the schema does not declare for that
///   attribute, a value past the size limit of the role the schema gives it, an attribute
///   the schema declares no key for, or a key element the member leaves out — a `Key`-shaped
///   member carrying no attribute at all leaving every one of them out, and an `Item`
///   giving no value for one of them.
///   Deciding it needs the table, so it is a refusal OF THAT ELEMENT and the transaction
///   cancels with the documented `ValidationError` reason
///   ([`cancelled_by_element_reasons`]).
/// * [`Self::Request`] — the member the request sent carries a value that is no value of
///   its own type (a number whose text is not a number, an empty key value), which needs no
///   key schema to decide. Deciding it is deciding about the REQUEST, so the whole
///   call is refused with that `ValidationException` and nothing is cancelled.
///
/// The SENTENCE is the same either way — each path words its refusal exactly as the
/// single-item one does — so what this carries is only which answer states it.
#[derive(Debug, Clone)]
pub enum KeyRefusal {
    Schema(RequestError),
    Request(RequestError),
}

impl KeyRefusal {
    /// Whether the element that carried this key is what a transaction cancels for it.
    pub fn cancels(&self) -> bool {
        matches!(self, Self::Schema(_))
    }

    /// The refusal itself, for a surface that words both classes the same way.
    pub fn into_error(self) -> RequestError {
        match self {
            Self::Schema(error) | Self::Request(error) => error,
        }
    }

    /// The sentence this refusal states, whichever side decided it — for a caller whose own
    /// answer follows the WORDING (a surface that states one of those sentences as its own
    /// rule instead).
    pub fn message(&self) -> &str {
        match self {
            Self::Schema(error) | Self::Request(error) => error.message(),
        }
    }
}

impl From<KeyRefusal> for RequestError {
    fn from(refusal: KeyRefusal) -> Self {
        refusal.into_error()
    }
}

/// What a transaction reports when IT refused ONE of its elements while preparing that
/// element against its table: the `TransactionCanceledException` message and the
/// `CancellationReasons`, which name the element at `at` with
/// [`CANCELLATION_CODE_VALIDATION_ERROR`] and `detail`, and every other element of
/// `elements` with [`CANCELLATION_CODE_NONE`] and no message, since nothing was wrong
/// with those ("Cancellation reason codes and possible error messages").
///
/// `detail` is stated VERBATIM — the sentence the same defect earns on the single-item
/// path, whatever that sentence is. The documented reason shows one such sentence
/// ("Message: One or more parameter values were invalid"), which is the clause a refusal
/// of a parameter VALUE opens with and which those sentences already carry
/// ([`INVALID_PARAMETER_CLAUSE`]); a reason is not a second wording, so nothing is added
/// to a sentence that does not. Every transactional operation that prepares elements
/// against a table reaches this, so the documented reason shape has one implementation.
pub fn cancelled_by_element_reasons(
    at: usize,
    elements: usize,
    detail: &str,
) -> (String, Vec<CancellationReason>) {
    cancelled_element_reasons(at, elements, CANCELLATION_CODE_VALIDATION_ERROR, detail)
}

/// The same for a cancellation whose failing element carries a reason code of its own:
/// `code` is the `CancellationReason$Code` the element at `at` reports, beside `detail`,
/// and every other element of `elements` still reports [`CANCELLATION_CODE_NONE`] with no
/// message.
///
/// The message lists the codes in the same order, which is what makes the top-level sentence
/// name the reason the caller then finds in `CancellationReasons`.
pub fn cancelled_element_reasons(
    at: usize,
    elements: usize,
    code: &str,
    detail: &str,
) -> (String, Vec<CancellationReason>) {
    let codes: Vec<&str> = (0..elements)
        .map(|element| {
            if element == at {
                code
            } else {
                CANCELLATION_CODE_NONE
            }
        })
        .collect();
    let reasons: Vec<CancellationReason> = codes
        .iter()
        .enumerate()
        .map(|(element, code)| CancellationReason {
            code: Some((*code).to_string()),
            message: (element == at).then(|| detail.to_string()),
            item: None,
        })
        .collect();
    (transaction_cancelled_message(&codes), reasons)
}

/// What a transactional read or write costs relative to the same single-item one:
/// "Transactional write requests require two write capacity units" and "Transactional
/// read requests require two read capacity units to perform one read per second for
/// items up to 4 KB" ("Read/write capacity mode", Amazon DynamoDB Developer Guide).
pub const TRANSACTIONAL_CAPACITY_FACTOR: f64 = 2.0;

/// What a transactional READ of ONE item of `size` bytes consumes: "transactional read
/// requests require two read capacity units to perform one read per second for items up to
/// 4 KB" ([`TRANSACTIONAL_CAPACITY_FACTOR`] over the read unit a strongly consistent read
/// of that item costs), rounded up per ITEM because each item is read in its own right.
///
/// What the transactional READERS charge, and what a `ClientRequestToken` REPLAY of a
/// completed write transaction is billed: the replay applies nothing and "returns the number
/// of read capacity units consumed in reading the item"
/// (`TransactWriteItems$ClientRequestToken`), so it is charged what reading those items
/// costs and not what writing them cost.
pub fn transactional_read_units(size: i64) -> f64 {
    TRANSACTIONAL_CAPACITY_FACTOR * read_capacity_units(size, true)
}

/// What a transactional WRITE of ONE item of `size` bytes consumes: "transactional write
/// requests require two write capacity units to perform one write per second for items up to
/// 1 KB" ([`TRANSACTIONAL_CAPACITY_FACTOR`] over what a single-item write of that item
/// costs).
///
/// What the transactional write surfaces measure ONE action's draw with before anything has
/// landed, which is the bound their admission is settled against
/// ([`Table::write_admits`]): the figure a request is BILLED is read back out of the stored
/// tables once the writes have landed (`crate::state::charge_reported_ledger`), so what is
/// available beforehand is the cost of the items the request carries.
pub fn transactional_write_units(size: i64) -> f64 {
    TRANSACTIONAL_CAPACITY_FACTOR * write_capacity_units(size)
}

/// The per-partition-key figures of one transactional write, gathered from its actions:
/// one entry per (table, partition key value) pair the transaction writes, carrying the
/// LARGEST of the draws aimed at that pair.
///
/// What the per-partition-key ADMISSION of a transaction is settled against
/// ([`Table::key_write_admits`]), for the reason the table's own admission is settled
/// against the largest single draw aimed at it ([`Table::write_admits`]): nothing has
/// landed yet, so what is available beforehand is the cost of the items the request
/// carries, and the whole draw at that key is never less than the largest of them.
///
/// Shared by both transactional write surfaces, because to the storage layer they are one
/// write path.
pub fn transactional_key_draws(
    actions: impl IntoIterator<Item = (String, AttributeValueKey, f64)>,
) -> Vec<(String, AttributeValueKey, f64)> {
    gathered_key_units(actions, f64::max)
}

/// The same figures as [`transactional_key_draws`], SUMMED rather than maximised: what
/// each (table, partition key value) pair of a transaction actually consumed once its
/// writes have landed, which is what that pair's budget is charged
/// ([`Table::charge_key_write_capacity`]).
pub fn transactional_key_charges(
    applied: impl IntoIterator<Item = (String, AttributeValueKey, f64)>,
) -> Vec<(String, AttributeValueKey, f64)> {
    gathered_key_units(applied, |carried, units| carried + units)
}

/// The two gatherings above, over how a pair's entries are COMBINED: one entry per
/// (table, partition key value) pair, in a stable order, so a transaction's keys are
/// admitted and charged in the same order whatever order its actions were written in.
fn gathered_key_units(
    units: impl IntoIterator<Item = (String, AttributeValueKey, f64)>,
    combine: impl Fn(f64, f64) -> f64,
) -> Vec<(String, AttributeValueKey, f64)> {
    let mut gathered: BTreeMap<(String, AttributeValueKey), f64> = BTreeMap::new();
    for (table, partition, draw) in units {
        gathered
            .entry((table, partition))
            .and_modify(|carried| *carried = combine(*carried, draw))
            .or_insert(draw);
    }
    gathered
        .into_iter()
        .map(|((table, partition), units)| (table, partition, units))
        .collect()
}

/// How long a `ClientRequestToken` keeps a completed transaction idempotent: "A client
/// request token is valid for 10 minutes after the first request that uses it is
/// completed. After 10 minutes, any request with the same client token is treated as a
/// new request" (`TransactWriteItems$ClientRequestToken`).
pub const TRANSACTION_IDEMPOTENCY_WINDOW: Duration = Duration::from_secs(10 * 60);

/// How a repeat of a `ClientRequestToken` carrying different actions is refused.
///
/// The modelled error says what happened — "DynamoDB rejected the request because you
/// retried a request with a different payload but with an idempotent token that was
/// already used" (`IdempotentParameterMismatchException`) — and the TRANSACTIONAL
/// operations state it in the one fixed sentence below, which names the token's window and
/// nothing of the request that was sent. Shared by both of them, because to them it is one
/// refusal; the bulk-operation surface words the same modelled error its own way
/// ([`super::BULK_OPERATION_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]), so each surface's
/// sentence is stated where that surface's rules live.
pub const IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE: &str =
    "Specified idempotent token was used with different request parameters within the idempotency \
     window";

/// How many `ClientRequestToken`s this emulator remembers at once.
///
/// The token is caller-chosen, so the number of DISTINCT tokens one client can present
/// inside [`TRANSACTION_IDEMPOTENCY_WINDOW`] is caller-chosen too; like every other
/// growth site in this store ([`MAX_STORE_SIZE_BYTES`], [`MAX_REGIONS`]) it is budgeted,
/// so what the store retains is not a function of what a caller sends. This emulator
/// CHOOSES 1024: far more than a client retrying a
/// handful of transactions needs, and bounded. Each record is a constant size — a
/// digest of the actions, not the actions ([`action_fingerprint`]) — plus the capacity
/// figures of at most one transaction, and the OLDEST record is dropped once the
/// ceiling is reached ([`ComAmazonawsDynamodbDynamodb20120810State::record_transaction`]).
pub const MAX_RECORDED_TRANSACTIONS: usize = 1024;

/// The fingerprint a `ClientRequestToken`'s actions are remembered by: the SHA-256 of
/// their canonical encoding, so what the store retains per token is a constant 32 bytes
/// however large the transaction was, and two calls' actions still compare equal
/// exactly when their canonical encodings do.
pub fn action_fingerprint(canonical: &str) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(canonical.as_bytes()))
}

/// What an omitted `Return*` member stands for: the value the service defaults it to —
/// "If set to NONE (the default), no statistics are returned"
/// (`TransactWriteItems$ReturnItemCollectionMetrics`), and `NONE` is likewise the
/// `ReturnConsumedCapacity` level that reports nothing ("NONE - No ConsumedCapacity
/// details are included in the response"). A request that omits the member and one that
/// spells that value therefore ask for the same response.
const DEFAULT_REPORTING_LEVEL: &str = "NONE";

/// How the REPORTING options of a request are encoded into the fingerprint its
/// `ClientRequestToken` is remembered by, in the order the caller lists them.
///
/// A token stands for the whole request it was first used with — it is refused when
/// "you retried a request with a different payload but with an idempotent token that
/// was already used" (`IdempotentParameterMismatchException`) — so every member of that
/// payload is part of the fingerprint, the ones choosing what the response reports
/// included: a retry under the same token that asks for a different level of
/// `ReturnConsumedCapacity`, or that turns `ReturnItemCollectionMetrics` on, is a
/// different request and earns [`IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`] rather than a
/// replay. An omitted member encodes as the value it defaults to
/// ([`DEFAULT_REPORTING_LEVEL`]), so leaving it out and spelling that value are one
/// request.
pub fn canonical_reporting_options(stated: &[Option<&str>]) -> String {
    let mut text = String::new();
    for option in stated {
        text.push_str(option.unwrap_or(DEFAULT_REPORTING_LEVEL));
        text.push('|');
    }
    text
}

/// A transaction that has already been applied under a `ClientRequestToken`.
///
/// "Providing a ClientRequestToken makes the call to TransactWriteItems idempotent,
/// meaning that multiple identical calls have the same effect as one single call"
/// (`TransactWriteItems$ClientRequestToken`): a repeat inside
/// [`TRANSACTION_IDEMPOTENCY_WINDOW`] applies NOTHING and answers what the first call
/// answered, and a repeat of the token with different actions is the documented
/// `IdempotentParameterMismatchException` — which is what [`Self::actions`], the
/// fingerprint of the actions the first call carried, is compared against.
#[derive(Debug, Clone)]
pub struct CompletedTransaction {
    /// The fingerprint of the actions the first call under this token carried
    /// ([`action_fingerprint`] over [`canonical_item_text`]), which is a constant size
    /// whatever the transaction carried.
    pub actions: String,
    /// When that call completed: the idempotency window is measured from here.
    pub completed_at: SystemTime,
    /// The capacity and item-collection figures that call reported, so a repeat is
    /// answered from what the transaction DID rather than re-applied.
    pub ledger: WriteLedger,
    /// What a REPLAY of this token is billed, totalled per table: the transactional READ of
    /// each item the transaction addressed ([`transactional_read_units`]).
    ///
    /// A replay applies nothing, so what it costs is not what the committing call cost:
    /// "the initial TransactWriteItems call returns the amount of write capacity units
    /// consumed in making the changes. Subsequent TransactWriteItems calls with the same
    /// client token return the number of read capacity units consumed in reading the item"
    /// (`TransactWriteItems$ClientRequestToken`) — two figures over the same items, one per
    /// direction, which is why the read one is settled by the call that COMMITS (where the
    /// items are in hand) and kept beside the write one.
    pub replayed: ReadLedger,
}

/// The capacity and item-collection figures a multi-item WRITE reports, totalled per
/// table.
///
/// `BatchWriteItem` and `TransactWriteItems` both report "the capacity units consumed
/// by the entire operation" as one `ConsumedCapacity` per table and item-collection
/// metrics as a list per table, so both accumulate into this as each item lands and
/// project it once at the end.
#[derive(Debug, Clone, Default)]
pub struct WriteLedger {
    capacity: BTreeMap<String, WriteCapacity>,
    metrics: BTreeMap<String, Vec<ItemCollectionMetrics>>,
}

impl WriteLedger {
    /// Add what one item write consumed on `table`.
    pub fn record(&mut self, table: &str, capacity: &WriteCapacity) {
        let total = self.capacity.entry(table.to_string()).or_default();
        total.table += capacity.table;
        for (index, units) in &capacity.local_secondary_indexes {
            *total
                .local_secondary_indexes
                .entry(index.clone())
                .or_default() += units;
        }
        for (index, units) in &capacity.global_secondary_indexes {
            *total
                .global_secondary_indexes
                .entry(index.clone())
                .or_default() += units;
        }
    }

    /// Add the item collection one item write landed in, when the table has one.
    ///
    /// ONE ENTRY PER COLLECTION, however many of the call's writes landed in it: the
    /// member is "a list of tables that were processed by `TransactWriteItems` and, for
    /// each table, information about any item collections that were affected by individual
    /// `UpdateItem`, `PutItem`, or `DeleteItem` operations"
    /// (`TransactWriteItemsOutput$ItemCollectionMetrics`), and what one entry reports is
    /// that collection — its `ItemCollectionKey`, "the partition key value of the item
    /// collection", and the "estimate of item collection size, in gigabytes ... for the
    /// table and all its local secondary indexes" (`ItemCollectionMetrics`). Those are
    /// facts of the COLLECTION rather than of the write that reached it, so a collection two
    /// of the call's writes landed in is one entry and not two — which is what lets a client
    /// summing `SizeEstimateRangeGB` across the entries watch its item collections against
    /// the documented 10 GB limit.
    ///
    /// The newest reading WINS: the figures are read off the stored table after each write
    /// lands, so the last one taken for a collection is the one that accounts for every
    /// write of this call that reached it. The order entries are reported in follows the
    /// first write into each collection.
    pub fn record_metrics(&mut self, table: &str, metrics: Option<ItemCollectionMetrics>) {
        let Some(metrics) = metrics else {
            return;
        };
        let reported = self.metrics.entry(table.to_string()).or_default();
        match reported
            .iter()
            .position(|held| same_collection(held, &metrics))
        {
            Some(position) => reported[position] = metrics,
            None => reported.push(metrics),
        }
    }

    /// Scale the TABLE's own figure by `factor` — what a TRANSACTIONAL write consumes
    /// relative to the same single-item write ([`TRANSACTIONAL_CAPACITY_FACTOR`]).
    ///
    /// The factor is the cost of the ITEM write: "transactional write requests require two
    /// write capacity units to perform one write per second for items up to 1 KB" ("Read/write
    /// capacity mode", Amazon DynamoDB Developer Guide) — a statement about the item, so the
    /// secondary-index entries the same write projects are charged what one write of them
    /// costs and are left as they were recorded. It is the same half of the breakdown the
    /// factor is applied to when a transactional write is REFUSED
    /// ([`crate::state::charge_refused_transactional_write`]).
    pub fn scale_table_units(&mut self, factor: f64) {
        for capacity in self.capacity.values_mut() {
            capacity.table *= factor;
        }
    }

    /// What this ledger holds, table by table: the figures the operation reports as its
    /// `ConsumedCapacity`, itemised the way that member itemises them.
    ///
    /// They are also the figures the operation COUNTS into the table's consumption series
    /// ([`crate::state::charge_reported_ledger`]), so what a client reads out of CloudWatch
    /// and what the response named cannot differ.
    pub fn itemised(&self) -> impl Iterator<Item = (&str, &WriteCapacity)> {
        self.capacity
            .iter()
            .map(|(table, capacity)| (table.as_str(), capacity))
    }

    /// The `ConsumedCapacity` list the operation reports, one entry per table it wrote
    /// to, or `None` when the request asked for no capacity detail.
    ///
    /// `kind` is the capacity the operation BILLS these figures as
    /// ([`crate::state::CapacityKind`]): the write it performed, or the read a
    /// `ClientRequestToken` replay bills instead of re-applying the transaction.
    pub fn consumed_capacity(
        &self,
        requested: Option<&str>,
        kind: CapacityKind,
        report: KindReport,
    ) -> Option<Vec<ConsumedCapacity>> {
        let reported: Vec<ConsumedCapacity> = self
            .capacity
            .iter()
            .filter_map(|(table, capacity)| {
                consumed_write_capacity(requested, table, capacity, kind, report)
            })
            .collect();
        (!reported.is_empty()).then_some(reported)
    }

    /// The `ItemCollectionMetrics` map the operation reports, or `None` when no write
    /// landed in a table that has an item collection to report.
    pub fn item_collection_metrics(&self) -> Option<HashMap<String, Vec<ItemCollectionMetrics>>> {
        (!self.metrics.is_empty()).then(|| {
            self.metrics
                .iter()
                .map(|(table, metrics)| (table.clone(), metrics.clone()))
                .collect()
        })
    }
}

/// Whether two `ItemCollectionMetrics` are about the SAME item collection: the collection
/// a write landed in is identified by its `ItemCollectionKey`, "the partition key value of
/// the item collection ... the same as the partition key value of the item"
/// (`ItemCollectionMetrics$ItemCollectionKey`), so that key — and nothing of the size
/// estimate beside it — is what one entry stands for.
///
/// A table with no local secondary index reports no metrics at all, so both keys are
/// present wherever this is asked; an entry that carries none still names one collection,
/// which is why two keyless entries are the same one.
fn same_collection(held: &ItemCollectionMetrics, reported: &ItemCollectionMetrics) -> bool {
    match (&held.item_collection_key, &reported.item_collection_key) {
        (Some(held), Some(reported)) => same_item(held, reported),
        (None, None) => true,
        _ => false,
    }
}

/// The capacity a multi-item READ reports, totalled per table, for the same reason
/// [`WriteLedger`] exists: `BatchGetItem` and `TransactGetItems` both report one
/// `ConsumedCapacity` per table.
#[derive(Debug, Clone, Default)]
pub struct ReadLedger {
    units: BTreeMap<String, f64>,
}

impl ReadLedger {
    /// Add what one read consumed on `table`.
    pub fn record(&mut self, table: &str, units: f64) {
        *self.units.entry(table.to_string()).or_default() += units;
    }

    /// What this ledger holds, table by table — the read counterpart of
    /// [`WriteLedger::itemised`], for the counting of those units into each table's own
    /// consumption series ([`crate::state::charge_reported_read_ledger`]).
    pub fn itemised(&self) -> impl Iterator<Item = (&str, f64)> {
        self.units
            .iter()
            .map(|(table, units)| (table.as_str(), *units))
    }

    /// The `ConsumedCapacity` list the operation reports, one entry per table it read.
    pub fn consumed_capacity(
        &self,
        requested: Option<&str>,
        report: KindReport,
    ) -> Option<Vec<ConsumedCapacity>> {
        let reported: Vec<ConsumedCapacity> = self
            .units
            .iter()
            .filter_map(|(table, units)| consumed_capacity(requested, table, *units, report))
            .collect();
        (!reported.is_empty()).then_some(reported)
    }
}

/// `item`, encoded so that two requests carrying the same item encode identically
/// whatever order their JSON maps — or their set members — arrived in: attribute names
/// in order, every value tagged by its type, sets sorted by their encoded members.
///
/// This is what makes a repeated `ClientRequestToken` comparable
/// ([`CompletedTransaction::actions`]); it is never reported to a caller.
///
/// The walk is ITERATIVE over an explicit stack, like [`attribute_value_size`] and
/// [`canonicalize_attribute_value`] and for the same reason: nesting in a request is
/// chosen by the caller, so recursing on it would make stack use a function of the
/// request.
pub fn canonical_item_text(item: &Item) -> String {
    let mut text = String::new();
    let mut work: Vec<CanonicalStep<'_>> = Vec::new();
    push_attributes(item, &mut work);
    while let Some(step) = work.pop() {
        match step {
            // The closing delimiter of a collection whose members are already on the
            // stack above it, so it is emitted after the last of them.
            CanonicalStep::Literal(literal) => text.push_str(literal),
            CanonicalStep::Named(name, value) => {
                text.push_str(&format!("{}={};", name.len(), name));
                work.push(CanonicalStep::Value(value));
            }
            CanonicalStep::Value(value) => match value {
                AttributeValue::S(string) => {
                    text.push_str(&format!("S{}:{string};", string.len()));
                }
                AttributeValue::N(number) => text.push_str(&format!("N:{number};")),
                AttributeValue::B(bytes) => {
                    text.push_str(&format!("B:{};", hex::encode(bytes)));
                }
                AttributeValue::Ss(members) => {
                    append_canonical_set('S', members.clone(), &mut text);
                }
                AttributeValue::Ns(members) => {
                    append_canonical_set('N', members.clone(), &mut text);
                }
                AttributeValue::Bs(members) => {
                    append_canonical_set('B', members.iter().map(hex::encode).collect(), &mut text);
                }
                AttributeValue::Null(is_null) => text.push_str(&format!("NULL:{is_null};")),
                AttributeValue::Bool(flag) => text.push_str(&format!("BOOL:{flag};")),
                AttributeValue::L(members) => {
                    text.push_str("L[");
                    work.push(CanonicalStep::Literal("];"));
                    for member in members.iter().rev() {
                        work.push(CanonicalStep::Value(member));
                    }
                }
                AttributeValue::M(map) => {
                    text.push_str("M[");
                    work.push(CanonicalStep::Literal("];"));
                    push_attributes(map, &mut work);
                }
            },
        }
    }
    text
}

/// One step of the canonical walk above: a value to encode, one attribute's name and
/// value, or a literal already decided (a collection's closing delimiter).
enum CanonicalStep<'v> {
    Literal(&'static str),
    Named(&'v str, &'v AttributeValue),
    Value(&'v AttributeValue),
}

/// Push every attribute of `item` so that they POP in name order: the canonical form
/// is the same whatever order the request's JSON map arrived in.
fn push_attributes<'v>(item: &'v Item, work: &mut Vec<CanonicalStep<'v>>) {
    for (name, value) in item.iter().collect::<BTreeMap<_, _>>().into_iter().rev() {
        work.push(CanonicalStep::Named(name, value));
    }
}

/// One set, appended with its members in order: a set is unordered, so two requests
/// that sent the same members in different orders encode identically.
fn append_canonical_set(tag: char, mut members: Vec<String>, text: &mut String) {
    members.sort();
    text.push_str(&format!("{tag}[{}];", members.join(",")));
}
