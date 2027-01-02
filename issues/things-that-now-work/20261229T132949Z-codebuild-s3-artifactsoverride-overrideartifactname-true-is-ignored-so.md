Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__s3.codebuild-buildspec-artifact-name-is-ignored-unless-the-build-sets-override-artifact-name
Issue-Key: codebuild__s3.codebuild-buildspec-artifact-name-is-ignored-unless-the-build-sets-override-artifact-name|run#38|AssertionError|assert renamed_loc == f"arn:aws:s3:::{bucket}/renamed/{renamed['buildNumber']}/output", (
Issue-Finder-Service: com.amazonaws.codebuild#CodeBuild_20161006
Issue-Trace-Services: com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.s3#AmazonS3
Issue-Commit: fd41ee292427ad83f1fcfac7310f658a72dcc039

# codebuild__s3: artifactsOverride.overrideArtifactName=true is ignored, so the buildspec's artifacts name never overrides the project's configured name

> _Note: this issue was identified against the code base at commit `fd41ee292427ad83f1fcfac7310f658a72dcc039`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
Cause 1 of 1: a build started with artifactsOverride.overrideArtifactName=true still uses the project's configured artifact name instead of the name the buildspec declares.
AWS: Smithy com.amazonaws.codebuild#ProjectArtifacts.overrideArtifactName / BuildArtifacts.overrideArtifactName — "If this flag is set, a name specified in the buildspec file overrides the artifact name. The name specified in a buildspec file is calculated at build time". So for a project whose artifacts are {type: S3, location: <bucket>, name: <configured-name>, packaging: NONE, namespaceType: NONE} and a buildspec whose artifacts block declares `name: renamed/$CODEBUILD_BUILD_NUMBER/output`: a plain StartBuild reports artifacts.location `arn:aws:s3:::<bucket>/<configured-name>` and writes `<configured-name>/<file>`, while a StartBuild with artifactsOverride {..., overrideArtifactName: true} must report artifacts.location `arn:aws:s3:::<bucket>/renamed/<that build's buildNumber>/output` (the buildspec name with its shell variables expanded at build time) and write `renamed/<buildNumber>/output/<file>` — the fixed parts being the arn:aws:s3::: prefix and the buildspec's literal name template, the variable parts the bucket and the build's own buildNumber.
Emulator: the flagged build reports artifact location 'arn:aws:s3:::<bucket>/configured-name' — identical to the unflagged build — so the override flag has no effect: the buildspec artifacts name is never read, never expanded and nothing lands under the renamed prefix.
Why: a client using the documented pattern of a per-build artifact folder (name computed in the buildspec from $CODEBUILD_BUILD_NUMBER or $CODEBUILD_BUILD_ID) gets every build writing to one shared key, so successive builds overwrite each other's artifacts and the reported artifacts.location points at the wrong object.
Fix: the StartBuild handler must carry overrideArtifactName from artifactsOverride into the build's effective artifacts, and the UPLOAD_ARTIFACTS stage must, when it is set, resolve the artifact name from the buildspec's artifacts block (expanding build environment variables) for both the uploaded key prefix and the BatchGetBuilds artifacts.location it reports.
Traces: codebuild__s3.codebuild-buildspec-artifact-name-is-ignored-unless-the-build-sets-override-artifact-name

## Evidence
codebuild__s3.codebuild-buildspec-artifact-name-is-ignored-unless-the-build-sets-override-artifact-name — AssertionError: the build with the flag reported artifact location 'arn:aws:s3:::sim2real-cbname-<id>/configured-name'. Expected 'arn:aws:s3:::<bucket>/renamed/<buildNumber>/output', and the only key under renamed/ to be renamed/<buildNumber>/output/written-by.txt holding that build's id. Both builds succeeded (SUCCEEDED/COMPLETED) and the unflagged build's location was correct, so only the override path diverges.

## Steps to Reproduce
1) CreateBucket <bucket>; CreateRole trusting codebuild.amazonaws.com with s3:PutObject on arn:aws:s3:::<bucket>/*.
2) CreateProject with source NO_SOURCE and buildspec:
   version: 0.2 / phases.build.commands: [printf '%s' "$CODEBUILD_BUILD_ID" > written-by.txt] / artifacts.files: [written-by.txt] / artifacts.name: renamed/$CODEBUILD_BUILD_NUMBER/output
   and artifacts {type: S3, location: <bucket>, name: configured-name, packaging: NONE, namespaceType: NONE}.
3) StartBuild(projectName) — expect location arn:aws:s3:::<bucket>/configured-name (correct today).
4) StartBuild(projectName, artifactsOverride={...same..., overrideArtifactName: true}); wait for both to finish and read BatchGetBuilds artifacts.location plus ListObjectsV2 under 'renamed/' — the location is still .../configured-name and nothing exists under renamed/.
