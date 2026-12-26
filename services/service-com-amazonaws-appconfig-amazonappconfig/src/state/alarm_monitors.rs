// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch alarms an environment's `Monitors` name, and what they have already made
//! due for a deployment in flight into that environment.
//!
//! `Monitors` is "Amazon CloudWatch alarms to monitor during the deployment process"
//! (`smithy_query(query="shape",shape="Monitor")`), and `FinalBakeTimeInMinutes` is "the
//! amount of time that AppConfig monitors for Amazon CloudWatch alarms before considering
//! the deployment to be complete and no longer eligible for automatic rollback" — so while
//! a deployment is in flight the SERVICE watches the alarms its environment names and rolls
//! the deployment back itself when one of them is alarming, with no `StopDeployment` from
//! the caller. The window ends when the deployment completes: a completed deployment is "no
//! longer eligible for automatic rollback".
//!
//! Two things can end a monitored deployment that way, and both are read rather than
//! guessed at:
//!
//! * the alarm does not report the healthy state — the state belongs to the account's
//!   CloudWatch store in the SAME shared engine, the records `PutMetricAlarm`,
//!   `PutCompositeAlarm`, `PutLogAlarm` and `SetAlarmState` wrote, so it is read from there
//!   ([`MonitorHealth::read`]);
//! * the alarm cannot be read at all — because the account holds no alarm with the ARN the
//!   monitor names, or because `AlarmRoleArn` — "ARN of an Identity and Access Management
//!   (IAM) role for AppConfig to monitor `AlarmArn`" — names a role of this account whose
//!   trust policy does not let [`SERVICE_PRINCIPAL`] assume it, or names one whose own
//!   PERMISSIONS do not carry the read AppConfig makes of that alarm ([`role_grant`]) — so
//!   the monitoring the deployment was started under cannot happen and the deployment is not
//!   left running unmonitored.
//!
//! Either way the rollback is a transition the CLOCK already made due: the alarm entered
//! its state at an instant of its own, the trust policy withheld the grant from the start,
//! and AppConfig's watch of the alarm was owed from the first monitoring instant of the
//! deployment — so [`settle`] may be called by a reporting operation. It cannot make a
//! later caller see anything the clock had not already made true.
//!
//! An engine carrying no CloudWatch store at all shows NOTHING, and so does a role the
//! account's IAM holds none of: nothing can then be read about any alarm or any role, so the
//! deployment goes ahead rather than being rolled back for a state nothing could be read
//! from — the same reading
//! `service-com-amazonaws-codedeploy-codedeploy-20141006`'s
//! `state::service_role::unassumable_role_message` takes of a service role.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

use crate::ops::types::Monitor;

/// Whether the role a monitor names may READ the alarm it names: the permissions in force on
/// that role, decided against the read AppConfig makes of that alarm.
pub mod role_grant;

/// The CloudWatch store an environment's monitors are read from: that service's OWN state
/// struct, reached through the SAME shared engine this service's store lives in.
type CloudWatchState = cloudwatch::ComAmazonawsCloudwatchGraniteserviceversion20100801State;

/// The IAM store a monitor's `AlarmRoleArn` is resolved against: that service's OWN state
/// struct, in the same shared engine, so the records `CreateRole` wrote are what is read.
type IamState = iam::ComAmazonawsIamAwsidentitymanagementv20100508State;

/// The alarm state a monitored deployment goes on under — CloudWatch's healthy
/// `StateValue`, read through THAT service's own constant so the two services cannot
/// disagree about how it is spelled. Every other state of a monitored alarm ends the
/// deployment ([`Breach::Alarming`]).
pub const ALARM_STATE_HEALTHY: &str = cloudwatch::ALARM_STATE_OK;

/// The alarm state a monitored deployment is rolled back by — one of CloudWatch's three
/// `StateValue`s, read through THAT service's own constant so the two services cannot
/// disagree about how the alarming state is spelled.
pub const ALARM_STATE_ALARMING: &str = cloudwatch::ALARM_STATE_ALARM;

/// The service principal AppConfig monitors an alarm as.
///
/// A role AppConfig is to monitor an alarm under has to trust this principal for
/// `sts:AssumeRole`; the AppConfig User Guide's monitoring step ("Configuring Amazon
/// CloudWatch alarms for AppConfig") gives exactly that trust relationship.
pub const SERVICE_PRINCIPAL: &str = "appconfig.amazonaws.com";

/// The most environments one [`settle`] call watches, and the most alarms and roles one read
/// of the CloudWatch and IAM stores keeps.
///
/// Well above AppConfig's own published bound of five monitors per environment times the
/// environments one account holds deployments in flight into, so no realistic store is cut
/// short by it; a store holding more contributes the first ones walked, which is the "what
/// cannot be finished being read shows nothing" reading every cross-store read in this tree
/// takes.
pub const MAX_WATCHED: usize = 512;

/// Why AppConfig rolls a monitored deployment back, and which of the environment's monitors
/// showed it.
///
/// One rollback is one act of the service, so a breach that names monitors carries EVERY
/// monitor of its kind the snapshot showed rather than the first of them: the sentence the
/// rollback is described by names them ([`Self::description`]), and a client reading it has to
/// learn which of the alarms it declared ended the rollout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Breach {
    /// The monitored alarms named here are NOT reporting the healthy state
    /// ([`ALARM_STATE_HEALTHY`]), since the earliest instant one of them entered the state it
    /// reports.
    ///
    /// A monitored deployment goes ahead only while the alarms the environment names say the
    /// deployment is well: an alarm that is alarming says it is not, and one that cannot say
    /// — the state it reports while it has no data to judge on — has not said so either, so
    /// both end the rollout. The alarms' own states are what this records, whichever of the
    /// two each of them is.
    Alarming {
        /// The ARNs of those alarms, in the order the environment declares their monitors.
        alarm_arns: Vec<String>,
        /// The earliest instant one of them entered the state it reports.
        since: SystemTime,
    },
    /// The account holds no alarm AppConfig can read with the ARNs the monitors named here
    /// carry, so AppConfig has no alarm to watch at all: the monitoring the deployment was
    /// started under cannot be performed, and as far as that monitoring is concerned those
    /// monitors are not there.
    ///
    /// Either the account holds no alarm with that ARN, or the monitor role's own permissions
    /// do not carry the read AppConfig makes of it ([`role_grant`]): AppConfig reads the alarm
    /// through that role, so an alarm the role may not describe is one the monitoring finds
    /// nothing at, which is what the rollback then states
    /// ([`monitors_do_not_exist`]).
    Unreadable {
        /// The ARNs of those monitors, in the order the environment declares them.
        alarm_arns: Vec<String>,
    },
    /// The monitored alarm cannot be read, because the monitor role does not let
    /// [`SERVICE_PRINCIPAL`] assume it.
    ///
    /// Reported on its own rather than with the monitors AppConfig holds no alarm for: the
    /// alarm is there and the ROLE is what AppConfig could not use, which is what the
    /// recorded rollback states ([`unable_to_assume_monitor_role`]) — the one place an
    /// operator can tell a broken trust policy from a monitor pointing at nothing.
    Unmonitorable { alarm_arn: String, role_arn: String },
}

impl Breach {
    /// The `TriggeredBy` the rollback's event carries.
    ///
    /// The enum's members are `USER`, `APPCONFIG`, `CLOUDWATCH_ALARM` and `INTERNAL_ERROR`,
    /// and "events can be triggered by a user, AppConfig, an Amazon CloudWatch alarm, or an
    /// internal error" (`smithy_query(query="shape",shape="DeploymentEvent")`): a rollback an
    /// alarm initiated is the ALARM's; one AppConfig performed because the account holds no
    /// such alarm is APPCONFIG's own act, since the alarm said nothing and nothing failed
    /// inside the service either; and one it performed because it could not take the monitor
    /// role on is attributed to the error that stopped the monitoring.
    pub fn triggered_by(&self) -> &'static str {
        match self {
            Self::Alarming { .. } => super::TRIGGERED_BY_CLOUDWATCH_ALARM,
            Self::Unreadable { .. } => super::TRIGGERED_BY_APPCONFIG,
            Self::Unmonitorable { .. } => super::TRIGGERED_BY_INTERNAL_ERROR,
        }
    }

    /// The rollback event's `Description`.
    ///
    /// "Descriptions include … the Amazon Web Services account or the Amazon CloudWatch
    /// alarm ARN that initiated a rollback"
    /// (`smithy_query(query="doc",shape="DeploymentEvent",member="Description")`): the ARN
    /// appears INSIDE AppConfig's own sentence about what the monitors showed, never as the
    /// whole description ([`monitors_in_alarm`], [`monitors_do_not_exist`]). A rollback the
    /// monitor ROLE caused states that role instead, because that is what AppConfig could not
    /// use ([`unable_to_assume_monitor_role`]).
    pub fn description(&self) -> String {
        match self {
            Self::Alarming { alarm_arns, .. } => monitors_in_alarm(alarm_arns),
            Self::Unreadable { alarm_arns } => monitors_do_not_exist(alarm_arns),
            Self::Unmonitorable { role_arn, .. } => unable_to_assume_monitor_role(role_arn),
        }
    }

    /// The instant this breach made the rollback due for a deployment started at
    /// `started_at`.
    ///
    /// AppConfig watches the alarms of a deployment it is working on, so a breach is
    /// observed at a monitoring instant of THAT deployment and never before it began: an
    /// alarm that went alarming while the deployment was in flight is observed when it did,
    /// and one that was already alarming when the deployment started — like a trust policy
    /// that withheld the grant all along — is observed at the deployment's FIRST monitoring
    /// instant, one stage span in ([`super::STAGE_DURATION`]), so a caller reading the
    /// deployment straight after starting it still sees it in flight.
    pub fn due_from(&self, started_at: SystemTime) -> SystemTime {
        let first_watch = started_at
            .checked_add(super::STAGE_DURATION)
            .unwrap_or(started_at);
        match self {
            Self::Alarming { since, .. } => (*since).max(first_watch),
            Self::Unreadable { .. } | Self::Unmonitorable { .. } => first_watch,
        }
    }
}

/// One deployment in flight whose environment declares monitors: everything needed to read
/// those monitors and to decide what they already made due for it.
#[derive(Debug, Clone)]
struct Watched {
    application_id: String,
    environment_id: String,
    deployment_number: i32,
    started_at: SystemTime,
    /// The instant the deployment stops being eligible for automatic rollback: its own
    /// completion ([`super::Deployment::monitored_until`]).
    monitored_until: SystemTime,
    /// The environment's monitors, in the order it declares them.
    monitors: Vec<Monitor>,
}

/// What one monitored alarm the account's CloudWatch store holds reports about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AlarmReading {
    /// The alarm's `StateValue`, and `None` for an alarm reporting none at all.
    state_value: Option<String>,
    /// The instant it entered that state.
    since: SystemTime,
    /// Which read AppConfig has to be permitted to make of this alarm for its state to be
    /// readable at all ([`role_grant::AlarmRead`]), which is decided by what the alarm derives
    /// its state from.
    read: role_grant::AlarmRead,
    /// Whether the alarm's actions are enabled: `ActionsEnabled` is "indicates whether
    /// actions should be executed during any changes to the alarm state"
    /// (`smithy_query(query="shape",shape="MetricAlarm")`), and the rollback AppConfig makes
    /// when a monitored alarm reports trouble is such an action — an alarm whose actions are
    /// turned off executes none, so it ends no deployment whatever state it reports.
    actions_enabled: bool,
}

/// What the account's CloudWatch and IAM stores show about the alarms a set of monitors
/// name, as ONE snapshot.
///
/// Built with those stores' guards held and holding none afterwards, and read from ONE
/// snapshot, so two deployments settled by the same call cannot disagree about an alarm.
#[derive(Debug, Clone, Default)]
pub struct MonitorHealth {
    /// What each monitored alarm the CloudWatch store HOLDS reports about itself, by ARN.
    alarms: BTreeMap<String, AlarmReading>,
    /// Whether the account's alarms could be read at all: `false` for an engine carrying no
    /// CloudWatch store, where nothing is known about any alarm and so nothing is breached.
    readable: bool,
    /// The monitor role ARNs the account's IAM shows [`SERVICE_PRINCIPAL`] cannot assume.
    unassumable: BTreeSet<String>,
    /// The monitors whose role the account's IAM shows is not permitted the read AppConfig
    /// makes of their alarm, as `(AlarmRoleArn, AlarmArn)` pairs ([`role_grant`]).
    ///
    /// Held per PAIR rather than per role: one role may monitor several alarms, and a grant
    /// that carries the read of one of them need not carry the read of another.
    unpermitted: BTreeSet<(String, String)>,
}

impl MonitorHealth {
    /// The snapshot in which nothing is breached: what an engine carrying neither store
    /// shows.
    pub fn none() -> Self {
        Self::default()
    }

    /// What the two stores show about the alarms and roles `monitors` name.
    ///
    /// Only the ARNs the monitors actually name are looked up, so a store holding alarms and
    /// roles nothing monitors is not walked for them.
    pub fn read<'monitors, Eng: Send + Sync + 'static>(
        engine: &Eng,
        monitors: impl IntoIterator<Item = &'monitors Monitor>,
    ) -> Self {
        let mut alarm_arns: BTreeSet<&str> = BTreeSet::new();
        let mut monitored: BTreeSet<(&str, &str)> = BTreeSet::new();
        for monitor in monitors {
            if alarm_arns.len() < MAX_WATCHED && !monitor.alarm_arn.is_empty() {
                alarm_arns.insert(monitor.alarm_arn.as_str());
            }
            if let Some(role_arn) = monitor
                .alarm_role_arn
                .as_deref()
                .filter(|role_arn| !role_arn.is_empty())
            {
                if monitored.len() < MAX_WATCHED {
                    monitored.insert((role_arn, monitor.alarm_arn.as_str()));
                }
            }
        }
        let (alarms, readable) = alarms_at(engine, &alarm_arns);
        let (unassumable, unpermitted) = roles_at(engine, &monitored, &alarms);
        Self {
            alarms,
            readable,
            unassumable,
            unpermitted,
        }
    }

    /// The breach this snapshot shows of `monitors`, naming every monitor that showed it in
    /// the order the environment declares them, or `None` when it shows none.
    ///
    /// A monitor whose role cannot be assumed is breached whatever the alarm says: AppConfig
    /// cannot read that alarm at all, so no state of it is evidence of anything. An alarm the
    /// account holds none of, and one the monitor role's own permissions do not carry the read
    /// of ([`role_grant`]), are breached for the same reason — there is no alarm AppConfig's
    /// monitoring reaches — while an alarm nothing at all could be read about (an engine
    /// carrying no CloudWatch store) breaches nothing, because then nothing is known about any
    /// alarm of the account rather than about this one.
    ///
    /// A monitor AppConfig cannot read decides what the rollback REPORTS, whatever the
    /// monitors it could read say: the picture those monitors give is incomplete, so the
    /// rollback is the one AppConfig performs for a monitor it could not read rather than the
    /// one an alarm initiated. That is the same reading applied across monitors that this
    /// already applies within one of them, and the role it could not take on is the most
    /// specific of those readings, so it is the one reported.
    pub fn breach(&self, monitors: &[Monitor]) -> Option<Breach> {
        let mut unmonitorable: Option<(String, String)> = None;
        let mut unreadable: Vec<String> = Vec::new();
        let mut alarming: Vec<String> = Vec::new();
        let mut since: Option<SystemTime> = None;
        for monitor in monitors {
            let role_arn = monitor.alarm_role_arn.as_deref().unwrap_or_default();
            if self.unassumable.contains(role_arn) {
                unmonitorable = unmonitorable
                    .or_else(|| Some((monitor.alarm_arn.clone(), role_arn.to_string())));
                continue;
            }
            if !self.readable {
                continue;
            }
            // A monitor whose role is not permitted the read AppConfig makes of its alarm is
            // one AppConfig has no readable alarm for, exactly like a monitor naming an alarm
            // the account holds none of ([`role_grant`]).
            let permitted = !self
                .unpermitted
                .contains(&(role_arn.to_string(), monitor.alarm_arn.clone()));
            let Some(reading) = self
                .alarms
                .get(&monitor.alarm_arn)
                .filter(|_| permitted)
            else {
                unreadable.push(monitor.alarm_arn.clone());
                continue;
            };
            if !reading.actions_enabled {
                continue;
            }
            // Only the healthy state lets the rollout go on: see [`Breach::Alarming`].
            if reading.state_value.as_deref() == Some(ALARM_STATE_HEALTHY) {
                continue;
            }
            alarming.push(monitor.alarm_arn.clone());
            // The earliest of them is what made the rollback due: see [`Breach::due_from`].
            since = Some(since.map_or(reading.since, |held| held.min(reading.since)));
        }
        if let Some((alarm_arn, role_arn)) = unmonitorable {
            return Some(Breach::Unmonitorable {
                alarm_arn,
                role_arn,
            });
        }
        if !unreadable.is_empty() {
            return Some(Breach::Unreadable {
                alarm_arns: unreadable,
            });
        }
        let since = since?;
        Some(Breach::Alarming {
            alarm_arns: alarming,
            since,
        })
    }
}

/// The separator between the monitors AppConfig's rollback sentences name, which is the one
/// a list of them is rendered with in the recorded descriptions
/// ([`monitors_in_alarm`], [`monitors_do_not_exist`]).
const MONITOR_LIST_SEPARATOR: &str = ", ";

/// `Description` for the rollback AppConfig performs when the monitors an environment
/// declares are not reporting the deployment well.
///
/// Fixed text plus the one variable part: the monitored `AlarmArn`s, taken from the
/// environment's `Monitors` in the order it declares them and rendered as the list the
/// recorded description renders them as. Nothing of any one request is stored here.
pub fn monitors_in_alarm(alarm_arns: &[String]) -> String {
    format!(
        "The following CloudWatch monitors are in alarm: [{}]",
        alarm_arns.join(MONITOR_LIST_SEPARATOR)
    )
}

/// `Description` for the rollback AppConfig performs when the account holds no alarm with the
/// ARN a monitor names, so as far as AppConfig's monitoring is concerned those monitors are
/// not there.
///
/// Fixed text plus the one variable part, exactly as [`monitors_in_alarm`] carries it.
pub fn monitors_do_not_exist(alarm_arns: &[String]) -> String {
    format!(
        "The following CloudWatch monitors do not exist: [{}]",
        alarm_arns.join(MONITOR_LIST_SEPARATOR)
    )
}

/// `Description` for the rollback AppConfig performs when it cannot assume the role an
/// environment's monitor named, which is what left the monitored alarm unreadable.
///
/// Fixed text plus the one variable part: the `AlarmRoleArn` taken from the environment's
/// `Monitors`. Nothing of any one request is stored here.
pub fn unable_to_assume_monitor_role(role_arn: &str) -> String {
    format!("Unable to assume environment monitor role: {role_arn}")
}

/// The member a `Monitor` names the monitoring role at, as a validation clause spells a
/// member path: `AlarmRoleArn` in lowerCamel.
pub const ALARM_ROLE_ARN_MEMBER: &str = "alarmRoleArn";

/// Why `monitors` is no `MonitorList` AppConfig will hold an environment to, or `None` when
/// every monitor in it can be watched.
///
/// `AlarmRoleArn` is the "ARN of an Identity and Access Management (IAM) role for AppConfig
/// to monitor `AlarmArn`"
/// (`smithy_query(query="doc",shape="Monitor",member="AlarmRoleArn")`) — the role the read
/// of that alarm is made under ([`role_grant`]) — so a monitor that names none declares an
/// alarm AppConfig has no way to watch, and an environment holding one would carry a
/// rollback trigger that can never fire. AppConfig requires it: the member is optional in
/// the model, which makes this a service-side rule rather than one the schema walk can
/// refuse, and the recorded refusal states it as the null-member validation error below.
///
/// The monitors are walked in the order the request declares them, so the monitor the
/// refusal is about is the first one a caller reading the list would reach. Every operation
/// that SETS an environment's `Monitors` — the create and the update — refuses through this
/// one function, so the two cannot drift apart.
#[must_use]
pub fn first_monitor_rejection(monitors: &[Monitor]) -> Option<String> {
    monitors
        .iter()
        .any(|monitor| monitor.alarm_role_arn.is_none())
        .then(monitor_role_required_message)
}

/// How AppConfig refuses a `Monitor` that names no role for AppConfig to read its alarm
/// under.
///
/// Stated in the same `N validation error detected: …` envelope every cross-field rule of
/// this service is stated in (`super::retrieval_role_required_message`), naming the member
/// that was null and the requirement it broke. Nothing of the request is echoed: the member
/// carried no value to echo.
#[must_use]
pub fn monitor_role_required_message() -> String {
    format!(
        "1 validation error detected: Value null at '{ALARM_ROLE_ARN_MEMBER}' failed to \
         satisfy constraint: Member must not be null."
    )
}

/// What the account's CloudWatch store reports about each of `alarm_arns` it HOLDS, and
/// whether that store could be read at all.
///
/// All three kinds of alarm CloudWatch holds are read — a monitor carries an alarm ARN and
/// not the kind of alarm behind it — and each reports its own `StateValue`, `ActionsEnabled`
/// and ARN, plus the read AppConfig makes of it ([`role_grant::AlarmRead`]), which is the
/// alarm KIND's: only a composite alarm derives its state from other alarms.
fn alarms_at<Eng: Send + Sync + 'static>(
    engine: &Eng,
    alarm_arns: &BTreeSet<&str>,
) -> (BTreeMap<String, AlarmReading>, bool) {
    let mut readings = BTreeMap::new();
    if alarm_arns.is_empty() {
        return (readings, false);
    }
    let Some(state) = cloudwatch::service_state(engine) else {
        return (readings, false);
    };
    let guard = state.lock();
    let store: &CloudWatchState = &guard;
    let metric = store.alarms.values().map(|stored| {
        (
            &stored.alarm.state_value,
            &stored.alarm.state_updated_timestamp,
            &stored.alarm.alarm_arn,
            stored.alarm.actions_enabled,
            role_grant::AlarmRead::AtItsOwnArn,
        )
    });
    let composite = store.composite_alarms.values().map(|stored| {
        (
            &stored.alarm.state_value,
            &stored.alarm.state_updated_timestamp,
            &stored.alarm.alarm_arn,
            stored.alarm.actions_enabled,
            role_grant::AlarmRead::AcrossEveryAlarm,
        )
    });
    let logs = store.log_alarms.values().map(|stored| {
        (
            &stored.alarm.state_value,
            &stored.alarm.state_updated_timestamp,
            &stored.alarm.alarm_arn,
            stored.alarm.actions_enabled,
            role_grant::AlarmRead::AtItsOwnArn,
        )
    });
    for (state_value, state_updated, arn, actions_enabled, read) in
        metric.chain(composite).chain(logs)
    {
        if readings.len() >= MAX_WATCHED {
            break;
        }
        let Some(arn) = arn.as_deref().filter(|arn| alarm_arns.contains(*arn)) else {
            continue;
        };
        // An alarm reporting no `StateUpdatedTimestamp` reports no instant it entered the
        // state at, which is read as "already in it": the earliest instant there is, so the
        // breach is observed at the deployment's first monitoring instant.
        let since = state_updated
            .as_ref()
            .map_or(SystemTime::UNIX_EPOCH, |stamp| {
                at_epoch_secs(cloudwatch::from_timestamp(stamp))
            });
        readings.insert(
            arn.to_string(),
            AlarmReading {
                state_value: state_value.clone(),
                since,
                read,
                // "The default is TRUE." (`PutMetricAlarm$ActionsEnabled`), which is also
                // what an alarm reporting nothing for it is read as.
                actions_enabled: actions_enabled.unwrap_or(true),
            },
        );
    }
    (readings, true)
}

/// What the account's IAM shows about the monitor ROLES of `monitored` — the
/// `(AlarmRoleArn, AlarmArn)` pairs an environment's monitors name: which of those roles
/// [`SERVICE_PRINCIPAL`] cannot assume, and which of the pairs name a read the role's own
/// permissions do not carry ([`role_grant`]).
///
/// Both readings are taken in ONE pass over the store, with its guard held once: they are two
/// readings of the same role records, and a monitor is unreadable under either of them.
///
/// An ARN the IAM store holds no role for is NOT evidence of a missing trust or of a missing
/// grant — the role may belong to another account, or to a client that never told this
/// emulator about it — so it is left out, and so is a role whose documents this emulator
/// cannot read. Only what the account's own records STATE is reported. A role that cannot be
/// assumed at all is reported as that and nothing further: its permissions decide nothing once
/// AppConfig cannot take it on.
fn roles_at<Eng: Send + Sync + 'static>(
    engine: &Eng,
    monitored: &BTreeSet<(&str, &str)>,
    alarms: &BTreeMap<String, AlarmReading>,
) -> (BTreeSet<String>, BTreeSet<(String, String)>) {
    let mut unassumable = BTreeSet::new();
    let mut unpermitted = BTreeSet::new();
    if monitored.is_empty() {
        return (unassumable, unpermitted);
    }
    let Some(state) = iam::service_state(engine) else {
        return (unassumable, unpermitted);
    };
    let guard = state.lock();
    let store: &IamState = &guard;
    let role_arns: BTreeSet<&str> = monitored.iter().map(|(role_arn, _)| *role_arn).collect();
    for role_arn in role_arns {
        if unassumable.len() >= MAX_WATCHED {
            break;
        }
        let Some(role) = store.roles.values().find(|role| role.arn == *role_arn) else {
            continue;
        };
        // The rule itself is IAM's, not this service's, so it is read through the ONE
        // evaluator every service that resolves a caller-supplied service role shares: the
        // statement must name the principal and `sts:AssumeRole`, an explicit `Deny` wins
        // over any `Allow`, and the document is percent-decoded before it is parsed.
        let trust_withheld = role.assume_role_policy_document.as_deref().is_some_and(|document| {
            ::service_common::iam_trust_policy::admits_service_principal(document, SERVICE_PRINCIPAL)
                == Some(false)
        });
        if trust_withheld {
            unassumable.insert(role_arn.to_string());
            continue;
        }
        let Some(documents) = role_grant::role_documents(store, role_arn) else {
            continue;
        };
        // The documents are read ONCE for every alarm this role monitors: one role may
        // monitor several, and each is a request of its own against the same policies.
        let prepared = ::service_common::iam_authorization::prepare_documents(&documents);
        for (_, alarm_arn) in monitored.iter().filter(|(named, _)| *named == role_arn) {
            // An alarm the account holds none of is already unreadable, and nothing is known
            // about which read it would have taken.
            let Some(reading) = alarms.get(*alarm_arn) else {
                continue;
            };
            if role_grant::withholds_alarm_read(&prepared, alarm_arn, reading.read) {
                unpermitted.insert((role_arn.to_string(), (*alarm_arn).to_string()));
            }
        }
    }
    (unassumable, unpermitted)
}

/// Epoch seconds as an instant.
///
/// An instant the duration type cannot represent — a value that is not a finite, positive
/// number of seconds, or one too large for it — is read as the earliest instant there is,
/// which is the same reading an absent one gets ([`alarming_at`]): nothing here panics on a
/// stored value, however it got there.
fn at_epoch_secs(secs: f64) -> SystemTime {
    if !secs.is_finite() || secs <= 0.0 {
        return SystemTime::UNIX_EPOCH;
    }
    std::time::Duration::try_from_secs_f64(secs)
        .ok()
        .and_then(|since_epoch| SystemTime::UNIX_EPOCH.checked_add(since_epoch))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Roll back every deployment in flight whose environment's monitors already made a
/// rollback due at `now`, and bring the environments holding them up to the state that
/// leaves them in.
///
/// Call it with no store lock held, from the handler's `&*self.engine`, BEFORE the
/// operation materialises the environment it reads: a breach that fell due while the
/// deployment was still in flight is what the clock owed, so it is applied before the
/// completion a later instant would otherwise have owed.
///
/// Reads this service's store first and touches CloudWatch and IAM only when an environment
/// with monitors is actually holding a deployment in flight, so an account using no monitors
/// pays one lock for it.
pub fn settle<Eng: Send + Sync + 'static>(engine: &Eng, now: SystemTime) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let watched: Vec<Watched> = {
        let guard = state.lock();
        watched_deployments(&guard)
    };
    if watched.is_empty() {
        return;
    }
    let health = MonitorHealth::read(
        engine,
        watched.iter().flat_map(|watch| watch.monitors.iter()),
    );
    let mut store = state.lock();
    for watch in &watched {
        let Some(breach) = health.breach(&watch.monitors) else {
            continue;
        };
        let due = breach.due_from(watch.started_at);
        // Only a breach the clock has already reached, and one that fell due while this
        // deployment was still eligible for automatic rollback, rolls it back.
        if due > now || due >= watch.monitored_until {
            continue;
        }
        let Some(environment) = store
            .application_mut(&watch.application_id)
            .and_then(|application| application.environments.get_mut(&watch.environment_id))
        else {
            continue;
        };
        if let Some(deployment) = environment.deployments.get_mut(&watch.deployment_number) {
            roll_back(deployment, &breach, due);
        }
        // The rollback itself falls due at an instant of its own, which the clock may have
        // reached too: the environment is brought up to whatever this left it owing.
        environment.materialize(now);
    }
}

/// The deployments in flight whose environment declares monitors.
fn watched_deployments(store: &super::ComAmazonawsAppconfigAmazonappconfigState) -> Vec<Watched> {
    let mut watched = Vec::new();
    for application in store.all_applications() {
        for environment in application.environments.values() {
            if environment.monitors.is_empty() {
                continue;
            }
            for deployment in environment.deployments.values() {
                if watched.len() >= MAX_WATCHED {
                    return watched;
                }
                if !deployment.is_in_flight() {
                    continue;
                }
                watched.push(Watched {
                    application_id: environment.application_id.clone(),
                    environment_id: environment.id.clone(),
                    deployment_number: deployment.deployment_number,
                    started_at: deployment.started_at,
                    monitored_until: deployment.monitored_until(),
                    monitors: environment.monitors.clone(),
                });
            }
        }
    }
    watched
}

/// Start the rollback `breach` made due at `due` on `deployment`, and attribute the events
/// it logs to what asked for it.
///
/// The rollback is AppConfig's own, so it is the one [`super::Deployment::begin_rollback`]
/// performs — the deployment reports it in progress and the clock owes the `ROLLED_BACK` it
/// ends in — and only the attribution and the description are the breach's, the same way an
/// extension's abort directive records itself
/// (`super::extension_actions::apply_roll_back`). The description is also recorded ON the
/// deployment ([`super::Deployment::rollback_description`]), so the event the clock logs when
/// the rollback finishes names the same cause as the one that said it started.
fn roll_back(deployment: &mut super::Deployment, breach: &Breach, due: SystemTime) {
    if deployment.begin_rollback(due).is_err() {
        return;
    }
    let description = breach.description();
    if let Some(event) = deployment.event_log.last_mut() {
        event.triggered_by = Some(breach.triggered_by().to_string());
        event.description = Some(description.clone());
    }
    deployment.rollback_description = Some(description);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant a breach is observed at never precedes the deployment's first monitoring
    /// instant, and is the alarm's own instant once the deployment is under way.
    #[test]
    fn a_breach_is_observed_at_a_monitoring_instant_of_the_deployment() {
        let started_at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
        let first_watch = started_at + super::super::STAGE_DURATION;
        let rows: [(&str, Breach, SystemTime); 3] = [
            (
                "an alarm that was already alarming",
                Breach::Alarming {
                    alarm_arns: vec![
                        "arn:aws:cloudwatch:us-east-1:111122223333:alarm:a".to_string()
                    ],
                    since: SystemTime::UNIX_EPOCH,
                },
                first_watch,
            ),
            (
                "an alarm that went alarming while the deployment was in flight",
                Breach::Alarming {
                    alarm_arns: vec![
                        "arn:aws:cloudwatch:us-east-1:111122223333:alarm:b".to_string()
                    ],
                    since: started_at + std::time::Duration::from_secs(30),
                },
                started_at + std::time::Duration::from_secs(30),
            ),
            (
                "a monitor role AppConfig cannot assume",
                Breach::Unmonitorable {
                    alarm_arn: "arn:aws:cloudwatch:us-east-1:111122223333:alarm:c".to_string(),
                    role_arn: "arn:aws:iam::111122223333:role/monitor".to_string(),
                },
                first_watch,
            ),
        ];
        for (case, breach, expected) in rows {
            let actual = breach.due_from(started_at);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the breach due at {expected:?}, got {actual:?}"
            );
        }
    }

    /// A monitor whose role cannot be assumed is breached whatever its alarm says, the state
    /// of a readable alarm decides otherwise, and the monitors are examined in the order the
    /// environment declares them.
    #[test]
    fn the_role_a_monitor_names_decides_before_the_state_of_its_alarm() {
        let alarm = "arn:aws:cloudwatch:us-east-1:111122223333:alarm:watched".to_string();
        let role = "arn:aws:iam::111122223333:role/monitor".to_string();
        let health = MonitorHealth {
            alarms: BTreeMap::from([(
                alarm.clone(),
                AlarmReading {
                    state_value: Some(ALARM_STATE_ALARMING.to_string()),
                    since: SystemTime::UNIX_EPOCH,
                    read: role_grant::AlarmRead::AtItsOwnArn,
                    actions_enabled: true,
                },
            )]),
            readable: true,
            unassumable: BTreeSet::from([role.clone()]),
            unpermitted: BTreeSet::new(),
        };
        let with_role = vec![Monitor {
            alarm_arn: alarm.clone(),
            alarm_role_arn: Some(role.clone()),
        }];
        assert_eq!(
            health.breach(&with_role),
            Some(Breach::Unmonitorable {
                alarm_arn: alarm.clone(),
                role_arn: role.clone(),
            }),
            "case \"an unassumable role\": expected the unreadable monitor to decide, got {:?}",
            health.breach(&with_role)
        );
        let without_role = vec![Monitor {
            alarm_arn: alarm.clone(),
            alarm_role_arn: None,
        }];
        assert_eq!(
            health.breach(&without_role),
            Some(Breach::Alarming {
                alarm_arns: vec![alarm.clone()],
                since: SystemTime::UNIX_EPOCH,
            }),
            "case \"no role at all\": expected the alarm's own state to decide, got {:?}",
            health.breach(&without_role)
        );
        let elsewhere = vec![Monitor {
            alarm_arn: "arn:aws:cloudwatch:us-east-1:111122223333:alarm:held-by-nobody"
                .to_string(),
            alarm_role_arn: None,
        }];
        assert_eq!(
            health.breach(&elsewhere),
            Some(Breach::Unreadable {
                alarm_arns: vec![elsewhere[0].alarm_arn.clone()],
            }),
            "case \"an alarm the account holds none of\": expected the unreadable monitor, got \
             {:?}",
            health.breach(&elsewhere)
        );
        assert_eq!(
            MonitorHealth::none().breach(&with_role),
            None,
            "case \"nothing read\": a snapshot that shows nothing breaches nothing"
        );
    }

    /// An alarm whose actions are turned off executes none, so it ends no deployment
    /// whatever state it reports; the same alarm with its actions on does.
    #[test]
    fn an_alarm_whose_actions_are_disabled_ends_no_deployment() {
        let alarm = "arn:aws:cloudwatch:us-east-1:111122223333:alarm:muted".to_string();
        let monitors = vec![Monitor {
            alarm_arn: alarm.clone(),
            alarm_role_arn: None,
        }];
        for (case, actions_enabled, expected) in [
            ("an alarm whose actions are disabled", false, None),
            (
                "the same alarm with its actions enabled",
                true,
                Some(Breach::Alarming {
                    alarm_arns: vec![alarm.clone()],
                    since: SystemTime::UNIX_EPOCH,
                }),
            ),
        ] {
            let health = MonitorHealth {
                alarms: BTreeMap::from([(
                    alarm.clone(),
                    AlarmReading {
                        state_value: Some(ALARM_STATE_ALARMING.to_string()),
                        since: SystemTime::UNIX_EPOCH,
                        read: role_grant::AlarmRead::AtItsOwnArn,
                        actions_enabled,
                    },
                )]),
                readable: true,
                unassumable: BTreeSet::new(),
                unpermitted: BTreeSet::new(),
            };
            let actual = health.breach(&monitors);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a monitor whose role is not permitted the read AppConfig makes of its alarm is
    /// breached exactly as a monitor the account holds no alarm for — AppConfig's own
    /// rollback, describing the monitor as one that does not exist — whatever state that
    /// alarm reports, while the same alarm monitored by a role that IS permitted the read is
    /// judged by the state it reports.
    #[test]
    fn a_monitor_its_role_may_not_read_is_breached_as_a_monitor_with_no_alarm() {
        let watched = alarm_arn("permission-watched");
        let role = "arn:aws:iam::111122223333:role/monitor".to_string();
        let monitors = vec![Monitor {
            alarm_arn: watched.clone(),
            alarm_role_arn: Some(role.clone()),
        }];
        for (case, state_value, withheld, expected) in [
            (
                "a healthy alarm its role may not read",
                ALARM_STATE_HEALTHY,
                true,
                Some(Breach::Unreadable {
                    alarm_arns: vec![watched.clone()],
                }),
            ),
            (
                "an alarming alarm its role may not read",
                ALARM_STATE_ALARMING,
                true,
                Some(Breach::Unreadable {
                    alarm_arns: vec![watched.clone()],
                }),
            ),
            (
                "a healthy alarm its role may read",
                ALARM_STATE_HEALTHY,
                false,
                None,
            ),
            (
                "an alarming alarm its role may read",
                ALARM_STATE_ALARMING,
                false,
                Some(Breach::Alarming {
                    alarm_arns: vec![watched.clone()],
                    since: SystemTime::UNIX_EPOCH,
                }),
            ),
        ] {
            let health = MonitorHealth {
                unpermitted: if withheld {
                    BTreeSet::from([(role.clone(), watched.clone())])
                } else {
                    BTreeSet::new()
                },
                ..snapshot(&[(watched.as_str(), state_value)])
            };
            let actual = health.breach(&monitors);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            if let Some(breach) = actual {
                let expected_description = if withheld {
                    format!("The following CloudWatch monitors do not exist: [{watched}]")
                } else {
                    format!("The following CloudWatch monitors are in alarm: [{watched}]")
                };
                assert_eq!(
                    breach.description(),
                    expected_description,
                    "case {case:?}: expected the description {expected_description:?}, got {:?}",
                    breach.description()
                );
            }
        }
    }

    /// One monitored alarm's ARN, in the Region and account every row below names.
    fn alarm_arn(name: &str) -> String {
        format!("arn:aws:cloudwatch:us-east-1:111122223333:alarm:{name}")
    }

    /// One monitor on `alarm_arn`, read as AppConfig itself.
    fn monitor(alarm_arn: &str) -> Monitor {
        Monitor {
            alarm_arn: alarm_arn.to_string(),
            alarm_role_arn: None,
        }
    }

    /// A snapshot in which every alarm of `alarms` reports `state_value` with its actions on,
    /// read at its own ARN, and the account's alarms could be read.
    fn snapshot(alarms: &[(&str, &str)]) -> MonitorHealth {
        MonitorHealth {
            alarms: alarms
                .iter()
                .map(|(arn, state_value)| {
                    (
                        (*arn).to_string(),
                        AlarmReading {
                            state_value: Some((*state_value).to_string()),
                            since: SystemTime::UNIX_EPOCH,
                            read: role_grant::AlarmRead::AtItsOwnArn,
                            actions_enabled: true,
                        },
                    )
                })
                .collect(),
            readable: true,
            unassumable: BTreeSet::new(),
            unpermitted: BTreeSet::new(),
        }
    }

    /// RULE: the rollback AppConfig performs for an environment's monitors is attributed to
    /// what the monitors showed and described by AppConfig's own sentence about it, naming
    /// EVERY monitor that showed it in the order the environment declares them — the alarms
    /// that are in alarm, or the monitors AppConfig has no alarm to read at all.
    #[test]
    fn a_monitor_driven_rollback_names_every_monitor_that_showed_it() {
        let first = alarm_arn("first");
        let second = alarm_arn("second");
        let unheld = alarm_arn("held-by-nobody");
        let role = "arn:aws:iam::111122223333:role/monitor".to_string();
        let rows: [(&str, MonitorHealth, Vec<Monitor>, &str, String); 6] = [
            (
                "one monitored alarm in alarm",
                snapshot(&[(first.as_str(), ALARM_STATE_ALARMING)]),
                vec![monitor(&first)],
                super::super::TRIGGERED_BY_CLOUDWATCH_ALARM,
                format!("The following CloudWatch monitors are in alarm: [{first}]"),
            ),
            (
                "two monitored alarms, both in alarm",
                snapshot(&[
                    (first.as_str(), ALARM_STATE_ALARMING),
                    (second.as_str(), ALARM_STATE_ALARMING),
                ]),
                vec![monitor(&first), monitor(&second)],
                super::super::TRIGGERED_BY_CLOUDWATCH_ALARM,
                format!("The following CloudWatch monitors are in alarm: [{first}, {second}]"),
            ),
            (
                "two monitored alarms, the second of them in alarm",
                snapshot(&[
                    (first.as_str(), ALARM_STATE_HEALTHY),
                    (second.as_str(), ALARM_STATE_ALARMING),
                ]),
                vec![monitor(&first), monitor(&second)],
                super::super::TRIGGERED_BY_CLOUDWATCH_ALARM,
                format!("The following CloudWatch monitors are in alarm: [{second}]"),
            ),
            (
                "a monitor naming an alarm the account holds none of",
                snapshot(&[(first.as_str(), ALARM_STATE_HEALTHY)]),
                vec![monitor(&unheld)],
                super::super::TRIGGERED_BY_APPCONFIG,
                format!("The following CloudWatch monitors do not exist: [{unheld}]"),
            ),
            (
                "a monitor AppConfig cannot read beside one that is in alarm",
                snapshot(&[(second.as_str(), ALARM_STATE_ALARMING)]),
                vec![monitor(&unheld), monitor(&second)],
                super::super::TRIGGERED_BY_APPCONFIG,
                format!("The following CloudWatch monitors do not exist: [{unheld}]"),
            ),
            (
                "a monitor whose role AppConfig cannot take on",
                MonitorHealth {
                    unassumable: BTreeSet::from([role.clone()]),
                    ..snapshot(&[(first.as_str(), ALARM_STATE_HEALTHY)])
                },
                vec![Monitor {
                    alarm_arn: first.clone(),
                    alarm_role_arn: Some(role.clone()),
                }],
                super::super::TRIGGERED_BY_INTERNAL_ERROR,
                format!("Unable to assume environment monitor role: {role}"),
            ),
        ];
        for (case, health, monitors, triggered_by, description) in rows {
            let Some(breach) = health.breach(&monitors) else {
                panic!("case {case:?}: expected a breach of {monitors:?}, got none");
            };
            assert_eq!(
                breach.triggered_by(),
                triggered_by,
                "case {case:?}: expected the rollback attributed to {triggered_by:?}, got {:?}",
                breach.triggered_by()
            );
            assert_eq!(
                breach.description(),
                description,
                "case {case:?}: expected the description {description:?}, got {:?}",
                breach.description()
            );
        }

        // The EARLIEST of several alarming monitors is what made the rollback due: that is the
        // first instant at which the monitors stopped saying the deployment was well.
        let started_at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(10_000);
        let earliest = started_at + std::time::Duration::from_secs(30);
        let mut health = snapshot(&[
            (first.as_str(), ALARM_STATE_ALARMING),
            (second.as_str(), ALARM_STATE_ALARMING),
        ]);
        for (arn, since) in [
            (&second, earliest),
            (&first, started_at + std::time::Duration::from_secs(90)),
        ] {
            if let Some(reading) = health.alarms.get_mut(arn.as_str()) {
                reading.since = since;
            }
        }
        let monitors = [monitor(&first), monitor(&second)];
        let Some(breach) = health.breach(&monitors) else {
            panic!("case \"two alarms that went alarming at different instants\": expected a breach");
        };
        let actual = breach.due_from(started_at);
        assert_eq!(
            actual, earliest,
            "case \"two alarms that went alarming at different instants\": expected the rollback \
             due at the earlier instant {earliest:?}, got {actual:?}"
        );
    }
}
