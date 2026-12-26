Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-copy-package-versions-domain-length-bound
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-copy-package-versions-domain-length-bound codeartifact-dispose-versions-domain-length-edges codeartifact-put-domain-policy-above-max codeartifact-put-package-origin-configuration-domain-length-bound codeartifact-repository-policy-domain-length-edge codeartifact-update-package-group-origin-domain-and-owner-length-edges codeartifact-update-repository-domain-and-owner-length-bounds codeartifact-version-status-update-domain-length-bound
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|CopyPackageVersions|4xx->4xx|$.message
Issue-Key: codeartifact|DisposePackageVersions|4xx->4xx|$.message
Issue-Key: codeartifact|PutDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|PutPackageOriginConfiguration|4xx->4xx|$.message
Issue-Key: codeartifact|PutRepositoryPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|UpdatePackageGroupOriginConfiguration|4xx->4xx|$.message
Issue-Key: codeartifact|UpdateRepository|4xx->4xx|$.message
Issue-Key: codeartifact|UpdatePackageVersionsStatus|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 7b231beae2b2e9c98f493f19d8a4a070e475f6c2

# codeartifact mutating package and policy operations report the domain max-length ValidationException clause after the pattern clause

> _Note: this issue was identified against the code base at commit `7b231beae2b2e9c98f493f19d8a4a070e475f6c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyPackageVersions

## Description
When ONE request member violates BOTH its @length(max) bound and its @pattern constraint, CodeArtifact answers 400 ValidationException with a two-clause message in which the LENGTH clause comes first and the PATTERN clause second. The emulator emits exactly the same status (400), the same error type (ValidationException) and the same two clause texts, but in the REVERSE order: pattern clause first, length clause second. This bundle carries EIGHT net-new causes, one per operation/fixture below, all on write-side (copy, dispose, put-policy, put-config, update) operations. They are the same defect reached through eight different operation inputs, and EACH one has to be re-replayed before this issue can close.

Shared rule (applies to every cause):
AWS: the message envelope is 'N validation errors detected: ' followed by one clause per failed constraint, clauses joined by '; '. Each clause's FIXED text is "Value '<value>' at '<member>' failed to satisfy constraint: " plus the constraint phrase - "Member must have length less than or equal to <max>" or "Member must satisfy regular expression pattern: <pattern>". Its VARIABLE parts come from the request (the rejected value and the member path, here 'domain') and from the model (the bound <max> and the pattern source rendered WITHOUT the ^...$ anchors the Smithy trait carries). For an over-long 'domain' both constraints fail, and the recordings in this corpus put the length clause FIRST for every one of the eight steps below. Smithy: com.amazonaws.codeartifact#DomainName @length(min 2, max 50) @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException errorKind=client, httpError 400, required member message. The clause ORDER is part of that required message.
Emulator: identical status, identical error type, identical clause texts, clauses emitted in the opposite order in all eight causes.
Why: a client that surfaces, logs or asserts on the FIRST reported violation is told the domain name uses illegal characters when AWS tells it the name is too long. Because these are mutating calls, retry/remediation logic keyed on the first clause (e.g. sanitising characters rather than truncating or re-deriving the name) takes the wrong corrective action, and any consumer that diffs or snapshots the message body differs from AWS on every over-long domain.
Fix: the codeartifact crate's shared input-constraint validator - the centralized request walk (deserialize -> validate -> handle) where a multi-violation message is composed. It must order the clauses the way the service reports them per constraint kind, rather than in the order the traits happen to be evaluated. The same validator serves the read/list side, so the fix is shared with the sibling bundle, but each step below still has to be replayed.
Hypothesis: the validator accumulates violations in trait-evaluation order (or renders its accumulator in reverse) and never reorders to the service's reporting order.
Related open issues that do NOT cover these steps: 20261218T074152Z-codeartifact-delete-operations-order-the-validationexception-length-and.md, 20261218T074152Z-codeartifact-read-operations-order-the-validationexception-length-and.md and 20261225T000309Z-codeartifact-validationexception-clause-order-is-inverted-on-create.md carry only their own replay keys; none of the eight steps below is among them, and the replay reports every one of them as unowned. Note for the fixer: the 20261225 issue records that the corpus once expected PATTERN-first for max-length 'domain'; the recordings replayed here expect LENGTH-first for max-length 'domain', so reproduce the per-constraint reporting order the recordings show rather than assuming either blanket rule.

Cause 1 of 8: CopyPackageVersions, member 'domain', value one character over the 50-char max and therefore also pattern-invalid. AWS: '2 validation errors detected: <length-max 50 clause>; <pattern [a-z][a-z0-9\-]{0,48}[a-z0-9] clause>'. Emulator: the same two clauses, pattern first. Fix: as the shared rule. Traces: codeartifact-copy-package-versions-domain-length-bound#task#1.

Cause 2 of 8: DisposePackageVersions, member 'domain', over the 50-char max. AWS: length clause first, pattern clause second. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-dispose-versions-domain-length-edges#task#4 (cluster also covers task#5).

Cause 3 of 8: PutDomainPermissionsPolicy, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-put-domain-policy-above-max#task#3 (cluster also covers task#4).

Cause 4 of 8: PutPackageOriginConfiguration, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-put-package-origin-configuration-domain-length-bound#task#1.

Cause 5 of 8: PutRepositoryPermissionsPolicy, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-repository-policy-domain-length-edge#task#3.

Cause 6 of 8: UpdatePackageGroupOriginConfiguration, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-update-package-group-origin-domain-and-owner-length-edges#task#4 (cluster also covers task#5).

Cause 7 of 8: UpdateRepository, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-update-repository-domain-and-owner-length-bounds#task#4 (cluster also covers task#5).

Cause 8 of 8: UpdatePackageVersionsStatus, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-version-status-update-domain-length-bound#task#1.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 1211/1290 steps passed, 44 divergence clusters). For all eight causes the HTTP status matches on both sides (400) and the error type matches (ValidationException); only $.message diverges, and only in the order of its two clauses.

Template form (all eight causes):
  Expected (AWS recording): "2 validation errors detected: Value '<value>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50; Value '<value>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]"
  Actual (emulator):        the same two clauses with the pattern clause first and the length clause second.
  FIXED text: the envelope '2 validation errors detected: ', the join '; ', "Value '", "' at '", "' failed to satisfy constraint: ", "Member must have length less than or equal to ", "Member must satisfy regular expression pattern: ".
  VARIABLE: <value> and the member path from the request; the bound 50 and the unanchored pattern [a-z][a-z0-9\-]{0,48}[a-z0-9] from the model's DomainName shape.

Per-cause divergence keys reported by the replay (the probe values in the recordings are what one run happened to send; they fill the template and are not part of it):
- service=codeartifact|CopyPackageVersions|status=400->400|keys=$.message (codeartifact-copy-package-versions-domain-length-bound#task#1)
- service=codeartifact|DisposePackageVersions|status=400->400|keys=$.message (codeartifact-dispose-versions-domain-length-edges#task#4, affected_count 2)
- service=codeartifact|PutDomainPermissionsPolicy|status=400->400|keys=$.message (codeartifact-put-domain-policy-above-max#task#3, affected_count 2)
- service=codeartifact|PutPackageOriginConfiguration|status=400->400|keys=$.message (codeartifact-put-package-origin-configuration-domain-length-bound#task#1)
- service=codeartifact|PutRepositoryPermissionsPolicy|status=400->400|keys=$.message (codeartifact-repository-policy-domain-length-edge#task#3)
- service=codeartifact|UpdatePackageGroupOriginConfiguration|status=400->400|keys=$.message (codeartifact-update-package-group-origin-domain-and-owner-length-edges#task#4, affected_count 2)
- service=codeartifact|UpdateRepository|status=400->400|keys=$.message (codeartifact-update-repository-domain-and-owner-length-bounds#task#4, affected_count 2)
- service=codeartifact|UpdatePackageVersionsStatus|status=400->400|keys=$.message (codeartifact-version-status-update-domain-length-bound#task#1)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay codeartifact-copy-package-versions-domain-length-bound step task#1 - call CopyPackageVersions with a 'domain' one character longer than the 50-char maximum (so both the length bound and the DomainName pattern fail). Read $.message of the 400: the pattern clause precedes the length clause; the recording has the length clause first.
3. Cause 2: replay codeartifact-dispose-versions-domain-length-edges step task#4 (DisposePackageVersions, over-long 'domain'). Same inversion.
4. Cause 3: replay codeartifact-put-domain-policy-above-max step task#3 (PutDomainPermissionsPolicy). Same inversion.
5. Cause 4: replay codeartifact-put-package-origin-configuration-domain-length-bound step task#1 (PutPackageOriginConfiguration). Same inversion.
6. Cause 5: replay codeartifact-repository-policy-domain-length-edge step task#3 (PutRepositoryPermissionsPolicy). Same inversion.
7. Cause 6: replay codeartifact-update-package-group-origin-domain-and-owner-length-edges step task#4 (UpdatePackageGroupOriginConfiguration). Same inversion.
8. Cause 7: replay codeartifact-update-repository-domain-and-owner-length-bounds step task#4 (UpdateRepository). Same inversion.
9. Cause 8: replay codeartifact-version-status-update-domain-length-bound step task#1 (UpdatePackageVersionsStatus). Same inversion.
10. All eight steps (and the other members of their clusters) must pass before this issue is closed.
