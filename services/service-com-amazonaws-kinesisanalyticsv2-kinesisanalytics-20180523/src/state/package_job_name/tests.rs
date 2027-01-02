// SPDX-License-Identifier: CC0-1.0

//! The rule this module implements: the Apache Flink job an application runs is named by the
//! application's own CODE PACKAGE, so the name is read out of that package — by either of the
//! two ways a Flink program names its job — and a package that names none names none.
//!
//! The table spans what the rule generalises over: which of the two declarations the program
//! uses, which language binding it is written in, whether the name is written as a literal or
//! bound to a name first, and how the package carries the source (inline text, a plain object,
//! an archive of several entries). The end-to-end test then drives the whole rule over the
//! wire, where a running application's log lines name the job its package declares and a code
//! update to another package moves those lines onto the NEW package's job.

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{declared_job_name_in_package, declared_job_name_in_source};
use crate::state::test_wire::{
    await_application_status, call, create_application, describe_application, router_on, send,
    ACCOUNT, FLINK, REGION, ROLE,
};

/// RULE: a program names its job with the `pipeline.name` option or with the name it passes to
/// its execution environment's `execute` call, whichever way it is written, and a program that
/// names no job declares no name.
#[test]
fn the_job_name_is_the_one_the_program_declares() {
    let rows: [(&str, String, Option<&str>); 12] = [
        (
            "a Table API program setting the pipeline name",
            "t_env = TableEnvironment.create(settings)\n\
             t_env.get_config().set(\"pipeline.name\", \"orders-enrichment\")\n"
                .to_string(),
            Some("orders-enrichment"),
        ),
        (
            "a Table API program setting it to a name it bound first",
            "JOB = 'nightly-rollup'\n\
             t_env.get_config().set(\"pipeline.name\", JOB)\n"
                .to_string(),
            Some("nightly-rollup"),
        ),
        (
            "a configuration line stating the pipeline name",
            "execution.runtime-mode: STREAMING\npipeline.name: clickstream.v2\n".to_string(),
            Some("clickstream.v2"),
        ),
        (
            "a Python DataStream program passing the name to execute",
            "env = StreamExecutionEnvironment.get_execution_environment()\n\
             env.execute(\"datagen-to-blackhole\")\n"
                .to_string(),
            Some("datagen-to-blackhole"),
        ),
        (
            "a Python program passing a name it bound first",
            "job_name = \"sessionizer-2\"\nenv.execute(job_name)\n".to_string(),
            Some("sessionizer-2"),
        ),
        (
            "a Java program passing the name to execute",
            "final StreamExecutionEnvironment env = StreamExecutionEnvironment\n\
                 .getExecutionEnvironment();\n\
             env.execute(\"WindowedWordCount\");\n"
                .to_string(),
            Some("WindowedWordCount"),
        ),
        (
            "a program submitting asynchronously",
            "env.executeAsync(\"detached-job\");\n".to_string(),
            Some("detached-job"),
        ),
        (
            "a program that submits under no name at all",
            "env.execute()\n".to_string(),
            None,
        ),
        (
            "a Table API program that only runs statements",
            "t_env.execute_sql(\"CREATE TABLE src (id BIGINT) WITH ('connector'='datagen')\")\n\
             t_env.execute_sql(\"INSERT INTO sink SELECT * FROM src\")\n"
                .to_string(),
            None,
        ),
        (
            "a program whose name is computed where only a run would reach it",
            "env.execute(build_job_name(sys.argv))\n".to_string(),
            None,
        ),
        ("SQL code that defines no job", "SELECT 1;\n".to_string(), None),
        (
            "a name longer than a label",
            format!("env.execute(\"{}\")\n", "j".repeat(257)),
            None,
        ),
    ];
    for (case, source, expected) in rows {
        let declared = declared_job_name_in_source(&source);
        assert_eq!(
            declared.as_deref(),
            expected,
            "case {case:?}: expected {expected:?}, got {declared:?}"
        );
    }
}

/// One entry of a package under test: its name and the source it holds.
type Entry<'a> = (&'a str, &'a str);

/// A `ZIPFILE` code package holding `entries`, written as a deployment package is.
fn zip_package(entries: &[Entry<'_>]) -> Vec<u8> {
    let mut writer = ::zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, source) in entries {
        writer
            .start_file(*name, ::zip::write::SimpleFileOptions::default())
            .unwrap_or_else(|error| panic!("the entry {name} must start, got {error:?}"));
        writer
            .write_all(source.as_bytes())
            .unwrap_or_else(|error| panic!("the entry {name} must be written, got {error:?}"));
    }
    writer
        .finish()
        .unwrap_or_else(|error| panic!("the package must be written, got {error:?}"))
        .into_inner()
}

/// RULE: a package's sources are the files it is made of — every entry of an archive, and the
/// object itself for a package that is not one — so the job name is found wherever in the
/// package it is declared.
#[test]
fn a_package_is_read_as_the_sources_it_is_made_of() {
    let declaring = "t_env.get_config().set(\"pipeline.name\", \"archived-job\")\n";
    // A source whose declaration sits past the bytes this read buffers per entry: the tail is
    // not read, so nothing this read can see declares a name.
    let past_the_entry_bound = format!("{}{declaring}", "# padding\n".repeat(40_000));
    let truncated_archive: Vec<u8> = zip_package(&[("main.py", declaring)])
        .into_iter()
        .take(20)
        .collect();
    let rows: [(&str, Vec<u8>, Option<&str>); 7] = [
        (
            "an archive whose only entry declares the job",
            zip_package(&[("main.py", declaring)]),
            Some("archived-job"),
        ),
        (
            "an archive declaring it in a later entry",
            zip_package(&[
                ("requirements.txt", "apache-flink==1.20.0\n"),
                ("lib/helpers.py", "def rows():\n    return []\n"),
                ("main.py", declaring),
            ]),
            Some("archived-job"),
        ),
        (
            "an archive that declares no job",
            zip_package(&[("main.py", "print('nothing is submitted here')\n")]),
            None,
        ),
        (
            "an archive declaring it past the bytes this read buffers",
            zip_package(&[("main.py", &past_the_entry_bound)]),
            None,
        ),
        (
            "a package that is not an archive at all",
            b"env.execute(\"plain-object-job\")\n".to_vec(),
            Some("plain-object-job"),
        ),
        ("a truncated archive", truncated_archive, None),
        (
            "bytes that are neither an archive nor text",
            vec![0x00, 0x9f, 0x92, 0x96, 0x01],
            None,
        ),
    ];
    for (case, package, expected) in rows {
        let declared = declared_job_name_in_package(&package);
        assert_eq!(
            declared.as_deref(),
            expected,
            "case {case:?}: expected {expected:?}, got {declared:?}"
        );
    }
}

/// The `X-Amz-Target` prefix of CloudWatch Logs, with the SigV4 signing name the router
/// resolves its route key from.
const LOGS_SERVICE: (&str, &str) = ("Logs_20140328", "logs");

/// How long the end-to-end test waits for a log event the clock owes, and how often it looks
/// again. Generous: the wait tracks the host rather than bounding it.
const EVENTS_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The bucket the package under test is staged in.
const BUCKET: &str = "kda-code-packages";

/// The key both versions of that package are staged at: one object, two versions, which is how
/// a code update names a new package.
const PACKAGE_KEY: &str = "code/application.zip";

/// This service over the SAME engine as Amazon S3 and CloudWatch Logs: the package is staged in
/// the object store this service reads it from, and the lines land in the log group that
/// service answers a read with.
fn router_with_s3_and_logs() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(Arc::clone(&engine));
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// An Amazon S3 client over this emulator's own in-process callback.
fn s3_client(router: &MultiServiceRouter) -> ::aws_sdk_s3::Client {
    let callback = ::smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    ::service_common::s3_client::s3_client(&callback, REGION)
}

/// Stage one version of the code package and answer the `VersionId` the object store assigned
/// it, so the application can be pointed at THAT version.
async fn stage_package(router: &MultiServiceRouter, case: &str, package: Vec<u8>) -> String {
    let stored = s3_client(router)
        .put_object()
        .bucket(BUCKET)
        .key(PACKAGE_KEY)
        .body(::aws_sdk_s3::primitives::ByteStream::from(package))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the package must be stored, got {error:?}"));
    stored
        .version_id()
        .unwrap_or_else(|| panic!("case {case:?}: the object store must version the package"))
        .to_string()
}

/// The log group and stream the application under test is monitored through.
fn group_of(application: &str) -> String {
    format!("/aws/kinesis-analytics/{application}")
}

/// Every message the application's log stream holds, oldest first.
async fn events_in(router: &MultiServiceRouter, application: &str) -> Vec<String> {
    let (status, answered) = send(
        router,
        LOGS_SERVICE,
        "GetLogEvents",
        &json!({
            "logGroupName": group_of(application),
            "logStreamName": "application",
            "startFromHead": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {application:?}: GetLogEvents must be served, got {status} {answered}"
    );
    answered["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// Look again until the stream holds an event naming `job`, and answer every message it held
/// then — the last look's messages when the deadline passed, which is what the assertion
/// reports.
async fn await_event_naming(
    router: &MultiServiceRouter,
    application: &str,
    job: &str,
) -> Vec<String> {
    let give_up_at = Instant::now() + EVENTS_DEADLINE;
    loop {
        let held = events_in(router, application).await;
        if held.iter().any(|message| message.contains(job)) || Instant::now() >= give_up_at {
            return held;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `ApplicationConfiguration` of an application that runs the package version `version`.
fn configuration_on(version: &str) -> Value {
    json!({
        "ApplicationCodeConfiguration": {
            "CodeContentType": "ZIPFILE",
            "CodeContent": {
                "S3ContentLocation": {
                    "BucketARN": format!("arn:aws:s3:::{BUCKET}"),
                    "FileKey": PACKAGE_KEY,
                    "ObjectVersion": version,
                },
            },
        },
        "FlinkApplicationConfiguration": {
            "MonitoringConfiguration": {
                "ConfigurationType": "CUSTOM",
                "LogLevel": "INFO",
                "MetricsLevel": "APPLICATION",
            },
        },
    })
}

/// RULE, end to end: the lines a RUNNING application publishes name the job its CODE PACKAGE
/// declares — not the application — and an update to a package declaring another job restarts
/// the application onto that job, whose name the lines then carry.
#[tokio::test]
async fn a_running_application_names_the_job_its_package_declares() {
    let case = "package-job-name";
    let before = "job-before-the-update";
    let after = "job-after-the-update";
    let router = router_with_s3_and_logs();

    s3_client(&router)
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the bucket must be created, got {error:?}"));
    // The object store has to VERSION the object for a code update to name a new version of it.
    s3_client(&router)
        .put_bucket_versioning()
        .bucket(BUCKET)
        .versioning_configuration(
            ::aws_sdk_s3::types::VersioningConfiguration::builder()
                .status(::aws_sdk_s3::types::BucketVersioningStatus::Enabled)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: versioning must be enabled, got {error:?}"));

    let (status, answered) = send(
        &router,
        LOGS_SERVICE,
        "CreateLogGroup",
        &json!({"logGroupName": group_of(case)}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLogGroup must be served, got {status} {answered}"
    );
    let (status, answered) = send(
        &router,
        LOGS_SERVICE,
        "CreateLogStream",
        &json!({"logGroupName": group_of(case), "logStreamName": "application"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLogStream must be served, got {status} {answered}"
    );

    let first = stage_package(
        &router,
        case,
        zip_package(&[(
            "main.py",
            &format!("env.execute(\"{before}\")\n"),
        )]),
    )
    .await;
    create_application(
        &router,
        case,
        &json!({
            "ApplicationName": case,
            "RuntimeEnvironment": FLINK,
            "ApplicationMode": "STREAMING",
            "ServiceExecutionRole": ROLE,
            "ApplicationConfiguration": configuration_on(&first),
            "CloudWatchLoggingOptions": [{
                "LogStreamARN": format!(
                    "arn:aws:logs:{REGION}:{ACCOUNT}:log-group:{}:log-stream:application",
                    group_of(case)
                ),
            }],
        }),
    )
    .await;
    let (status, started) = call(
        &router,
        "StartApplication",
        &json!({"ApplicationName": case}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartApplication must be served, got {status} {started}"
    );
    await_application_status(&router, case, case, "RUNNING").await;

    let held = await_event_naming(&router, case, before).await;
    assert!(
        held.iter().any(|message| message
            .contains(&format!("Job {before} ")) && message.contains("CREATED to RUNNING")),
        "case {case:?}: the run's line names the job {before:?} the package declares, got {held:?}"
    );
    assert!(
        !held.iter().any(|message| message.contains(&format!("Job {case} "))),
        "case {case:?}: the line names the job, not the application, got {held:?}"
    );

    // A code update to a new version of the same object: the application restarts, and the job
    // that comes up is the one the NEW package declares.
    let second = stage_package(
        &router,
        case,
        zip_package(&[("main.py", &format!("env.execute(\"{after}\")\n"))]),
    )
    .await;
    let detail = describe_application(&router, case, case).await;
    let (status, updated) = call(
        &router,
        "UpdateApplication",
        &json!({
            "ApplicationName": case,
            "CurrentApplicationVersionId": detail["ApplicationVersionId"],
            "ApplicationConfigurationUpdate": {
                "ApplicationCodeConfigurationUpdate": {
                    "CodeContentTypeUpdate": "ZIPFILE",
                    "CodeContentUpdate": {
                        "S3ContentLocationUpdate": {
                            "BucketARNUpdate": format!("arn:aws:s3:::{BUCKET}"),
                            "FileKeyUpdate": PACKAGE_KEY,
                            "ObjectVersionUpdate": second,
                        },
                    },
                },
            },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateApplication must be served, got {status} {updated}"
    );
    await_application_status(&router, case, case, "RUNNING").await;

    let held = await_event_naming(&router, case, after).await;
    assert!(
        held.iter().any(|message| message
            .contains(&format!("Job {after} "))
            && message.contains("CREATED to RUNNING")),
        "case {case:?}: the restarted run names the job {after:?} the new package declares, got \
         {held:?}"
    );
    // The job the restart took down is the one that was running, named as IT was.
    assert!(
        held.iter().any(|message| message
            .contains(&format!("Job {before} "))
            && message.contains("RUNNING to CANCELED")),
        "case {case:?}: the cancelled run names the job {before:?} it ended, got {held:?}"
    );
}
