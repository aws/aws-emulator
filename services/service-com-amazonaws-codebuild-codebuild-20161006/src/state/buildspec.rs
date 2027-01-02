// SPDX-License-Identifier: CC0-1.0

//! The buildspec: the phases a build runs, and what running them answered.
//!
//! # The rule this module implements
//!
//! A build RUNS the commands its buildspec declares, phase by phase, and its terminal
//! `buildStatus` is what those commands answered: `SUCCEEDED` when every command of
//! every phase exited zero, and `FAILED` when one did not. `FAULT` is CodeBuild's
//! build-SYSTEM failure, so it is not what a build whose own commands failed reports.
//! Each phase's `phaseStatus` is the same answer for that phase's commands, and the failed
//! phase keeps its own `FAILED` status however the build goes on. WHAT a failure does to
//! the phases after it is decided by `on-failure` and by WHERE in the sequence the failing
//! phase sits: `CONTINUE` goes on to the next phase, however the failure came about and
//! however many phases have already failed, while `ABORT` — the default — ends the build at
//! a phase that PREPARES it ([`PREPARING_PHASES`]), so the phases after that one never ran
//! and the build reports none of them. From the BUILD phase on, a failure stops none of the
//! work CodeBuild does after that phase: the build's commands have run and what they wrote
//! is in its working tree, so the later command phases still run and the build still
//! packages what it produced. A phase's `finally` block runs after its commands whatever
//! they answered, and an `exit` ends the command BLOCK it was performed in — CodeBuild runs
//! each block in its own shell instance — so it ends neither the `finally` block after it
//! nor the phases after that.
//!
//! WHETHER a failing phase is the phase's last word is decided by the same directive: an
//! `on-failure` declaring a RETRY has the failing phase RE-RUN, as many times as the count
//! written after the directive ([`run_declared_phase`]), and the attempts run in the same
//! build environment, so a later one reads what the ones before it left. What the phase came
//! to is what its LAST attempt answered. A value naming no directive at all — any
//! unrecognised word — leaves the phase run once, exactly as a phase declaring no
//! `on-failure` is, while a retry count outside the published range
//! ([`RETRY_COUNT_RANGE`]) is a value that member does not take, so the specification
//! declaring one makes no build.
//!
//! A build that ran its commands then does its own finishing work whether they succeeded
//! or failed: what it produced is put where its artifacts say and the build reports an
//! `UPLOAD_ARTIFACTS` phase for it, so a build its own build phase FAILED uploads what it
//! did produce — a `finally` block's output among it — exactly as a successful one does.
//! That transfer is the object store's half of the run and is
//! performed by [`super::build_run`], which calls [`run_commands`] and then
//! [`finish_build`] with what the transfer answered: this module decides nothing about
//! where an artifact went. Nor does it decide what the build's `reports` sections came to:
//! this reading only states which files each of them declared and in what format, and
//! [`super::build_reports`] reads the runs out of those files.
//!
//! Each phase a build reports occupies the time ITS OWN commands took, and the build's
//! window is the one every phase window lies inside: that is the clock [`BuildClock`]
//! keeps, and it is also what ends a build whose execution timeout fell due while a phase
//! was still running — the phase that was running then is the one that `TIMED_OUT`.
//!
//! The buildspec is YAML, read through the one bounded parse this crate reads a
//! buildspec with ([`super::batchspec::buildspec_document`]), and its command lines are
//! run by the build environment's shell ([`super::build_shell`]) — which performs, beside
//! its own utilities, the programs of the runtimes the install phase's `runtime-versions`
//! selected ([`super::runtime_versions`]). That environment is the build's EFFECTIVE one:
//! the commands run inside the image it names, so the variable naming that image and the
//! files the image presents are what they see of it ([`super::build_image`]). A build whose buildspec cannot be read has no
//! phase to run: the source-download phase fails, and what it reports is what the reading
//! answered — the YAML parser's own diagnostic for a buildspec that is not YAML, and
//! CodeBuild's `YAML_FILE_ERROR` classification for a buildspec there was none of to parse.
//! A build whose runtime selection the environment cannot satisfy has none either, and that
//! same phase reports what CodeBuild states about the selection
//! ([`runtime_install_context`]) — as does a build whose own SOURCE could not be obtained
//! ([`BuildSeed::source_failure`]).
//!
//! A value the specification's own `env` block declares as a REFERENCE to another service's
//! store may itself name one of the build's environment variables, which are in place before
//! that reference is resolved: what it names is the value that variable holds
//! ([`declared_references`] substitutes it), and what the reference is then WORTH is the
//! owning service's answer ([`super::build_secrets`]).

use std::collections::BTreeMap;

use super::batchspec::{buildspec_document, mapping_get, scalar_string, UnreadableBuildspec};
use super::build_image::{image_files, BUILD_IMAGE_VARIABLE};
use super::build_reports::ReportDeclaration;
use super::build_shell::BuildShell;
use super::runtime_versions::{install_runtimes, RuntimeInstallFailure};
use super::{finished_phase, open_phase};
use crate::ops::types::{Build, BuildPhase, ExportedEnvironmentVariable, PhaseContext};

/// `StatusType` values a build and its phases report.
pub const BUILD_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// See [`BUILD_STATUS_SUCCEEDED`].
pub const BUILD_STATUS_FAILED: &str = "FAILED";

/// The `StatusType` a build CodeBuild itself could not carry to an outcome reports
/// (`smithy_query(query="shape",shape="StatusType")`: SUCCEEDED, FAILED, FAULT, TIMED_OUT,
/// IN_PROGRESS, STOPPED). It is the outcome of a build neither the client's own declaration
/// nor its commands decided: the service did not get the build to an answer
/// ([`run_faulted`]).
pub const BUILD_STATUS_FAULT: &str = "FAULT";

/// The `StatusType` the phase a build's EXECUTION timeout ended reports
/// (`smithy_query(query="shape",shape="StatusType")`: SUCCEEDED, FAILED, FAULT, TIMED_OUT,
/// IN_PROGRESS, STOPPED, documented on `BuildPhase$phaseStatus` as "the build phase timed
/// out"). The build itself is `FAILED`: the scalar `TIMED_OUT` is the outcome of a build
/// that never left the queue at all, whose own wait is `queuedTimeoutInMinutes`.
const PHASE_STATUS_TIMED_OUT: &str = "TIMED_OUT";

/// `BuildPhaseType` values, in the order a build reaches them.
const PHASE_SUBMITTED: &str = "SUBMITTED";
/// See [`PHASE_SUBMITTED`].
const PHASE_QUEUED: &str = "QUEUED";
/// See [`PHASE_SUBMITTED`].
const PHASE_PROVISIONING: &str = "PROVISIONING";
/// See [`PHASE_SUBMITTED`].
const PHASE_DOWNLOAD_SOURCE: &str = "DOWNLOAD_SOURCE";
/// See [`PHASE_SUBMITTED`].
const PHASE_UPLOAD_ARTIFACTS: &str = "UPLOAD_ARTIFACTS";
/// See [`PHASE_SUBMITTED`].
const PHASE_FINALIZING: &str = "FINALIZING";
/// See [`PHASE_SUBMITTED`].
const PHASE_COMPLETED: &str = "COMPLETED";

/// The phases a build RUNS the commands of, as the `BuildPhaseType` each is reported by
/// paired with the buildspec key that declares it, in the order CodeBuild runs them.
///
/// From the buildspec reference's `phases` sequence: `install`, `pre_build`, `build` and
/// `post_build` are the phases whose `commands` the build runs. Every build runs ALL FOUR
/// and reports every one it reached, whether or not the buildspec declares that key: a
/// phase that declares nothing runs no command, so it succeeds — it is still a phase the
/// build went through.
const COMMAND_PHASES: [(&str, &str); 4] = [
    ("install", "INSTALL"),
    ("pre_build", "PRE_BUILD"),
    ("build", "BUILD"),
    ("post_build", "POST_BUILD"),
];

/// The command phases that run BEFORE the build phase, as the `BuildPhaseType` each is
/// reported by: the ones whose failure ends the build when the buildspec declares no
/// `on-failure` for them.
///
/// `on-failure: ABORT` "aborts the build" wherever it is declared, so a phase that DECLARES
/// it ends the build at that phase whichever one it is ([`DeclaredPhase::ends_the_build`]).
/// What a phase that declares NOTHING does depends on where it is: `install` and `pre_build`
/// only PREPARE the build, so a build that failed to install what it needs or to get ready
/// has nothing left to run and nothing it produced, and CodeBuild stops there. Once the build
/// phase has run, the commands have produced whatever they produced, and the work CodeBuild
/// does after that phase still happens: `post_build` runs after a failing build phase — which
/// is what the build environment's documented `CODEBUILD_BUILD_SUCCEEDING` ("whether the
/// current build is succeeding") is there for a command of that phase to read — and the
/// build's own artifact upload packages what the commands wrote.
const PREPARING_PHASES: [&str; 2] = ["INSTALL", "PRE_BUILD"];

/// Whether a FAILING phase reported as `phase_type` ends the build when its buildspec
/// declares no `on-failure` for it ([`PREPARING_PHASES`]).
fn failure_ends_the_build(phase_type: &str) -> bool {
    PREPARING_PHASES.contains(&phase_type)
}

/// The `PhaseContext$statusCode` CodeBuild reports when the buildspec itself could not
/// be read, and the two readings that carry it.
const YAML_FILE_ERROR: &str = "YAML_FILE_ERROR";

/// What CodeBuild states when the build has no buildspec to run at all: the project
/// carries none inline, so the specification would have to come from a source tree, and
/// this build environment fetches none.
const NO_YAML_FILE_MESSAGE: &str = "YAML file does not exist";

/// What CodeBuild states when the buildspec is there, parses, and is still not the
/// document a build runs — it holds no mapping, or it is outside the bounds this crate
/// reads a buildspec in. A document the PARSER refused is not this: the parser's own
/// diagnostic is what the phase reports for that, unclassified.
const UNREADABLE_YAML_MESSAGE: &str = "Unable to parse YAML file";

/// The `PhaseContext$statusCode` a phase whose command failed reports.
const COMMAND_EXECUTION_ERROR: &str = "COMMAND_EXECUTION_ERROR";

/// The `contexts` a phase that reached its end with NOTHING to report carries.
///
/// A build's phases each carry a `contexts` list "especially to help troubleshoot a failed
/// build", and the list is there whether or not the phase had anything to put in it: a
/// phase with nothing to report carries one context whose `statusCode` and `message` are
/// both empty, so a client walking `contexts` reads an empty report rather than an absent
/// one. The two phases before the environment exists — the build having been submitted and
/// its wait in the queue — are not phases of the build environment and carry none
/// ([`leading_phases`]), and neither does the terminal marker phase, which has not ended.
fn empty_contexts() -> Option<Vec<PhaseContext>> {
    Some(vec![PhaseContext {
        status_code: Some(String::new()),
        message: Some(String::new()),
    }])
}

/// `contexts` for a phase that ended: what it reported, or the empty report of a phase
/// that had nothing to report ([`empty_contexts`]).
fn phase_contexts(reported: Option<PhaseContext>) -> Option<Vec<PhaseContext>> {
    match reported {
        Some(context) => Some(vec![context]),
        None => empty_contexts(),
    }
}

/// What CodeBuild states as the reason a phase's command failed: the command it ran and
/// the status that command exited with.
fn command_failure_message(command: &str, status: i32) -> String {
    format!("Error while executing command: {command}. Reason: exit status {status}")
}

/// What the phase that was RUNNING when the build's execution timeout fell due reports: the
/// build did not get marked as completed inside the wait it was given, so CodeBuild ended it
/// there.
///
/// `minutes` is the wait that build was given, which is the one variable part of it
/// (`Build$timeoutInMinutes`, "How long, in minutes, from 5 to 2160 (36 hours), for
/// CodeBuild to wait before timing out this build if it does not get marked as completed").
/// AWS publishes no sentence for the condition, so this states it in this service's own
/// terms, and classifies it with no status code: the phase's own `TIMED_OUT` status is what
/// says which condition it was.
fn timed_out_context(minutes: i32) -> PhaseContext {
    PhaseContext {
        status_code: None,
        message: Some(format!(
            "The build was not completed within the build timeout of {minutes} minutes, so \
             AWS CodeBuild ended it"
        )),
    }
}

/// The buildspec's `env/variables` key: "variables … you want to make available".
const ENV_KEY: &str = "env";
/// See [`ENV_KEY`].
const VARIABLES_KEY: &str = "variables";
/// See [`ENV_KEY`]: "the variables whose values you want to export".
const EXPORTED_VARIABLES_KEY: &str = "exported-variables";
/// See [`ENV_KEY`]: the `parameter-store` block, whose each entry's "key is the name you use
/// later in your build commands to refer to this custom environment variable, and value is the
/// name of the custom environment variable stored in Amazon EC2 Systems Manager Parameter
/// Store" — so a variable declared here names a PARAMETER rather than carrying a value.
const PARAMETER_STORE_KEY: &str = "parameter-store";
/// See [`ENV_KEY`]: the `secrets-manager` block, whose each entry's key is "the environment
/// variable you want to set" and whose value names the secret it is read from — the Secrets
/// Manager sibling of [`PARAMETER_STORE_KEY`].
const SECRETS_MANAGER_KEY: &str = "secrets-manager";
/// See [`ENV_KEY`]: the `shell` "the commands in the buildspec file" are run with.
const SHELL_KEY: &str = "shell";

/// The `env/shell` value that selects bash, the one shell a Linux build image provides
/// beside the default `/bin/sh` (the buildspec reference's supported shells for Linux are
/// `bash` and `/bin/sh`).
const BASH_SHELL: &str = "bash";

/// The variable bash publishes its own version in, which is how a command tells the shell it
/// is running under: set for a build whose buildspec selected that shell, to the version the
/// build image ships ([`super::build_image::bash_version`]), and unset for a build that runs
/// under the default shell, where there is no bash to publish one.
const BASH_VERSION_VARIABLE: &str = "BASH_VERSION";

/// The prefix of the variable CodeBuild publishes a SECONDARY source's directory in:
/// `CODEBUILD_SRC_DIR_<sourceIdentifier>`, "the directory path that CodeBuild uses for the
/// secondary source" — one per secondary source the build was given, holding the directory
/// that source was unpacked into.
const SECONDARY_SOURCE_DIRECTORY_PREFIX: &str = "CODEBUILD_SRC_DIR_";

/// The variable CodeBuild publishes the PRIMARY source's directory in: "CODEBUILD_SRC_DIR —
/// the directory path that CodeBuild uses for the build", which is the directory the build's
/// commands run in and the one a relative path of the buildspec is resolved against.
const SOURCE_DIRECTORY_VARIABLE: &str = "CODEBUILD_SRC_DIR";

/// The buildspec's `phases` key, and the members of a phase this reading uses.
const PHASES_KEY: &str = "phases";
/// See [`PHASES_KEY`].
const COMMANDS_KEY: &str = "commands";
/// See [`PHASES_KEY`]: the `install` phase's "runtime-versions … specify the runtime and
/// version".
const RUNTIME_VERSIONS_KEY: &str = "runtime-versions";
/// The buildspec key of the phase `runtime-versions` is declared in.
const INSTALL_PHASE_KEY: &str = "install";
/// See [`PHASES_KEY`]: "on-failure … ABORT … CONTINUE".
const ON_FAILURE_KEY: &str = "on-failure";
/// See [`PHASES_KEY`]: a phase's `finally` block, whose "commands … are run after commands
/// in the commands block" and "are run even if a command in the commands block fails".
const FINALLY_KEY: &str = "finally";
/// The buildspec's `artifacts` key, whose `files` are "the locations … that contain the
/// build output artifacts".
const ARTIFACTS_KEY: &str = "artifacts";
/// See [`ARTIFACTS_KEY`]: "the locations of the build output artifacts in the build
/// environment".
const FILES_KEY: &str = "files";
/// See [`ARTIFACTS_KEY`]: the "directory, relative to the original build location, that
/// CodeBuild uses to determine which files … to include in the build output artifact".
const BASE_DIRECTORY_KEY: &str = "base-directory";
/// See [`ARTIFACTS_KEY`]: "if set to yes … the build artifact's paths are discarded and all
/// files are placed in the root".
const DISCARD_PATHS_KEY: &str = "discard-paths";
/// See [`ARTIFACTS_KEY`]: the paths, relative to the same build location `files` is matched
/// under, that are EXCLUDED from the build output artifact — the complement of `files`.
const EXCLUDE_PATHS_KEY: &str = "exclude-paths";
/// See [`ARTIFACTS_KEY`]: the artifacts "identified by an artifact identifier" each of the
/// build's secondary destinations takes its files from.
const SECONDARY_ARTIFACTS_KEY: &str = "secondary-artifacts";
/// See [`ARTIFACTS_KEY`]: the `name` the section declares for the artifact, which NAMES the
/// destination of a build that asked for the buildspec to name it
/// (`super::named_as_declared`).
const ARTIFACT_NAME_KEY: &str = "name";
/// The buildspec's `reports` key, whose sections each declare "the report group name or
/// ARN" one of the build's reports belongs to.
const REPORTS_KEY: &str = "reports";
/// See [`REPORTS_KEY`]: "the format of the report file" a report's declared files are in.
const FILE_FORMAT_KEY: &str = "file-format";
/// The buildspec's `cache` key, whose `paths` are "the locations … that CodeBuild uses to
/// upload and download the cache".
const CACHE_KEY: &str = "cache";
/// See [`CACHE_KEY`].
const PATHS_KEY: &str = "paths";
/// The `on-failure` values a phase declares: `ABORT` ends the build at that phase, and
/// `CONTINUE` goes on to the next one.
const ON_FAILURE_CONTINUE: &str = "CONTINUE";
/// See [`ON_FAILURE_CONTINUE`].
const ON_FAILURE_ABORT: &str = "ABORT";
/// See [`ON_FAILURE_CONTINUE`]: `RETRY` RE-RUNS the phase whose command failed before the
/// build goes on, as many times as the count written after the directive
/// ([`RETRY_COUNT_SEPARATOR`]).
const ON_FAILURE_RETRY: &str = "RETRY";
/// What a retry directive writes its count after: `RETRY-2` declares the directive and the
/// two re-runs it allows.
const RETRY_COUNT_SEPARATOR: char = '-';
/// How many times a retry directive that writes NO count re-runs the failing phase, so the
/// phase may run twice: recorded behaviour of a bare `RETRY`.
const DEFAULT_RETRY_COUNT: u32 = 1;
/// The counts a retry directive may write: recorded behaviour — a count of 99 is accepted
/// while one of 100 is out of range, and a retry that re-runs the phase no times re-runs
/// nothing, so the accepted counts begin at one.
const RETRY_COUNT_RANGE: ::std::ops::RangeInclusive<u32> = 1..=99;
/// The value a buildspec's boolean members are declared ON with, beside YAML's own `true`
/// — `discard-paths: yes`, as the buildspec reference writes it.
const YES: &str = "yes";

/// The buildspec's `version` key, "the buildspec version" the document is written to.
const VERSION_KEY: &str = "version";

/// The buildspec version whose phases run their commands in ONE shell: under version 0.2 all
/// the commands of a phase run in the same shell instance, so a variable one of them exported
/// and a directory it entered are there for the ones after it, while under version 0.1 each
/// command runs in a separate instance of the build environment's shell and neither carries.
///
/// Documented at build-spec-ref / build-env-ref-cmd and recorded behaviour; a specification
/// that declares NO version at all is read as the current one, which is this.
const SHARED_SHELL_VERSION: &str = "0.2";

/// Whether `read`'s phases run their commands in one shell ([`SHARED_SHELL_VERSION`]) rather
/// than each in a shell of its own.
fn shares_one_shell(read: &Buildspec) -> bool {
    read.version
        .as_deref()
        .map(str::trim)
        .is_none_or(|version| version == SHARED_SHELL_VERSION)
}

/// The `EnvironmentVariable$type` whose value IS the value the build sees. The other
/// two name a parameter or a secret the build would resolve through another service,
/// which this reading does not do, so a variable of those types sets nothing here.
///
/// Read by the SANDBOX's session too ([`super::sandbox_shell`]), which gives its commands
/// the same environment variables under the same rule.
pub(super) const PLAINTEXT_VARIABLE_TYPE: &str = "PLAINTEXT";

/// One variable a buildspec's `env` block declares as a REFERENCE to a value another service
/// holds, rather than as the value itself: the name the build reads it under, the
/// `EnvironmentVariableType` the block it was declared in states, and what that block's value
/// names in the owning service's store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredReference {
    /// "the name you use later in your build commands to refer to this custom environment
    /// variable".
    pub name: String,
    /// The `EnvironmentVariableType` of the block that declared it — the same types an
    /// `EnvironmentVariable` of the API carries, so one pass resolves both
    /// ([`super::build_secrets`]).
    pub variable_type: String,
    /// What the declaration names in that type's own store: a parameter's name, or a secret's
    /// reference with its selectors.
    pub reference: String,
}

/// A buildspec as the parts of it a build runs.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Buildspec {
    /// The `env/variables` the buildspec declares, in declaration order.
    pub variables: Vec<(String, String)>,
    /// The variables the buildspec's `env` block declares as references to another service's
    /// value (`env/parameter-store`, `env/secrets-manager`), in declaration order: what each
    /// one is WORTH is resolved for the build before its commands run, exactly as a variable
    /// of the same type on the project's environment is ([`super::build_secrets`]).
    pub references: Vec<DeclaredReference>,
    /// The names in `env/exported-variables`, whose values the build reports once it
    /// has run.
    pub exported_variables: Vec<String>,
    /// The runtimes the install phase's `runtime-versions` selects, as the runtime and the
    /// version each entry names, in declaration order.
    pub runtime_versions: Vec<(String, String)>,
    /// The four phases a build runs the commands of, in the order it runs them — present
    /// for each whether or not the document declares it ([`COMMAND_PHASES`]).
    pub phases: Vec<DeclaredPhase>,
    /// The `artifacts` section, which is what says WHICH files of the build's working tree
    /// the declared artifact is made of — `None` when the buildspec declares none at all.
    pub artifacts: Option<ArtifactDeclaration>,
    /// The `artifacts/secondary-artifacts` sections, by the artifact identifier each is
    /// declared under, which is what addresses one of the build's secondary destinations.
    pub secondary_artifacts: BTreeMap<String, ArtifactDeclaration>,
    /// The `cache/paths` the buildspec declares, which is what a build carries over into
    /// the next build of the same project.
    pub cache_paths: Vec<String>,
    /// The `reports` sections the buildspec declares, by the report group each one names —
    /// which is what makes a build mint a report run per group ([`super::build_reports`]).
    pub reports: BTreeMap<String, ReportDeclaration>,
    /// The `env/shell` the phases' commands are run with — `None` for a buildspec that
    /// selects none, whose commands run under the build environment's default shell.
    pub shell: Option<String>,
    /// The buildspec `version` the document declares — `None` for one that declares none.
    /// It is what decides whether a phase's commands SHARE a shell ([`SHARED_SHELL_VERSION`]).
    pub version: Option<String>,
}

/// One phase of a buildspec: the `BuildPhaseType` it is reported as, the command lines
/// it declares, and whether a failure of one of them ends the build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredPhase {
    /// The modelled `BuildPhaseType` this phase is reported as.
    pub phase_type: &'static str,
    /// The command lines this phase declares, in declaration order.
    pub commands: Vec<String>,
    /// The command lines the phase's `finally` block declares, in declaration order:
    /// "the commands in a finally block are run even if a command in the commands block
    /// fails".
    pub finally: Vec<String>,
    /// Whether a failing command of this phase ENDS the build, so the phases after it never
    /// ran: what the phase's own `on-failure` declared — `ABORT` ends it and `CONTINUE` goes
    /// on — and, for a phase that declares neither, where in the sequence the phase sits
    /// ([`PREPARING_PHASES`]).
    pub ends_the_build: bool,
    /// How many times a FAILING attempt of this phase is re-run before what the phase came to
    /// is settled: the count the phase's own `on-failure` retry directive declared
    /// ([`ON_FAILURE_RETRY`]), and zero for a phase that declares no retry, which runs once.
    pub retries: u32,
}

/// What a phase's `on-failure` DECLARES happens when one of its commands fails.
///
/// The value is read as the directive it names, and a value naming none of them declares
/// nothing at all — recorded behaviour: a phase whose `on-failure` carries an unrecognised
/// value is run exactly as a phase that declares no `on-failure` is. A retry directive whose
/// COUNT is a number is the one value read further: the count has a published range, and a
/// count outside it is a value that member does not take at all
/// ([`on_failure_directive`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OnFailure {
    /// `ABORT` "aborts the build" at the phase that declared it.
    Abort,
    /// `CONTINUE` goes on to the phase after it.
    Continue,
    /// `RETRY` re-runs the failing phase, this many times.
    Retry(u32),
}

/// The directive the `on-failure` value `declared` names, `Ok(None)` for a value that names
/// none ([`OnFailure`]), and `Err` for a retry count the directive may not write.
///
/// The directive words are compared without regard to case, as the other words of a
/// buildspec are ([`read_buildspec`]), and a retry directive's count is the number written
/// after it: `RETRY` alone re-runs the failing phase [`DEFAULT_RETRY_COUNT`] time and
/// `RETRY-<n>` re-runs it `n` times. A count that is no number at all leaves the value naming
/// no directive, as any other unrecognised word does; a count that IS a number and lies
/// outside [`RETRY_COUNT_RANGE`] is answered here as the out-of-range count it is — recorded
/// behaviour: a build whose phase declares one is REFUSED rather than run, while the same
/// phase declaring the largest accepted count runs.
fn on_failure_directive(declared: &str) -> Result<Option<OnFailure>, u32> {
    let declared = declared.trim();
    if declared.eq_ignore_ascii_case(ON_FAILURE_ABORT) {
        return Ok(Some(OnFailure::Abort));
    }
    if declared.eq_ignore_ascii_case(ON_FAILURE_CONTINUE) {
        return Ok(Some(OnFailure::Continue));
    }
    let (directive, count) = match declared.split_once(RETRY_COUNT_SEPARATOR) {
        Some((directive, count)) => (directive, Some(count)),
        None => (declared, None),
    };
    if !directive.eq_ignore_ascii_case(ON_FAILURE_RETRY) {
        return Ok(None);
    }
    let Some(count) = count else {
        return Ok(Some(OnFailure::Retry(DEFAULT_RETRY_COUNT)));
    };
    let Ok(count) = count.trim().parse::<u32>() else {
        return Ok(None);
    };
    if !RETRY_COUNT_RANGE.contains(&count) {
        return Err(count);
    }
    Ok(Some(OnFailure::Retry(count)))
}

/// What the phase that reads the specification reports for a phase declaring a retry count
/// the directive may not write: the count it declared, the phase that declared it, and the
/// counts a retry directive takes.
///
/// `phase` is the buildspec's own key for that phase (`build`), which is how a buildspec
/// names it. AWS publishes no sentence for the condition, so it states the condition in this
/// service's own terms, with the count and the phase taken from the specification and the
/// range from [`RETRY_COUNT_RANGE`].
fn invalid_retry_count_message(phase: &str, count: u32) -> String {
    format!(
        "Invalid on-failure retry count {count} in phase {phase}. The retry count must be \
         between {} and {}",
        RETRY_COUNT_RANGE.start(),
        RETRY_COUNT_RANGE.end()
    )
}

/// What one of a build's artifact destinations is made of, as the buildspec declares it:
/// which files of the working tree, and under which path each is stored.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ArtifactDeclaration {
    /// The `files` patterns, in declaration order.
    pub files: Vec<String>,
    /// The `base-directory` the patterns are matched under, and which is itself not part
    /// of the artifact — `None` when the patterns are matched from the build's own root.
    pub base_directory: Option<String>,
    /// Whether `discard-paths` asks for every matched file to be stored at the root of the
    /// artifact rather than under the path it was produced at.
    pub discard_paths: bool,
    /// The `exclude-paths` patterns, in declaration order: a file `files` names and one of
    /// these matches is no part of the artifact. Empty when the section excludes nothing.
    pub exclude_paths: Vec<String>,
    /// The `name` the section declares for the artifact, with the variables it writes already
    /// substituted ([`artifact_names_at_build_time`]) — `None` when the section declares none,
    /// or declares one that came to nothing. It is the name the artifact is STORED under
    /// wherever the destination asked for the buildspec to name it
    /// (`super::named_as_declared`).
    pub name: Option<String>,
}

/// Read `buildspec` as the phases a build runs, or WHY it could not be read: what the
/// YAML parser answered about a text that is not YAML, and [`UnreadableBuildspec::NotRead`]
/// for one this crate does not read inside the bounds it parses a buildspec in.
///
/// A readable buildspec that declares no `phases`, or a phase that declares no
/// `commands`, declares no command: the build then has nothing to run in that phase,
/// which is a phase that runs to success rather than one that failed.
pub fn read_buildspec(buildspec: &str) -> Result<Buildspec, UnreadableBuildspec> {
    let document = buildspec_document(buildspec)?;
    let root = document.as_hash().ok_or(UnreadableBuildspec::NotRead)?;
    let mut read = Buildspec {
        artifacts: mapping_get(root, ARTIFACTS_KEY)
            .and_then(::yaml_rust2::Yaml::as_hash)
            .map(read_artifacts),
        // The specification's own version, which is what decides how its phases are RUN
        // ([`shares_one_shell`]). Read as a scalar, so the same version written as a number,
        // as a string or in quotes is the same version.
        version: mapping_get(root, VERSION_KEY).and_then(scalar_string),
        ..Buildspec::default()
    };
    // A buildspec that declares an `artifacts` section this reading finds no mapping in
    // still declares one: what it names is read as nothing rather than as absent.
    if read.artifacts.is_none() && mapping_get(root, ARTIFACTS_KEY).is_some() {
        read.artifacts = Some(ArtifactDeclaration::default());
    }
    if let Some(artifacts) = mapping_get(root, ARTIFACTS_KEY).and_then(::yaml_rust2::Yaml::as_hash)
    {
        if let Some(secondary) =
            mapping_get(artifacts, SECONDARY_ARTIFACTS_KEY).and_then(::yaml_rust2::Yaml::as_hash)
        {
            for (identifier, declared) in secondary {
                let Some(identifier) = identifier.as_str() else {
                    continue;
                };
                let Some(declared) = declared.as_hash() else {
                    continue;
                };
                read.secondary_artifacts
                    .insert(identifier.to_string(), read_artifacts(declared));
            }
        }
    }
    // Each `reports` section declares WHICH files of the working tree hold that group's
    // results and the format they are in; which files those are is the same selection an
    // `artifacts` section declares, so it is read the same way.
    if let Some(reports) = mapping_get(root, REPORTS_KEY).and_then(::yaml_rust2::Yaml::as_hash) {
        for (group, declared) in reports {
            let Some(group) = scalar_string(group) else {
                continue;
            };
            let Some(declared) = declared.as_hash() else {
                continue;
            };
            read.reports.insert(
                group,
                ReportDeclaration {
                    files: read_artifacts(declared),
                    file_format: mapping_get(declared, FILE_FORMAT_KEY).and_then(scalar_string),
                },
            );
        }
    }
    if let Some(cache) = mapping_get(root, CACHE_KEY).and_then(::yaml_rust2::Yaml::as_hash) {
        if let Some(paths) = mapping_get(cache, PATHS_KEY).and_then(::yaml_rust2::Yaml::as_vec) {
            read.cache_paths = paths.iter().filter_map(scalar_string).collect();
        }
    }
    if let Some(env) = mapping_get(root, ENV_KEY).and_then(::yaml_rust2::Yaml::as_hash) {
        if let Some(variables) =
            mapping_get(env, VARIABLES_KEY).and_then(::yaml_rust2::Yaml::as_hash)
        {
            read.variables = variables
                .iter()
                .filter_map(|(name, value)| {
                    Some((name.as_str()?.to_string(), scalar_string(value)?))
                })
                .collect();
        }
        // The two blocks whose entries name a value another service holds. The TYPE the block
        // states is the one the same reference carries on the API's own `EnvironmentVariable`,
        // so a buildspec-declared reference is resolved by the one pass that resolves those.
        for (key, variable_type) in [
            (
                PARAMETER_STORE_KEY,
                super::build_parameters::PARAMETER_STORE_VARIABLE_TYPE,
            ),
            (
                SECRETS_MANAGER_KEY,
                super::build_secrets::SECRETS_MANAGER_VARIABLE_TYPE,
            ),
        ] {
            let Some(declared) = mapping_get(env, key).and_then(::yaml_rust2::Yaml::as_hash) else {
                continue;
            };
            read.references
                .extend(declared.iter().filter_map(|(name, reference)| {
                    Some(DeclaredReference {
                        name: name.as_str()?.to_string(),
                        variable_type: variable_type.to_string(),
                        reference: scalar_string(reference)?,
                    })
                }));
        }
        if let Some(exported) =
            mapping_get(env, EXPORTED_VARIABLES_KEY).and_then(::yaml_rust2::Yaml::as_vec)
        {
            read.exported_variables = exported.iter().filter_map(scalar_string).collect();
        }
        read.shell = mapping_get(env, SHELL_KEY)
            .and_then(scalar_string)
            .map(|shell| shell.trim().to_string())
            .filter(|shell| !shell.is_empty());
    }
    // Every one of the four phases is read, whether or not the document declares it: the
    // build RUNS all four ([`COMMAND_PHASES`]), and a phase the buildspec says nothing
    // about is one that runs no command.
    let declared = mapping_get(root, PHASES_KEY).and_then(::yaml_rust2::Yaml::as_hash);
    for (key, phase_type) in COMMAND_PHASES {
        let phase = declared
            .and_then(|phases| mapping_get(phases, key))
            .and_then(::yaml_rust2::Yaml::as_hash);
        let commands = phase
            .and_then(|phase| mapping_get(phase, COMMANDS_KEY))
            .and_then(::yaml_rust2::Yaml::as_vec)
            .map(|listed| listed.iter().filter_map(scalar_string).collect())
            .unwrap_or_default();
        // What a failure of this phase does: the directive the buildspec declared, and — for
        // a phase that declares none — the default for a phase in that position
        // ([`PREPARING_PHASES`]). A retry directive re-runs the failing phase and leaves what
        // its failure does to the phases AFTER it to that same default, since the phase
        // declared neither `ABORT` nor `CONTINUE`.
        let declared_on_failure = phase
            .and_then(|phase| mapping_get(phase, ON_FAILURE_KEY))
            .and_then(scalar_string);
        let directive = match declared_on_failure.as_deref().map(on_failure_directive) {
            // A count the directive may not write is a value that member does not take, so
            // there is no build to make of this specification at all.
            Some(Err(count)) => {
                return Err(UnreadableBuildspec::Invalid(invalid_retry_count_message(
                    key, count,
                )))
            }
            Some(Ok(directive)) => directive,
            None => None,
        };
        let ends_the_build = match directive {
            Some(OnFailure::Abort) => true,
            Some(OnFailure::Continue) => false,
            Some(OnFailure::Retry(_)) | None => failure_ends_the_build(phase_type),
        };
        let retries = match directive {
            Some(OnFailure::Retry(count)) => count,
            _ => 0,
        };
        if key == INSTALL_PHASE_KEY {
            if let Some(runtimes) = phase
                .and_then(|phase| mapping_get(phase, RUNTIME_VERSIONS_KEY))
                .and_then(::yaml_rust2::Yaml::as_hash)
            {
                read.runtime_versions = runtimes
                    .iter()
                    .filter_map(|(runtime, version)| {
                        Some((runtime.as_str()?.to_string(), scalar_string(version)?))
                    })
                    .collect();
            }
        }
        read.phases.push(DeclaredPhase {
            phase_type,
            commands,
            finally: phase
                .and_then(|phase| mapping_get(phase, FINALLY_KEY))
                .and_then(::yaml_rust2::Yaml::as_vec)
                .map(|listed| listed.iter().filter_map(scalar_string).collect())
                .unwrap_or_default(),
            ends_the_build,
            retries,
        });
    }
    Ok(read)
}

/// One `artifacts` (or `secondary-artifacts/<identifier>`) section, as the files it names
/// and where they are stored.
fn read_artifacts(declared: &::yaml_rust2::yaml::Hash) -> ArtifactDeclaration {
    ArtifactDeclaration {
        files: declared_patterns(mapping_get(declared, FILES_KEY)),
        base_directory: mapping_get(declared, BASE_DIRECTORY_KEY)
            .and_then(scalar_string)
            .map(|directory| directory.trim().trim_matches('/').to_string())
            .filter(|directory| !directory.is_empty()),
        discard_paths: declared_on(mapping_get(declared, DISCARD_PATHS_KEY)),
        // Read exactly as `files` is, down to a single scalar naming one pattern: the two
        // members are the same kind of path list, one selecting and one excluding.
        exclude_paths: declared_patterns(mapping_get(declared, EXCLUDE_PATHS_KEY)),
        // A name of nothing but whitespace names nothing, the way every other written value
        // of a specification is read here.
        name: mapping_get(declared, ARTIFACT_NAME_KEY)
            .and_then(scalar_string)
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty()),
    }
}

/// A buildspec member that takes a list of PATH PATTERNS, as the patterns it names in
/// declaration order — the shared reading of such a member
/// ([`super::batchspec::declared_strings`]): the sequence it declares, or the single scalar
/// that names one pattern (`files: out.txt` names the same one file `files: [out.txt]` does).
fn declared_patterns(declared: Option<&::yaml_rust2::Yaml>) -> Vec<String> {
    super::batchspec::declared_strings(declared)
}

/// Whether a buildspec member that takes a yes/no answer is ON: `true` as YAML reads it,
/// or the `yes` the buildspec reference writes those members with.
fn declared_on(declared: Option<&::yaml_rust2::Yaml>) -> bool {
    match declared {
        Some(::yaml_rust2::Yaml::Boolean(answer)) => *answer,
        Some(other) => scalar_string(other).is_some_and(|written| {
            written.eq_ignore_ascii_case(YES) || written.eq_ignore_ascii_case("true")
        }),
        None => false,
    }
}

/// What the source-download phase reports about a buildspec it could not read.
///
/// A document the parser REFUSED is reported as the parser answered it — its own
/// diagnostic, unclassified, which is what names the construct and the line a caller has
/// to fix. CodeBuild's own `YAML_FILE_ERROR` classification is what it states about a
/// buildspec it could not obtain or make a specification of at all.
fn unreadable_context(unreadable: &UnreadableBuildspec) -> PhaseContext {
    match unreadable {
        UnreadableBuildspec::Diagnostic(diagnostic) => PhaseContext {
            status_code: None,
            message: Some(diagnostic.clone()),
        },
        UnreadableBuildspec::NotRead => yaml_file_error_context(UNREADABLE_YAML_MESSAGE),
        // A specification whose own values make no build carries the same classification as
        // one CodeBuild could not make a specification of, and states WHICH value it was.
        UnreadableBuildspec::Invalid(stated) => yaml_file_error_context(stated),
    }
}

/// The context CodeBuild's `YAML_FILE_ERROR` classification is reported with.
fn yaml_file_error_context(message: &str) -> PhaseContext {
    PhaseContext {
        status_code: Some(YAML_FILE_ERROR.to_string()),
        message: Some(message.to_string()),
    }
}

/// What the source-download phase reports about a runtime selection the build environment
/// could not satisfy.
///
/// A runtime NO build image has is the buildspec naming something that is not a runtime, so
/// it carries the same classification as a buildspec CodeBuild could not make a
/// specification of; a version of a known runtime the environment does not have is an
/// installation that could not be performed, which is reported as the command failure it is.
fn runtime_install_context(failure: &RuntimeInstallFailure) -> PhaseContext {
    match failure {
        RuntimeInstallFailure::UnknownRuntime(message) => yaml_file_error_context(message),
        RuntimeInstallFailure::UnknownVersion(message) => PhaseContext {
            status_code: Some(COMMAND_EXECUTION_ERROR.to_string()),
            message: Some(message.clone()),
        },
    }
}

/// What running a build answered: its terminal status, the phase it ends in, the phases
/// it reports and the variables its buildspec exported.
#[derive(Debug, Clone)]
pub struct BuildRun {
    /// The build's terminal `buildStatus`.
    pub status: String,
    /// The phases the build reports, in the order it reached them.
    pub phases: Vec<BuildPhase>,
    /// The variables the buildspec's `exported-variables` named and the build's session
    /// held a value for — `None` when it exported none.
    pub exported_variables: Option<Vec<ExportedEnvironmentVariable>>,
    /// Whether the build ENVIRONMENT was provisioned at all, which is what decides whether
    /// the build reports the environment it RAN IN
    /// ([`super::StoredBuild::record_run`]) — `false` for a build whose provisioning phase
    /// failed, since there was no environment for it to run in.
    pub environment_provisioned: bool,
    /// Epoch millis the build's LAST phase ended at, on the build's own clock
    /// ([`BuildClock`]): the instant the build itself ended, which is what its `endTime`
    /// reports and what every phase window it reports lies inside.
    pub ended_millis: i64,
}

/// What the build environment already holds when the build's phases run, and why the
/// source it would have run on could not be obtained.
///
/// A build's INPUT is the environment's to put there before the first command runs: the
/// source archive the build downloaded and the paths it restored from its cache are files
/// the commands then read. A source the environment could not obtain leaves the build
/// nothing to run at all, and what the phase that fetches it reports is why
/// ([`BuildSeed::source_failure`]).
#[derive(Debug, Default, Clone)]
pub struct BuildSeed {
    /// The files the environment holds, as `(path, contents)`.
    pub files: Vec<(String, String)>,
    /// What the source-download phase reports instead of running the build — `None` when
    /// there was a source to obtain, or none to obtain at all.
    pub source_failure: Option<PhaseContext>,
    /// The value the environment resolved for each variable that names a value another
    /// service holds ([`super::build_secrets`]), by the variable's own name: substituted for
    /// the reference when the session is given its variables.
    pub resolved_variables: BTreeMap<String, String>,
    /// The same, for the references the BUILDSPEC's own `env` block declares
    /// ([`Buildspec::references`]), kept apart from the ones the build's environment declares
    /// because the two sit at different levels of the precedence the session is given its
    /// variables in ([`session_variables`]).
    pub resolved_spec_variables: BTreeMap<String, String>,
}

/// What running one build's COMMANDS answered, before what they produced is put where the
/// build's artifacts say.
///
/// The run and the transfer are two steps because they answer to different things: what
/// the commands did is the build environment's answer, and where their output went is the
/// object store's ([`finish_build`] joins them into the phases the build reports).
#[derive(Debug, Clone)]
pub struct CommandRun {
    /// Whether any phase that ran failed.
    pub failed: bool,
    /// The phases the build reports so far, in the order it reached them.
    pub phases: Vec<BuildPhase>,
    /// Whether the build got far enough to have output to put anywhere. A build whose
    /// specification could not be read, or whose runtimes could not be installed, never
    /// reached its own finishing work, so it reports no upload phase at all — and neither
    /// does one that was ENDED before it ran its build phase ([`Self::aborted`]), since the
    /// work after that point was never attempted.
    pub reached_output: bool,
    /// Whether a failure in a phase that PREPARES the build ([`PREPARING_PHASES`]), or the
    /// build's execution timeout, ENDED the build: `on-failure: ABORT` (the default) stops
    /// the build at such a phase, and a build whose execution timeout fell due is ended at
    /// the phase that was running then, so every phase after it — the later buildspec phases
    /// and the upload of the build's artifacts — is one the build never attempted, and the
    /// build reports none of them. The build's own finishing work still runs, so
    /// [`finish_build`] still reports that.
    pub aborted: bool,
    /// The buildspec it ran, which is what declares WHICH files its artifacts and its
    /// cache are made of — `None` for a build that never got one.
    pub spec: Option<Buildspec>,
    /// The files the build's working tree holds now, as `(path, contents)` in path order.
    pub produced: Vec<(String, String)>,
    /// The LOG this run wrote, in the order it produced it: the runner's own lines about the
    /// phases it went through ([`super::build_log_lines`]) and, inside each phase, the line
    /// naming every command it ran there with what that command wrote
    /// ([`super::build_shell::BuildShell::take_written`]).
    pub written: Vec<String>,
    /// See [`BuildRun::exported_variables`].
    pub exported_variables: Option<Vec<ExportedEnvironmentVariable>>,
    /// Epoch millis the last phase that RAN ended at, on the build's own clock
    /// ([`BuildClock`]) — where the build's own finishing work then begins.
    pub ended_millis: i64,
}

/// The phases every build reports before its environment is provisioned: it was submitted,
/// and it waited in the queue until the instant the clock owed its run at.
fn leading_phases(start_millis: i64, due_millis: i64) -> Vec<BuildPhase> {
    vec![
        finished_phase(
            PHASE_SUBMITTED,
            BUILD_STATUS_SUCCEEDED,
            start_millis,
            start_millis,
            None,
        ),
        finished_phase(
            PHASE_QUEUED,
            BUILD_STATUS_SUCCEEDED,
            start_millis,
            due_millis,
            None,
        ),
    ]
}

/// What a build whose ENVIRONMENT could not be provisioned reports: the phase that provisions
/// it FAILED, carrying `context`, and no phase after it ran.
///
/// A build environment is provisioned before the build's source is fetched and before any
/// command of any phase runs, so a build that never got one has no `DOWNLOAD_SOURCE` phase, no
/// command phase and no finishing work: it reports the phases it reached and the terminal
/// marker, exports nothing, and puts nothing anywhere. What the variables its environment
/// could not be given are is [`super::build_secrets`]'s to answer.
pub fn environment_failure(start_millis: i64, due_millis: i64, context: PhaseContext) -> BuildRun {
    let mut phases = leading_phases(start_millis, due_millis);
    phases.push(finished_phase(
        PHASE_PROVISIONING,
        BUILD_STATUS_FAILED,
        due_millis,
        due_millis,
        Some(vec![context]),
    ));
    phases.push(open_phase(PHASE_COMPLETED, due_millis));
    BuildRun {
        status: BUILD_STATUS_FAILED.to_string(),
        phases,
        exported_variables: None,
        environment_provisioned: false,
        // Nothing of this build ran, so its last phase ended where the environment it was
        // to be given failed to appear.
        ended_millis: due_millis,
    }
}

/// The `PhaseContext$statusCode` a phase reports when what stopped it was neither the
/// build's own declaration nor one of its commands, but the service failing to carry the
/// build to an answer — the counterpart of [`super::build_source::CLIENT_ERROR`] on the
/// service's own side of that line.
const INTERNAL_ERROR: &str = "INTERNAL_ERROR";

/// What a build whose RUN never answered reports: `FAULT`, with the phase that provisions
/// the build carrying `message`, and no phase after it.
///
/// A build's run performs its steps in process and reports what each one answered
/// ([`super::build_run`]); a step that does not come back at all leaves the service with no
/// account of the build to record. That is not the client's declaration failing and not a
/// command exiting non-zero — the two outcomes `FAILED` covers — so it is the build's own
/// `FAULT`, which is the one `StatusType` value documented for a build the service itself
/// could not carry through. The build ENDS there rather than waiting in flight for ever,
/// because the outcome a build reaches is what every client of it waits on.
pub fn run_faulted(start_millis: i64, due_millis: i64, message: &str) -> BuildRun {
    let mut phases = leading_phases(start_millis, due_millis);
    phases.push(finished_phase(
        PHASE_PROVISIONING,
        BUILD_STATUS_FAULT,
        due_millis,
        due_millis,
        Some(vec![PhaseContext {
            status_code: Some(INTERNAL_ERROR.to_string()),
            message: Some(message.to_string()),
        }]),
    ));
    phases.push(open_phase(PHASE_COMPLETED, due_millis));
    BuildRun {
        status: BUILD_STATUS_FAULT.to_string(),
        phases,
        exported_variables: None,
        environment_provisioned: false,
        // Nothing of this build is claimed to have run, so its last phase ended where the
        // run it was performing stopped answering.
        ended_millis: due_millis,
    }
}

/// One build's own clock while its phases run: where the build stands, and when its
/// execution timeout falls due.
///
/// # The rule it implements
///
/// A phase's `durationInSeconds` is "how long, in seconds, between the starting and ending
/// times of the build's phase", so the window a phase reports has to be the window that
/// phase OCCUPIED — and what a phase occupies is the time its own commands took. This
/// session performs those commands in process and spends none of the host's clock on them,
/// so the time they took is the time they STATE they took
/// ([`super::build_shell::BuildShell::slept_millis`]): the clock advances by that stated
/// time, and the phase windows the build reports partition it in order, each one beginning
/// where the one before it ended.
///
/// The same clock decides the build's execution timeout: `Build$timeoutInMinutes` is "how
/// long, in minutes, from 5 to 2160 (36 hours), for CodeBuild to wait before timing out this
/// build if it does not get marked as completed", counted from the instant the build began
/// executing — the queue has its own wait, `queuedTimeoutInMinutes`. A build still running
/// at the deadline is ended there, so the clock never reports an instant past it.
#[derive(Debug)]
struct BuildClock {
    /// Epoch millis the build began EXECUTING at, which is the instant its environment was
    /// provisioned at.
    started_millis: i64,
    /// Epoch millis the build stands at now, where the next phase begins.
    at_millis: i64,
    /// Epoch millis the build's execution timeout falls due at.
    deadline_millis: i64,
    /// The wait that deadline came from, which is what the phase it ends reports.
    timeout_minutes: i32,
}

impl BuildClock {
    /// The clock of a build that began executing at `started_millis`, with the wait
    /// `build`'s own record states.
    ///
    /// `Build$timeoutInMinutes` is the project's wait with `StartBuild`'s
    /// `timeoutInMinutesOverride` already applied, so the record carries the EFFECTIVE one;
    /// a record that states none is given the default AWS documents for a project
    /// ([`super::DEFAULT_BUILD_TIMEOUT_MINUTES`]), which is the value `CreateProject`
    /// stores when the caller omits one.
    fn new(build: &Build, started_millis: i64) -> Self {
        let timeout_minutes = build
            .timeout_in_minutes
            .unwrap_or(super::DEFAULT_BUILD_TIMEOUT_MINUTES);
        let wait = i64::from(timeout_minutes.max(0)).saturating_mul(super::MILLIS_PER_MINUTE);
        Self {
            started_millis,
            at_millis: started_millis,
            deadline_millis: started_millis.saturating_add(wait),
            timeout_minutes,
        }
    }

    /// Advance to the instant `shell`'s commands have now stated the build stands at, and
    /// answer whether the build is still inside its execution timeout.
    ///
    /// The instant is clamped at the deadline: a build the timeout ENDED stands where it was
    /// ended, because no phase of it occupied the time after that.
    fn advance(&mut self, shell: &BuildShell) -> bool {
        let stated = self.started_millis.saturating_add(shell.slept_millis());
        self.at_millis = stated.min(self.deadline_millis);
        stated <= self.deadline_millis
    }
}

/// The buildspec files a build reads when its project names none: "the source code must
/// contain a buildspec file in its root directory" (`StartBuild$buildspecOverride`), whose
/// name is `buildspec.yml` — the buildspec reference's default name — or the same name with
/// the other spelling of a YAML suffix, which CodeBuild reads just as well.
///
/// Recorded behaviour for the second name and for the ORDER: a source root holding
/// `buildspec.yml` and a source root holding `buildspec.yaml` both build, and a root whose
/// file differs from these in CASE is the one CodeBuild refuses — so the names are compared
/// exactly as written ([`source_file`]), and `buildspec.yml` is the one read where a tree
/// carries both.
const DEFAULT_BUILDSPEC_FILES: [&str; 2] = ["buildspec.yml", "buildspec.yaml"];

/// The specification a build RUNS, resolved from what its source declares and what its
/// source tree holds — or the context the phase that prepares the build reports instead.
///
/// `declared` is `ProjectSource$buildspec` with `StartBuild`'s `buildspecOverride` already
/// applied, and it is documented to be "either an inline buildspec definition [or] the path
/// to an alternate buildspec file relative to the value of the built-in CODEBUILD_SRC_DIR
/// environment variable"; a project that declares neither reads the buildspec file at the
/// ROOT of its primary source ([`DEFAULT_BUILDSPEC_FILE`]). So the resolution is:
///
/// * a declared value that IS a buildspec document is the specification itself, read inline;
/// * a declared value written as one line names a FILE of the source tree, read from
///   `files` — the tree the build's own source was unpacked into, where every path is
///   relative to the source root;
/// * a build that declares nothing reads the buildspec file at the source root
///   ([`DEFAULT_BUILDSPEC_FILES`]).
///
/// A declared document that could not be READ keeps the reading's own diagnostic
/// ([`unreadable_context`]): it is a specification that is there and is not readable, which
/// is a different answer from there being none. A path the tree holds no file at, and a
/// source tree with no buildspec file in it, are the condition CodeBuild classifies as the
/// buildspec file being absent ([`NO_YAML_FILE_MESSAGE`]).
fn resolved_buildspec(
    declared: Option<&str>,
    files: &[(String, String)],
) -> Result<Buildspec, PhaseContext> {
    let Some(declared) = declared else {
        // Nothing was declared, so the specification is the one the source tree carries at
        // its root — and a tree that carries none leaves the build no specification at all.
        return match DEFAULT_BUILDSPEC_FILES
            .iter()
            .find_map(|name| source_file(files, name))
        {
            Some(contents) => {
                read_buildspec(contents).map_err(|unreadable| unreadable_context(&unreadable))
            }
            None => Err(yaml_file_error_context(NO_YAML_FILE_MESSAGE)),
        };
    };
    match read_buildspec(declared) {
        Ok(read) => Ok(read),
        // A document this reading DID read as a specification, and whose own values make no
        // build, is a specification rather than a path: what it declares is reported as it
        // stands.
        Err(unreadable @ UnreadableBuildspec::Invalid(_)) => Err(unreadable_context(&unreadable)),
        Err(unreadable) => {
            // A value written as ONE line is a path rather than a document: no buildspec is a
            // single line, and a path is what the member takes beside an inline definition.
            if !declared.contains(['\n', '\r']) {
                return match source_file(files, declared) {
                    Some(contents) => read_buildspec(contents)
                        .map_err(|unreadable| unreadable_context(&unreadable)),
                    None => Err(yaml_file_error_context(NO_YAML_FILE_MESSAGE)),
                };
            }
            Err(unreadable_context(&unreadable))
        }
    }
}

/// The specification `build` DECLARES, as `ProjectSource$buildspec` with `StartBuild`'s
/// `buildspecOverride` already applied to it — an inline document or the path of a file of the
/// source tree ([`resolved_buildspec`] resolves which). `None` for a build that declares none,
/// which reads the buildspec file at its source root.
///
/// One reading for every step that needs it: the run itself ([`run_commands`]) and the pass
/// that resolves what the specification's own references are worth
/// ([`declared_references`]) must be about the same document.
#[must_use]
pub fn declared_buildspec(build: &Build) -> Option<&str> {
    build
        .source
        .as_ref()
        .and_then(|source| source.buildspec.as_deref())
        .map(str::trim)
        .filter(|buildspec| !buildspec.is_empty())
}

/// The references the specification `declared` names resolves to declares in its own `env`
/// block ([`Buildspec::references`]), read from the same document the build will run, with
/// every variable each one names substituted.
///
/// # The rule this implements
///
/// What one of those entries names is a value of ANOTHER service's store, and the build
/// environment's own variables are in place before the specification's references are
/// resolved — CodeBuild sets them for the build and resolves a typed one of them first
/// ([`super::build_secrets`]) — so an entry that writes a variable reference
/// (`$NAME`/`${NAME}`) names the value that variable holds, substituted before the reference
/// is looked up. A variable the build holds nothing for substitutes nothing, which is what a
/// shell substitutes for an unset one.
///
/// `start_millis` and `resolved` are what the build's own variables come to at that point:
/// the instant the build was submitted (the variable CodeBuild publishes it in) and the value
/// the environment resolved for each TYPED variable of the build's environment. The
/// specification's own references are not among them — they are what this pass is for — so
/// one of them cannot name another.
///
/// Empty for a build whose specification could not be resolved or read at all: what such a
/// build comes to is the run's own to report ([`run_commands`]), and a document that is not
/// readable declares nothing to resolve.
#[must_use]
pub fn declared_references(
    build: &Build,
    declared: Option<&str>,
    files: &[(String, String)],
    start_millis: i64,
    resolved: &BTreeMap<String, String>,
) -> Vec<DeclaredReference> {
    let Ok(read) = resolved_buildspec(declared, files) else {
        return Vec::new();
    };
    let variables = session_variables(build, &read, start_millis, resolved, &BTreeMap::new());
    read.references
        .into_iter()
        .map(|declared| DeclaredReference {
            reference: substituted_variables(&declared.reference, &variables),
            ..declared
        })
        .collect()
}

/// How long a buildspec value may come to once the variables it names are substituted.
///
/// CHOSEN, like the other bounds this reading is given ([`super::batchspec`]): substitution
/// multiplies, so the written value's own length bounds nothing about the result. Past it the
/// value is taken as WRITTEN, which names no value of another service's store and is refused
/// as the reference it is rather than resolved against something.
const MAX_SUBSTITUTED_VALUE_BYTES: usize = 8 * 1024;

/// `written` with every `$NAME` and `${NAME}` reference replaced by the value `variables`
/// holds for that name, and by nothing for a name it holds none for ([`substituted_by`]).
fn substituted_variables(written: &str, variables: &BTreeMap<String, String>) -> String {
    substituted_by(written, &|name| variables.get(name).cloned())
}

/// `written` with every `$NAME` and `${NAME}` reference replaced by what `value_of` answers
/// for that name, and by nothing for a name it answers nothing for — the one reading of a
/// buildspec value that names variables, whether those are held in a map
/// ([`substituted_variables`]) or by the build's own session
/// ([`artifact_names_at_build_time`]).
///
/// One pass over the characters, so a substituted value that itself spells a reference is not
/// substituted again, and the result is bounded by [`MAX_SUBSTITUTED_VALUE_BYTES`].
fn substituted_by(written: &str, value_of: &dyn Fn(&str) -> Option<String>) -> String {
    if !written.contains('$') {
        return written.to_string();
    }
    let mut resolved = String::with_capacity(written.len());
    let mut characters = written.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '$' {
            resolved.push(character);
            continue;
        }
        let braced = characters.peek() == Some(&'{');
        if braced {
            characters.next();
        }
        let mut name = String::new();
        while let Some(next) = characters.peek() {
            if braced && *next == '}' {
                characters.next();
                break;
            }
            if !(next.is_ascii_alphanumeric() || *next == '_') {
                break;
            }
            name.push(*next);
            characters.next();
        }
        if name.is_empty() {
            // A `$` that names nothing is the character itself.
            resolved.push('$');
            continue;
        }
        if let Some(value) = value_of(&name) {
            resolved.push_str(value.as_str());
        }
        if resolved.len() > MAX_SUBSTITUTED_VALUE_BYTES {
            ::tracing::debug!(
                limit = MAX_SUBSTITUTED_VALUE_BYTES,
                "a buildspec value came to more than this reading substitutes into one, so it \
                 is read as written"
            );
            return written.to_string();
        }
    }
    resolved
}

/// The cached paths the specification `declared` names declares in its own `cache` block
/// ([`Buildspec::cache_paths`]), read from the same document the build will run.
///
/// Read before the build's commands run as well as after them, because the paths are what the
/// cache a build RESTORES is versioned by as much as the cache it saves
/// ([`super::build_cache::cache_object`]). Empty for a build whose specification could not be
/// resolved or read at all: such a build declares no cached path, so it restores and saves
/// nothing.
#[must_use]
pub fn declared_cache_paths(declared: Option<&str>, files: &[(String, String)]) -> Vec<String> {
    resolved_buildspec(declared, files)
        .map(|read| read.cache_paths)
        .unwrap_or_default()
}

/// Whether `read` selects BASH as the shell its phase commands are run with: the
/// buildspec's `env/shell` naming that shell, whatever case it writes it in.
fn selects_bash(read: &Buildspec) -> bool {
    read.shell
        .as_deref()
        .is_some_and(|shell| shell.eq_ignore_ascii_case(BASH_SHELL))
}

/// What the source tree `files` holds at `path`, or `None` when it holds nothing there.///
/// The tree's keys are the paths the source archive was unpacked under, which are relative
/// to the source root the buildspec's own paths are relative to, so a path is compared with
/// the one leading `./` and `/` a caller may write it with folded away — `./tools/spec.yml`,
/// `tools/spec.yml` and `/tools/spec.yml` name the same file of the tree.
fn source_file<'a>(files: &'a [(String, String)], path: &str) -> Option<&'a str> {
    let wanted = source_path(path);
    if wanted.is_empty() {
        return None;
    }
    files
        .iter()
        .find(|(held, _)| source_path(held) == wanted)
        .map(|(_, contents)| contents.as_str())
}

/// One path of the source tree as it is compared ([`source_file`]).
fn source_path(path: &str) -> &str {
    path.trim()
        .trim_start_matches("./")
        .trim_start_matches('/')
}

/// Run `build`'s buildspec over the environment `seed` describes and answer what its
/// commands did.
///
/// `start_millis` is the instant the build was submitted and `due_millis` the instant the
/// clock owed its transition out of the queue at, so the queue closes at `due_millis` and
/// the build begins EXECUTING there: every phase that then ran occupies the time its own
/// commands took, on the build's own clock ([`BuildClock`]).
///
/// `tools` are the tools the build environment carries ([`super::build_tools`]), whose calls
/// this build's commands really make; an environment given none has no program for them, so
/// a command naming one is one the session could not run.
pub fn run_commands(
    build: &Build,
    start_millis: i64,
    due_millis: i64,
    seed: BuildSeed,
    tools: Option<super::BuildTools>,
) -> CommandRun {
    let mut phases = leading_phases(start_millis, due_millis);
    // The build environment this emulator provides is created in process, which is what the
    // provisioning phase is (see `super::build_shell`), and it was created: a build whose
    // environment could not be is not run at all ([`environment_failure`]).
    phases.push(finished_phase(
        PHASE_PROVISIONING,
        BUILD_STATUS_SUCCEEDED,
        due_millis,
        due_millis,
        empty_contexts(),
    ));

    // The build's LOG starts where the build environment does: the phases before this one
    // happen before there is anything to run them in, so the runner's own account of the
    // build begins with the phase it is IN ([`super::build_log_lines`]). Every line below is
    // written into this log in the order the build produced it — the runner's own lines
    // around each phase, and what the commands of that phase wrote inside it.
    let mut log = vec![super::build_log_lines::phase_is(
        due_millis,
        PHASE_DOWNLOAD_SOURCE,
    )];

    let declared = declared_buildspec(build);
    let read = resolved_buildspec(declared, &seed.files);
    // Whatever the specification says, a build whose own SOURCE could not be obtained has
    // nothing to run: that is the work of the same phase, and it is reported first.
    let read = match seed.source_failure {
        Some(failure) => Err(failure),
        None => read,
    };
    let read = match read {
        Ok(read) => read,
        Err(context) => {
            // The build could not be prepared from its source and its specification, so
            // no phase of it ran: it fails where CodeBuild reports that.
            log.push(super::build_log_lines::phase_complete(
                due_millis,
                PHASE_DOWNLOAD_SOURCE,
                BUILD_STATUS_FAILED,
            ));
            log.push(super::build_log_lines::phase_context(
                due_millis,
                Some(&context),
            ));
            phases.push(finished_phase(
                PHASE_DOWNLOAD_SOURCE,
                BUILD_STATUS_FAILED,
                due_millis,
                due_millis,
                Some(vec![context]),
            ));
            return CommandRun {
                failed: true,
                phases,
                reached_output: false,
                aborted: false,
                spec: None,
                produced: Vec::new(),
                written: log,
                exported_variables: None,
                ended_millis: due_millis,
            };
        }
    };
    // The runtimes the buildspec selected are installed from what the build environment
    // has, in the phase that prepares the build from its specification: a selection it
    // cannot satisfy leaves the build nothing to run, reported as
    // [`runtime_install_context`] states.
    let installed = match install_runtimes(&read.runtime_versions) {
        Ok(installed) => installed,
        Err(failure) => {
            let context = runtime_install_context(&failure);
            log.push(super::build_log_lines::phase_complete(
                due_millis,
                PHASE_DOWNLOAD_SOURCE,
                BUILD_STATUS_FAILED,
            ));
            log.push(super::build_log_lines::phase_context(
                due_millis,
                Some(&context),
            ));
            phases.push(finished_phase(
                PHASE_DOWNLOAD_SOURCE,
                BUILD_STATUS_FAILED,
                due_millis,
                due_millis,
                Some(vec![context]),
            ));
            return CommandRun {
                failed: true,
                phases,
                reached_output: false,
                aborted: false,
                spec: None,
                produced: Vec::new(),
                written: log,
                exported_variables: None,
                ended_millis: due_millis,
            };
        }
    };
    // The buildspec was obtained and read, and the source it runs on is in the working
    // tree, which is the work of this phase.
    log.push(super::build_log_lines::phase_complete(
        due_millis,
        PHASE_DOWNLOAD_SOURCE,
        BUILD_STATUS_SUCCEEDED,
    ));
    log.push(super::build_log_lines::phase_context(due_millis, None));
    phases.push(finished_phase(
        PHASE_DOWNLOAD_SOURCE,
        BUILD_STATUS_SUCCEEDED,
        due_millis,
        due_millis,
        empty_contexts(),
    ));

    let mut shell = BuildShell::new(
        session_variables(
            build,
            &read,
            start_millis,
            &seed.resolved_variables,
            &seed.resolved_spec_variables,
        ),
        super::BuildPrograms::new(installed, tools, effective_image(build)),
        // The build runs INSIDE its effective environment's image, so what that image
        // presents is in the environment's filesystem before the first command runs.
        &image_files(effective_image(build)),
        // The shell the buildspec selected is the one its commands are performed by.
        selects_bash(&read),
        // The STORAGE the build's compute type gives it: where its commands are, and which
        // directories of it they may write (`super::build_shell::BuildEnvironment`).
        build_environment(build),
    );
    for (path, contents) in &seed.files {
        // A file the environment could not hold is one the commands will not find: the
        // tree's own bounds are what refuse it, and nothing claims it is there.
        if !shell.put_file(path, contents) {
            ::tracing::debug!(
                %path,
                "a build's working tree could not hold a file the environment seeded"
            );
        }
    }
    let mut failed = false;
    let mut aborted = false;
    // WHETHER the commands of a phase share one shell: the specification's own version says
    // ([`shares_one_shell`]), and it is the same answer for every phase of the build.
    let one_shell = shares_one_shell(&read);
    // The build began executing when it left the queue, and every phase below occupies the
    // time its own commands took, measured on this clock ([`BuildClock`]).
    let mut clock = BuildClock::new(build, due_millis);
    for declared in &read.phases {
        let phase_start_millis = clock.at_millis;
        // The runner states the phase it ENTERED before that phase's first command runs.
        log.push(super::build_log_lines::entering_phase(
            phase_start_millis,
            declared.phase_type,
        ));
        let reported = match run_declared_phase(&mut shell, declared, &mut clock, one_shell) {
            PhaseOutcome::Ran(reported) => reported,
            PhaseOutcome::TimedOut => {
                // The build's execution timeout fell due while this phase was running, so
                // CodeBuild ended the build HERE: this phase is the one that timed out, it
                // ends at the deadline, and the phases after it were never attempted.
                failed = true;
                aborted = true;
                let context = timed_out_context(clock.timeout_minutes);
                log.extend(shell.take_written());
                log.push(super::build_log_lines::phase_complete(
                    clock.at_millis,
                    declared.phase_type,
                    PHASE_STATUS_TIMED_OUT,
                ));
                log.push(super::build_log_lines::phase_context(
                    clock.at_millis,
                    Some(&context),
                ));
                phases.push(finished_phase(
                    declared.phase_type,
                    PHASE_STATUS_TIMED_OUT,
                    phase_start_millis,
                    clock.at_millis,
                    Some(vec![context]),
                ));
                break;
            }
        };
        let phase_failed = reported.is_some();
        failed |= phase_failed;
        let state = if phase_failed {
            BUILD_STATUS_FAILED
        } else {
            BUILD_STATUS_SUCCEEDED
        };
        // What the commands of this phase wrote stands between the runner's line for the
        // phase it entered and its line for the state that phase ended in.
        log.extend(shell.take_written());
        log.push(super::build_log_lines::phase_complete(
            clock.at_millis,
            declared.phase_type,
            state,
        ));
        log.push(super::build_log_lines::phase_context(
            clock.at_millis,
            reported.as_ref(),
        ));
        phases.push(finished_phase(
            declared.phase_type,
            state,
            phase_start_millis,
            clock.at_millis,
            phase_contexts(reported),
        ));
        // A phase whose failure ENDS the build is the last phase that ran, so the build
        // reports none of the ones after it: `on-failure: ABORT` ends it at the phase that
        // declared it, `CONTINUE` goes on to the next phase however many phases have already
        // failed, and a phase that declared neither ends the build only where it PREPARES it
        // ([`DeclaredPhase::ends_the_build`]).
        if phase_failed && declared.ends_the_build {
            aborted = true;
            break;
        }
        // `exit` ended the command block of the phase that just ran, not the build: the
        // next phase's commands are their own program, so the session they run in has not
        // exited, and whether the build reaches them is the question the `on-failure` above
        // already answered. Forgotten here exactly as it is before a `finally` block
        // ([`run_phase`]).
        shell.clear_exit();
    }

    CommandRun {
        failed,
        phases,
        // A build that ran its commands has output to put where its artifacts say, whether
        // those commands succeeded or not: CodeBuild uploads what a build produced for a
        // FAILED build exactly as for one that succeeded.
        //
        // A build that was ENDED before its build phase ran is the other case: it produced
        // nothing, so putting output anywhere is work it never attempted, and it reports no
        // upload phase at all ([`CommandRun::aborted`]).
        reached_output: !aborted,
        aborted,
        produced: shell
            .files()
            .into_iter()
            .map(|(path, contents)| (path.to_string(), contents.to_string()))
            .collect(),
        written: {
            // Anything the session wrote after the last phase the build ran is the build's
            // output too, so it is in the log as well.
            log.extend(shell.take_written());
            log
        },
        exported_variables: exported_variables(&shell, &read),
        // The NAME each artifact section declares is calculated at build time, so it is
        // resolved here — against the session the build's own commands left behind — rather
        // than when the document was read ([`artifact_names_at_build_time`]).
        spec: Some(artifact_names_at_build_time(read, &shell)),
        // Where the last phase that ran left the build's clock, which is where its own
        // finishing work begins.
        ended_millis: clock.at_millis,
    }
}

/// The phases a build ENDS with, once what it produced has been put where its artifacts
/// say: the build's own finishing work, and the terminal marker phase.
///
/// `upload` is what the transfer answered — `None` for one that put the build's output
/// where it belongs (which includes a build with nothing to put anywhere), and the context
/// CodeBuild reports for one that could not.
///
/// A build that a failure in one of the phases that PREPARE it ENDED, or that its execution
/// timeout ended, attempted no upload at all, so it reports no `UPLOAD_ARTIFACTS` phase —
/// its own finishing work still ran, which is the phase it does report before the terminal
/// marker.
///
/// That finishing work is the LAST thing CodeBuild does for a build it took on, whatever
/// ended it: a build whose specification could not be read ran no command at all and is still
/// finalized, so `FINALIZING` stands between the phase that ended the build and the terminal
/// marker for every build that reaches here.
///
/// The finishing phases are stamped where the build's clock stands
/// ([`CommandRun::ended_millis`]): they come after every phase that ran, so the windows the
/// build reports stay in order and none of them overlaps.
pub fn finish_build(run: CommandRun, upload: Option<PhaseContext>) -> BuildRun {
    let CommandRun {
        mut failed,
        mut phases,
        reached_output,
        exported_variables,
        ended_millis,
        ..
    } = run;
    if reached_output {
        let upload_failed = upload.is_some();
        failed |= upload_failed;
        phases.push(finished_phase(
            PHASE_UPLOAD_ARTIFACTS,
            if upload_failed {
                BUILD_STATUS_FAILED
            } else {
                BUILD_STATUS_SUCCEEDED
            },
            ended_millis,
            ended_millis,
            phase_contexts(upload),
        ));
    }
    // The build's own finishing work is the last thing CodeBuild does for a build it took on,
    // however that build ended — the one a phase failure aborted and the one whose
    // specification it could not even read among them.
    phases.push(finished_phase(
        PHASE_FINALIZING,
        BUILD_STATUS_SUCCEEDED,
        ended_millis,
        ended_millis,
        empty_contexts(),
    ));
    phases.push(open_phase(PHASE_COMPLETED, ended_millis));
    BuildRun {
        status: if failed {
            BUILD_STATUS_FAILED.to_string()
        } else {
            BUILD_STATUS_SUCCEEDED.to_string()
        },
        phases,
        exported_variables,
        // This build's commands RAN, so the environment they ran in was provisioned
        // ([`run_commands`] is the only caller, and a build whose environment was not
        // provisioned answers through [`environment_failure`] instead).
        environment_provisioned: true,
        ended_millis,
    }
}

/// What running one phase of a buildspec came to.
#[derive(Debug, Clone)]
enum PhaseOutcome {
    /// Every command the phase declares ran: `Some` is the context of the first that
    /// failed, and `None` is the phase having succeeded.
    Ran(Option<PhaseContext>),
    /// The build's execution timeout fell due while this phase was running, so the build
    /// was ended here and the commands after that instant never ran.
    TimedOut,
}

/// Run one phase of a buildspec as many ATTEMPTS as its `on-failure` allows, and answer
/// what the phase came to.
///
/// # The rule this implements
///
/// A phase whose `on-failure` declares a retry is RE-RUN after a failing attempt, up to the
/// count that directive declared ([`DeclaredPhase::retries`]), so a phase declaring two
/// re-runs may run three times; a phase that declares no retry runs once. The attempts stop
/// at the first one that succeeded — there is nothing left to retry — and what the phase
/// comes to is what its LAST attempt answered, so a phase an attempt succeeded is a phase
/// that succeeded and one whose attempts were all spent reports the failure of the last of
/// them.
///
/// Every attempt runs in the SAME build environment: the commands run over the working tree
/// the attempts before them left, which is what lets a re-run meet a target the first
/// attempt did not. Each attempt is its own program, so an `exit` that ended one does not
/// end the next ([`run_phase`] forgets it before a `finally` block for the same reason).
///
/// A build whose execution timeout fell due in an attempt is ended there: no further attempt
/// of that phase runs, as no further command of it does.
fn run_declared_phase(
    shell: &mut BuildShell,
    declared: &DeclaredPhase,
    clock: &mut BuildClock,
    one_shell: bool,
) -> PhaseOutcome {
    let mut answered = PhaseOutcome::Ran(None);
    for attempt in 0..=declared.retries {
        if attempt > 0 {
            shell.clear_exit();
        }
        answered = run_phase(shell, declared, clock, one_shell);
        match answered {
            // Nothing left to retry: the phase succeeded, or the build was ended in it.
            PhaseOutcome::Ran(None) | PhaseOutcome::TimedOut => break,
            PhaseOutcome::Ran(Some(_)) => {}
        }
    }
    answered
}

/// Run one phase's command lines in `shell`, and answer what the phase came to.
///
/// A phase stops at its first failing command ("CodeBuild runs each command, one at a
/// time, in the order listed"), and at an `exit` that ended the session. Its `finally`
/// block then runs whatever the commands block answered — "the commands in a finally block
/// are run even if a command in the commands block fails" — as the program it is, so an
/// `exit` that ended the commands block does not end it too.
///
/// A phase the build's execution timeout fell due in runs nothing further, `finally` block
/// included: the build was ended at that instant, so no command of it ran afterwards.
///
/// ONE attempt of the phase: whether a failing attempt is re-run is the question
/// [`run_declared_phase`] answers.
fn run_phase(
    shell: &mut BuildShell,
    declared: &DeclaredPhase,
    clock: &mut BuildClock,
    one_shell: bool,
) -> PhaseOutcome {
    let failure = match run_command_block(shell, &declared.commands, clock, one_shell) {
        Ok(failure) => failure,
        Err(TimedOut) => return PhaseOutcome::TimedOut,
    };
    if declared.finally.is_empty() {
        return PhaseOutcome::Ran(failure);
    }
    shell.clear_exit();
    match run_command_block(shell, &declared.finally, clock, one_shell) {
        // The phase failed if either block failed, and what it reports is the FIRST failure:
        // the command a client has to fix is the one that failed first.
        Ok(finally_failure) => PhaseOutcome::Ran(failure.or(finally_failure)),
        Err(TimedOut) => PhaseOutcome::TimedOut,
    }
}

/// That the build's execution timeout fell due while a block of commands was running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TimedOut;

/// Run one block of command lines in `shell` — a phase's `commands` or its `finally` — and
/// answer the context of the first command that failed, or that the build's execution
/// timeout ended the block.
///
/// The build's clock is advanced after each command by the time that command took, and the
/// timeout is decided on it BEFORE the command's status is read: a command still running at
/// the deadline is one the build was ended in the middle of, so it answered nothing and the
/// commands after it never started.
///
/// A command that did NOT exit successfully is one the runner writes a line of its own about,
/// where that command answered ([`super::build_log_lines::command_failed`]): the build's log
/// then says which command of the phase failed and what it answered, beside what the phase
/// itself came to.
///
/// `one_shell` is whether the specification's version runs the phase's commands in ONE shell
/// ([`shares_one_shell`]). Where it does not, each command is given a shell of its own before
/// it runs ([`BuildShell::restart_session`]), so what the command before it exported, entered
/// or exited with reaches it no more than it does in that build environment — only what it
/// WROTE, which is in the working tree either way.
fn run_command_block(
    shell: &mut BuildShell,
    commands: &[String],
    clock: &mut BuildClock,
    one_shell: bool,
) -> Result<Option<PhaseContext>, TimedOut> {
    for command in commands {
        if !one_shell {
            shell.restart_session();
        }
        let status = shell.run(command, clock.at_millis);
        if !clock.advance(shell) {
            return Err(TimedOut);
        }
        if status != 0 {
            shell.keep_runner(
                clock.at_millis,
                &super::build_log_lines::command_failed_text(command, status),
            );
            return Ok(Some(PhaseContext {
                status_code: Some(COMMAND_EXECUTION_ERROR.to_string()),
                message: Some(command_failure_message(command, status)),
            }));
        }
        // An `exit` ends the SESSION the commands share, so the commands of the block after
        // it do not run. Where each command has a shell of its own, the `exit` ended that
        // one command's own shell and the block goes on — with the status that command
        // answered, which is what the check above already acted on.
        if one_shell && shell.exit_status().is_some() {
            return Ok(None);
        }
    }
    Ok(None)
}

/// The image this build's commands run in: its effective environment's `image`, which is
/// the project's with `StartBuild`'s `imageOverride` already applied — empty for a build
/// whose record carries no environment at all.
fn effective_image(build: &Build) -> &str {
    build
        .environment
        .as_ref()
        .map(|environment| environment.image.trim())
        .unwrap_or_default()
}

/// The STORAGE this build's commands run over: the one its effective environment's COMPUTE
/// TYPE gives it (`super::build_shell::BuildEnvironment`), which is what decides the directory
/// those commands are in and which directories of it they may write.
///
/// A record that carries no environment at all names no compute type, and is the environment
/// every compute type but Lambda's gets: a storage the build's commands write throughout.
pub(super) fn build_environment(build: &Build) -> super::build_shell::BuildEnvironment {
    super::build_shell::BuildEnvironment::of(
        build
            .environment
            .as_ref()
            .map(|environment| environment.compute_type.as_str())
            .unwrap_or_default(),
    )
}

/// The Region the build `build` RUNS IN, read off its own ARN
/// (`arn:<partition>:codebuild:<region>:<account>:build/<id>`) — empty for a record that
/// carries no ARN to read one from.
///
/// It is what the build's own commands are told the Region is: the AWS CLI a command invokes
/// takes the Region out of the environment when the command names none.
fn effective_region(build: &Build) -> String {
    build
        .arn
        .as_deref()
        .and_then(|arn| ::service_common::arn::parse(arn).map(|parsed| parsed.region.to_string()))
        .unwrap_or_default()
}

/// The variables one build's session starts with.
///
/// In the order AWS resolves them, so a later one replaces an earlier one of the same
/// name: the variables CodeBuild itself sets for the build, which are read off the
/// build's own record; then the buildspec's own `env` block — its `variables` and then the
/// references it declares beside them (`resolved_spec`); then the build's
/// `environment.environmentVariables`, which `StartBuild`'s overrides are already
/// applied to.
///
/// A variable whose type is not [`PLAINTEXT_VARIABLE_TYPE`] names a parameter or a
/// secret held by another service, so what it is worth is the value the ENVIRONMENT
/// resolved for it before the build ran (`resolved`, [`super::build_secrets`]): a type
/// nothing was resolved for sets nothing rather than setting the reference as if it were
/// the value. A reference the BUILDSPEC declared is worth what the same pass resolved for it
/// (`resolved_spec`), and sets nothing where nothing was resolved, under the same rule.
fn session_variables(
    build: &Build,
    read: &Buildspec,
    start_millis: i64,
    resolved: &BTreeMap<String, String>,
    resolved_spec: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut variables = BTreeMap::new();
    let image = effective_image(build);
    let region = effective_region(build);
    let in_a_region = (!region.is_empty()).then(|| region.clone());
    let provided: [(&str, Option<String>); 9] = [
        // "AWS_DEFAULT_REGION — The Amazon Web Services Region where the build is running"
        // and its `AWS_REGION` spelling, which CodeBuild sets in the build environment: the
        // CLI a command invokes reads the Region it acts in from them.
        ("AWS_DEFAULT_REGION", in_a_region.clone()),
        ("AWS_REGION", in_a_region),
        ("CODEBUILD_BUILD_ID", build.id.clone()),
        ("CODEBUILD_BUILD_ARN", build.arn.clone()),
        (
            "CODEBUILD_BUILD_NUMBER",
            build.build_number.map(|number| number.to_string()),
        ),
        // The image the build is RUNNING in, which is the one its own commands execute
        // inside: see [`super::build_image`].
        (
            BUILD_IMAGE_VARIABLE,
            (!image.is_empty()).then(|| image.to_string()),
        ),
        ("CODEBUILD_INITIATOR", build.initiator.clone()),
        ("CODEBUILD_START_TIME", Some(start_millis.to_string())),
        ("CODEBUILD_SOURCE_VERSION", build.source_version.clone()),
    ];
    for (name, value) in provided {
        if let Some(value) = value {
            variables.insert(name.to_string(), value);
        }
    }
    // The SHELL the phases' commands run under publishes its own version, so a build whose
    // buildspec selected bash sees the version of it the build image ships and one that runs
    // under the default shell sees none ([`BASH_VERSION_VARIABLE`]).
    if selects_bash(read) {
        if let Some(version) = super::build_image::bash_version(image) {
            variables.insert(BASH_VERSION_VARIABLE.to_string(), version.to_string());
        }
    }
    // WHERE the build's commands run, which is the directory its source was unpacked into:
    // "CODEBUILD_SRC_DIR — the directory path that CodeBuild uses for the build", which is
    // what a buildspec resolves a relative path against ([`super::build_shell`]). Which
    // directory that is follows from the build's compute type ([`build_environment`]), so the
    // commands are told the directory they are really in.
    let environment = build_environment(build);
    variables.insert(
        SOURCE_DIRECTORY_VARIABLE.to_string(),
        environment.source_directory.to_string(),
    );
    // Each SECONDARY source the build was given is unpacked into the directory its own
    // identifier names, and CodeBuild publishes that directory to the build's commands:
    // `CODEBUILD_SRC_DIR_<sourceIdentifier>` is "the directory path that CodeBuild uses for
    // the secondary source", which is how a buildspec reaches a file of a source that is not
    // the primary one ([`super::build_run`] is what unpacks them there).
    for source in build.secondary_sources.iter().flatten() {
        let Some(identifier) = source
            .source_identifier
            .as_deref()
            .map(str::trim)
            .filter(|identifier| !identifier.is_empty())
        else {
            continue;
        };
        variables.insert(
            format!("{SECONDARY_SOURCE_DIRECTORY_PREFIX}{identifier}"),
            format!("{}/{identifier}", environment.source_directory),
        );
    }
    for (name, value) in &read.variables {
        variables.insert(name.clone(), value.clone());
    }
    // The references the buildspec declared beside those variables, each worth what the
    // environment resolved for it: a reference nothing resolved sets nothing, rather than
    // setting the reference as if it were the value.
    for declared in &read.references {
        if let Some(value) = resolved_spec.get(&declared.name) {
            variables.insert(declared.name.clone(), value.clone());
        }
    }
    for variable in build
        .environment
        .as_ref()
        .and_then(|environment| environment.environment_variables.as_deref())
        .unwrap_or_default()
    {
        let plaintext = variable
            .r#type
            .as_deref()
            .is_none_or(|kind| kind == PLAINTEXT_VARIABLE_TYPE);
        let value = if plaintext {
            Some(variable.value.clone())
        } else {
            resolved.get(&variable.name).cloned()
        };
        if let Some(value) = value {
            variables.insert(variable.name.clone(), value);
        }
    }
    variables
}

/// `read` with the NAME each of its artifact sections declares resolved as the build
/// CALCULATED it: the references that name writes are worth what `shell` — the session the
/// build's own commands ran in — holds for them.
///
/// The name of an artifact a buildspec declares is not read when the document is: "the name
/// specified in a buildspec file is calculated at build time"
/// (`ProjectArtifacts$overrideArtifactName`), so the variables it writes are substituted once
/// the commands that could set them have run, against the session they left behind — which is
/// how a reference the specification's own `env` block declares is resolved too
/// ([`declared_references`]). A name that comes to nothing at all — every reference it writes
/// unset — declares no name, the way every other written value of a specification is read
/// here, so the destination keeps the name it was configured with.
///
/// The SECONDARY sections are resolved the same way: each one names its own destination, and
/// the build calculates every one of those names at the same point.
fn artifact_names_at_build_time(mut read: Buildspec, shell: &BuildShell) -> Buildspec {
    if let Some(declaration) = read.artifacts.as_mut() {
        resolve_artifact_name(declaration, shell);
    }
    for declaration in read.secondary_artifacts.values_mut() {
        resolve_artifact_name(declaration, shell);
    }
    read
}

/// One artifact section's declared name, substituted as [`artifact_names_at_build_time`]
/// states.
fn resolve_artifact_name(declaration: &mut ArtifactDeclaration, shell: &BuildShell) {
    let Some(written) = declaration.name.as_deref() else {
        return;
    };
    let resolved = substituted_by(written, &|name| {
        shell.variable(name).map(str::to_string)
    });
    declaration.name = Some(resolved)
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
}

/// The variables the buildspec's `exported-variables` named, with the values the build's
/// session ended holding — `None` when the buildspec named none or the session held a
/// value for none of them.
fn exported_variables(
    shell: &BuildShell,
    read: &Buildspec,
) -> Option<Vec<ExportedEnvironmentVariable>> {
    let exported: Vec<ExportedEnvironmentVariable> = read
        .exported_variables
        .iter()
        .filter_map(|name| {
            Some(ExportedEnvironmentVariable {
                name: Some(name.clone()),
                value: Some(shell.variable(name)?.to_string()),
            })
        })
        .collect();
    (!exported.is_empty()).then_some(exported)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        finish_build, on_failure_directive, resolved_buildspec, run_commands,
        substituted_variables, BuildSeed, OnFailure, BUILD_STATUS_FAILED, BUILD_STATUS_SUCCEEDED,
        PHASE_STATUS_TIMED_OUT,
    };
    use crate::ops::types::{Build, BuildPhase, ProjectSource};

    /// RULE: the NAME a buildspec's artifacts section declares is read off the document and
    /// calculated at BUILD TIME — every `$NAME`/`${NAME}` reference it writes is worth what the
    /// build's own session holds for that name once its commands have run, and nothing for a
    /// name the session holds none for, leaving a name that came to nothing declaring none.
    ///
    /// The rows differ along what the rule generalises over: whether the name writes a
    /// reference at all, which spelling it writes, which of the build's variables it names (one
    /// CodeBuild publishes for the build, one a command of the build set), how many references
    /// one name writes, and a reference nothing holds a value for.
    #[test]
    fn a_declared_artifact_name_is_calculated_at_build_time() {
        /// One row: the case, the `name` the section declares, and the name the build
        /// calculated for it.
        type Row = (&'static str, &'static str, Option<&'static str>);
        let rows: [Row; 7] = [
            ("a name that writes no reference", "renamed", Some("renamed")),
            (
                // The documented per-build folder: the build's own number decides the prefix.
                "the build's own number",
                "renamed/$CODEBUILD_BUILD_NUMBER/output",
                Some("renamed/38/output"),
            ),
            (
                "the braced spelling of the same reference",
                "renamed/${CODEBUILD_BUILD_NUMBER}",
                Some("renamed/38"),
            ),
            (
                "the build's own id",
                "under/$CODEBUILD_BUILD_ID",
                Some("under/a-project:a-uuid"),
            ),
            (
                "a variable a command of the build set",
                "bundle-$STAMP",
                Some("bundle-2026"),
            ),
            (
                "two references in one name",
                "$STAMP/$CODEBUILD_BUILD_NUMBER",
                Some("2026/38"),
            ),
            (
                // An unset reference substitutes nothing, which is what a shell substitutes
                // for one — so this name came to nothing and declares none.
                "nothing but a reference the build holds no value for",
                "$NOT_A_BUILD_VARIABLE",
                None,
            ),
        ];
        for (case, declared, expected) in rows {
            let build = Build {
                id: Some("a-project:a-uuid".to_string()),
                build_number: Some(38),
                source: Some(ProjectSource {
                    r#type: "NO_SOURCE".to_string(),
                    buildspec: Some(format!(
                        "version: 0.2\nphases:\n  build:\n    commands:\n      \
                         - export STAMP=2026\nartifacts:\n  files:\n    - out.txt\n  \
                         name: \"{declared}\"\n"
                    )),
                    ..ProjectSource::default()
                }),
                ..Build::default()
            };
            let run = run_commands(&build, STARTED_MILLIS, DUE_MILLIS, BuildSeed::default(), None);
            let calculated = run
                .spec
                .as_ref()
                .and_then(|spec| spec.artifacts.as_ref())
                .and_then(|declaration| declaration.name.clone());
            assert_eq!(
                calculated.as_deref(),
                expected,
                "case {case:?}: expected the calculated name {expected:?}, got {calculated:?}"
            );
            // The rest of the section is read as it was written, whatever the name came to.
            let files = run
                .spec
                .and_then(|spec| spec.artifacts)
                .map(|declaration| declaration.files)
                .unwrap_or_default();
            assert_eq!(
                files,
                vec!["out.txt".to_string()],
                "case {case:?}: the declared files must be read as written, got {files:?}"
            );
        }
    }

    /// RULE: an `on-failure` value names the directive it spells, whatever case it is written
    /// in; a retry directive's count is the number written after it, one re-run for a value
    /// that writes none; a value spelling no directive names none; and a numeric count outside
    /// the accepted range is answered as the count a retry may not write.
    ///
    /// The rows differ along what the rule generalises over: which directive is written, the
    /// case it is written in, whether a count is written, whether that count is a number, and
    /// where the number lies against each published bound.
    #[test]
    fn an_on_failure_value_names_the_directive_it_spells() {
        // (case, the value, the directive it names)
        /// One row: the case, the `on-failure` value, and the directive it names.
        type Row = (&'static str, &'static str, Result<Option<OnFailure>, u32>);
        let rows: [Row; 12] = [
            ("the abort directive", "ABORT", Ok(Some(OnFailure::Abort))),
            (
                "the continue directive in lower case",
                "continue",
                Ok(Some(OnFailure::Continue)),
            ),
            (
                "a retry with no count",
                "RETRY",
                Ok(Some(OnFailure::Retry(1))),
            ),
            (
                "a retry written in lower case",
                "retry",
                Ok(Some(OnFailure::Retry(1))),
            ),
            (
                "a retry with a count",
                "RETRY-3",
                Ok(Some(OnFailure::Retry(3))),
            ),
            (
                "a retry at the smallest accepted count",
                "RETRY-1",
                Ok(Some(OnFailure::Retry(1))),
            ),
            (
                "a retry at the largest accepted count",
                "RETRY-99",
                Ok(Some(OnFailure::Retry(99))),
            ),
            ("a retry one past that count", "RETRY-100", Err(100)),
            ("a retry one below the smallest", "RETRY-0", Err(0)),
            (
                "a retry whose count is no number",
                "RETRY-TWICE",
                Ok(None),
            ),
            ("a word naming no directive", "REBUILD", Ok(None)),
            ("nothing written at all", "   ", Ok(None)),
        ];
        for (case, value, expected) in rows {
            let named = on_failure_directive(value);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {value:?} to name {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: a buildspec value names the build's environment variables, which are substituted
    /// for the references it writes — and a name the build holds nothing for substitutes
    /// nothing.
    ///
    /// The rows differ along what the rule generalises over: how the reference is spelled,
    /// where in the value it sits, how many it writes, and whether the build holds a value for
    /// the name.
    #[test]
    fn a_value_names_the_builds_environment_variables() {
        let variables: BTreeMap<String, String> = [
            ("SECRET".to_string(), "held/secret".to_string()),
            ("MEMBER".to_string(), "token".to_string()),
        ]
        .into_iter()
        .collect();
        // (case, the value as written, what it names)
        let rows: [(&str, &str, &str); 8] = [
            ("no reference at all", "held/secret:token", "held/secret:token"),
            ("a bare reference", "$SECRET", "held/secret"),
            ("a braced reference", "${SECRET}", "held/secret"),
            (
                "a reference followed by a selector",
                "$SECRET:token",
                "held/secret:token",
            ),
            (
                "two references in one value",
                "${SECRET}:${MEMBER}",
                "held/secret:token",
            ),
            (
                "a reference inside surrounding text",
                "arn:aws:secretsmanager:::secret:$SECRET-x",
                "arn:aws:secretsmanager:::secret:held/secret-x",
            ),
            ("a name nothing is held for", "$ABSENT:token", ":token"),
            ("a dollar naming nothing", "$ :token", "$ :token"),
        ];
        for (case, written, expected) in rows {
            let resolved = substituted_variables(written, &variables);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected {written:?} to name {expected:?}, got {resolved:?}"
            );
        }
    }

    /// RULE: the specification a build runs is resolved from what its source DECLARES and
    /// what its source TREE holds — a declared document is read inline, a declared path names
    /// a file of the tree, a build that declares nothing reads the buildspec file at the
    /// source root, and a specification that is nowhere to be found is the condition
    /// CodeBuild classifies as the YAML file being absent.
    ///
    /// The rows differ along what the rule generalises over: whether anything is declared,
    /// whether what is declared is a document or a path, how the path is spelled, where in the
    /// tree the file lies, whether the tree holds it at all, and whether a declared document
    /// could be read.
    #[test]
    fn a_buildspec_is_resolved_from_what_the_source_declares_and_holds() {
        /// The phases the resolved specification declares a command for, as
        /// `(phase_type, command)` — what tells one resolved document from another.
        fn commands(resolved: &super::Buildspec) -> Vec<(&'static str, String)> {
            resolved
                .phases
                .iter()
                .flat_map(|phase| {
                    phase
                        .commands
                        .iter()
                        .map(|command| (phase.phase_type, command.clone()))
                })
                .collect()
        }
        /// A buildspec document whose build phase runs `command`.
        fn document(command: &str) -> String {
            format!("version: 0.2\nphases:\n  build:\n    commands:\n      - {command}\n")
        }

        let tree: Vec<(String, String)> = vec![
            ("buildspec.yml".to_string(), document("echo root")),
            ("tools/buildspec.yml".to_string(), document("echo tools")),
            ("sub/data.txt".to_string(), "data".to_string()),
        ];
        /// One row: the case, what the source declares, and either the command the resolved
        /// specification runs or the `(statusCode, message)` the phase reports instead.
        type Row = (
            &'static str,
            Option<String>,
            Result<&'static str, (Option<&'static str>, &'static str)>,
        );
        let rows: Vec<Row> = vec![
            (
                "nothing declared reads the buildspec file at the source root",
                None,
                Ok("echo root"),
            ),
            (
                "an inline document is the specification itself",
                Some(document("echo inline")),
                Ok("echo inline"),
            ),
            (
                "a declared path names a file of the tree",
                Some("tools/buildspec.yml".to_string()),
                Ok("echo tools"),
            ),
            (
                "the same path written with a leading ./",
                Some("./tools/buildspec.yml".to_string()),
                Ok("echo tools"),
            ),
            (
                "the same path written from the root",
                Some("/tools/buildspec.yml".to_string()),
                Ok("echo tools"),
            ),
            (
                "the root file named as a path",
                Some("buildspec.yml".to_string()),
                Ok("echo root"),
            ),
            (
                "a path the tree holds no file at",
                Some("ci/spec.yml".to_string()),
                Err((Some(super::YAML_FILE_ERROR), super::NO_YAML_FILE_MESSAGE)),
            ),
            (
                "a path naming a file of the tree that is no buildspec",
                Some("sub/data.txt".to_string()),
                Err((
                    Some(super::YAML_FILE_ERROR),
                    super::UNREADABLE_YAML_MESSAGE,
                )),
            ),
            (
                "a declared document the reading refuses keeps the reading's own diagnostic",
                Some("version: 0.2\n\tphases: [oops".to_string()),
                Err((None, "found character that cannot start any token at line 0")),
            ),
        ];
        for (case, declared, expected) in rows {
            let resolved = resolved_buildspec(declared.as_deref(), &tree);
            match (&resolved, expected) {
                (Ok(read), Ok(command)) => {
                    assert_eq!(
                        commands(read),
                        vec![("BUILD", command.to_string())],
                        "case {case:?}: expected the specification running {command:?}, got \
                         {read:?}"
                    );
                }
                (Err(context), Err((status_code, message))) => {
                    assert_eq!(
                        (context.status_code.as_deref(), context.message.as_deref()),
                        (status_code, Some(message)),
                        "case {case:?}: unexpected phase context, got {context:?}"
                    );
                }
                (answered, expected) => panic!(
                    "case {case:?}: expected {expected:?}, got {answered:?}"
                ),
            }
        }
        // A tree with NO buildspec file in it leaves a build that declares nothing with no
        // specification at all, whatever else the tree holds.
        let bare = vec![("sub/data.txt".to_string(), "data".to_string())];
        let resolved = resolved_buildspec(None, &bare);
        assert_eq!(
            resolved
                .as_ref()
                .err()
                .and_then(|context| context.message.clone()),
            Some(super::NO_YAML_FILE_MESSAGE.to_string()),
            "case \"a tree with no buildspec file\": expected the absent-file context, got \
             {resolved:?}"
        );
    }

    /// RULE, for the file a build that declares NOTHING reads: it is the buildspec file at the
    /// source root, under either spelling of a YAML suffix — `buildspec.yml` or
    /// `buildspec.yaml`, whose names are compared EXACTLY, so a root file whose name differs
    /// only in case is no buildspec file at all and leaves the build without a specification.
    ///
    /// The rows differ along what the rule generalises over: which of the two names the tree
    /// holds, whether it holds both, and the case the name is written in.
    #[test]
    fn a_build_that_declares_nothing_reads_either_root_buildspec_name() {
        /// A buildspec document whose build phase runs `command`.
        fn document(command: &str) -> String {
            format!("version: 0.2\nphases:\n  build:\n    commands:\n      - {command}\n")
        }
        /// The command the specification resolved from a tree holding `held` runs, or the
        /// message the phase reports instead.
        fn resolved_from(held: &[(&str, &str)]) -> Result<Vec<String>, Option<String>> {
            let tree: Vec<(String, String)> = held
                .iter()
                .map(|(path, contents)| ((*path).to_string(), (*contents).to_string()))
                .collect();
            match resolved_buildspec(None, &tree) {
                Ok(read) => Ok(read
                    .phases
                    .iter()
                    .flat_map(|phase| phase.commands.clone())
                    .collect()),
                Err(context) => Err(context.message),
            }
        }

        // (case, the tree, the command the resolved specification runs)
        /// One row: the case, the files the tree holds as `(path, contents)`, and the
        /// command the specification resolved from it runs.
        type NameRow = (&'static str, Vec<(&'static str, String)>, &'static str);
        let rows: Vec<NameRow> = vec![
            (
                "a root buildspec.yml",
                vec![("buildspec.yml", document("echo yml"))],
                "echo yml",
            ),
            (
                "a root buildspec.yaml",
                vec![("buildspec.yaml", document("echo yaml"))],
                "echo yaml",
            ),
            (
                "a root holding both names reads the one AWS names first",
                vec![
                    ("buildspec.yaml", document("echo yaml")),
                    ("buildspec.yml", document("echo yml")),
                ],
                "echo yml",
            ),
            (
                "a nested file of either name is not the ROOT buildspec",
                vec![
                    ("tools/buildspec.yml", document("echo nested")),
                    ("buildspec.yaml", document("echo yaml")),
                ],
                "echo yaml",
            ),
        ];
        for (case, held, expected) in rows {
            let held: Vec<(&str, &str)> = held
                .iter()
                .map(|(path, contents)| (*path, contents.as_str()))
                .collect();
            assert_eq!(
                resolved_from(&held),
                Ok(vec![expected.to_string()]),
                "case {case:?}: expected the specification running {expected:?}"
            );
        }

        // A name that differs only in CASE is not one of the two: the comparison is exact, so
        // such a tree leaves the build with no specification.
        for case in ["Buildspec.yml", "BUILDSPEC.YML", "buildspec.YAML", "buildspec.Yml"] {
            let held = [(case, document("echo mismatched"))];
            let held: Vec<(&str, &str)> = held
                .iter()
                .map(|(path, contents)| (*path, contents.as_str()))
                .collect();
            assert_eq!(
                resolved_from(&held),
                Err(Some(super::NO_YAML_FILE_MESSAGE.to_string())),
                "case {case:?}: a root file whose name differs in case is no buildspec file"
            );
        }
    }

    /// The instants the store would hand a run: the build was submitted here, and it left the
    /// queue (and so began executing) a settle span later.
    const STARTED_MILLIS: i64 = 1_700_000_000_000;
    /// See [`STARTED_MILLIS`].
    const DUE_MILLIS: i64 = STARTED_MILLIS + super::super::BUILD_SETTLE_MILLIS;

    /// A build whose inline buildspec is `spec` and whose execution timeout is `minutes` —
    /// `None` leaving the record without one, which is the documented default.
    fn build_with(spec: &str, minutes: Option<i32>) -> Build {
        Build {
            source: Some(ProjectSource {
                r#type: "NO_SOURCE".to_string(),
                buildspec: Some(spec.to_string()),
                ..ProjectSource::default()
            }),
            timeout_in_minutes: minutes,
            ..Build::default()
        }
    }

    /// A buildspec declaring `commands` for each phase named, in buildspec order.
    fn buildspec(phases: &[(&str, &str)]) -> String {
        let mut spec = String::from("version: 0.2\nphases:\n");
        for (phase, command) in phases {
            spec.push_str(&format!("  {phase}:\n    commands:\n      - {command}\n"));
        }
        spec
    }

    /// Run `spec` as a whole build — the commands and then the build's own finishing work,
    /// with nothing to put anywhere — and answer the phases it reports and its status.
    fn ran(spec: &str, minutes: Option<i32>) -> (String, Vec<BuildPhase>) {
        let build = build_with(spec, minutes);
        let run = run_commands(&build, STARTED_MILLIS, DUE_MILLIS, BuildSeed::default(), None);
        let finished = finish_build(run, None);
        (finished.status, finished.phases)
    }

    /// The `(phaseType, phaseStatus, durationInSeconds)` of each phase, in the order the
    /// build reached them.
    fn reported(phases: &[BuildPhase]) -> Vec<(String, Option<String>, Option<i64>)> {
        phases
            .iter()
            .map(|phase| {
                (
                    phase.phase_type.clone().unwrap_or_default(),
                    phase.phase_status.clone(),
                    phase.duration_in_seconds,
                )
            })
            .collect()
    }

    /// One row of the duration table: the case, the buildspec the build runs, and the
    /// `durationInSeconds` each named phase must report.
    type DurationRow = (&'static str, String, Vec<(&'static str, i64)>);

    /// RULE: each phase's window is the time ITS OWN commands took, so `durationInSeconds` is
    /// the span between that phase's `startTime` and `endTime` and the phase whose commands
    /// took the longest is the one that reports the longest.
    ///
    /// The rows differ along what the rule generalises over: which phase takes the time, how
    /// much of it, the form the command states it in, how many phases take time at once, and
    /// a build no command of which takes any.
    #[test]
    fn a_phases_duration_is_the_span_of_its_own_window() {
        // (case, the buildspec, the seconds each named phase must report)
        let rows: Vec<DurationRow> = vec![
            (
                "the build phase takes twenty-four seconds",
                buildspec(&[
                    ("install", "echo installing"),
                    ("pre_build", "echo before"),
                    ("build", "sleep 24"),
                    ("post_build", "echo after"),
                ]),
                vec![
                    ("INSTALL", 0),
                    ("PRE_BUILD", 0),
                    ("BUILD", 24),
                    ("POST_BUILD", 0),
                ],
            ),
            (
                "the install phase is the slow one",
                buildspec(&[("install", "sleep 7"), ("build", "echo building")]),
                vec![("INSTALL", 7), ("BUILD", 0)],
            ),
            (
                "a wait stated in minutes",
                buildspec(&[("build", "sleep 3m")]),
                vec![("BUILD", 180)],
            ),
            (
                "a fractional wait, which is a whole second of duration",
                buildspec(&[("build", "sleep 2.25")]),
                vec![("BUILD", 2)],
            ),
            (
                "two phases that each take their own time",
                buildspec(&[("pre_build", "sleep 4"), ("build", "sleep 9")]),
                vec![("PRE_BUILD", 4), ("BUILD", 9)],
            ),
            (
                "no command of the build takes any time",
                buildspec(&[("build", "echo building")]),
                vec![("INSTALL", 0), ("BUILD", 0), ("POST_BUILD", 0)],
            ),
        ];

        for (case, spec, expected) in rows {
            let (status, phases) = ran(&spec, None);
            assert_eq!(
                status, BUILD_STATUS_SUCCEEDED,
                "case {case:?}: a build whose commands all succeeded is {BUILD_STATUS_SUCCEEDED}, \
                 got {status} with {:?}",
                reported(&phases)
            );
            // The documented definition, read for every phase that ended: the duration IS the
            // span between the two instants it reports.
            for phase in &phases {
                let name = phase.phase_type.clone().unwrap_or_default();
                let (Some(start), Some(end)) = (phase.start_time, phase.end_time) else {
                    continue;
                };
                let span = (end.to_millis().unwrap_or_default()
                    - start.to_millis().unwrap_or_default())
                    / 1_000;
                assert_eq!(
                    phase.duration_in_seconds,
                    Some(span),
                    "case {case:?}: phase {name} must report the span of its own window \
                     ({span} s), got {phase:?}"
                );
            }
            for (phase_type, seconds) in expected {
                let found = phases
                    .iter()
                    .find(|phase| phase.phase_type.as_deref() == Some(phase_type))
                    .and_then(|phase| phase.duration_in_seconds);
                assert_eq!(
                    found,
                    Some(seconds),
                    "case {case:?}: expected {phase_type} to have taken {seconds} s, got \
                     {:?}",
                    reported(&phases)
                );
            }
        }
    }

    /// RULE: a build still running when its execution timeout falls due is ended there — the
    /// phase that was running carries `TIMED_OUT` with the explanation, the phases after it
    /// are not reported, and the build is `FAILED`. A build inside its wait is untouched.
    ///
    /// The rows differ along what the rule generalises over: which phase is running when the
    /// wait runs out, the length of the wait (the record's own, and the documented default a
    /// record that states none is given), and how far past or short of it the commands run.
    #[test]
    fn the_phase_running_when_the_wait_runs_out_is_the_one_that_timed_out() {
        // (case, the buildspec, the record's timeoutInMinutes, the phase that timed out)
        let rows: Vec<(&str, String, Option<i32>, Option<&str>)> = vec![
            (
                "the build phase runs an hour under a five-minute wait",
                buildspec(&[("build", "sleep 3600"), ("post_build", "echo never")]),
                Some(5),
                Some("BUILD"),
            ),
            (
                "an earlier phase is the one running when the wait runs out",
                buildspec(&[("install", "sleep 1200"), ("build", "echo never")]),
                Some(5),
                Some("INSTALL"),
            ),
            (
                "the documented default wait a record that states none is given",
                buildspec(&[("build", "sleep 4000")]),
                None,
                Some("BUILD"),
            ),
            (
                "a build whose commands finish inside its wait",
                buildspec(&[("build", "sleep 30"), ("post_build", "echo after")]),
                Some(5),
                None,
            ),
            (
                "a build that takes no time at all",
                buildspec(&[("build", "echo building")]),
                Some(5),
                None,
            ),
        ];

        for (case, spec, minutes, timed_out) in rows {
            let (status, phases) = ran(&spec, minutes);
            let table = reported(&phases);
            let Some(timed_out) = timed_out else {
                assert_eq!(
                    status, BUILD_STATUS_SUCCEEDED,
                    "case {case:?}: a build inside its wait runs to success, got {table:?}"
                );
                assert!(
                    !table
                        .iter()
                        .any(|(_, state, _)| state.as_deref() == Some(PHASE_STATUS_TIMED_OUT)),
                    "case {case:?}: no phase of a build inside its wait timed out, got {table:?}"
                );
                continue;
            };
            assert_eq!(
                status, BUILD_STATUS_FAILED,
                "case {case:?}: a build its execution timeout ended is {BUILD_STATUS_FAILED}, got \
                 {table:?}"
            );
            let phase = phases
                .iter()
                .find(|phase| phase.phase_type.as_deref() == Some(timed_out))
                .unwrap_or_else(|| panic!("case {case:?}: expected a {timed_out} phase, got {table:?}"));
            assert_eq!(
                phase.phase_status.as_deref(),
                Some(PHASE_STATUS_TIMED_OUT),
                "case {case:?}: {timed_out} was running when the wait ran out, got {table:?}"
            );
            let explained = phase.contexts.iter().flatten().any(|context| {
                context
                    .message
                    .as_deref()
                    .is_some_and(|message| !message.trim().is_empty())
            });
            assert!(
                explained,
                "case {case:?}: the phase that timed out carries the explanation, got {phase:?}"
            );
            // It ended AT the deadline, so it reports no more time than the wait allowed.
            let allowed = i64::from(minutes.unwrap_or(super::super::DEFAULT_BUILD_TIMEOUT_MINUTES))
                * 60;
            assert_eq!(
                phase.duration_in_seconds,
                Some(allowed),
                "case {case:?}: the phase the wait ended ran from the start of the build's \
                 execution to its deadline ({allowed} s), got {table:?}"
            );
            // And nothing after it was attempted, while the build's own finishing work was.
            for absent in ["POST_BUILD", "UPLOAD_ARTIFACTS"] {
                assert!(
                    !table.iter().any(|(phase, _, _)| phase == absent),
                    "case {case:?}: {absent} was never attempted, got {table:?}"
                );
            }
            for present in ["FINALIZING", "COMPLETED"] {
                assert!(
                    table.iter().any(|(phase, _, _)| phase == present),
                    "case {case:?}: expected {present} to be reported, got {table:?}"
                );
            }
        }
    }
}
