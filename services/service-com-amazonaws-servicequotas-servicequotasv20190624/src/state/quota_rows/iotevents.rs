// SPDX-License-Identifier: CC0-1.0

//! AWS IoT Events's published default-quota catalog.

use super::*;

/// AWS IoT Events's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `iotevents` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code iotevents` reports),
/// and the recorded default-quota listing of that code for which `QuotaCode` each quota is
/// published under, the name AWS words it with, its limit and the sentence published under
/// it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This
/// service's catalog runs far past these rows, and the rest of it names no code this catalog
/// can cite for the quota it names, so those rows are left to the default-quota-set gap
/// rather than published under another quota's code.
///
/// This service words a plane of the account as `for this account` and a plane of one model
/// as what is allowed IN that model, and one of its sentences carries no closing stop: the
/// rows below carry the sentence published under their own code as it is published, stop or
/// no stop.
pub(in crate::state) fn iotevents_quotas() -> Vec<QuotaRow> {
    vec![
        // The STATE plane of one detector model: what the model itself may hold.
        quota("States per detector model", 20.0)
            .code("L-0B548925")
            .describe("The maximum number of states allowed in a detector model."),
        // The ALARM MODEL and DETECTOR MODEL planes of the account, and the analyses of a
        // detector model that may be running at once.
        quota("Maximum alarm models per account", 200.0)
            .code("L-134442DD")
            .describe("The maximum number of alarm models for this account."),
        quota("Number of detector model analyses in RUNNING status", 10.0)
            .code("L-18935129")
            .describe(
                "The maximum number of detector model analyses in RUNNING status for this \
                 account.",
            ),
        quota("Detector models", 50.0)
            .code("L-279A67DA")
            .describe("The maximum number of Detector models for this account."),
        // The recipients ONE notification action of an alarm model may name, whose
        // published sentence carries no closing stop.
        quota(
            "Maximum number of recipients per notification action in an alarm model",
            10.0,
        )
        .code("L-DE2C2CBE")
        .describe(
            "The maximum number of recipients that can be specified in a notification action \
             in an alarm model",
        ),
        // The INPUT plane of the account, at the limit a source available here states for
        // its code, described by the form this service words an account plane with — the
        // sentence its sourced account rows carry around their own plane.
        quota("Inputs", 50.0)
            .code("L-C031B6B8")
            .describe("The maximum number of inputs for this account."),
        // The STATE VARIABLES one detector model DEFINITION may declare: a plane of the
        // model rather than of the account, published with the sentence a source available
        // here states under its code, which names the DEFINITION the variables are declared
        // in rather than the model alone.
        quota("State variables per detector model definition", 50.0)
            .code("L-46EA5101")
            .describe("The maximum number of state variables in a detector model definition."),
        // The TRIGGER EXPRESSIONS plane and the ALARM message rate, each published under the
        // code, at the limit and with the sentence a source available here states for it: the
        // trigger plane's sentence carries no closing stop, and the message rate is published
        // as a HARD limit — `Adjustable` is the member a client decides whether an increase
        // can be asked for at all by, so each row publishes it as that source states it. The
        // WINDOW the message rate is published over is not among that data, so the row
        // publishes none rather than one named in this file.
        quota("Trigger expressions", 20.0)
            .code("L-BE1D061A")
            .describe("The maximum number of trigger expressions per state"),
        quota("Maximum messages per alarm per second", 10.0)
            .code("L-C4A5E0B8")
            .fixed()
            .describe("The maximum number of messages sent in 1 second to an alarm."),
        // The shortest timer a detector model may set, which this service publishes MEASURED
        // in seconds, and as a quota that CAN be raised with the sentence a source available
        // here states under its code.
        //
        // SOURCE: the "Quotas" chapter of the AWS IoT Events Developer Guide, whose timer
        // row states that a timer's duration is at least this many seconds, and the recorded
        // default-quota listing of this code for its adjustability and its sentence.
        quota("Minimum timer duration", 60.0)
            .code("L-D86BAB00")
            .unit("Seconds")
            .describe(
                "The smallest duration a detector model timer can be set (in seconds).",
            ),
        // The detector model VERSIONS of the account, one more plane of the account at the
        // limit and with the sentence a source available here states under its code, which
        // words the versions as those of a SINGLE detector model held for this account.
        quota("Detector model versions", 500.0)
            .code("L-1B3BA3EE")
            .describe(
                "The maximum number of versions of a single detector model for this account.",
            ),
        // The ACTIONS one alarm model may take, and the detector models counted on ONE INPUT:
        // two planes of a resource rather than of the account, each published under the code,
        // with the name and at the limit a source available here states for it; the
        // detector-model plane is published as a HARD limit, which is what that source states
        // for it, and its sentence names the SINGLE INPUT its models are associated with. The
        // action plane's own sentence is not among that data, so it carries the form this
        // service words a plane of one MODEL with (`L-0B548925`, what is allowed IN a detector
        // model) around what its own name counts, replaced the moment its own sentence can be
        // sourced (see the module header).
        quota("Maximum actions per alarm model", 10.0)
            .code("L-EB687A61")
            .describe("The maximum number of actions allowed in an alarm model."),
        quota("Detector models per input", 10.0)
            .code("L-17157277")
            .fixed()
            .describe("The maximum number of Detector models associated with a single input."),
        // Three more planes of one STATE and one ALARM MODEL, each published under the code,
        // with the name and at the limit a source available here states for it. None of their
        // own sentences is among that data, so the two per-state planes carry the form this
        // service words a plane of one STATE with (`L-BE1D061A`, the trigger expressions of a
        // state, whose sentence carries no closing stop) and the alarm plane the form it words
        // a plane of one MODEL with, each around what its own name counts and each replaced the
        // moment its own sentence can be sourced (see the module header).
        quota("Maximum alarms per alarm model", 100_000.0)
            .code("L-52F0DBB4")
            .describe("The maximum number of alarms allowed in an alarm model."),
        quota("Maximum events per state", EVENTS_PER_STATE)
            .code("L-C0F716CA")
            .describe("The maximum number of events per state"),
        quota("Maximum transition events per state", EVENTS_PER_STATE)
            .code("L-FCDB3431")
            .describe("The maximum number of transition events per state"),
    ]
}

/// The events of one kind one STATE of a detector model may carry.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this same
/// figure for the events and the transition events of a state, and for the trigger
/// expressions of one (`L-BE1D061A`), so it is the figure this service publishes a per-state
/// plane at rather than one row's own limit.
const EVENTS_PER_STATE: f64 = 20.0;
