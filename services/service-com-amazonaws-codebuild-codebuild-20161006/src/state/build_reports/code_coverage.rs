// SPDX-License-Identifier: CC0-1.0

//! The COVERAGE one code-coverage file holds, read from the file itself.
//!
//! # The rule this module implements
//!
//! A code-coverage report's data is what the coverage files the buildspec declared counted:
//! how many lines and conditional branches of the code under test the tests reached and how
//! many they did not. `CodeCoverageReportSummary` states exactly that pair per dimension —
//! "Line coverage measures how many statements your tests cover … Branch coverage determines
//! if your tests cover every possible branch of a control structure" — and the percentages
//! are those counts, so nothing is read that the file does not count.
//!
//! Each reading below is of ONE published schema and of only the elements the schema states
//! those totals in. A file holding no total is a file this reading counts nothing from, which
//! is what the run reports ([`super::ReportRun`]).
//!
//! The same documents also state those counts PER SOURCE FILE of the code under test, which
//! is what one `CodeCoverage` entry is — "the path of the test report file" and the lines and
//! branches counted in it — so each schema has a second reading here, of the element that
//! schema states one source file's counts in.

use std::collections::BTreeMap;

/// What one coverage file counted: the covered and the uncovered count of each dimension the
/// file states, and `None` for a dimension it does not state at all.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct CoverageTally {
    /// `(covered, missed)` lines, when the file counts lines.
    pub(super) lines: Option<(i64, i64)>,
    /// `(covered, missed)` conditional branches, when the file counts branches.
    pub(super) branches: Option<(i64, i64)>,
}

impl CoverageTally {
    /// Whether this tally counted anything at all.
    pub(super) fn counted(self) -> bool {
        self.lines.is_some() || self.branches.is_some()
    }

    /// Add `other`'s counts to these, so a report declared over several files is the total of
    /// what they counted — a dimension only one of them states is that one's count.
    pub(super) fn added(self, other: Self) -> Self {
        Self {
            lines: added(self.lines, other.lines),
            branches: added(self.branches, other.branches),
        }
    }
}

/// One dimension's counts added, keeping the counted side when only one side counted it.
fn added(left: Option<(i64, i64)>, right: Option<(i64, i64)>) -> Option<(i64, i64)> {
    match (left, right) {
        (Some((left_covered, left_missed)), Some((right_covered, right_missed))) => Some((
            left_covered.saturating_add(right_covered),
            left_missed.saturating_add(right_missed),
        )),
        (counted, None) | (None, counted) => counted,
    }
}

/// The element a JaCoCo XML report states a total in, and the attributes of one: `<counter
/// type="LINE" missed="3" covered="7"/>`, repeated per dimension at each level of the report.
const JACOCO_COUNTER: &str = "counter";
/// See [`JACOCO_COUNTER`].
const JACOCO_TYPE: &str = "type";
/// See [`JACOCO_COUNTER`].
const JACOCO_MISSED: &str = "missed";
/// See [`JACOCO_COUNTER`].
const JACOCO_COVERED: &str = "covered";
/// The `counter` types that are the two dimensions a coverage summary states.
const JACOCO_LINE: &str = "LINE";
/// See [`JACOCO_LINE`].
const JACOCO_BRANCH: &str = "BRANCH";
/// The element whose own counters are a per-file total, which is what a report that states
/// no total of its own is added up from.
const JACOCO_SOURCE_FILE: &str = "sourcefile";
/// The element that groups the source files of one package, whose own name is the directory
/// part of each of their paths.
const JACOCO_PACKAGE: &str = "package";
/// The attribute a `sourcefile` and its enclosing `package` are named by.
const JACOCO_NAME: &str = "name";

/// The attributes a Cobertura XML report states its totals in, on the root `<coverage>`
/// element: how many lines and branches there are, and how many are covered.
const COBERTURA_LINES_VALID: &str = "lines-valid";
/// See [`COBERTURA_LINES_VALID`].
const COBERTURA_LINES_COVERED: &str = "lines-covered";
/// See [`COBERTURA_LINES_VALID`].
const COBERTURA_BRANCHES_VALID: &str = "branches-valid";
/// See [`COBERTURA_LINES_VALID`].
const COBERTURA_BRANCHES_COVERED: &str = "branches-covered";
/// The element a Cobertura report states ONE line of the code under test in, and the
/// attribute carrying how many times the tests reached it — what a report that states no
/// totals of its own is counted from.
const COBERTURA_LINE: &str = "line";
/// See [`COBERTURA_LINE`].
const COBERTURA_HITS: &str = "hits";
/// The attribute a `line` states its conditional branches in, as the share of them the tests
/// reached followed by that share as a fraction: `condition-coverage="50% (1/2)"`.
const COBERTURA_CONDITION_COVERAGE: &str = "condition-coverage";
/// The element a Cobertura report states one class's lines under, and the attribute naming
/// the source file those lines are in — several classes can share one file.
const COBERTURA_CLASS: &str = "class";
/// See [`COBERTURA_CLASS`].
const COBERTURA_FILENAME: &str = "filename";

/// The element a Clover XML report states a total in, and the attributes of one: `<metrics
/// statements="10" coveredstatements="7" conditionals="4" coveredconditionals="2"/>`, whose
/// first occurrence is the whole project's.
const CLOVER_METRICS: &str = "metrics";
/// See [`CLOVER_METRICS`].
const CLOVER_STATEMENTS: &str = "statements";
/// See [`CLOVER_METRICS`].
const CLOVER_COVERED_STATEMENTS: &str = "coveredstatements";
/// See [`CLOVER_METRICS`].
const CLOVER_CONDITIONALS: &str = "conditionals";
/// See [`CLOVER_METRICS`].
const CLOVER_COVERED_CONDITIONALS: &str = "coveredconditionals";
/// The element a Clover report states ONE source file's own `metrics` under, and the two
/// attributes it names that file by: its path, and — for a report that states none — its name.
const CLOVER_FILE: &str = "file";
/// See [`CLOVER_FILE`].
const CLOVER_PATH: &str = "path";
/// See [`CLOVER_FILE`].
const CLOVER_NAME: &str = "name";

/// The member a SimpleCov result set states its per-file line counts under: a map of file
/// name to the hit count of each line — `null` for a line coverage does not apply to, `0`
/// for one the tests did not reach, and a count for one they did.
const SIMPLECOV_COVERAGE: &str = "coverage";
/// See [`SIMPLECOV_COVERAGE`]: the newer result set states the counts under this member of
/// the per-file entry rather than as the entry itself.
const SIMPLECOV_LINES: &str = "lines";

/// What a JaCoCo XML report counted.
///
/// A JaCoCo report states its counters at every level — the report, each package, each class
/// and each source file — so the ones the REPORT states are its own totals, and a document
/// that states none is added up from its source files' instead.
pub(super) fn jacoco(document: &str) -> CoverageTally {
    let Ok(parsed) = ::roxmltree::Document::parse(document) else {
        return CoverageTally::default();
    };
    let root = parsed.root_element();
    let mut tally = counters_of(root);
    if tally.counted() {
        return tally;
    }
    for file in parsed
        .descendants()
        .filter(|node| node.is_element() && node.has_tag_name(JACOCO_SOURCE_FILE))
    {
        tally = tally.added(counters_of(file));
    }
    tally
}

/// The totals the `counter` children of `element` state.
fn counters_of(element: ::roxmltree::Node<'_, '_>) -> CoverageTally {
    let mut tally = CoverageTally::default();
    for counter in element
        .children()
        .filter(|node| node.is_element() && node.has_tag_name(JACOCO_COUNTER))
    {
        let covered = attribute_count(counter, JACOCO_COVERED);
        let missed = attribute_count(counter, JACOCO_MISSED);
        let (Some(covered), Some(missed)) = (covered, missed) else {
            continue;
        };
        match counter.attribute(JACOCO_TYPE) {
            Some(JACOCO_LINE) => tally.lines = added(tally.lines, Some((covered, missed))),
            Some(JACOCO_BRANCH) => tally.branches = added(tally.branches, Some((covered, missed))),
            _ => {}
        }
    }
    tally
}

/// What a Cobertura XML report counted.
///
/// The root element states the totals, so they are read from it; a document that states none
/// is counted from the lines it reports instead — a line the tests reached is one with hits.
pub(super) fn cobertura(document: &str) -> CoverageTally {
    let Ok(parsed) = ::roxmltree::Document::parse(document) else {
        return CoverageTally::default();
    };
    let root = parsed.root_element();
    let stated = CoverageTally {
        lines: valid_and_covered(
            attribute_count(root, COBERTURA_LINES_VALID),
            attribute_count(root, COBERTURA_LINES_COVERED),
        ),
        branches: valid_and_covered(
            attribute_count(root, COBERTURA_BRANCHES_VALID),
            attribute_count(root, COBERTURA_BRANCHES_COVERED),
        ),
    };
    if stated.counted() {
        return stated;
    }
    let mut covered = 0i64;
    let mut missed = 0i64;
    let mut counted = false;
    for line in parsed
        .descendants()
        .filter(|node| node.is_element() && node.has_tag_name(COBERTURA_LINE))
    {
        let Some(hits) = attribute_count(line, COBERTURA_HITS) else {
            continue;
        };
        counted = true;
        if hits > 0 {
            covered += 1;
        } else {
            missed += 1;
        }
    }
    CoverageTally {
        lines: counted.then_some((covered, missed)),
        branches: None,
    }
}

/// What a Clover XML report counted: its first `metrics` element, which is the project's own
/// total, stated as the number of statements and conditionals and how many of each are
/// covered.
pub(super) fn clover(document: &str) -> CoverageTally {
    let Ok(parsed) = ::roxmltree::Document::parse(document) else {
        return CoverageTally::default();
    };
    let Some(metrics) = parsed
        .descendants()
        .find(|node| node.is_element() && node.has_tag_name(CLOVER_METRICS))
    else {
        return CoverageTally::default();
    };
    metrics_of(metrics)
}

/// The totals ONE Clover `metrics` element states.
fn metrics_of(metrics: ::roxmltree::Node<'_, '_>) -> CoverageTally {
    CoverageTally {
        lines: valid_and_covered(
            attribute_count(metrics, CLOVER_STATEMENTS),
            attribute_count(metrics, CLOVER_COVERED_STATEMENTS),
        ),
        branches: valid_and_covered(
            attribute_count(metrics, CLOVER_CONDITIONALS),
            attribute_count(metrics, CLOVER_COVERED_CONDITIONALS),
        ),
    }
}

/// What a SimpleCov result set counted: every per-file line count of every suite in it. The
/// format states no branch total, so a report read from one carries none.
pub(super) fn simplecov(document: &str) -> CoverageTally {
    let mut tally = CoverageTally::default();
    for (_, counted) in simplecov_files(document) {
        tally = tally.added(counted);
    }
    tally
}

/// The lines ONE SimpleCov per-file entry counted: a line the tests reached is one with
/// hits, and a line coverage does not apply to is stated as null and counts for neither
/// side. `None` for an entry stating no per-line count at all.
fn simplecov_lines(file: &::serde_json::Value) -> Option<(i64, i64)> {
    // The result set states a file's counts either as the entry itself or under its
    // `lines` member; both are the same list of per-line hit counts.
    let lines = file
        .as_array()
        .or_else(|| file.get(SIMPLECOV_LINES).and_then(|it| it.as_array()))?;
    let mut covered = 0i64;
    let mut missed = 0i64;
    let mut counted = false;
    for line in lines {
        let Some(hits) = line.as_i64() else {
            continue;
        };
        counted = true;
        if hits > 0 {
            covered = covered.saturating_add(1);
        } else {
            missed = missed.saturating_add(1);
        }
    }
    counted.then_some((covered, missed))
}

/// What ONE source file of the code under test was counted as: the path the report states it
/// under, and the counts stated for it.
///
/// `CodeCoverage` reports exactly this pair per file — "the path of the test report file"
/// with the lines and branches covered and missed in it — so the path is the one the report
/// itself states and nothing is counted for a file the report counts nothing for.
pub(super) type FileTally = (String, CoverageTally);

/// Each SOURCE FILE a JaCoCo report counted, read from the `sourcefile` elements that state
/// one file's counters each.
///
/// A file's path is spelled by the `package` element enclosing it, whose own name is the
/// directory the sources of that package live in, and the file's own name.
pub(super) fn jacoco_files(document: &str) -> Vec<FileTally> {
    let Ok(parsed) = ::roxmltree::Document::parse(document) else {
        return Vec::new();
    };
    let mut counted = BTreeMap::new();
    for file in parsed
        .descendants()
        .filter(|node| node.is_element() && node.has_tag_name(JACOCO_SOURCE_FILE))
    {
        let Some(path) = stated_path(file.attribute(JACOCO_NAME)) else {
            continue;
        };
        let directory = file
            .ancestors()
            .find(|node| node.is_element() && node.has_tag_name(JACOCO_PACKAGE))
            .and_then(|package| stated_path(package.attribute(JACOCO_NAME)));
        let path = match directory {
            Some(directory) => format!("{}/{path}", directory.trim_end_matches('/')),
            None => path,
        };
        add_file(&mut counted, path, counters_of(file));
    }
    counted.into_iter().collect()
}

/// Each SOURCE FILE a Cobertura report counted, read from the `line` elements of each
/// `class`: a class states the file its lines are in, and several classes can state the same
/// file, so their counts are added together.
pub(super) fn cobertura_files(document: &str) -> Vec<FileTally> {
    let Ok(parsed) = ::roxmltree::Document::parse(document) else {
        return Vec::new();
    };
    let mut counted = BTreeMap::new();
    for class in parsed
        .descendants()
        .filter(|node| node.is_element() && node.has_tag_name(COBERTURA_CLASS))
    {
        let Some(path) = stated_path(class.attribute(COBERTURA_FILENAME)) else {
            continue;
        };
        add_file(&mut counted, path, lines_of(class));
    }
    counted.into_iter().collect()
}

/// What the `line` elements under `element` counted: a line the tests reached is one with
/// hits, and a line stating a condition coverage counts that line's branches too.
fn lines_of(element: ::roxmltree::Node<'_, '_>) -> CoverageTally {
    let mut lines = (0i64, 0i64);
    let mut lines_counted = false;
    let mut branches = (0i64, 0i64);
    let mut branches_counted = false;
    for line in element
        .descendants()
        .filter(|node| node.is_element() && node.has_tag_name(COBERTURA_LINE))
    {
        if let Some(hits) = attribute_count(line, COBERTURA_HITS) {
            lines_counted = true;
            if hits > 0 {
                lines.0 = lines.0.saturating_add(1);
            } else {
                lines.1 = lines.1.saturating_add(1);
            }
        }
        if let Some((covered, total)) = condition_coverage(line) {
            branches_counted = true;
            branches.0 = branches.0.saturating_add(covered);
            branches.1 = branches.1.saturating_add(total.saturating_sub(covered).max(0));
        }
    }
    CoverageTally {
        lines: lines_counted.then_some(lines),
        branches: branches_counted.then_some(branches),
    }
}

/// The conditional branches ONE `line` states a condition coverage of, as
/// `(covered, total)` — the fraction the attribute states after the share.
fn condition_coverage(line: ::roxmltree::Node<'_, '_>) -> Option<(i64, i64)> {
    let fraction = line
        .attribute(COBERTURA_CONDITION_COVERAGE)?
        .split_once('(')?
        .1
        .split_once(')')?
        .0;
    let (covered, total) = fraction.split_once('/')?;
    let covered = covered.trim().parse::<i64>().ok()?;
    let total = total.trim().parse::<i64>().ok()?;
    Some((covered.max(0), total.max(0)))
}

/// Each SOURCE FILE a Clover report counted, read from the `metrics` element each `file`
/// states its own totals in. The file's path is the one the report states, and its name where
/// it states no path.
pub(super) fn clover_files(document: &str) -> Vec<FileTally> {
    let Ok(parsed) = ::roxmltree::Document::parse(document) else {
        return Vec::new();
    };
    let mut counted = BTreeMap::new();
    for file in parsed
        .descendants()
        .filter(|node| node.is_element() && node.has_tag_name(CLOVER_FILE))
    {
        let Some(path) = stated_path(file.attribute(CLOVER_PATH))
            .or_else(|| stated_path(file.attribute(CLOVER_NAME)))
        else {
            continue;
        };
        let Some(metrics) = file
            .children()
            .find(|node| node.is_element() && node.has_tag_name(CLOVER_METRICS))
        else {
            continue;
        };
        add_file(&mut counted, path, metrics_of(metrics));
    }
    counted.into_iter().collect()
}

/// Each SOURCE FILE a SimpleCov result set counted: the entries of every suite's `coverage`
/// map, whose keys are the files the suite ran against. A file several suites counted is the
/// total of what each of them counted in it.
pub(super) fn simplecov_files(document: &str) -> Vec<FileTally> {
    let Ok(parsed) = ::serde_json::from_str::<::serde_json::Value>(document) else {
        return Vec::new();
    };
    let Some(suites) = parsed.as_object() else {
        return Vec::new();
    };
    let mut counted = BTreeMap::new();
    for suite in suites.values() {
        let Some(files) = suite.get(SIMPLECOV_COVERAGE).and_then(|it| it.as_object()) else {
            continue;
        };
        for (path, file) in files {
            let Some(path) = stated_path(Some(path.as_str())) else {
                continue;
            };
            add_file(
                &mut counted,
                path,
                CoverageTally {
                    lines: simplecov_lines(file),
                    branches: None,
                },
            );
        }
    }
    counted.into_iter().collect()
}

/// `stated` as a file path, or `None` when the report states none this reading can use:
/// `NonEmptyString` is what `CodeCoverage$filePath` targets, so a path of nothing but
/// whitespace names no file.
fn stated_path(stated: Option<&str>) -> Option<String> {
    stated
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(ToString::to_string)
}

/// Add what was counted for `path` to `counted`, leaving out a file the report counted
/// nothing for at all — the per-file reading of the rule the whole-report readings follow.
fn add_file(counted: &mut BTreeMap<String, CoverageTally>, path: String, tally: CoverageTally) {
    if !tally.counted() {
        return;
    }
    let entry = counted.entry(path).or_default();
    *entry = entry.added(tally);
}

/// One dimension's counts, from a total and how much of it is covered — `None` when the file
/// states no total, and neither side ever below zero, whatever numbers the file states.
fn valid_and_covered(valid: Option<i64>, covered: Option<i64>) -> Option<(i64, i64)> {
    let valid = valid?;
    let covered = covered.unwrap_or_default().max(0);
    Some((covered, valid.saturating_sub(covered).max(0)))
}

/// The whole number `attribute` of `element` states, or `None` when it states none this
/// reading can read as one.
fn attribute_count(element: ::roxmltree::Node<'_, '_>, attribute: &str) -> Option<i64> {
    element
        .attribute(attribute)
        .and_then(|value| value.trim().parse::<i64>().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each published schema's own totals are what a coverage report is read from, as
    /// the covered and uncovered count of each dimension the file states.
    #[test]
    fn each_schema_is_read_as_the_totals_it_states() {
        // (case, what the reading answered, what the file states)
        let rows: Vec<(&str, CoverageTally, CoverageTally)> = vec![
            (
                "a JaCoCo report stating its own counters",
                jacoco(
                    "<report name=\"r\"><package name=\"p\">\
                     <counter type=\"LINE\" missed=\"1\" covered=\"1\"/></package>\
                     <counter type=\"LINE\" missed=\"5\" covered=\"15\"/>\
                     <counter type=\"BRANCH\" missed=\"2\" covered=\"6\"/>\
                     <counter type=\"INSTRUCTION\" missed=\"9\" covered=\"9\"/></report>",
                ),
                CoverageTally {
                    lines: Some((15, 5)),
                    branches: Some((6, 2)),
                },
            ),
            (
                "a JaCoCo report stating only its source files' counters",
                jacoco(
                    "<report name=\"r\"><package name=\"p\">\
                     <sourcefile name=\"a\"><counter type=\"LINE\" missed=\"1\" covered=\"3\"/>\
                     </sourcefile>\
                     <sourcefile name=\"b\"><counter type=\"LINE\" missed=\"2\" covered=\"4\"/>\
                     <counter type=\"BRANCH\" missed=\"1\" covered=\"1\"/></sourcefile>\
                     </package></report>",
                ),
                CoverageTally {
                    lines: Some((7, 3)),
                    branches: Some((1, 1)),
                },
            ),
            (
                "a Cobertura report stating its own totals",
                cobertura(
                    "<coverage lines-valid=\"10\" lines-covered=\"8\" branches-valid=\"4\" \
                     branches-covered=\"3\"/>",
                ),
                CoverageTally {
                    lines: Some((8, 2)),
                    branches: Some((3, 1)),
                },
            ),
            (
                "a Cobertura report stating only its lines",
                cobertura(
                    "<coverage><packages><package><classes><class><lines>\
                     <line number=\"1\" hits=\"2\"/><line number=\"2\" hits=\"0\"/>\
                     <line number=\"3\" hits=\"1\"/></lines></class></classes></package>\
                     </packages></coverage>",
                ),
                CoverageTally {
                    lines: Some((2, 1)),
                    branches: None,
                },
            ),
            (
                "a Clover report",
                clover(
                    "<coverage><project><metrics statements=\"20\" coveredstatements=\"13\" \
                     conditionals=\"6\" coveredconditionals=\"2\"/></project></coverage>",
                ),
                CoverageTally {
                    lines: Some((13, 7)),
                    branches: Some((2, 4)),
                },
            ),
            (
                "a SimpleCov result set stating a file's lines under `lines`",
                simplecov(
                    r#"{"RSpec":{"coverage":{"a.rb":{"lines":[1,0,null,3]},
                        "b.rb":{"lines":[0,0]}},"timestamp":1}}"#,
                ),
                CoverageTally {
                    lines: Some((2, 3)),
                    branches: None,
                },
            ),
            (
                "a SimpleCov result set stating a file's lines as the entry",
                simplecov(r#"{"Minitest":{"coverage":{"a.rb":[1,null,0]}}}"#),
                CoverageTally {
                    lines: Some((1, 1)),
                    branches: None,
                },
            ),
        ];
        for (case, read, expected) in rows {
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a file that states no total this reading can read counts nothing, so no
    /// coverage is invented for it.
    #[test]
    fn a_file_stating_no_total_counts_nothing() {
        // (case, what the reading answered)
        let rows: Vec<(&str, CoverageTally)> = vec![
            ("not XML at all", jacoco("not a document")),
            ("XML counting nothing", jacoco("<report/>")),
            ("another schema's XML", clover("<report/>")),
            ("an empty Cobertura report", cobertura("<coverage/>")),
            ("not JSON at all", simplecov("<coverage/>")),
            ("JSON counting nothing", simplecov("{}")),
        ];
        for (case, read) in rows {
            assert!(
                !read.counted(),
                "case {case:?}: expected nothing counted, got {read:?}"
            );
        }
    }

    /// RULE: each published schema also states its counts PER SOURCE FILE of the code under
    /// test, and that is what one file's coverage is read from — the path the report states
    /// the file under, and the lines and branches it counted in it.
    ///
    /// The rows span every schema a coverage report is read from, and, within them, what the
    /// per-file reading generalises over: a file under a package directory and one under
    /// none, two elements stating the same file (a Cobertura class pair and two SimpleCov
    /// suites), a file stating branches and one stating none, and a file the report counts
    /// nothing for.
    #[test]
    fn each_schema_is_read_as_the_counts_it_states_per_file() {
        // (case, what the reading answered, what the document states per file)
        let rows: Vec<(&str, Vec<FileTally>, Vec<FileTally>)> = vec![
            (
                "a JaCoCo report's source files, under their package and under none",
                jacoco_files(
                    "<report name=\"r\"><package name=\"com/example\">\
                     <sourcefile name=\"Alpha.java\">\
                     <counter type=\"LINE\" missed=\"1\" covered=\"3\"/>\
                     <counter type=\"BRANCH\" missed=\"2\" covered=\"2\"/></sourcefile>\
                     <sourcefile name=\"Beta.java\">\
                     <counter type=\"LINE\" missed=\"0\" covered=\"4\"/></sourcefile>\
                     <sourcefile name=\"Nothing.java\"/></package>\
                     <sourcefile name=\"Root.java\">\
                     <counter type=\"LINE\" missed=\"2\" covered=\"2\"/></sourcefile></report>",
                ),
                vec![
                    (
                        "Root.java".to_string(),
                        CoverageTally {
                            lines: Some((2, 2)),
                            branches: None,
                        },
                    ),
                    (
                        "com/example/Alpha.java".to_string(),
                        CoverageTally {
                            lines: Some((3, 1)),
                            branches: Some((2, 2)),
                        },
                    ),
                    (
                        "com/example/Beta.java".to_string(),
                        CoverageTally {
                            lines: Some((4, 0)),
                            branches: None,
                        },
                    ),
                ],
            ),
            (
                "a Cobertura report's classes, two of them in one file",
                cobertura_files(
                    "<coverage><packages><package><classes>\
                     <class name=\"a\" filename=\"src/app.py\"><lines>\
                     <line number=\"1\" hits=\"2\"/>\
                     <line number=\"2\" hits=\"0\" branch=\"true\" \
                     condition-coverage=\"50% (1/2)\"/></lines></class>\
                     <class name=\"b\" filename=\"src/app.py\"><lines>\
                     <line number=\"9\" hits=\"1\"/></lines></class>\
                     <class name=\"c\" filename=\"src/other.py\"><lines>\
                     <line number=\"1\" hits=\"0\"/></lines></class>\
                     <class name=\"d\" filename=\"src/unread.py\"/>\
                     </classes></package></packages></coverage>",
                ),
                vec![
                    (
                        "src/app.py".to_string(),
                        CoverageTally {
                            lines: Some((2, 1)),
                            branches: Some((1, 1)),
                        },
                    ),
                    (
                        "src/other.py".to_string(),
                        CoverageTally {
                            lines: Some((0, 1)),
                            branches: None,
                        },
                    ),
                ],
            ),
            (
                "a Clover report's files, one stating a path and one only a name",
                clover_files(
                    "<coverage><project>\
                     <metrics statements=\"30\" coveredstatements=\"20\"/>\
                     <package name=\"p\">\
                     <file name=\"Alpha.php\" path=\"/src/Alpha.php\">\
                     <metrics statements=\"10\" coveredstatements=\"7\" conditionals=\"4\" \
                     coveredconditionals=\"1\"/></file>\
                     <file name=\"Beta.php\">\
                     <metrics statements=\"20\" coveredstatements=\"13\"/></file>\
                     <file name=\"Gamma.php\"/>\
                     </package></project></coverage>",
                ),
                vec![
                    (
                        "/src/Alpha.php".to_string(),
                        CoverageTally {
                            lines: Some((7, 3)),
                            branches: Some((1, 3)),
                        },
                    ),
                    (
                        "Beta.php".to_string(),
                        CoverageTally {
                            lines: Some((13, 7)),
                            branches: None,
                        },
                    ),
                ],
            ),
            (
                "a SimpleCov result set's files, one counted by two suites",
                simplecov_files(
                    r#"{"RSpec":{"coverage":{"a.rb":{"lines":[1,0,null,3]},
                        "b.rb":[0,0]}},
                        "Minitest":{"coverage":{"a.rb":{"lines":[1,1]},"c.rb":{}}}}"#,
                ),
                vec![
                    (
                        "a.rb".to_string(),
                        CoverageTally {
                            lines: Some((4, 1)),
                            branches: None,
                        },
                    ),
                    (
                        "b.rb".to_string(),
                        CoverageTally {
                            lines: Some((0, 2)),
                            branches: None,
                        },
                    ),
                ],
            ),
            (
                "a document no per-file reading can read counts nothing for any file",
                jacoco_files("not a document"),
                Vec::new(),
            ),
            (
                "a report stating only its own totals states no file",
                cobertura_files("<coverage lines-valid=\"10\" lines-covered=\"8\"/>"),
                Vec::new(),
            ),
        ];
        for (case, read, expected) in rows {
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
