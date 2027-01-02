// SPDX-License-Identifier: CC0-1.0

//! The one half of a constraint refusal the framework's walk cannot state — the
//! COLLECTION a clause about a collection member is about — served as the per-operation
//! wrapper that is the only layer able to state it.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused before any handler runs,
//! over one clause per violation, each naming the value that was rejected, the member path
//! it sat at and the requirement it failed. The value is the only place the request's own
//! input is reported back, so a client comparing it against what it sent has to see its
//! own input.
//!
//! A `@length` on a map or a list is checked ON THE MEMBER, before the walk descends into
//! the entries, so the only rendering the framework has for the rejected value is a
//! SUMMARY of its size — `<n> items` for a list, `<n> entries` for a map — which is not a
//! value any caller sent (`vendor/smithy-schema-server/src/constraints.rs`). AWS states
//! the collection itself there: a map as `{<key>=<value>, …}`, a list as `[<element>, …]`.
//!
//! A constraint declared on a map's VALUE SHAPE is the other half: it is checked on each
//! ENTRY, so the framework reports it at the entry (`<map member>.<key>`) with the one
//! constraint that failed, where AWS reports it at the MAP MEMBER — quoting the value that
//! member held and listing the value shape's WHOLE declared constraint set, so one offending
//! map is ONE validation error however many of its entries, or of one value's constraints,
//! were broken. A service whose recordings show that states it
//! ([`StatedClause::grouping_map_values`]); one that does not keeps the framework's
//! per-entry clause.
//!
//! A constraint declared on a LIST's ELEMENT SHAPE is the same story one collection over: it
//! is checked on each ELEMENT, so the framework reports it at the element
//! (`<collection>.<1-based position>.member`) with the one constraint that failed, where AWS
//! reports it at the COLLECTION MEMBER — no position and no `member` step — quoting the
//! collection that member held and listing the element shape's WHOLE declared set, so two
//! offending elements of one collection are ONE validation error
//! ([`StatedClause::grouping_list_elements`]).
//!
//! A constraint declared on a map's KEY SHAPE is the one class NO walk ahead of a handler
//! reports at all: that walk treats a key as a path segment rather than as a constrained
//! leaf, and codegen attaches a collection member's element constraints for its values only,
//! so a key outside its declared set reaches the handler and is written to state. The members
//! whose keys a service holds to that set name it here ([`StatedClause::checking_map_keys`]),
//! and the clause is stated at the MAP MEMBER exactly as the value one is.
//!
//! The value half of EVERY clause is the one the request carried, however long it was. The
//! framework's walk elides it at a ceiling of its own — a byte-bounded prefix plus
//! `... [<n> bytes]` — which is wire text AWS never emits, so a service whose recordings show
//! the value in full states it ([`StatedClause::restoring_elided_values`]).
//!
//! # Why a wrapper
//!
//! [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is
//! handed the violations alone and never the request they were found in, so that value
//! cannot be recovered there. [`QuotingSubmittedCollections`] is where it is: a
//! per-operation wrapper, which has the request and can re-read it.
//!
//! Nothing is re-implemented and no check is repeated in other words: the violations and
//! the submitted collections come from this crate's shared collecting walk
//! ([`crate::validation::refusing_violations_with_mapped_echoes`], which runs the
//! protocol's own deserializer and the framework's own `constraints::validate` and owns
//! every bound on what one clause may quote), the restoring rule is
//! [`crate::validation_message::quoting_the_submitted_collection`], each clause is the
//! framework's own `Violation::message`, the envelope around them is the framework's own,
//! and the status and the wire envelope come from the framework's refusal channel. A
//! refusal with NO such clause is left to that channel untouched.
//!
//! # What a service states, and what it does not
//!
//! THE HOME for this wrapper: a service states only the facts that are its own — the error
//! CODE its refusals carry, the ORDER it states a map's entries in, how it words ONE
//! violation's clause ([`StatedClause::stating_clauses`], the same wording its own refusal seam
//! states), how it answers a rendered response, and which of its operations are served through
//! the pass ([`StatedClauseTable`]). Everything else is here, so two services cannot disagree
//! about how one collection is quoted.
//!
//! A map's entries have an order on the wire, none in the value the codec builds from it (a
//! string map arrives as a `HashMap`), and possibly a third in the clause the service
//! states — so the shared walk, which reads the BUILT input, can only state one map in key
//! order. The order the request wrote is still in the request, which this layer has, so a
//! service that states another order supplies it as a [`MapEntryOrder`] over the entries
//! read back from the request ([`submitted_map_entries_at`], at the member path the clause
//! names, so a map declared on a nested structure member is reached too);
//! [`in_submitted_order`] is the order the request carried, which is what a service whose
//! recordings show the submitted order passes, and [`in_hashed_entry_order`] the order a
//! layer holding that map in a hash table keyed on each entry's own key walks it in.
//!
//! The one further fact a service states about a GROUPED clause is the SET it nests beyond the
//! constraints the value shape declares ([`StatedValueSet`]): how it LISTS an enumerated type's
//! admissible values ([`in_declared_value_order`], what every entry point that takes none
//! states, against [`in_hashed_value_order`]) — the same choice it already makes for a clause
//! about a member the walk REPORTED, so a set nested in a grouped clause reads exactly like one
//! stated there — and whether the set ends with the PRESENCE requirement a non-sparse map's
//! values carry. The SENTENCES are shared either way.
//!
//! A service that words its constraint refusal in its own PRE-DISPATCH layer, rather than
//! through the wrapper, states the same one fact and reaches the same restating through
//! [`quoting_submitted_maps`]: such a layer holds the request but has no echo to restate
//! from, so the map is quoted from the body under the shared echo ceiling. Both paths share
//! the guards ([`restated_map`]) and the rendering, so neither can word one collection
//! differently from the other.
//!
//! What this layer may NOT do is enlarge the clause: every bound on what one message quotes
//! belongs to the shared walk, so a restated map is taken only when it renders to exactly
//! the length that walk had already decided to carry — the same entries in another order,
//! and therefore the same bytes. A clause that fails any of the guards keeps the shared
//! walk's own rendering: a value that is not a map (a list, whose order the built value does
//! keep), a member the body carries no map of strings at, a body this cannot read, a member
//! whose entry count differs from the one the walk counted, and an order the service's own
//! rule declines to state. A clause stated at a map MEMBER is bounded the same way: it quotes
//! the map up to the ceiling the shared walk quotes one clause to
//! ([`crate::validation::quoted_echo`]).
//!
//! The request is read AT MOST ONCE PER MEMBER PATH per refusal, and for at most a fixed
//! number of paths ([`SubmittedMaps`], [`MAX_PARSED_PATHS`]), the negative answer included —
//! so both the parses one refusal performs and the keys it retains are bounded by constants
//! rather than by the violation count a request chooses. That bound is what keeps a clause
//! stated at `<map member>.<key>`, whose last step is the caller's own text, from being able
//! to drive one parse per entry sent.

use std::collections::{HashMap, HashSet};

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{path, ViolationKind};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, OperationRoutingTable, Refused,
    Service, Violation,
};

use crate::validation::{
    list_of_element, modelled_instant, quoted_echo_up_to, read_of, rendered_map,
    violations_echoed_with_collections, Echoes, InstantRendering, PrintedStructures, ReadInput,
    MAX_RESTORED_ECHO,
};
use crate::validation_message::{
    collection_clause, declares_map_member, element_constraint_set, element_set_requirement,
    envelope_over, map_entry_count, map_key_clause_quoting, map_value_set_requirement,
    quoting_the_submitted_collection, quoting_the_whole_submitted_value, requirement,
};

/// What a clause stated at a MAP member quotes of the map the request carried, and whether
/// a map the model MARKS `@sensitive` earns such a clause at all.
///
/// Both answers belong to the SERVICE: the ceiling because a model may declare a member
/// longer than this crate's shared one ([`MAX_RESTORED_ECHO`]), so a value past its bound
/// can only be quoted whole under the service's own ceiling; the marked maps because
/// `@sensitive` says what a service may DISCLOSE and not which clause it states — a service
/// whose recordings show the grouped clause for a marked map states it with the map quoted
/// nowhere, naming the member and the requirement alone.
///
/// [`MapQuoting::shared`] is what every service stated before either answer was asked for,
/// and what [`stated_map_value_clauses`] still passes.
#[derive(Clone, Copy, Debug)]
pub struct MapQuoting {
    /// The largest rendering of one map a clause may carry; past it the rendering is elided
    /// with the submitted byte count, exactly as every other clause's echo is
    /// ([`quoted_echo_up_to`]).
    pub held_to: usize,
    /// Whether a constraint one of a MARKED map's values broke is stated at that map — the
    /// member and the requirement alone, the map quoted nowhere — rather than left to the
    /// framework's own per-entry clause.
    pub states_marked_maps: bool,
    /// Whether such a clause QUOTES the marked map — the entries the request carried, values
    /// and all — rather than stating the member and the requirement alone. The third answer
    /// the same `@sensitive` marking leaves to the service: a service whose recordings show
    /// the submitted entries inside the clause reports them, since the one caller the clause
    /// reaches is the one that sent them.
    pub quotes_marked_values: bool,
}

impl MapQuoting {
    /// The answers this crate states for a service that asks for neither: the shared echo
    /// ceiling, and the framework's own per-entry clause for a marked map.
    #[must_use]
    pub fn shared() -> Self {
        Self {
            held_to: MAX_RESTORED_ECHO,
            states_marked_maps: false,
            quotes_marked_values: false,
        }
    }
}

/// How a service LISTS an enumerated type's admissible values inside a requirement nested in
/// a grouped clause: in the order the model declares them ([`in_declared_value_order`]), or in
/// the order the service's own value table is walked ([`in_hashed_value_order`]) for a service
/// whose recordings show that one.
///
/// The SENTENCE stays shared either way
/// ([`crate::validation_message::requirement`]) — only the order of the bracketed set is the
/// service's, and it is the same choice such a service already makes for a clause about a
/// member the walk REPORTED
/// ([`crate::validation_message::in_hashed_enum_order`]), so a set nested in a grouped clause
/// reads exactly like one stated at a reported member.
pub type ValueSetOrder = fn(&[String]) -> Vec<String>;

/// The values in the order the MODEL declares them: the [`ValueSetOrder`] of a service whose
/// recordings show the declaration order, and the one every entry point that takes no order
/// states.
#[must_use]
pub fn in_declared_value_order(values: &[String]) -> Vec<String> {
    values.to_vec()
}

/// The values in the order the HASH TABLE holding them is walked
/// ([`crate::validation_message::hashed_enum_order`]), for the [`ValueSetOrder`] of a service
/// whose refusals list an enumerated type's values that way.
#[must_use]
pub fn in_hashed_value_order(values: &[String]) -> Vec<String> {
    let declared: Vec<&str> = values.iter().map(String::as_str).collect();
    crate::validation_message::hashed_enum_order(&declared)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Whether a grouped map clause closes the nested set with the PRESENCE requirement an entry
/// of a map that is not `@sparse` carries (`Member must not be null`, the framework's own
/// sentence for that class), asked about the constraints the value shape DECLARES.
///
/// A property of the SERVICE, because it is its recorded fact: the recordings of some services
/// show that requirement after the declared set and those of others do not, and those of ONE
/// service may show it after some value shapes' sets and not after others — which is why the
/// question is asked about the declared constraints rather than answered by a flag.
pub type StatedPresence = fn(&[ViolationKind]) -> bool;

/// No value shape's set carries the presence requirement: the [`StatedPresence`] of a service
/// whose recordings state the declared constraints alone, and the one every entry point that
/// takes no [`StatedValueSet`] states.
#[must_use]
pub fn no_stated_presence(_declared: &[ViolationKind]) -> bool {
    false
}

/// Every value shape's set carries it, for a service whose recordings show it after the
/// declared constraints of every map value.
#[must_use]
pub fn presence_after_every_set(_declared: &[ViolationKind]) -> bool {
    true
}

/// Only the set of a value shape judged by BOUNDS or an EXPRESSION carries it, for a service
/// whose recordings show it there and show an enumerated type's value set stated as the model
/// declares it and nothing besides.
#[must_use]
pub fn presence_beside_declared_bounds(declared: &[ViolationKind]) -> bool {
    !declared
        .iter()
        .any(|kind| matches!(kind, ViolationKind::EnumValue(_)))
}

/// What a service states about the SET a grouped map clause nests, beyond the constraints the
/// value shape declares — which are read off the model and are nobody's choice.
///
/// Both answers belong to the SERVICE because both are its recorded fact: the ORDER an
/// enumerated type's values are listed in ([`ValueSetOrder`]), and which value shapes' sets end
/// with the PRESENCE requirement a non-sparse map's values carry ([`StatedPresence`]).
#[derive(Clone, Copy)]
pub struct StatedValueSet {
    /// How this service lists an enumerated type's admissible values ([`ValueSetOrder`]).
    pub values: ValueSetOrder,
    /// Which value shapes' sets end with the value's own presence requirement
    /// ([`StatedPresence`]).
    pub states_presence: StatedPresence,
}

impl StatedValueSet {
    /// The set as the MODEL declares it: the values in declaration order and no presence
    /// requirement, which is what every entry point that takes no [`StatedValueSet`] states.
    #[must_use]
    pub fn declared() -> Self {
        Self {
            values: in_declared_value_order,
            states_presence: no_stated_presence,
        }
    }

    /// The same set, with an enumerated type's values listed as `values` lists them.
    #[must_use]
    pub fn listing(self, values: ValueSetOrder) -> Self {
        Self { values, ..self }
    }

    /// The same set, ending with the presence requirement a non-sparse map's values carry, for
    /// a service whose recordings show it after the declared constraints.
    #[must_use]
    pub fn stating_presence(self) -> Self {
        Self {
            states_presence: presence_after_every_set,
            ..self
        }
    }

    /// The same set, ending with that requirement only where the value shape is judged by
    /// BOUNDS or an EXPRESSION ([`presence_beside_declared_bounds`]) — for a service whose
    /// recordings show it there and show an enumerated type's value set stated alone.
    #[must_use]
    pub fn stating_presence_beside_bounds(self) -> Self {
        Self {
            states_presence: presence_beside_declared_bounds,
            ..self
        }
    }
}

/// The order a service states a map's entries in inside a clause, over the entries as the
/// REQUEST carried them — or `None` where that service's own rule declines to state an
/// order for them, which keeps the shared walk's own rendering.
pub type MapEntryOrder = fn(&[(String, String)]) -> Option<Vec<(&str, &str)>>;

/// The entries in the order the request submitted them: the order the caller's own JSON
/// object wrote them.
///
/// The [`MapEntryOrder`] of a service whose recordings quote a map in the order it was
/// sent, which is the order the validating layer in front of such a service iterates a
/// map that KEEPS its insertion order.
#[must_use]
pub fn in_submitted_order(entries: &[(String, String)]) -> Option<Vec<(&str, &str)>> {
    Some(
        entries
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect(),
    )
}

/// The entries in the order the HASH TABLE holding them is walked, for the
/// [`MapEntryOrder`] of a service whose layer holds a submitted map in a table keyed on
/// each entry's own key and states it by enumerating that table rather than by sorting it:
///
/// * in ascending bucket, the bucket being the low bits of the key's string hash
///   ([`map_entry_bucket`]) at the table's own width ([`map_entry_table_buckets`]);
/// * two keys of ONE bucket in KEY order, which is the order the bucket's chain was filled
///   in — the table is filled from the map's entries in key order, so a bucket's chain
///   carries them in that order too.
///
/// The order is a function of the KEYS and of the entry count alone — a member, an
/// operation and a depth do not enter it, and the order the request wrote its entries in
/// does not either — so one map is stated the same way wherever it is carried, and a
/// handler that reads the map it already holds reaches the same order
/// ([`hashed_entry_order`]).
#[must_use]
pub fn in_hashed_entry_order(entries: &[(String, String)]) -> Option<Vec<(&str, &str)>> {
    let held: Vec<(&str, &str)> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    Some(hashed_entry_order(&held))
}

/// `entries` in the order [`in_hashed_entry_order`] states them, for a caller holding the
/// entries as borrowed pairs — a handler wording its own clause about a map it has already
/// read, which reaches the same order as a clause restated from the request because the
/// order reads nothing but the keys.
#[must_use]
pub fn hashed_entry_order<'e>(entries: &[(&'e str, &'e str)]) -> Vec<(&'e str, &'e str)> {
    let buckets = map_entry_table_buckets(entries.len());
    let mut stated: Vec<(&str, &str)> = entries.to_vec();
    stated.sort_by_key(|(key, _)| (map_entry_bucket(key, buckets), *key));
    stated
}

/// How many buckets the table holding a map's entries starts with, before it has grown.
pub const MAP_ENTRY_TABLE_MIN_BUCKETS: usize = 16;

/// How wide the table holding `entries` entries is: it starts at
/// [`MAP_ENTRY_TABLE_MIN_BUCKETS`] and doubles whenever the entries put into it pass three
/// quarters of its width, so the width is a power of two decided by the entry COUNT alone.
#[must_use]
pub fn map_entry_table_buckets(entries: usize) -> usize {
    let mut buckets = MAP_ENTRY_TABLE_MIN_BUCKETS;
    // `buckets` is a power of two, so three quarters of it is exact; the guard keeps the
    // doubling inside `usize` for an entry count no request could carry anyway.
    while buckets / 4 * 3 < entries && buckets <= usize::MAX / 2 {
        buckets *= 2;
    }
    buckets
}

/// Which bucket of a table of `buckets` buckets the entry keyed `key` sits in: the key's
/// string hash ([`crate::validation_message::string_hash`]) reduced to the table's width
/// ([`bucket_of_hash`]).
#[must_use]
pub fn map_entry_bucket(key: &str, buckets: usize) -> usize {
    bucket_of_hash(crate::validation_message::string_hash(key), buckets)
}

/// Which bucket of a table of `buckets` buckets a key whose hash is `hash` sits in: the
/// hash with its high half folded into its low half, reduced to the table's width.
///
/// The ONE reduction behind every such table here, so a caller that hashes a key of
/// ANOTHER type than a string ([`map_entry_bucket`]'s) reaches the same table rather than
/// a copy of it. The fold is what makes a table narrower than the hash separate keys that
/// differ only above its width. `buckets` is a power of two
/// ([`map_entry_table_buckets`]), so the reduction is the low bits of the folded hash.
#[must_use]
pub fn bucket_of_hash(hash: u32, buckets: usize) -> usize {
    let folded = hash ^ (hash >> 16);
    (folded as usize) & buckets.saturating_sub(1)
}

/// How a service renders a `@pattern` expression inside a requirement sentence it states:
/// the expression as the MODEL writes it (`str::to_string`), or without the whole-value
/// anchors a model adds to express the match AWS's own pattern makes implicitly
/// ([`crate::validation::unanchored`]) for a service whose recordings drop them. The CHECK
/// always ran the model's expression as written; this is the rendering alone.
pub type PatternRendering = fn(&str) -> String;

/// How a service answers a response one of its layers rendered — the seam a service whose
/// wire form differs from the one a renderer wrote states that difference at (the member an
/// error body carries its text in, say).
pub type AnsweredAs = fn(RtResponse) -> RtResponse;

/// A response answered exactly as its renderer wrote it: the [`AnsweredAs`] of a service
/// that restates nothing.
#[must_use]
pub fn as_rendered(resp: RtResponse) -> RtResponse {
    resp
}

/// How a service words ONE violation's clause.
///
/// The seam a service whose own refusal wording differs from the framework's sentence states
/// that difference at — the expression a `@pattern` requirement quotes, the order an enum's
/// value set is listed in — so a clause this layer restates reads exactly like the clause the
/// same service words at its
/// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) seam, where
/// a refusal this layer leaves alone is worded. The VIOLATION it is handed is the one this
/// layer restated, so the value half is already the collection or the whole value the request
/// carried.
pub type ClauseWording = fn(&Violation) -> String;

/// The clause the FRAMEWORK words for a violation: the [`ClauseWording`] of a service that
/// changes no sentence, and the one every entry point that takes none states.
#[must_use]
pub fn framework_clause(violation: &Violation) -> String {
    violation.message()
}

/// How a service turns the violations this layer restated, and the clauses it built from
/// them, into the refusal it answers.
///
/// The seam a service that answers a DIFFERENT refusal for some violation class states that
/// at — a member whose own surface refuses it under another error code, before the rest of
/// the request is read — so one request cannot be answered two ways depending on whether this
/// layer restated a clause. `None` leaves the request to the framework's own channel, exactly
/// as a request with no restated clause is left.
pub type RefusalWording = fn(&[Violation], &[String]) -> Option<Refused>;

/// What the KEYS of one MAP member have to satisfy, which no walk ahead of a handler
/// reports.
///
/// The framework's walk treats a map's key as a path SEGMENT rather than as a constrained
/// leaf, and codegen attaches a collection member's element constraints for its VALUES only
/// (`vendor/smithy-macros/src/lib.rs`: "Map *keys* are not captured"), so neither the
/// violations nor the member schema can answer for a key — the declared set is read off the
/// model by the service and stated here.
///
/// `min_length` and `max_length` are the key shape's `@length` bounds (a `@length` with no
/// declared minimum states `0`, the smallest length Smithy can bound) and `pattern` its
/// `@pattern` as the MODEL writes it, or `None` for a key shape that declares none.
#[derive(Clone, Copy, Debug)]
pub struct StatedMapKeys {
    /// The member path a clause about those keys is stated at, as a violation spells one
    /// (lowerCamel, `aws_smithy_schema_server::constraints::path`).
    pub member: &'static str,
    /// The key shape's declared `@length` minimum.
    pub min_length: i64,
    /// The key shape's declared `@length` maximum.
    pub max_length: i64,
    /// The key shape's declared `@pattern`, as the model writes it.
    pub pattern: Option<&'static str>,
}

/// The shapes a clause's member path can name a member of beside the operation's own input —
/// a NESTED structure, whose members are declared by that structure rather than by the input
/// ([`crate::validation_message::floating_point_member_paths`] states why a member schema
/// cannot answer for them).
pub type DeclaringShapes = &'static [&'static Schema];

/// The facts ONE service states about its own constraint clauses: the error code they
/// carry, the order it states a map's entries in, and how it answers a rendered response.
#[derive(Clone, Copy)]
pub struct StatedClause {
    /// The error code a constraint refusal of this service carries — the one its own
    /// refusal seam picks for the class, because the restated message has to travel with
    /// the code it would have travelled with: a client branches on the code.
    pub refusal_code: &'static str,
    /// The order this service states a map's entries in ([`MapEntryOrder`]).
    pub entry_order: MapEntryOrder,
    /// How this service answers a rendered response ([`AnsweredAs`]).
    pub answered_as: AnsweredAs,
    /// How this service renders a `@pattern` inside the constraint set it states at a MAP
    /// member for a constraint that map's VALUES broke, or `None` where it keeps the
    /// framework's per-entry clause instead ([`StatedClause::grouping_map_values`]).
    pub map_value_patterns: Option<PatternRendering>,
    /// How this service renders an INSTANT inside the value a clause quotes
    /// ([`crate::validation::InstantRendering`]).
    pub instants: InstantRendering,
    /// How this service prints a STRUCTURE inside the value a clause quotes
    /// ([`crate::validation::PrintedStructures`]).
    pub structures: PrintedStructures,
    /// How this service renders a `@pattern` inside the constraint set it states at a
    /// COLLECTION member for a constraint that collection's ELEMENTS broke, or `None` where
    /// it keeps the framework's per-element clause instead
    /// ([`StatedClause::grouping_list_elements`]).
    pub list_element_patterns: Option<PatternRendering>,
    /// Whether a clause of this service quotes the WHOLE value the request carried where the
    /// framework elided it ([`StatedClause::restoring_elided_values`]).
    pub restores_elided_values: bool,
    /// The largest single value one clause of this service may quote, or `None` for the
    /// shared ceiling ([`StatedClause::quoting_up_to`]).
    pub quotes_up_to: Option<usize>,
    /// What the KEYS of this service's map members have to satisfy
    /// ([`StatedClause::checking_map_keys`]), empty for a service that states no such clause.
    pub map_keys: &'static [StatedMapKeys],
    /// Whether a clause about a map's KEYS QUOTES the map the request carried, rather than
    /// naming the member and the requirement alone
    /// ([`StatedClause::checking_map_keys_stating`]).
    pub map_keys_quoted: bool,
    /// How this service renders a `@pattern` inside the constraint set it states at a MAP
    /// member for a constraint that map's KEYS broke.
    pub map_key_patterns: PatternRendering,
    /// The NESTED shapes a clause's member path can name a member of ([`DeclaringShapes`]).
    pub declaring_shapes: DeclaringShapes,
    /// How this service words ONE violation's clause ([`ClauseWording`]).
    pub clause: ClauseWording,
    /// How this service words the refusal those clauses travel in ([`RefusalWording`]), or
    /// `None` for a service that answers every one of them under [`Self::refusal_code`].
    pub refusal: Option<RefusalWording>,
}

impl StatedClause {
    /// The clause of a service that quotes a map in the order the request submitted it and
    /// answers a rendered response unchanged, under `refusal_code`.
    #[must_use]
    pub fn under(refusal_code: &'static str) -> Self {
        Self {
            refusal_code,
            entry_order: in_submitted_order,
            answered_as: as_rendered,
            map_value_patterns: None,
            instants: modelled_instant,
            structures: PrintedStructures::MembersSubmitted,
            list_element_patterns: None,
            restores_elided_values: false,
            quotes_up_to: None,
            map_keys: &[],
            map_keys_quoted: true,
            map_key_patterns: str::to_string,
            declaring_shapes: &[],
            clause: framework_clause,
            refusal: None,
        }
    }

    /// The same clause, with the form this service prints a STRUCTURE inside the value a
    /// clause quotes in — every member the shape declares, with an unset one as `null`, for a
    /// service whose recordings show the form the server-side validation layer prints rather
    /// than the one the client SDKs do, or that layer's own printed member list for a shape
    /// whose printed form carries a member the public model does not declare
    /// ([`crate::validation::PrintedStructures::MembersPrinted`]).
    #[must_use]
    pub fn printing_structures(self, structures: PrintedStructures) -> Self {
        Self { structures, ..self }
    }

    /// The same clause, with the rendering this service states for an INSTANT inside the
    /// value a clause quotes — the printed date a Java-based validation layer states a
    /// `Date`-valued member with ([`crate::validation::printed_instant`]), for a service
    /// whose recordings show that form instead of the modelled one.
    #[must_use]
    pub fn printing_instants(self, instants: InstantRendering) -> Self {
        Self { instants, ..self }
    }

    /// The same clause, stating a constraint broken by one of a MAP's values at the map
    /// MEMBER — the whole map as the value, the value shape's complete declared constraint
    /// set as the requirement — with a `@pattern` in that set rendered as `pattern` renders
    /// one.
    ///
    /// For a service whose recordings show that clause. The grouping, the set (read off the
    /// operation's input schema, so it is the MODEL's constraints and not the one that
    /// happened to fail) and every sentence in it stay here; what a service chooses is
    /// whether it states that clause at all and how the expression is quoted.
    #[must_use]
    pub fn grouping_map_values(self, pattern: PatternRendering) -> Self {
        Self {
            map_value_patterns: Some(pattern),
            ..self
        }
    }

    /// The same clause, stating a constraint broken by one of a COLLECTION's ELEMENTS at the
    /// COLLECTION MEMBER — no position and no `member` step — quoting the collection the
    /// request carried and listing the element shape's complete declared constraint set, with
    /// a `@pattern` in that set rendered as `pattern` renders one.
    ///
    /// For a service whose recordings show that clause. The grouping, the set (read off the
    /// shapes in hand, so it is the MODEL's constraints and not the one that happened to
    /// fail), the collection the clause quotes and every sentence in it stay here; what a
    /// service chooses is whether it states that clause at all and how the expression is
    /// quoted. So two offending elements of one collection are ONE validation error about one
    /// member.
    #[must_use]
    pub fn grouping_list_elements(self, pattern: PatternRendering) -> Self {
        Self {
            list_element_patterns: Some(pattern),
            ..self
        }
    }

    /// The same clause, quoting the WHOLE value the request carried wherever the framework's
    /// own walk elided it into a byte-bounded prefix plus `... [<n> bytes]`
    /// ([`crate::validation_message::quoting_the_whole_submitted_value`]).
    ///
    /// For a service whose recordings show the value echoed in full — that marker is wire
    /// text AWS never emits, and the echo is the one place a refusal reports the request's
    /// own input back. Every bound on what one clause may quote stays with the collecting
    /// walk; a value that walk declined to render keeps the framework's own text.
    #[must_use]
    pub fn restoring_elided_values(self) -> Self {
        Self {
            restores_elided_values: true,
            ..self
        }
    }

    /// The same clause, with the largest single value one clause may quote stated by the
    /// SERVICE rather than taken from [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// For a service whose MODEL declares a `@length` maximum above that shared ceiling, which
    /// is sized for the members most models declare: a refusal of such a member's value could
    /// never quote it in full otherwise, which is the one thing an AWS constraint clause always
    /// does. `max_echo` is read off that member's declared maximum, so it is a MODEL constant
    /// and no response is sized by the request; past it the framework's own elision stands,
    /// which is the fail-safe direction.
    #[must_use]
    pub fn quoting_up_to(self, max_echo: usize) -> Self {
        Self {
            quotes_up_to: Some(max_echo),
            ..self
        }
    }

    /// The same clause, holding the KEYS of the named map members to the sets the model
    /// declares for them ([`StatedMapKeys`]), stated at the MAP MEMBER — the whole map as the
    /// value, the key shape's complete declared set as the requirement — with a `@pattern` in
    /// that set rendered as `pattern` renders one.
    ///
    /// The CHECK as well as the clause: a map's keys are the one constraint class no walk
    /// ahead of a handler reports, so a key outside its declared set reaches the handler and
    /// is written to state unless this layer refuses it.
    #[must_use]
    pub fn checking_map_keys(
        self,
        map_keys: &'static [StatedMapKeys],
        pattern: PatternRendering,
    ) -> Self {
        Self {
            map_keys,
            map_key_patterns: pattern,
            map_keys_quoted: true,
            ..self
        }
    }

    /// [`checking_map_keys`](Self::checking_map_keys), with the clause STATING the member and
    /// the requirement alone — the map quoted nowhere.
    ///
    /// The other form the same refusal takes, for a service whose recordings show the
    /// valueless clause (`Value at '<member>' failed to satisfy constraint: Map keys must
    /// satisfy constraint: [ … ]`) — the same half a clause about a map's own `@length`
    /// drops, since a map has no scalar rendering of its own. It is also the only form a map
    /// whose values this layer does not render can be stated in at all, so it reaches a map of
    /// STRUCTURES: the keys are read on their own
    /// ([`submitted_map_keys_at`]), which is what the check needs and all the clause states.
    ///
    /// The CHECK and every bound on it are [`checking_map_keys`](Self::checking_map_keys)'s;
    /// only the value half of the clause differs.
    #[must_use]
    pub fn checking_map_keys_stating(
        self,
        map_keys: &'static [StatedMapKeys],
        pattern: PatternRendering,
    ) -> Self {
        Self {
            map_keys,
            map_key_patterns: pattern,
            map_keys_quoted: false,
            ..self
        }
    }

    /// The same clause, with the NESTED shapes a member path of this service can name a
    /// member of ([`DeclaringShapes`]) — the shapes a grouped clause's constraint set is read
    /// off when the collection is declared on a structure the input nests rather than on the
    /// input itself.
    #[must_use]
    pub fn declaring(self, declaring_shapes: DeclaringShapes) -> Self {
        Self {
            declaring_shapes,
            ..self
        }
    }

    /// The same clause, with the order this service states a map's entries in.
    #[must_use]
    pub fn ordering_entries(self, entry_order: MapEntryOrder) -> Self {
        Self {
            entry_order,
            ..self
        }
    }

    /// The same clause, with how this service answers a rendered response.
    #[must_use]
    pub fn answered(self, answered_as: AnsweredAs) -> Self {
        Self {
            answered_as,
            ..self
        }
    }

    /// The same clause, worded by this service's own clause builder rather than by the
    /// framework's sentence ([`ClauseWording`]) — for a service that states a requirement in
    /// its own words, so a clause this layer restates cannot read differently from the one the
    /// same service words where this layer restates nothing.
    #[must_use]
    pub fn stating_clauses(self, clause: ClauseWording) -> Self {
        Self { clause, ..self }
    }

    /// The same clause, with the refusal those clauses travel in worded by this service
    /// ([`RefusalWording`]) rather than answered under [`Self::refusal_code`] — for a service
    /// one of whose members is refused by its own surface, under its own code, whatever else
    /// the request carried.
    #[must_use]
    pub fn refused_as(self, refusal: RefusalWording) -> Self {
        Self {
            refusal: Some(refusal),
            ..self
        }
    }
}

/// One modelled operation, served so that a constraint clause about a collection member
/// states the collection the request carried.
///
/// It makes no routing decision and holds no state of its own: the operation it wraps is
/// the one the generated routing table names for the same key, built from the SAME shared
/// engine, and a request this wrapper does not refuse is handed to it untouched — so the
/// framework still owns the whole deserialize -> validate -> handle -> serialize sequence
/// and every status, shape and message it answers with.
///
/// The cost is DELIBERATE: a request's body is read twice, here and in the operation's own
/// sequence, because the framework hands no already-built input to an operation. Which
/// operations pay it is the service's own choice ([`StatedClauseTable::quoting`] against
/// [`StatedClauseTable::answering`]).
pub struct QuotingSubmittedCollections<Op> {
    operation: Op,
    stated: StatedClause,
}

impl<Op> QuotingSubmittedCollections<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new(operation: Op, stated: StatedClause) -> Self {
        Self { operation, stated }
    }
}

impl<Op> ErasedOperation for QuotingSubmittedCollections<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The whole refusal is decided — and the borrow of the definition it is rendered
        // through taken and dropped — BEFORE any await: `&dyn ErasedServiceDefinition` is
        // not `Sync`, so holding one across one would make this future non-`Send`. Deciding
        // it before the future is built also keeps this layer one compiled state machine
        // for every operation it wraps ([`crate::served_future`]).
        if let Some(refused) = quoting_refusal::<Op>(svc, req, &self.stated) {
            return crate::served_future::answered((self.stated.answered_as)(refused));
        }
        crate::served_future::answered_through(
            self.operation.run(svc, req, ctx),
            self.stated.answered_as,
        )
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// One modelled operation, served so that its responses are answered as this service
/// answers them ([`AnsweredAs`]) and NOTHING else changes.
///
/// For an operation whose model declares no bounded collection member, where the pass
/// above could never produce a clause and would only read the body a second time.
pub struct AnsweringAs<Op> {
    operation: Op,
    answered_as: AnsweredAs,
}

impl<Op> AnsweringAs<Op> {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new(operation: Op, answered_as: AnsweredAs) -> Self {
        Self {
            operation,
            answered_as,
        }
    }
}

impl<Op> ErasedOperation for AnsweringAs<Op>
where
    Op: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // One compiled state machine for every operation this layer wraps, rather than one
        // per operation: what it rewrites is the data this carries, not the type it is
        // generic over ([`crate::served_future`]).
        crate::served_future::answered_through(
            self.operation.run(svc, req, ctx),
            self.answered_as,
        )
    }

    /// The wrapped operation's modelled auth schemes, for the same reason as above.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}

/// The routing table a service serves its operations through so that their error bodies
/// are the ones IT answers with: every operation wrapped, keyed by the routing key the
/// protocol resolves (the operation's own modelled name).
///
/// A service builds one in its `EmulatedService::new` and answers
/// `Service::override_operation` from it; [`quoting`](Self::quoting) and
/// [`answering`](Self::answering) each take one already-constructed operation and file it
/// under [`Operation::NAME`], so a wrapped operation cannot land under a key the protocol
/// never resolves.
pub struct StatedClauseTable {
    table: OperationRoutingTable,
    stated: StatedClause,
}

impl StatedClauseTable {
    /// An empty table whose operations state `stated`'s clauses.
    #[must_use]
    pub fn new(stated: StatedClause) -> Self {
        Self {
            table: OperationRoutingTable::new(),
            stated,
        }
    }

    /// Serve `operation` with a constraint clause about a collection member QUOTING the
    /// collection the request submitted — for an operation whose model declares a bounded
    /// collection member, which is the only kind that can produce such a clause.
    pub fn quoting<O: Operation + ErasedOperation>(&mut self, operation: O) -> &mut Self {
        self.table.add_operation(
            O::NAME,
            Box::new(QuotingSubmittedCollections::new(operation, self.stated)),
        );
        self
    }

    /// Serve `operation` with its responses answered as this service answers them and no
    /// collection pass at all.
    pub fn answering<O: Operation + ErasedOperation>(&mut self, operation: O) -> &mut Self {
        self.table.add_operation(
            O::NAME,
            Box::new(AnsweringAs::new(operation, self.stated.answered_as)),
        );
        self
    }

    /// The table, for the service to hold and route from.
    #[must_use]
    pub fn finish(self) -> OperationRoutingTable {
        self.table
    }
}

/// The refusal `req` earns from `Op`'s own constraints when at least one of its clauses is
/// about a COLLECTION whose submitted value could be stated, about a MAP's VALUE or a
/// collection's ELEMENTS for a service that states those
/// ([`StatedClause::grouping_map_values`], [`StatedClause::grouping_list_elements`]), about a
/// MAP's KEYS for one that holds them to their declared set
/// ([`StatedClause::checking_map_keys`]), or about a value the framework elided for one that
/// quotes it whole ([`StatedClause::restoring_elided_values`]) — or `None`, which is every
/// other request, including one refused only by clauses this changes nothing about, so the
/// framework's own channel answers it exactly as before.
pub fn quoting_refusal<Op: Operation>(
    svc: &dyn Service,
    req: &RtRequest,
    stated: &StatedClause,
) -> Option<RtResponse> {
    // Only the READ of the operation's input and its input SCHEMA are about `Op` at all, so
    // both are taken as values and the deciding below is ONE compiled body for every operation
    // of every service rather than one per operation — the same reason the collecting walk
    // itself takes them that way (`crate::validation::read_of`). A service wraps each of its
    // operations in this layer, so a body compiled per operation is paid once per operation of
    // the whole fleet, in every binary they are linked into.
    quoting_refusal_read(
        read_of::<Op>(),
        <Op as Operation>::INPUT_SCHEMA,
        svc,
        req,
        stated,
    )
}

/// [`quoting_refusal`] for a caller holding the operation's READ and input schema as VALUES,
/// and the one body of that refusal: nothing in it is about the operation's own type.
fn quoting_refusal_read(
    read: ReadInput,
    input_schema: &'static Schema,
    svc: &dyn Service,
    req: &RtRequest,
    stated: &StatedClause,
) -> Option<RtResponse> {
    // The codec the request is SERVED in, resolved the way the framework's own dispatch
    // resolves it: the author's `override_protocol` when the service replaces the
    // model-derived one, else the one the definition selects FOR THIS REQUEST (the same
    // resolution [`crate::front_door`] makes). A pass that read the request with a
    // different codec from the operation behind it would find a different violation set —
    // or none at all, for a service whose own codec is what reads its bodies. The
    // selection is per request because a service may declare several protocols and serves
    // each request in the one it names, so the service's first-declared codec is only its
    // own for a service that declares one.
    let protocol = svc
        .override_protocol()
        .unwrap_or_else(|| svc.definition().wire_protocol(req).protocol());
    // The violations of this request, paired with the echo a clause may state each value
    // with, and the COLLECTIONS the same walk collected — each rendered as the value AWS
    // states at the member holding it, which is what a clause grouped at a collection member
    // quotes.
    let (refusing, lists) = violations_echoed_with_collections(
        read,
        input_schema,
        protocol,
        req,
        match stated.quotes_up_to {
            // The ceiling one value is quoted up to is the SERVICE's where it states one
            // ([`StatedClause::quoting_up_to`]), and the shared one otherwise; nothing else
            // about the walk differs between the two.
            Some(max_echo) => Echoes::MappedRenderingsPrintingQuotingUpTo(
                stated.structures,
                stated.instants,
                max_echo,
            ),
            None => Echoes::MappedRenderingsPrinting(stated.structures, stated.instants),
        },
    );
    // The shapes a member path of this request can name a member of: the operation's own
    // input, and the nested structures the service declares beside it.
    let declaring: Vec<&'static Schema> = ::std::iter::once(input_schema)
        .chain(stated.declaring_shapes.iter().copied())
        .collect();
    let mut restated_a_clause = false;
    // The request's own maps, read at most once per member whatever the clause count.
    let mut submitted = SubmittedMaps::of(req);
    // The MAP members already stated. Every value of one map has to satisfy the same set, so
    // the clause is the same sentence however many entries of that map broke it and
    // whichever of the set's constraints each broke: stating it once is what makes one
    // offending map ONE validation error.
    let mut grouped_maps: HashSet<String> = HashSet::new();
    // The COLLECTION members already stated, for the same reason: every element of one
    // collection has to satisfy the same set, so two offending elements are one clause.
    let mut grouped_collections: HashSet<String> = HashSet::new();
    let mut clauses: Vec<String> = Vec::new();
    let mut violations: Vec<Violation> = Vec::new();
    for (violation, echo) in refusing {
        if let Some(pattern) = stated.list_element_patterns {
            // A further element of a collection whose clause is ALREADY stated needs no
            // second clause.
            if element_of(&violation.path, &declaring)
                .is_some_and(|collection| grouped_collections.contains(collection))
            {
                violations.push(violation);
                continue;
            }
            if let Some((collection, clause)) =
                element_clause(&violation, &lists, &declaring, pattern)
            {
                restated_a_clause = true;
                violations.push(violation);
                if grouped_collections.insert(collection) {
                    clauses.push(clause);
                }
                continue;
            }
        }
        if let Some(pattern) = stated.map_value_patterns {
            // A further violation under a map whose clause is ALREADY stated needs no second
            // clause. Every one of them is one of that map's VALUES: the shared walk reports
            // a map's KEY as a path segment and never as a constrained leaf
            // (`vendor/smithy-schema-server/src/constraints.rs`), so nothing else is
            // reported below a map member.
            if entry_of(&violation.path).is_some_and(|(member, _)| grouped_maps.contains(member))
            {
                violations.push(violation);
                continue;
            }
            if let Some((member, clause)) =
                map_value_clause(&violation, &mut submitted, input_schema, pattern, stated.entry_order)
            {
                restated_a_clause = true;
                violations.push(violation);
                if grouped_maps.insert(member) {
                    clauses.push(clause);
                }
                continue;
            }
        }
        // The value half of every clause the groupings above did not state: the WHOLE value
        // the request carried wherever the framework elided it, and the COLLECTION it carried
        // wherever that walk stored a summary of the collection's size. The two cannot both
        // apply to one clause — an elision is of a leaf the caller sent, a summary is of a
        // value no caller sent — so neither can undo the other. Stated AFTER the groupings,
        // because restoring a value the walk WITHHELD also clears that marking, and a grouped
        // clause's own `@sensitive` guard has to see the marking as the walk recorded it.
        let restored = if stated.restores_elided_values {
            quoting_the_whole_submitted_value(violation.clone(), &echo)
        } else {
            violation.clone()
        };
        let quoted = quoting_the_submitted_collection(restored, echo);
        let restated = as_stated(&violation, quoted, &mut submitted, stated.entry_order);
        let violation = if restated.value == violation.value {
            violation
        } else {
            restated_a_clause = true;
            restated
        };
        clauses.push((stated.clause)(&violation));
        violations.push(violation);
    }
    // A map's KEYS are the one constraint class the walk above never reports, so the members
    // whose keys this service holds to a declared set are checked against the map the request
    // carried — after the walk's own clauses, which are about members it did report.
    for (member, clause) in map_key_clauses(stated.map_keys, &mut submitted, &declaring, stated) {
        restated_a_clause = true;
        // The envelope and the status come from the framework's refusal channel, which reads
        // the violation list: a key finding is about a member the walk reported none for, so
        // it travels with the same placeholder
        // ([`crate::validation_message::map_key_requirements_refusal`] states one too) and
        // the clause above is what the message carries.
        violations.push(Violation {
            path: member,
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        });
        clauses.push(clause);
    }
    if !restated_a_clause {
        return None;
    }
    // Every other clause is this service's own sentence over the violation as stated — the
    // framework's, where the service words none of its own ([`framework_clause`]) — and the
    // envelope over them is the framework's, so the only differences from the refusal that
    // channel would have rendered are the collection a clause about a collection quotes and
    // the member a clause about a map's values is stated at.
    let message = envelope_over(&clauses)?;
    // ...and the refusal they travel in is this service's own where it words one: a member
    // refused by its own surface carries that surface's code whether or not this layer
    // restated a clause beside it.
    let refused = match stated.refusal {
        Some(worded) => worded(&violations, &clauses)?,
        None => Refused {
            code: stated.refusal_code.to_string(),
            message,
        },
    };
    Some(svc.definition().refusal_response(
        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
        Some(refused),
        req,
    ))
}

/// The COLLECTION member a violation's path names a scalar ELEMENT of, or `None` for a path
/// that names none.
///
/// The walk reports a list element at `<collection>.<1-based position>.member`
/// ([`list_of_element`]) and a map ENTRY at `<map member>.<key>.member`, so the spelling alone
/// cannot tell the two apart: a key written in digits is spelled exactly like a position.
/// WHICH of the two a member is, is a property of the MODEL, and that is what is read here
/// ([`declares_map_member`], the one reading of what a member IS) — otherwise one constraint
/// on one member would be answered with two differently shaped refusals, the one a caller gets
/// decided by the text of their own key.
///
/// The member is looked up by its OWN name ([`declaring_member`], the last step of its path),
/// because a nested collection is declared by the structure that holds it rather than by the
/// operation's input.
fn element_of<'p>(path: &'p str, declaring: &[&'static Schema]) -> Option<&'p str> {
    let collection = list_of_element(path)?;
    (!declares_map_member(declaring, declaring_member(collection))).then_some(collection)
}

/// The COLLECTION member `violation` belongs to and the clause stated at it, or `None` when
/// `violation` is not a scalar ELEMENT's.
///
/// THREE facts have to hold together before a clause is stated, and each is read rather than
/// assumed: the path names an element of a member no handed-over shape declares a MAP
/// ([`element_of`]), those shapes declare that member with a constraint set for its elements
/// ([`element_constraint_set`], which reads the element constraints codegen attaches to a
/// collection member and nothing else, so no scalar and no structure member can match), and
/// the collecting walk rendered the collection that member held — `lists`, the collections
/// that walk collected from THIS request, keyed by the member path it reports each at, under
/// every bound it states on what one clause may quote. A collection it did not render in full
/// is not there at all, so a clause can never state a collection the caller did not send.
///
/// The requirement is the element shape's WHOLE declared set, not the one constraint that
/// happened to fail: every element of one collection has to satisfy the same set, so one
/// offending collection is ONE validation error however many of its elements, or of one
/// element's constraints, were broken.
fn element_clause(
    violation: &Violation,
    lists: &HashMap<String, String>,
    declaring: &[&'static Schema],
    pattern: PatternRendering,
) -> Option<(String, String)> {
    // A member whose value this service never discloses is quoted nowhere: the walk renders
    // no such value, so there is nothing to state the collection from.
    if violation.sensitive {
        return None;
    }
    let collection = element_of(&violation.path, declaring)?;
    let declared = element_constraint_set(declaring, declaring_member(collection))?;
    let quoted = lists.get(collection)?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| stated_requirement(kind, pattern, in_declared_value_order))
        .collect();
    Some((
        collection.to_string(),
        collection_clause(
            collection,
            Some(quoted),
            &element_set_requirement(&requirements),
        ),
    ))
}

/// The clause each declared map member whose KEYS the request broke earns, paired with that
/// member — empty for a request whose every key is inside its declared set.
///
/// The CHECK is made here because no walk ahead of a handler makes it ([`StatedMapKeys`]):
/// each key the request carried at that member is held to the key shape's `@length` — counted
/// in characters, as Smithy counts a string's length — and to its `@pattern`, decided the way
/// every other value of this tree is held to one
/// ([`crate::unapplied_patterns::modelled_pattern_admits`]).
///
/// One clause per offending MAP, naming the map the request carried and the key shape's whole
/// declared set, so a map with several keys outside it is ONE validation error. A member the
/// request carries no map of strings at earns none: there is no map to hold to a set.
///
/// Where the service states the VALUELESS clause ([`StatedClause::checking_map_keys_stating`])
/// the keys are read ON THEIR OWN instead, so a map whose values this layer does not render —
/// a map of STRUCTURES — is held to its key set too: the keys are what the check needs, and the
/// clause states no value to render.
///
/// A member THIS operation's shapes do not declare a map is not read at all: a service names
/// the map members of its whole model here, and the body is read only where the operation in
/// front of it declares the member the set belongs to ([`declares_map_member`], the one reading
/// of what a member IS) — so a key set cannot be applied to another operation's member of the
/// same name, and no request pays for a parse that could find nothing.
fn map_key_clauses(
    declared: &[StatedMapKeys],
    submitted: &mut SubmittedMaps<'_>,
    declaring: &[&'static Schema],
    stated: &StatedClause,
) -> Vec<(String, String)> {
    declared
        .iter()
        .filter_map(|keys| {
            if !declares_map_member(declaring, declaring_member(keys.member)) {
                return None;
            }
            let quoted = if stated.map_keys_quoted {
                let entries = submitted.of_path(keys.member)?;
                if entries.iter().all(|(key, _)| keys.admits(key)) {
                    return None;
                }
                let pairs = (stated.entry_order)(entries)?;
                Some(quoted_echo_up_to(&rendered_map(&pairs), MAX_RESTORED_ECHO).into_owned())
            } else {
                let submitted_keys = submitted.keys_of_path(keys.member)?;
                if submitted_keys.iter().all(|key| keys.admits(key)) {
                    return None;
                }
                None
            };
            Some((keys.member.to_string(), keys.clause(quoted.as_deref(), stated)))
        })
        .collect()
}

impl StatedMapKeys {
    /// Whether `key` is inside the set the model declares for this member's keys: within the
    /// `@length` bounds, counted in characters as Smithy counts a string's length, and
    /// admitted by the `@pattern` where one is declared.
    ///
    /// `pub` so a service's own suite can pin the set it states against the check that really
    /// runs, rather than against a second derivation of it.
    #[must_use]
    pub fn admits(&self, key: &str) -> bool {
        let length = key.chars().count() as i64;
        if length < self.min_length || length > self.max_length {
            return false;
        }
        self.pattern.is_none_or(|pattern| {
            crate::unapplied_patterns::modelled_pattern_admits(pattern, key)
        })
    }

    /// The clause a map at this member whose keys are not all admitted is refused with: the
    /// member, the whole set a key has to satisfy, and `quoted` — the map the request carried,
    /// for the service whose clause quotes it, and `None` for the one whose clause states the
    /// member and the requirement alone ([`StatedClause::checking_map_keys_stating`]).
    ///
    /// The sentence, the bracketed set and its order are the tree's shared ones
    /// ([`map_key_clause_quoting`]); what this adds is the expression rendering the service
    /// stated.
    #[must_use]
    fn clause(&self, quoted: Option<&str>, stated: &StatedClause) -> String {
        map_key_clause_quoting(
            self.member,
            quoted,
            self.min_length,
            self.max_length,
            self.pattern
                .map(|pattern| (stated.map_key_patterns)(pattern))
                .as_deref(),
        )
    }
}

/// The MAP member `violation` belongs to and the clause stated at it, or `None` when
/// `violation` is not a map VALUE's.
///
/// A map entry's value is reported by the framework at `<map member>.<key>`, so the member
/// is that path's first segment and the key is everything after it (a key may itself carry a
/// `.`). THREE facts have to hold together before a clause is stated, and each is read
/// rather than assumed:
///
/// * the operation's input declares that member with a constraint set for its
///   collection's elements/values ([`element_constraint_set`], which reads the element
///   constraints codegen attaches to a collection member and nothing else, so no scalar and
///   no structure member can match);
/// * the REQUEST carried that member as an object of strings, in which
/// * `<key>` is one of the keys.
///
/// So a nested structure member whose own name happens to collide with a key keeps the
/// framework's clause, and a LIST — whose element path is `<list>.<position>.member` and
/// whose body is an array — never reaches here.
///
/// The value half is the whole map the request carried, in the order that service states
/// entries in, exactly as a clause about that same member's own `@length` quotes it
/// ([`as_stated`]): a clause quotes the value held at the member it names.
fn map_value_clause(
    violation: &Violation,
    submitted: &mut SubmittedMaps<'_>,
    input_schema: &'static Schema,
    pattern: PatternRendering,
    order: MapEntryOrder,
) -> Option<(String, String)> {
    stated_map_value_clause(
        violation,
        submitted,
        &[input_schema],
        pattern,
        order,
    )
}

/// The clause each of `violations` earns as a MAP VALUE's, keyed by the member path that
/// earned it — for a service that words its constraint refusal in its own PRE-DISPATCH layer
/// rather than through [`QuotingSubmittedCollections`], and whose recordings show a
/// constraint broken by one of a map's values stated at the MAP MEMBER.
///
/// A violation that is not a map value's contributes no entry, which is what such a layer
/// keeps the framework's own per-entry clause for
/// ([`crate::validation_message::aws_validation_refusal_over_collections_quoting`], the
/// renderer this is handed to). The rule, the sentence, the set read off `input_schemas` and
/// every bound on what one clause may quote are [`stated_map_value_clause`]'s, so a
/// pre-dispatch layer and the wrapper cannot word one map two ways; the request is read at
/// most once per member path and for at most [`MAX_PARSED_PATHS`] paths, so the parses one
/// refusal performs stay bounded by constants.
///
/// Two entries of one map earn the SAME clause — it names the member, the whole map and the
/// whole set — so a renderer stating the clauses once per distinct text states one
/// validation error for one offending map. That is also why the clause is BUILT once per
/// map member here and reused for every further violation under it
/// ([`member_clause`]): the walk can report one violation per ENTRY of an offending map, so
/// rendering the whole map inside the per-violation loop would be work one request chooses
/// twice over — in its body's length and in its entry count. With the clause built per
/// member, the renderings one refusal performs are bounded by the map members it names (at
/// most [`MAX_PARSED_PATHS`], the same bound that caps the parses) and the clauses it
/// returns by [`crate::validation::MAX_VIOLATIONS`], the ceiling the framework's own walk
/// collects under.
#[must_use]
pub fn stated_map_value_clauses(
    violations: &[Violation],
    req: &RtRequest,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
) -> HashMap<String, String> {
    stated_map_value_clauses_quoting(
        violations,
        req,
        input_schemas,
        pattern,
        order,
        MapQuoting::shared(),
    )
}

/// [`stated_map_value_clauses`], with what a grouped clause quotes of the map — and whether
/// a map the model MARKS earns one — stated by the SERVICE ([`MapQuoting`]).
///
/// The rule, the sentence, the set read off `input_schemas`, the per-member caching and the
/// bound on how many paths one refusal reads the body for are the same body
/// [`stated_map_value_clauses`] runs, so the two cannot word one map differently: `quoting`
/// decides the echo CEILING and whether a marked map is stated at all, and nothing else.
#[must_use]
pub fn stated_map_value_clauses_quoting(
    violations: &[Violation],
    req: &RtRequest,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
    quoting: MapQuoting,
) -> HashMap<String, String> {
    stated_clauses_within(
        violations,
        req,
        input_schemas,
        pattern,
        order,
        quoting,
        TOP_LEVEL_MAP_MEMBER,
        StatedValueSet::declared(),
    )
}

/// [`stated_map_value_clauses`], with what this service states about the nested SET beyond
/// the constraints the value shape declares ([`StatedValueSet`]).
///
/// For a service whose recordings show an enumerated type's values in an order other than the
/// model's, or the presence requirement a non-sparse map's values carry after the declared
/// constraints — the same choices it already makes for a clause about a member the walk
/// reported, so a set nested in a grouped clause reads exactly like one stated there.
/// Everything else is the same body [`stated_map_value_clauses`] runs, so the two cannot word
/// one map differently.
#[must_use]
pub fn stated_map_value_clauses_stating(
    violations: &[Violation],
    req: &RtRequest,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
    set: StatedValueSet,
) -> HashMap<String, String> {
    stated_clauses_within(
        violations,
        req,
        input_schemas,
        pattern,
        order,
        MapQuoting::shared(),
        TOP_LEVEL_MAP_MEMBER,
        set,
    )
}

/// How deep below an operation's input the entry points above look for a map member: ONE
/// step, which is the member a clause at the top level of the body names.
const TOP_LEVEL_MAP_MEMBER: usize = 1;

/// [`stated_map_value_clauses`], for a service whose constrained-value map is declared on a
/// member of a NESTED structure rather than on the operation's input.
///
/// The walk reports an offending entry of such a map at `<member>.….<map member>.<key>`, and
/// a path cannot say which of its steps is the map and which the caller's own key — so
/// `deepest_member` is how many steps of a path may be the MEMBER, which a service reads off
/// its model. The SHORTEST prefix that names a declared collection member whose map the
/// request really carried that entry under is the one a clause is stated at, so a key that
/// itself carries a `.` is still read as the key it is.
///
/// Everything else is the same body [`stated_map_value_clauses`] runs, so a nested map and a
/// top-level one cannot be worded differently: the same sentence, the same set read off
/// `input_schemas`, the same `@sensitive` withholding, the same per-member caching and the
/// same bound on how many paths one refusal reads the body for.
///
/// The set is read off the shapes by the member's OWN name ([`declaring_member`]), which a
/// flat list of shapes is all that can be looked up — so `input_schemas` may name shapes whose
/// same-named members target the same map shape, and nothing beyond that is assumed of them.
#[must_use]
pub fn stated_map_value_clauses_below(
    violations: &[Violation],
    req: &RtRequest,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
    deepest_member: usize,
) -> HashMap<String, String> {
    stated_clauses_within(
        violations,
        req,
        input_schemas,
        pattern,
        order,
        MapQuoting::shared(),
        deepest_member,
        StatedValueSet::declared(),
    )
}

/// [`stated_map_value_clauses_below`], with what a grouped clause quotes of the map — and
/// whether a map the model MARKS earns one — stated by the SERVICE ([`MapQuoting`]) as well.
///
/// The two choices are independent — how deep below the input the map is declared, and what a
/// clause about it quotes — so a service that makes both states them together here rather than
/// losing one of them. Everything else is [`stated_map_value_clauses_below`]'s: the same
/// sentence, the same set read off `input_schemas`, the same `@sensitive` withholding, the
/// same per-member caching and the same bound on how many paths one refusal reads the body
/// for.
#[must_use]
pub fn stated_map_value_clauses_quoting_below(
    violations: &[Violation],
    req: &RtRequest,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
    quoting: MapQuoting,
    deepest_member: usize,
) -> HashMap<String, String> {
    stated_clauses_within(
        violations,
        req,
        input_schemas,
        pattern,
        order,
        quoting,
        deepest_member,
        StatedValueSet::declared(),
    )
}

/// The ONE body every entry point above runs, over member paths of at most `deepest_member`
/// steps.
#[allow(clippy::too_many_arguments)]
fn stated_clauses_within(
    violations: &[Violation],
    req: &RtRequest,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
    quoting: MapQuoting,
    deepest_member: usize,
    set: StatedValueSet,
) -> HashMap<String, String> {
    let mut submitted = SubmittedMaps::of(req);
    // What each map member earns, built the first time a violation names it — the NEGATIVE
    // answer included, so a member no clause can be stated at is decided once too.
    let mut stated: HashMap<String, Option<MemberClause>> = HashMap::new();
    let mut clauses: HashMap<String, String> = HashMap::new();
    for violation in violations.iter().take(crate::validation::MAX_VIOLATIONS) {
        // A violation the walk marked `@sensitive` earns none unless the service states
        // one for a marked map: such a member is one the service never discloses, so the
        // map it sat in is quoted nowhere — either the framework's own per-entry clause,
        // which states no value at all, or the grouped clause with its value half dropped.
        if violation.sensitive && !quoting.states_marked_maps {
            continue;
        }
        for (member, key) in entries_of(&violation.path, deepest_member) {
            if !stated.contains_key(&member) {
                let built = member_clause(
                    &member,
                    &mut submitted,
                    input_schemas,
                    pattern,
                    order,
                    quoting,
                    set,
                );
                stated.insert(member.clone(), built);
            }
            let Some(Some(member_clause)) = stated.get(&member) else {
                continue;
            };
            // The key half stays per violation: a clause is stated only for an entry the
            // REQUEST carried under that member, which is a set lookup rather than a scan of
            // the map once per violation.
            if member_clause.keys.contains(&key) {
                let stated_clause = if violation.sensitive && !quoting.quotes_marked_values {
                    &member_clause.withheld
                } else {
                    &member_clause.clause
                };
                clauses.insert(violation.path.clone(), stated_clause.clone());
                break;
            }
        }
    }
    clauses
}

/// The `(map member path, entry key)` pairs `path` could name, shortest member path first
/// and at most `deepest_member` of them.
///
/// [`entry_of`] is this for a member path of ONE step; the difference is only how many of a
/// path's steps may belong to the member, which no path can say for itself.
fn entries_of(path: &str, deepest_member: usize) -> Vec<(String, String)> {
    let segments: Vec<&str> = path.split('.').collect();
    (1..segments.len().min(deepest_member + 1))
        .map(|depth| (segments[..depth].join("."), segments[depth..].join(".")))
        .collect()
}

/// What one MAP member earns: the clause stated at it, and the keys the request carried
/// under it — which is what decides whether a violation reported below that member belongs
/// to an entry the request actually sent.
struct MemberClause {
    /// The clause, identical for every violation under this member.
    clause: String,
    /// The same clause with its value half dropped, for a violation the walk WITHHELD the
    /// value of: the member and the requirement alone, the map quoted nowhere.
    withheld: String,
    /// The keys the request's own map carried, as a set.
    keys: HashSet<String>,
}

/// The clause stated at the map member `member` and the keys its map carried, or `None`
/// when no clause can be stated there — the ONE place that clause is built, whichever layer
/// states it.
///
/// THREE facts have to hold together, and each is read rather than assumed: the operation's
/// input declares that member with a constraint set for its collection's values
/// ([`element_constraint_set`], looked up by the member's OWN name, which is the last step of
/// its path — a nested member is declared by the shape that holds it and not by the input),
/// the REQUEST carried that member as a map of strings, and the service states an order for
/// its entries. The whole map renders ONCE here, so a refusal renders at most one map per
/// member it names.
fn member_clause(
    member: &str,
    submitted: &mut SubmittedMaps<'_>,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
    quoting: MapQuoting,
    set: StatedValueSet,
) -> Option<MemberClause> {
    let declared = element_constraint_set(input_schemas, declaring_member(member))?;
    let entries = submitted.of_path(member)?;
    let keys: HashSet<String> = entries.iter().map(|(key, _)| key.clone()).collect();
    let pairs = order(entries)?;
    let mut requirements: Vec<String> = declared
        .iter()
        .map(|kind| stated_requirement(kind.clone(), pattern, set.values))
        .collect();
    // The value's OWN requirement, after the ones its shape declares: an entry of a map that is
    // not `@sparse` carries a value, which is a requirement of the ENTRY rather than of the
    // shape and is therefore not among the declared constraints. WHICH value shapes state it is
    // the service's recorded fact ([`StatedPresence`]), asked about those declared constraints.
    if (set.states_presence)(&declared) {
        requirements.push(requirement(ViolationKind::MissingRequiredMember));
    }
    let requirement = map_value_set_requirement(&requirements);
    Some(MemberClause {
        clause: format!(
            "Value '{}' at '{member}' failed to satisfy constraint: {requirement}",
            quoted_echo_up_to(&rendered_map(&pairs), quoting.held_to),
        ),
        withheld: collection_clause(member, None, &requirement),
        keys,
    })
}

/// The MAP member `violation` belongs to and the clause stated at it, or `None` when
/// `violation` is not a map VALUE's.
///
/// The clause and every guard around it are [`member_clause`]'s; this is the per-violation
/// half — the `@sensitive` withholding the walk applied, and whether the entry the
/// violation names is one the request carried.
fn stated_map_value_clause(
    violation: &Violation,
    submitted: &mut SubmittedMaps<'_>,
    input_schemas: &[&'static Schema],
    pattern: PatternRendering,
    order: MapEntryOrder,
) -> Option<(String, String)> {
    if violation.sensitive {
        return None;
    }
    let (member, key) = entry_of(&violation.path)?;
    let stated = member_clause(
        member,
        submitted,
        input_schemas,
        pattern,
        order,
        MapQuoting::shared(),
        StatedValueSet::declared(),
    )?;
    stated
        .keys
        .contains(key)
        .then_some((member.to_string(), stated.clause))
}

/// The member and the entry KEY a path of the form `<member>.<key>` names, or `None` for a
/// path with no step at all. The key is everything after the FIRST step, because a map key
/// may itself carry a `.`.
fn entry_of(path: &str) -> Option<(&str, &str)> {
    path.split_once('.')
}

/// The name the SHAPE that holds it declares a member path under: its last step, since a
/// member schema carries its own traits and a nested member is declared by the structure
/// that holds it rather than by the operation's input. A one-step path is its own name.
///
/// The LAST step alone, which is what the lookup it feeds can use: `element_constraint_set`
/// reads a member off a flat list of shapes and has no path to walk. So a caller that passes
/// a member depth past one ([`stated_map_value_clauses_below`]) may hand over only shapes
/// whose same-named members target the same map shape — which is what makes the set read for
/// `<nested>.<member>` known to be the set of the member the clause quotes. That holds for one
/// shape per name, and for the case this bound exists for: one map shape reached through
/// several documents of one service. Two shapes declaring one name with DIFFERENT value
/// bounds would need the whole path walked instead, and `element_constraint_set` already
/// answers `None` where two of the handed-over shapes disagree.
///
/// `pub` because the same step is taken wherever a nested collection's set is looked up: a
/// service that states a grouped clause at a LIST member nested inside a structure
/// (`service-com-amazonaws-ses-simpleemailservice`) reads the declaring shape's member by
/// this same last step, and a second spelling per crate is how one reading comes to differ
/// between two of them.
#[must_use]
pub fn declaring_member(member: &str) -> &str {
    member.rsplit_once('.').map_or(member, |(_, leaf)| leaf)
}

/// One constraint of a collection's element/value shape as a clause states it: the
/// framework's own words for the class ([`requirement`]), with a `@pattern` rendered as the
/// service renders one and an enumerated type's value set LISTED as it lists one — so a
/// requirement nested into a map clause reads exactly like one a reported member gets.
///
/// `pub` for the reason [`declaring_member`] is: a service that nests the set in a clause of
/// its OWN ([`crate::validation_message::element_set_requirement`], over the constraints
/// [`crate::validation_message::element_constraint_set`] reads off the model) states each
/// requirement of that set with the same two renderings, and a sentence re-derived per crate
/// is how one constraint comes to be worded two ways.
#[must_use]
pub fn stated_requirement(
    kind: ViolationKind,
    pattern: PatternRendering,
    values: ValueSetOrder,
) -> String {
    match kind {
        ViolationKind::Pattern(expression) => {
            requirement(ViolationKind::Pattern(pattern(&expression)))
        }
        ViolationKind::EnumValue(declared) => {
            requirement(ViolationKind::EnumValue(values(&declared)))
        }
        other => requirement(other),
    }
}

/// `quoted` — the shared rendering of the collection `violation` is about — with a MAP's
/// entries restated in the order the service states them (`order`) rather than in the key
/// order the built input leaves them in.
///
/// Only the ORDER changes: the entries, the braces and the `<key>=<value>` form are the
/// shared rendering's ([`rendered_map`]), and the restated map is taken only when it
/// renders to exactly the length the shared walk had already decided to carry — the same
/// entries in another order, and therefore the same bytes. See the module header for every
/// guard that keeps `quoted` instead.
fn as_stated(
    violation: &Violation,
    quoted: Violation,
    submitted: &mut SubmittedMaps<'_>,
    order: MapEntryOrder,
) -> Violation {
    let Some(rendered) = quoted.value.as_deref() else {
        return quoted;
    };
    let Some(restated) = restated_map(violation, submitted, order) else {
        return quoted;
    };
    if restated.len() != rendered.len() {
        return quoted;
    }
    Violation {
        value: Some(restated),
        ..quoted
    }
}

/// `violations` with every clause about a MAP member quoting the map `req` carried, in the
/// order the service states one (`order`), where the validating walk stored its own summary
/// of that map's SIZE.
///
/// For a service that words its constraint refusal in its own PRE-DISPATCH layer rather
/// than through [`QuotingSubmittedCollections`]: such a layer holds the request, which is
/// where the entry order still is, but it has no echo to restate from — the shared walk
/// renders a map it reaches as the built input's own unordered map, so a clause about one
/// arrives carrying `<n> entries`, which is not a value any caller sent. This quotes it
/// from the body instead, under [`crate::validation::quoted_echo`]'s ceiling, which is the
/// same ceiling the shared walk quotes one clause to.
///
/// Everything but the order is this module's, exactly as for the wrapper: the guards
/// ([`restated_map`]), the rendering ([`rendered_map`]) and the reading
/// ([`submitted_map_entries_at`]) — so a pre-dispatch layer and the wrapper cannot word one
/// collection two ways. The request is read at most once per member path asked for and for
/// at most [`MAX_PARSED_PATHS`] paths ([`SubmittedMaps`]), so the parses one refusal
/// performs are bounded by constants rather than by the violation count a request chooses.
#[must_use]
pub fn quoting_submitted_maps(
    violations: Vec<Violation>,
    req: &RtRequest,
    order: MapEntryOrder,
) -> Vec<Violation> {
    let mut submitted = SubmittedMaps::of(req);
    violations
        .into_iter()
        .map(|violation| {
            match restated_map(&violation, &mut submitted, order) {
                Some(restated) => Violation {
                    value: Some(crate::validation::quoted_echo(&restated).into_owned()),
                    ..violation
                },
                None => violation,
            }
        })
        .collect()
}

/// The MAP the request carried at the member `violation` names, rendered in `order` — or
/// `None` for a clause this states nothing about.
///
/// The one place the guards live, so the two restating paths above cannot disagree about
/// which clause is a map's and which map is the one it is about: the clause has to be a
/// `@length` one whose stored value IS the walk's rendering of a map's size
/// ([`map_entry_count`]), the request has to carry a map of strings at that member's path,
/// its entry count has to be the one the walk counted, and the service's own rule has to
/// state an order for those entries.
fn restated_map(
    violation: &Violation,
    submitted: &mut SubmittedMaps<'_>,
    order: MapEntryOrder,
) -> Option<String> {
    if !matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    ) {
        return None;
    }
    let entries = map_entry_count(violation.value.as_deref()?)?;
    let held = submitted.of_path(&violation.path)?;
    if held.len() != entries {
        return None;
    }
    let ordered = order(held)?;
    Some(rendered_map(&ordered))
}

/// `rendered` — how the shared walk rendered each member POSITION of one request — with every
/// MAP rendering restated in the order the service states a map's entries in (`order`).
///
/// What it is for: the shared walk renders a map from the BUILT input, which holds its entries
/// in no order of its own, so it can only state one map in key order; the order the request
/// wrote is still in the request, which this layer has. A map of STRINGS is restated from the
/// body itself ([`quoting_submitted_maps`]) — this is the other kind, a map whose VALUES the
/// walk had to render (a list, a structure, a list of them), whose entries are rebuilt from
/// the renderings that walk recorded for them, one per entry, at the path it reports each
/// entry's value under.
///
/// Only the ORDER changes, under the same guard [`as_stated`] applies: the restated map is
/// taken only when it renders to exactly the length the walk's own rendering had — the same
/// entries in another order, and therefore the same bytes — so this can never enlarge what one
/// clause quotes. A rendering this states nothing about is handed back exactly as the walk
/// built it: one that is not a map's, one whose member the body carries no map at, one whose
/// entry count differs from the one the walk rendered, one whose entries the walk recorded no
/// rendering for, and an order the service's own rule declines to state. The body is read at
/// most once per member path and for at most [`MAX_PARSED_PATHS`] paths, so the parses one
/// refusal performs stay bounded by constants.
#[must_use]
pub fn renderings_in_stated_order(
    rendered: HashMap<String, String>,
    req: &RtRequest,
    order: MapEntryOrder,
) -> HashMap<String, String> {
    let mut submitted = SubmittedMaps::of(req);
    rendered
        .iter()
        .filter_map(|(position, rendering)| {
            let restated = restated_rendered_map(position, rendering, &rendered, &mut submitted, order)?;
            Some((position.clone(), restated))
        })
        .collect::<Vec<(String, String)>>()
        .into_iter()
        .fold(rendered, |mut rendered, (position, restated)| {
            rendered.insert(position, restated);
            rendered
        })
}

/// The map rendered at `position` restated in `order`, or `None` for a position this states
/// nothing about.
///
/// The entries are the renderings the walk recorded for the map's own entries, which it
/// reports at `<position>.<key>.member` (`aws_smithy_schema_server::constraints::path::entry`
/// spells that step), keyed by the keys the REQUEST wrote, in the order it wrote them. So a
/// key the body does not carry, or an entry the walk rendered nothing for, leaves the walk's
/// own rendering in place rather than quoting a map missing a part of itself.
fn restated_rendered_map(
    position: &str,
    rendering: &str,
    rendered: &HashMap<String, String>,
    submitted: &mut SubmittedMaps<'_>,
    order: MapEntryOrder,
) -> Option<String> {
    // A map's rendering, and nothing else, opens and closes with the braces `rendered_map`
    // writes — so no body is read for a list's rendering or a structure's.
    if !(rendering.starts_with('{') && rendering.ends_with('}')) {
        return None;
    }
    let keys: Vec<String> = submitted.keys_of_path(position)?.to_vec();
    let entries: Vec<(String, String)> = keys
        .into_iter()
        .map(|key| {
            let held = rendered.get(&format!("{position}.{}", path::entry(&key)))?;
            Some((key, held.clone()))
        })
        .collect::<Option<Vec<_>>>()?;
    let ordered = order(&entries)?;
    let restated = rendered_map(&ordered);
    (restated.len() == rendering.len()).then_some(restated)
}

/// The most distinct member paths ONE refusal reads the body for.
///
/// The parse count has to be bounded by the MODEL and not by the request, and a clause's
/// member path is not always the model's: a constraint broken by one of a map's VALUES is
/// reported at `<map member>.<key>`, where the key is the caller's own text, so a request
/// can present as many distinct paths as it sent entries. This is that bound — well above
/// the map members any emulated input declares, and a constant — so a refusal reads the
/// body a fixed number of times whatever a request chooses. A path past it is answered as
/// a member no map was found at, which keeps the validating walk's own rendering.
const MAX_PARSED_PATHS: usize = 16;

/// How many STEPS of one member path this reader descends through the body, at most.
///
/// The depth has to be bounded by the MODEL and not by the request, for the same reason
/// [`MAX_PARSED_PATHS`] bounds the count: a clause's path is not always the model's — a
/// constraint broken by one of a map's VALUES is reported at `<map member>.<key>`, the key
/// is the caller's own text and may itself carry a `.`, and [`SubmittedMaps::of_path`]
/// splits the whole path on `.` — so the number of steps a path presents is request-shaped,
/// while each step is one level of descent into the body. This is that bound — well above
/// the deepest member path an emulated input declares (`probes.1.member.packetSize` is
/// four), and a constant — so one read descends a fixed depth whatever a request chooses. A
/// path past it is answered as a member no map was found at, which keeps the validating
/// walk's own rendering, exactly as a path past the count is.
const MAX_PATH_STEPS: usize = 8;

/// The maps the REQUEST carried, each read at most ONCE however many clauses ask for it,
/// and at most [`MAX_PARSED_PATHS`] of them read at all.
///
/// Why it exists: a clause is restated per VIOLATION, and the walk can report one violation
/// per element of a collection, so reading the body inside that loop would re-parse the whole
/// body once per clause — work one request chooses twice over, in its body's length and in
/// its violation count. Here the answer for a member path is remembered the first time it is
/// asked for, the NEGATIVE answer included (a path the body does not carry a map of strings
/// at is never re-read), and only [`MAX_PARSED_PATHS`] paths are read at all — so both the
/// parses one refusal performs and the keys it retains are bounded by constants rather than
/// by anything the request chooses.
struct SubmittedMaps<'r> {
    /// The buffered request body, already read and deserialized once by the shared walk
    /// before this layer looks at it.
    body: &'r [u8],
    /// What the body holds at each member path asked for so far, `None` for a path this
    /// layer found no map of strings at. At most [`MAX_PARSED_PATHS`] entries.
    read: HashMap<String, Option<Vec<(String, String)>>>,
    /// The KEYS the body holds at each member path asked for so far, `None` for a path it
    /// carries no map at. Held beside `read` and under the same budget: a map whose values
    /// are not strings has keys this layer can still state, and a clause about one asks for
    /// those alone ([`Self::keys_of_path`]).
    keys: HashMap<String, Option<Vec<String>>>,
    /// How many more distinct paths this refusal may read the body for.
    budget: usize,
}

impl<'r> SubmittedMaps<'r> {
    /// Read `req`'s body lazily: nothing is parsed until a clause asks for a member.
    #[must_use]
    pub fn of(req: &'r RtRequest) -> Self {
        Self {
            body: req.body().bytes().unwrap_or_default(),
            read: HashMap::new(),
            keys: HashMap::new(),
            budget: MAX_PARSED_PATHS,
        }
    }

    /// The keys the map at `path` carried, in the order the request wrote them, whatever
    /// KIND of value each entry held — or `None` when the body carries no map there, and
    /// `None` for every path past this refusal's [`MAX_PARSED_PATHS`] reads.
    ///
    /// The same lazy, bounded, once-per-path reading [`Self::of_path`] makes, over the reader
    /// for a map whose values this layer does not render ([`submitted_map_keys_at`]).
    fn keys_of_path(&mut self, path: &str) -> Option<&[String]> {
        if !self.keys.contains_key(path) {
            if self.budget == 0 {
                return None;
            }
            self.budget -= 1;
            let steps: Vec<&str> = path.split('.').collect();
            let read = submitted_map_keys_at(self.body, &steps);
            self.keys.insert(path.to_string(), read);
        }
        self.keys.get(path)?.as_deref()
    }

    /// The entries the member at `path` carried, in the order the request wrote them, or
    /// `None` when the body carries no map of strings there — and `None` for every path
    /// past this refusal's [`MAX_PARSED_PATHS`] reads, without reading the body again.
    ///
    /// `path` is the member path a clause is stated at, so a map declared on a nested
    /// structure member is reached at the dotted path it is reported under
    /// ([`submitted_map_entries_at`]) and a top-level one at its own name.
    fn of_path(&mut self, path: &str) -> Option<&[(String, String)]> {
        if !self.read.contains_key(path) {
            if self.budget == 0 {
                return None;
            }
            self.budget -= 1;
            let steps: Vec<&str> = path.split('.').collect();
            let read = submitted_map_entries_at(self.body, &steps);
            self.read.insert(path.to_string(), read);
        }
        self.read.get(path)?.as_deref()
    }
}

/// The entries the request's `member` carried, in the order its body wrote them, or `None`
/// when the body is not a structure, carries no such member, or carries one that is not a
/// map of strings.
///
/// A JSON body is read by `serde_json`'s own parser, through `serde`'s deserializer seam, and
/// a CBOR one by the CBOR implementation the framework's own codec for that protocol is built
/// on ([`read_member_entries`]): nothing here reads the body's bytes itself. The seam is what
/// keeps the ORDER, which a parse into a `Value` would not — that type holds its members in a
/// map of its own.
///
/// It reads the body the server has already buffered and the framework has already
/// deserialized into the operation's input, over the one member a clause is about and
/// skipping every other without building it, so it adds no growth a request can drive
/// beyond that one parse; and what it produces is only used while it renders to the length
/// the shared walk's own bounds had already admitted (see [`as_stated`]).
///
/// The member is matched without regard to case because a violation names it in the
/// lowerCamel path the framework states a clause at, while the body carries the wire name
/// the model declares. A model that declared two members of one shape differing only in
/// case would make the first one the body carries the one read.
#[must_use]
pub fn submitted_map_entries(body: &[u8], member: &str) -> Option<Vec<(String, String)>> {
    submitted_map_entries_at(body, &[member])
}

/// The entries the request carried at `path` — the member names from the body's root down
/// to the map, as the dotted member path a clause is stated at spells them — in the order
/// its body wrote them, or `None` when the body does not carry a map of strings there.
///
/// [`submitted_map_entries`] is this over a path of one step, which is the member a clause
/// at the TOP level of the body names; a map declared on a nested structure member is
/// reported at `<member>.<member>.…`, and that is the whole difference. Every guard, the
/// parser seam that keeps the order and the case-insensitive matching of a member are the
/// same, and so is the one parse per question: the members not on the path are skipped
/// without being built.
#[must_use]
pub fn submitted_map_entries_at(body: &[u8], path: &[&str]) -> Option<Vec<(String, String)>> {
    read_member_entries(body, path, AdmittedValues::StringsOnly)
}

/// [`submitted_map_entries_at`] over a map whose values are SCALARS of any kind: a string as
/// sent, and a number or a boolean as the document wrote it.
///
/// For a clause about a map whose VALUE SHAPE is not a string — a map of doubles under a
/// `@range`, say — which the reader above answers `None` for, because a clause quoting a map
/// may never quote one it read only part of. Everything else is that reader's: the same
/// parser seam keeping the document's order, the same case-insensitive matching of a member,
/// the same single parse per question, and the same `None` for a member the body carries no
/// map of scalars at. How a value is RENDERED into a clause belongs to the service that
/// states it, because the form a value is written in is that value's own shape's.
#[must_use]
pub fn submitted_scalar_map_entries_at(
    body: &[u8],
    path: &[&str],
) -> Option<Vec<(String, String)>> {
    read_member_entries(body, path, AdmittedValues::Scalars)
}

/// The KEYS the map at `path` holds, in the order the request wrote them, whatever KIND of
/// value each entry carries.
///
/// For a clause about a map whose VALUE SHAPE is a STRUCTURE — the third map a `@length`
/// reaches, which both readers above answer `None` for because neither renders a value of
/// that kind. The entries of such a map are still the caller's own: each is a key the
/// request chose, and what the printed VALUE beside it is belongs to the service stating
/// the clause, because that form is a property of the layer that prints it rather than of
/// the value. Everything else is those readers': the same parser seam keeping the
/// document's order, the same case-insensitive matching of a member, the same single parse
/// per question, and the same `None` for a member the body carries no map at.
#[must_use]
pub fn submitted_map_keys_at(body: &[u8], path: &[&str]) -> Option<Vec<String>> {
    Some(
        read_member_entries(body, path, AdmittedValues::KeysOnly)?
            .into_iter()
            .map(|(key, _)| key)
            .collect(),
    )
}

/// The one reading every entry point above goes through: `path`'s member, read as the map of
/// `admitted` values it holds.
///
/// Both wire forms a request's body can arrive in are read, because a service's model may
/// declare several protocols and serves each request in the one it names: the JSON document
/// an `awsJson` or `restJson1` request carries, and otherwise the CBOR map an `rpcv2Cbor`
/// request carries ([`cbor_member_entries`]). A body neither reads is answered `None`, which
/// keeps the validating walk's own rendering of the collection.
fn read_member_entries(
    body: &[u8],
    path: &[&str],
    admitted: AdmittedValues,
) -> Option<Vec<(String, String)>> {
    // Every descent below is one level per step of `path`, and the step count a path
    // presents is request-shaped ([`MAX_PATH_STEPS`]): the depth is bounded HERE, at the one
    // funnel both readers go through, so neither can be driven past it.
    if path.is_empty() || path.len() > MAX_PATH_STEPS {
        return None;
    }
    let mut deserializer = ::serde_json::Deserializer::from_slice(body);
    ::serde::de::DeserializeSeed::deserialize(MemberEntries { path, admitted }, &mut deserializer)
        .ok()
        .flatten()
        .or_else(|| cbor_member_entries(body, path, admitted))
}

/// [`read_member_entries`] over the CBOR body an `rpcv2Cbor` request carries: the entries the
/// member at `path` held, in the order the map wrote them.
///
/// The same answer the JSON reader gives for the same request, so a clause about a collection
/// quotes the same thing whichever of a service's declared protocols carried the call. Read
/// with the CBOR implementation the framework's own codec for that protocol is built on, over
/// the one member a clause is about: every other member is SKIPPED without being built, so
/// one question costs one pass of the body exactly as the JSON reading does, and the descent
/// is one level per step of a path whose length [`read_member_entries`] has already bounded
/// by [`MAX_PATH_STEPS`].
///
/// `None` when the body is not a CBOR map, carries no such member, or carries one that is
/// not a map of `admitted` values — the same conditions the JSON reader answers `None` for.
fn cbor_member_entries(
    body: &[u8],
    path: &[&str],
    admitted: AdmittedValues,
) -> Option<Vec<(String, String)>> {
    cbor_entries_at(&mut ::aws_smithy_cbor::Decoder::new(body), path, admitted)
}

/// The map `path` names inside the CBOR map the decoder is positioned at, descending through
/// the structure members ahead of it by reading each with this same walk.
fn cbor_entries_at(
    decoder: &mut ::aws_smithy_cbor::Decoder<'_>,
    path: &[&str],
    admitted: AdmittedValues,
) -> Option<Vec<(String, String)>> {
    let (step, rest) = path.split_first()?;
    // A map of a declared length, or an indefinite one closed by a break item: an encoder of
    // this protocol is free to write either, and the framework's own codec writes the second.
    let declared = decoder.map().ok()?;
    let mut read = 0_u64;
    loop {
        if cbor_map_ends(decoder, declared, read)? {
            return None;
        }
        // The member is matched without regard to case for the reason the JSON reader
        // matches it that way: a violation names it in the lowerCamel path a clause is
        // stated at, while the body carries the wire name the model declares.
        let name = decoder.string().ok()?;
        if name.eq_ignore_ascii_case(step) {
            return if rest.is_empty() {
                cbor_map_of(decoder, admitted)
            } else {
                cbor_entries_at(decoder, rest, admitted)
            };
        }
        decoder.skip().ok()?;
        read = read.saturating_add(1);
    }
}

/// Whether the CBOR map the decoder is reading ends here, `read` entries in — consuming the
/// break item of an indefinite-length one. `None` when the bytes end mid-map.
///
/// `pub(crate)` because the rule that judges the ITEM each of a body's members carries walks the
/// same map ([`crate::cbor_wire_values`]), and the two must not come to read a definite or an
/// indefinite map differently.
pub(crate) fn cbor_map_ends(
    decoder: &mut ::aws_smithy_cbor::Decoder<'_>,
    declared: Option<u64>,
    read: u64,
) -> Option<bool> {
    match declared {
        Some(count) => Some(read == count),
        None => {
            if matches!(decoder.datatype().ok()?, ::aws_smithy_cbor::data::Type::Break) {
                decoder.skip().ok()?;
                return Some(true);
            }
            Some(false)
        }
    }
}

/// The CBOR map the decoder is positioned at as its entries, in the order it wrote them, or
/// `None` when it is no map of `admitted` values.
fn cbor_map_of(
    decoder: &mut ::aws_smithy_cbor::Decoder<'_>,
    admitted: AdmittedValues,
) -> Option<Vec<(String, String)>> {
    let declared = decoder.map().ok()?;
    let mut entries: Vec<(String, String)> = Vec::new();
    loop {
        if cbor_map_ends(decoder, declared, entries.len() as u64)? {
            return Some(entries);
        }
        let key = decoder.string().ok()?;
        let value = match admitted {
            // The value is skipped rather than read: a map read back for its keys alone
            // admits a value of any kind, the composite ones included.
            AdmittedValues::KeysOnly => {
                decoder.skip().ok()?;
                String::new()
            }
            _ => cbor_scalar(decoder, admitted)?,
        };
        entries.push((key, value));
    }
}

/// The value the decoder is positioned at, as the text it was written with — a string as
/// sent, and, where the caller admits any scalar, a number or a boolean as the document
/// wrote it. `None` for a value of any other kind, which is what makes a map carrying one
/// "no map of `admitted` values".
fn cbor_scalar(
    decoder: &mut ::aws_smithy_cbor::Decoder<'_>,
    admitted: AdmittedValues,
) -> Option<String> {
    use ::aws_smithy_cbor::data::Type;
    let datatype = decoder.datatype().ok()?;
    match (datatype, admitted) {
        (Type::String | Type::StringIndef, _) => decoder.string().ok(),
        (_, AdmittedValues::StringsOnly) => None,
        (Type::Bool, _) => decoder.boolean().ok().map(|held| held.to_string()),
        (
            Type::U8 | Type::U16 | Type::U32 | Type::U64 | Type::I8 | Type::I16 | Type::I32
            | Type::I64 | Type::Int,
            _,
        ) => decoder.long().ok().map(|whole| whole.to_string()),
        (Type::F16 | Type::F32 | Type::F64, _) => {
            decoder.double().ok().map(|held| held.to_string())
        }
        _ => None,
    }
}

/// Which values a map read back from a request body may hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdmittedValues {
    /// Strings alone: a map holding anything else is read as no map at all.
    StringsOnly,
    /// Any scalar — a string, a number or a boolean — each as the document wrote it.
    Scalars,
    /// A value of ANY kind, read as nothing: the entry's key is kept and its value is
    /// skipped without being built, which is what lets a map of composites be read back for
    /// its keys alone ([`submitted_map_keys_at`]).
    KeysOnly,
}

/// Reads the member a PATH names as the map of [`AdmittedValues`] it holds, keeping the order
/// the document wrote the entries in. Every member off the path is skipped without being
/// built, and a path of more than one step descends through the structure members ahead of
/// the map by reading each of them with this same seed.
struct MemberEntries<'a> {
    path: &'a [&'a str],
    admitted: AdmittedValues,
}

impl<'de> ::serde::de::DeserializeSeed<'de> for MemberEntries<'_> {
    type Value = Option<Vec<(String, String)>>;

    fn deserialize<D: ::serde::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> ::serde::de::Visitor<'de> for MemberEntries<'_> {
    type Value = Option<Vec<(String, String)>>;

    fn expecting(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        write!(
            formatter,
            "a JSON object carrying the member {}",
            self.path.first().copied().unwrap_or_default()
        )
    }

    fn visit_map<A: ::serde::de::MapAccess<'de>>(
        self,
        mut members: A,
    ) -> Result<Self::Value, A::Error> {
        let Some((step, rest)) = self.path.split_first() else {
            return Ok(None);
        };
        let mut found: Option<Vec<(String, String)>> = None;
        while let Some(name) = members.next_key::<String>()? {
            if found.is_none() && name.eq_ignore_ascii_case(step) {
                found = if rest.is_empty() {
                    match self.admitted {
                        AdmittedValues::StringsOnly => {
                            Some(members.next_value::<OrderedStringMap>()?.0)
                        }
                        AdmittedValues::Scalars => {
                            Some(members.next_value::<OrderedScalarMap>()?.0)
                        }
                        AdmittedValues::KeysOnly => {
                            Some(members.next_value::<OrderedKeyMap>()?.0)
                        }
                    }
                } else {
                    // The map is deeper: the member on the path is itself read with this
                    // same seed, over the rest of the path.
                    members.next_value_seed(MemberEntries {
                        path: rest,
                        admitted: self.admitted,
                    })?
                };
            } else {
                members.next_value::<::serde::de::IgnoredAny>()?;
            }
        }
        Ok(found)
    }
}

/// A JSON object of strings as the entries it holds, in document order.
struct OrderedStringMap(Vec<(String, String)>);

impl<'de> ::serde::Deserialize<'de> for OrderedStringMap {
    fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries;

        impl<'de> ::serde::de::Visitor<'de> for Entries {
            type Value = OrderedStringMap;

            fn expecting(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.write_str("a JSON object of strings")
            }

            fn visit_map<A: ::serde::de::MapAccess<'de>>(
                self,
                mut entries: A,
            ) -> Result<Self::Value, A::Error> {
                let mut held: Vec<(String, String)> = Vec::new();
                while let Some(entry) = entries.next_entry::<String, String>()? {
                    held.push(entry);
                }
                Ok(OrderedStringMap(held))
            }
        }

        deserializer.deserialize_map(Entries)
    }
}

/// A JSON object of SCALARS as the entries it holds, in document order, each value as the
/// document wrote it: a string as sent, and a number or a boolean in the text `serde_json`
/// read it as.
struct OrderedScalarMap(Vec<(String, String)>);

impl<'de> ::serde::Deserialize<'de> for OrderedScalarMap {
    fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries;

        impl<'de> ::serde::de::Visitor<'de> for Entries {
            type Value = OrderedScalarMap;

            fn expecting(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.write_str("a JSON object of scalars")
            }

            fn visit_map<A: ::serde::de::MapAccess<'de>>(
                self,
                mut entries: A,
            ) -> Result<Self::Value, A::Error> {
                let mut held: Vec<(String, String)> = Vec::new();
                while let Some((key, value)) = entries.next_entry::<String, Scalar>()? {
                    held.push((key, value.0));
                }
                Ok(OrderedScalarMap(held))
            }
        }

        deserializer.deserialize_map(Entries)
    }
}

/// A JSON object as the KEYS it holds, in document order, each paired with no value at all:
/// the value is skipped without being built, so an object of composites is read too.
struct OrderedKeyMap(Vec<(String, String)>);

impl<'de> ::serde::Deserialize<'de> for OrderedKeyMap {
    fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Entries;

        impl<'de> ::serde::de::Visitor<'de> for Entries {
            type Value = OrderedKeyMap;

            fn expecting(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<A: ::serde::de::MapAccess<'de>>(
                self,
                mut entries: A,
            ) -> Result<Self::Value, A::Error> {
                let mut held: Vec<(String, String)> = Vec::new();
                while let Some((key, _)) =
                    entries.next_entry::<String, ::serde::de::IgnoredAny>()?
                {
                    held.push((key, String::new()));
                }
                Ok(OrderedKeyMap(held))
            }
        }

        deserializer.deserialize_map(Entries)
    }
}

/// One scalar of a JSON document as the text it was written with. A value of any other kind
/// fails the read, which is what makes a map carrying one "no map of scalars".
struct Scalar(String);

impl<'de> ::serde::Deserialize<'de> for Scalar {
    fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let held = ::serde_json::Value::deserialize(deserializer)?;
        match held {
            ::serde_json::Value::String(text) => Ok(Self(text)),
            ::serde_json::Value::Number(number) => Ok(Self(number.to_string())),
            ::serde_json::Value::Bool(held) => Ok(Self(held.to_string())),
            other => Err(::serde::de::Error::custom(format!(
                "a map entry carrying no scalar value: {other}"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the two forms a clause about a map's KEYS takes are the service's choice — the map
    /// the request carried QUOTED as the value, or the member and the requirement alone — and
    /// every other half of the clause (the member, the bracketed set, its order and the
    /// expression rendering the service stated) is the same either way.
    #[test]
    fn a_map_key_clause_is_quoted_or_stated_as_the_service_chose() {
        const KEYS: StatedMapKeys = StatedMapKeys {
            member: "tags",
            min_length: 1,
            max_length: 128,
            pattern: Some(r"^[a-z]+$"),
        };
        const SET: &[StatedMapKeys] = &[KEYS];
        let submitted = rendered_map(&[("owner", "data"), ("Bad", "x")]);
        let requirement = "Map keys must satisfy constraint: [Member must have length less than \
                           or equal to 128, Member must have length greater than or equal to 1, \
                           Member must satisfy regular expression pattern: [a-z]+]";
        for (case, stated, quoted, expected) in [
            (
                "the map quoted",
                StatedClause::under("ValidationException")
                    .checking_map_keys(SET, crate::validation::unanchored),
                true,
                format!("Value '{submitted}' at 'tags' failed to satisfy constraint: {requirement}"),
            ),
            (
                "the member alone",
                StatedClause::under("ValidationException")
                    .checking_map_keys_stating(SET, crate::validation::unanchored),
                false,
                format!("Value at 'tags' failed to satisfy constraint: {requirement}"),
            ),
        ] {
            assert_eq!(
                stated.map_keys_quoted, quoted,
                "case {case:?}: expected the map quoted = {quoted}, got {}",
                stated.map_keys_quoted
            );
            let rendered = KEYS.clause(quoted.then_some(submitted.as_str()), &stated);
            assert_eq!(
                rendered, expected,
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
        }
    }

    /// RULE: a key is inside its member's stated set exactly where the key shape's `@length`
    /// bounds — counted in characters — and its `@pattern` admit it.
    #[test]
    fn a_key_is_admitted_exactly_where_its_declared_set_admits_it() {
        let keys = StatedMapKeys {
            member: "tags",
            min_length: 2,
            max_length: 4,
            pattern: Some(r"^[a-z]+$"),
        };
        for (case, key, admitted) in [
            ("inside both bounds", "abc", true),
            ("the minimum", "ab", true),
            ("the maximum", "abcd", true),
            ("one short of the minimum", "a", false),
            ("one past the maximum", "abcde", false),
            ("outside the expression", "AB", false),
        ] {
            assert_eq!(
                keys.admits(key),
                admitted,
                "case {case:?}: expected admitted = {admitted}, got {}",
                keys.admits(key)
            );
        }
        // A key shape that declares no expression is held to its bounds alone, and the length
        // is counted in CHARACTERS: four accented letters are four, not their byte count.
        let unpatterned = StatedMapKeys {
            pattern: None,
            ..keys
        };
        for (case, key, admitted) in [
            ("four characters of two bytes each", "éééé", true),
            ("five of them", "ééééé", false),
            ("one of them", "é", false),
        ] {
            assert_eq!(
                unpatterned.admits(key),
                admitted,
                "case {case:?}: expected admitted = {admitted}, got {}",
                unpatterned.admits(key)
            );
        }
    }

    /// RULE: a violation path says nothing about which of its steps is the MAP MEMBER and
    /// which the caller's own key, so a service states how many may be the member: the
    /// candidate splits are the shortest member path first, at most that many of them, and a
    /// path with no step at all names no entry.
    #[test]
    fn a_paths_candidate_map_members_are_bounded_by_the_depth_the_service_states() {
        // (case, path, how many steps may be the member, the candidate (member, key) pairs)
        type Case<'a> = (&'a str, &'a str, usize, Vec<(&'a str, &'a str)>);
        let cases: Vec<Case> = vec![
            (
                "a top-level map's entry",
                "attributes.channel",
                1,
                vec![("attributes", "channel")],
            ),
            (
                "a key carrying the separator, at one step",
                "attributes.http.url",
                1,
                vec![("attributes", "http.url")],
            ),
            (
                "a nested map's entry, at two steps",
                "samplingRule.attributes.channel",
                2,
                vec![
                    ("samplingRule", "attributes.channel"),
                    ("samplingRule.attributes", "channel"),
                ],
            ),
            (
                "a nested map's entry under a key carrying the separator",
                "samplingRule.attributes.http.url",
                2,
                vec![
                    ("samplingRule", "attributes.http.url"),
                    ("samplingRule.attributes", "http.url"),
                ],
            ),
            (
                "a path shorter than the depth stated",
                "attributes.channel",
                2,
                vec![("attributes", "channel")],
            ),
            ("a path with no step at all", "attributes", 2, Vec::new()),
        ];

        for (case, path, deepest, expected) in &cases {
            let actual = entries_of(path, *deepest);
            let stated: Vec<(&str, &str)> = actual
                .iter()
                .map(|(member, key)| (member.as_str(), key.as_str()))
                .collect();
            assert_eq!(
                &stated, expected,
                "case {case:?}: expected the candidates {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a key is inside the set the model declares for a map's keys when its CHARACTER
    /// count is within the declared `@length` bounds and the declared `@pattern` admits it;
    /// each published bound is admitted and one step past it is not.
    #[test]
    fn a_map_key_is_held_to_the_set_the_model_declares_for_it() {
        /// The bounds and expression of a tag key, as the models that declare one write them.
        const KEYS: StatedMapKeys = StatedMapKeys {
            member: "tags",
            min_length: 1,
            max_length: 4,
            pattern: Some(r"^[a-z\s]*$"),
        };
        /// The same bounds with no expression declared at all.
        const UNPATTERNED: StatedMapKeys = StatedMapKeys {
            member: "tags",
            min_length: 1,
            max_length: 4,
            pattern: None,
        };

        // Columns: the case, the declared set, the key, and whether it is admitted.
        for (case, declared, key, expected) in [
            ("at the declared maximum", KEYS, "abcd", true),
            ("one character past the maximum", KEYS, "abcde", false),
            ("far past the maximum", KEYS, "abcdefghij", false),
            ("at the declared minimum", KEYS, "a", true),
            ("one character below the minimum", KEYS, "", false),
            // `@length` counts a string in CHARACTERS, as Smithy does, so four code points
            // taking twelve bytes are still four.
            ("four multi-byte characters", UNPATTERNED, "ドメイン", true),
            ("five multi-byte characters", UNPATTERNED, "ドメイン名", false),
            ("outside the declared expression", KEYS, "ABC", false),
            // An expression the model does not declare is not a requirement.
            ("no expression declared", UNPATTERNED, "ABC", true),
            ("a newline the class admits", KEYS, "a\nb", true),
        ] {
            let actual = declared.admits(key);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the key {key:?} admitted={expected}, got {actual}"
            );
        }
    }

    /// RULE: the requirement set is read off the shape that DECLARES the member, so a member
    /// path is looked up by its own name — its last step — whatever holds it.
    #[test]
    fn a_member_is_declared_under_its_own_name() {
        for (case, path, expected) in [
            ("a top-level member", "attributes", "attributes"),
            (
                "a member of a nested structure",
                "samplingRule.attributes",
                "attributes",
            ),
            (
                "a member two structures deep",
                "a.b.attributes",
                "attributes",
            ),
        ] {
            let actual = declaring_member(path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: one refusal reads the body for at most [`MAX_PARSED_PATHS`] distinct member
    /// paths, however many clauses ask — a clause stated at `<map member>.<key>` carries
    /// the CALLER's own text in its last step, so the path count is not the model's.
    #[test]
    fn one_refusal_reads_the_body_for_a_bounded_number_of_paths() {
        let body = ::aws_smithy_runtime_api::http::Request::new(
            ::aws_smithy_types::body::SdkBody::from(r#"{"Attributes":{"a":"1"}}"#),
        );
        let mut submitted = SubmittedMaps::of(&body);

        // The member the body does carry a map at answers it, and answers it again
        // without spending a second read.
        for read in 1..=3 {
            assert!(
                submitted.of_path("attributes").is_some(),
                "read {read}: the member carrying a map must be read back"
            );
        }
        assert_eq!(
            submitted.budget,
            MAX_PARSED_PATHS - 1,
            "one member path must spend one read however often it is asked for"
        );

        // Every path a caller could shape spends at most the rest of the budget: past it
        // nothing is read and nothing is kept.
        for index in 0..100 {
            assert!(
                submitted.of_path(&format!("attributes.key-{index}")).is_none(),
                "path {index}: a caller-shaped path carries no map of strings"
            );
        }
        assert_eq!(submitted.budget, 0, "the reads must be spent, not exceeded");
        assert_eq!(
            submitted.read.len(),
            MAX_PARSED_PATHS,
            "at most one remembered answer per read, got {}",
            submitted.read.len()
        );
    }

    /// RULE: one read descends at most [`MAX_PATH_STEPS`] steps into the body, on either
    /// wire form — a path whose last step is the CALLER's own map key may carry a `.` of its
    /// own, so the step count is not the model's either. A path past the bound is answered
    /// as a member no map was found at, which keeps the validating walk's own rendering.
    #[test]
    fn one_read_descends_a_bounded_number_of_path_steps() {
        /// A body nesting `steps` structure members, the innermost carrying a map of
        /// strings, written as JSON and as CBOR — the shape a path of that length matches.
        fn nested(steps: usize) -> (Vec<u8>, Vec<u8>) {
            let mut json = String::from(r#"{"m":{"k":"v"}}"#);
            for _ in 0..steps {
                json = format!(r#"{{"step":{json}}}"#);
            }
            let value: ::serde_json::Value =
                ::serde_json::from_str(&json).expect("the body is JSON");
            (json.clone().into_bytes(), cbor_of(&value))
        }

        /// `value` as CBOR, written with declared container lengths.
        fn cbor_of(value: &::serde_json::Value) -> Vec<u8> {
            fn write(encoder: &mut ::aws_smithy_cbor::Encoder, value: &::serde_json::Value) {
                match value {
                    ::serde_json::Value::String(text) => {
                        encoder.str(text);
                    }
                    ::serde_json::Value::Object(members) => {
                        encoder.map(members.len());
                        for (name, held) in members {
                            encoder.str(name);
                            write(encoder, held);
                        }
                    }
                    other => panic!("this case writes no {other}"),
                }
            }
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            write(&mut encoder, value);
            encoder.into_writer()
        }

        // The deepest path the bound admits is read; one step past it reads nothing, on
        // either wire form, however deeply the body nests to match it.
        for (case, steps, expected) in [
            ("at the bound", MAX_PATH_STEPS - 1, true),
            ("one step past the bound", MAX_PATH_STEPS, false),
            ("far past the bound", MAX_PATH_STEPS * 4, false),
        ] {
            let mut path: Vec<&str> = vec!["step"; steps];
            path.push("m");
            let (json, cbor) = nested(steps);
            for (wire, body) in [("json", &json), ("cbor", &cbor)] {
                let read = submitted_map_entries_at(body, &path).is_some();
                assert_eq!(
                    read, expected,
                    "case {case:?} over {wire}: a path of {} steps must {}be read",
                    path.len(),
                    if expected { "" } else { "not " }
                );
            }
        }
    }

    /// RULE: the member a clause is about is read back in the order the document wrote it,
    /// whatever else the body carries — and nothing is read where there is nothing to read.
    #[test]
    fn the_named_member_is_read_back_in_document_order() {
        let body = br#"{"Before":"x","Attributes":{"z":"1","a":"2","m":"3"},"After":[1,2]}"#;
        let entries = submitted_map_entries(body, "attributes").expect("the member is a map");
        assert_eq!(
            entries,
            vec![
                ("z".to_string(), "1".to_string()),
                ("a".to_string(), "2".to_string()),
                ("m".to_string(), "3".to_string()),
            ],
            "expected the entries in document order, got {entries:?}"
        );

        // (case, body, member)
        for (case, body, member) in [
            ("no such member", &br#"{"Other":{"a":"1"}}"#[..], "attributes"),
            ("not an object", &br#"[1,2,3]"#[..], "attributes"),
            ("not JSON at all", &b"<Error/>"[..], "attributes"),
            (
                "a member that is not a map of strings",
                &br#"{"Attributes":{"a":1}}"#[..],
                "attributes",
            ),
        ] {
            assert!(
                submitted_map_entries(body, member).is_none(),
                "case {case:?}: expected nothing to be read"
            );
        }
    }

    /// RULE: a map read back for its KEYS alone answers them in document order whatever kind
    /// of value its entries carry — the composite values no clause renders included — and
    /// reads nothing where the body carries no map at all.
    ///
    /// The rows differ along the value KIND the entries hold, which is what the two readers
    /// above bound and this one does not: structures, a list, a scalar, and a mixture.
    #[test]
    fn a_maps_keys_are_read_back_whatever_its_values_are() {
        // (case, body, the keys the member holds)
        for (case, body, expected) in [
            (
                "values that are structures",
                &br#"{"RoleMappings":{"z":{"Type":"Token"},"a":{"Type":"Rules"}},"Other":1}"#[..],
                vec!["z", "a"],
            ),
            (
                "values of mixed kinds",
                &br#"{"RoleMappings":{"z":{"Type":"Token"},"a":[1,2],"m":"x","n":null}}"#[..],
                vec!["z", "a", "m", "n"],
            ),
            (
                "values that are scalars",
                &br#"{"RoleMappings":{"a":1,"b":true}}"#[..],
                vec!["a", "b"],
            ),
            ("no entry at all", &br#"{"RoleMappings":{}}"#[..], vec![]),
        ] {
            let keys = submitted_map_keys_at(body, &["roleMappings"])
                .unwrap_or_else(|| panic!("case {case:?}: the member is a map"));
            assert_eq!(
                keys, expected,
                "case {case:?}: expected the keys in document order, got {keys:?}"
            );
        }

        // (case, body, path)
        for (case, body, path) in [
            (
                "no such member",
                &br#"{"Other":{"a":{}}}"#[..],
                &["roleMappings"][..],
            ),
            (
                "a member that is not a map",
                &br#"{"RoleMappings":[1,2]}"#[..],
                &["roleMappings"][..],
            ),
            ("not JSON at all", &b"<Error/>"[..], &["roleMappings"][..]),
        ] {
            assert!(
                submitted_map_keys_at(body, path).is_none(),
                "case {case:?}: expected nothing to be read"
            );
        }
    }

    /// RULE: a map a NESTED member carries is read back at the dotted path a clause names
    /// it by, in document order — and a path that names nothing reads nothing.
    #[test]
    fn a_nested_members_map_is_read_back_at_its_path() {
        let body = br#"{"SamplingRule":{"RuleName":"r","Attributes":{"z":"1","a":"2"}},"Other":3}"#;
        let entries = submitted_map_entries_at(body, &["samplingRule", "attributes"])
            .expect("the nested member is a map");
        assert_eq!(
            entries,
            vec![
                ("z".to_string(), "1".to_string()),
                ("a".to_string(), "2".to_string()),
            ],
            "expected the entries in document order, got {entries:?}"
        );

        // (case, path)
        for (case, path) in [
            ("a step that is not there", &["rule", "attributes"][..]),
            ("a leaf that is not there", &["samplingRule", "tags"][..]),
            ("a leaf that is not a map", &["samplingRule", "ruleName"][..]),
            ("no path at all", &[][..]),
            (
                "a path deeper than the body nests",
                &["samplingRule", "attributes", "z"][..],
            ),
        ] {
            assert!(
                submitted_map_entries_at(body, path).is_none(),
                "case {case:?}: expected nothing to be read"
            );
        }
    }

    /// RULE: a map of SCALARS is read back with each value as the document wrote it — a
    /// string as sent, a number and a boolean in their own text — while the reader of a map
    /// of STRINGS answers nothing for the same body; and a map carrying a value that is no
    /// scalar is read by neither.
    ///
    /// The rows span the value kinds a JSON document writes: a string, an integral and a
    /// fractional number, a negative one, an exponent form, a boolean, and the two composites
    /// that are no scalar at all.
    #[test]
    fn a_map_of_scalars_is_read_back_with_each_value_as_written() {
        let body = br#"{"RoutingConfig":{"AdditionalVersionWeights":{"2":1.5,"3":2,"4":-0.25,"5":1e3,"6":"x","7":true}}}"#;
        let path = &["routingConfig", "additionalVersionWeights"][..];
        let entries = submitted_scalar_map_entries_at(body, path)
            .expect("the nested member is a map of scalars");
        let read: Vec<(&str, &str)> = entries
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
            .collect();
        assert_eq!(
            read,
            vec![
                ("2", "1.5"),
                ("3", "2"),
                ("4", "-0.25"),
                ("5", "1000.0"),
                ("6", "x"),
                ("7", "true"),
            ],
            "expected every scalar in document order as the document wrote it, got {read:?}"
        );
        assert!(
            submitted_map_entries_at(body, path).is_none(),
            "a map of numbers is no map of STRINGS, so the string reader must read nothing"
        );

        // (case, body) — a value that is no scalar is read by neither.
        for (case, body) in [
            (
                "an entry carrying an object",
                &br#"{"Tags":{"a":{"b":"c"}}}"#[..],
            ),
            ("an entry carrying a list", &br#"{"Tags":{"a":[1]}}"#[..]),
            ("an entry carrying null", &br#"{"Tags":{"a":null}}"#[..]),
        ] {
            assert!(
                submitted_scalar_map_entries_at(body, &["tags"]).is_none(),
                "case {case:?}: expected nothing to be read"
            );
        }
    }

    /// A CBOR body, written as `lengths` says, carrying `members` at its root.
    fn cbor_body(members: &[(&str, CborValue<'_>)], lengths: CborLengths) -> Vec<u8> {
        let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
        write_cbor_map(&mut encoder, members, lengths);
        encoder.into_writer()
    }

    /// One value a CBOR case writes, over the item kinds a request body carries.
    enum CborValue<'a> {
        Text(&'a str),
        Whole(i64),
        Fraction(f64),
        Flag(bool),
        Map(&'a [(&'a str, CborValue<'a>)]),
        List(&'a [i64]),
    }

    /// How a CBOR case writes its container headers: both forms are CBOR, and the framework's
    /// own codec writes the second.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum CborLengths {
        Declared,
        Indefinite,
    }

    fn write_cbor_map(
        encoder: &mut ::aws_smithy_cbor::Encoder,
        members: &[(&str, CborValue<'_>)],
        lengths: CborLengths,
    ) {
        match lengths {
            CborLengths::Declared => encoder.map(members.len()),
            CborLengths::Indefinite => encoder.begin_map(),
        };
        for (name, held) in members {
            encoder.str(name);
            match held {
                CborValue::Text(text) => {
                    encoder.str(text);
                }
                CborValue::Whole(whole) => {
                    encoder.long(*whole);
                }
                CborValue::Fraction(held) => {
                    encoder.double(*held);
                }
                CborValue::Flag(flag) => {
                    encoder.boolean(*flag);
                }
                CborValue::Map(nested) => write_cbor_map(encoder, nested, lengths),
                CborValue::List(elements) => {
                    match lengths {
                        CborLengths::Declared => encoder.array(elements.len()),
                        CborLengths::Indefinite => encoder.begin_array(),
                    };
                    for element in *elements {
                        encoder.long(*element);
                    }
                    if lengths == CborLengths::Indefinite {
                        encoder.end();
                    }
                }
            }
        }
        if lengths == CborLengths::Indefinite {
            encoder.end();
        }
    }

    /// RULE: the member a clause is about is read back from the CBOR body an `rpcv2Cbor`
    /// request carries exactly as it is read back from the JSON body of the same request —
    /// in the order the map wrote its entries, at a top-level member and at a nested path,
    /// with both container framings, and nothing read where there is nothing to read.
    #[test]
    fn a_cbor_request_body_is_read_back_the_same_way_a_json_one_is() {
        for lengths in [CborLengths::Declared, CborLengths::Indefinite] {
            let case = match lengths {
                CborLengths::Declared => "declared lengths",
                CborLengths::Indefinite => "indefinite lengths",
            };
            let body = cbor_body(
                &[
                    ("Before", CborValue::Text("x")),
                    (
                        "Attributes",
                        CborValue::Map(&[
                            ("z", CborValue::Text("1")),
                            ("a", CborValue::Text("2")),
                            ("m", CborValue::Text("3")),
                        ]),
                    ),
                    ("After", CborValue::List(&[1, 2])),
                ],
                lengths,
            );
            let entries =
                submitted_map_entries(&body, "attributes").expect("the member is a map");
            assert_eq!(
                entries,
                vec![
                    ("z".to_string(), "1".to_string()),
                    ("a".to_string(), "2".to_string()),
                    ("m".to_string(), "3".to_string()),
                ],
                "case {case}: expected the entries in the order the map wrote them, got \
                 {entries:?}"
            );

            // A map a nested member carries, at the dotted path a clause names it by.
            let nested = cbor_body(
                &[
                    (
                        "SamplingRule",
                        CborValue::Map(&[
                            ("RuleName", CborValue::Text("r")),
                            (
                                "Attributes",
                                CborValue::Map(&[
                                    ("z", CborValue::Text("1")),
                                    ("a", CborValue::Text("2")),
                                ]),
                            ),
                        ]),
                    ),
                    ("Other", CborValue::Whole(3)),
                ],
                lengths,
            );
            let read = submitted_map_entries_at(&nested, &["samplingRule", "attributes"])
                .expect("the nested member is a map");
            assert_eq!(
                read,
                vec![
                    ("z".to_string(), "1".to_string()),
                    ("a".to_string(), "2".to_string()),
                ],
                "case {case}: expected the nested entries in order, got {read:?}"
            );

            // A map of SCALARS, each value as the map wrote it, where the reader of a map of
            // STRINGS answers nothing for the same body.
            let scalars = cbor_body(
                &[(
                    "Weights",
                    CborValue::Map(&[
                        ("2", CborValue::Fraction(1.5)),
                        ("3", CborValue::Whole(2)),
                        ("4", CborValue::Text("x")),
                        ("5", CborValue::Flag(true)),
                    ]),
                )],
                lengths,
            );
            let scalar_entries = submitted_scalar_map_entries_at(&scalars, &["weights"])
                .expect("the member is a map of scalars");
            let stated: Vec<(&str, &str)> = scalar_entries
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect();
            assert_eq!(
                stated,
                vec![("2", "1.5"), ("3", "2"), ("4", "x"), ("5", "true")],
                "case {case}: expected every scalar as the map wrote it, got {stated:?}"
            );
            assert!(
                submitted_map_entries_at(&scalars, &["weights"]).is_none(),
                "case {case}: a map of numbers is no map of STRINGS"
            );

            // (what is asked for, the path asked for, the body) — nothing is read where there
            // is nothing to read.
            let reads_nothing: Vec<(&str, Vec<&str>, Vec<u8>)> = vec![
                ("no such member", vec!["nothing"], body.clone()),
                (
                    "a step that is not there",
                    vec!["rule", "attributes"],
                    nested.clone(),
                ),
                (
                    "a leaf that is not a map",
                    vec!["samplingRule", "ruleName"],
                    nested.clone(),
                ),
                (
                    "a member that is not a map of strings",
                    vec!["weights"],
                    scalars.clone(),
                ),
                (
                    "a body that is no map at all",
                    vec!["attributes"],
                    vec![0x01],
                ),
            ];
            for (asked, path, held) in reads_nothing {
                assert!(
                    submitted_map_entries_at(&held, &path).is_none(),
                    "case {case}, {asked}: expected nothing to be read"
                );
            }
        }
    }

    /// RULE: the submitted order is the entries as they were read, unchanged — the order a
    /// service whose layer keeps a map's insertion order states.
    #[test]
    fn the_submitted_order_states_the_entries_as_they_were_sent() {
        let entries: Vec<(String, String)> = [("z", "1"), ("a", "2")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        assert_eq!(
            in_submitted_order(&entries),
            Some(vec![("z", "1"), ("a", "2")]),
            "expected the submitted order"
        );
    }

    /// RULE: the table holding a map's entries starts at
    /// [`MAP_ENTRY_TABLE_MIN_BUCKETS`] buckets and doubles whenever the entries put into it
    /// pass three quarters of its width, so its width is decided by the entry count alone.
    #[test]
    fn the_table_doubles_when_the_entries_pass_three_quarters_of_its_width() {
        // (entries, the width that many entries are held in) — each bound and the count
        // just past it.
        let rows: [(usize, usize); 10] = [
            (0, 16),
            (1, 16),
            (12, 16),
            (13, 32),
            (24, 32),
            (25, 64),
            (48, 64),
            (49, 128),
            (96, 128),
            (97, 256),
        ];
        for (entries, expected) in rows {
            let actual = map_entry_table_buckets(entries);
            assert_eq!(
                actual, expected,
                "case {entries} entries: expected {expected} buckets, got {actual}"
            );
        }
    }

    /// RULE: a map stated from its hash table is stated in ascending bucket of each key's
    /// string hash at the table's own width, two keys of one bucket in key order — so the
    /// stated order follows the KEYS and the table's width, and neither the order the request
    /// wrote the entries in nor their sort order alone.
    #[test]
    fn a_hashed_map_is_stated_in_the_order_its_table_is_walked() {
        // A key of ONE ASCII character hashes to that character's own code point, and one
        // of two to `31 * <first> + <second>`; neither reaches the high half of the hash,
        // so each bucket below is that number at the table's width: 'a' (97) and 'q' (113)
        // share bucket 1 of a 16-bucket table, 'p' (112) sits in bucket 0, and 'b'..'l'
        // (98..108) in buckets 2..12.
        //
        // (case, the entries as submitted, the order the table is walked in)
        type Row<'r> = (&'r str, &'r [(&'r str, &'r str)], &'r [&'r str]);
        let rows: &[Row<'_>] = &[
            (
                "two keys in two buckets",
                &[("a", "1"), ("p", "2")],
                &["p", "a"],
            ),
            (
                "the same two, submitted the other way round",
                &[("p", "2"), ("a", "1")],
                &["p", "a"],
            ),
            (
                "two keys sharing a bucket, stated in key order",
                &[("a", "1"), ("q", "2")],
                &["a", "q"],
            ),
            (
                "the same two, submitted the other way round",
                &[("q", "2"), ("a", "1")],
                &["a", "q"],
            ),
            // Twelve entries fit a 16-bucket table, where 'p' sits in bucket 0 ahead of
            // every other key …
            (
                "twelve entries, in a table of sixteen buckets",
                &[
                    ("a", "1"),
                    ("b", "2"),
                    ("c", "3"),
                    ("d", "4"),
                    ("e", "5"),
                    ("f", "6"),
                    ("g", "7"),
                    ("h", "8"),
                    ("i", "9"),
                    ("j", "10"),
                    ("k", "11"),
                    ("p", "12"),
                ],
                &["p", "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k"],
            ),
            // … and one more entry doubles the table to 32 buckets, where 'p' sits in
            // bucket 16 and is stated last.
            (
                "thirteen entries, in a table of thirty-two buckets",
                &[
                    ("a", "1"),
                    ("b", "2"),
                    ("c", "3"),
                    ("d", "4"),
                    ("e", "5"),
                    ("f", "6"),
                    ("g", "7"),
                    ("h", "8"),
                    ("i", "9"),
                    ("j", "10"),
                    ("k", "11"),
                    ("l", "12"),
                    ("p", "13"),
                ],
                &["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "p"],
            ),
            ("one entry", &[("z", "1")], &["z"]),
            ("no entries at all", &[], &[]),
        ];

        for (case, submitted, expected) in rows {
            let entries: Vec<(String, String)> = submitted
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            let stated = in_hashed_entry_order(&entries).expect("an order is always stated");
            let keys: Vec<&str> = stated.iter().map(|(key, _)| *key).collect();
            assert_eq!(
                keys,
                expected.to_vec(),
                "case {case:?}: expected {expected:?}, got {keys:?}"
            );
            // The map is RE-ORDERED, never changed: every entry is stated once, with the
            // value it was submitted with.
            let mut by_key = stated.clone();
            by_key.sort_unstable();
            let mut sorted_submitted = submitted.to_vec();
            sorted_submitted.sort_unstable();
            assert_eq!(
                by_key, sorted_submitted,
                "case {case:?}: the stated map is the submitted one re-ordered, got {stated:?}"
            );
        }
    }
}
