Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected
Issue-Shape-Id: com.amazonaws.secretsmanager#secretsmanager
Issue-Key: secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected|run#26|AssertionError|assert status == "ok", (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 53bc8966890619ed21ee13c131ce0bfbda36eebb

# secretsmanager: GetSecretValue authorizes decryption against the secret's current KmsKeyId, so after UpdateSecret changes the key an existing version and AWSPREVIOUS become unreadable to a previous-key reader

> _Note: this issue was identified against the code base at commit `53bc8966890619ed21ee13c131ce0bfbda36eebb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSecretValue

## Description
Cause 1 of 1: GetSecretValue decides KMS access from the secret's CURRENT KmsKeyId rather than from the key the requested VERSION was encrypted under, so re-pointing a secret at a new key instantly revokes every existing reader — including for versions that predate the change and for the AWSPREVIOUS stage.

Related open issue: 20261229T160451Z-kms-secretsmanager-secretsmanager-after-updatesecret-changes-kmskeyid-getsecretvalue-denies-an.md describes the same authorization path from the kms__secretsmanager check; this check (secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected) is NOT marked owned by it and is filed here. The two can very likely be closed by one fix to the same code path.

AWS: recorded behavior only for the key-to-version binding (Smithy: GetSecretValue input SecretId/VersionId/VersionStage; modeled errors DecryptionFailure, InternalServiceError, InvalidParameterException, InvalidRequestException, ResourceNotFoundException — no AccessDeniedException is modeled on the operation, the refusal is the authorization layer's). AWS documents changing a secret's encryption key as non-destructive for versions already written (https://docs.aws.amazon.com/secretsmanager/latest/userguide/manage_update-encryption-key.html): each version stays wrapped with the key it was created under. A principal whose policy allows secretsmanager:GetSecretValue on the secret and kms:Decrypt on the FIRST key only therefore (a) keeps reading the version that existed at the time of the key change, both as AWSCURRENT before the change and after UpdateSecret(KmsKeyId=second key) re-points the secret, and (b) keeps reading that version under VersionStage=AWSPREVIOUS once it has been demoted. Only a version written AFTER the change (a new AWSCURRENT from PutSecretValue, wrapped with the second key alone) is refused, and that refusal is HTTP 400 with Error.Code "AccessDeniedException" and the message "Access to KMS is not allowed" — that sentence is fixed text, it carries no values from the request or state.

Emulator: immediately after UpdateSecret(SecretId=arn, KmsKeyId=second_key) — with no new version written and AWSCURRENT still the original version id — the previous-key reader's GetSecretValue(SecretId=arn) is refused with ('AccessDeniedException', 'Access to KMS is not allowed'). The refusal is correct in status/code/message but is raised for the WRONG version: it lands on a version created and wrapped under the first key, which the reader is entitled to. By the same rule the later GetSecretValue(SecretId=arn, VersionStage="AWSPREVIOUS") for that same old-key version is unreadable too, so the check never reaches its AWSPREVIOUS assertions.

Why: a client that rotates a secret's encryption key — the documented, supported operation — loses every consumer at the instant of the change instead of only for versions written afterwards. The documented migration path (readers keep serving the old version, then fall back to AWSPREVIOUS while they are granted the new key) does not work against the emulator: an application following AWS's guidance sees a hard AccessDeniedException where AWS returns the secret, and has no stage it can read.

Fix: GetSecretValue's authorization/decryption path must resolve the KMS key from the version record being returned (the key recorded when that version was written by CreateSecret/PutSecretValue/rotation) instead of from the secret's current KmsKeyId; UpdateSecret must record the new key as the key for FUTURE versions only and must not rewrite the key stored on existing versions. The same resolution must apply when the version is selected by VersionStage (AWSCURRENT and AWSPREVIOUS) and by explicit VersionId.

Traces: secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected

## Evidence
Check secretsmanager.old-key-reader-refused-the-version-written-after-a-key-change-rejected, mismatch.

Expected (AWS): after UpdateSecret(SecretId=arn, KmsKeyId=second_key) and DescribeSecret reporting second_key, the reader restricted to kms:Decrypt on first_key still gets HTTP 200 from GetSecretValue(SecretId=arn) with VersionId == the version CreateSecret minted and SecretString == the value written under the first key; the AccessDeniedException / "Access to KMS is not allowed" refusal is due only for the version PutSecretValue writes afterwards, and GetSecretValue(SecretId=arn, VersionStage="AWSPREVIOUS") still returns that old-key version with "AWSPREVIOUS" in VersionStages.

Actual (emulator): that read is refused. Harness assertion:
  AssertionError: the version that existed at the key change must stay readable with the first key, got ('AccessDeniedException', 'Access to KMS is not allowed')
(check_secretsmanager_old_key_reader_refused_the_version_written_after_a_key_change_rejected.py line 195). Error.Code 'AccessDeniedException' and the message 'Access to KMS is not allowed' are AWS's correct refusal text for an old-key reader of a NEW-key version — the defect is that the emulator applies it to the pre-change version (and, by the same key lookup, to AWSPREVIOUS), not that the wording diverges.

## Steps to Reproduce
1. kms:CreateKey twice -> first_key, second_key (ARNs).
2. secretsmanager:CreateSecret(Name=<n>, SecretString="written-under-the-first-key", KmsKeyId=first_key); keep ARN and the returned VersionId (v1).
3. iam:CreateRole assumable by the account root; iam:PutRolePolicy allowing secretsmanager:GetSecretValue on the secret ARN and kms:Decrypt on first_key ONLY. sts:AssumeRole it.
4. As that role, GetSecretValue(SecretId=arn) -> 200, VersionId v1, SecretString "written-under-the-first-key".
5. secretsmanager:UpdateSecret(SecretId=arn, KmsKeyId=second_key); DescribeSecret reports second_key. Write NO new version.
6. As the role, GetSecretValue(SecretId=arn) again -> emulator returns HTTP 400 AccessDeniedException "Access to KMS is not allowed"; AWS returns 200 with v1 unchanged.
7. (Blocked by step 6 in the emulator) PutSecretValue(SecretId=arn, SecretString="written-under-the-second-key") -> new version v2 becomes AWSCURRENT; as the role, GetSecretValue(SecretId=arn) must now be the AccessDeniedException "Access to KMS is not allowed", while GetSecretValue(SecretId=arn, VersionStage="AWSPREVIOUS") must still return v1 / "written-under-the-first-key" with "AWSPREVIOUS" in VersionStages.
