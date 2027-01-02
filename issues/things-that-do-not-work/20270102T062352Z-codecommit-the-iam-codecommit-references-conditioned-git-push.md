Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codecommit.branch-protection-policy-denies-a-real-git-push-to-main
Issue-Shape-Id: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Key: codecommit.branch-protection-policy-denies-a-real-git-push-to-main|_git_raw#35|Timeout|return subprocess.run(
Issue-Finder-Service: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Trace-Services: com.amazonaws.codecommit#CodeCommit_20150413
Issue-Commit: a63018a0e66fc054e33c324d4521eaa214dfbc28

# codecommit: the IAM codecommit:References-conditioned git-push authorization path never completes — a branch-protection Deny is neither enforced nor refused, the check exhausts its budget against the announced cloneUrlHttp

> _Note: this issue was identified against the code base at commit `a63018a0e66fc054e33c324d4521eaa214dfbc28`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GitPush

## Description
Cause 1 of 1: CodeCommit branch protection over the real git transport — an IAM Deny on codecommit:GitPush conditioned on the codecommit:References key — is not observable at all on the emulator. The check that exercises it never reaches any allow/deny comparison: it ends with "Check timed out after 60.0s" while still inside its bounded clone/push retry loop against the cloneUrlHttp the emulator announces. Failing check: codecommit.branch-protection-policy-denies-a-real-git-push-to-main.

AWS: recorded/documented behavior only — this path is the git smart-HTTP transport plus IAM policy evaluation, and the Smithy model (com.amazonaws.codecommit#CodeCommit_20150413) models neither; the only modelled surface it touches is RepositoryMetadata.cloneUrlHttp ("The URL to use for cloning the repository over HTTPS") returned by CreateRepository/GetRepository, and GetBranch/GetCommit used to read the effect back. AWS documents the rule at https://docs.aws.amazon.com/codecommit/latest/userguide/how-to-conditional-branch.html: an assumed role holding Allow codecommit:GitPull/codecommit:GitPush on the repository ARN can clone the announced cloneUrlHttp with the `aws codecommit credential-helper` helper (exit 0). With the documented Deny attached — Action codecommit:GitPush, Resource the repository ARN, Condition {StringEqualsIfExists: {"codecommit:References": ["refs/heads/main"]}, Null: {"codecommit:References": "false"}} — `git push origin HEAD:refs/heads/main` is REFUSED by the remote (git exits non-zero, and the refusal is an authorization refusal, not git's staleness refusal: its stderr must not name "fetch first" or "non-fast-forward"), main's tip is unchanged, and the refused commit is not reachable from main. The Deny is per-ref: with the same policy and the same session, `git push origin HEAD:refs/heads/feature` still exits 0 and GetBranch(branchName='feature').branch.commitId equals the pushed commit. The Null guard is required by the docs in any Deny naming GitPush, because receive-pack makes an authorization call carrying no References key. Removing the Deny makes the byte-identical push to main succeed, after which GetBranch('main').branch.commitId is the pushed commit and GetCommit(thatCommit).commit.parents is exactly the tip it was built against.

Emulator: none of that is reached. The check's only output is "Error: Check timed out after 60.0s" — the harness budget expires while the check is still retrying the credential-helper clone/push against the announced cloneUrlHttp, so the emulator returns no allow and no deny verdict for a SigV4/credential-helper principal at all, and the References-conditioned decision is unobservable. Two things are therefore broken on this path: (a) the announced git smart-HTTP endpoint is not usable by an unmodified git client using `aws codecommit credential-helper` (the same unreachable transport that open issues 20261025T040000Z-codecommit-announced-clone-url-is-served-with-an-untrusted-certificate.md and 20261124T051640Z-codecommit-credential-helper-git-transport-the-announced-cloneurlhttp.md record, neither of which carries this check's replay key), and (b) even once reachable, there is no authorization hook that evaluates codecommit:GitPush per pushed reference with the codecommit:References condition key and its Null-guard semantics. Open issue 20261113T173230Z-codecommit-2-net-new-behavioral-causes-mergebranchesbyfastforward-refuses.md describes a related cause, but the suite does not report this check as owned by it — it is still failing and unattributed, so it is filed here; that issue should be closed together with this one.

Why: a client cannot exercise or verify CodeCommit branch protection against the emulator. A git-based workflow neither lands nor is refused — it hangs — so a policy AWS honours as a one-branch Deny is indistinguishable from an unreachable endpoint. A user validating that `main` is protected gets no signal, and CI that asserts "push to main is denied, push to feature succeeds" cannot run at all.

Fix: the listener/transport seam serving CodeCommit git smart-HTTP at the address cloneUrlHttp announces (it must be reachable and authenticable by an unmodified git client driven by the SigV4 credential helper), and the authorization hook invoked on each push that evaluates codecommit:GitPush against the caller's effective policy with the codecommit:References condition key bound per pushed reference — including the receive-pack call that carries no References key, which the Null guard must treat as absent so a Null:false clause keeps the Deny from widening to every branch. A refused push must leave the protected ref's tip and object graph untouched.

Traces: codecommit.branch-protection-policy-denies-a-real-git-push-to-main.

## Evidence
Expected (real AWS), for a role holding Allow codecommit:GitPull+GitPush on the repository ARN:
- `git -c credential.helper='!aws codecommit credential-helper $@' -c credential.UseHttpPath=true clone <repositoryMetadata.cloneUrlHttp>` exits 0.
- Control push to refs/heads/feature exits 0; GetBranch(branchName='feature').branch.commitId == local `git rev-parse HEAD`.
- With the Deny attached (Action codecommit:GitPush, Resource <repoArn>, Condition {StringEqualsIfExists: {codecommit:References: ["refs/heads/main"]}, Null: {codecommit:References: "false"}}), the push to refs/heads/main exits non-zero and its stderr names neither "fetch first" nor "non-fast-forward" (it is an authorization refusal, not git's staleness refusal); GetBranch('main').branch.commitId stays at the last commit that actually landed, and the refused commit id is not reachable from main via GetCommit walking.
- With that same Deny still attached, a second push to refs/heads/feature exits 0 and GetBranch('feature') reports it — the Deny is per-ref, not repository-wide.
- After PutRolePolicy drops the Deny, the byte-identical push to refs/heads/main exits 0, GetBranch('main').branch.commitId equals the pushed commit, and GetCommit(<that commit>).commit.parents == [<tip it was built against>].

Actual (emulator): the check produces no verdict at all — "Error: Check timed out after 60.0s", raised inside the bounded retry helper (`_await` -> `time.sleep(interval_s)`) while retrying the credential-helper clone/push loop against the announced cloneUrlHttp. No allow/deny decision, no refusal status, no refusal message is ever served, and main's tip is never compared. The per-run host, port, repository name, role ARN, session name and commit ids in the check output are environment values and are not part of the requirement.

## Steps to Reproduce
1. cc.create_repository(repositoryName=R); note repositoryMetadata.Arn and repositoryMetadata.cloneUrlHttp.
2. cc.put_file(repositoryName=R, branchName='main', filePath='README.md', fileContent=b'seeded through the API\n', commitMessage='seed') -> seed commitId; cc.create_branch(repositoryName=R, branchName='feature', commitId=seed).
3. iam.create_role(RoleName=ROLE, AssumeRolePolicyDocument allowing sts:AssumeRole to arn:<partition>:iam::<account>:root); iam.put_role_policy(RoleName=ROLE, PolicyName='codecommit-branch-protection', PolicyDocument = Allow codecommit:GitPull+GitPush on <repoArn>).
4. sts.assume_role(RoleArn=<roleArn>, RoleSessionName=...); export the returned AccessKeyId/SecretAccessKey/SessionToken into the git environment.
5. `git -c credential.helper='!aws codecommit credential-helper $@' -c credential.UseHttpPath=true clone --quiet <cloneUrlHttp> ./clone` -> expect exit 0.
6. Commit a file on 'feature' and `git -C ./clone ... push origin HEAD:refs/heads/feature` -> expect exit 0 and GetBranch('feature').branch.commitId == local HEAD.
7. iam.put_role_policy with the Allow plus the Deny: {Effect: Deny, Action: ["codecommit:GitPush"], Resource: <repoArn>, Condition: {StringEqualsIfExists: {"codecommit:References": ["refs/heads/main"]}, Null: {"codecommit:References": "false"}}}.
8. Commit a fresh file on 'main' and push HEAD:refs/heads/main -> expect a non-zero exit whose stderr is an authorization refusal (not "fetch first"/"non-fast-forward"); GetBranch('main') unchanged and the refused commit unreachable from main.
9. With the Deny still attached, push another commit to refs/heads/feature -> expect exit 0.
10. Drop the Deny (put_role_policy with the Allow only) and push the identical main commit again -> expect exit 0, GetBranch('main') == that commit, GetCommit(that commit).commit.parents == [previous tip].
11. Re-replay check codecommit.branch-protection-policy-denies-a-real-git-push-to-main.
