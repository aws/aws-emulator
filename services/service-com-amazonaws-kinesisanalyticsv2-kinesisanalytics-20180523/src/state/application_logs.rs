// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch log events an application's own JOB produces, and the stream each one
//! goes into.
//!
//! # The rule this module implements
//!
//! A `CloudWatchLoggingOption` is "a CloudWatch log stream to monitor application
//! configuration errors" and the application publishes its log events into the stream its
//! option names, so an application whose job the clock has brought to RUNNING has written
//! that job's lifecycle into that stream — and into the stream its CURRENT option names, so
//! an option re-pointed by an update stops writing to the stream it named before. An
//! application whose job never started, and one monitored through no logging option at all,
//! writes nothing.
//!
//! What is published is the job's LIFECYCLE — the submission of the job graph, the job
//! becoming RUNNING, and its cancellation when the application stops or restarts — because
//! that is what this emulator's application lifecycle actually does. Nothing about an
//! operator, a record or a checkpoint is written: no such work runs here, so a line
//! reporting one would report work nothing did.
//!
//! Each line is about a JOB, and names it as the job is named: an application's code package
//! "defines the Apache Flink application", so the job the lines name is the one that package
//! declares ([`super::package_job_name`]) and an application restarted from a new package
//! writes lines naming the NEW package's job — which is the only evidence a client has that the
//! restart brought up the code it deployed.
//!
//! # When the write happens
//!
//! The lifecycle transition the write belongs to is one the CLOCK owes
//! ([`super::ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State::begin_transition`]):
//! the call that starts it answers while the application is still STARTING, UPDATING or
//! STOPPING. The client that then waits for the log events calls CloudWatch Logs and
//! nothing else, so the hand-over runs in a task of its own
//! ([`publish_job_events_when_due`]) that materialises exactly the transition the stored due
//! instant already made due and then writes, rather than waiting for a call that never
//! comes. The work it starts is bounded ([`MAX_PUBLISHERS_IN_FLIGHT`]) and holds no state
//! guard across the write.
//!
//! The write itself is the tree's one vended-logs write
//! ([`::service_common::cloudwatch_logs::delivered_into_held_group_over`]): the group is the
//! ACCOUNT's — the caller created it and pointed this application at it — so a destination
//! CloudWatch Logs does not hold loses the events rather than being brought into existence,
//! and the events go in through that service's own ingest path, so a published event and
//! `GetLogEvents` cannot disagree about it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ::smithy_server_runtime::EmbeddedEmulator;

use super::{Application, ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State};

/// How many job-log hand-overs may be outstanding at once.
///
/// An EMULATOR ceiling, not an AWS quota: each accepted lifecycle call starts one task that
/// lives for the span the clock owes its transition, so the count bounds the work a stream
/// of such calls can leave outstanding. A call that finds no slot free publishes nothing,
/// which is the position every vended-logs write is in when its destination cannot be
/// written: the caller has already been answered.
const MAX_PUBLISHERS_IN_FLIGHT: usize = 64;

/// How long after the transition fell due the hand-over reads the store.
///
/// The settle is decided by comparing the stored due instant against the clock, so the read
/// has to happen at or after that instant; this slack keeps a hand-over from finding the
/// transition a moment short of due and publishing the job events of a job that has not
/// started yet.
const DUE_SLACK: Duration = Duration::from_millis(20);

/// One thing that happened to the Apache Flink job an application runs, as the job's own log
/// reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobEvent {
    /// The job graph reached the dispatcher — the first line of a run.
    Submitted,
    /// The job took up its work.
    Running,
    /// The job was taken down, by a stop or by the restart a configuration change makes.
    Canceled,
}

/// The `messageType` of every line this module publishes, from the model's `LogLevel` enum
/// (`smithy_query(query="shape",shape="LogLevel")`): a job's lifecycle is reported at
/// INFO — these are not errors.
const EVENT_LOG_LEVEL: &str = "INFO";

/// The `LogLevel` values a line of [`EVENT_LOG_LEVEL`] is published under: `MonitoringConfiguration$LogLevel`
/// is "the verbosity of the CloudWatch Logs for an application", so an application monitored
/// at a coarser verbosity than a line carries does not publish that line. Spelled as the
/// model's `LogLevel` enum does, least verbose last.
const LEVELS_PUBLISHING_INFO: [&str; 2] = ["DEBUG", "INFO"];

/// Hand the job lifecycle events of `name`'s pending transition to its log streams, once the
/// clock makes that transition due.
///
/// Call it from the handler that has just begun the transition, with the store guard it
/// holds: the job id of the run the transition starts is minted here and recorded on the
/// application, so the lines the hand-over writes are about a run this store holds a record
/// of. Returns at once — the write happens in a task of its own, with no guard held.
///
/// Nothing is published for an application the clock owes no transition, nor for one whose
/// transition neither starts a job nor ends the one in force.
pub fn publish_job_events_when_due<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    callback: &EmbeddedEmulator,
    store: &mut ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State,
    name: &str,
) {
    let Some(application) = store.applications.get(name) else {
        return;
    };
    let Some(pending) = application.pending.clone() else {
        return;
    };
    let starts_a_job = pending.to_status == super::STATUS_RUNNING;
    let running_job = application.job_id.clone();
    // The name the run in force was going under, so the line that reports its end names the
    // job it was — which is the PREVIOUS package's job when a restart replaces the package.
    let ended_job_name = application.job_name.clone();

    // A transition that brings the application to RUNNING runs a NEW job: the one in force,
    // if the application was restarted rather than started, is cancelled first and the new
    // one is submitted and takes up its work. A transition that leads anywhere else ends the
    // job in force and starts none.
    let mut events: Vec<(JobEvent, String)> = Vec::new();
    if let Some(job_id) = running_job {
        events.push((JobEvent::Canceled, job_id));
    }
    if starts_a_job {
        let job_id = store.mint_job_id();
        if let Some(application) = store.applications.get_mut(name) {
            application.job_id = Some(job_id.clone());
        }
        events.push((JobEvent::Submitted, job_id.clone()));
        events.push((JobEvent::Running, job_id));
    }
    if events.is_empty() {
        return;
    }

    if !store.begin_job_log_publisher() {
        ::tracing::warn!(
            application = %name,
            "{MAX_PUBLISHERS_IN_FLIGHT} application job-log hand-overs are already \
             outstanding, so this job's lifecycle is not published"
        );
        return;
    }

    let engine = Arc::clone(engine);
    let callback = callback.clone();
    let name = name.to_string();
    let due = pending.due_at;
    ::tokio::spawn(async move {
        let wait = due
            .saturating_duration_since(Instant::now())
            .saturating_add(DUE_SLACK);
        ::tokio::time::sleep(wait).await;
        // The job a starting run IS: the one the application's code package defines, read out
        // of that package with no guard held.
        let declared = declared_job_name(&*engine, &callback, &name).await;
        publish_now(
            &*engine,
            &callback,
            &name,
            &events,
            ended_job_name.as_deref(),
            declared.as_deref(),
        )
        .await;
        if let Some(state) = super::service_state(&*engine) {
            state.lock().finish_job_log_publisher();
        }
    });
}

/// The name the code package `name` runs declares for its job, or `None` when the application
/// holds no readable package or that package declares none.
///
/// The code location and the Region it is addressed in are read off the STORED application —
/// the package the application runs now, at the object version its configuration names — and
/// the package itself is fetched with the guard released ([`super::package_job_name`]).
async fn declared_job_name<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    name: &str,
) -> Option<String> {
    let (region, code) = {
        let state = super::service_state(engine)?;
        let store = state.lock();
        let application = store.applications.get(name)?;
        let region = ::service_common::arn::parse(&application.arn)
            .map(|arn| arn.region.to_string())
            .unwrap_or_default();
        let code = application
            .configuration
            .as_ref()
            .and_then(|configuration| {
                configuration
                    .application_code_configuration_description
                    .as_ref()
            })
            .and_then(|code| code.code_content_description.clone());
        (region, code)
    };
    super::package_job_name::job_name_declared_by_package(callback, &region, code.as_ref()).await
}

/// Materialise what the clock owes `name` and write `events` into the streams the
/// application's logging options then name.
///
/// The settle is the ONE path a status read takes
/// ([`ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State::settle_named`]), so this
/// writes exactly what a read of the same instant would have written; the destinations and
/// the verbosity are read AFTER it, so the lines go to the streams the application's current
/// options name rather than to the ones they named when the transition began.
///
/// `declared` is the job name the application's code package declares, which the run that is
/// STARTING goes under; `ended` is the name the run that is ending was going under. An
/// application whose package declares no name runs a job named for the application itself.
async fn publish_now<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    name: &str,
    events: &[(JobEvent, String)],
    ended: Option<&str>,
    declared: Option<&str>,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let published = {
        let mut store = state.lock();
        store.settle_named(name);
        let Some(application) = store.applications.get(name) else {
            return;
        };
        let running = declared.unwrap_or(application.name.as_str()).to_string();
        // A run the store recorded no name for is named as an application's job is named when
        // its package declares nothing: for the application itself. Never for the job that is
        // coming up, which is a different run.
        let ended = ended.unwrap_or(application.name.as_str());
        let lines = publishable_lines(application, events, ended, &running);
        // The run that started is going under that name: recorded on the application, so the
        // line that later reports its end names the job it was.
        if events.iter().any(|(event, _)| *event == JobEvent::Submitted) {
            if let Some(application) = store.applications.get_mut(name) {
                application.job_name = Some(running);
            }
        }
        lines
    };
    for (region, log_group, log_stream, records) in published {
        ::service_common::cloudwatch_logs::delivered_into_held_group_over(
            callback,
            &region,
            &log_group,
            &log_stream,
            &records,
        )
        .await;
    }
}

/// The destinations `application`'s logging options name and the lines each is to carry:
/// one entry per described option, as `(region, log group, log stream, records)`.
///
/// Empty for an application monitored through no option, for one whose verbosity does not
/// publish these lines, and for an option whose `LogStreamARN` names no log stream at all —
/// a value naming no destination is one nothing can be written to.
fn publishable_lines(
    application: &Application,
    events: &[(JobEvent, String)],
    ended: &str,
    running: &str,
) -> Vec<(String, String, String, Vec<String>)> {
    if !publishes_info_lines(application) {
        return Vec::new();
    }
    let records: Vec<String> = events
        .iter()
        .map(|(event, job_id)| {
            let job_name = match event {
                JobEvent::Canceled => ended,
                JobEvent::Submitted | JobEvent::Running => running,
            };
            log_event_document(application, *event, job_id, job_name)
        })
        .collect();
    application
        .cloud_watch_logging_options
        .iter()
        .filter_map(|option| {
            let (region, log_group, log_stream) = log_stream_reference(&option.log_stream_arn)?;
            Some((region, log_group, log_stream, records.clone()))
        })
        .collect()
}

/// Whether the verbosity `application` is monitored at publishes a line of
/// [`EVENT_LOG_LEVEL`] ([`LEVELS_PUBLISHING_INFO`]).
///
/// The verbosity in force is the `LogLevel` of the monitoring configuration the application
/// RUNS under — the Flink one for a streaming application, the Zeppelin one for a Studio
/// notebook — which every stored configuration carries, since a create completes whatever it
/// was given with the service's defaults.
fn publishes_info_lines(application: &Application) -> bool {
    let configuration = application.configuration.as_ref();
    let flink_level = configuration
        .and_then(|cfg| cfg.flink_application_configuration_description.as_ref())
        .and_then(|flink| flink.monitoring_configuration_description.as_ref())
        .and_then(|monitoring| monitoring.log_level.as_deref());
    let notebook_level = configuration
        .and_then(|cfg| cfg.zeppelin_application_configuration_description.as_ref())
        .and_then(|zeppelin| {
            zeppelin
                .monitoring_configuration_description
                .log_level
                .as_deref()
        });
    let in_force = flink_level.or(notebook_level).unwrap_or(EVENT_LOG_LEVEL);
    LEVELS_PUBLISHING_INFO.contains(&in_force)
}

/// One log event as the application writes it: the JSON document a Managed Service for
/// Apache Flink application's CloudWatch log event carries.
///
/// Every member is read off the stored application or off the job the event is about — the
/// application's own ARN and the version it runs, the logger and the location the line comes
/// from, and the job's id — so a client parsing the stream reads this emulator's state back
/// rather than anything a request carried. The job the line is ABOUT is named as the job is
/// (`job_name`): the name its code package declares for it ([`super::package_job_name`]).
fn log_event_document(
    application: &Application,
    event: JobEvent,
    job_id: &str,
    job_name: &str,
) -> String {
    let (logger, location, thread, message) = match event {
        JobEvent::Submitted => (
            DISPATCHER_LOGGER,
            DISPATCHER_LOCATION,
            DISPATCHER_THREAD,
            format!("Received JobGraph submission {job_id} ({job_name})."),
        ),
        JobEvent::Running => (
            EXECUTION_GRAPH_LOGGER,
            EXECUTION_GRAPH_LOCATION,
            EXECUTION_GRAPH_THREAD,
            format!("Job {job_name} ({job_id}) switched from state CREATED to RUNNING."),
        ),
        JobEvent::Canceled => (
            EXECUTION_GRAPH_LOGGER,
            EXECUTION_GRAPH_LOCATION,
            EXECUTION_GRAPH_THREAD,
            format!("Job {job_name} ({job_id}) switched from state RUNNING to CANCELED."),
        ),
    };
    ::serde_json::json!({
        "applicationARN": application.arn,
        "applicationVersionId": application.version_id.to_string(),
        "locationInformation": location,
        "logger": logger,
        "message": message,
        "messageSchemaVersion": MESSAGE_SCHEMA_VERSION,
        "messageType": EVENT_LOG_LEVEL,
        "threadName": thread,
    })
    .to_string()
}

/// The `messageSchemaVersion` every log event of this family carries.
const MESSAGE_SCHEMA_VERSION: &str = "1";

/// What the digest a job id is derived from names, so a job id and the server-assigned ids
/// of this store are minted from different seeds.
const JOB_ID_SEED: &str = "JobID";

/// The Apache Flink components the lines above come from, and the thread each is written
/// on: the dispatcher a job graph is submitted to, and the execution graph that moves a job
/// between states.
const DISPATCHER_LOGGER: &str = "org.apache.flink.runtime.dispatcher.StandaloneDispatcher";
const DISPATCHER_LOCATION: &str =
    "org.apache.flink.runtime.dispatcher.Dispatcher.internalSubmitJob(Dispatcher.java:344)";
const DISPATCHER_THREAD: &str = "flink-akka.actor.default-dispatcher-3";
const EXECUTION_GRAPH_LOGGER: &str = "org.apache.flink.runtime.executiongraph.ExecutionGraph";
const EXECUTION_GRAPH_LOCATION: &str =
    "org.apache.flink.runtime.executiongraph.ExecutionGraph.transitionState(ExecutionGraph.java:1425)";
const EXECUTION_GRAPH_THREAD: &str = "flink-akka.actor.default-dispatcher-2";

/// The resource type the ARN of a log STREAM names its group under, and the type it names
/// the stream itself under: `arn:<partition>:logs:<region>:<account>:log-group:<group>:log-stream:<stream>`.
const LOG_GROUP_RESOURCE_TYPE: &str = "log-group";
const LOG_STREAM_INFIX: &str = ":log-stream:";

/// The Region, the log group and the log stream a `CloudWatchLoggingOption$LogStreamARN`
/// names, or `None` for a value that names no log stream.
///
/// Read through the shared ARN parse, so this service reads a caller-supplied ARN exactly as
/// every other one does. The Region is the one the ARN carries — a stream is written where
/// CloudWatch Logs holds it — and a group name is held to what CloudWatch Logs can hold
/// ([`::service_common::cloudwatch_logs::is_log_group_name`]), so a destination of another
/// kind resolves nothing and its events are reported as not delivered rather than written
/// somewhere nobody named.
fn log_stream_reference(log_stream_arn: &str) -> Option<(String, String, String)> {
    let arn = ::service_common::arn::parse(log_stream_arn)?;
    let resource = ::service_common::arn::resource_id_of_type(log_stream_arn, LOG_GROUP_RESOURCE_TYPE)?;
    let (group, stream) = resource.split_once(LOG_STREAM_INFIX)?;
    if !::service_common::cloudwatch_logs::is_log_group_name(group) || stream.is_empty() {
        return None;
    }
    Some((
        arn.region.to_string(),
        group.to_string(),
        stream.to_string(),
    ))
}

impl ComAmazonawsKinesisanalyticsv2Kinesisanalytics20180523State {
    /// A fresh Apache Flink job id: the 32-character hex form a `JobID` is written in.
    ///
    /// Unique by the same construction every server-assigned id of this store is
    /// ([`Self::mint_id`]): the digest covers a monotonically increasing sequence number, so
    /// no two runs of one store carry the same id.
    pub fn mint_job_id(&mut self) -> String {
        self.id_sequence += 1;
        let nanos = ::std::time::SystemTime::now()
            .duration_since(::std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        super::digest_hex(&format!("{JOB_ID_SEED}:{}:{nanos}", self.id_sequence))
    }

    /// Take one of the [`MAX_PUBLISHERS_IN_FLIGHT`] hand-over slots, or answer `false` when
    /// they are all taken.
    fn begin_job_log_publisher(&mut self) -> bool {
        if self.job_log_publishers >= MAX_PUBLISHERS_IN_FLIGHT {
            return false;
        }
        self.job_log_publishers += 1;
        true
    }

    /// Give a hand-over slot back, however the hand-over ended.
    fn finish_job_log_publisher(&mut self) {
        self.job_log_publishers = self.job_log_publishers.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests;
