Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-get-package-version-asset-name-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-get-package-version-asset-name-length-bounds codeartifact-list-repositories-in-domain-administrator-account-length-bound codeartifact-package-group-tag-key-length codeartifact-repository-name-length-ceiling codeartifact-update-package-group-field-bounds
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|GetPackageVersionAsset|4xx->4xx|$.message
Issue-Key: codeartifact|ListRepositoriesInDomain|4xx->4xx|$.message
Issue-Key: codeartifact|CreatePackageGroup|4xx->4xx|$.message
Issue-Key: codeartifact|CreateRepository|4xx->4xx|$.message
Issue-Key: codeartifact|UpdatePackageGroup|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 87a9931d93a267d03bf77820a6071c6e66e3db1c

# codeartifact ValidationException clause order is inverted on create, list, update and asset reads

> _Note: this issue was identified against the code base at commit `87a9931d93a267d03bf77820a6071c6e66e3db1c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPackageVersionAsset

## Description
When a single request member violates BOTH its @length and its @pattern constraint, CodeArtifact answers 400 ValidationException with a multi-clause message, and the emulator emits the two clauses in the REVERSE of AWS's order. Status (400), error type (ValidationException) and the clause texts themselves all match; only the order of the two clauses inside $.message diverges. Across every step in this corpus the emulator's order is exactly the inverse of the recording's, in both directions: where AWS puts the length clause first the emulator puts the pattern clause first, and where AWS puts the pattern clause first the emulator puts the length clause first. FIVE net-new causes, one per operation/fixture below; they are the same defect reached through five different operation inputs, and EACH has to be re-replayed before this issue can close.

Shared rule (applies to every cause): AWS: the validation envelope is 'N validation errors detected: ' followed by one clause per failed constraint, clauses joined by '; '. Each clause's FIXED text is "Value '<value>' at '<member>' failed to satisfy constraint: " plus the constraint phrase - "Member must have length greater than or equal to <min>", "Member must have length less than or equal to <max>", or "Member must satisfy regular expression pattern: <pattern>". Its VARIABLE parts come from the request (the rejected value, the member path such as 'asset', 'repository', 'administratorAccount', 'tags.1.member.key') and from the model (the bound, and the pattern source WITHOUT the ^...$ anchors the Smithy trait carries). Smithy: ValidationException errorKind=client, httpError 400, required member message. The clause ORDER is part of the required message, and it is NOT a fixed length-before-pattern rule: the recordings show length-first for the min-length violations in causes 1-4 and pattern-first for cause 5. Emulator: identical status and identical clause texts, clauses emitted in the opposite order in all five causes. Hypothesis: the shared validator accumulates violations in trait-evaluation order and renders them without reordering to AWS's reporting order (or renders an accumulator in reverse). Fix: the shared input-constraint validator in the codeartifact crate's centralized request walk (deserialize -> validate -> handle), where the multi-violation message is composed - it must order the clauses the way the service reports them per constraint kind, not in the order the traits happen to be evaluated. This is NOT covered by the two open sibling issues: 20261218T074152Z-codeartifact-read-operations-order-the-validationexception-length-and.md and 20261218T074152Z-codeartifact-delete-operations-order-the-validationexception-length-and.md both own only 'domain' max-length steps on read/delete operations and carry only those replay keys; none of the five steps below is among them. Note for the fixer: those two issues assert AWS always emits length-before-pattern; the recordings replayed here contradict that for max-length 'domain'/'repository' members (the corpus now expects pattern-first there), so a global length-first rule is not the fix.

Cause 1 of 5: GetPackageVersionAsset, member 'asset', empty value.
AWS: Smithy AssetName @length(min 1, max 255), @pattern ^\P{C}+$. For asset='' the body is "2 validation errors detected: Value '' at 'asset' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'asset' failed to satisfy constraint: Member must satisfy regular expression pattern: \P{C}+" - length clause FIRST.
Emulator: the same two clauses with the pattern clause first and the length clause second.
Why: a client that surfaces, logs or asserts on the first reported violation is told the asset name has the wrong character set when AWS tells it the name is empty.
Fix: as the shared rule.
Traces: codeartifact-get-package-version-asset-name-length-bounds#task#6.

Cause 2 of 5: ListRepositoriesInDomain, member 'administratorAccount', an 11-digit value.
AWS: Smithy AccountId @length(min 12, max 12), @pattern ^[0-9]{12}$. Body is '2 validation errors detected: <length-min 12 clause>; <pattern [0-9]{12} clause>' - length clause FIRST.
Emulator: pattern clause first, length clause second.
Why: as cause 1 - the first violation a client reads names the wrong problem (character set rather than account-id length).
Fix: as the shared rule.
Traces: codeartifact-list-repositories-in-domain-administrator-account-length-bound#task#5.

Cause 3 of 5: CreatePackageGroup, member 'tags.1.member.key', empty value.
AWS: Smithy TagKey @length(min 1, max 128), @pattern ^\P{C}+$. Body is '2 validation errors detected: <length-min 1 clause>; <pattern \P{C}+ clause>', with the member path rendered as the indexed list path 'tags.1.member.key' - length clause FIRST.
Emulator: pattern clause first, length clause second (member path itself matches).
Why: as cause 1.
Fix: as the shared rule.
Traces: codeartifact-package-group-tag-key-length#task#5.

Cause 4 of 5: CreateRepository, member 'repository', a 1-character value.
AWS: Smithy RepositoryName @length(min 2, max 100), @pattern ^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$. Body is '2 validation errors detected: <length-min 2 clause>; <pattern clause, reported unanchored as [A-Za-z0-9][A-Za-z0-9._\-]{1,99}>' - length clause FIRST.
Emulator: pattern clause first, length clause second.
Why: as cause 1 - a client creating a repository is told the name has illegal characters when AWS tells it the name is too short.
Fix: as the shared rule.
Traces: codeartifact-repository-name-length-ceiling#task#5.

Cause 5 of 5: UpdatePackageGroup, member 'packageGroup', value '/' (the inverse direction of the same fault).
AWS: recorded behavior only for the clause text - the pattern clause here is the service-specific sentence "Pattern must specify a package format or * to match all package formats." rather than the generic 'Member must satisfy regular expression pattern: ...' the model's PackageGroupPattern @pattern ^[^\p{C}\p{IsWhitespace}]+$ would imply; Smithy supplies only the companion @length(min 2, max 520). The recording's body is "2 validation errors detected: Value '/' at 'packageGroup' failed to satisfy constraint: Pattern must specify a package format or * to match all package formats.; Value '/' at 'packageGroup' failed to satisfy constraint: Member must have length greater than or equal to 2" - pattern clause FIRST here.
Emulator: the same two clauses with the length clause first and the pattern clause second.
Why: as cause 1, and it shows the fix cannot be a blanket length-before-pattern ordering: this operation's recording demands the opposite order, so the validator must reproduce the service's per-constraint reporting order.
Fix: as the shared rule.
Traces: codeartifact-update-package-group-field-bounds#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 1276/1290 steps passed). For all five causes the HTTP status matches on both sides (400) and the x-amzn-errortype matches (ValidationException); only $.message diverges, and only in clause order.

Template form, causes 1-4 (length-min + pattern):
  Expected (AWS recording): "2 validation errors detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>; Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"
  Actual (emulator): the same two clauses with the pattern clause first.
  Fixed text: the envelope 'N validation errors detected: ', the join '; ', "Value '", "' at '", "' failed to satisfy constraint: ", "Member must have length greater than or equal to ", "Member must satisfy regular expression pattern: ". Variable: <value> and <member> from the request, <min>/<pattern> from the model.

Template form, cause 5 (custom pattern message + length-min), order reversed the other way:
  Expected: "2 validation errors detected: Value '<value>' at 'packageGroup' failed to satisfy constraint: Pattern must specify a package format or * to match all package formats.; Value '<value>' at 'packageGroup' failed to satisfy constraint: Member must have length greater than or equal to 2"
  Actual: the same two clauses with the length clause first.

Per-cause divergence keys reported by the replay:
- service=codeartifact|GetPackageVersionAsset|status=400->400|keys=$.message (codeartifact-get-package-version-asset-name-length-bounds#task#6); recorded value '' at 'asset'
- service=codeartifact|ListRepositoriesInDomain|status=400->400|keys=$.message (codeartifact-list-repositories-in-domain-administrator-account-length-bound#task#5); recorded value '12345678901' at 'administratorAccount'
- service=codeartifact|CreatePackageGroup|status=400->400|keys=$.message (codeartifact-package-group-tag-key-length#task#5); recorded value '' at 'tags.1.member.key'
- service=codeartifact|CreateRepository|status=400->400|keys=$.message (codeartifact-repository-name-length-ceiling#task#5); recorded value 'Z' at 'repository'
- service=codeartifact|UpdatePackageGroup|status=400->400|keys=$.message (codeartifact-update-package-group-field-bounds#task#3); recorded value '/' at 'packageGroup'

(The quoted values above are the inputs one recorded run used; they fill the message template and are not part of it.)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay codeartifact-get-package-version-asset-name-length-bounds step task#6 - call GetPackageVersionAsset with an empty 'asset'. Read $.message of the 400: the pattern clause precedes the length clause; the recording has the length clause first.
3. Cause 2: replay codeartifact-list-repositories-in-domain-administrator-account-length-bound step task#5 - ListRepositoriesInDomain with an 11-digit 'administratorAccount'. Same inversion.
4. Cause 3: replay codeartifact-package-group-tag-key-length step task#5 - CreatePackageGroup with a tag whose key is the empty string. Same inversion on member path 'tags.1.member.key'.
5. Cause 4: replay codeartifact-repository-name-length-ceiling step task#5 - CreateRepository with a 1-character 'repository'. Same inversion.
6. Cause 5: replay codeartifact-update-package-group-field-bounds step task#3 - UpdatePackageGroup with packageGroup='/'. Here the emulator emits the length clause first while the recording emits the 'Pattern must specify a package format or * to match all package formats.' clause first - the inverse direction of the same ordering fault.
7. All five steps must pass before this issue is closed.
