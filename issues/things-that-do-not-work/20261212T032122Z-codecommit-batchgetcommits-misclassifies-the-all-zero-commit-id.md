Issue-Source: trace-sweep-divergence
Issue-Trace: codecommit-file-folder-blob-content-operations
Issue-Step: task#11
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codecommit-file-folder-blob-content-operations
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit|BatchGetCommits|2xx->2xx|$.errors[*].errorCode
Issue-Key: codecommit|BatchGetCommits|2xx->2xx|$.errors[*].errorMessage
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: 479baed47c48e735430a018e5c808cad7cb832f6

# CodeCommit BatchGetCommits misclassifies the all-zero commit id as CommitIdDoesNotExistException with GetCommit's refusal wording

> _Note: this issue was identified against the code base at commit `479baed47c48e735430a018e5c808cad7cb832f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetCommits

## Description
One net-new wire root cause in the codecommit crate, in BatchGetCommits' per-entry `errors[]` builder. It is the only unowned, unstubbed divergence of this service in the replay apart from the clone-URL authority difference (a per-environment host/port value, not filed).

Cause 1 of 1: a commit id that is 40 hex characters but is the git NULL object id (0000000000000000000000000000000000000000) is reported as a commit that does not exist, worded with the single-commit read's refusal template, instead of as an id that is not a valid Git object ID.

AWS: Smithy com.amazonaws.codecommit#CodeCommit_20150413, BatchGetCommits (input repositoryName @required RepositoryName @length 1..100 pattern ^[\w\.-]+$, commitIds @required CommitIdsInputList; output commits, errors: BatchGetCommitsErrorsList of BatchGetCommitsError {commitId: ObjectId "A commit ID that either could not be found or was not in a valid format", errorCode: ErrorCode "An error code that specifies whether the commit ID was not valid or not found", errorMessage: ErrorMessage}). The model does not state either per-entry text, and InvalidCommitIdException ("The specified commit ID is not valid.") / CommitIdDoesNotExistException ("The specified commit ID does not exist.") only document the two classes, so: recorded behavior only. AWS keeps the call successful — HTTP 200 — and for the all-zero object id it chooses the NOT-A-VALID-GIT-OBJECT-ID class, not the not-found class: errorCode 'InvalidCommitIdException' with errorMessage 'The operation completed, but an error occurred. A specified commit ID is not a valid Git object ID. The specified ID was: <commitId>. Make sure that your request includes only valid commit IDs, and then try again.' In that message the fixed text is 'The operation completed, but an error occurred. A specified commit ID is not a valid Git object ID. The specified ID was: ' and '. Make sure that your request includes only valid commit IDs, and then try again.'; the ONLY variable part is <commitId>, echoed verbatim from the request (in the recording that value happens to be the 40-zero id, which is a request value and not part of the template). The classification rule the recording shows is that hex-shape alone does not make an object id: the null oid is well-formed hex yet names no git object and is refused as invalid rather than looked up.

Emulator: the response is HTTP 200 as expected, but the entry for the all-zero id carries errorCode 'CommitIdDoesNotExistException' and errorMessage 'Could not retrieve 0000000000000000000000000000000000000000' — i.e. the handler's object-id test accepts the null oid, falls through to the repository lookup, misses, and words the entry with the shared single-commit-read template. Both the errorCode and the errorMessage diverge on the same entry.

Why: a client that reads errors[].errorCode to decide whether to re-ask with a corrected id (invalid format — fix the input) or to treat the commit as absent (not found — the repository simply lacks it) takes the wrong branch for the null oid, which is exactly the value tools pass when a ref is unset or a diff base is empty. It also sees a message AWS never produces, losing the 'The operation completed, but an error occurred.' framing and the 'The specified ID was: ...' phrasing that per-entry text is parsed and displayed with.

Fix: the per-entry errors[] builder of the BatchGetCommits handler and the object-id predicate it gates on, plus the per-entry invalid-commit-id message it emits. The null object id must take the invalid-format branch, and that branch's errorMessage must be BatchGetCommits' own per-entry sentence rather than the template shared with the single-commit read's refusal (which is correct where it is used today).

Traces: fixture codecommit-file-folder-blob-content-operations step task#11 (BatchGetCommits). Code citations: services/service-com-amazonaws-codecommit-codecommit-20150413/src/ops/batch_get_commits.rs:289-309 (the is_object_id gate and the two errors[] branches); services/service-com-amazonaws-codecommit-codecommit-20150413/src/state.rs:1226-1228 (invalid_commit_id_message); services/service-com-amazonaws-codecommit-codecommit-20150413/src/state/commit_refusals.rs (commit_id_does_not_exist_message, shared with GetCommit).

Related open issue that does NOT cover this step: 20261212T001806Z-codecommit-batchgetcommits-error-message-templates-diverge-the-two.md asks for BatchGetCommits' two per-entry message templates to be separated from the single-commit read's wording, but it is grounded only in behavioral check ids (codecommit.batch-get-commits-*) and carries no replay key for this fixture step, and it does not state the classification rule for the all-zero object id — its scenario uses a shortened SHA for the invalid-format entry. Correcting its Cause 3 wording alone still leaves this step diverging on errorCode.

## Evidence
Fixture codecommit-file-folder-blob-content-operations, step task#11, operation BatchGetCommits [verdict mismatch]; expected status 200, actual status 200 (the status agrees).

- $.errors[0].errorCode: expected 'InvalidCommitIdException', got 'CommitIdDoesNotExistException'.
- $.errors[0].errorMessage: expected 'The operation completed, but an error occurred. A specified commit ID is not a valid Git object ID. The specified ID was: 0000000000000000000000000000000000000000. Make sure that your request includes only valid commit IDs, and then try again.', got 'Could not retrieve 0000000000000000000000000000000000000000'.

The 40-zero id in both strings is the commit id the request passed; it fills the template's single slot and is not itself a requirement. No other member of the response diverged, and the surrounding steps of the fixture (file/folder/blob reads) all pass, so the fault is confined to the per-entry classification and message of the errors[] builder.

## Steps to Reproduce
Boot the emulator and point botocore/the AWS CLI at it (same region and credentials as the replay harness).

1. R = <unique name>; cc.create_repository(repositoryName=R).
2. cid = cc.create_commit(repositoryName=R, branchName='main', authorName='Cleo Tester', email='cleo@example.com', commitMessage='seed', putFiles=[{'filePath':'README','fileContent':b'seed\n'}])['commitId'].
3. out = cc.batch_get_commits(repositoryName=R, commitIds=[cid, '0'*40]).
4. Expect HTTP 200 with commits[] holding the real commit, and errors[] holding one entry for the all-zero id with errorCode 'InvalidCommitIdException' and errorMessage 'The operation completed, but an error occurred. A specified commit ID is not a valid Git object ID. The specified ID was: ' + '0'*40 + '. Make sure that your request includes only valid commit IDs, and then try again.'
5. Observe instead errorCode 'CommitIdDoesNotExistException' and errorMessage 'Could not retrieve ' + '0'*40.
6. Control: GetCommit(repositoryName=R, commitId=cid) must keep working, and GetCommit's own CommitIdDoesNotExistException refusal wording must be unchanged by the fix.
7. Re-replay fixture codecommit-file-folder-blob-content-operations step task#11 to confirm.
