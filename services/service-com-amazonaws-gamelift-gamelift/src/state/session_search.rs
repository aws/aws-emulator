// SPDX-License-Identifier: CC0-1.0

//! The search criteria a game session search carries: the filter expression that decides
//! WHICH of a fleet's active game sessions are reported, and the sort expression that
//! decides the ORDER they are reported in.
//!
//! Both are text over the same small set of game session attributes, which
//! `SearchGameSessionsInput$FilterExpression` and `SearchGameSessionsInput$SortExpression`
//! document: "Operand -- Name of a game session attribute. Valid values are
//! `gameSessionName`, `gameSessionId`, `gameSessionProperties`, `maximumSessions`,
//! `creationTimeMillis`, `playerSessionCount`, `hasAvailablePlayerSessions`". A filter
//! condition is "`Operand` `Comparator` `Value`" with the comparators `=`, `<>`, `<`, `>`,
//! `<=`, `>=`, chained with "the logical keywords `AND`, `OR`, and `NOT` and parentheses as
//! needed"; a sort expression is an operand and an order, "`ASC` (ascending) and `DESC`
//! (descending)".
//!
//! That filter is a `WHERE`-clause expression in everything but name — the same operators,
//! the same single-quoted string literals, and the precedence the member spells out
//! (comparison, then parentheses, then `NOT`, then `AND`, then `OR`) is SQL's — so it is
//! PARSED by the SQL parser this workspace already uses rather than scanned for operators
//! here. The tree that parse yields is read ONCE per request into a condition over game
//! session attributes, which is then evaluated against each candidate session: so the cost
//! of reading the expression does not grow with the number of sessions searched, and an
//! expression that is no search over these attributes is refused before any session is
//! examined.
//!
//! A comparison is made in the TYPE the attribute carries, not on text: a numeric attribute
//! compares numerically (so `9` is below `10`), a boolean one against `true`/`false`, and a
//! string one by its characters, "case sensitive". The member allows the two value kinds
//! that have no ordering only with the two comparators that need none — "Boolean and string
//! values can only be used with the comparators `=` and `<>`" — and a literal of the wrong
//! kind for the attribute is refused rather than quietly matching nothing.
//!
//! It lives beside the stored sessions rather than in one operation's file because the
//! attributes it reads are the stored game session's own, so it belongs with the record it
//! reads: `GameSessionRecord` is the one definition of what a game session attribute is.

use std::cmp::Ordering;
use std::time::UNIX_EPOCH;

use ::sqlparser::ast::{BinaryOperator, Expr, UnaryOperator, Value as SqlValue, ValueWithSpan};
use ::sqlparser::dialect::GenericDialect;
use ::sqlparser::parser::Parser;
use ::sqlparser::tokenizer::Token;

use super::{GameSessionRecord, PLAYER_SESSION_CREATION_POLICY_ACCEPT_ALL};

/// How deep a nesting of a filter expression this module reads and evaluates.
///
/// Counted on the TREE rather than on brackets — a chain of `AND`s nests the tree without
/// nesting a bracket — so it bounds the parser's own recursion, this module's reading of the
/// parsed tree, and the walk of the condition that reading builds, once per session. The
/// expression is request text bounded at 1024 characters by its own member, so the work one
/// of them can buy is bounded here rather than left to grow with the text.
const MAX_FILTER_DEPTH: usize = 32;

/// The game session attribute a condition names.
const OPERAND_NAME: &str = "gameSessionName";
/// See [`OPERAND_NAME`].
const OPERAND_ID: &str = "gameSessionId";
/// See [`OPERAND_NAME`]. Named with a game property key after it
/// (`gameSessionProperties.difficulty`), which is the one operand that is not a bare name.
const OPERAND_PROPERTIES: &str = "gameSessionProperties";
/// See [`OPERAND_NAME`].
const OPERAND_MAXIMUM_SESSIONS: &str = "maximumSessions";
/// See [`OPERAND_NAME`].
const OPERAND_CREATION_TIME_MILLIS: &str = "creationTimeMillis";
/// See [`OPERAND_NAME`].
const OPERAND_PLAYER_SESSION_COUNT: &str = "playerSessionCount";
/// See [`OPERAND_NAME`].
const OPERAND_HAS_AVAILABLE_PLAYER_SESSIONS: &str = "hasAvailablePlayerSessions";

/// The attributes a search filters and sorts on, in the order the two members list them
/// (`SearchGameSessionsInput$FilterExpression`, `SearchGameSessionsInput$SortExpression`).
///
/// An operand outside this list names no game session attribute, so it is no search
/// criterion at all — not a criterion that matches nothing.
pub const SEARCH_OPERANDS: [&str; 7] = [
    OPERAND_NAME,
    OPERAND_ID,
    OPERAND_PROPERTIES,
    OPERAND_MAXIMUM_SESSIONS,
    OPERAND_CREATION_TIME_MILLIS,
    OPERAND_PLAYER_SESSION_COUNT,
    OPERAND_HAS_AVAILABLE_PLAYER_SESSIONS,
];

/// Which of the two search expressions a refusal is about, as the service names it in that
/// refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchExpressionMember {
    /// `SearchGameSessionsInput$FilterExpression`.
    Filter,
    /// `SearchGameSessionsInput$SortExpression`.
    Sort,
}

impl SearchExpressionMember {
    /// How the service names this expression in the refusal of it.
    fn name(self) -> &'static str {
        match self {
            Self::Filter => "Filter",
            Self::Sort => "Sort",
        }
    }
}

/// The orders a sort expression is written with ("Valid sort orders are ASC (ascending) and
/// DESC (descending)").
const SORT_ORDER_ASCENDING: &str = "ASC";
/// See [`SORT_ORDER_ASCENDING`].
const SORT_ORDER_DESCENDING: &str = "DESC";

/// What the service answers for text that is no search criterion over the game session
/// attributes: which of the two expressions it could not read, the text the request spelled
/// it with, and the part of that text it could not read — `Invalid Filter Expression:
/// <expression>. <what it could not read>`.
///
/// The leading sentence is the service's own: a filter expression it cannot read is answered
/// `Invalid Filter Expression: <expression>`. What follows it NAMES THE TOKEN at fault, in
/// wording this module chooses — no source states those words — so the caller sees which part
/// of the expression to fix; every one of them takes its variable part from the request's own
/// text and none of them from any one recorded call.
///
/// `reason`, when there is one, names the ONE token of the expression that is no search
/// criterion and ends the sentence with it; text whose structure the service could not read at
/// all names no such token, and the refusal is then the expression alone.
fn invalid_search_expression(
    member: SearchExpressionMember,
    expression: &str,
    reason: Option<String>,
) -> SearchExpressionRefusal {
    let member = member.name();
    SearchExpressionRefusal::of(match reason {
        Some(reason) => format!("Invalid {member} Expression: {expression}. {reason}"),
        None => format!("Invalid {member} Expression: {expression}"),
    })
}

/// What the service answers when an expression names an attribute that is no game session
/// attribute, so it is no search criterion at all.
///
/// The sentence names the expression it refused and then the one word of it that is no
/// attribute, which is what a caller needs to fix the expression.
pub fn unknown_operand_message(
    member: SearchExpressionMember,
    expression: &str,
    operand: &str,
) -> String {
    unknown_operand(member, expression, operand)
        .message()
        .to_string()
}

/// See [`unknown_operand_message`].
fn unknown_operand(
    member: SearchExpressionMember,
    expression: &str,
    operand: &str,
) -> SearchExpressionRefusal {
    invalid_search_expression(
        member,
        expression,
        Some(format!("Unknown operand: {operand}")),
    )
}

/// What the service answers when a condition compares an attribute against a value that is no
/// value of the kind the attribute carries: "Values may be numbers, boolean values
/// (true/false) or strings depending on the operand", and "String values … must be enclosed
/// in single quotes".
fn invalid_value(expression: &str, literal: &str) -> SearchExpressionRefusal {
    invalid_search_expression(
        SearchExpressionMember::Filter,
        expression,
        Some(format!("Invalid value: {literal}")),
    )
}

/// What the service answers when a condition compares a string or boolean value with a
/// comparator that needs an ordering: "Boolean and string values can only be used with the
/// comparators `=` and `<>`".
fn invalid_comparator(expression: &str, comparator: &str) -> SearchExpressionRefusal {
    invalid_search_expression(
        SearchExpressionMember::Filter,
        expression,
        Some(format!("Invalid comparator: {comparator}")),
    )
}

/// What the service answers for text whose structure is no search expression at all: it does
/// not parse, it carries text past the expression, it nests deeper than this module reads, or
/// it is built with an operator the member does not document.
fn invalid(member: SearchExpressionMember, expression: &str) -> SearchExpressionRefusal {
    invalid_search_expression(member, expression, None)
}

/// Text that is no search criterion over game session attributes.
///
/// Every one of these is a fault of the REQUEST — "One or more parameter values in the
/// request are invalid" — so the caller answers each with the search's own modelled
/// `InvalidRequestException`, and none of them depends on which sessions are stored: the
/// expression is read before any session is examined.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchExpressionRefusal {
    message: String,
}

impl SearchExpressionRefusal {
    /// The sentence the service answers with.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// A refusal carrying `message`.
    fn of(message: String) -> Self {
        Self { message }
    }
}

/// Which kind of value an attribute carries, and so which literals a condition may compare
/// it against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueKind {
    /// Compared by its characters, with `=` and `<>` only.
    Text,
    /// Compared numerically, with every comparator the member documents.
    Number,
    /// Compared against `true`/`false`, with `=` and `<>` only.
    Boolean,
}

impl ValueKind {
    /// Whether a value of this kind has an ordering, i.e. whether a condition over it may
    /// use a comparator beyond `=` and `<>`.
    fn is_ordered(self) -> bool {
        matches!(self, Self::Number)
    }
}

/// One value of a game session attribute, or one literal a condition compares against.
#[derive(Debug, Clone, PartialEq)]
enum Scalar {
    Text(String),
    Number(f64),
    Boolean(bool),
}

impl Scalar {
    /// How this value orders against `other`, or `None` when the two are of different
    /// kinds and so not comparable at all.
    fn compare(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Text(left), Self::Text(right)) => Some(left.cmp(right)),
            (Self::Number(left), Self::Number(right)) => Some(left.total_cmp(right)),
            (Self::Boolean(left), Self::Boolean(right)) => Some(left.cmp(right)),
            _ => None,
        }
    }
}

/// A game session attribute a search reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attribute {
    /// `gameSessionName` — "Name assigned to a game session."
    Name,
    /// `gameSessionId` — "An identifier for the game session that is unique across all
    /// regions. You must use the full ARN value."
    Id,
    /// `gameSessionProperties.<key>` — one of the session's game properties, searched by the
    /// key it is stored under. "All game property values are searched as strings."
    Property(String),
    /// `maximumSessions` — how many players the session was created to hold.
    MaximumSessions,
    /// `creationTimeMillis` — when the session was created, in milliseconds since the epoch.
    CreationTimeMillis,
    /// `playerSessionCount` — how many player slots of the session are taken.
    PlayerSessionCount,
    /// `hasAvailablePlayerSessions` — whether a player can still join the session.
    HasAvailablePlayerSessions,
}

impl Attribute {
    /// The attribute `operand` names, or why it names none.
    ///
    /// `member` and `expression` are the search expression the operand was read from, so a
    /// sort expression and a filter expression each refuse their own text.
    pub fn of(
        member: SearchExpressionMember,
        expression: &str,
        operand: &str,
    ) -> Result<Self, SearchExpressionRefusal> {
        // "Avoid using periods (".") in property keys if you plan to search for game
        // sessions by properties": a property operand is the game-properties name, a period,
        // and the key — everything after the first period is the key, and a key that itself
        // contains one cannot be searched (see [`Self::value`]).
        if let Some(key) = operand.strip_prefix(OPERAND_PROPERTIES) {
            return match key.strip_prefix('.') {
                Some(key) if !key.is_empty() => Ok(Self::Property(key.to_string())),
                // `gameSessionProperties` alone names the whole set, which is not a value a
                // condition can compare: the member has it name a key. Anything else that
                // merely starts with the name is another word, and names no attribute.
                _ => Err(unknown_operand(member, expression, operand)),
            };
        }
        match operand {
            OPERAND_NAME => Ok(Self::Name),
            OPERAND_ID => Ok(Self::Id),
            OPERAND_MAXIMUM_SESSIONS => Ok(Self::MaximumSessions),
            OPERAND_CREATION_TIME_MILLIS => Ok(Self::CreationTimeMillis),
            OPERAND_PLAYER_SESSION_COUNT => Ok(Self::PlayerSessionCount),
            OPERAND_HAS_AVAILABLE_PLAYER_SESSIONS => Ok(Self::HasAvailablePlayerSessions),
            _ => Err(unknown_operand(member, expression, operand)),
        }
    }

    /// Which kind of value this attribute carries.
    fn kind(&self) -> ValueKind {
        match self {
            // "All game property values are searched as strings."
            Self::Name | Self::Id | Self::Property(_) => ValueKind::Text,
            Self::MaximumSessions | Self::CreationTimeMillis | Self::PlayerSessionCount => {
                ValueKind::Number
            }
            Self::HasAvailablePlayerSessions => ValueKind::Boolean,
        }
    }

    /// This attribute's value on `session`, or `None` when the session carries none — an
    /// unnamed session, or a game property the session does not hold. A condition over an
    /// attribute a session does not carry selects that session with no comparator, and a
    /// sort over one puts it last.
    fn value(&self, session: &GameSessionRecord) -> Option<Scalar> {
        match self {
            Self::Name => session.name.clone().map(Scalar::Text),
            Self::Id => Some(Scalar::Text(session.game_session_id.clone())),
            // "Property keys containing periods cannot be searched and will be filtered out
            // from search results due to search index limitations": such a key carries no
            // searchable value, whatever the session stores under it.
            Self::Property(key) if key.contains('.') => None,
            Self::Property(key) => session
                .game_properties
                .iter()
                .find(|property| &property.key == key)
                .map(|property| Scalar::Text(property.value.clone())),
            Self::MaximumSessions => Some(Scalar::Number(f64::from(
                session.maximum_player_session_count,
            ))),
            Self::CreationTimeMillis => session
                .creation_time
                .duration_since(UNIX_EPOCH)
                .ok()
                .map(|since_epoch| Scalar::Number(since_epoch.as_millis() as f64)),
            Self::PlayerSessionCount => Some(Scalar::Number(f64::from(
                session.current_player_session_count,
            ))),
            // A player can join a session that still has a free slot and is open to new
            // players: `PlayerSessionCreationPolicy` is "denoting whether or not the session
            // is accepting new players", and a session whose slots are all taken has none to
            // give. The search's own example reads this attribute that way — "retrieves game
            // sessions hosting at least ten players that have an open player slot".
            Self::HasAvailablePlayerSessions => Some(Scalar::Boolean(
                session.current_player_session_count < session.maximum_player_session_count
                    && session.player_session_creation_policy
                        == PLAYER_SESSION_CREATION_POLICY_ACCEPT_ALL,
            )),
        }
    }
}

/// Which orderings a comparator admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Comparison {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

impl Comparison {
    /// The comparator this module reads a parsed binary operator as, or `None` when the
    /// operator is not one the member documents.
    fn of(operator: &BinaryOperator) -> Option<Self> {
        match operator {
            BinaryOperator::Eq => Some(Self::Equal),
            BinaryOperator::NotEq => Some(Self::NotEqual),
            BinaryOperator::Lt => Some(Self::Less),
            BinaryOperator::LtEq => Some(Self::LessOrEqual),
            BinaryOperator::Gt => Some(Self::Greater),
            BinaryOperator::GtEq => Some(Self::GreaterOrEqual),
            _ => None,
        }
    }

    /// The comparator with its operands swapped, so `10 <= maximumSessions` reads as
    /// `maximumSessions >= 10`.
    fn mirrored(self) -> Self {
        match self {
            Self::Equal => Self::Equal,
            Self::NotEqual => Self::NotEqual,
            Self::Less => Self::Greater,
            Self::LessOrEqual => Self::GreaterOrEqual,
            Self::Greater => Self::Less,
            Self::GreaterOrEqual => Self::LessOrEqual,
        }
    }

    /// Whether this comparator needs the two values it compares to have an ordering.
    fn needs_ordering(self) -> bool {
        !matches!(self, Self::Equal | Self::NotEqual)
    }

    /// How this comparator is written, as the member documents them: "Valid comparators are:
    /// `=`, `<>`, `<`, `>`, `<=`, `>=`".
    fn spelling(self) -> &'static str {
        match self {
            Self::Equal => "=",
            Self::NotEqual => "<>",
            Self::Less => "<",
            Self::LessOrEqual => "<=",
            Self::Greater => ">",
            Self::GreaterOrEqual => ">=",
        }
    }

    /// Whether this comparator holds for the ordering of the session's value against the
    /// literal.
    fn holds(self, ordering: Ordering) -> bool {
        match self {
            Self::Equal => ordering.is_eq(),
            Self::NotEqual => ordering.is_ne(),
            Self::Less => ordering.is_lt(),
            Self::LessOrEqual => ordering.is_le(),
            Self::Greater => ordering.is_gt(),
            Self::GreaterOrEqual => ordering.is_ge(),
        }
    }
}

/// One filter expression, read into the criterion it spells.
#[derive(Debug)]
enum Condition {
    And(Box<Condition>, Box<Condition>),
    Or(Box<Condition>, Box<Condition>),
    Not(Box<Condition>),
    Compare {
        attribute: Attribute,
        comparison: Comparison,
        value: Scalar,
    },
}

impl Condition {
    /// Whether `session` satisfies this criterion.
    ///
    /// A condition over an attribute the session carries no value for selects it with no
    /// comparator, and `NOT` selects exactly the sessions the criterion it negates does not —
    /// so a session carrying no value for an attribute is selected by `NOT <condition on it>`
    /// and by nothing else that names it.
    fn holds(&self, session: &GameSessionRecord) -> bool {
        match self {
            Self::And(left, right) => left.holds(session) && right.holds(session),
            Self::Or(left, right) => left.holds(session) || right.holds(session),
            Self::Not(inner) => !inner.holds(session),
            Self::Compare {
                attribute,
                comparison,
                value,
            } => attribute.value(session).is_some_and(|actual| {
                actual
                    .compare(value)
                    .is_some_and(|ordering| comparison.holds(ordering))
            }),
        }
    }
}

/// A parsed `FilterExpression`: "the search criteria for the session search".
#[derive(Debug)]
pub struct SessionFilter {
    condition: Condition,
}

impl SessionFilter {
    /// Read `expression` as a search criterion over game session attributes, or say why it
    /// is none.
    ///
    /// Nothing about the stored sessions is consulted: the expression is the request's own
    /// text, so it is read once, before the search looks at any session.
    pub fn parse(expression: &str) -> Result<Self, SearchExpressionRefusal> {
        let malformed = || invalid(SearchExpressionMember::Filter, expression);
        let mut parser = Parser::new(&GenericDialect {})
            .with_recursion_limit(MAX_FILTER_DEPTH)
            .try_with_sql(expression)
            .map_err(|_| malformed())?;
        let parsed = parser.parse_expr().map_err(|_| malformed())?;
        // Everything the request sent has to BE the criterion: text left over past the
        // expression is not a filter whose remainder can be dropped.
        if parser.peek_token().token != Token::EOF {
            return Err(malformed());
        }
        Ok(Self {
            condition: read_condition(&parsed, expression, 0)?,
        })
    }

    /// Whether `session` matches this filter.
    pub fn matches(&self, session: &GameSessionRecord) -> bool {
        self.condition.holds(session)
    }
}

/// A parsed `SortExpression`: "instructions on how to sort the search results".
#[derive(Debug)]
pub struct SessionSort {
    attribute: Attribute,
    descending: bool,
}

impl SessionSort {
    /// Read `expression` as a sort over one game session attribute, or say why it is none.
    ///
    /// "A sort expression consists of the following elements: Operand … Order", so it is two
    /// words and not an expression: the attribute to order by, and optionally which way,
    /// ascending when the expression names no order. The order is a keyword, so it is read
    /// whichever case it is written in.
    pub fn parse(expression: &str) -> Result<Self, SearchExpressionRefusal> {
        let malformed = || invalid(SearchExpressionMember::Sort, expression);
        let mut words = expression.split_whitespace();
        let operand = words.next().ok_or_else(malformed)?;
        let order = words.next();
        if words.next().is_some() {
            return Err(malformed());
        }
        let descending = match order {
            None => false,
            Some(order) if order.eq_ignore_ascii_case(SORT_ORDER_ASCENDING) => false,
            Some(order) if order.eq_ignore_ascii_case(SORT_ORDER_DESCENDING) => true,
            // An order that is neither of the two documented ones.
            Some(order) => {
                return Err(invalid_search_expression(
                    SearchExpressionMember::Sort,
                    expression,
                    Some(format!("Invalid order: {order}")),
                ))
            }
        };
        Ok(Self {
            attribute: Attribute::of(SearchExpressionMember::Sort, expression, operand)?,
            descending,
        })
    }

    /// Order `sessions` by this expression's attribute.
    ///
    /// "Results with a null value for the sort operand are returned at the end of the list",
    /// whichever way the named order runs. The sort is stable, so sessions a sort cannot tell
    /// apart keep the order they came in — which is what lets a page token resume a search
    /// where the previous page ended.
    pub fn apply(&self, sessions: &mut [&GameSessionRecord]) {
        sessions.sort_by(|left, right| {
            match (self.attribute.value(left), self.attribute.value(right)) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(left), Some(right)) => {
                    let ordering = left.compare(&right).unwrap_or(Ordering::Equal);
                    if self.descending {
                        ordering.reverse()
                    } else {
                        ordering
                    }
                }
            }
        });
    }
}

/// Read one parsed expression as a condition over game session attributes.
///
/// `depth` is how deep this reading already is, bounded by [`MAX_FILTER_DEPTH`] on the tree,
/// so an expression that nests without bracketing is bounded too.
fn read_condition(
    expression: &Expr,
    text: &str,
    depth: usize,
) -> Result<Condition, SearchExpressionRefusal> {
    let malformed = || invalid(SearchExpressionMember::Filter, text);
    if depth > MAX_FILTER_DEPTH {
        return Err(malformed());
    }
    let depth = depth + 1;
    match expression {
        Expr::Nested(inner) => read_condition(inner, text, depth),
        Expr::BinaryOp { left, op, right } => match op {
            BinaryOperator::And => Ok(Condition::And(
                Box::new(read_condition(left, text, depth)?),
                Box::new(read_condition(right, text, depth)?),
            )),
            BinaryOperator::Or => Ok(Condition::Or(
                Box::new(read_condition(left, text, depth)?),
                Box::new(read_condition(right, text, depth)?),
            )),
            operator => {
                let comparison = Comparison::of(operator).ok_or_else(malformed)?;
                // A condition names an attribute and a value, in either order.
                if let Some(operand) = operand_of(left) {
                    let attribute =
                        Attribute::of(SearchExpressionMember::Filter, text, &operand)?;
                    return read_comparison(attribute, comparison, right, text);
                }
                let operand = operand_of(right).ok_or_else(malformed)?;
                let attribute = Attribute::of(SearchExpressionMember::Filter, text, &operand)?;
                read_comparison(attribute, comparison.mirrored(), left, text)
            }
        },
        Expr::UnaryOp {
            op: UnaryOperator::Not,
            expr,
        } => Ok(Condition::Not(Box::new(read_condition(expr, text, depth)?))),
        _ => Err(malformed()),
    }
}

/// Read one condition over `attribute`: the comparator the expression uses and the value it
/// compares against.
fn read_comparison(
    attribute: Attribute,
    comparison: Comparison,
    value: &Expr,
    text: &str,
) -> Result<Condition, SearchExpressionRefusal> {
    let kind = attribute.kind();
    // "Boolean and string values can only be used with the comparators = and <>": a
    // comparator that asks which of two values is the greater needs values that have a
    // greater.
    if comparison.needs_ordering() && !kind.is_ordered() {
        return Err(invalid_comparator(text, comparison.spelling()));
    }
    let value = read_scalar(value, kind, text)?;
    Ok(Condition::Compare {
        attribute,
        comparison,
        value,
    })
}

/// The operand one side of a condition names, if it names one.
///
/// A property operand is written with the key after a period, which parses as a qualified
/// name, so it is put back together as the one operand it is.
fn operand_of(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Identifier(identifier) => Some(identifier.value.clone()),
        Expr::CompoundIdentifier(identifiers) => Some(
            identifiers
                .iter()
                .map(|identifier| identifier.value.as_str())
                .collect::<Vec<&str>>()
                .join("."),
        ),
        Expr::Nested(inner) => operand_of(inner),
        _ => None,
    }
}

/// Read one literal of the expression as a value of the attribute it is compared against.
///
/// The value's kind has to be the attribute's own: "Values may be numbers, boolean values
/// (true/false) or strings depending on the operand", and "String values … must be enclosed
/// in single quotes", so an unquoted word is no string value — it is another operand, which
/// a condition does not compare an attribute against.
fn read_scalar(
    expression: &Expr,
    kind: ValueKind,
    text: &str,
) -> Result<Scalar, SearchExpressionRefusal> {
    match expression {
        Expr::Nested(inner) => read_scalar(inner, kind, text),
        // A negative number is written as a minus in front of the digits.
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => match read_scalar(expr, kind, text)? {
            Scalar::Number(number) => Ok(Scalar::Number(-number)),
            // A minus in front of a value that is no number is no value of any attribute; the
            // refusal names the expression, never an internal rendering of the value.
            _ => Err(invalid(SearchExpressionMember::Filter, text)),
        },
        Expr::Value(value) => read_value(value, kind, text),
        // An unquoted word on the value side of the condition is no string value, and so no
        // value of the attribute at all.
        other => match operand_of(other) {
            Some(word) => Err(invalid_value(text, &word)),
            None => Err(invalid(SearchExpressionMember::Filter, text)),
        },
    }
}

/// Read one parsed SQL literal as a value of `kind`.
fn read_value(
    value: &ValueWithSpan,
    kind: ValueKind,
    text: &str,
) -> Result<Scalar, SearchExpressionRefusal> {
    // The literal as the expression spells it, which is what the refusal names.
    let spelled = || value.value.to_string();
    match (&value.value, kind) {
        (SqlValue::SingleQuotedString(text), ValueKind::Text)
        | (SqlValue::EscapedStringLiteral(text), ValueKind::Text)
        | (SqlValue::UnicodeStringLiteral(text), ValueKind::Text) => Ok(Scalar::Text(text.clone())),
        (SqlValue::Number(digits, _), ValueKind::Number) => digits
            .parse::<f64>()
            .map(Scalar::Number)
            .map_err(|_| invalid_value(text, &spelled())),
        (SqlValue::Boolean(flag), ValueKind::Boolean) => Ok(Scalar::Boolean(*flag)),
        _ => Err(invalid_value(text, &spelled())),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::ops::types::GameProperty;
    use crate::state::GAME_SESSION_STATUS_ACTIVE;

    /// The other `PlayerSessionCreationPolicy` the model declares (`smithy_query
    /// shape=PlayerSessionCreationPolicy`: `ACCEPT_ALL`, `DENY_ALL`), i.e. a session that is
    /// not accepting new players.
    const DENY_ALL: &str = "DENY_ALL";

    /// A stored session with the attributes a search reads, so a case names only what it
    /// varies.
    fn session(
        name: Option<&str>,
        maximum: i32,
        current: i32,
        created_millis: u64,
        properties: &[(&str, &str)],
    ) -> GameSessionRecord {
        GameSessionRecord {
            game_session_id: format!(
                "arn:aws:gamelift:us-west-2::gamesession/fleet-1/{}",
                name.unwrap_or("unnamed")
            ),
            name: name.map(str::to_string),
            fleet_id: "fleet-1".to_string(),
            fleet_arn: "arn:aws:gamelift:us-west-2::fleet/fleet-1".to_string(),
            status: GAME_SESSION_STATUS_ACTIVE.to_string(),
            active_at: None,
            creation_time: UNIX_EPOCH + Duration::from_millis(created_millis),
            termination_time: None,
            current_player_session_count: current,
            maximum_player_session_count: maximum,
            game_properties: properties
                .iter()
                .map(|(key, value)| GameProperty {
                    key: (*key).to_string(),
                    value: (*value).to_string(),
                })
                .collect(),
            game_session_data: None,
            creator_id: None,
            location: "us-west-2".to_string(),
            player_session_creation_policy: PLAYER_SESSION_CREATION_POLICY_ACCEPT_ALL.to_string(),
            ip_address: None,
            port: None,
            dns_name: None,
        }
    }

    /// The four sessions every filter case below is evaluated against, named so a case's
    /// expectation is a list of names.
    fn sessions() -> Vec<GameSessionRecord> {
        vec![
            session(Some("alpha"), 10, 10, 1_000, &[("difficulty", "novice")]),
            session(Some("beta"), 4, 1, 2_000, &[("difficulty", "expert")]),
            session(Some("gamma"), 20, 3, 3_000, &[("map.name", "dust")]),
            session(None, 2, 0, 4_000, &[]),
        ]
    }

    /// Which of [`sessions`] a filter expression selects, by name (`<unnamed>` for the
    /// session that carries none).
    fn selected(expression: &str) -> Vec<String> {
        let filter = SessionFilter::parse(expression)
            .unwrap_or_else(|refusal| panic!("case {expression:?}: {}", refusal.message()));
        sessions()
            .iter()
            .filter(|session| filter.matches(session))
            .map(|session| session.name.clone().unwrap_or("<unnamed>".to_string()))
            .collect()
    }

    /// A condition selects the sessions whose attribute satisfies it, in the kind the
    /// attribute carries — one row per element the rule generalises over: the attribute, the
    /// comparator, the value's kind, and the keywords that chain conditions.
    #[test]
    fn a_filter_expression_selects_by_game_session_attribute() {
        let cases: [(&str, &[&str]); 16] = [
            ("gameSessionName = 'beta'", &["beta"]),
            ("gameSessionName <> 'beta'", &["alpha", "gamma"]),
            // String values are case sensitive.
            ("gameSessionName = 'BETA'", &[]),
            (
                "gameSessionId = 'arn:aws:gamelift:us-west-2::gamesession/fleet-1/gamma'",
                &["gamma"],
            ),
            ("gameSessionProperties.difficulty = 'novice'", &["alpha"]),
            (
                "gameSessionProperties.difficulty <> 'novice'",
                &["beta"],
            ),
            // "Property keys containing periods cannot be searched."
            ("gameSessionProperties.map.name = 'dust'", &[]),
            ("maximumSessions >= 10", &["alpha", "gamma"]),
            ("maximumSessions > 10", &["gamma"]),
            ("maximumSessions <= 4", &["beta", "<unnamed>"]),
            ("10 <= maximumSessions", &["alpha", "gamma"]),
            ("playerSessionCount < 1", &["<unnamed>"]),
            ("creationTimeMillis > 2000", &["gamma", "<unnamed>"]),
            (
                "hasAvailablePlayerSessions = true",
                &["beta", "gamma", "<unnamed>"],
            ),
            (
                "maximumSessions>=10 AND hasAvailablePlayerSessions=true",
                &["gamma"],
            ),
            (
                "NOT (gameSessionName = 'alpha' OR gameSessionName = 'beta')",
                &["gamma", "<unnamed>"],
            ),
        ];
        for (expression, expected) in cases {
            let actual = selected(expression);
            assert_eq!(
                actual, expected,
                "case {expression:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A session that carries no value for the attribute a condition names is selected by
    /// none of the comparators, including the one that asks for inequality.
    #[test]
    fn a_session_without_the_attribute_matches_no_condition() {
        for expression in [
            "gameSessionName = 'anything'",
            "gameSessionName <> 'anything'",
            "gameSessionProperties.difficulty = 'novice'",
            "gameSessionProperties.difficulty <> 'novice'",
        ] {
            let actual = selected(expression);
            assert!(
                !actual.contains(&"<unnamed>".to_string()),
                "case {expression:?}: expected the session carrying no value to be left out, \
                 got {actual:?}"
            );
        }
    }

    /// `hasAvailablePlayerSessions` is about whether a player can still join: a full session
    /// and one closed to new players both have none to give.
    #[test]
    fn available_player_sessions_follow_the_free_slots_and_the_creation_policy() {
        let filter = SessionFilter::parse("hasAvailablePlayerSessions = true")
            .expect("the expression is a search criterion");
        let cases: [(&str, GameSessionRecord, bool); 4] = [
            ("free slots", session(Some("free"), 4, 1, 1_000, &[]), true),
            ("full", session(Some("full"), 4, 4, 1_000, &[]), false),
            (
                "over full",
                session(Some("over"), 4, 5, 1_000, &[]),
                false,
            ),
            (
                "closed to new players",
                GameSessionRecord {
                    player_session_creation_policy: DENY_ALL.to_string(),
                    ..session(Some("closed"), 4, 1, 1_000, &[])
                },
                false,
            ),
        ];
        for (case, record, expected) in cases {
            let actual = filter.matches(&record);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected hasAvailablePlayerSessions={expected}, got {actual}"
            );
        }
    }

    /// A sort expression orders the results by one attribute, either way, with the sessions
    /// that carry no value for it at the end of the list whichever way the order runs.
    #[test]
    fn a_sort_expression_orders_by_one_attribute() {
        let cases: [(&str, &[&str]); 6] = [
            (
                "creationTimeMillis ASC",
                &["alpha", "beta", "gamma", "<unnamed>"],
            ),
            (
                "creationTimeMillis DESC",
                &["<unnamed>", "gamma", "beta", "alpha"],
            ),
            // No order named: ascending, as the operand alone.
            (
                "maximumSessions",
                &["<unnamed>", "beta", "alpha", "gamma"],
            ),
            ("maximumSessions desc", &["gamma", "alpha", "beta", "<unnamed>"]),
            // A null value for the sort operand is last in both directions.
            ("gameSessionName ASC", &["alpha", "beta", "gamma", "<unnamed>"]),
            (
                "gameSessionName DESC",
                &["gamma", "beta", "alpha", "<unnamed>"],
            ),
        ];
        let stored = sessions();
        for (expression, expected) in cases {
            let sort = SessionSort::parse(expression)
                .unwrap_or_else(|refusal| panic!("case {expression:?}: {}", refusal.message()));
            let mut ordered: Vec<&GameSessionRecord> = stored.iter().collect();
            sort.apply(&mut ordered);
            let actual: Vec<String> = ordered
                .iter()
                .map(|session| session.name.clone().unwrap_or("<unnamed>".to_string()))
                .collect();
            assert_eq!(
                actual, expected,
                "case {expression:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Text that is no search criterion over these attributes is refused, under the sentence
    /// the service refuses a search expression with: which of the two expressions it read the
    /// text as, the text itself, and the one token of it that is no criterion.
    #[test]
    fn text_that_is_no_search_criterion_is_refused() {
        let filter = SearchExpressionMember::Filter;
        let cases: [(&str, String); 9] = [
            // An operand outside the documented list, whatever the condition around it.
            (
                "playerCount >= 2",
                unknown_operand_message(filter, "playerCount >= 2", "playerCount"),
            ),
            (
                "gameSessionName = 'alpha' AND fleetId = 'fleet-1'",
                unknown_operand_message(
                    filter,
                    "gameSessionName = 'alpha' AND fleetId = 'fleet-1'",
                    "fleetId",
                ),
            ),
            // The game properties without a property key name no one attribute.
            (
                "gameSessionProperties = 'novice'",
                unknown_operand_message(
                    filter,
                    "gameSessionProperties = 'novice'",
                    OPERAND_PROPERTIES,
                ),
            ),
            // A value of another kind than the attribute carries, naming the value.
            (
                "maximumSessions >= 'ten'",
                invalid_value("maximumSessions >= 'ten'", "'ten'")
                    .message()
                    .to_string(),
            ),
            (
                "gameSessionName = 7",
                invalid_value("gameSessionName = 7", "7").message().to_string(),
            ),
            (
                "hasAvailablePlayerSessions = 'true'",
                invalid_value("hasAvailablePlayerSessions = 'true'", "'true'")
                    .message()
                    .to_string(),
            ),
            // A string value that was not enclosed in single quotes is no value at all.
            (
                "gameSessionName = alpha",
                invalid_value("gameSessionName = alpha", "alpha")
                    .message()
                    .to_string(),
            ),
            // A comparator that needs an ordering, on a value kind that has none, naming the
            // comparator.
            (
                "gameSessionName > 'alpha'",
                invalid_comparator("gameSessionName > 'alpha'", ">")
                    .message()
                    .to_string(),
            ),
            // Text that is no condition at all names no token of its own.
            (
                "gameSessionName",
                invalid(filter, "gameSessionName").message().to_string(),
            ),
        ];
        for (expression, expected) in cases {
            let refusal = SessionFilter::parse(expression).err().unwrap_or_else(|| {
                panic!("case {expression:?}: expected a refusal, got a search criterion")
            });
            assert!(
                refusal
                    .message()
                    .starts_with(&format!("Invalid Filter Expression: {expression}")),
                "case {expression:?}: expected the refusal to name the member and the \
                 expression it refused, got {:?}",
                refusal.message()
            );
            assert_eq!(
                refusal.message(),
                expected,
                "case {expression:?}: expected {expected:?}, got {:?}",
                refusal.message()
            );
        }
    }

    /// A sort expression over an attribute no session carries, or with an order that is
    /// neither of the two documented ones, is refused the same way — under its own member's
    /// name.
    #[test]
    fn a_sort_expression_that_names_no_attribute_or_order_is_refused() {
        let sort = SearchExpressionMember::Sort;
        let cases: [(&str, String); 4] = [
            (
                "playerCount ASC",
                unknown_operand_message(sort, "playerCount ASC", "playerCount"),
            ),
            (
                "gameSessionProperties ASC",
                unknown_operand_message(sort, "gameSessionProperties ASC", OPERAND_PROPERTIES),
            ),
            (
                "creationTimeMillis UP",
                invalid_search_expression(
                    sort,
                    "creationTimeMillis UP",
                    Some("Invalid order: UP".to_string()),
                )
                .message()
                .to_string(),
            ),
            (
                "creationTimeMillis ASC extra",
                invalid(sort, "creationTimeMillis ASC extra")
                    .message()
                    .to_string(),
            ),
        ];
        for (expression, expected) in cases {
            let refusal = SessionSort::parse(expression)
                .err()
                .unwrap_or_else(|| panic!("case {expression:?}: expected a refusal, got a sort"));
            assert!(
                refusal
                    .message()
                    .starts_with(&format!("Invalid Sort Expression: {expression}")),
                "case {expression:?}: expected the refusal to name the member and the \
                 expression it refused, got {:?}",
                refusal.message()
            );
            assert_eq!(
                refusal.message(),
                expected,
                "case {expression:?}: expected {expected:?}, got {:?}",
                refusal.message()
            );
        }
    }

    /// Every operand the two members document is one a search reads: a condition over any of
    /// them is a criterion, and a sort by any of them is an order.
    #[test]
    fn every_documented_operand_is_a_criterion_and_an_order() {
        for operand in SEARCH_OPERANDS {
            // The game-properties operand names a key, and each attribute is compared against
            // a value of the kind it carries.
            let condition = match operand {
                OPERAND_PROPERTIES => format!("{operand}.difficulty = 'novice'"),
                OPERAND_NAME | OPERAND_ID => format!("{operand} = 'alpha'"),
                OPERAND_HAS_AVAILABLE_PLAYER_SESSIONS => format!("{operand} = true"),
                _ => format!("{operand} >= 1"),
            };
            let filter = SessionFilter::parse(&condition)
                .unwrap_or_else(|refusal| panic!("case {condition:?}: {}", refusal.message()));
            // The criterion is one the search can evaluate against a stored session.
            let _ = filter.matches(&session(Some("alpha"), 4, 1, 1_000, &[]));

            let sort_operand = if operand == OPERAND_PROPERTIES {
                format!("{operand}.difficulty")
            } else {
                operand.to_string()
            };
            let expression = format!("{sort_operand} DESC");
            let sort = SessionSort::parse(&expression)
                .unwrap_or_else(|refusal| panic!("case {expression:?}: {}", refusal.message()));
            let stored = sessions();
            let mut ordered: Vec<&GameSessionRecord> = stored.iter().collect();
            sort.apply(&mut ordered);
            assert_eq!(
                ordered.len(),
                stored.len(),
                "case {expression:?}: a sort reports every session it was given, got {}",
                ordered.len()
            );
        }
    }
}
