Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.batch-get-commits-empty-id-list-rejected codecommit.batch-get-commits-limit-exceeded-rejected codecommit.batch-get-commits-returns-created-commits-and-per-id-errors
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.batch-get-commits-empty-id-list-rejected|run#13|AssertionError|assert got == ("CommitIdsListRequiredException", required_msg), (
Issue-Key: codecommit.batch-get-commits-limit-exceeded-rejected|run#10|AssertionError|assert message == expected_message, (
Issue-Key: codecommit.batch-get-commits-returns-created-commits-and-per-id-errors|run#26|AssertionError|assert errors[unknown_id] == ("CommitIdDoesNotExistException", missing_msg), (
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 48ae0eed4340d693478e96828da83a59573779de

# CodeCommit BatchGetCommits error-message templates diverge: the two whole-call refusals carry the Smithy doc string and the per-entry errorMessage carries GetCommit's wording (3 causes)

> _Note: this issue was identified against the code base at commit `48ae0eed4340d693478e96828da83a59573779de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetCommits

## Description
Three net-new root causes in the codecommit crate, all in BatchGetCommits, grounded in the only three failing behavioral checks the replay report left unmarked (not ALREADY FILED, not OWNED). BatchGetCommits itself is implemented and answers (the stub issue 20261209T153153Z-codecommit-batchgetcommits-stub.md is fixed and the operation now resolves commits and reports per-id errors); what diverges is the TEXT of three distinct message templates. Each cause is a separate message-construction site and must be closed separately.

Cause 1 of 3: the empty-commitIds refusal carries the Smithy doc sentence instead of AWS's message. Failing check: codecommit.batch-get-commits-empty-id-list-rejected.
AWS: Smithy models BatchGetCommits input commitIds (@required, target CommitIdsInputList, no modeled length) and repositoryName (@required, RepositoryName, @length 1..100, pattern ^[\w\.-]+$), and binds CommitIdsListRequiredException (errorKind client, httpError 400 [defaulted], member message target Message, doc 'A list of commit IDs is required, but was either not specified or the list was empty.'). The model does not state the wire message, so: recorded behavior only — AWS answers HTTP 400 with Error.Code CommitIdsListRequiredException and the entirely FIXED message 'The operation cannot be completed. A list containing one or more commit IDs is required, but the list was either empty or contained null values. Modify your request and then try again.' There is no variable part: the message names nothing from the request or from state.
Emulator: HTTP 400 and code CommitIdsListRequiredException are correct, but the message is the shape's DOCUMENTATION sentence, 'A list of commit IDs is required, but was either not specified or the list was empty.'
Why: a client that matches, logs or asserts on this refusal's message — differential tooling comparing emulator output against AWS, CLI/SDK samples, CI assertions on the empty-batch guard — diverges on every empty-batch call; the emulator's text also omits the 'contained null values' cause and the 'Modify your request and then try again.' remediation sentence AWS's wording carries.
Fix: the message supplied for CommitIdsListRequiredException on the empty-list guard in the BatchGetCommits handler, and the shared constant it reads it from (see Traces). Note the same constant is documented as wording the request-boundary refusal for a commitIds member that was left out entirely; AWS words both causes with the one sentence above, so the constant is the right single place to correct.

Cause 2 of 3: the over-limit refusal carries the Smithy doc sentence instead of AWS's message. Failing check: codecommit.batch-get-commits-limit-exceeded-rejected.
AWS: Smithy binds CommitIdsLimitExceededException to BatchGetCommits (errorKind client, httpError 400 [defaulted], member message target Message, doc 'The maximum number of allowed commit IDs in a batch request is 100. Verify that your batch requests contains no more than 100 commit IDs, and then try again.'). The limit of 100 is not a modeled list constraint, so the handler enforces it. Recorded behavior: for 101 ids AWS answers HTTP 400, Error.Code CommitIdsLimitExceededException, message 'The operation cannot be completed because the number of requested commits exceeds the maximum allowed. The maximum number of commit IDs for BatchGetCommits is 100. Modify your request, and then try again.' Fixed text throughout except the limit (100) and the operation name (BatchGetCommits), which are the service's own constants, not request values. A request AT the limit (100 ids) succeeds — that positive control passes today.
Emulator: HTTP 400 and code CommitIdsLimitExceededException are correct, but the message is the doc string, 'The maximum number of allowed commit IDs in a batch request is 100. Verify that your batch requests contains no more than 100 commit IDs, and then try again.' — it never names the operation and uses the 'Verify that your batch requests contains...' remediation instead of AWS's 'Modify your request, and then try again.'
Why: same client impact as Cause 1, on the over-limit path; code written against AWS's wording (which identifies the operation whose limit was exceeded) cannot match the emulator's.
Fix: the message builder for CommitIdsLimitExceededException in the BatchGetCommits handler (a local helper that formats the doc sentence from the MAX_COMMIT_IDS constant); keep the limit read off the constant, change the sentence pair.

Cause 3 of 3: the per-entry errorMessage for an unresolvable id reuses the single-commit read's template instead of BatchGetCommits' own per-entry wording. Failing check: codecommit.batch-get-commits-returns-created-commits-and-per-id-errors.
AWS: Smithy models output member errors (BatchGetCommitsErrorsList of BatchGetCommitsError {commitId: ObjectId, errorCode: ErrorCode, errorMessage: ErrorMessage}); the operation's doc states 'if one of the commit IDs was a shortened SHA ID or that commit was not found in the specified repository, the ID returns an error object with more information.' The per-entry text is not modeled, so: recorded behavior only — the batch still answers HTTP 200, and for a well-formed 40-hex id the repository holds no commit for, the entry carries errorCode 'CommitIdDoesNotExistException' and errorMessage 'The operation completed, but an error occurred. The specified commit ID does not exist, and so no information could be returned about it. The specified ID was: <commitId>. Review the ID and make sure that it exists, and then try again.' — fixed text with ONE variable part, the commitId taken verbatim from the request. For an id that is not a git object name at all (e.g. a shortened SHA), the entry carries errorCode 'InvalidCommitIdException' and errorMessage 'The operation completed, but an error occurred. A specified commit ID is not a valid Git object ID. The specified ID was: <commitId>. Make sure that your request includes only valid commit IDs, and then try again.' — again fixed text with the request's commitId as the only slot. Note these per-ENTRY sentences are deliberately different from the single-commit read's own refusal message for the same cause; the batch reports a completed operation, the single read refuses.
Emulator: the commits half of the response is correct (both created commits resolve with the right message, parents, treeId and author/committer, and GetCommit agrees), and the per-entry errorCodes are correct, but the errorMessage for the unresolvable id is 'Could not retrieve <commitId>' — the template this crate words GetCommit's CommitIdDoesNotExistException refusal with, shared from one helper for both paths. The replay failed on exactly that: AssertionError "unknown commit id error ('CommitIdDoesNotExistException', 'Could not retrieve <id>')". The invalid-id entry in the same response is built from the crate's invalid-commit-id helper, which yields 'The specified commit ID is not a valid Git object ID: <commitId>' rather than AWS's per-entry sentence above; the check asserts that entry on the line immediately after the one that failed, so it is in scope for this cause and will be reached once the first entry is corrected.
Why: a client reading errors[].errorMessage to explain which ids it could not fetch gets text AWS never produces, and loses the 'The operation completed, but an error occurred.' framing and the 'The specified ID was: ...' phrasing it parses or displays. Because the message is shared with GetCommit's refusal, the batch's per-entry text also tracks whatever GetCommit needs, so the two cannot both be right from one helper.
Fix: give BatchGetCommits its own per-entry message construction for the two errors[] classes, separate from the single-commit read's refusal wording — i.e. new per-entry templates used by the handler's errors[] builder, leaving GetCommit's refusal template untouched (it is correct there).

Traces / citations: services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/batch_get_commits.rs:219-226 (Cause 1 guard), :110-116 and :229-236 (Cause 2 helper and guard), :289-309 (Cause 3 errors[] builder); services/service-com-amazonaws-codecommit-codecommit-20150413/src/state/commit_refusals.rs:123-124 (COMMIT_IDS_LIST_REQUIRED_MESSAGE, Cause 1) and :112-114 (commit_id_does_not_exist_message, shared with GetCommit, Cause 3); services/service-com-amazonaws-codecommit-codecommit-20150413/src/state.rs:1226-1228 (invalid_commit_id_message, Cause 3).

Related open issue (does NOT cover these checks): 20261209T153153Z-codecommit-getcommit-s-commitiddoesnotexistexception-message-uses-the-emulator.md concerns the SAME shared helper named in Cause 3, but for GetCommit's own refusal, and its replay list carries only codecommit.unreferenced-merge-names-unwritten-commit-rejected. Its requested wording ('Could not retrieve <commitId>') is correct for GetCommit and is exactly what must NOT leak into BatchGetCommits' per-entry errorMessage, so the two must be worded separately.

## Evidence
Cause 1 — check codecommit.batch-get-commits-empty-id-list-rejected [mismatch]:
- Failing assertion (check_codecommit_batch_get_commits_empty_id_list_rejected.py:79): `assert got == ("CommitIdsListRequiredException", required_msg)`.
- Expected: HTTP 400, Error.Code 'CommitIdsListRequiredException', Error.Message 'The operation cannot be completed. A list containing one or more commit IDs is required, but the list was either empty or contained null values. Modify your request and then try again.' (entirely fixed text).
- Actual: HTTP 400, Error.Code 'CommitIdsListRequiredException' (code assertion passes), Error.Message 'A list of commit IDs is required, but was either not specified or the list was empty.' — the Smithy doc sentence for the shape.
- The one-id control before the refusal and the one-id read after it both pass, so only the message text diverges.

Cause 2 — check codecommit.batch-get-commits-limit-exceeded-rejected [mismatch]:
- Failing assertion (check_codecommit_batch_get_commits_limit_exceeded_rejected.py:38): `assert message == expected_message`.
- Expected: HTTP 400, code 'CommitIdsLimitExceededException', message 'The operation cannot be completed because the number of requested commits exceeds the maximum allowed. The maximum number of commit IDs for BatchGetCommits is 100. Modify your request, and then try again.'
- Actual: code 'CommitIdsLimitExceededException' (the preceding code assertion passes), message 'The maximum number of allowed commit IDs in a batch request is 100. Verify that your batch requests contains no more than 100 commit IDs, and then try again.'
- Only the message template diverges; the 100-id boundary call still succeeds and dedupes to one commit.

Cause 3 — check codecommit.batch-get-commits-returns-created-commits-and-per-id-errors [mismatch]:
- Failing assertion (check_codecommit_batch_get_commits_returns_created_commits_and_per_id_errors.py:139): `assert errors[unknown_id] == ("CommitIdDoesNotExistException", missing_msg)`.
- Expected entry for a 40-hex id the repository holds no commit for: errorCode 'CommitIdDoesNotExistException', errorMessage 'The operation completed, but an error occurred. The specified commit ID does not exist, and so no information could be returned about it. The specified ID was: <id>. Review the ID and make sure that it exists, and then try again.' (the check masks the request's commitId as <id>; that id is the only variable part).
- Actual: errorCode 'CommitIdDoesNotExistException' (correct), errorMessage 'Could not retrieve <id>'.
- Everything before this assertion passes: HTTP 200, both created commits in commits[] with the right message/parents/treeId/author/committer, distinct trees, GetCommit agreement, and errors[] naming exactly the unknown id and the shortened id.
- Not reached, same response and same cause: the shortened-id entry is expected to carry errorCode 'InvalidCommitIdException' with errorMessage 'The operation completed, but an error occurred. A specified commit ID is not a valid Git object ID. The specified ID was: <id>. Make sure that your request includes only valid commit IDs, and then try again.'; the handler builds it from src/state.rs:1226-1228, which yields 'The specified commit ID is not a valid Git object ID: <id>'.
- No literal commit id, repository name or account id in any of the above is a requirement — they are per-run values filling the templates.

## Steps to Reproduce
Boot the emulator and point botocore/the AWS CLI at it (same region and credentials as the harness).

Cause 1 (empty list):
1. R = <unique name>; cc.create_repository(repositoryName=R).
2. cid = cc.create_commit(repositoryName=R, branchName='trunk', authorName='Cleo Tester', email='cleo@example.com', commitMessage='seed readme', putFiles=[{'filePath':'README','fileContent':b'seed\n'}])['commitId'].
3. cc.batch_get_commits(repositoryName=R, commitIds=[cid]) — control, succeeds.
4. cc.batch_get_commits(repositoryName=R, commitIds=[]).
5. Expect HTTP 400, Error.Code 'CommitIdsListRequiredException', Error.Message 'The operation cannot be completed. A list containing one or more commit IDs is required, but the list was either empty or contained null values. Modify your request and then try again.'
6. Observe the same status/code with message 'A list of commit IDs is required, but was either not specified or the list was empty.'

Cause 2 (over the 100-id limit):
1. Same repository and commit as above.
2. cc.batch_get_commits(repositoryName=R, commitIds=[cid]*101).
3. Expect HTTP 400, code 'CommitIdsLimitExceededException', message 'The operation cannot be completed because the number of requested commits exceeds the maximum allowed. The maximum number of commit IDs for BatchGetCommits is 100. Modify your request, and then try again.'
4. Observe the same status/code with message 'The maximum number of allowed commit IDs in a batch request is 100. Verify that your batch requests contains no more than 100 commit IDs, and then try again.'
5. Control: cc.batch_get_commits(repositoryName=R, commitIds=[cid]*100) must still return one commit and no errors.

Cause 3 (per-entry errorMessage):
1. R2 = <unique name>; cc.create_repository(repositoryName=R2).
2. first = cc.create_commit(repositoryName=R2, branchName='trunk', authorName='Ana Writer', email='ana@example.com', commitMessage='add notes file', putFiles=[{'filePath':'notes.txt','fileContent':b'first line\n'}])['commitId'].
3. second = cc.create_commit(repositoryName=R2, branchName='trunk', parentCommitId=first, authorName='Ben Editor', email='ben@example.com', commitMessage='add todo file', putFiles=[{'filePath':'todo.txt','fileContent':b'second file\n'}])['commitId'].
4. unknown = any 40-hex id the repository never held; short = first[:7].
5. out = cc.batch_get_commits(repositoryName=R2, commitIds=[first, second, unknown, short]).
6. Expect HTTP 200; out['errors'] entry for `unknown`: errorCode 'CommitIdDoesNotExistException', errorMessage 'The operation completed, but an error occurred. The specified commit ID does not exist, and so no information could be returned about it. The specified ID was: ' + unknown + '. Review the ID and make sure that it exists, and then try again.'; entry for `short`: errorCode 'InvalidCommitIdException', errorMessage 'The operation completed, but an error occurred. A specified commit ID is not a valid Git object ID. The specified ID was: ' + short + '. Make sure that your request includes only valid commit IDs, and then try again.'
7. Observe errorMessage 'Could not retrieve ' + unknown for the first entry (and 'The specified commit ID is not a valid Git object ID: ' + short for the second).
8. Re-replay codecommit.batch-get-commits-empty-id-list-rejected, codecommit.batch-get-commits-limit-exceeded-rejected and codecommit.batch-get-commits-returns-created-commits-and-per-id-errors; also re-replay codecommit.unreferenced-merge-names-unwritten-commit-rejected and codecommit.get-commit-unknown-id-rejected to confirm GetCommit's own 'Could not retrieve <commitId>' refusal was not changed by the Cause 3 fix.
