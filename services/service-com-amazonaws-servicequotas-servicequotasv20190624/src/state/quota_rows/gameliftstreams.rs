// SPDX-License-Identifier: CC0-1.0

//! Amazon GameLift Streams' published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon GameLift Streams publishes its resource counts
/// under, which is the `Service` dimension of every metered quota of this service.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its capacity rows, which name the service as its two words
/// without the `Amazon` prefix. It is the dimension VALUE a client puts in the
/// `GetMetricData` query that reads the usage, so it is this string rather than the display
/// name the integrated-service inventory reports for the code.
const GAMELIFTSTREAMS_USAGE_SERVICE: &str = "GameLift Streams";

/// The `Resource` dimension of a per-location capacity plane: the series CloudWatch
/// publishes that stream class's count in that location under.
///
/// SOURCE: the recorded default-quota listing of this service code, whose per-location GPU
/// rows name the series as the stream class's own name followed by `GPU` and the location,
/// with each dash-separated part of the location in its published casing — the Region's
/// group in capitals and the direction capitalised (`Gen6nGPU-AP-South-1`,
/// `Gen5nGPU-EU-West-1`). Deriving it here is what keeps one construction of the series for
/// the whole class, so two rows of it cannot spell the same location two ways.
fn gpu_usage_series(stream_class: &str, location: &str) -> String {
    let parts: Vec<String> = location
        .split('-')
        .enumerate()
        .map(|(index, part)| {
            if index == 0 {
                return part.to_uppercase();
            }
            capitalised(part)
        })
        .collect();
    format!("{stream_class}GPU-{}", parts.join("-"))
}

/// One per-LOCATION GPU CAPACITY plane of this service: the GPUs of one stream class an
/// account may hold in one location.
///
/// Every member of such a row but the stream class's own name, the location and the limit is
/// the same across the class — counted, published as adjustable, metered by that location's
/// `AWS/Usage` `ResourceCount` under this service's display name and published over the
/// window those counts are reported on (the five minutes [`QuotaRow::metric`] fills in as
/// the row's `Period`) — so one constructor fills them and two rows of the class cannot
/// drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// capacity of two stream classes in two locations under exactly that name, window and
/// series, and whose sentence for such a row names the stream class and the LOCATION the
/// GPUs are configured for streaming in — so the sentence is the class's own wording around
/// those two, built here with the rest of the class rather than written out per row.
fn gpu_capacity(code: &str, stream_class: &str, location: &str, gpus: f64) -> QuotaRow {
    quota(format!("{stream_class} GPUs, {location}"), gpus)
        .code(code)
        .metric(usage_metric(
            GAMELIFTSTREAMS_USAGE_SERVICE,
            &[
                ("Class", "None"),
                ("Resource", &gpu_usage_series(stream_class, location)),
                ("Type", "Resource"),
            ],
        ))
        .describe(&gpu_capacity_description(stream_class, location))
}

/// The `Description` this service publishes for a per-location GPU capacity plane: the
/// stream class whose GPUs are counted and the location they are configured for streaming
/// in, followed by what a MULTI-TENANT class of that generation does with one GPU.
///
/// SOURCE: the recorded default-quota listing of this service code, whose sentence for a
/// per-location capacity row is these TWO sentences — the capacity sentence, which names the
/// stream class and the location and says the GPUs are counted across all of the account's
/// stream groups, and the multi-tenancy sentence, which names that generation's `_high`
/// class. Both are fixed text around the stream class and the location, so they are built
/// once here and two rows of the class cannot word the same fact two ways.
fn gpu_capacity_description(stream_class: &str, location: &str) -> String {
    format!(
        "The maximum number of {stream_class} GPUs you can configure for streaming in the \
         {location} location across all stream groups in this account. Multi-tenant stream \
         classes, such as \"{stream_class}_high\", support streaming more than one session \
         per GPU."
    )
}

/// Amazon GameLift Streams' published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `gameliftstreams` service code, which
/// states the `QuotaCode` each per-location capacity plane is published under, the name AWS
/// words it with, its limit, its adjustability, the window it publishes and the `AWS/Usage`
/// series its usage is read from.
///
/// Every row is published under the `L-` code AWS mints for it. This service publishes one
/// row per stream class per location, and the ones under a code whose stream class and
/// location no source available here states are left to the default-quota-set gap rather
/// than published under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the
/// rest of that service's catalog: a code identifies ONE quota, and a capacity row names the
/// location it is counted in — in its `QuotaName`, in its usage series and in its sentence —
/// so a row this catalog cannot cite is not published at all.
pub(in crate::state) fn gameliftstreams_quotas() -> Vec<QuotaRow> {
    vec![
        // The capacity planes whose stream class and location a source available here
        // states, in code order: the `Gen5n` GPUs of `eu-central-1`, the `Gen6n` GPUs of
        // `ap-northeast-2` and the `Gen6e` GPUs of `us-east-1` beside the two this catalog
        // already published. Every one of them is published at the GPU count this service
        // publishes a location's capacity at before any increase is granted, which is the
        // figure the recorded listing states for the cited rows alike.
        gpu_capacity("L-261849DF", "Gen5n", "eu-central-1", NEW_LOCATION_GPUS),
        gpu_capacity("L-57293BF5", "Gen6n", "ap-northeast-2", NEW_LOCATION_GPUS),
        gpu_capacity("L-71AE9182", "Gen6n", "ap-south-1", NEW_LOCATION_GPUS),
        gpu_capacity("L-9DE2CD9C", "Gen5n", "eu-west-1", NEW_LOCATION_GPUS),
        gpu_capacity("L-D8F36457", "Gen6e", "us-east-1", NEW_LOCATION_GPUS),
    ]
}

/// The GPUs of one stream class an account may hold in one location before an increase is
/// granted.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes this
/// same count for every per-location capacity plane the evidence behind this catalog cites,
/// so it is the figure the CLASS is published at rather than one row's own limit. A row
/// whose own location no source names is still not published: without the stream class and
/// the location its code is published for, the row has no identity to publish.
const NEW_LOCATION_GPUS: f64 = 0.0;
