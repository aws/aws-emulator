Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.image-config-working-directory-length-limit-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.image-config-working-directory-length-limit-rejected|expect_error#9|AssertionError|assert got_message == message, f"unexpected message {got_message!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4d169b72025670fb02ff74057a6df58a2d1da354

# lambda: a CreateFunction naming an execution role IAM holds no record of is served, so the image refusal is answered where AWS answers the role refusal

> _Note: this cause was identified against the code base at commit `4d169b72025670fb02ff74057a6df58a2d1da354`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was cause 5 of 8 of `20261226T192230Z-lambda-reopens-lambda-control-plane-8-causes-still-diverge.md`. Causes 2, 3, 6 and 7 of that issue are fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so its check is not recorded as working. Its `Issue-Key` and its `Issue-Trace-Id` moved with it._

## Operation
CreateFunction

## Description
AWS: `ImageConfig.WorkingDirectory` is length-validated before any image lookup. A value past the
1000-character limit is refused `ValidationException` with `1 validation error detected: Value
'<value>' at 'imageConfig.workingDirectory' failed to satisfy constraint: Member must have length
less than or equal to 1000`; the SAME request at exactly 1000 characters passes that check and is
then refused on the role with `InvalidParameterValueException` /
`The role defined for the function cannot be assumed by Lambda.`

Emulator: the at-limit request is refused `Source image <account>.dkr.ecr.<region>.amazonaws.com/
<repo>@sha256:<digest> does not exist. Provide a valid source image.`

The validation ORDER the issue asked for is already what `ops/create_function.rs` implements:
`crate::state::role_arn_length_refusal` and the role resolution both precede
`crate::state::image_package_digest`. What does not fire is the role refusal itself, and that is
the whole of this cause: the recorded role is one this emulator's IAM holds NO record of, and
this service deliberately SERVES such a role. `crate::state::execution_role_is_unassumable`
(`services/service-com-amazonaws-lambda-awsgirapiservice/src/state.rs`) reads
`service_common::iam_role::held_role_is_unassumable`, which answers only for a role IAM HOLDS, for
the reason stated at `src/state.rs:1534-1548` — an execution role is routinely provisioned outside
the client that creates the function, so "IAM holds no such role" is evidence about this
emulator's store rather than about the role, and refusing on it "would make the whole create
surface unreachable for such a client".

So the choice this cause rests on is a reading SHARED by every surface that stores a
caller-supplied execution role, not a rule of this operation: moving `CreateFunction` (and
`UpdateFunctionConfiguration`, which makes the same reading) to
`service_common::iam_role::role_is_unassumable` — the sibling that refuses an absent role — is
what this check needs, and it would refuse every create whose role was not created through this
emulator's own IAM, which is how most recorded units and most of this crate's own suites create
functions. Whoever picks this up has to settle that trade for the whole corpus (does every
recorded fixture create its execution role in-band?), not for this one check, and will need the
answer from a replay of the whole behavioural corpus rather than of these units alone.

## Evidence
From the `simparity-behavioral-aws-v1` replay against the emulator built from this checkout:

```
AssertionError: unexpected message 'Source image 000000000000.dkr.ecr.us-west-2.amazonaws.com/sim2real-nonexistent@sha256:0000000000000000000000000000000000000000000000000000000000000000 does not exist. Provide a valid source image.'
```

Expected `('InvalidParameterValueException', 'The role defined for the function cannot be assumed
by Lambda.')` for the 1000-character `WorkingDirectory`.

## Steps to Reproduce
1. `CreateFunction` with `PackageType=Image`, `Code={'ImageUri': <nonexistent ECR digest ref>}`,
   `Role=<nonexistent role arn>`, `ImageConfig={'WorkingDirectory': '/' + 'a'*1000}` — AWS:
   `ValidationException` naming `imageConfig.workingDirectory`.
2. The same call with `'/' + 'a'*999` — AWS: `InvalidParameterValueException` `The role defined
   for the function cannot be assumed by Lambda.`; the emulator answers the image refusal.
