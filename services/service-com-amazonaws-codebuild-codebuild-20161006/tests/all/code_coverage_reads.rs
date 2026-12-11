// SPDX-License-Identifier: CC0-1.0

//! What `DescribeCodeCoverages` reports for a report a BUILD minted, driven end to end over
//! the wire the router serves: `POST /` with
//! `X-Amz-Target: CodeBuild_20161006.<Operation>` on awsJson1_1.
//!
//! RULE under test: a code-coverage report's coverage is read from the very documents the
//! buildspec declared, PER SOURCE FILE of the code under test — one `CodeCoverage` entry per
//! file those documents counted, carrying the path they state it under, the lines and
//! branches covered and missed in it, and each of those as a percentage of its total, with a
//! dimension the documents counted nothing for absent rather than zero. A read reports the
//! entries whose line coverage lies within every bound the request stated, in the order
//! `sortBy` names and the direction `sortOrder` asks for, one `maxResults` page at a time; a
//! value that addresses no report at all is refused as input, and a report ARN this account
//! holds nothing under counted no coverage.
//!
//! Each row below differs along what the rule generalises over: the schema the coverage was
//! counted in (every `file-format` the buildspec reference lists for code coverage), which
//! dimensions one document counts, how many source files it counts them for, and — for the
//! read itself — the window, the criterion, the direction and the page size the request
//! states. Nothing is seeded into the store: every entry asserted here was counted from a
//! document a build's own commands wrote.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_codebuild_codebuild_20161006::state::{
    self, ComAmazonawsCodebuildCodebuild20161006State as CodeBuildState,
};
use smithy_server_runtime::MultiServiceRouter;

use super::project_build_lifecycle::{
    call, create_project, emulator, emulator_on, error_type, settled_build, REGION,
};

/// The `ReportType` of a group whose runs are code coverage reports — one of the model's own
/// `ReportType` values.
const TYPE_CODE_COVERAGE: &str = "CODE_COVERAGE";

/// The file each case's buildspec writes its coverage document into.
const COVERAGE_FILE: &str = "coverage-document";

/// One buildspec command line, as a YAML double-quoted scalar: the documents written below
/// carry the double quotes an XML attribute and a JSON member are written with, so the
/// command is quoted in the one YAML form that escapes them.
fn command_line(command: &str) -> String {
    format!(
        "      - \"{}\"\n",
        command.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

/// A buildspec whose build writes each `(group, document, file_format)` into a file of its
/// own and declares that report group to be read from it in that format.
fn buildspec(declared: &[(&str, &str, &str)]) -> String {
    let mut commands = String::new();
    let mut reports = String::new();
    for (at, (group, document, file_format)) in declared.iter().enumerate() {
        let file = format!("{COVERAGE_FILE}-{at}");
        commands.push_str(&command_line(&format!("echo '{document}' > {file}")));
        reports.push_str(&format!(
            "  \"{group}\":\n    files:\n      - \"{file}\"\n    \
             file-format: {file_format}\n"
        ));
    }
    format!("version: 0.2\nphases:\n  build:\n    commands:\n{commands}reports:\n{reports}")
}

/// A `CreateProject` source carrying `buildspec` inline, with no input source code of its
/// own — the form that lets a suite fix exactly what a build runs and declares.
fn source_with(buildspec: &str) -> Value {
    json!({"source": {"type": "NO_SOURCE", "buildspec": buildspec}})
}

/// The reports `BatchGetReports` states for `report_arns`, keyed by the report's own name —
/// which is the report group its run belongs to.
async fn reports_by_name(router: &MultiServiceRouter, report_arns: &[String]) -> Vec<Value> {
    let (status, response) = call(router, "BatchGetReports", json!({"reportArns": report_arns})).await;
    assert_eq!(
        status, 200,
        "BatchGetReports {report_arns:?}: expected 200, got {status} with {response}"
    );
    response["reports"]
        .as_array()
        .expect("reports is a list")
        .clone()
}

/// The report ARNs a settled build states it produced.
fn produced_reports(build: &Value) -> Vec<String> {
    build["reportArns"]
        .as_array()
        .unwrap_or_else(|| panic!("the build must state the reports it produced, got {build}"))
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The coverage `DescribeCodeCoverages` reports for `report_arn`, with `extra`'s members
/// merged into the request, asserting the call succeeded.
async fn described(
    router: &MultiServiceRouter,
    report_arn: &str,
    extra: Value,
) -> (Vec<Value>, Value) {
    let mut body = json!({"reportArn": report_arn});
    if let (Value::Object(target), Value::Object(more)) = (&mut body, extra) {
        target.extend(more);
    }
    let (status, response) = call(router, "DescribeCodeCoverages", body.clone()).await;
    assert_eq!(
        status, 200,
        "DescribeCodeCoverages {body}: expected 200, got {status} with {response}"
    );
    let coverages = response["codeCoverages"]
        .as_array()
        .expect("codeCoverages is a list")
        .clone();
    (coverages, response)
}

/// `entry` with the members every entry carries whatever the document counted dropped — the
/// report it belongs to, its own identifier and the instant the run occurred — so a row
/// states only what was counted for its file.
fn counted_members(entry: &Value) -> Value {
    let mut counted = entry.clone();
    if let Value::Object(members) = &mut counted {
        for stated in ["id", "reportARN", "expired"] {
            members.remove(stated);
        }
    }
    counted
}

/// The `filePath` of each reported entry, in the order the read reported them.
fn paths(coverages: &[Value]) -> Vec<String> {
    coverages
        .iter()
        .map(|entry| entry["filePath"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: a coverage report's entries are what the declared documents counted per source file
/// — the path each document states the file under, the lines and branches covered and missed
/// in it and each dimension's percentage of its total, with a dimension the document counted
/// nothing for absent — and each entry states the report it belongs to, an identifier of its
/// own and the instant that report run occurred.
///
/// The rows are every `file-format` the buildspec reference lists for code coverage, each
/// counting a different number of source files and a different pair of dimensions.
#[tokio::test]
async fn the_coverage_of_a_report_is_what_its_documents_counted_per_file() {
    let router = emulator();

    // (declared group, the document the build writes, the format it is in)
    let declared: [(&str, &str, &str); 4] = [
        (
            "jacoco",
            "<report name=\"r\"><package name=\"com/example\">\
             <sourcefile name=\"Alpha.java\">\
             <counter type=\"LINE\" missed=\"1\" covered=\"3\"/>\
             <counter type=\"BRANCH\" missed=\"2\" covered=\"2\"/></sourcefile>\
             <sourcefile name=\"Beta.java\">\
             <counter type=\"LINE\" missed=\"0\" covered=\"4\"/></sourcefile></package>\
             <counter type=\"LINE\" missed=\"1\" covered=\"7\"/></report>",
            "JACOCOXML",
        ),
        (
            "cobertura",
            "<coverage lines-valid=\"4\" lines-covered=\"3\"><packages><package><classes>\
             <class name=\"a\" filename=\"src/app.py\"><lines>\
             <line number=\"1\" hits=\"2\"/>\
             <line number=\"2\" hits=\"0\" branch=\"true\" \
             condition-coverage=\"50% (1/2)\"/></lines></class>\
             <class name=\"b\" filename=\"src/other.py\"><lines>\
             <line number=\"1\" hits=\"1\"/><line number=\"2\" hits=\"1\"/>\
             </lines></class></classes></package></packages></coverage>",
            "COBERTURAXML",
        ),
        (
            "clover",
            "<coverage><project><metrics statements=\"30\" coveredstatements=\"20\"/>\
             <package name=\"p\">\
             <file name=\"Alpha.php\" path=\"src/Alpha.php\">\
             <metrics statements=\"10\" coveredstatements=\"7\" conditionals=\"4\" \
             coveredconditionals=\"1\"/></file>\
             <file name=\"Beta.php\">\
             <metrics statements=\"20\" coveredstatements=\"13\"/></file>\
             </package></project></coverage>",
            "CLOVERXML",
        ),
        (
            "simplecov",
            r#"{"RSpec":{"coverage":{"a.rb":{"lines":[1,0,null,3]},"b.rb":[0,0]}}}"#,
            "SIMPLECOV",
        ),
    ];

    // (declared group, the entries the read must report, in order)
    let expected: Vec<(&str, Vec<Value>)> = vec![
        (
            "jacoco",
            vec![
                json!({
                    "filePath": "com/example/Alpha.java",
                    "lineCoveragePercentage": 75.0,
                    "linesCovered": 3,
                    "linesMissed": 1,
                    "branchCoveragePercentage": 50.0,
                    "branchesCovered": 2,
                    "branchesMissed": 2,
                }),
                json!({
                    "filePath": "com/example/Beta.java",
                    "lineCoveragePercentage": 100.0,
                    "linesCovered": 4,
                    "linesMissed": 0,
                }),
            ],
        ),
        (
            "cobertura",
            vec![
                json!({
                    "filePath": "src/app.py",
                    "lineCoveragePercentage": 50.0,
                    "linesCovered": 1,
                    "linesMissed": 1,
                    "branchCoveragePercentage": 50.0,
                    "branchesCovered": 1,
                    "branchesMissed": 1,
                }),
                json!({
                    "filePath": "src/other.py",
                    "lineCoveragePercentage": 100.0,
                    "linesCovered": 2,
                    "linesMissed": 0,
                }),
            ],
        ),
        (
            "clover",
            vec![
                json!({
                    "filePath": "Beta.php",
                    "lineCoveragePercentage": 65.0,
                    "linesCovered": 13,
                    "linesMissed": 7,
                }),
                json!({
                    "filePath": "src/Alpha.php",
                    "lineCoveragePercentage": 70.0,
                    "linesCovered": 7,
                    "linesMissed": 3,
                    "branchCoveragePercentage": 25.0,
                    "branchesCovered": 1,
                    "branchesMissed": 3,
                }),
            ],
        ),
        (
            "simplecov",
            vec![
                json!({
                    "filePath": "a.rb",
                    "lineCoveragePercentage": 66.67,
                    "linesCovered": 2,
                    "linesMissed": 1,
                }),
                json!({
                    "filePath": "b.rb",
                    "lineCoveragePercentage": 0.0,
                    "linesCovered": 0,
                    "linesMissed": 2,
                }),
            ],
        ),
    ];

    let project = "coverage-formats";
    create_project(&router, project, source_with(&buildspec(&declared))).await;
    let build = settled_build(&router, project, json!({})).await;
    let report_arns = produced_reports(&build);
    let reports = reports_by_name(&router, &report_arns).await;

    for (group, rows) in expected {
        // The run belongs to the group the build created for the declared name, which is
        // `<project name>-<declared name>` — and the report states that group as its own name.
        let name = format!("{project}-{group}");
        let report = reports
            .iter()
            .find(|report| report["name"] == json!(name))
            .unwrap_or_else(|| panic!("case {group:?}: the build must mint {name}, got {reports:?}"));
        assert_eq!(
            report["type"],
            json!(TYPE_CODE_COVERAGE),
            "case {group:?}: a coverage format mints a coverage report, got {report}"
        );
        let report_arn = report["arn"].as_str().unwrap_or_default().to_string();

        let (reported, response) = described(&router, &report_arn, json!({})).await;
        assert_eq!(
            reported.iter().map(counted_members).collect::<Vec<Value>>(),
            rows,
            "case {group:?}: expected the counts the document states per file, got {response}"
        );
        for entry in &reported {
            assert_eq!(
                entry["reportARN"],
                json!(report_arn),
                "case {group:?}: every entry states the report it belongs to, got {entry}"
            );
            assert_eq!(
                entry["expired"], report["created"],
                "case {group:?}: every entry states the instant the run occurred, got {entry}"
            );
            assert!(
                entry["id"].as_str().is_some_and(|id| !id.is_empty()),
                "case {group:?}: every entry states an identifier of its own, got {entry}"
            );
        }
        let identifiers: std::collections::BTreeSet<&str> = reported
            .iter()
            .map(|entry| entry["id"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            identifiers.len(),
            reported.len(),
            "case {group:?}: two entries of one report must not share an identifier, got \
             {identifiers:?}"
        );
    }

    // The control: a report of TEST cases counted no file's coverage, so it reports none.
    let test_spec = buildspec(&[(
        "unit",
        "<testsuite name=\"s\"><testcase name=\"a\" time=\"1\"/></testsuite>",
        "JUNITXML",
    )]);
    create_project(&router, "coverage-none", source_with(&test_spec)).await;
    let test_build = settled_build(&router, "coverage-none", json!({})).await;
    let test_report = produced_reports(&test_build)
        .first()
        .expect("the test build mints its run")
        .clone();
    let (none, response) = described(&router, &test_report, json!({})).await;
    assert!(
        none.is_empty(),
        "a report of test cases counted no file's coverage, got {response}"
    );
}

/// RULE: a read reports the entries whose line coverage is within every bound the request
/// stated, ordered by the criterion `sortBy` names (the file's path, or the share of its
/// lines that are covered) in the direction `sortOrder` asks for, one `maxResults` page at a
/// time.
///
/// The rows differ along every member the read takes: the window (each bound on its own and
/// both together), the criterion, the direction and the page size. One of the counted files
/// has no LINE coverage at all, so it also fixes what a stated window does with a file that
/// has no share to compare.
#[tokio::test]
async fn the_coverage_of_a_report_is_selected_ordered_and_paged() {
    let router = emulator();
    let document = "<report name=\"r\"><package name=\"src\">\
                    <sourcefile name=\"high.java\">\
                    <counter type=\"LINE\" missed=\"0\" covered=\"4\"/></sourcefile>\
                    <sourcefile name=\"mid.java\">\
                    <counter type=\"LINE\" missed=\"1\" covered=\"1\"/></sourcefile>\
                    <sourcefile name=\"low.java\">\
                    <counter type=\"LINE\" missed=\"3\" covered=\"1\"/></sourcefile>\
                    <sourcefile name=\"branched.java\">\
                    <counter type=\"BRANCH\" missed=\"1\" covered=\"1\"/></sourcefile>\
                    </package></report>";
    let spec = buildspec(&[("selected", document, "JACOCOXML")]);
    create_project(&router, "coverage-selected", source_with(&spec)).await;
    let build = settled_build(&router, "coverage-selected", json!({})).await;
    let report_arn = produced_reports(&build)
        .first()
        .expect("the build mints its run")
        .clone();

    // Every file the document counted, in the path order a read with nothing stated reports.
    let in_path_order = vec![
        "src/branched.java".to_string(),
        "src/high.java".to_string(),
        "src/low.java".to_string(),
        "src/mid.java".to_string(),
    ];

    // (case, what the request states, the paths the read must report in order)
    let rows: Vec<(&str, Value, Vec<String>)> = vec![
        ("nothing stated", json!({}), in_path_order.clone()),
        (
            "by file path, ascending",
            json!({"sortBy": "FILE_PATH", "sortOrder": "ASCENDING"}),
            in_path_order.clone(),
        ),
        (
            "by file path, descending",
            json!({"sortBy": "FILE_PATH", "sortOrder": "DESCENDING"}),
            in_path_order.iter().rev().cloned().collect(),
        ),
        (
            "by line coverage percentage, ascending",
            json!({"sortBy": "LINE_COVERAGE_PERCENTAGE", "sortOrder": "ASCENDING"}),
            vec![
                "src/branched.java".to_string(),
                "src/low.java".to_string(),
                "src/mid.java".to_string(),
                "src/high.java".to_string(),
            ],
        ),
        (
            "by line coverage percentage, descending",
            json!({"sortBy": "LINE_COVERAGE_PERCENTAGE", "sortOrder": "DESCENDING"}),
            vec![
                "src/high.java".to_string(),
                "src/mid.java".to_string(),
                "src/low.java".to_string(),
                "src/branched.java".to_string(),
            ],
        ),
        (
            "a minimum alone",
            json!({"minLineCoveragePercentage": 50}),
            vec!["src/high.java".to_string(), "src/mid.java".to_string()],
        ),
        (
            "a maximum alone",
            json!({"maxLineCoveragePercentage": 50}),
            vec!["src/low.java".to_string(), "src/mid.java".to_string()],
        ),
        (
            "both bounds, keeping one file",
            json!({"minLineCoveragePercentage": 26, "maxLineCoveragePercentage": 99.5}),
            vec!["src/mid.java".to_string()],
        ),
        (
            "the whole published range, which keeps every file with a line coverage",
            json!({"minLineCoveragePercentage": 0, "maxLineCoveragePercentage": 100}),
            vec![
                "src/high.java".to_string(),
                "src/low.java".to_string(),
                "src/mid.java".to_string(),
            ],
        ),
        (
            "a window of one share alone",
            json!({"minLineCoveragePercentage": 100, "maxLineCoveragePercentage": 100}),
            vec!["src/high.java".to_string()],
        ),
        (
            "a window and an order together",
            json!({
                "minLineCoveragePercentage": 25,
                "sortBy": "LINE_COVERAGE_PERCENTAGE",
                "sortOrder": "DESCENDING",
            }),
            vec![
                "src/high.java".to_string(),
                "src/mid.java".to_string(),
                "src/low.java".to_string(),
            ],
        ),
    ];
    for (case, request, expected) in rows {
        let (reported, response) = described(&router, &report_arn, request.clone()).await;
        assert_eq!(
            paths(&reported),
            expected,
            "case {case:?}: expected {expected:?}, got {response}"
        );
        assert_eq!(
            response["nextToken"],
            Value::Null,
            "case {case:?}: a page that leaves no entry unreported states no token, got \
             {response}"
        );
    }

    // Paging walks the same selection in the same order, two entries at a time.
    let (first, response) = described(&router, &report_arn, json!({"maxResults": 2})).await;
    assert_eq!(
        paths(&first),
        in_path_order[..2].to_vec(),
        "the first page is the first two entries, got {response}"
    );
    let token = response["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a page that leaves entries unreported states a token, got {response}"))
        .to_string();
    let (second, response) =
        described(&router, &report_arn, json!({"maxResults": 2, "nextToken": token})).await;
    assert_eq!(
        paths(&second),
        in_path_order[2..].to_vec(),
        "the page after the token is the rest of the entries, got {response}"
    );
    assert_eq!(
        response["nextToken"],
        Value::Null,
        "the last page states no token, got {response}"
    );

    // A page of a WINDOWED read resumes inside that same selection.
    let (page, response) = described(
        &router,
        &report_arn,
        json!({"maxResults": 1, "minLineCoveragePercentage": 50}),
    )
    .await;
    assert_eq!(
        paths(&page),
        vec!["src/high.java".to_string()],
        "a windowed page must be the first entry the window selected, got {response}"
    );
}

/// RULE: a value that addresses no report of this service is refused with the operation's
/// own input error, a token that opens no page likewise — while a well-formed report ARN this
/// account holds nothing under counted no coverage, which is an empty answer rather than a
/// refusal. Reading coverage is a READ: the same request answers the same entries, and the
/// store is unchanged.
#[tokio::test]
async fn an_unaddressable_report_is_refused_and_a_read_changes_nothing() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    let spec = buildspec(&[(
        "reread",
        "<report name=\"r\"><package name=\"src\"><sourcefile name=\"one.java\">\
         <counter type=\"LINE\" missed=\"1\" covered=\"1\"/></sourcefile></package></report>",
        "JACOCOXML",
    )]);
    create_project(&router, "coverage-reread", source_with(&spec)).await;
    let build = settled_build(&router, "coverage-reread", json!({})).await;
    let report_arn = produced_reports(&build)
        .first()
        .expect("the build mints its run")
        .clone();

    let (first, _) = described(&router, &report_arn, json!({})).await;
    let held_before = engine.state::<CodeBuildState>().lock().reports.len();
    let (again, response) = described(&router, &report_arn, json!({})).await;
    assert_eq!(
        again, first,
        "reading the same report twice must answer the same entries, got {response}"
    );
    assert_eq!(
        engine.state::<CodeBuildState>().lock().reports.len(),
        held_before,
        "reading coverage must leave the store exactly as it was"
    );

    // A well-formed report ARN of this account that no run was ever written under: a report
    // that counted no coverage, not a refusal.
    let unheld = state::report_arn(REGION, "no-such-group", "00000000-0000-4000-8000-000000000000");
    let (none, response) = described(&router, &unheld, json!({})).await;
    assert!(
        none.is_empty(),
        "an ARN this account holds no report under counted no coverage, got {response}"
    );

    // (case, the request, the error it is refused with, the sentence it states)
    let refusals: Vec<(&str, Value, &str, String)> = vec![
        (
            "a value that is no ARN at all",
            json!({"reportArn": "coverage-reread"}),
            "InvalidInputException",
            state::INVALID_REPORT_ARN_MESSAGE.to_string(),
        ),
        (
            "the report group's own ARN",
            json!({"reportArn": state::report_group_arn(REGION, "reread")}),
            "InvalidInputException",
            state::INVALID_REPORT_ARN_MESSAGE.to_string(),
        ),
        (
            "a report ARN whose report id is no report id",
            json!({"reportArn": state::report_arn(REGION, "no-such-group", "1")}),
            "InvalidInputException",
            state::INVALID_REPORT_ID_MESSAGE.to_string(),
        ),
        (
            "a token opening no page of this report's coverage",
            json!({"reportArn": report_arn.clone(), "nextToken": "not-a-token"}),
            "InvalidInputException",
            state::INVALID_CONTINUATION_TOKEN_MESSAGE.to_string(),
        ),
        (
            "a token past the entries the report holds",
            json!({"reportArn": report_arn.clone(), "nextToken": "9999"}),
            "InvalidInputException",
            state::INVALID_CONTINUATION_TOKEN_MESSAGE.to_string(),
        ),
    ];
    for (case, body, expected_error, expected_message) in refusals {
        let (status, response) = call(&router, "DescribeCodeCoverages", body.clone()).await;
        assert_eq!(
            (status, error_type(&response)),
            (400, expected_error.to_string()),
            "case {case:?}: expected 400 {expected_error}, got {status} with {response}"
        );
        assert_eq!(
            response["message"],
            json!(expected_message),
            "case {case:?}: expected {expected_message:?}, got {response}"
        );
    }
}
