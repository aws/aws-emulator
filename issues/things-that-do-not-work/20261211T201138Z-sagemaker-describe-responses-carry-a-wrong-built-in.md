Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-training-job-hyperparameter-numeric-precision-preserved
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-training-job-hyperparameter-numeric-precision-preserved user-profile-update-execution-role
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.AlgorithmSpecification.MetricDefinitions[*]
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.AlgorithmSpecification.MetricDefinitions[*].Regex
Issue-Key: sagemaker|DescribeUserProfile|2xx->2xx|$.UserSettings.ExecutionRole
Issue-Related: 20261210T034307Z-sagemaker-update-operations-are-accepted-but-never-change.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 7e67b7ac2fa5b6f453c5fb5adb482c63b01b4263

# SageMaker describe responses carry a wrong built-in metric-definition catalog and omit user-profile members

> _Note: this issue was identified against the code base at commit `7e67b7ac2fa5b6f453c5fb5adb482c63b01b4263`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrainingJob

## Description
2 net-new causes under the `sagemaker` service heading: a 200 describe response whose nested list does not match the catalog AWS publishes, and a 200 describe response that omits modeled members.

Cause 1 of 2 — DescribeTrainingJob returns a different AlgorithmSpecification.MetricDefinitions catalog for the built-in training image (fixture sagemaker-training-job-hyperparameter-numeric-precision-preserved, step task#4).
AWS:      Smithy: DescribeTrainingJob returns AlgorithmSpecification, whose MetricDefinitions is a list of MetricDefinition{Name, Regex}. The contents and ORDER of that list for a built-in algorithm image are recorded behavior only: SageMaker echoes the metric definitions it publishes for the image, so the recorded response carries a fixed sequence of {Name, Regex} pairs — including a 'test:roc_auc_score' entry, 'validation:multiclass_log_loss' at its published position, and the train-throughput entry with the regex form '#throughput_metric: host=\\S+, train throughput=(\\S+) records/second'.
Emulator: a list of the same general shape but different membership, ordering and regex wording — the expected entry at index 20 ('test:recall') is a 'validation:macro_f_beta' entry, index 33 ('validation:multiclass_log_loss') is a 'validation:mse' entry, the throughput entry's Regex is '#throughput_metric: host=\\S+, train throughput <records/second>=(\\S+)' instead of the published '... train throughput=(\\S+) records/second', entries the recording does not have appear at indices 35 and 37, and the expected 'test:roc_auc_score' entry at index 38 is absent (the list is short by one).
Why:      a client reads MetricDefinitions to know which metric names and regexes the job will emit; wrong names, wrong order and a wrong capture regex mean metric-scraping, tuning-objective selection and dashboards all key off metrics that are never produced, and an index-addressed read returns the wrong definition.
Fix:      the seeded per-image metric-definition catalog the sagemaker training-job state/handler copies into AlgorithmSpecification on describe — its entries, their published order, and the regex text of each must come from the image's published catalog rather than be locally composed.
Traces:   sagemaker-training-job-hyperparameter-numeric-precision-preserved#task#4.

Cause 2 of 2 — DescribeUserProfile omits HomeEfsFileSystemUid and UserSettings.ExecutionRole (fixture user-profile-update-execution-role, steps task#14 and task#16).
AWS:      Smithy: DescribeUserProfile output models HomeEfsFileSystemUid (target EfsUid, @length 0..10, @pattern ^\d+$) and UserSettings; UserSettings.ExecutionRole is the execution-role ARN in effect for the profile (RoleArn, @pattern ^arn:aws[a-z\-]*:iam::\d{12}:role/?...). The recorded response carries a HomeEfsFileSystemUid value and UserSettings.ExecutionRole equal to the role ARN the profile was last updated to.
Emulator: both members absent from the 200 body — HomeEfsFileSystemUid is null and UserSettings carries no ExecutionRole.
Why:      a client that reads back a user profile to confirm which execution role Studio will assume, or to mount/inspect the profile's EFS home directory by uid, gets nothing to read; a typed SDK sees null for members AWS always populates for a created profile, and role-change verification is impossible.
Fix:      the DescribeUserProfile serializer/state in the sagemaker service — the stored profile must retain the execution role supplied at create/update and expose it under UserSettings, and the profile's EFS uid must be assigned at create time and serialized.
Traces:   user-profile-update-execution-role#task#14, user-profile-update-execution-role#task#16.

Related open issues (neither covers these clusters; the replay reports both clusters as neither already filed nor owned): 20261210T034307Z-sagemaker-job-and-image-describes-omit-modeled-members.md and 20261210T034307Z-sagemaker-update-operations-are-accepted-but-never-change.md.

## Evidence
Cause 1 — sagemaker-training-job-hyperparameter-numeric-precision-preserved#task#4, DescribeTrainingJob (both sides 200): $.AlgorithmSpecification.MetricDefinitions[20] missing (expected {'Name': 'test:recall', 'Regex': '#quality_metric: host=\\S+, test recall <score>=(\\S+)'}, got the 'validation:macro_f_beta' entry); [33] missing (expected {'Name': 'validation:multiclass_log_loss', ...}, got the 'validation:mse' entry); [34].Regex value_mismatch (expected '#throughput_metric: host=\\S+, train throughput=(\\S+) records/second', got '#throughput_metric: host=\\S+, train throughput <records/second>=(\\S+)'); [38] missing (expected {'Name': 'test:roc_auc_score', ...}, got None); [35] and [37] extra.
Cause 2 — user-profile-update-execution-role#task#14 (and #task#16), DescribeUserProfile (both sides 200): $.HomeEfsFileSystemUid missing (expected a shaped value, got None); $.UserSettings.ExecutionRole missing (expected the IAM role ARN the profile was updated to, got None).

## Steps to Reproduce
Cause 1:
1. CreateTrainingJob using a built-in algorithm training image (the fixture's hyperparameter job).
2. DescribeTrainingJob(TrainingJobName=<name>) — expect AlgorithmSpecification.MetricDefinitions to be the image's published catalog, in published order, including a 'test:roc_auc_score' entry and the train-throughput regex '#throughput_metric: host=\\S+, train throughput=(\\S+) records/second'. Observed: entries differ at indices 20/33/35/37, the throughput regex is reworded, and the 'test:roc_auc_score' entry is missing.

Cause 2:
1. CreateDomain, then CreateUserProfile with UserSettings.ExecutionRole=<role-a ARN>.
2. UpdateUserProfile with UserSettings.ExecutionRole=<role-b ARN>.
3. DescribeUserProfile(DomainId=<id>, UserProfileName=<name>) — expect HTTP 200 with HomeEfsFileSystemUid set and UserSettings.ExecutionRole=<role-b ARN>. Observed: both members absent from the body.
