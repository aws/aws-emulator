// SPDX-License-Identifier: CC0-1.0

//! The violations of ONE request that the framework's validating walk does not report, read
//! off the request body.
//!
//! That walk finds every bound the model declares — a `@length`, a `@range`, an enumerated
//! member's value set, an absent `@required` member — and hands them to
//! [`super::EmulatedService::override_refusal`] as violations, which that seam words as one
//! clause per violated member inside the `<N> validation error(s) detected: ` envelope. A
//! request can break a constraint that walk never reports in two ways, and a refusal that
//! reported only what the walk found would state one clause where AWS states several, with
//! a count a client reads violations off that is short:
//!
//! 1. the constraint is one the model does NOT declare, so no walk could find it — the
//!    first half below, which reads the request and words the clause AWS states for it;
//! 2. the constraint IS declared, but the walk never ran: the framework deserializes the
//!    body before it walks the built input, and a member the input requires and the body
//!    omits stops the first step — the second half below, which reads those bounds off the
//!    generated input SCHEMA and states the clauses that walk would have.
//!
//! Both halves read the request BODY, because that is all either is about — no stored state
//! decides any of them — and this is the one layer that has the body in hand before the
//! operation runs ([`super::OperationScopedClauseForm`]).
//!
//! A clause of the FIRST half keeps the wording AWS states for it rather than the form the
//! served operation states the WALK's clauses in (`super`'s "Which form a constraint
//! clause takes"): the walk is not what found it, so there is no declared bound to render
//! from — exactly as an enumerated member's value set and an absent member keep the
//! reader's own rendering whichever operation was served. A violation of the SECOND half is
//! the walk's own, so it is handed to that renderer and takes the served operation's form
//! like any other.

use serde_json::Value;

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema_server::constraints::{EnumTrait, LengthTrait, Violation, ViolationKind};
use smithy_server_runtime::{DeserializableStruct, ServerHttpProtocol};

/// The transactional WRITE: the operation whose elements must each state one of a set of
/// members the model leaves all four optional.
const TRANSACT_WRITE_ITEMS: &str = "TransactWriteItems";

/// The list member that carries those elements on either transaction operation, as the
/// request spells it on the wire.
const TRANSACT_ITEMS_MEMBER: &str = "TransactItems";

/// The four members one element may state, as the model spells them
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TransactWriteItem")`).
const TRANSACT_ITEM_ACTIONS: [&str; 4] = ["ConditionCheck", "Put", "Delete", "Update"];

/// The member a table NAME arrives in, as the model spells it on the wire.
const TABLE_NAME_MEMBER: &str = "TableName";

/// The batched WRITE, and the member it carries its per-table request lists in, as the model
/// spells it on the wire.
const BATCH_WRITE_ITEM: &str = "BatchWriteItem";
const REQUEST_ITEMS_MEMBER: &str = "RequestItems";

/// The batched READ, which carries its per-table key lists under that same member and whose
/// keys are held to the same form, and the member one of those entries carries its keys in —
/// read from the one place this service spells it (`crate::state::KEYS_WIRE_MEMBER`).
const BATCH_GET_ITEM: &str = "BatchGetItem";
const BATCH_GET_KEYS_MEMBER: &str = crate::state::KEYS_WIRE_MEMBER;

/// The clause a batched call that asks ONE of its tables for nothing earns, read off `req`'s
/// body — or `None` for every other request.
///
/// `None` too for any other operation, for a body that is no document and for a map whose
/// every entry asks for something: this answers for ONE fact of ONE member.
///
/// It is read HERE, off the body, because the clause it states is the WHOLE refusal of such a
/// request: a list a request states no write in — or no key — asks that table for nothing, and
/// the refusal states that and nothing of any other member the same request got wrong — which
/// is a precedence no handler can answer for, because the validating walk refuses the request
/// before the handler that applies this bound could read it. A request whose ONLY defect is
/// such a list never reaches that walk's refusal at all, and is answered by the handler's own
/// clause about the map (`crate::state::batch_write_requests_outside_bound`).
///
/// The batched READ's clause names an ENTRY — the bound it broke is declared on a list NESTED
/// inside that entry's own structure — and the entry named is the first one the body states,
/// which is the order a caller wrote them in. The batched WRITE's is a constraint of the MAP
/// itself, so it names no entry and quotes the whole submitted map
/// (`crate::state::batch_write_request_value_bound_clause`).
pub fn empty_request_items_list_clause(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<String> {
    if operation != BATCH_WRITE_ITEM && operation != BATCH_GET_ITEM {
        return None;
    }
    let body = req.body().bytes()?;
    let document = super::request_body_document::document(body)?;
    let entries = document.get(REQUEST_ITEMS_MEMBER)?.as_object()?;
    if operation == BATCH_GET_ITEM {
        // The batched READ holds its keys inside the per-table structure, under the member
        // that carries them.
        return entries
            .iter()
            .find(|(_, asked)| {
                asked
                    .get(BATCH_GET_KEYS_MEMBER)
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty)
            })
            .map(|(key, _)| crate::state::empty_batch_get_keys_clause(key));
    }
    // The batched WRITE's bound is declared on its map's VALUE shape, so the clause names the
    // MAP and quotes it, whichever of its lists carried no write
    // (`crate::state::batch_write_request_value_bound_clause`). The map is quoted in the
    // rendering every clause about that member carries, read back through the framework's own
    // deserializer for this input — so this layer cannot disagree with the handler that renders
    // the same map — and a body no input can be read from has no map to render, which states
    // the member and the requirement set alone.
    entries
        .values()
        .any(|requests| requests.as_array().is_some_and(Vec::is_empty))
        .then(|| {
            let quoted = decoded::<crate::ops::types::BatchWriteItemInput>(
                protocol,
                req,
                crate::ops::types::BATCH_WRITE_ITEM_INPUT_SCHEMA,
            )
            .map(|input| crate::state::rendered_batch_write_request_items(&input.request_items));
            crate::state::batch_write_request_value_bound_clause(quoted.as_deref())
        })
}

/// The clauses the `TableName` of a request that NAMES the table it creates earns, read off
/// `req`'s body.
///
/// Empty for an operation that does not hold the member to the table-name form
/// (`super::TABLE_NAME_FORM_OPERATIONS`), for a request that carries no name, and for a
/// name that takes the form. The clauses are read HERE, off the body, because they answer
/// for a refusal the validating WALK may have raised about ANY member: that walk reports
/// the bound the model declares on a member that admits a table's ARN as well as its name,
/// which is wider than the form a NAME takes, and the clauses a caller reads are this
/// form's — so the whole refusal is stated from the name, and the handler's own check words
/// the identical clauses for the request that reaches it
/// (`crate::state::table_name_form_clauses`).
pub fn table_name_form_clauses(operation: &str, req: &RtRequest) -> Vec<String> {
    if !super::holds_table_name_to_its_form(operation) {
        return Vec::new();
    }
    let Some(body) = req.body().bytes() else {
        return Vec::new();
    };
    let Some(document) = super::request_body_document::document(body) else {
        return Vec::new();
    };
    let Some(name) = document.get(TABLE_NAME_MEMBER).and_then(Value::as_str) else {
        // A member the request does not carry is the absent member this service's own
        // parameter check states, which is a different refusal.
        return Vec::new();
    };
    crate::state::table_name_form_clauses(crate::state::TABLE_NAME_MEMBER_PATH, name)
}

/// The clauses this service's own reading of `req` found for the operation it is being
/// served as, in the order the input declares the members they are about — so they join
/// the walk's clauses in the one order the refusal states its members in.
///
/// Empty for every request that violates none of them, which is every request of every
/// operation that has no such constraint.
///
/// `protocol` is the wire protocol the request arrived in, for the one clause that quotes a
/// refused member as the service's request validator renders it: the value is read back
/// through the framework's OWN deserializer for the served input, so this layer cannot
/// disagree with the handler that renders the same member.
pub fn service_checked_clauses(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<String> {
    if operation != TRANSACT_WRITE_ITEMS
        && operation != BATCH_WRITE_ITEM
        && operation != BATCH_GET_ITEM
    {
        return Vec::new();
    }
    let Some(body) = req.body().bytes() else {
        return Vec::new();
    };
    let Some(document) = super::request_body_document::document(body) else {
        return Vec::new();
    };
    if operation == BATCH_WRITE_ITEM || operation == BATCH_GET_ITEM {
        return request_items_key_clauses(operation, protocol, req, &document);
    }
    transact_items_clauses(&document)
}

/// The clause a batched call earns for a `RequestItems` KEY that names no table at all,
/// read off the body.
///
/// A map's KEY is a path segment to the validating walk rather than a constrained leaf, so
/// that walk reports nothing about it — and the key's own form is what tells a caller its map
/// addresses nothing. It is read HERE so the clause joins the clauses of the other members
/// the same request broke: a request whose ONLY defect is such a key never reaches that walk's
/// refusal and is answered by the HANDLER's own check of it
/// (`crate::state::batch_table_key`), which quotes the map in the same rendering.
///
/// ONE clause however many keys name no table: the clause names the MAP member, which is
/// violated once — the path it is reported under names no key.
///
/// A key OUTSIDE the bound the key SHAPE declares is a different fact, reported against the
/// ENTRY rather than against the map (`crate::state::batch_table_key`): the clause here is
/// about the FORM a key the shape admits must take, so a key the shape itself turns down is
/// left to the handler's own reading of that bound.
fn request_items_key_clauses(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    document: &Value,
) -> Vec<String> {
    let Some(entries) = document.get(REQUEST_ITEMS_MEMBER).and_then(Value::as_object) else {
        // No map at all is the parameter this operation requires itself carrying nothing,
        // which is a refusal of its own, and a member that is not a map does not decode into
        // the operation's input.
        return Vec::new();
    };
    if entries
        .keys()
        .all(|key| crate::state::names_a_table(key) || crate::state::key_outside_its_bound(key))
    {
        return Vec::new();
    }
    // The map as the clause quotes it: the rendering each batched operation's own recorded
    // refusals state that member in for a refusal of its KEYS — the DESERIALIZED REQUEST MODEL
    // for the batched WRITE (`crate::state::rendered_batch_write_request_items`) and the JSON
    // the request carried for the batched READ
    // (`crate::state::rendered_batch_get_request_items`) — over the map read back through the
    // framework's own deserializer for that input, so this layer cannot disagree with the
    // handler that renders the same key. A body no input can be read from has no map to
    // render, and the clause then states the member and the requirement alone.
    let quoted = if operation == BATCH_GET_ITEM {
        decoded::<crate::ops::types::BatchGetItemInput>(
            protocol,
            req,
            crate::ops::types::BATCH_GET_ITEM_INPUT_SCHEMA,
        )
        .map(|input| crate::state::rendered_batch_get_request_items(&input.request_items))
    } else {
        decoded::<crate::ops::types::BatchWriteItemInput>(
            protocol,
            req,
            crate::ops::types::BATCH_WRITE_ITEM_INPUT_SCHEMA,
        )
        .map(|input| crate::state::rendered_batch_write_request_items(&input.request_items))
    };
    vec![crate::state::batch_table_key_clause(quoted.as_deref())]
}

/// The clause a `TransactWriteItems` body earns when one of its elements states none of
/// the four actions.
///
/// ONE clause however many elements state none: the clause names the LIST member, which
/// is violated once — the path AWS reports it under names no element position.
///
/// Only the element that states NONE of them is read here. An element that states SEVERAL
/// states no single action either, and that one is refused by the handler, which has the
/// decoded actions in hand and words it as that defect
/// (`crate::state::several_transact_actions`, reached from `Requested::of`): it is not read
/// off the body, because a body carrying it reaches the handler — nothing the validating
/// walk finds can mask it.
fn transact_items_clauses(document: &Value) -> Vec<String> {
    let Some(elements) = document.get(TRANSACT_ITEMS_MEMBER).and_then(Value::as_array) else {
        // No list at all is the absent `@required` member the walk reports, and a member
        // that is not a list does not decode into the operation's input at all.
        return Vec::new();
    };
    let states_no_action = elements.iter().any(|element| {
        element.as_object().is_some_and(|members| {
            TRANSACT_ITEM_ACTIONS
                .iter()
                .all(|action| members.get(*action).is_none_or(Value::is_null))
        })
    });
    if states_no_action {
        return vec![crate::state::transact_item_states_no_action_clause()];
    }
    Vec::new()
}

/// The member that COMBINES the entries of a legacy condition map, as the model spells it on
/// the wire.
const CONDITIONAL_OPERATOR_MEMBER: &str = "ConditionalOperator";

/// Which map each operation that carries that member combines the entries OF, as the model
/// spells both on the wire: the condition map a single-item WRITE states its intent through,
/// and the filter map each paged READ narrows its result with.
///
/// It is the pairing the handlers themselves read the member against
/// (`crate::ops::query`, `crate::state::ReadFilter::resolve`,
/// `crate::state::check_write_condition`), restated here because the refusal this seam answers
/// is raised BEFORE any handler runs.
const CONDITIONAL_OPERATOR_COMPANIONS: &[(&str, &str)] = &[
    ("DeleteItem", "Expected"),
    ("PutItem", "Expected"),
    ("UpdateItem", "Expected"),
    ("Query", "QueryFilter"),
    ("Scan", "ScanFilter"),
];

/// The number of entries in the map the served request sent the legacy COMBINING member to
/// combine, or `None` for a request that sent no such member (and for an operation that
/// carries none).
///
/// It is read HERE, off the body, because the member says how the map beside it is READ, and
/// both the refusal such a request earns and the FORM that refusal takes follow what the map
/// holds rather than which operation carried it ([`super::validation_envelope`] and
/// [`super::EnumClauses::form`] read it back): a request that states how to combine fewer
/// conditions than the member combines has asked for nothing the service can do with the map.
/// The handler that reaches the same verdict words its sentence from the same selector
/// (`crate::state::conditional_operator_companion_clause`); what is read here only fixes WHEN
/// it is reached.
pub fn conditional_operator_companion_entries(operation: &str, req: &RtRequest) -> Option<usize> {
    let (_, companion) = CONDITIONAL_OPERATOR_COMPANIONS
        .iter()
        .find(|(named, _)| *named == operation)?;
    let body = req.body().bytes()?;
    let document = super::request_body_document::document(body)?;
    // A member the body states as `null` states no value for it, exactly as one it leaves out
    // does, so neither asks for anything to be combined.
    if document
        .get(CONDITIONAL_OPERATOR_MEMBER)
        .is_none_or(Value::is_null)
    {
        return None;
    }
    Some(
        document
            .get(*companion)
            .and_then(Value::as_object)
            .map_or(0, serde_json::Map::len),
    )
}

// =============================================================================
// A CAPPED LIST PAST ITS MAXIMUM//
// A list member carrying more elements than the model admits is a violation the validating
// WALK reports, so the request is refused before the handler that has the decoded list in
// hand runs. The recorded refusal of ONE such member quotes the rejected collection back:
// `Value '[ParameterizedStatement(statement=…, …)]' at 'transactStatements' …`, the PartiQL
// transaction's statement list — the same object rendering a refused `BatchWriteItem`
// request map is quoted in, under the path the request validator reports. The walk hands
// [`super::EmulatedService::override_refusal`] its own summary of the collection
// (`<n> items`) rather than the collection, so there is nothing there to render from.
//
// That list is therefore read HERE, where the request still is: decoded by the
// framework's OWN deserializer for the served operation's input — the same protocol, the
// same input schema and the same generated reader the dispatch that follows uses, so this
// layer cannot disagree with it — and rendered by the renderer this crate states that form
// with (`crate::state::rendered_parameterized_statements` and, for the action list of
// either transactional surface, `crate::state::rendered_transact_write_items` /
// `crate::state::rendered_transact_get_items`). The BOUND is read off the same
// generated input schema the walk reads it off, never off a second transcription of the
// model.
//
// Every list of STRUCTURES this service caps is read here: the PartiQL transaction's
// statements and the action list of either transactional surface, whose recorded refusals
// all quote the rejected collection back in that object rendering.
//
// It is the MAXIMUM alone. The other end of the same bound — the EMPTY list, where there is
// no element to quote — and every other capped collection of this service, `RequestItems`
// and the `Keys` list nested under one of its entries, is refused by naming the member and
// the bound it broke with nothing of the request echoed, in the clause form the served
// operation states its own input's bounds in
// (`tests/all/transact_items_cap_refusal.rs`,
// `tests/all/capped_list_refusal_forms.rs` stand the two forms side by side, and
// `tests/all/collection_cap_constraint_reports.rs` pins both ends of the bound).
// =============================================================================

/// The PartiQL transaction, whose own statement list is quoted back that way.
const EXECUTE_TRANSACTION: &str = "ExecuteTransaction";

/// The list member of `ExecuteTransaction`, as the model spells it on the wire.
const TRANSACT_STATEMENTS_MEMBER: &str = "TransactStatements";

/// The transactional READ, whose own action list is quoted back the same way its write
/// sibling's is.
const TRANSACT_GET_ITEMS: &str = "TransactGetItems";

/// The clause one capped list earns, beside the member path the walk reports that list
/// under — so the refusal substitutes it for the walk's own clause about THAT member and
/// leaves every other clause of the same refusal alone.
#[derive(Debug, Clone)]
pub struct CappedListClause {
    /// The member path the validating walk reports the violated list under.
    pub path: &'static str,
    /// The clause this service words for it, with the rejected list rendered from the
    /// request.
    pub clause: String,
}

/// The clause the served operation's capped list earns for carrying more elements than the
/// model admits, with the rejected list rendered from the request itself.
///
/// `None` for an operation whose capped list is not quoted back, for a body no input can be
/// read from, and for a list inside its declared bound, including an empty one, which keeps
/// the walk's clause.
///
/// One rule over every list it answers for: the collection the request sent, rendered in the
/// object form this service's request validator states a refused structure value in, beside
/// the bound that member declares. The member path, the rendering and the bound are all the
/// list's own, so one list differs from the next in its schema, its member and its renderer
/// and in nothing else.
pub fn capped_list_clause(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<CappedListClause> {
    match operation {
        EXECUTE_TRANSACTION => quoted_capped_list(
            protocol,
            req,
            crate::ops::types::EXECUTE_TRANSACTION_INPUT_SCHEMA,
            TRANSACT_STATEMENTS_MEMBER,
            crate::state::TRANSACT_STATEMENTS_MEMBER_PATH,
            |input: &crate::ops::types::ExecuteTransactionInput| &input.transact_statements,
            crate::state::rendered_parameterized_statements,
        ),
        TRANSACT_WRITE_ITEMS => quoted_capped_list(
            protocol,
            req,
            crate::ops::types::TRANSACT_WRITE_ITEMS_INPUT_SCHEMA,
            TRANSACT_ITEMS_MEMBER,
            crate::state::TRANSACT_ITEMS_MEMBER_PATH,
            |input: &crate::ops::types::TransactWriteItemsInput| &input.transact_items,
            crate::state::rendered_transact_write_items,
        ),
        TRANSACT_GET_ITEMS => quoted_capped_list(
            protocol,
            req,
            crate::ops::types::TRANSACT_GET_ITEMS_INPUT_SCHEMA,
            TRANSACT_ITEMS_MEMBER,
            crate::state::TRANSACT_ITEMS_MEMBER_PATH,
            |input: &crate::ops::types::TransactGetItemsInput| &input.transact_items,
            crate::state::rendered_transact_get_items,
        ),
        _ => None,
    }
}

/// That clause for ONE capped list: the list `elements` reads off the served input, held to
/// the `@length` maximum `member` declares in `input_schema`, and quoted by `rendered` at the
/// member path the validating walk reports it under.
///
/// The one statement of the rule, so a list this seam answers for differs from the next in
/// its schema, its member and its renderer and in nothing else. The rendering is produced
/// only once the list is found to be past that maximum, so a request inside the bound pays
/// for no rendering at all.
///
/// The member is named by the path the request VALIDATOR reports it under and the rejected
/// collection is quoted beside it, which is the form the recorded refusals of these members
/// carry — whatever form the operation states its other clauses in ([`super::ClauseForms`]):
/// the clause this seam words is the validator's own, and the path is the one the walk
/// reports the violation at, so the substitution lands on that member's clause.
fn quoted_capped_list<I: DeserializableStruct, T>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    input_schema: &'static ::aws_smithy_schema::Schema,
    member: &str,
    path: &'static str,
    elements: fn(&I) -> &[T],
    rendered: fn(&[T]) -> String,
) -> Option<CappedListClause> {
    let input: I = decoded(protocol, req, input_schema)?;
    let submitted = elements(&input);
    let requirement = past_declared_maximum(input_schema, member, submitted.len())?;
    Some(CappedListClause {
        path,
        clause: crate::state::constraint_clause(path, Some(&rendered(submitted)), &requirement),
    })
}

/// `req`'s body read as the input `schema` declares, by the framework's own deserializer
/// for it — `None` for a body no input can be read from, which is a refusal of its own
/// (`super::request_layer`).
fn decoded<I: DeserializableStruct>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    schema: &'static ::aws_smithy_schema::Schema,
) -> Option<I> {
    let mut deserializer = protocol.deserialize_input(req, schema).ok()?;
    I::deserialize(&mut *deserializer).ok()
}

/// The requirement phrase for the `@length` MAXIMUM `member` of `input` declares, when
/// `elements` is past it — read off the generated schema the validating walk reads it off.
/// `None` when the member declares no maximum, and when the list is inside it.
fn past_declared_maximum(
    input: &'static ::aws_smithy_schema::Schema,
    member: &str,
    elements: usize,
) -> Option<String> {
    let declared_member = input
        .members()
        .iter()
        .find(|declared| declared.member_name() == Some(member))?;
    let declared =
        declared_trait::<LengthTrait>(declared_member.traits()?, &LengthTrait::TRAIT_ID)?;
    let max = declared.max?;
    let length = i64::try_from(elements).unwrap_or(i64::MAX);
    (length > max).then(|| crate::state::max_length_requirement(usize::try_from(max).unwrap_or(0)))
}

// =============================================================================
// THE BOUNDS THE VALIDATING WALK NEVER GOT TO
//
// The framework reads a request in two steps: it DESERIALIZES the body into the
// operation's input, and then walks that input for every bound the model declares. A
// member the input REQUIRES and the body does not carry is found by the first step, which
// cannot complete — so the walk never runs, and every other bound the same body breaks is
// found by nobody. One request, several independent violations, one of them reported.
//
// AWS reports them together: a request breaking four of its input's constraints is refused
// with four clauses in one counted envelope, so a client fixing a malformed request sees
// every defect of it rather than one per round trip. That ORDER — deserialize, then walk —
// is the vendored framework's (`vendor/smithy-server-runtime`'s operation sequence, which
// this tree does not author), so the bounds that walk did not get to are read HERE off the
// body instead.
//
// They are read off the SAME generated input schema the walk reads them off
// (`crate::ops::types`'s `*_INPUT_SCHEMA`, where codegen hangs each member's `@length`,
// `@pattern` and value set), never off a second transcription of the model: a bound the
// model changes moves in both places at once, and the clause a defect earns here is the
// clause that walk would have stated — the member path, the rejected value and the
// requirement — so it is WORDED by the one renderer that words the walk's clauses
// (`super::violation_clause`) and counted in the one envelope beside them
// (`super::validation_envelope`).
//
// What is read is the TOP-LEVEL STRING members of the served input: those are the members
// a body carrying an absent required member can still break a declared bound of. The
// violations are produced for every such request and used only by a refusal that reports
// an absent required member, which is the one refusal whose walk never ran.
// =============================================================================

/// The input schema of the operation whose body is read for those bounds, or `None` for an
/// operation this reads nothing of.
///
/// The operations named are the ones whose input declares a required member BESIDES the
/// table name: a request that omits the table name is refused by this service's own
/// parameter check, which states its one sentence and nothing else
/// (`super::SERVICE_REQUIRED_MEMBERS`), so the walk has nothing to be masked by there. An
/// operation later found to mask a violation this way needs its own arm — the schema is all
/// an arm carries, so no bound, no value set and no member name is written out here.
/// `tests/all/request_shape_validation_classes.rs` reads the aggregate back over the
/// operations that carry one.
fn body_read_input(operation: &str) -> Option<&'static ::aws_smithy_schema::Schema> {
    Some(match operation {
        "DeleteItem" => crate::ops::types::DELETE_ITEM_INPUT_SCHEMA,
        "GetItem" => crate::ops::types::GET_ITEM_INPUT_SCHEMA,
        "PutItem" => crate::ops::types::PUT_ITEM_INPUT_SCHEMA,
        "UpdateItem" => crate::ops::types::UPDATE_ITEM_INPUT_SCHEMA,
        _ => return None,
    })
}

/// The violations of `operation`'s declared bounds this service can still read off `req`'s
/// body, kept for the one refusal that needs them.
///
/// `None` for every operation whose body this reads nothing of. The body is COPIED and not
/// read here: the refusal these answer for is the one whose deserialization aborted, so
/// reading the body eagerly would make every well-formed request of these operations pay a
/// second full parse of an item it already parsed once.
pub fn readable_body(operation: &str, req: &RtRequest) -> Option<ReadableBody> {
    let input = body_read_input(operation)?;
    Some(ReadableBody {
        input,
        body: req.body().bytes()?.to_vec(),
    })
}

/// One request's body beside the schema its bounds are declared in.
#[derive(Debug)]
pub struct ReadableBody {
    /// The generated schema of the operation's input, where codegen hung each member's
    /// declared bounds.
    input: &'static ::aws_smithy_schema::Schema,
    /// The body as it arrived.
    body: Vec<u8>,
}

impl ReadableBody {
    /// The violations of the input's declared bounds this body breaks.
    ///
    /// Empty for every request that breaks none of them. The order several of them are
    /// stated in is the refusal's ([`super::in_stated_member_order`]), like the walk's own.
    pub fn violations(&self) -> Vec<Violation> {
        let Some(document) = super::request_body_document::document(&self.body) else {
            return Vec::new();
        };
        self.input
            .members()
            .iter()
            .flat_map(|member| broken_bounds(member, &document))
            .collect()
    }
}

/// Every bound `member` declares that the value the body carries for it breaks.
///
/// The member is read by the name the model spells it under, which is the name this
/// protocol puts on the wire (`awsJson` reads a struct member by its member name), and only
/// a STRING value is read: every bound below is a string member's, and a member carrying
/// another datatype does not decode into the input at all, which is a different refusal.
fn broken_bounds(member: &::aws_smithy_schema::Schema, document: &Value) -> Vec<Violation> {
    let Some(traits) = member.traits() else {
        return Vec::new();
    };
    let Some(value) = member
        .member_name()
        .and_then(|name| document.get(name))
        .and_then(Value::as_str)
    else {
        return Vec::new();
    };
    // In the order the walk runs a leaf's traits, so a member breaking two of its bounds
    // earns the same clauses in the same order whichever reader found them. A `@pattern` is
    // not among them: no top-level member of the inputs above declares one, and compiling a
    // declared expression is the validating walk's own business — it holds the one compiled
    // pattern cache in the tree.
    let kinds = broken_length(traits, value)
        .into_iter()
        .chain(broken_value_set(traits, value));
    kinds
        .map(|kind| Violation {
            // The path the validating walk reports a top-level member under.
            path: ::aws_smithy_schema_server::constraints::path::member(
                member.member_name().unwrap_or_default(),
            ),
            kind,
            // Held to the same ceiling the walk holds its echoed values to, so a caller
            // cannot amplify a request into an arbitrarily long response
            // ([`crate::state::MAX_ECHOED_CLAUSE_VALUE`]).
            value: Some(crate::state::echoed_clause_value(value).into_owned()),
            sensitive: false,
        })
        .collect()
}

/// The violations the value a table-naming member carried earns for breaking the form a
/// table NAME takes — ONE PER RULE it broke, in the order that form states them, because the
/// form is the whole shape the value has to have and a refusal that reported one of its rules
/// would send the caller back for the other.
///
/// The member admits a table's ARN as well as its name, so the bound the MODEL declares on it
/// is wider than the form a name takes, and the clauses a caller reads are this form's: the
/// check the HANDLER of a request that gets that far makes of the same value
/// (`crate::state::submitted_table_name_rules`, the one statement of the form). So a request
/// refused ahead of the handler is refused about its table name in the words that handler
/// would have used, rather than by the wider modelled bound — and a value that takes the
/// form earns no violation here at all, exactly as it earns none from that handler.
///
/// A value the member's OWN declared MINIMUM turns down is not an exception here: the one
/// value below that minimum (`@length` 1 — `smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TableArn")`) is the name of no characters, which is a NAME
/// outside the form, so it earns the form's floor like any other name below it — and the
/// expression, which admits one or more characters and so is satisfied by no empty value. The
/// operations that answer such a value with this
/// service's own reading of that selector report it by the member's minimum instead, and
/// that reading answers BEFORE these violations are stated and masks every other member's
/// clause (`super::unusable_table_name_clause`); where it does not answer — because the same
/// request states no value for another member the input requires — the refusal is the
/// validator's, and every clause of it is the form's.
///
/// The violations are the walk's own shape, so they are worded by the one renderer that
/// words the walk's clauses and ordered among the other members' by the one order the
/// refusal states them in (`super::validation_envelope`).
pub fn table_name_form_violations(req: &RtRequest) -> Vec<Violation> {
    let Some(body) = req.body().bytes() else {
        return Vec::new();
    };
    let Some(document) = super::request_body_document::document(body) else {
        return Vec::new();
    };
    let Some(submitted) = document.get(TABLE_NAME_MEMBER).and_then(Value::as_str) else {
        // A member the request carries no value for is the absent member, which is a
        // different refusal.
        return Vec::new();
    };
    let echoed = crate::state::echoed_table_name(submitted);
    crate::state::submitted_table_name_rules(submitted)
        .into_iter()
        .map(|rule| Violation {
            path: ::aws_smithy_schema_server::constraints::path::member(TABLE_NAME_MEMBER),
            kind: match rule {
                crate::state::TableNameRule::TooShort(min) => {
                    ViolationKind::MinLength(i64::try_from(min).unwrap_or(i64::MAX))
                }
                crate::state::TableNameRule::TooLong(max) => {
                    ViolationKind::MaxLength(i64::try_from(max).unwrap_or(i64::MAX))
                }
                crate::state::TableNameRule::OutsidePattern(pattern) => {
                    ViolationKind::Pattern(pattern.to_string())
                }
            },
            value: Some(echoed.clone()),
            sensitive: false,
        })
        .collect()
}

/// The `@length` bound `value` breaks, counted in CHARACTERS — the length the walk counts
/// for a string.
fn broken_length(traits: &::aws_smithy_schema::TraitMap, value: &str) -> Option<ViolationKind> {
    let declared = declared_trait::<LengthTrait>(traits, &LengthTrait::TRAIT_ID)?;
    let length = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
    match (declared.min, declared.max) {
        (Some(min), _) if length < min => Some(ViolationKind::MinLength(min)),
        (_, Some(max)) if length > max => Some(ViolationKind::MaxLength(max)),
        _ => None,
    }
}

/// The value set `value` falls outside, in the order the model declares it: the set a
/// clause STATES is then the renderer's business (`super::stated_enum_order`), exactly as
/// for the walk's own clause.
fn broken_value_set(traits: &::aws_smithy_schema::TraitMap, value: &str) -> Option<ViolationKind> {
    let declared = declared_trait::<EnumTrait>(traits, &EnumTrait::TRAIT_ID)?;
    let admitted = declared.values.iter().any(|admissible| {
        if declared.ignore_case {
            admissible.eq_ignore_ascii_case(value)
        } else {
            *admissible == value
        }
    });
    (!admitted).then(|| {
        ViolationKind::EnumValue(declared.values.iter().map(|v| (*v).to_string()).collect())
    })
}

/// One constraint trait of a member schema, as codegen hung it there.
fn declared_trait<'t, T: 'static>(
    traits: &'t ::aws_smithy_schema::TraitMap,
    id: &::aws_smithy_schema::ShapeId,
) -> Option<&'t T> {
    traits.get(id)?.as_any().downcast_ref::<T>()
}

/// Where the reader of `req`'s body stands once it has read the request object whole: the
/// one-based line and column serde's own reader fixes to a failure raised inside that
/// read, which is the position a `missing field` refusal states.
///
/// `None` for an operation whose reader states no position for an absent member
/// (`super::BODY_READER_OPERATIONS`), and for bytes that are not text at all — bytes no
/// reader gets a position in are refused as the protocol's own marshalling failure instead
/// (`super::request_layer`).
///
/// A read only runs out of members once the object it was building has been consumed
/// whole, so the position such a refusal states is that object's end rather than the
/// member's. Nothing is scanned for it: the position comes from the reader that ran, which
/// is why a brace inside a string value, an escape and a nested object need no handling
/// here.
pub fn body_read_end(operation: &str, req: &RtRequest) -> Option<(usize, usize)> {
    if !super::reads_body_with_its_own_reader(operation) {
        return None;
    }
    let body = ::std::str::from_utf8(req.body().bytes()?).ok()?;
    Some(read_to_the_end_of_the_object(body))
}

/// Read `body` as an object, consuming every entry it carries, and report the position the
/// reader fixes to the failure that read then raises.
///
/// The failure IS the reading: `serde_json` fixes the position of an error raised while
/// reading an object to just past that object's close, so running a read that consumes the
/// object and then reports it ran out of members is what produces the position such a
/// refusal states — the same reader, the same rule, with nothing re-scanning the document.
/// A body whose top-level value is not an object is reported at the position that value's
/// own read failed at; no member of such a body is ever found absent, because a body that
/// builds no input is refused as a marshalling failure first.
fn read_to_the_end_of_the_object(body: &str) -> (usize, usize) {
    let mut reader = ::serde_json::Deserializer::from_str(body);
    match ::serde::Deserializer::deserialize_map(&mut reader, RanOutOfMembers) {
        Err(reported) => (reported.line(), reported.column()),
        // The reader above reports a failure for every body, so there is no value here:
        // `Infallible` has no variants to name.
        Ok(unreachable) => match unreachable {},
    }
}

/// A reader that consumes a JSON object whole and then reports that it ran out of members
/// — the read a refusal naming an absent member is the position of.
struct RanOutOfMembers;

impl<'de> ::serde::de::Visitor<'de> for RanOutOfMembers {
    type Value = ::std::convert::Infallible;

    fn expecting(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: ::serde::de::MapAccess<'de>>(
        self,
        mut entries: A,
    ) -> Result<Self::Value, A::Error> {
        // What the entries HOLD is read by the layers that are about the values; this read
        // is about where the object ends, so each entry is stepped over.
        while entries
            .next_entry::<::serde::de::IgnoredAny, ::serde::de::IgnoredAny>()?
            .is_some()
        {}
        Err(::serde::de::Error::custom("the object ends here"))
    }
}

#[cfg(test)]
mod tests {
    use super::read_to_the_end_of_the_object;

    #[test]
    fn the_read_ends_past_everything_nested_and_quoted_in_the_object() {
        // Each row is a body and the position the read of its object ends at: a flat
        // object, one with a nested object, a brace inside a string value, an escaped
        // quote before such a brace, and a body with bytes after the object.
        let rows: Vec<(&str, (usize, usize))> = vec![
            ("{}", (1, 2)),
            (r#"{"a":1}"#, (1, 7)),
            (r#"{"a":{"b":1}}"#, (1, 13)),
            (r#"{"a":"}"}"#, (1, 9)),
            (r#"{"a":"\"}"}"#, (1, 11)),
            (r#"{"a":1}  "#, (1, 7)),
        ];
        for (body, expected) in rows {
            let found = read_to_the_end_of_the_object(body);
            assert_eq!(
                found, expected,
                "case {body:?}: expected the read to end at {expected:?}, got {found:?}"
            );
        }
    }

    #[test]
    fn a_column_counts_from_the_start_of_the_line_the_read_ended_on() {
        // A body written over several lines: the line the object closes on, and the bytes
        // consumed on that line — which is how the reader counts a position.
        let rows: Vec<(&str, (usize, usize))> = vec![
            ("{\n  \"a\": 1\n}", (3, 1)),
            ("{\n  \"a\": {\n    \"b\": 1\n  }\n}", (5, 1)),
            ("{\"a\": 1,\n \"b\": 2}", (2, 8)),
        ];
        for (body, expected) in rows {
            let found = read_to_the_end_of_the_object(body);
            assert_eq!(
                found, expected,
                "case {body:?}: expected the read to end at {expected:?}, got {found:?}"
            );
        }
    }

    #[test]
    fn a_body_that_never_closes_its_object_is_reported_where_the_read_stopped() {
        // Bytes a reader cannot finish: the reader still states where it got to, which is
        // the end of the input it ran out of.
        for body in [r#"{"a":1"#, ""] {
            let (line, column) = read_to_the_end_of_the_object(body);
            assert_eq!(
                line, 1,
                "case {body:?}: expected the first line, got line {line} column {column}"
            );
        }
    }
}


