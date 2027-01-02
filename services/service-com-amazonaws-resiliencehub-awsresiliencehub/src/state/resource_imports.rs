// SPDX-License-Identifier: CC0-1.0

//! The IMPORT of an application's resources from its input sources: what
//! `ImportResourcesToDraftAppVersion` starts and
//! `DescribeDraftAppVersionResourcesImportStatus` reports about it.
//!
//! An import belongs to ONE application and always writes its DRAFT version — the
//! operation that starts it takes the `appArn` alone and the one that reports it
//! answers the draft's `appVersion`, so an application has at most one import to
//! report: the last one started for it. A new import supersedes the previous one,
//! and an import is forgotten with the application's versions, because it is an
//! import OF those versions.
//!
//! The import's STATUS is the clock's, exactly as for a resource resolution
//! ([`super::RESOLUTION_SPAN`]) and an application assessment
//! ([`super::ASSESSMENT_SPAN`]): the import reaches its terminal status one
//! [`IMPORT_SPAN`] after the call that started it, whether or not anybody asks, so
//! a caller reading the import straight after starting it still sees the
//! non-terminal status and a read never has to write to move an import on.
//!
//! What the import DISCOVERED — the input sources it registered on the draft and
//! the resources it read off each one ([`super::source_discovery`]) — is settled by
//! the call that starts it, exactly as the mapping a resolution reports is settled
//! by the call that starts that: an import is a point-in-time reading of each
//! source, so a source that changed afterwards is picked up by the next import
//! rather than by a read of this one.

use std::time::{Duration, SystemTime};

use crate::ops::types::{EksSource, TerraformSource};

/// How long an import started by `ImportResourcesToDraftAppVersion` takes to
/// finish.
///
/// CHOSEN, not a documented AWS duration: a real import's duration depends on how
/// many resources its sources hold. It is never zero, so a caller that reads the
/// import straight after starting it still sees the non-terminal status, exactly as
/// for [`super::RESOLUTION_SPAN`].
pub const IMPORT_SPAN: Duration = Duration::from_secs(3);

/// The `ResourceImportStatusType` value an import that has not finished yet
/// reports — the non-terminal status `ImportResourcesToDraftAppVersion` answers
/// with (one of [`crate::ops::types::RESOURCE_IMPORT_STATUS_TYPE_VALUES`], the enum
/// the model gives `ImportResourcesToDraftAppVersionResponse$status`).
pub const IMPORT_STATUS_PENDING: &str = "Pending";

/// The `ResourceImportStatusType` value a finished import reports — the terminal
/// status a read finds once [`IMPORT_SPAN`] has elapsed.
pub const IMPORT_STATUS_SUCCESS: &str = "Success";

/// The `ResourceImportStrategyType` value that REPLACES what earlier imports put
/// in the draft, as against `AddOnly`, which leaves it in place. The two values the
/// modelled enum carries (`smithy_query query="shape"
/// shape="ResourceImportStrategyType"`).
pub const IMPORT_STRATEGY_REPLACE_ALL: &str = "ReplaceAll";

/// The strategy an import that does not state one follows: the ADDITIVE one. A
/// request that asks for no replacement has nothing removed on its behalf, so the
/// resources and input sources the draft already holds stay as they are.
pub const IMPORT_STRATEGY_ADD_ONLY: &str = "AddOnly";

/// The `PhysicalResource$sourceType` of a resource an import DISCOVERED through an
/// input source, as against one a caller declared through the application's
/// template (`AppTemplate`) — the two values the modelled `ResourceSourceType` enum
/// carries.
pub const DISCOVERED_SOURCE_TYPE: &str = "Discovered";

/// The most input sources this emulator stores in ONE app version.
///
/// A MEMORY BOUND, not an AWS quota, for the same reason as [`super::MAX_APPS`]:
/// `ImportResourcesToDraftAppVersion` is reachable by any caller and registers one
/// record per source named, so without a ceiling an import loop grows the process
/// until the host is out of memory. Past it the operation answers its own modelled
/// `ServiceQuotaExceededException` (HTTP 402) — the channel AWS uses when a request
/// cannot be carried out because a limit is reached.
pub const MAX_INPUT_SOURCES_PER_APP_VERSION: usize = 100;

/// One import of one application's draft version.
///
/// The STATUS is not stored: it is derived from the clock in [`Self::status_at`],
/// so a read never has to write to move an import on and two readers at the same
/// instant cannot disagree about it.
#[derive(Debug, Clone)]
pub struct ResourceImport {
    /// When this import was started — the instant it entered its non-terminal
    /// status, which is the `statusChangeTime` a read finds while it is still
    /// running.
    pub started_at: SystemTime,
    /// When this import finishes: the instant the clock owes its move from the
    /// non-terminal status to the terminal one, whether or not anybody asks, and
    /// the `statusChangeTime` a read finds from then on.
    pub completes_at: SystemTime,
    /// The `sourceArns` this import REGISTERED — the distinct ARNs it read
    /// resources off, echoed by the response as the sources that were imported.
    /// One entry per source registered, so this is bounded by
    /// [`MAX_INPUT_SOURCES_PER_APP_VERSION`], the ceiling the import was weighed
    /// against before any source was read.
    pub source_arns: Vec<String>,
    /// The `terraformSources` this import registered; see [`Self::source_arns`].
    pub terraform_sources: Vec<TerraformSource>,
    /// The `eksSources` this import registered, one entry per cluster carrying the
    /// namespaces of it that were registered; see [`Self::source_arns`].
    pub eks_sources: Vec<EksSource>,
}

impl ResourceImport {
    /// An import started at `now` from the sources it registered, finishing one
    /// [`IMPORT_SPAN`] later.
    pub fn started_at(
        now: SystemTime,
        source_arns: Vec<String>,
        terraform_sources: Vec<TerraformSource>,
        eks_sources: Vec<EksSource>,
    ) -> Self {
        Self {
            started_at: now,
            completes_at: now + IMPORT_SPAN,
            source_arns,
            terraform_sources,
            eks_sources,
        }
    }

    /// This import's `ResourceImportStatusType` at `now`:
    /// [`IMPORT_STATUS_PENDING`] until the clock reaches [`Self::completes_at`],
    /// and [`IMPORT_STATUS_SUCCESS`] from then on.
    pub fn status_at(&self, now: SystemTime) -> &'static str {
        if now >= self.completes_at {
            IMPORT_STATUS_SUCCESS
        } else {
            IMPORT_STATUS_PENDING
        }
    }

    /// When this import last CHANGED status, as the reporting operation's
    /// `statusChangeTime` carries it: the instant it was started while it is still
    /// running, and the instant it finished once the clock has reached that.
    ///
    /// Derived from the same two instants the status is, so the timestamp a read
    /// reports always belongs to the status it reports beside it.
    pub fn status_change_time_at(&self, now: SystemTime) -> ::aws_smithy_types::DateTime {
        let changed_at = if now >= self.completes_at {
            self.completes_at
        } else {
            self.started_at
        };
        super::wire_timestamp(changed_at)
    }

    /// The `sourceArns` of this import as the response carries them: the sources it
    /// registered, and no member at all for an import that registered none of that
    /// kind — nothing is reported for a kind of source the request did not carry.
    pub fn reported_source_arns(&self) -> Option<Vec<String>> {
        (!self.source_arns.is_empty()).then(|| self.source_arns.clone())
    }

    /// The `terraformSources` of this import as the response carries them; see
    /// [`Self::reported_source_arns`].
    pub fn reported_terraform_sources(&self) -> Option<Vec<TerraformSource>> {
        (!self.terraform_sources.is_empty()).then(|| self.terraform_sources.clone())
    }

    /// The `eksSources` of this import as the response carries them; see
    /// [`Self::reported_source_arns`].
    pub fn reported_eks_sources(&self) -> Option<Vec<EksSource>> {
        (!self.eks_sources.is_empty()).then(|| self.eks_sources.clone())
    }
}

impl super::ComAmazonawsResiliencehubAwsresiliencehubState {
    /// Record `import` as the import of `app_arn`'s draft version, superseding the
    /// application's previous one, and hand back a copy of it.
    ///
    /// The caller has already established that `app_arn` names a stored
    /// application.
    pub fn record_draft_resource_import(
        &mut self,
        app_arn: &str,
        import: ResourceImport,
    ) -> ResourceImport {
        self.resource_imports
            .insert(app_arn.to_string(), import.clone());
        import
    }

    /// The import of `app_arn`'s draft version a read reports: the last one
    /// started for that application, and `None` for an application no import has
    /// been started for.
    pub fn draft_resource_import(&self, app_arn: &str) -> Option<&ResourceImport> {
        self.resource_imports.get(app_arn)
    }

    /// The same import, for writing — what a caller that moves the clock this
    /// import is waiting on reaches it through.
    pub fn draft_resource_import_mut(&mut self, app_arn: &str) -> Option<&mut ResourceImport> {
        self.resource_imports.get_mut(app_arn)
    }
}

/// The `ResourceNotFoundException` message for a read of an application's draft
/// import where no import has been started for it yet.
///
/// The application resolved, so the refusal is about the IMPORT: the service states
/// that the request an import status would be reported for was never made. FIXED
/// text — the refusal names no value, because the application the read addressed is
/// not what is missing.
pub fn no_resource_import_message() -> String {
    "Resource import request was never made.".to_string()
}

/// The `ValidationException` message for an import that names no source at all.
///
/// An import reads resources OFF input sources, so a request carrying none asks for
/// nothing to be imported; the sentence names the three members that carry a source,
/// which is what the caller has to supply.
pub fn no_import_source_message() -> String {
    "Invalid request. At least one of sourceArns, terraformSources or eksSources \
     must be specified."
        .to_string()
}

/// The `ValidationException` message for a `sourceArns` entry that names no kind of
/// source this service imports from, naming the value the request carried.
///
/// The same family as [`super::invalid_resource_type_message`]: the member did not
/// name something this service can work with, so the refusal names the member and
/// the value, [`super::elided`] first because it is a caller-supplied value of up
/// to 1024 characters.
pub fn unsupported_import_source_message(source_arn: &str) -> String {
    format!(
        "Invalid sourceArns. {} is not a CloudFormation stack or a Resource Groups \
         group.",
        super::elided(source_arn)
    )
}

/// The `ValidationException` message for a source whose OWNING service answers that
/// it holds nothing under that ARN.
///
/// The same family as [`super::absent_resource_mapping_message`], which refuses a
/// mapping of a physical resource its owner says is not there: an import of a stack
/// or a group that does not exist would register a source nothing backs, so the
/// refusal names the source that could not be resolved.
pub fn absent_import_source_message(source_arn: &str) -> String {
    format!(
        "Invalid sourceArns. The given source does not exist. Source ARN: {}",
        super::elided(source_arn)
    )
}

/// The `ServiceQuotaExceededException` message for an import that would leave one
/// app version holding more input sources than this emulator stores, naming the
/// ceiling — the same wording family as the per-version resource ceiling.
pub fn too_many_input_sources_message(requested: usize) -> String {
    format!(
        "App version cannot hold {requested} input sources; an app version holds at \
         most {MAX_INPUT_SOURCES_PER_APP_VERSION} input sources"
    )
}

/// The `ServiceQuotaExceededException` message for an import that would leave one
/// app version holding more resources than this emulator stores, naming the
/// ceiling.
pub fn too_many_imported_resources_message(requested: usize) -> String {
    format!(
        "App version cannot hold {requested} resources; an app version holds at most \
         {} resources",
        super::MAX_RESOURCES_PER_APP_VERSION
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an import's reported status and the instant it reports as its last
    /// status change come from the clock alone — the non-terminal status and the
    /// start instant until the import is due, the terminal status and the
    /// completion instant from then on.
    #[test]
    fn the_clock_alone_moves_an_import_on() {
        let started = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let import = ResourceImport::started_at(started, Vec::new(), Vec::new(), Vec::new());
        for (case, read_at, expected_status, expected_change) in [
            ("the instant it was started", started, IMPORT_STATUS_PENDING, started),
            (
                "one moment before it is due",
                started + IMPORT_SPAN - Duration::from_millis(1),
                IMPORT_STATUS_PENDING,
                started,
            ),
            (
                "the instant it is due",
                started + IMPORT_SPAN,
                IMPORT_STATUS_SUCCESS,
                started + IMPORT_SPAN,
            ),
            (
                "long after it is due",
                started + IMPORT_SPAN * 1_000,
                IMPORT_STATUS_SUCCESS,
                started + IMPORT_SPAN,
            ),
        ] {
            let actual_status = import.status_at(read_at);
            assert_eq!(
                actual_status, expected_status,
                "case {case:?}: expected status {expected_status:?}, got {actual_status:?}"
            );
            let actual_change = import.status_change_time_at(read_at);
            let expected_change = super::super::wire_timestamp(expected_change);
            assert_eq!(
                actual_change, expected_change,
                "case {case:?}: expected statusChangeTime {expected_change:?}, got \
                 {actual_change:?}"
            );
        }
    }

    /// RULE: a kind of source the request did not carry is reported by no member of
    /// the response, while one it did is echoed exactly.
    #[test]
    fn only_the_kinds_of_source_the_request_carried_are_reported() {
        let empty = ResourceImport::started_at(
            SystemTime::UNIX_EPOCH,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        assert!(
            empty.reported_source_arns().is_none()
                && empty.reported_terraform_sources().is_none()
                && empty.reported_eks_sources().is_none(),
            "case \"an import of no source\": expected every source member withheld, got \
             {:?} {:?} {:?}",
            empty.reported_source_arns(),
            empty.reported_terraform_sources(),
            empty.reported_eks_sources()
        );

        let arn = "arn:aws:cloudformation:us-east-1:000000000000:stack/one/abc".to_string();
        let carried = ResourceImport::started_at(
            SystemTime::UNIX_EPOCH,
            vec![arn.clone()],
            vec![TerraformSource {
                s3_state_file_url: "s3://bucket/state.tfstate".to_string(),
            }],
            Vec::new(),
        );
        let actual = carried.reported_source_arns();
        assert_eq!(
            actual,
            Some(vec![arn]),
            "case \"an import of one stack\": expected the ARN echoed, got {actual:?}"
        );
        assert!(
            carried
                .reported_terraform_sources()
                .is_some_and(|sources| sources.len() == 1),
            "case \"an import of one state file\": expected the state file echoed, got {:?}",
            carried.reported_terraform_sources()
        );
        assert!(
            carried.reported_eks_sources().is_none(),
            "case \"an import of no cluster\": expected eksSources withheld, got {:?}",
            carried.reported_eks_sources()
        );
    }
}
