Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__redshift.snapshot-copy-grant-issues-an-encrypt-grant-to-redshift-and-delete-retires-it kms__redshift.snapshot-copy-grant-on-a-disabled-key-rejected
Issue-Key: kms__redshift.snapshot-copy-grant-issues-an-encrypt-grant-to-redshift-and-delete-retires-it|_wait_for#16|AssertionError|raise AssertionError(f"{label}: condition not met in time; last read {result!r}")
Issue-Key: kms__redshift.snapshot-copy-grant-on-a-disabled-key-rejected|_refused#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# redshift: CreateSnapshotCopyGrant places no KMS grant for the Redshift service principal and accepts a disabled key (2 causes)

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSnapshotCopyGrant

## Description
Cause 1 of 2: a snapshot copy grant on a customer managed key produces no grant in KMS.
AWS: recorded behavior only — CreateSnapshotCopyGrant makes the copy grant visible in DescribeSnapshotCopyGrants and, on the key itself, a KMS grant whose GranteePrincipal and RetiringPrincipal are the regional Redshift service principal redshift.<region>.amazonaws.com with the Encrypt operation; deleting the copy grant retires that KMS grant, after which the key carries no grants.
Emulator: kms:ListGrants on the key returns [] and never shows a grant for redshift.<region>.amazonaws.com within the window (harness: "KMS grant for Redshift on the key: condition not met in time; last read []").
Why: the copy grant exists only as a Redshift-side record; a client auditing or revoking the key's grants, or relying on the grant to let cross-region snapshot copy decrypt, sees nothing, and the retire-on-delete behavior cannot be observed.
Fix: the CreateSnapshotCopyGrant handler's grant issuance (and its retirement in DeleteSnapshotCopyGrant).
Traces: kms__redshift.snapshot-copy-grant-issues-an-encrypt-grant-to-redshift-and-delete-retires-it

Cause 2 of 2: CreateSnapshotCopyGrant accepts a disabled key.
AWS: recorded behavior only — with the named key in state Disabled the call is refused with HTTP 400, Error.Code "InvalidParameterValue" and the message "Unable to create snapshot copy grant. The key '<key arn>' is inaccessible." — the fixed text is "Unable to create snapshot copy grant. The key '" ... "' is inaccessible." with the key ARN taken from the request — and neither a copy grant nor a KMS grant is left behind. Once the key is enabled the identical request is accepted.
Emulator: HTTP 200 with the SnapshotCopyGrant echoed back (name, KmsKeyId, tags).
Why: a client believes cross-region copy is configured on a key that cannot be used, and the failure only appears at copy time.
Fix: the CreateSnapshotCopyGrant handler's key-state validation.
Traces: kms__redshift.snapshot-copy-grant-on-a-disabled-key-rejected

## Evidence
Cause 1 expected a kms:ListGrants entry (GranteePrincipal, RetiringPrincipal) = ('redshift.<region>.amazonaws.com','redshift.<region>.amazonaws.com') with Operations ['Encrypt'], retired when the copy grant is deleted; actual ListGrants -> [].
Cause 2 expected ('InvalidParameterValue', "Unable to create snapshot copy grant. The key '<key arn>' is inaccessible."); actual 200 {'SnapshotCopyGrant': {'SnapshotCopyGrantName': 'sim2real-xsvc-scgoff-...', 'KmsKeyId': 'arn:aws:kms:...:key/c7159993-...', 'Tags': [...]}} — harness: "the call was expected to be refused but returned ...".

## Steps to Reproduce
1. kms:CreateKey and confirm kms:ListGrants is empty.
2. redshift:CreateSnapshotCopyGrant with KmsKeyId = that key ARN; poll kms:ListGrants — no grant for redshift.<region>.amazonaws.com ever appears.
3. kms:DisableKey on a second key, then redshift:CreateSnapshotCopyGrant naming it — 200 instead of 400 InvalidParameterValue 'Unable to create snapshot copy grant. The key '<arn>' is inaccessible.'
