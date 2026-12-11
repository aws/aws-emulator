// SPDX-License-Identifier: CC0-1.0

//! The seam list at the top of `src/service.rs` against the seams that file implements.
//!
//! The RULE: the module doc of a service lists each behavioural seam ONCE, states as many
//! seams as it bullets, and what it says a seam does is what that seam's code does — and
//! the set it is held against is DERIVED from the file's own `impl … Service for …` block
//! rather than written out beside the check. A census kept as a constant of the suite
//! holds nothing to the code: a seam the file gains is then documented nowhere and checked
//! by nothing, which is the one direction of drift that leaves an editor no rule at all for
//! behaviour this service depends on. Two bullets for one seam, a bullet that credits the
//! framework's default to a seam this service overrides, or a bullet naming a method the
//! file no longer implements leave an editor two rules for one seam and neither can be
//! trusted: following the wrong one removes working behaviour.
//!
//! [`drift`] is the whole reading: handed a service file's source, it answers every
//! disagreement between the seam list and the `impl` block below it, in BOTH directions —
//! a seam the block implements that no bullet names, and a bullet naming a method the block
//! does not implement — and it reads every seam's BODY, not only the bodies of the seams
//! that answer an `Option`. Which seams exist, and which of them answer an `Option` (where
//! `None` keeps the framework's behaviour and `Some(..)` replaces it), are read off the
//! block's own signatures, so a seam this service edits later is covered without a new row.
//! The one method of the trait that is NOT a seam is the model-derived accessor
//! ([`DEFINITION_ACCESSOR`]), and the file is held to documenting it outside the list;
//! anything else the block implements is a seam and needs its bullet.
//!
//! The rows span what the rule generalises over: [`drift`] is applied to this crate's own
//! `src/service.rs`, which must answer none, and to a table of fabricated files that each
//! differ from an agreeing one in ONE way — a seam added to the block with no bullet
//! (including one declared with modifiers before its `fn`), a bullet whose method was
//! dropped (including a seam that answers no `Option`), a seam bulleted twice, a header
//! that counts wrong, a body that replaces the default under a bullet crediting the
//! framework and the other way round, a bullet that omits the default prose, a body that
//! states nothing, a body written on its signature's own line, a file with no such block,
//! and a doc with no counted header.
//!
//! The last test closes the loop on the wire: the routing-error seam's bullet names a
//! status, that status is the one restJson1 renders for a request that named no operation,
//! and it is what the emulator answers such a request — finished through this service's
//! front door (the charset-qualified media type and the body-derived validator), exactly
//! as an answer that DID name an operation is. So the bullet cannot state a rendering the
//! response path does not produce.
//!
//! The request harness is [`super::response_front_door`]'s, which owns the front-door rule
//! these answers are checked against.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::response_front_door::{
    call, components_uri, emulator, APP_ID, ENVIRONMENT, JSON_CONTENT_TYPE,
};

/// The mark a bullet carries to say this service answers the seam itself rather than
/// leaving it to the framework — the convention the seam list is written in.
const OVERRIDDEN_MARK: &str = "THIS SERVICE";

/// The prose a bullet states the framework's own behaviour with, which a seam whose body
/// answers nothing but `None` must carry.
const DEFAULT_PROSE: &str = "default returns `None`";

/// The number words a seam-list header may count with, so the header's own count is
/// checked against the bullets under it rather than trusted.
const NUMBER_WORDS: [(&str, usize); 8] = [
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
];

/// The phrase the seam list's header carries, which is where the list begins.
const SEAM_LIST_HEADER: &str = "seams are yours to change";

/// The text an `impl` line carries when it implements the framework's service trait: the
/// block whose methods ARE the seams this suite derives its census from.
const IMPLEMENTS_THE_TRAIT: &str = "Service for";

/// The one method of that block which is no behavioural seam: the accessor through which
/// the generated, model-derived half of the service is reached rather than edited. It is
/// documented in its own prose outside the list, so it carries no bullet; every OTHER
/// method of the block is a seam and is held to having one.
const DEFINITION_ACCESSOR: &str = "definition";

/// The file under test, pinned at COMPILE time rather than read from disk when the test
/// runs, so the suite checks the source it was built from and touches no filesystem.
const SERVICE_SOURCE: &str = include_str!("../../src/service.rs");

/// The path the assertions name, so a failure says which file to edit.
const SERVICE_PATH: &str = "src/service.rs";

/// The module doc of a file: its `//!` lines, with that prefix removed, one per line.
///
/// [`super::miss_rule_prose_census`]'s `module_doc_summary` collapses the same lines into one
/// string, which a prose rule is matched against; the seam list is a LIST, so this rule
/// needs the lines themselves — the header, its bullets and the blank line that ends them.
fn module_doc(source: &str) -> Vec<String> {
    source
        .lines()
        .map(str::trim_start)
        .filter(|line| line.starts_with("//!"))
        .map(|line| line.trim_start_matches("//!").trim().to_string())
        .collect()
}

/// One bullet of the seam list: the seam it names, and its whole text with the
/// continuation lines joined on (so a sentence wrapped over several lines is one
/// sentence again).
#[derive(Debug)]
struct Bullet {
    name: String,
    text: String,
}

/// The seam list of a module doc: the header line that counts the seams, and the bullets
/// under it up to the first blank doc line after them.
#[derive(Debug)]
struct SeamList {
    /// The header's own count, from its number word.
    counted: Option<usize>,
    bullets: Vec<Bullet>,
}

/// The backticked word a bullet opens with, which is the seam it is about.
fn bulleted_name(line: &str) -> Option<String> {
    let rest = line.strip_prefix("- ")?;
    let inside = rest.strip_prefix('`')?;
    let (name, _) = inside.split_once('`')?;
    Some(name.to_string())
}

/// The seam list of a module doc, or `None` when the doc opens no counted seam-list
/// header — which is itself a disagreement [`drift`] reports rather than a panic, so one
/// unparsable file does not hide the readings of the rest.
fn parse_seam_list(doc: &[String]) -> Option<SeamList> {
    let header = doc.iter().position(|line| line.contains(SEAM_LIST_HEADER))?;
    let counted = doc[header].split_whitespace().next().and_then(|word| {
        let word = word.to_ascii_lowercase();
        NUMBER_WORDS
            .iter()
            .find(|(spelled, _)| *spelled == word)
            .map(|(_, count)| *count)
    });

    let mut bullets: Vec<Bullet> = Vec::new();
    for line in &doc[header + 1..] {
        if let Some(name) = bulleted_name(line) {
            bullets.push(Bullet {
                name,
                text: line.clone(),
            });
            continue;
        }
        if line.is_empty() {
            // The list ends at the first blank doc line after it; a blank line before it
            // (between the header and the first bullet) is skipped.
            if bullets.is_empty() {
                continue;
            }
            break;
        }
        if let Some(last) = bullets.last_mut() {
            last.text.push(' ');
            last.text.push_str(line);
        }
    }

    Some(SeamList { counted, bullets })
}

/// The characters a line can consist of and still carry no statement: the block
/// delimiters and separators rustfmt puts on lines of their own.
const STRUCTURE_ONLY: &str = "{}()[],;";

/// A line with its comment stripped, so neither prose nor a brace inside a comment is read
/// as code.
///
/// [`super::miss_rule_prose_census`]'s `code_of` drops whole comment LINES from a file; this
/// one trims the comment off the end of one line, which is what counting a block's braces
/// needs.
fn code_of_line(line: &str) -> &str {
    line.split("//").next().unwrap_or_default().trim()
}

/// The comment-stripped lines INSIDE the `impl … Service for …` block of `source`, or
/// `None` when the file has no such block (or one that never closes).
///
/// This block is the census: the methods it declares are the seams the file implements,
/// which is what the seam list is checked against. The braces are counted over the
/// comment-stripped lines, so neither rustfmt's indentation nor a brace inside a comment
/// decides where the block ends.
fn impl_block(source: &str) -> Option<Vec<String>> {
    let mut found = false;
    let mut started = false;
    let mut depth = 0isize;
    let mut block: Vec<String> = Vec::new();

    for line in source.lines() {
        let code = code_of_line(line);
        if !found {
            found = code.starts_with("impl") && code.contains(IMPLEMENTS_THE_TRAIT);
            if !found {
                continue;
            }
        }
        depth += code.matches('{').count() as isize - code.matches('}').count() as isize;
        if !started {
            // The `impl` header may wrap over several lines; the block starts at the one
            // that opens it, and that line declares no method of its own.
            started = depth > 0;
            continue;
        }
        if depth <= 0 {
            return Some(block);
        }
        block.push(code.to_string());
    }
    None
}

/// One method the `impl` block declares: the name its bullet carries, and whether it
/// ANSWERS an `Option` — the shape of an opt-in override, where `None` keeps the
/// framework's behaviour and `Some(..)` replaces it. A seam answering anything else (a
/// `bool`, say) has no such default to claim, so only its body's presence is read.
///
/// Both are read off the block's own signature, so neither is written down beside the
/// check.
#[derive(Debug)]
struct Implemented {
    name: String,
    answers_an_option: bool,
}

/// The name the signature text declares: the word after `fn`, up to its parameter list or
/// its generics.
///
/// The modifiers before `fn` are not enumerated, so a seam written `async fn`,
/// `pub(crate) fn` or `unsafe fn` is read like any other rather than dropped from the
/// census — which would reopen the hole this suite exists to close.
fn declared_name(signature: &str) -> Option<String> {
    let (_, rest) = signature.split_once("fn ")?;
    let end = rest.find(['(', '<']).unwrap_or(rest.len());
    let name = rest[..end].trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Whether the signature text's RETURN type is an `Option`.
fn answers_an_option(signature: &str) -> bool {
    signature
        .split_once("->")
        .is_some_and(|(_, returned)| returned.trim_start().starts_with("Option<"))
}

/// The methods the `impl` block declares, in file order: every `fn` at the block's own
/// nesting level, so a `fn` nested inside a body is not read as a seam. A declaration is
/// read whatever modifiers it carries, and whether its body is wrapped over several lines
/// or written on the signature's own.
fn implemented_methods(block: &[String]) -> Vec<Implemented> {
    let mut methods: Vec<Implemented> = Vec::new();
    let mut depth = 0isize;
    let mut signature: Option<String> = None;

    for code in block {
        let opens = code.matches('{').count() as isize;
        let delta = opens - code.matches('}').count() as isize;
        if depth > 0 {
            // Inside a method body, which declares no seam of its own.
            depth += delta;
            continue;
        }
        match signature.as_mut() {
            // A signature wrapped over several lines: join the rest of it on.
            Some(collected) => {
                collected.push(' ');
                collected.push_str(code);
            }
            // At the block's own level a line that names `fn` opens a method, whatever
            // modifiers precede it; an attribute or a blank line names none.
            None if code.contains("fn ") => {
                signature = Some(code.clone());
            }
            None => continue,
        }
        // The body opens on this line, whether or not it also closes on it.
        if opens > 0 {
            let text = signature.take().expect("the signature collected above");
            if let Some(name) = declared_name(&text) {
                methods.push(Implemented {
                    name,
                    answers_an_option: answers_an_option(&text),
                });
            }
            depth += delta;
        }
    }
    methods
}

/// The statements of the method `name` within an `impl` block's comment-stripped lines:
/// its body with the lines that carry only block delimiters dropped, so what the body
/// ANSWERS is read from code rather than from the prose around it. `None` when the block
/// declares no such method, or when its body does not close.
fn body_of(block: &[String], name: &str) -> Option<Vec<String>> {
    let signature = format!("fn {name}(");
    let mut depth = 0isize;
    let mut opened = false;
    let mut body: Vec<String> = Vec::new();

    for code in block.iter().skip_while(|code| !code.contains(&signature)) {
        let opens = code.matches('{').count() as isize;
        let closes = code.matches('}').count() as isize;
        if !opened {
            // The signature may wrap over several lines; the body starts at the one that
            // opens it, which carries no statement of its own.
            if opens == 0 {
                continue;
            }
            opened = true;
            depth = opens - closes;
            if depth > 0 {
                continue;
            }
            // A body opened AND closed on its signature's own line states what it answers
            // between those braces, so that is its one statement.
            let inside = code
                .split_once('{')
                .and_then(|(_, rest)| rest.rsplit_once('}'))
                .map(|(inside, _)| inside.trim())
                .unwrap_or_default();
            if !inside.is_empty() && !inside.chars().all(|c| STRUCTURE_ONLY.contains(c)) {
                body.push(inside.to_string());
            }
            return Some(body);
        }
        depth += opens - closes;
        if depth <= 0 {
            return Some(body);
        }
        if !code.is_empty() && !code.chars().all(|c| STRUCTURE_ONLY.contains(c)) {
            body.push(code.clone());
        }
    }
    None
}

/// Whether a seam's body KEEPS the framework's behaviour: an opt-in override does that by
/// answering nothing but `None`, having at most discarded the argument it was handed. Any
/// other statement is this service answering the seam itself, whatever expression it
/// answers with.
fn keeps_the_frameworks_default(body: &[String]) -> bool {
    body.iter()
        .all(|statement| statement == "None" || statement.starts_with("let _ ="))
}

/// Every disagreement between a service file's seam list and the seams the file
/// implements, one message per disagreement, each naming its case. Empty means the list
/// states the code.
///
/// The census is derived here and nowhere else: the seams come from the file's `impl`
/// block, so BOTH directions are closed — a method the block declares with no bullet, and
/// a bullet naming a method the block does not declare, are each reported — and every
/// seam's body is read, whatever its return type.
fn drift(source: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let doc = module_doc(source);

    let Some(block) = impl_block(source) else {
        found.push(format!(
            "case \"the seam census\": the seams are derived from the file's \
             `impl … {IMPLEMENTS_THE_TRAIT} …` block, and there is no such block that closes"
        ));
        return found;
    };
    let implemented = implemented_methods(&block);
    if !implemented
        .iter()
        .any(|method| method.name == DEFINITION_ACCESSOR)
    {
        found.push(format!(
            "case \"the seam census\": the block must declare the model-derived accessor \
             `{DEFINITION_ACCESSOR}`, so the methods read as seams are the ones that are \
             seams; got {implemented:?}"
        ));
    }
    let seams: Vec<&Implemented> = implemented
        .iter()
        .filter(|method| method.name != DEFINITION_ACCESSOR)
        .collect();
    if seams.is_empty() {
        found.push(
            "case \"the seam census\": the block must declare at least one behavioural \
             seam beside the accessor, got none"
                .to_string(),
        );
    }
    let names: Vec<&str> = seams.iter().map(|seam| seam.name.as_str()).collect();

    let accessor_prose = format!("`{DEFINITION_ACCESSOR}`");
    if !doc.iter().any(|line| line.contains(&accessor_prose)) {
        found.push(format!(
            "case \"the model-derived accessor\": it is the one method of the block that is \
             no seam, so the module doc must state it as {accessor_prose} outside the seam \
             list"
        ));
    }

    let Some(list) = parse_seam_list(&doc) else {
        found.push(format!(
            "case \"the seam list's header\": the module doc must open the list with a \
             counted header naming {SEAM_LIST_HEADER:?}, so the list can be checked against \
             the {} seams the file implements",
            seams.len()
        ));
        return found;
    };

    // How often each seam is bulleted.
    let mut bulleted: BTreeMap<&str, usize> = BTreeMap::new();
    for bullet in &list.bullets {
        *bulleted.entry(bullet.name.as_str()).or_default() += 1;
    }

    if list.counted != Some(list.bullets.len()) {
        found.push(format!(
            "case \"the seam list's header\": the header counts {:?} seams but the list has \
             {} bullets ({bulleted:?})",
            list.counted,
            list.bullets.len()
        ));
    }

    // The direction a hand-kept census cannot close: a seam the file implements.
    for seam in &seams {
        let case = seam.name.as_str();
        let count = bulleted.get(case).copied().unwrap_or_default();
        if count != 1 {
            found.push(format!(
                "case {case:?}: every seam the file implements is bulleted exactly once, got \
                 {count} bullets for it"
            ));
            continue;
        }

        let bullet = list
            .bullets
            .iter()
            .find(|bullet| bullet.name == seam.name)
            .expect("the bullet counted above");

        // The file is consulted for EVERY seam, whatever it answers: a bullet whose seam
        // states nothing in code documents behaviour that is not there.
        let Some(body) = body_of(&block, case) else {
            found.push(format!(
                "case {case:?}: the block declares the seam, so its body must be readable \
                 and closed"
            ));
            continue;
        };
        if body.is_empty() {
            found.push(format!(
                "case {case:?}: the bullet states what this seam does, so its body must \
                 state something; it states nothing"
            ));
            continue;
        }
        if !seam.answers_an_option {
            // Nothing to claim: a seam that answers no `Option` has no `None` default to
            // keep or replace, so its body is read for presence alone.
            continue;
        }

        // What the code answers: nothing but `None` (the seam keeps the framework's
        // behaviour) or anything else (this service answers it itself).
        let replaces_the_default = !keeps_the_frameworks_default(&body);
        let claims_an_override = bullet.text.contains(OVERRIDDEN_MARK);
        if claims_an_override != replaces_the_default {
            found.push(format!(
                "case {case:?}: the bullet marks the seam as this service's own \
                 ({claims_an_override}) but its body answers the framework's default \
                 ({}); bullet: {:?}",
                !replaces_the_default,
                bullet.text
            ));
            continue;
        }
        if !replaces_the_default && !bullet.text.contains(DEFAULT_PROSE) {
            found.push(format!(
                "case {case:?}: a seam whose body answers only `None` is documented as \
                 keeping the framework's default ({DEFAULT_PROSE:?}), got {:?}",
                bullet.text
            ));
        }
    }

    // …and the other direction: a bullet for a method the file does not implement, which
    // leaves a rule behind for code that is gone.
    for bullet in &list.bullets {
        if names.contains(&bullet.name.as_str()) {
            continue;
        }
        let case = bullet.name.as_str();
        let why = if bullet.name == DEFINITION_ACCESSOR {
            "is the model-derived accessor, which the doc states in its own prose rather \
             than as a seam"
        } else {
            "names no method of the block"
        };
        found.push(format!(
            "case {case:?}: every bullet of the seam list is about a seam the file \
             implements; this one {why} (the file implements {names:?})"
        ));
    }

    found
}

/// Every seam this crate's `src/service.rs` implements is bulleted once, the header's
/// count is the number of bullets, every bullet is about a seam the file implements, and
/// each bullet states what its seam's code does.
#[test]
fn the_seam_list_documents_each_seam_once_and_states_what_the_code_does() {
    let block = impl_block(SERVICE_SOURCE).unwrap_or_else(|| {
        panic!("{SERVICE_PATH}: expected an `impl … {IMPLEMENTS_THE_TRAIT} …` block that closes")
    });
    let implemented = implemented_methods(&block);
    // The derivation's own self-check: a reading that found nothing would hold the list to
    // nothing, which is the defect this suite is about.
    assert!(
        implemented.len() >= 2,
        "{SERVICE_PATH}: expected the seams to be derived from its `impl` block, got \
         {implemented:?} from {} lines of it",
        block.len()
    );
    assert!(
        implemented
            .iter()
            .any(|method| method.name == DEFINITION_ACCESSOR),
        "{SERVICE_PATH}: expected the derivation to find the accessor `{DEFINITION_ACCESSOR}` \
         among {implemented:?}"
    );

    let found = drift(SERVICE_SOURCE);
    assert!(
        found.is_empty(),
        "case {SERVICE_PATH:?}: its seam list must state the seams it implements; got {} \
         disagreement(s):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The model-derived accessor every fabricated file carries: no seam, so it is bulleted
/// nowhere.
const FABRICATED_ACCESSOR: &str = "    fn definition(&self) -> &dyn ErasedServiceDefinition {
        &self.entry
    }";

/// A seam that REPLACES the framework's default: its body answers `Some(..)`.
const REPLACING_SEAM: &str = "    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        Some(reworded(refusal))
    }";

/// The bullet that states it, carrying the mark for a seam this service answers itself.
const REPLACING_BULLET: &str =
    "- `override_refusal` — how this service words a refused request. THIS SERVICE words \
     one here.";

/// A seam that KEEPS the framework's default: its body discards its argument and answers
/// `None`, with its signature wrapped the way rustfmt wraps it.
const KEEPING_SEAM: &str = "    fn override_framework_error(
        &self,
        error: &ProtocolError,
    ) -> Option<Response> {
        let _ = error;
        None
    }";

/// The bullet that states it, carrying the framework-default prose.
const KEEPING_BULLET: &str = "- `override_framework_error` — how this service words a \
                              transport-level failure. The default returns `None`, keeping \
                              the entry's rendering.";

/// A seam that answers no `Option`, so it has no `None` default to keep or replace: the
/// shape whose body a census keyed on the return type would never read.
const BOOL_SEAM: &str = "    fn can_handle(&self, parts: &Parts) -> bool {
        resolve_route_key(parts) == Some(self.signing_name())
    }";

/// The bullet that states it.
const BOOL_BULLET: &str = "- `can_handle` — which requests this service claims.";

/// A seam carrying modifiers before its `fn`, which a census keyed on the plain `fn`
/// spelling would drop — the same unchecked direction a hand-kept census leaves open.
const MODIFIED_SEAM: &str =
    "    pub(crate) async fn override_operation(&self, req: &Request) -> Option<&dyn Erased> {
        Some(self.wrapper(req))
    }";

/// A seam whose whole body is written on its signature's own line, which still states what
/// it answers.
const ONE_LINE_SEAM: &str =
    "    fn override_routing_error(&self, req: &Request) -> Option<Response> { Some(served(req)) }";

/// The bullet that states it, naming the rendering this service puts there.
const ONE_LINE_BULLET: &str = "- `override_routing_error` — how this service words a \
                               request that named no operation. THIS SERVICE renders the \
                               protocol's own 501 here.";

/// A fabricated service file: a module doc whose seam list is `bullets` under a header
/// counting `counted`, and an `impl` block implementing the accessor plus `methods`.
///
/// Every case below is this file with ONE thing changed, so what a case proves is the
/// reading of that one difference and not of the file around it.
fn fabricate(counted: &str, bullets: &[&str], methods: &[&str]) -> String {
    let mut source = String::from("//! A fabricated service file, written by this suite.\n//!\n");
    source.push_str(&format!(
        "//! {counted} opt-in {SEAM_LIST_HEADER}; every one defaults to the framework's\n\
         //! own behaviour:\n//!\n"
    ));
    for bullet in bullets {
        source.push_str(&format!("//! {bullet}\n"));
    }
    source.push_str(
        "//!\n//! The model-derived half is reached, not edited, through the one \
         `definition`\n//! method below.\n\nuse smithy_server_runtime::Service;\n\n\
         impl Service for Fabricated {\n",
    );
    source.push_str(FABRICATED_ACCESSOR);
    for method in methods {
        source.push('\n');
        source.push_str(method);
    }
    source.push_str("\n}\n");
    source
}

/// One reading of [`drift`] over a fabricated file: what the file does, and the phrases the
/// disagreement it must answer carries. An empty `expected` is a file that agrees.
struct Case {
    about: &'static str,
    source: String,
    expected: &'static [&'static str],
}

/// A file whose seam list and `impl` block agree, which every other case departs from.
fn agreeing() -> String {
    fabricate(
        "Three",
        &[REPLACING_BULLET, KEEPING_BULLET, BOOL_BULLET],
        &[REPLACING_SEAM, KEEPING_SEAM, BOOL_SEAM],
    )
}

/// [`drift`] reads both directions of the census, and every seam's body, over files that
/// each depart from an agreeing one in one way.
#[test]
fn the_derived_census_reports_every_way_the_list_and_the_code_can_disagree() {
    let cases = vec![
        Case {
            about: "a list that states the seams the block implements",
            source: agreeing(),
            expected: &[],
        },
        Case {
            about: "a seam the block implements that no bullet names",
            source: fabricate(
                "Two",
                &[REPLACING_BULLET, KEEPING_BULLET],
                &[REPLACING_SEAM, KEEPING_SEAM, BOOL_SEAM],
            ),
            expected: &["\"can_handle\"", "got 0 bullets"],
        },
        Case {
            about: "a bullet whose seam was dropped from the block, answering no `Option`",
            source: fabricate(
                "Three",
                &[REPLACING_BULLET, KEEPING_BULLET, BOOL_BULLET],
                &[REPLACING_SEAM, KEEPING_SEAM],
            ),
            expected: &["\"can_handle\"", "names no method of the block"],
        },
        Case {
            about: "a bullet whose seam that answers an `Option` was dropped",
            source: fabricate(
                "Three",
                &[REPLACING_BULLET, KEEPING_BULLET, BOOL_BULLET],
                &[KEEPING_SEAM, BOOL_SEAM],
            ),
            expected: &["\"override_refusal\"", "names no method of the block"],
        },
        Case {
            about: "one seam bulleted twice",
            source: fabricate(
                "Three",
                &[REPLACING_BULLET, REPLACING_BULLET, BOOL_BULLET],
                &[REPLACING_SEAM, BOOL_SEAM],
            ),
            expected: &["\"override_refusal\"", "got 2 bullets"],
        },
        Case {
            about: "a header counting more seams than the list bullets",
            source: fabricate(
                "Four",
                &[REPLACING_BULLET, KEEPING_BULLET, BOOL_BULLET],
                &[REPLACING_SEAM, KEEPING_SEAM, BOOL_SEAM],
            ),
            expected: &["the header counts", "Some(4)"],
        },
        Case {
            about: "the accessor bulleted as if it were a seam",
            source: fabricate(
                "Four",
                &[
                    REPLACING_BULLET,
                    KEEPING_BULLET,
                    BOOL_BULLET,
                    "- `definition` — the generated entry.",
                ],
                &[REPLACING_SEAM, KEEPING_SEAM, BOOL_SEAM],
            ),
            expected: &["\"definition\"", "model-derived accessor"],
        },
        Case {
            about: "a seam that replaces the default under a bullet crediting the framework",
            source: fabricate(
                "Two",
                &[
                    "- `override_refusal` — how this service words a refused request. The \
                     default returns `None`.",
                    BOOL_BULLET,
                ],
                &[REPLACING_SEAM, BOOL_SEAM],
            ),
            expected: &["\"override_refusal\"", "the bullet marks the seam"],
        },
        Case {
            about: "a seam that keeps the default under a bullet claiming this service's own",
            source: fabricate(
                "Two",
                &[
                    "- `override_framework_error` — THIS SERVICE words a transport-level \
                     failure here.",
                    BOOL_BULLET,
                ],
                &[KEEPING_SEAM, BOOL_SEAM],
            ),
            expected: &["\"override_framework_error\"", "the bullet marks the seam"],
        },
        Case {
            about: "a seam that keeps the default under a bullet that omits the prose for it",
            source: fabricate(
                "Two",
                &[
                    "- `override_framework_error` — how this service words a transport-level \
                     failure.",
                    BOOL_BULLET,
                ],
                &[KEEPING_SEAM, BOOL_SEAM],
            ),
            expected: &[
                "\"override_framework_error\"",
                "keeping the framework's default",
            ],
        },
        Case {
            about: "a bulleted seam whose body states nothing",
            source: fabricate(
                "Two",
                &[REPLACING_BULLET, BOOL_BULLET],
                &[
                    "    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {\n    }",
                    BOOL_SEAM,
                ],
            ),
            expected: &["\"override_refusal\"", "it states nothing"],
        },
        Case {
            about: "a seam declared with modifiers before its `fn`, that no bullet names",
            source: fabricate(
                "Two",
                &[REPLACING_BULLET, BOOL_BULLET],
                &[REPLACING_SEAM, BOOL_SEAM, MODIFIED_SEAM],
            ),
            expected: &["\"override_operation\"", "got 0 bullets"],
        },
        Case {
            about: "a seam whose body is written on its signature's own line",
            source: fabricate(
                "Two",
                &[ONE_LINE_BULLET, BOOL_BULLET],
                &[ONE_LINE_SEAM, BOOL_SEAM],
            ),
            expected: &[],
        },
        Case {
            about: "a file implementing no such block",
            source: agreeing().replace("impl Service for", "impl Fabricated for"),
            expected: &["the seam census", "no such block"],
        },
        Case {
            about: "a doc whose seam list opens with no counted header",
            source: agreeing().replace(SEAM_LIST_HEADER, "seams are listed somewhere"),
            expected: &["the seam list's header", "counted header"],
        },
        Case {
            about: "a block whose accessor is absent, so its methods are not all seams",
            source: agreeing().replace(FABRICATED_ACCESSOR, "    // the accessor is gone"),
            expected: &["the seam census", DEFINITION_ACCESSOR],
        },
    ];

    for case in cases {
        let found = drift(&case.source);
        if case.expected.is_empty() {
            assert!(
                found.is_empty(),
                "case {:?}: the list states the code, so no disagreement must be \
                 answered; got {found:?}",
                case.about
            );
            continue;
        }
        let matching: Vec<&String> = found
            .iter()
            .filter(|message| {
                case.expected
                    .iter()
                    .all(|phrase| message.contains(*phrase))
            })
            .collect();
        assert_eq!(
            matching.len(),
            1,
            "case {:?}: exactly one disagreement must name every one of {:?}; got \
             {matching:?} out of {found:?}",
            case.about,
            case.expected
        );
    }
}

/// The status restJson1 renders for a request that reached a service but named no
/// operation: the protocol's own routing-error rendering, which this service keeps. The
/// bullet is checked against this, so neither the doc nor the wire can drift alone.
const ROUTING_ERROR_STATUS: u16 = 501;

/// The three-digit numbers a bullet states, so a bullet that names a rendering can be
/// checked against the one the wire answers.
fn stated_statuses(text: &str) -> Vec<u16> {
    let mut found = Vec::new();
    let characters: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < characters.len() {
        if characters[index].is_ascii_digit() {
            let start = index;
            while index < characters.len() && characters[index].is_ascii_digit() {
                index += 1;
            }
            if index - start == 3 {
                let number: String = characters[start..index].iter().collect();
                if let Ok(status) = number.parse::<u16>() {
                    found.push(status);
                }
            }
        } else {
            index += 1;
        }
    }
    found
}

/// One request this service claims but cannot route to an operation.
struct Unroutable {
    about: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
}

/// The status the routing-error bullet states is the status the wire answers, and that
/// answer leaves through the front door like any other.
#[tokio::test]
async fn a_request_that_names_no_operation_leaves_through_the_front_door() {
    let doc = module_doc(SERVICE_SOURCE);
    let list = parse_seam_list(&doc).unwrap_or_else(|| {
        panic!("{SERVICE_PATH}: expected a counted seam list naming {SEAM_LIST_HEADER:?}")
    });
    let bullet = list
        .bullets
        .iter()
        .find(|bullet| bullet.name == "override_routing_error")
        .expect("the routing-error seam is bulleted");
    let stated = stated_statuses(&bullet.text);
    assert_eq!(
        stated.len(),
        1,
        "case \"the routing-error bullet\": it must name exactly the one rendering this \
         service's protocol answers, got {stated:?} in {:?}",
        bullet.text
    );
    let documented = stated[0];
    assert_eq!(
        documented, ROUTING_ERROR_STATUS,
        "case \"the routing-error bullet\": it must name the status this service's protocol \
         renders for a request that named no operation ({ROUTING_ERROR_STATUS}), got \
         {documented}"
    );

    let router = emulator();
    let cases = vec![
        Unroutable {
            about: "a path naming nothing of this service",
            method: "GET",
            uri: "/not-an-operation".to_string(),
            body: None,
        },
        Unroutable {
            about: "the root path",
            method: "GET",
            uri: "/".to_string(),
            body: None,
        },
        Unroutable {
            about: "a prefix of a modelled route",
            method: "GET",
            uri: format!("/app/{APP_ID}"),
            body: None,
        },
        Unroutable {
            about: "an unmodelled collection under a modelled prefix, with a body",
            method: "POST",
            uri: format!("/app/{APP_ID}/environment/{ENVIRONMENT}/widgets"),
            body: Some(json!({"name": "Hero"})),
        },
        Unroutable {
            about: "a modelled collection with extra path segments",
            method: "GET",
            uri: format!("{}/one/two/three", components_uri()),
            body: None,
        },
        Unroutable {
            about: "a path that names nothing, with a query string",
            method: "GET",
            uri: "/not-an-operation?maxResults=1".to_string(),
            body: None,
        },
    ];

    // (the case, the body it answered, the validator it answered), for the validator
    // invariant below.
    let mut tagged: Vec<(&'static str, Vec<u8>, String)> = Vec::new();

    for case in cases {
        let answer = call(&router, case.method, &case.uri, case.body.clone()).await;
        assert_eq!(
            answer.status, documented,
            "case {:?}: the seam's bullet states HTTP {documented} for a request that names \
             no operation, got {}",
            case.about, answer.status
        );
        assert!(
            !answer.body.is_empty(),
            "case {:?}: expected a rendered representation, got an empty body",
            case.about
        );
        assert_eq!(
            answer.content_type.as_deref(),
            Some(JSON_CONTENT_TYPE),
            "case {:?}: expected content-type {JSON_CONTENT_TYPE:?}, got {:?}",
            case.about,
            answer.content_type
        );
        assert!(
            answer.etag.as_deref().is_some_and(|tag| !tag.is_empty()),
            "case {:?}: expected a non-empty ETag over the {} byte body, got {:?}",
            case.about,
            answer.body.len(),
            answer.etag
        );

        let tag = answer.etag.clone().expect("the tag asserted above");
        for (other, body, other_tag) in &tagged {
            if *body == answer.body {
                assert_eq!(
                    &tag, other_tag,
                    "cases {:?} and {other:?} answered the same representation, so they must \
                     answer the same validator, got {tag:?} and {other_tag:?}",
                    case.about
                );
            } else {
                assert_ne!(
                    &tag, other_tag,
                    "cases {:?} and {other:?} answered different representations, so they must \
                     answer different validators, got {tag:?} twice",
                    case.about
                );
            }
        }
        tagged.push((case.about, answer.body.clone(), tag));
    }

    // …and an answer that DID name an operation declares the same media type and carries
    // the same kind of validator, which is the point of finishing both through the front
    // door.
    let routed = call(&router, "GET", &components_uri(), None).await;
    assert_eq!(
        routed.status, 200,
        "case \"a routed request\": ListComponents must succeed, got {} with {:?}",
        routed.status,
        String::from_utf8_lossy(&routed.body)
    );
    assert_eq!(
        routed.content_type.as_deref(),
        Some(JSON_CONTENT_TYPE),
        "case \"a routed request\": expected content-type {JSON_CONTENT_TYPE:?}, got {:?}",
        routed.content_type
    );
    assert!(
        routed.etag.as_deref().is_some_and(|tag| !tag.is_empty()),
        "case \"a routed request\": expected a non-empty ETag, got {:?}",
        routed.etag
    );
}
