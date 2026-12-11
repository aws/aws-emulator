// SPDX-License-Identifier: CC0-1.0

//! `BatchGetCommits` over the wire, driven as awsJson1_1 requests through the router
//! that serves the real emulator.
//!
//! The rule under test: for each full commit object id a request lists,
//! `BatchGetCommits` reports the SAME stored commit the single-commit read
//! (`GetCommit`) reports, and reports an id it cannot answer for — one that is not a
//! git object name, or one the named repository holds no commit for — as its own
//! entry in `errors` carrying that id, the code of the error the single read raises
//! for the same cause and that cause's sentence. Only the LIST or the repository
//! fails the whole call: a list carrying no id, a list past the published limit, a
//! repository the account does not hold. The tables below span what the rule
//! generalises over — how many ids a request carries, their order, repeated ids,
//! ids that are held, absent or malformed in each of the ways a value can fail to be
//! a full object name, the empty list, and the published limit — rather than one
//! recorded request. Nothing here is a write: every call must leave the store as it
//! found it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{base64, call, emulator, error, ok, string_at};

/// The most commit ids one batch may carry: "The maximum number of allowed commit
/// IDs in a batch request is 100." —
/// `CommitIdsLimitExceededException`'s own documentation
/// (`smithy_query(query="shape",shape="CommitIdsLimitExceededException")`).
const MAX_COMMIT_IDS: usize = 100;

/// `CommitIdsListRequiredException`'s sentence, the one the model states for that
/// shape (`smithy_query(query="shape",shape="CommitIdsListRequiredException")`).
/// Asserted as a literal rather than read from the crate, so a change to the crate's
/// constant cannot change what this suite expects.
const COMMIT_IDS_LIST_REQUIRED: &str =
    "A list of commit IDs is required, but was either not specified or the list was empty.";

/// The per-entry `errorMessage` for a listed id that is not a git object name — the
/// sentence this service words `InvalidCommitIdException` with, naming the value it
/// rejected.
fn invalid_commit_id_message(commit_id: &str) -> String {
    format!("The specified commit ID is not a valid Git object ID: {commit_id}")
}

/// The per-entry `errorMessage` for a well-formed id the named repository holds no
/// commit for — the sentence this service words `CommitIdDoesNotExistException` with
/// for such a lookup: the fixed words `Could not retrieve ` and the id the entry
/// asked for, and nothing else of the request.
fn commit_not_retrieved_message(commit_id: &str) -> String {
    format!("Could not retrieve {commit_id}")
}

/// A well-formed object id nothing was ever written under: 40 hex characters, the
/// form `ObjectId` takes.
fn absent_object_id(seed: usize) -> String {
    format!("{seed:040x}")
}

/// Write one commit to `branch` of `repository` through `PutFile`, on top of
/// `parent` when there is one, and answer its commit id.
async fn commit(
    router: &MultiServiceRouter,
    repository: &str,
    branch: &str,
    path: &str,
    content: &[u8],
    message: &str,
    parent: Option<&str>,
) -> String {
    let mut input = json!({
        "repositoryName": repository,
        "branchName": branch,
        "filePath": path,
        "fileContent": base64(content),
        "commitMessage": message,
    });
    if let Some(parent) = parent {
        input["parentCommitId"] = json!(parent);
    }
    string_at(&ok(router, "PutFile", &input).await, "/commitId")
}

/// The list at `member`, with a member the answer did not carry read as the empty
/// list.
fn list_at(payload: &Value, member: &str) -> Vec<Value> {
    payload
        .get(member)
        .map(|value| {
            value
                .as_array()
                .unwrap_or_else(|| panic!("{member} must be a list in {payload}"))
                .clone()
        })
        .unwrap_or_default()
}

/// What the single-commit read reports for `commit_id`: the `commit` member of
/// `GetCommit`'s answer, which is what the batch must report for the same id.
async fn single_read(
    router: &MultiServiceRouter,
    repository: &str,
    commit_id: &str,
) -> Value {
    let payload = ok(
        router,
        "GetCommit",
        &json!({ "repositoryName": repository, "commitId": commit_id }),
    )
    .await;
    payload
        .get("commit")
        .cloned()
        .unwrap_or_else(|| panic!("no commit in {payload}"))
}

/// One row of the table: the ids one request lists, the ids whose commits the answer
/// must carry (in order), and the `errors` entries it must carry (in order), each as
/// the id and the code expected for it.
struct Case {
    label: &'static str,
    requested: Vec<String>,
    reported: Vec<String>,
    errors: Vec<(String, &'static str)>,
}

#[tokio::test]
async fn the_batch_reports_each_commit_the_single_read_reports() {
    let router = emulator();
    let repository = "batched.commits-1";
    let other = "other_repo";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": other }),
    )
    .await;

    // Three commits of one history, so a row can span one id, several, and every one
    // of them, and a fourth commit in ANOTHER repository, whose id is well formed
    // and names no commit HERE.
    let first = commit(
        &router,
        repository,
        "main",
        "README.md",
        b"# one\n",
        "first",
        None,
    )
    .await;
    let second = commit(
        &router,
        repository,
        "main",
        "src/app.sh",
        b"two\n",
        "second",
        Some(&first),
    )
    .await;
    let third = commit(
        &router,
        repository,
        "main",
        "README.md",
        "# três ⚙\n".as_bytes(),
        "third",
        Some(&second),
    )
    .await;
    let elsewhere = commit(
        &router,
        other,
        "main",
        "README.md",
        b"# elsewhere\n",
        "elsewhere",
        None,
    )
    .await;

    // What the single read answers for each held id: the batch must answer exactly
    // this, member for member.
    let mut expected: std::collections::BTreeMap<String, Value> =
        std::collections::BTreeMap::new();
    for id in [&first, &second, &third] {
        expected.insert(id.clone(), single_read(&router, repository, id).await);
    }

    // The rows differ along what the rule generalises over: the number of ids, their
    // order, repeated ids, well-formed ids that name no commit here (never written,
    // written in another repository), and every way a value can fail to be a full
    // object name (a shortened id, a reference name, non-hex, over-long, no character
    // at all).
    let cases: Vec<Case> = vec![
        Case {
            label: "one held id",
            requested: vec![second.clone()],
            reported: vec![second.clone()],
            errors: Vec::new(),
        },
        Case {
            label: "every held id, oldest first",
            requested: vec![first.clone(), second.clone(), third.clone()],
            reported: vec![first.clone(), second.clone(), third.clone()],
            errors: Vec::new(),
        },
        Case {
            label: "every held id, the other way round",
            requested: vec![third.clone(), second.clone(), first.clone()],
            reported: vec![third.clone(), second.clone(), first.clone()],
            errors: Vec::new(),
        },
        Case {
            label: "a repeated id names one commit",
            requested: vec![
                third.clone(),
                third.clone(),
                absent_object_id(1),
                absent_object_id(1),
            ],
            reported: vec![third.clone()],
            errors: vec![(absent_object_id(1), "CommitIdDoesNotExistException")],
        },
        Case {
            label: "held and absent ids interleaved",
            requested: vec![
                absent_object_id(2),
                first.clone(),
                elsewhere.clone(),
                third.clone(),
            ],
            reported: vec![first.clone(), third.clone()],
            errors: vec![
                (absent_object_id(2), "CommitIdDoesNotExistException"),
                (elsewhere.clone(), "CommitIdDoesNotExistException"),
            ],
        },
        Case {
            label: "only ids that name no commit here",
            requested: vec![elsewhere.clone(), absent_object_id(3)],
            reported: Vec::new(),
            errors: vec![
                (elsewhere.clone(), "CommitIdDoesNotExistException"),
                (absent_object_id(3), "CommitIdDoesNotExistException"),
            ],
        },
        Case {
            label: "every form that is not a full object name, beside a held id",
            requested: vec![
                third[..7].to_string(),
                "main".to_string(),
                "z".repeat(40),
                format!("{third}00"),
                String::new(),
                second.clone(),
            ],
            reported: vec![second.clone()],
            errors: vec![
                (third[..7].to_string(), "InvalidCommitIdException"),
                ("main".to_string(), "InvalidCommitIdException"),
                ("z".repeat(40), "InvalidCommitIdException"),
                (format!("{third}00"), "InvalidCommitIdException"),
                (String::new(), "InvalidCommitIdException"),
            ],
        },
    ];

    for case in &cases {
        let label = case.label;
        let input = json!({ "repositoryName": repository, "commitIds": case.requested });
        let payload = ok(&router, "BatchGetCommits", &input).await;

        let reported = list_at(&payload, "commits");
        let reported_ids: Vec<String> = reported
            .iter()
            .map(|entry| string_at(entry, "/commitId"))
            .collect();
        assert_eq!(
            reported_ids, case.reported,
            "case {label:?}: expected the held ids in request order {:?}, got {payload}",
            case.reported
        );
        for entry in &reported {
            let id = string_at(entry, "/commitId");
            assert_eq!(
                Some(entry),
                expected.get(&id),
                "case {label:?}: the batch commit of {id} must equal GetCommit's, got {entry}"
            );
        }

        let errors = list_at(&payload, "errors");
        let reported_errors: Vec<(String, String)> = errors
            .iter()
            .map(|entry| (string_at(entry, "/commitId"), string_at(entry, "/errorCode")))
            .collect();
        let want_errors: Vec<(String, String)> = case
            .errors
            .iter()
            .map(|(id, code)| (id.clone(), (*code).to_string()))
            .collect();
        assert_eq!(
            reported_errors, want_errors,
            "case {label:?}: expected the error entries {want_errors:?} in request order, got {payload}"
        );
        for (entry, (id, code)) in errors.iter().zip(&case.errors) {
            let want_message = if *code == "InvalidCommitIdException" {
                invalid_commit_id_message(id)
            } else {
                commit_not_retrieved_message(id)
            };
            assert_eq!(
                string_at(entry, "/errorMessage"),
                want_message,
                "case {label:?}: expected the {code} sentence for {id:?}, got {entry}"
            );
        }

        // The read changes nothing a later caller sees: the same request answers the
        // same payload again.
        let again = ok(&router, "BatchGetCommits", &input).await;
        assert_eq!(
            again, payload,
            "case {label:?}: a repeated batch read must answer the same payload"
        );
    }

    // Nothing any of the reads did moved the history: the branch still points at the
    // last commit written, and each single read still answers what it answered before.
    let branch = ok(
        &router,
        "GetBranch",
        &json!({ "repositoryName": repository, "branchName": "main" }),
    )
    .await;
    assert_eq!(
        string_at(&branch, "/branch/commitId"),
        third,
        "the batch reads must not move the branch tip, got {branch}"
    );
    for (id, before) in &expected {
        assert_eq!(
            &single_read(&router, repository, id).await,
            before,
            "the batch reads must not change the stored commit {id}"
        );
    }
}

#[tokio::test]
async fn an_entry_carries_the_same_refusal_the_single_read_carries() {
    let router = emulator();
    let repository = "entry.wording";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let tip = commit(
        &router,
        repository,
        "main",
        "README.md",
        b"# wording\n",
        "initial",
        None,
    )
    .await;

    // One lookup, one code, one wording: whatever the single-commit read answers for
    // an id it cannot report, the batch reports for that same id in its own entry.
    // The rows span both causes an entry carries — an id that is not a git object
    // name, and a well-formed one the repository holds no commit for.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a well-formed id the repository holds no commit for",
            absent_object_id(7),
            "CommitIdDoesNotExistException",
        ),
        (
            "a well-formed id built by flipping the tip's last character",
            format!(
                "{}{}",
                &tip[..39],
                if tip.ends_with('0') { "1" } else { "0" }
            ),
            "CommitIdDoesNotExistException",
        ),
        (
            "a shortened SHA id",
            tip[..7].to_string(),
            "InvalidCommitIdException",
        ),
        (
            "a reference name where an object id belongs",
            "main".to_string(),
            "InvalidCommitIdException",
        ),
    ];

    for (label, commit_id, expected_code) in &rows {
        let (single_code, single_message) = crate::harness::error_with_message(
            &router,
            "GetCommit",
            &json!({ "repositoryName": repository, "commitId": commit_id }),
            400,
        )
        .await;
        assert_eq!(
            single_code, *expected_code,
            "case {label:?}: expected GetCommit to answer {expected_code}, got {single_code}"
        );

        let payload = ok(
            &router,
            "BatchGetCommits",
            &json!({ "repositoryName": repository, "commitIds": [commit_id] }),
        )
        .await;
        let entry = list_at(&payload, "errors")
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {label:?}: no error entry in {payload}"));
        assert_eq!(
            string_at(&entry, "/commitId"),
            *commit_id,
            "case {label:?}: the entry must name the id it was asked for, got {entry}"
        );
        assert_eq!(
            string_at(&entry, "/errorCode"),
            single_code,
            "case {label:?}: the entry's code must be the single read's, got {entry}"
        );
        assert_eq!(
            string_at(&entry, "/errorMessage"),
            single_message,
            "case {label:?}: the entry's message must be the single read's, got {entry}"
        );
        assert!(
            list_at(&payload, "commits").is_empty(),
            "case {label:?}: no commit is reportable, got {payload}"
        );
    }
}

#[tokio::test]
async fn the_batch_reports_what_a_later_write_persisted() {
    let router = emulator();
    let repository = "written-history";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let root = commit(
        &router,
        repository,
        "main",
        "a.txt",
        b"one\n",
        "root",
        None,
    )
    .await;

    // A second commit on top of the first: the batch reports what each write
    // persisted, including the history that links them.
    let next = commit(
        &router,
        repository,
        "main",
        "a.txt",
        b"two\n",
        "next",
        Some(&root),
    )
    .await;
    let payload = ok(
        &router,
        "BatchGetCommits",
        &json!({ "repositoryName": repository, "commitIds": [root.clone(), next.clone()] }),
    )
    .await;
    let reported: Vec<String> = list_at(&payload, "commits")
        .iter()
        .map(|entry| string_at(entry, "/commitId"))
        .collect();
    assert_eq!(
        reported,
        vec![root.clone(), next.clone()],
        "both written commits must be reported, got {payload}"
    );
    // The second commit was built on the first, which is the stored history the batch
    // projects rather than anything derived from the request.
    let parents: Vec<String> = list_at(&payload, "commits")
        .last()
        .map(|entry| {
            entry
                .get("parents")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .map(|value| value.as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_else(|| panic!("no parents in {entry}"))
        })
        .unwrap_or_default();
    assert_eq!(
        parents,
        vec![root.clone()],
        "the later commit's parents must be the earlier commit, got {payload}"
    );
    assert!(
        list_at(&payload, "errors").is_empty(),
        "both ids are held, so no entry may be reported, got {payload}"
    );
}

#[tokio::test]
async fn only_the_list_or_the_repository_fails_the_whole_call() {
    let router = emulator();
    let repository = "guarded-batch";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let tip = commit(
        &router,
        repository,
        "main",
        "README.md",
        b"# guarded\n",
        "initial",
        None,
    )
    .await;

    // Every row is a request the batch cannot serve at all, and the error the model
    // declares for it: the list carrying no id (sent as the empty array, and left out
    // altogether), and the repository being unnamed, unnameable or absent.
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "the empty list",
            json!({ "repositoryName": repository, "commitIds": [] }),
            "CommitIdsListRequiredException",
        ),
        (
            "no commitIds member at all",
            json!({ "repositoryName": repository }),
            "CommitIdsListRequiredException",
        ),
        (
            "a repository that does not exist",
            json!({ "repositoryName": "missing-repo", "commitIds": [tip.clone()] }),
            "RepositoryDoesNotExistException",
        ),
        (
            "no repository name",
            json!({ "commitIds": [tip.clone()] }),
            "RepositoryNameRequiredException",
        ),
        (
            // `RepositoryName`'s modeled pattern is `^[\w\.-]+$`.
            "a repository name outside the modeled pattern",
            json!({ "repositoryName": "not a name", "commitIds": [tip.clone()] }),
            "InvalidRepositoryNameException",
        ),
    ];
    for (label, input, expected) in &cases {
        let code = error(&router, "BatchGetCommits", input, 400).await;
        assert_eq!(
            code, *expected,
            "case {label:?}: expected {expected}, got {code}"
        );
    }

    // The two forms of "no id at all" answer ONE sentence, the one the model states
    // for that shape.
    for (label, input) in [
        (
            "the empty list",
            json!({ "repositoryName": repository, "commitIds": [] }),
        ),
        (
            "no commitIds member at all",
            json!({ "repositoryName": repository }),
        ),
    ] {
        let (code, message) =
            crate::harness::error_with_message(&router, "BatchGetCommits", &input, 400).await;
        assert_eq!(
            code, "CommitIdsListRequiredException",
            "case {label:?}: expected CommitIdsListRequiredException, got {code}"
        );
        assert_eq!(
            message, COMMIT_IDS_LIST_REQUIRED,
            "case {label:?}: expected the modeled sentence, got {message:?}"
        );
    }

    // Every refusal left the store serving: the held commit still reads back.
    let (status, payload) = call(
        &router,
        "BatchGetCommits",
        &json!({ "repositoryName": repository, "commitIds": [tip.clone()] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the refused requests must leave the service serving reads, got {payload}"
    );
    assert_eq!(
        list_at(&payload, "commits")
            .first()
            .map(|entry| string_at(entry, "/commitId")),
        Some(tip),
        "the refused requests must not have changed the store, got {payload}"
    );
}

#[tokio::test]
async fn the_number_of_commit_ids_is_bounded_by_the_published_limit() {
    let router = emulator();
    let repository = "bounded-batch";
    ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let tip = commit(
        &router,
        repository,
        "main",
        "README.md",
        b"# bounded\n",
        "initial",
        None,
    )
    .await;

    // One held id, then as many well-formed ids naming no commit as the row needs,
    // so a bounded request is not only about absent ids.
    let ids = |count: usize| -> Vec<String> {
        let mut ids = vec![tip.clone()];
        ids.extend((1..count).map(absent_object_id));
        ids
    };

    // Each count at or below the limit is served, including the limit itself and the
    // one below it; the first count past it is refused, and so is a far larger one.
    for count in [1usize, MAX_COMMIT_IDS - 1, MAX_COMMIT_IDS] {
        let payload = ok(
            &router,
            "BatchGetCommits",
            &json!({ "repositoryName": repository, "commitIds": ids(count) }),
        )
        .await;
        let reported = list_at(&payload, "commits").len();
        let errors = list_at(&payload, "errors").len();
        assert_eq!(
            reported + errors,
            count,
            "case {count} ids: every id must be reported exactly once, got {payload}"
        );
        assert_eq!(
            reported, 1,
            "case {count} ids: the one held commit must be reported, got {payload}"
        );
    }
    for count in [MAX_COMMIT_IDS + 1, 2 * MAX_COMMIT_IDS] {
        let (code, message) = crate::harness::error_with_message(
            &router,
            "BatchGetCommits",
            &json!({ "repositoryName": repository, "commitIds": ids(count) }),
            400,
        )
        .await;
        assert_eq!(
            code, "CommitIdsLimitExceededException",
            "case {count} ids: past the limit the call must be refused"
        );
        assert!(
            message.contains(&MAX_COMMIT_IDS.to_string()),
            "case {count} ids: the refusal must state the limit, got {message:?}"
        );
    }

    // Refusing an over-long request persisted nothing and left the service serving.
    let payload = ok(
        &router,
        "BatchGetCommits",
        &json!({ "repositoryName": repository, "commitIds": [tip.clone()] }),
    )
    .await;
    assert_eq!(
        list_at(&payload, "commits")
            .first()
            .map(|entry| string_at(entry, "/commitId")),
        Some(tip),
        "the refused requests must not have changed the store, got {payload}"
    );
}
