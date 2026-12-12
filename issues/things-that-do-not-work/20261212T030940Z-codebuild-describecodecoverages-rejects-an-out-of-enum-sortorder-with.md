Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild.code-coverage-sort-order-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Key: codebuild.code-coverage-sort-order-outside-enum-rejected|run#31|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Commit: 8dfb5e7f54a1f5651900f186a0154384b031db30

# DescribeCodeCoverages rejects an out-of-enum sortOrder with emulator-authored text instead of AWS's enum validation message

> _Note: this issue was identified against the code base at commit `8dfb5e7f54a1f5651900f186a0154384b031db30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCodeCoverages

## Description
Cause 1 of 1: the sortOrder enum refusal of DescribeCodeCoverages carries an emulator-authored message. Failing check: codebuild.code-coverage-sort-order-outside-enum-rejected.

AWS: Smithy: DescribeCodeCoverages.sortOrder targets com.amazonaws.codebuild#SortOrderType, an enum whose only values are ASCENDING and DESCENDING; the operation's single modeled error is InvalidInputException (client, HTTP 400, "The input value that was provided is not valid."). A value outside that set is refused by AWS's front-end input validation, which answers HTTP 400 / InvalidInputException with the standard validation sentence: fixed text `N validation error detected: Value '<value>' at '<memberName>' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]`. Its fixed parts are `validation error detected: Value `, ` at `, ` failed to satisfy constraint: Member must satisfy enum value set: ` and the bracketed set as the service declares it (`[DESCENDING, ASCENDING]`); its variable parts are the error count (1 here, one offending member), the rejected value taken verbatim from the request, and the input member path (`sortOrder`). Recorded behavior confirms this wording for sortOrder=UPWARD.

Emulator: the call is refused with the right code and status but the message `Invalid sort order specified` — a string that names neither the offending value, nor the member it came from, nor the accepted enum set. Replay output: `sortOrder UPWARD was refused as ('InvalidInputException', 'Invalid sort order specified')`. The preceding ASCENDING and DESCENDING reads of the same report returned correctly ordered coverage, so only the out-of-enum refusal path diverges.

Why: clients and SDK test suites match on the validation sentence to learn WHICH member and WHICH value were rejected and what the legal set is. Against the emulator a caller passing a bad sortOrder (a typo, a value from a newer API revision, a user-supplied sort direction) gets a message that cannot be parsed back to the member or the value, so error surfacing, retries that correct the field, and any assertion on AWS's documented validation text fail — while the operation looks correctly rejected by code alone.

Fix: the input validation for DescribeCodeCoverages in the codebuild service crate — the enum check for sortOrder should emit the service's shared validation-error message builder (value, member path, declared enum value set) rather than a hand-written literal. If no such shared builder exists, it belongs there, since every enum member of this service owes the same sentence.

Traces: codebuild.code-coverage-sort-order-outside-enum-rejected (assertion at check_codebuild_code_coverage_sort_order_outside_enum_rejected.py line 231).

## Evidence
Request: DescribeCodeCoverages(reportArn=<report of a CODE_COVERAGE report group>, sortBy="LINE_COVERAGE_PERCENTAGE", sortOrder="UPWARD").

Expected (AWS): HTTP 400, Error.Code=InvalidInputException, Error.Message="1 validation error detected: Value 'UPWARD' at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]" (the value 'UPWARD' and the member 'sortOrder' come from the request; the bracketed set and the surrounding sentence are fixed text).

Actual (emulator): HTTP 400, Error.Code=InvalidInputException, Error.Message="Invalid sort order specified".

AssertionError from the replay: `sortOrder UPWARD was refused as ('InvalidInputException', 'Invalid sort order specified')`.

The same check's earlier steps passed: sortOrder=ASCENDING returned [("src/barely.py", 25.0), ("src/mostly.py", 75.0)] and DESCENDING the reverse, so the defect is confined to the enum-validation message.

## Steps to Reproduce
1. CreateReportGroup(name=<n>, type=CODE_COVERAGE, exportConfig={exportConfigType: NO_EXPORT}).
2. Create an IAM role assumable by codebuild.amazonaws.com and grant it codebuild:CreateReport/UpdateReport/BatchPutCodeCoverages on the report group ARN.
3. CreateProject(name=<n>, source={type: NO_SOURCE, buildspec: <buildspec that writes a CLOVERXML report with two files and declares reports:{<group arn>:{files:[clover.xml], base-directory: cov, file-format: CLOVERXML}}>}, artifacts={type: NO_ARTIFACTS}, environment={LINUX_CONTAINER, BUILD_GENERAL1_SMALL, aws/codebuild/amazonlinux2-x86_64-standard:5.0}).
4. StartBuild(projectName=<n>); wait for buildComplete and take the single ARN from build.reportArns; wait until the report leaves GENERATING.
5. Call DescribeCodeCoverages(reportArn=<that ARN>, sortBy="LINE_COVERAGE_PERCENTAGE", sortOrder="UPWARD") and read Error.Code and Error.Message from the refusal.
Observed: InvalidInputException / "Invalid sort order specified" instead of AWS's "1 validation error detected: Value 'UPWARD' at 'sortOrder' failed to satisfy constraint: Member must satisfy enum value set: [DESCENDING, ASCENDING]".
