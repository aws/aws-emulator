// SPDX-License-Identifier: CC0-1.0

//! The functions a CloudWatch Logs Insights QL query may CALL, and finding a call the query
//! language does not accept.
//!
//! A call to a name the language defines no function for is a query that cannot be compiled —
//! there is nothing to compute — so it is a `MalformedQueryException` at `StartQuery` rather
//! than a query that runs and produces nothing. The fault is SEMANTIC: `stats bogusfn(ms) as
//! z` parses as a `stats` command over one call, and only the function's name is wrong. A call
//! to a function the language DOES define, handing it a number of arguments that function does
//! not take, is wrong in the same way ([`FUNCTION_ARITIES`]) — and so is a call standing where
//! a command's grammar admits none: inside a `filterIndex` operand ([`index_filter_call`]), or
//! over a GROUP in a command that folds none ([`aggregate_call_failure`]).
//!
//! [`NAMED_FUNCTIONS`] is the closed catalogue, read off the operations-and-functions list of
//! the CloudWatch Logs Insights query syntax `StartQuery` refers to ("For more information,
//! see CloudWatch Logs Insights Query Syntax"), which groups them as the comments below do.
//! A function the language adds later is refused here until it is added to that one list —
//! the same deliberate trade the command vocabulary ([`super::COMMANDS`]) makes.
//!
//! Beside the catalogue, every function this emulator can actually EVALUATE is admitted
//! (`insights::expression`), so the compiler never refuses a call the execution would have
//! computed; the unit test at the foot of this module pins that.
//!
//! WHAT BOUNDS IT: one left-to-right pass over a command's arguments, which are part of a
//! query string the model constrains to `@length(0..10000)`.

use super::QueryCompileFailure;
use crate::state::insights::expression::{
    AggregateFunction, GROUPING_FUNCTIONS, SCALAR_FUNCTIONS,
};

/// The functions the query language defines, lowercased, as the query-syntax documentation
/// lists them:
///
/// * aggregation functions a `stats` command computes over a group — with the spellings that
///   documentation gives as synonyms (`avg`/`average`/`mean`,
///   `count_distinct`/`countDistinct`/`dc`);
/// * the non-aggregation `stats` functions, which pick a value out of a group;
/// * arithmetic functions;
/// * string functions;
/// * datetime functions, including the `bin` a `by` clause buckets time with;
/// * IP-address functions;
/// * the general functions `ispresent`, `coalesce`, `jsonParse` and `unmask`.
const NAMED_FUNCTIONS: [&str; 54] = [
    // Aggregation.
    "avg",
    "average",
    "count",
    "count_distinct",
    "countdistinct",
    "distinct_count",
    "dc",
    "max",
    "mean",
    "min",
    "pct",
    "percentile",
    "stddev",
    "sum",
    // Non-aggregation `stats` functions.
    "earliest",
    "latest",
    "sortsfirst",
    "sortslast",
    // Arithmetic.
    "abs",
    "ceil",
    "floor",
    "greatest",
    "least",
    "log",
    "sqrt",
    // Strings.
    "concat",
    "isblank",
    "isempty",
    "ltrim",
    "lower",
    "replace",
    "rtrim",
    "strcontains",
    "strlen",
    "substr",
    "tolower",
    "toupper",
    "trim",
    "upper",
    // Datetime.
    "bin",
    "dateceil",
    "datefloor",
    "frommillis",
    "tomillis",
    // IP addresses.
    "isipinsubnet",
    "isipv4insubnet",
    "isipv6insubnet",
    "isvalidip",
    "isvalidipv4",
    "isvalidipv6",
    // General.
    "coalesce",
    "ispresent",
    JSON_PARSE,
    "unmask",
];

/// Whether `name` names a function of the query language — one of [`NAMED_FUNCTIONS`], or one
/// this emulator evaluates, which it must admit whatever that catalogue says.
fn is_named_function(name: &str) -> bool {
    let lowercased = name.to_lowercase();
    NAMED_FUNCTIONS.contains(&lowercased.as_str())
        || SCALAR_FUNCTIONS.contains(&lowercased.as_str())
        || GROUPING_FUNCTIONS.contains(&lowercased.as_str())
        || AggregateFunction::parse(&lowercased).is_some()
}

/// The first call in `arguments` the query language does not accept, as the failure the query
/// is refused with — `None` for a stage whose calls are all calls of the language, which is
/// every stage that calls none.
///
/// Two faults are found here, both SEMANTIC — the text parses as the call it is written as,
/// and what is wrong is what the language defines for that name: a call to a name the language
/// defines no function for, and a call to one of its functions with a number of arguments that
/// function does not take ([`FUNCTION_ARITIES`]).
///
/// `command` says which command's arguments these are, because that decides what text inside
/// them is a LITERAL rather than something to read as a call: the pattern a `parse` or
/// `filter` command matches with is the caller's own text and names no function
/// ([`masked_literals`]). `clause` is the span of the whole command, which is what a failure
/// about the CALL'S PLACE in it — rather than about its name — points at.
pub(super) fn function_call_failure(
    command: &str,
    arguments: &str,
    arguments_offset: usize,
    clause: (usize, usize),
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = masked_literals(command, arguments).chars().collect();
    for call in calls(&characters) {
        if !is_named_function(&call.name) {
            // The offending clause is the whole CALL — the name, its brackets and the
            // arguments between them — so the span covers it from the first character of
            // the name to the bracket that closes it, which is what points a caller (or a
            // console underlining the span) at the text that is wrong rather than at a
            // truncated part of it.
            let (start_char_offset, end_char_offset) =
                (arguments_offset + call.at, arguments_offset + call.end);
            return Some(QueryCompileFailure {
                message: format!("The function {} is not a valid query function.", call.name),
                // The sentence states the rule the query broke and where in the query
                // string the call stands: the name parses fine, so a diagnostic naming a
                // symbol the compiler stopped on would misreport a query that is wrong
                // about what the language defines. The pair it states is the clause's
                // FIRST and LAST character, while the modelled location carries one PAST
                // the last, the way every compile failure of this service reports one.
                refusal: Some(format!(
                    "{UNKNOWN_FUNCTION_PREFIX}{} ([{start_char_offset},{}])",
                    call.name,
                    end_char_offset.saturating_sub(1)
                )),
                start_char_offset,
                end_char_offset,
            });
        }
        // A function computes over the arguments it is DEFINED to take, so a call handing it a
        // number of them its signature does not admit — fewer than it requires, or more than it
        // is written over — computes nothing ([`FUNCTION_ARITIES`]). What is wrong is not the
        // name but the CALL, so the text at fault is the whole command that writes it — the
        // command word through the last character of what it acts on — which is the clause this
        // service points such a failure at ([`super::already_defined_failure`] states one the
        // same way), and WHICH SENTENCE it states follows from how the compiler reads the call
        // ([`argument_count_failure`]).
        if let Some(arity) = function_arity(&call.name) {
            let given = argument_count(&characters, &call);
            if let Some(detail) = arity.unmet_by(&call.name, given) {
                return Some(argument_count_failure(
                    &call.name,
                    given < arity.least,
                    detail,
                    clause,
                ));
            }
        }
        // A date truncation's PERIOD is the span of time it truncates to, written as a number
        // and a unit (`1m`, `1h`): text that is no span of time is no period, so the call is
        // short of an argument it is defined over, which is the same fault — and carries the
        // same refusal — as handing it a count its signature does not admit.
        if let Some(period) = truncation_period(&characters, &call) {
            if crate::state::insights::expression::duration_ms(&period).is_none() {
                return Some(argument_count_failure(
                    &call.name,
                    true,
                    format!("The function {} takes a period, such as 1m.", call.name),
                    clause,
                ));
            }
        }
    }
    None
}

/// Refuse a `filterIndex` command whose operand CALLS a function.
///
/// That command compares a field with a value or with a list of values, and the comparison is
/// answered from the index the log group keeps over that field; a call computes a value per
/// record, which no index holds, so a call is no operand of this command. Such a query PARSES
/// — the text is the call it is written as — and the rule it broke is one CloudWatch Logs
/// states no sentence of its own for: the refusal is the fixed text a compile failure the
/// service does not diagnose carries ([`super::QUERY_NOT_COMPILED_MESSAGE`]), so the message
/// explains no rule this emulator would be alone in wording. The location is the clause at
/// fault, the whole call, and the modelled detail beside it carries the compiler's own account
/// of what it is.
///
/// Whether the field the command names is one the group INDEXES is a question about the
/// account's index policies rather than about the query string, so it is not asked here.
pub(super) fn index_filter_call(
    arguments: &str,
    arguments_offset: usize,
) -> Result<(), QueryCompileFailure> {
    let masked: Vec<char> = masked_literals(super::FILTER_INDEX, arguments)
        .chars()
        .collect();
    let Some(call) = calls(&masked).into_iter().next() else {
        return Ok(());
    };
    Err(QueryCompileFailure {
        message: INDEX_FILTER_FIELD_MESSAGE.to_string(),
        refusal: Some(super::QUERY_NOT_COMPILED_MESSAGE.to_string()),
        start_char_offset: arguments_offset + call.at,
        end_char_offset: arguments_offset + call.end,
    })
}

/// The compiler's own account of a `filterIndex` command whose operand is a CALL, which the
/// modelled `QueryCompileError` detail carries: the rule the command broke, which is about its
/// operand. Fixed text, naming nothing of the query.
const INDEX_FILTER_FIELD_MESSAGE: &str =
    "FilterIndex compilation Failed : FilterIndex operation does not support a function \
     expression as an operand";

/// One function CALL inside a command's arguments: a name the arguments it is given open right
/// after, which is how every one of the language's functions is written.
struct Call {
    /// The name the call used, as the query string wrote it.
    name: String,
    /// The character offset of the first character of that name.
    at: usize,
    /// The offset of the first character INSIDE the call's brackets.
    arguments_at: usize,
    /// One past the bracket that closes the call.
    end: usize,
}

/// Every call in `characters`, in the order a left-to-right read finds them — so a call
/// another call's arguments carry is found as well, after the call that carries it.
fn calls(characters: &[char]) -> Vec<Call> {
    let mut found: Vec<Call> = Vec::new();
    let mut index = 0usize;
    while index < characters.len() {
        if !is_name_start(characters[index]) {
            index += 1;
            continue;
        }
        let mut end = index;
        while end < characters.len() && is_name_character(characters[end]) {
            end += 1;
        }
        // A name is a function CALL only where the arguments it is given open right after it,
        // which is how every one of the language's functions is written.
        if characters.get(end) == Some(&'(') {
            found.push(Call {
                name: characters[index..end].iter().collect(),
                at: index,
                arguments_at: end + 1,
                end: call_end(characters, end),
            });
        }
        index = end.max(index + 1);
    }
    found
}

/// How many arguments `call` was given: its argument text split on the commas that separate
/// one argument from the next ([`top_level_arguments`]).
fn argument_count(characters: &[char], call: &Call) -> usize {
    top_level_arguments(&arguments_text(characters, call)).len()
}

/// The arguments written INSIDE a call's brackets, split on the commas standing at the call's
/// OWN bracket depth — a comma inside a nested call separates that call's arguments instead, so
/// `datefloor(coalesce(a, b), 1m)` is two arguments and not three.
///
/// Empty for a call whose brackets hold nothing but blank space: such a call was given none.
fn top_level_arguments(inside: &str) -> Vec<String> {
    if inside.trim().is_empty() {
        return Vec::new();
    }
    let mut arguments: Vec<String> = vec![String::new()];
    let mut depth = 0usize;
    for character in inside.chars() {
        match character {
            '(' | '[' => depth = depth.saturating_add(1),
            ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                arguments.push(String::new());
                continue;
            }
            _ => {}
        }
        if let Some(argument) = arguments.last_mut() {
            argument.push(character);
        }
    }
    arguments
}

/// The text standing INSIDE `call`'s brackets, as the query wrote it (with its literals blanked
/// out, the way the scan reads them).
///
/// Empty for a call whose brackets hold nothing and for one the query never closed, whose
/// opening bracket is the last character there is: the end of the text is then where the
/// arguments would have started, so there is nothing between the two.
fn arguments_text(characters: &[char], call: &Call) -> String {
    let from = call.arguments_at.min(characters.len());
    let until = call.end.saturating_sub(1).min(characters.len()).max(from);
    characters[from..until].iter().collect()
}

/// The function that parses a field's JSON text into an addressable structure, lowercased the
/// way a call's name is matched.
pub const JSON_PARSE: &str = "jsonparse";

/// One PAST the last character of the function call whose opening bracket stands at `open` in
/// `characters` — the bracket that closes it, counting the brackets nested inside the
/// arguments so a call taking another call is one clause.
///
/// A call the query never closed runs to the end of the text in hand, which is all there is of
/// it to point at.
fn call_end(characters: &[char], open: usize) -> usize {
    let mut depth = 0usize;
    for (offset, character) in characters.iter().enumerate().skip(open) {
        match character {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return offset + 1;
                }
            }
            _ => {}
        }
    }
    characters.len()
}

/// The fixed text such a refusal opens with, the name the call used following it.
const UNKNOWN_FUNCTION_PREFIX: &str = "Unrecognized function name: ";

/// A call handed a number of arguments its function is not written over, as the failure the
/// query is refused with: `detail` is the compiler's own account of what is wrong, which the
/// modelled `QueryCompileError` carries beside the place, `too_few` says which way the count is
/// wrong, and `clause` is the span of the command that writes the call.
///
/// WHICH SENTENCE the refusal states follows from how the compiler reads the call:
///
/// * a function the compiler resolves BY NAME is called as a call, and the count is judged
///   after that call is read — so the refusal names which way the count is wrong and the span
///   of the offending command, the way this service's positional diagnostics state one
///   ([`TOO_FEW_ARGUMENTS_LABEL`], [`super::already_defined_failure`]);
/// * a function the query grammar admits only in a FORM OF ITS OWN
///   ([`GRAMMAR_FORM_FUNCTIONS`]) is not read as a call at all when its operands are not the
///   ones that form writes, so there is no call for the compiler to report a count for: the
///   refusal is the fixed text a compile failure the service states no diagnosis for carries
///   ([`super::QUERY_NOT_COMPILED_MESSAGE`]), naming nothing of the query and no place.
///
/// Either way the place is in the modelled detail beside the sentence, which is where this
/// structure reports one.
fn argument_count_failure(
    name: &str,
    too_few: bool,
    detail: String,
    clause: (usize, usize),
) -> QueryCompileFailure {
    let (start_char_offset, end_char_offset) = clause;
    let refusal = if is_grammar_form(name) {
        super::QUERY_NOT_COMPILED_MESSAGE.to_string()
    } else {
        let label = if too_few {
            TOO_FEW_ARGUMENTS_LABEL
        } else {
            TOO_MANY_ARGUMENTS_LABEL
        };
        format!(
            "{label} ([{start_char_offset},{}])",
            end_char_offset.saturating_sub(1)
        )
    };
    QueryCompileFailure {
        message: detail,
        refusal: Some(refusal),
        start_char_offset,
        end_char_offset,
    }
}

/// The fixed text a call given FEWER arguments than its function takes is refused with, the
/// span of the offending command following it. It states which way the call is wrong and
/// nothing else: neither the name the call used nor how many arguments either side counted.
const TOO_FEW_ARGUMENTS_LABEL: &str = "Too Few Arguments";

/// The same for a call given MORE of them than its function takes.
const TOO_MANY_ARGUMENTS_LABEL: &str = "Too Many Arguments";

/// The functions the query grammar admits only in a FORM of its own, rather than as one more
/// call it resolves by name, lowercased the way a call's name is matched:
///
/// * the ARITHMETIC functions, which stand where an arithmetic expression stands — the group
///   the query-syntax documentation lists under arithmetic operations;
/// * the non-aggregation `stats` functions, which stand only among the items of a `stats`
///   command, over the group that command folds ([`aggregate_call_failure`]).
///
/// A call to one of these with operands that form does not write is no expression the compiler
/// can read, so it is refused as a query that does not compile rather than with a count
/// ([`argument_count_failure`]).
const GRAMMAR_FORM_FUNCTIONS: [&str; 11] = [
    // Arithmetic.
    "abs",
    "ceil",
    "floor",
    "greatest",
    "least",
    "log",
    "sqrt",
    // The non-aggregation `stats` functions.
    "earliest",
    "latest",
    "sortsfirst",
    "sortslast",
];

/// Whether `name` names one of [`GRAMMAR_FORM_FUNCTIONS`], matched however the call cased it.
fn is_grammar_form(name: &str) -> bool {
    let lowercased = name.to_lowercase();
    GRAMMAR_FORM_FUNCTIONS.contains(&lowercased.as_str())
}

/// The first call in `arguments` to a function that computes over a GROUP, as the failure the
/// query is refused with — `None` for a stage calling none.
///
/// An aggregation function, and the non-aggregation `stats` functions beside it, compute over
/// the group a `stats` command folds: there is no group in hand anywhere else in a pipeline, so
/// a call to one in any other command is an expression the compiler cannot build. Such a query
/// PARSES — the text is the call it is written as — so the refusal states the rule the query
/// broke, the offending command and where that command stands, which is how this service states
/// the same rule for the other surface that can write one (a SQL statement filtering its groups
/// on an aggregate function expression, [`crate::state::insights::sql`]).
///
/// `squeezed` is the offending command as that sentence names it — the command word and what it
/// acts on, with the blanks between them taken out — and `clause` is the command's span.
pub(super) fn aggregate_call_failure(
    command: &str,
    arguments: &str,
    squeezed: &str,
    clause: (usize, usize),
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = masked_literals(command, arguments).chars().collect();
    if !calls(&characters)
        .iter()
        .any(|call| AggregateFunction::parse(&call.name.to_lowercase()).is_some())
    {
        return None;
    }
    let (start_char_offset, end_char_offset) = clause;
    let rule = format!(
        "{}{squeezed}",
        crate::state::insights::sql::NO_AGGREGATE_IN_FILTER_PREFIX
    );
    Some(QueryCompileFailure {
        refusal: Some(format!(
            "{rule} ([{start_char_offset},{}])",
            end_char_offset.saturating_sub(1)
        )),
        message: rule,
        start_char_offset,
        end_char_offset,
    })
}

/// The PERIOD a date-truncation call was given — its SECOND argument, as the query wrote it —
/// or `None` for a call to any other function and for one that was given no second argument at
/// all (which the argument count above judges).
///
/// The truncations are the functions that take a span of time beside the timestamp they
/// truncate: `datefloor(a, p)` and `dateceil(a, p)`. The argument is the second TOP-LEVEL one
/// ([`top_level_arguments`]), so a truncation whose timestamp is itself a call of several
/// arguments reads its own period and not part of that call's.
fn truncation_period(characters: &[char], call: &Call) -> Option<String> {
    if !TRUNCATION_FUNCTIONS
        .iter()
        .any(|function| call.name.eq_ignore_ascii_case(function))
    {
        return None;
    }
    top_level_arguments(&arguments_text(characters, call))
        .get(1)
        .map(|period| period.trim().to_string())
}

/// The functions that truncate a timestamp to a PERIOD, lowercased the way a call's name is
/// matched.
const TRUNCATION_FUNCTIONS: [&str; 2] = ["datefloor", "dateceil"];

/// How many arguments one function of the language is written over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Arity {
    /// The FEWEST its signature requires — the arguments written before any optional one.
    least: usize,
    /// The MOST it admits, or `None` for a signature written over any number of operands.
    most: Option<usize>,
}

impl Arity {
    /// The compiler's account of how a call given `given` arguments fails this signature, or
    /// `None` for a count the signature admits.
    ///
    /// It names the function and the count its signature is written over, which is what the
    /// modelled compile-error detail carries; the refusal's own sentence states none of it
    /// ([`undiagnosed_call_failure`]).
    fn unmet_by(&self, name: &str, given: usize) -> Option<String> {
        let exactly = |count: usize| format!("The function {name} takes {count} argument(s).");
        if given < self.least {
            return Some(if self.most == Some(self.least) {
                exactly(self.least)
            } else {
                format!(
                    "The function {name} takes at least {} argument(s).",
                    self.least
                )
            });
        }
        let most = self.most?;
        if given <= most {
            return None;
        }
        Some(if most == self.least {
            exactly(most)
        } else {
            format!("The function {name} takes at most {most} argument(s).")
        })
    }
}

/// The number of arguments each function of the language is written over: the fewest its
/// signature requires and the most it admits ([`Arity`]), lowercased the way a call's name is
/// matched.
///
/// Source for each entry: the operations-and-functions list of the CloudWatch Logs Insights
/// query syntax `StartQuery` refers to, which writes every function's signature —
/// `ispresent(fieldName)`, `unmask(fieldName)`, `jsonParse(logField)`, `earliest(fieldName)`
/// and the three selections beside it, `replace(string1, string2, string3)`,
/// `datefloor(a, p)` and `dateceil(a, p)`, `fromMillis(fieldName)` and `toMillis(fieldName)`,
/// `isIpInSubnet(fieldName, string)` and the two version-specific spellings beside it. A
/// signature whose last argument is OPTIONAL admits either count — `substr(string1, number1[,
/// number2])` takes the string and the start index and may take a length, a trim may take the
/// characters to remove beside the string, and `strcontains(string1, string2)` admits a third
/// operand beside the two it needs (recorded: a call of three compiles and a call of four is
/// refused) — and one written over a LIST of operands (`coalesce`, `concat`, `greatest`,
/// `least`) admits any number from the one it needs upwards.
///
/// An AGGREGATION function is not here: `count()` counts the records of the group and takes
/// none, and the argument of one may be the `*` that stands for the record itself.
const FUNCTION_ARITIES: [(&str, usize, Option<usize>); 39] = [
    // General.
    ("ispresent", 1, Some(1)),
    ("coalesce", 1, None),
    ("unmask", 1, Some(1)),
    (JSON_PARSE, 1, Some(1)),
    // Non-aggregation `stats` functions.
    ("earliest", 1, Some(1)),
    ("latest", 1, Some(1)),
    ("sortsfirst", 1, Some(1)),
    ("sortslast", 1, Some(1)),
    // Strings.
    ("isempty", 1, Some(1)),
    ("isblank", 1, Some(1)),
    ("strlen", 1, Some(1)),
    ("strcontains", 2, Some(3)),
    ("lower", 1, Some(1)),
    ("tolower", 1, Some(1)),
    ("upper", 1, Some(1)),
    ("toupper", 1, Some(1)),
    ("concat", 1, None),
    ("replace", 3, Some(3)),
    ("substr", 2, Some(3)),
    ("trim", 1, Some(2)),
    ("ltrim", 1, Some(2)),
    ("rtrim", 1, Some(2)),
    // Arithmetic.
    ("abs", 1, Some(1)),
    ("ceil", 1, Some(1)),
    ("floor", 1, Some(1)),
    ("sqrt", 1, Some(1)),
    ("log", 1, Some(1)),
    ("greatest", 1, None),
    ("least", 1, None),
    // Datetime.
    ("datefloor", 2, Some(2)),
    ("dateceil", 2, Some(2)),
    ("frommillis", 1, Some(1)),
    ("tomillis", 1, Some(1)),
    // IP addresses.
    ("isvalidip", 1, Some(1)),
    ("isvalidipv4", 1, Some(1)),
    ("isvalidipv6", 1, Some(1)),
    ("isipinsubnet", 2, Some(2)),
    ("isipv4insubnet", 2, Some(2)),
    ("isipv6insubnet", 2, Some(2)),
];

/// The entry [`FUNCTION_ARITIES`] holds for `name`, matched however the call cased it.
fn function_arity(name: &str) -> Option<Arity> {
    let lowercased = name.to_lowercase();
    FUNCTION_ARITIES
        .iter()
        .find(|(function, _, _)| *function == lowercased)
        .map(|(_, least, most)| Arity {
            least: *least,
            most: *most,
        })
}

/// `arguments` with every LITERAL in it blanked out, so a scan over the result reads only
/// text the query means as an expression.
///
/// Two kinds of literal carry text of the caller's own: a quoted string — the glob a `parse`
/// command extracts with, a value a `filter` compares against — and the regular expression a
/// `parse` or `filter` command matches with, which is read where that command's own check
/// reads it ([`super::regex_literal`]). Blanking keeps every offset, so a failure found after
/// one still points at the query's own characters.
fn masked_literals(command: &str, arguments: &str) -> String {
    let mut masked: Vec<char> = arguments.chars().collect();
    let mut index = 0usize;
    while index < masked.len() {
        let quote = masked[index];
        if quote != '\'' && quote != '"' {
            index += 1;
            continue;
        }
        masked[index] = ' ';
        let mut at = index + 1;
        while at < masked.len() {
            let inside = masked[at];
            masked[at] = ' ';
            at += 1;
            // A quote the string escapes is part of it rather than its end.
            if inside == '\\' {
                if at < masked.len() {
                    masked[at] = ' ';
                    at += 1;
                }
                continue;
            }
            if inside == quote {
                break;
            }
        }
        index = at;
    }
    if command == super::PARSE || command == super::FILTER {
        let text: String = masked.iter().collect();
        for literal in super::command_regex_literals(command, &text, 0) {
            let slashes = if literal.closed { 2 } else { 1 };
            let end = literal
                .offset
                .saturating_add(literal.pattern.chars().count() + slashes)
                .min(masked.len());
            for blanked in masked.iter_mut().take(end).skip(literal.offset) {
                *blanked = ' ';
            }
        }
    }
    masked.iter().collect()
}

/// Whether `character` can open the name of a function.
fn is_name_start(character: char) -> bool {
    character.is_alphabetic() || character == '_'
}

/// Whether `character` can stand inside one.
fn is_name_character(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

#[cfg(test)]
mod tests {
    use super::{
        aggregate_call_failure, argument_count, calls, function_call_failure, is_named_function,
        masked_literals, NAMED_FUNCTIONS,
    };
    use crate::state::insights::expression::{GROUPING_FUNCTIONS, SCALAR_FUNCTIONS};

    /// Every function this emulator EVALUATES compiles: the compiler may not refuse a call the
    /// execution would have computed, whatever the catalogue lists.
    #[test]
    fn every_function_the_execution_evaluates_compiles() {
        let evaluated = SCALAR_FUNCTIONS
            .iter()
            .chain(GROUPING_FUNCTIONS.iter())
            // The aggregate spellings `AggregateFunction::parse` reads.
            .chain(
                [
                    "count",
                    "count_distinct",
                    "distinct_count",
                    "dc",
                    "sum",
                    "avg",
                    "average",
                    "mean",
                    "min",
                    "max",
                ]
                .iter(),
            );
        for name in evaluated {
            assert!(
                is_named_function(name),
                "case {name:?}: a function the execution evaluates must compile"
            );
        }
        for name in NAMED_FUNCTIONS {
            assert_eq!(
                name,
                name.to_lowercase(),
                "case {name:?}: the catalogue is lowercased, so a call is matched case-insensitively"
            );
        }
    }

    /// A call is read out of the expression text alone: a name inside a quoted glob or inside
    /// the regular expression a command matches with is the caller's own text.
    #[test]
    fn a_name_inside_a_literal_is_not_a_call() {
        // (case, command, arguments, whether a call to something unknown is found)
        let cases: [(&str, &str, &str, bool); 9] = [
            ("a glob naming no function", "parse", r#" @message "frobnicate(*)" as x"#, false),
            (
                "a regular expression with a group",
                "parse",
                r" @message /frobnicate(?<x>\d+)/",
                false,
            ),
            (
                "a regular expression in a filter",
                "filter",
                " @message like /frobnicate(a|b)/",
                false,
            ),
            ("a known call beside a literal", "filter", r#" svc = "a(b)" and ispresent(lat)"#, false),
            ("an unknown call", "stats", " bogusfn(ms) as z", true),
            ("a known call", "stats", " count(*) as n by bin(1m)", false),
            // A call of the language short of an argument its signature requires is a failure
            // too, whether the argument was left out or written as something the signature does
            // not admit.
            (
                "a date truncation with no period",
                "fields",
                " datefloor(@timestamp) as floored",
                true,
            ),
            (
                "a date truncation whose period is no span of time",
                "fields",
                " datefloor(@timestamp, 1x) as floored",
                true,
            ),
            (
                "a date truncation with its period",
                "fields",
                " datefloor(@timestamp, 1h) as floored",
                false,
            ),
        ];
        for (case, command, arguments, expected) in cases {
            let found = function_call_failure(command, arguments, 0, (0, arguments.len()));
            assert_eq!(
                found.is_some(),
                expected,
                "case {case:?}: expected unknown-call {expected}, got {found:?}"
            );
        }
        // Blanking keeps the length, so every offset a later failure reports still points at
        // the query's own characters.
        let arguments = r#" @message "svc=*" as svc"#;
        let masked = masked_literals("parse", arguments);
        assert_eq!(
            masked.chars().count(),
            arguments.chars().count(),
            "masking a literal keeps the arguments' length, got {masked:?}"
        );
    }

    /// How many arguments a call was given is read off the commas at the call's OWN bracket
    /// depth, so a nested call's own list is not counted into the call that carries it.
    #[test]
    fn a_calls_arguments_are_counted_at_its_own_bracket_depth() {
        // (case, the arguments text, how many arguments the FIRST call was given)
        let cases: [(&str, &str, usize); 6] = [
            ("no arguments at all", " jsonParse()", 0),
            ("nothing but blank space", " jsonParse(  )", 0),
            ("one field", " jsonParse(@message)", 1),
            ("two fields", " jsonParse(@message, 2)", 2),
            ("one nested call of two arguments", " jsonParse(concat(a, b))", 1),
            ("a nested call beside a field", " jsonParse(concat(a, b), c)", 2),
        ];
        for (case, arguments, expected) in cases {
            let characters: Vec<char> = arguments.chars().collect();
            let found = calls(&characters);
            let call = found
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: the text carries a call"));
            let counted = argument_count(&characters, call);
            assert_eq!(
                counted, expected,
                "case {case:?}: expected {expected} argument(s), got {counted}"
            );
        }
    }

    /// RULE: a call outside the argument count its signature is written over is a failure, and
    /// WHICH sentence that failure states follows from how the compiler reads the call — the
    /// count and the command's span for a function it resolves by name, and the fixed
    /// undiagnosed sentence for one the grammar writes as a form of its own.
    ///
    /// The rows span both directions of the count, a signature with a fixed number of operands,
    /// one whose last operand is optional, one written over a list, and both classes of
    /// function.
    #[test]
    fn a_calls_argument_count_is_judged_against_its_signature() {
        // (case, command, arguments, the sentence the failure states — `None` for a count the
        // signature admits)
        let cases: [(&str, &str, &str, Option<&str>); 14] = [
            ("a one-operand call given its operand", "fields", " isempty(v)", None),
            (
                "the same call given two",
                "fields",
                " isempty(v, w)",
                Some("Too Many Arguments ([0,14])"),
            ),
            (
                "the same call given none",
                "fields",
                " isempty()",
                Some("Too Few Arguments ([0,10])"),
            ),
            ("a two-operand call given both", "fields", " strcontains(v, 'a')", None),
            (
                // Its signature admits a third operand beside the two it needs.
                "the same call given three",
                "fields",
                " strcontains(v, 'a', 1)",
                None,
            ),
            (
                "the same call given four",
                "fields",
                " strcontains(v, 'a', 1, 2)",
                Some("Too Many Arguments ([0,26])"),
            ),
            (
                "the same call given one",
                "fields",
                " strcontains(v)",
                Some("Too Few Arguments ([0,15])"),
            ),
            ("an optional last operand left out", "fields", " substr(v, 0)", None),
            ("the same operand written", "fields", " substr(v, 0, 2)", None),
            (
                "one argument past it",
                "fields",
                " substr(v, 0, 2, 3)",
                Some("Too Many Arguments ([0,19])"),
            ),
            ("a list of operands", "fields", " coalesce(a, b, c, d)", None),
            (
                // An ARITHMETIC function: the grammar writes it as an arithmetic expression, so
                // a call whose operands that form does not admit is no expression at all.
                "an arithmetic call given no operand",
                "fields",
                " abs()",
                Some("Query cannot be compiled"),
            ),
            (
                "an arithmetic call given two operands",
                "fields",
                " abs(a, b)",
                Some("Query cannot be compiled"),
            ),
            (
                "a stats selection given no field",
                "stats",
                " earliest() as e",
                Some("Query cannot be compiled"),
            ),
        ];
        for (case, command, arguments, expected) in cases {
            // The clause the refusal points at is the whole command; these rows state the
            // arguments alone, so the clause spans the text in hand.
            let clause = (0, arguments.chars().count() + 1);
            let found = function_call_failure(command, arguments, 0, clause);
            let said = found.as_ref().and_then(|failure| failure.refusal.clone());
            assert_eq!(
                said.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {found:?}"
            );
        }
    }

    /// RULE: a function that computes over a GROUP may be called only in a `stats` command, the
    /// one command of a pipeline that folds one.
    ///
    /// The rows span which function is called — an aggregation, a selection by event time, a
    /// selection by sort order — and a scalar call, which is no aggregate and stands anywhere.
    #[test]
    fn an_aggregate_call_is_a_failure_of_the_command_that_writes_it() {
        // (case, arguments, whether the command may not write such a call)
        let cases: [(&str, &str, bool); 6] = [
            ("a total", " sum(amt) as t", true),
            ("a count of the records", " count(*) as n", true),
            ("a selection by event time", " latest(amt) as newest", true),
            ("a selection by sort order", " sortsFirst(v) as first", true),
            ("a distinct count under another spelling", " dc(v) as n", true),
            ("a scalar call, which aggregates nothing", " lower(v) as l", false),
        ];
        for (case, arguments, expected) in cases {
            let clause = (0, arguments.chars().count() + 1);
            let found = aggregate_call_failure("fields", arguments, "fieldssum", clause);
            assert_eq!(
                found.is_some(),
                expected,
                "case {case:?}: expected a failure {expected}, got {found:?}"
            );
        }
    }
}
