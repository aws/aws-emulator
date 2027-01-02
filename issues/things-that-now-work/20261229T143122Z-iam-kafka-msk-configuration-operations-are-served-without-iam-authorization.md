Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kafka.describe-configuration-granted-on-one-arn-denied-on-its-sibling iam__kafka.explicit-deny-on-delete-configuration-overrides-allow-and-keeps-it iam__kafka.update-configuration-without-the-action-denied-and-revision-unchanged
Issue-Key: iam__kafka.describe-configuration-granted-on-one-arn-denied-on-its-sibling|_refused#13|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: iam__kafka.explicit-deny-on-delete-configuration-overrides-allow-and-keeps-it|_refused#16|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Key: iam__kafka.update-configuration-without-the-action-denied-and-revision-unchanged|_refused#17|AssertionError|raise AssertionError(f"expected a refusal, the call returned {answer!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kafka#Kafka
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# MSK configuration operations are served without IAM authorization

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfiguration, UpdateConfiguration, DeleteConfiguration

## Description
Cause 1 of 1: kafka:DescribeConfiguration, kafka:UpdateConfiguration and kafka:DeleteConfiguration never consult the caller's identity policies — a grant scoped to one configuration ARN serves its sibling, an explicit Deny does not stop a delete, and a caller without the action can still update.

AWS: recorded behavior only — IAM authorization is not expressed in the Smithy model. Each of these actions is authorized against the configuration ARN (arn:aws:kafka:<region>:<account>:configuration/<name>/<uuid>-<revision>) per https://docs.aws.amazon.com/msk/latest/developerguide/security-iam.html. A request outside the Allow is refused with AccessDeniedException naming the caller, the action and the configuration ARN from the request; an explicit Deny refuses with the '... with an explicit deny in an identity-based policy' clause and leaves the configuration in place; a refused UpdateConfiguration leaves LatestRevision unchanged.

Emulator: all three calls answer 200 — DescribeConfiguration returns the sibling configuration, DeleteConfiguration moves it to State DELETING, and UpdateConfiguration bumps LatestRevision to 2.

Why: resource-scoped grants and protective Denies over MSK configurations have no effect; a caller with any MSK access can read, mutate and destroy every configuration in the account.

Fix: the authorization step shared by the MSK configuration handlers, before the configuration is read or mutated.

Traces: iam__kafka.describe-configuration-granted-on-one-arn-denied-on-its-sibling, iam__kafka.explicit-deny-on-delete-configuration-overrides-allow-and-keeps-it, iam__kafka.update-configuration-without-the-action-denied-and-revision-unchanged.

## Evidence
"expected a refusal, the call returned {... 'Arn': 'arn:aws:kafka:<region>:<account>:configuration/<sibling>/<uuid>-2', 'State': 'ACTIVE'}" (Describe); "... 'State': 'DELETING'" (Delete under an explicit Deny); "... 'LatestRevision': {'Revision': 2}" (Update without the action).

## Steps to Reproduce
1. Create two MSK configurations; grant a role kafka:DescribeConfiguration on only the first ARN.
2. As that role, DescribeConfiguration on the second — it is served.
3. Repeat with an explicit Deny on DeleteConfiguration and with an UpdateConfiguration the role's policy does not allow.
