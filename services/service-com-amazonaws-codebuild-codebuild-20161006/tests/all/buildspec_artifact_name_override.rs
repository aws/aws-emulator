// SPDX-License-Identifier: CC0-1.0

//! WHO names a build's output artifact: the destination it was configured with, or the
//! buildspec the build ran.
//!
//! RULE: a build's output artifact is stored under the `name` its destination was configured
//! with, EXCEPT where that destination asks for the buildspec to name it —
//! `ProjectArtifacts$overrideArtifactName`, "if this flag is set, a name specified in the
//! buildspec file overrides the artifact name. The name specified in a buildspec file is
//! calculated at build time" — in which case the name is the one the buildspec's own
//! `artifacts` section declares, with the variable references it writes substituted from the
//! build's own environment, and that name takes the configured name's place in the object key
//! the build uploads under and in the S3 ARN the build reports as its artifacts' location. The
//! `path` and `namespaceType` composed around the name, and every other member of the
//! destination, are untouched by the flag; a flagged destination whose buildspec declares no
//! name keeps the configured one, there being nothing to override it with.
//!
//! The rows span what the rule generalises over: whether the flag is set and how (on the
//! project's own destination, on the start's `artifactsOverride`, explicitly off, absent),
//! whether the buildspec declares a name at all, what the declared name is made of, and the
//! destination members composed around it.
//!
//! This suite needs CodeBuild, S3 and IAM on one engine — the upload is a write to the
//! account's object store, made as the build's role — so it drives the harness
//! [`super::codebuild_s3_build_output`] owns rather than a second copy of it, exactly as the
//! suites beside it do.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::codebuild_s3_build_output::{
    codebuild, codebuild_role, create_bucket, emulator, object_bytes, object_keys, settled,
};

/// The artifact name the project's own destination is configured with, which every row falls
/// back to where the buildspec does not name the artifact.
const CONFIGURED_NAME: &str = "configured-name";

/// The file the build produces, which is the one file its `artifacts` section declares.
const PRODUCED_FILE: &str = "written-by.txt";

/// One row: what the buildspec declares, how the flag arrives, and where the artifact lands.
struct Row {
    case: &'static str,
    /// The `name` the buildspec's `artifacts` section declares — `None` for a section that
    /// declares none.
    declared_name: Option<&'static str>,
    /// Whether the PROJECT's own destination carries the flag.
    project_flag: bool,
    /// The members the start's `artifactsOverride` carries beside the type and the bucket —
    /// `None` for a start that overrides nothing.
    overridden: Option<Value>,
    /// The key the artifact must land under, with `{number}` standing for the build's own
    /// `buildNumber` and `{uuid}` for the uuid half of its id.
    key: &'static str,
}

/// The rows, each differing along how the flag arrives and what the buildspec declares.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a build that did not ask for the buildspec's name",
            declared_name: Some("renamed/$CODEBUILD_BUILD_NUMBER/output"),
            project_flag: false,
            overridden: None,
            key: "configured-name/written-by.txt",
        },
        Row {
            case: "a build whose artifactsOverride asks for it",
            declared_name: Some("renamed/$CODEBUILD_BUILD_NUMBER/output"),
            project_flag: false,
            overridden: Some(json!({"overrideArtifactName": true})),
            key: "renamed/{number}/output/written-by.txt",
        },
        Row {
            case: "an override that states the flag off",
            declared_name: Some("renamed/$CODEBUILD_BUILD_NUMBER/output"),
            project_flag: false,
            overridden: Some(json!({"overrideArtifactName": false})),
            key: "configured-name/written-by.txt",
        },
        Row {
            case: "a project whose own destination asks for it, started with no override",
            declared_name: Some("renamed/$CODEBUILD_BUILD_NUMBER/output"),
            project_flag: true,
            overridden: None,
            key: "renamed/{number}/output/written-by.txt",
        },
        Row {
            case: "a flagged build whose buildspec declares no artifact name",
            declared_name: None,
            project_flag: true,
            overridden: None,
            key: "configured-name/written-by.txt",
        },
        Row {
            case: "a flagged build whose declared name writes no reference at all",
            declared_name: Some("renamed"),
            project_flag: true,
            overridden: None,
            key: "renamed/written-by.txt",
        },
        Row {
            case: "a flagged build under a path and the build's own namespace",
            declared_name: Some("renamed/${CODEBUILD_BUILD_NUMBER}/output"),
            project_flag: false,
            overridden: Some(json!({
                "overrideArtifactName": true,
                "path": "out",
                "namespaceType": "BUILD_ID",
            })),
            key: "out/{uuid}/renamed/{number}/output/written-by.txt",
        },
    ]
}

/// The buildspec each row's project carries: one command writing the build's own id into the
/// one file the `artifacts` section declares, with the name the row declares.
fn buildspec(declared_name: Option<&str>) -> String {
    let named = declared_name.map_or_else(String::new, |name| format!("  name: \"{name}\"\n"));
    format!(
        "version: 0.2\nphases:\n  build:\n    commands:\n      \
         - printf '%s' \"$CODEBUILD_BUILD_ID\" > {PRODUCED_FILE}\n\
         artifacts:\n  files:\n    - {PRODUCED_FILE}\n{named}"
    )
}

/// The destination a row's project is created with: the bucket, the configured name, and the
/// flag where the row puts it on the project itself.
fn project_artifacts(bucket: &str, flag: bool) -> Value {
    json!({
        "type": "S3",
        "location": bucket,
        "name": CONFIGURED_NAME,
        "packaging": "NONE",
        "namespaceType": "NONE",
        "overrideArtifactName": flag,
    })
}

/// Create the project a row builds, whose destination is the bucket `bucket`.
async fn create_project(
    router: &MultiServiceRouter,
    name: &str,
    bucket: &str,
    role: &str,
    row: &Row,
) {
    let (status, answer) = codebuild(
        router,
        "CreateProject",
        json!({
            "name": name,
            "source": {"type": "NO_SOURCE", "buildspec": buildspec(row.declared_name)},
            "artifacts": project_artifacts(bucket, row.project_flag),
            "environment": {
                "type": "LINUX_CONTAINER",
                "image": "aws/codebuild/standard:7.0",
                "computeType": "BUILD_GENERAL1_SMALL",
            },
            "serviceRole": role,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateProject({name:?}) must succeed, got {status} / {answer}"
    );
}

/// RULE: a flagged destination's artifact is stored under the name its buildspec declares,
/// calculated at build time, and every other destination's under the name it was configured
/// with.
#[tokio::test]
async fn a_flagged_builds_artifact_is_named_by_its_buildspec() {
    let router = emulator();
    let role = codebuild_role(&router, "codebuild-artifact-name-role").await;

    for (index, row) in rows().into_iter().enumerate() {
        // One bucket per row, so the keys asserted below are this row's whole output, and the
        // project is named after it.
        let project = format!("codebuild-artifact-name-{index}");
        create_bucket(&router, &project).await;
        create_project(&router, &project, &project, &role, &row).await;

        let mut start = json!({"projectName": project});
        if let (Value::Object(body), Some(Value::Object(overridden))) =
            (&mut start, row.overridden.as_ref())
        {
            let mut artifacts = project_artifacts(&project, false);
            if let Value::Object(members) = &mut artifacts {
                members.remove("overrideArtifactName");
                for (name, value) in overridden {
                    members.insert(name.clone(), value.clone());
                }
            }
            body.insert("artifactsOverride".to_string(), artifacts);
        }
        let (status, started) = codebuild(&router, "StartBuild", start).await;
        assert_eq!(
            status, 200,
            "case {:?}: StartBuild must succeed, got {status} / {started}",
            row.case
        );
        let id = started["build"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: StartBuild must mint a build", row.case))
            .to_string();
        let build = settled(&router, &id).await;
        assert_eq!(
            build["buildStatus"],
            json!("SUCCEEDED"),
            "case {:?}: the build must succeed, got {build}",
            row.case
        );

        // The key the row expects, with the build's own number and uuid filled in: both are
        // this build's, so neither is written into the table.
        let number = build["buildNumber"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {:?}: the build must report its number", row.case));
        let uuid = id.split(':').next_back().unwrap_or_default();
        let expected = row
            .key
            .replace("{number}", &number.to_string())
            .replace("{uuid}", uuid);

        let keys = object_keys(&router, &project).await;
        assert_eq!(
            keys,
            vec![expected.clone()],
            "case {:?}: expected the artifact at {expected:?}, got {keys:?}",
            row.case
        );
        // And the object there holds what the build produced: its own id.
        let read = object_bytes(&router, &project, &expected)
            .await
            .map(|bytes| String::from_utf8_lossy(&bytes).to_string());
        assert_eq!(
            read.as_deref(),
            Some(id.as_str()),
            "case {:?}: the artifact must hold the bytes the build produced, got {read:?}",
            row.case
        );

        // The build REPORTS where it put that artifact: the S3 ARN of the folder its
        // destination composed, which is the key above without the file under it.
        let folder = expected
            .strip_suffix(&format!("/{PRODUCED_FILE}"))
            .unwrap_or_default();
        let reported = build["artifacts"]["location"].as_str().unwrap_or_default();
        assert_eq!(
            reported,
            format!("arn:aws:s3:::{project}/{folder}"),
            "case {:?}: expected the artifact's own S3 ARN, got {reported:?}",
            row.case
        );
    }
}
