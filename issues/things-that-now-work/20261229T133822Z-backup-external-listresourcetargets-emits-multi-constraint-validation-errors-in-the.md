Issue-Source: trace-sweep-divergence
Issue-Trace: backup-external-list-resource-targets-provider-arn-length
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: backup-external-list-resource-targets-provider-arn-length
Issue-Shape-Id: com.amazonaws.backupexternal#BackupExternal
Issue-Key: backup-external|ListResourceTargets|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.backupexternal#BackupExternal
Issue-Trace-Services: com.amazonaws.backupexternal#BackupExternal
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# ListResourceTargets emits multi-constraint validation errors in the wrong order

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResourceTargets

## Description
Cause 1 of 1: when a single ListResourceTargets input member violates BOTH of its modeled constraints at once, the emulator orders the clauses of the aggregated ValidationException message differently from AWS. (fixture backup-external-list-resource-targets-provider-arn-length, step task#3)

AWS: Smithy (services/service-com-amazonaws-backupexternal-backupexternal) models ListResourceTargetsInput.ResourceProviderArn as an httpQuery-bound member with @length(max: 256) AND @pattern("^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$"), and binds ValidationException (httpError 400). A value that is both over-long and pattern-non-conforming trips both constraints, and AWS reports them as ONE 400 ValidationException whose message aggregates every violated constraint. The message template is fixed text plus values drawn from the request and the model: the count prefix "<n> validation errors detected: ", then one clause per violated constraint of the form "Value at '<memberName>' failed to satisfy constraint: <constraint phrase>", the clauses joined by "; ". The constraint phrases themselves are fixed text with the model's limit substituted: "Member must have length less than or equal to <maxLength>" and "Member must satisfy regular expression pattern: <pattern>". The variable parts are the member name (the input member that failed), the count, the max length and the pattern (both from the model). The ORDER of the clauses is also part of the template, not a per-run value: AWS emits the length constraint before the pattern constraint for the same member. The recorded response shows exactly that: status 400 with message "2 validation errors detected: Value at 'resourceProviderArn' failed to satisfy constraint: Member must have length less than or equal to 256; Value at 'resourceProviderArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}".

Emulator: returns the right status (400), the right error shape, the right clause count ("2 validation errors detected: ") and the right two clauses, but emits them in the reverse order — pattern first, then length: "2 validation errors detected: Value at 'resourceProviderArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}; Value at 'resourceProviderArn' failed to satisfy constraint: Member must have length less than or equal to 256". Replay reports the sole diverging key as $.message (value_mismatch) with expected_status == actual_status == 400.

Why: the error message is part of the contract, so a client that relies on AWS's wording gets the wrong answer. Clients and SDK-level test suites routinely surface or match only the FIRST clause of an aggregated validation message to tell the user what to fix; against AWS they are told the ARN is too long, against the emulator they are told it fails the ARN pattern. Any assertion, log scrape or snapshot test over the full message string also fails, even though the status and error type are correct — which makes this the kind of divergence that only shows up once a real request hits AWS.

Fix: the input-validation layer for ListResourceTargets — specifically the constraint-evaluation order used when building the aggregated ValidationException message for a single member. The validator must evaluate/emit a member's constraints in AWS's order (length before pattern) rather than in whatever order the generated checks happen to run, and the ordering must be stable for any member carrying both @length and @pattern, not special-cased to resourceProviderArn.

Note: two open backup-external issues exist (GetResourceProvider accepts a malformed resource-provider ARN and answers 404 instead of 400 ValidationException; StartResourceProviderSync answers 404 ResourceNotFoundException for a pattern-fitting resource-provider ARN). Neither covers this: both are about the WRONG status/error being chosen for an ARN, whereas here the status and error type are already correct and only the ordering of the aggregated message's clauses diverges.

## Evidence
Fixture backup-external-list-resource-targets-provider-arn-length, step task#3, operation ListResourceTargets (GET /resources/targets?resourceProviderArn=...).

Expected (recorded AWS), HTTP 400:
  $.message = "2 validation errors detected: Value at 'resourceProviderArn' failed to satisfy constraint: Member must have length less than or equal to 256; Value at 'resourceProviderArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}"

Actual (emulator), HTTP 400:
  $.message = "2 validation errors detected: Value at 'resourceProviderArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}; Value at 'resourceProviderArn' failed to satisfy constraint: Member must have length less than or equal to 256"

Replay verdict: mismatch, divergence_key service=backup-external|ListResourceTargets|status=400->400|keys=$.message. Status (400) and error shape match; only the clause order inside the aggregated message differs.

Model evidence: Smithy ListResourceTargetsInput.ResourceProviderArn -> @length(max: 256) and @pattern("^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$"), httpQuery "resourceProviderArn"; ListResourceTargets errors include ValidationException (httpError 400).

Fixed vs variable text: fixed = "validation errors detected: ", "Value at '", "' failed to satisfy constraint: ", "Member must have length less than or equal to ", "Member must satisfy regular expression pattern: ", the "; " join, and the length-before-pattern ordering. Variable = the clause count (2), the member name (resourceProviderArn, from the request binding), the max length (256, from the model) and the pattern (from the model).

## Steps to Reproduce
1. Boot the emulator from this checkout and confirm the backup-external data listener answers.
2. Call ListResourceTargets (GET /resources/targets) with a resourceProviderArn query value that violates BOTH modeled constraints at once: longer than 256 characters AND not matching ^arn:aws[a-z0-9-]{0,30}:backup-external:[a-z0-9-]{1,30}:[0-9]{12}:resource-provider:[a-z0-9-]{1,30}/[a-z0-9]{1,36}$ (for example a long run of characters that is not an ARN at all).
3. Observe the 400 ValidationException body. The emulator's $.message lists the regular-expression-pattern clause first and the length clause second.
4. AWS lists the length clause first and the pattern clause second for the same member, with the same "2 validation errors detected: " prefix.
5. Equivalently: replay fixture backup-external-list-resource-targets-provider-arn-length step task#3 — it reports a mismatch on $.message only, with both sides at status 400.
