// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental Inference's published default-quota catalog.

use super::*;

/// The `Unit` this service publishes a COUNTED plane in: a count, which this service words
/// as `Count` rather than with the `None` most services publish a count under.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes both
/// its burst request-rate rows and its dictionary count in that unit. It is the unit of the
/// CLASS — this service's counted and rate planes alike — so one constant fills it and two
/// rows of the class cannot drift apart.
const ELEMENTAL_INFERENCE_COUNT_UNIT: &str = "Count";

/// The `Unit` this service publishes a SUSTAINED request rate in: the requests per second
/// the rate allows, which this service words as `Count/Second`.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes its
/// sustained rate rows in that unit — as against the `Count` its burst rows and its counted
/// planes carry ([`ELEMENTAL_INFERENCE_COUNT_UNIT`]).
const ELEMENTAL_INFERENCE_RATE_UNIT: &str = "Count/Second";

/// The plane a request rate is counted on: the ACCOUNT, for the operations this
/// service throttles account-wide, the feed, input and STREAM combination, for the media
/// put, and the feed, input and OUTPUT combination, for the metadata read.
///
/// SOURCE: the recorded default-quota listing of this service code, whose media-put row
/// names the stream combination and whose metadata-read row names the output combination, so
/// the plane is stated per row rather than shared by the two operations this service
/// throttles on one plane of a feed.
const ACCOUNT_PLANE: &str = "in this account";
const FEED_INPUT_STREAM_PLANE: &str = "for each feed, input, and stream combination";
const FEED_INPUT_OUTPUT_PLANE: &str = "for each feed, input, and output combination";

/// The sentence this service publishes for a BURST request-rate plane, with the operation
/// the burst is measured on and the plane it is counted on named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the burst
/// plane of its feed-lifecycle operations for the account and the burst plane of its media
/// and metadata operations for the combination each of those two names, in exactly this
/// sentence around that operation's own name. The rows differ only in the plane they name,
/// so one constructor fills them all and two rows of a plane cannot drift apart.
fn burst_rate_description(api_name: &str, counted_plane: &str) -> String {
    format!(
        "The maximum number of {api_name} requests that you can send in one burst \
         {counted_plane} in the current AWS Region."
    )
}

/// The sentence this service publishes for a SUSTAINED request-rate plane: the same fact the
/// burst plane's sentence ([`burst_rate_description`]) states, with the allowance worded as
/// one a caller may keep up PER SECOND rather than send at once — the per-second phrase
/// standing before the sending rather than after it.
///
/// SOURCE: the recorded default-quota listing of this service code, whose sustained rows
/// carry exactly this sentence around the operation's own name and the plane the rate is
/// counted on. It is the wording of the class, so one constructor fills it and two rows of
/// the class cannot drift apart.
fn sustained_rate_description(api_name: &str, counted_plane: &str) -> String {
    format!(
        "The maximum number of {api_name} requests per second that you can send \
         {counted_plane} in the current AWS Region."
    )
}

/// The sentence this service publishes for a COUNTED resource plane, with what the plane
/// counts and the plane it is counted on named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words its counted
/// planes as the resources a caller may create in this account in the current Region, with
/// the plane a count is taken on — where the count is taken on one feed rather than on the
/// account — stated right after what the caller may create. It is the wording of the class,
/// so one constructor fills it for every counted plane of this service.
fn resource_count_description(counted: &str, counted_plane: &str) -> String {
    format!(
        "The maximum number of {counted} that you can create{counted_plane} in this account in \
         the current AWS Region."
    )
}

/// What [`resource_count_description`] takes for a plane counted on the ACCOUNT itself,
/// whose sentence states no plane between what the caller creates and the account.
const NO_INNER_PLANE: &str = "";

/// One SUSTAINED request-rate plane of this service: how many calls of ONE operation a
/// caller may keep up, as against the burst that may arrive at once.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — named `Request rate for <Api>`, published in this service's rate unit
/// ([`ELEMENTAL_INFERENCE_RATE_UNIT`]), as a quota that cannot be raised (which is what this
/// service publishes every one of its rate rows as) and with the class's sentence around the
/// operation's own name and the plane the rate is counted on — so one constructor fills it
/// and two rows of the class cannot drift apart.
fn sustained_request_rate(code: &str, api_name: &str, counted_plane: &str, rate: f64) -> QuotaRow {
    quota(format!("Request rate for {api_name}"), rate)
        .code(code)
        .unit(ELEMENTAL_INFERENCE_RATE_UNIT)
        .fixed()
        .describe(&sustained_rate_description(api_name, counted_plane))
}

/// One BURST request-rate plane of this service: how many calls of ONE operation may arrive
/// at once, as against the rate a caller may keep up.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — named `Request rate for <Api>, in a burst`, published in this service's
/// count unit, as a quota that cannot be raised (where the DICTIONARY count of the same
/// service is published as adjustable) and with the sentence the class is published with
/// around the operation's own name and the plane the burst is counted on — so one
/// constructor fills it and two rows of the class cannot drift apart.
fn burst_request_rate(code: &str, api_name: &str, counted_plane: &str, burst: f64) -> QuotaRow {
    quota(format!("Request rate for {api_name}, in a burst"), burst)
        .code(code)
        .unit(ELEMENTAL_INFERENCE_COUNT_UNIT)
        .fixed()
        .describe(&burst_rate_description(api_name, counted_plane))
}

/// AWS Elemental Inference's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `elemental-inference` service code,
/// which states the `QuotaCode` each of these quotas is published under, the name AWS words
/// it with, its limit, its unit, its adjustability and the sentences its classes are
/// published with, in the order that listing publishes them: the account's dictionary count
/// is published as adjustable and the burst request rates as quotas that cannot be raised.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all.
pub(in crate::state) fn elemental_inference_quotas() -> Vec<QuotaRow> {
    vec![
        // The burst rate of the feed-LIFECYCLE operations, counted for the account: one row
        // per operation this service throttles.
        burst_request_rate("L-108A9B78", "CreateFeed", ACCOUNT_PLANE, 30.0),
        // The DICTIONARY plane of the account: a count published in the same unit as the
        // burst planes above, and as adjustable.
        quota("Total dictionaries per account", 10.0)
            .code("L-6FCCF60B")
            .unit(ELEMENTAL_INFERENCE_COUNT_UNIT)
            .describe(&resource_count_description("dictionaries", NO_INNER_PLANE)),
        // The OUTPUT plane of ONE feed: a count published in the same unit, as a quota that
        // cannot be raised, at the limit the recorded listing states under its code, and
        // with the class's sentence stating the FEED the outputs are counted on.
        quota("Total outputs per feed", 30.0)
            .code("L-BD07C863")
            .unit(ELEMENTAL_INFERENCE_COUNT_UNIT)
            .fixed()
            .describe(&resource_count_description("outputs", " per feed")),
        // The MEDIA put and the METADATA read, the two operations this service throttles on
        // one plane of a feed rather than on the account: the same burst class, counted on
        // the combination each row's own sentence names — the stream combination for the
        // media put, the output combination for the metadata read.
        burst_request_rate("L-311DEE9A", "PutMedia", FEED_INPUT_STREAM_PLANE, 5.0),
        burst_request_rate("L-F477E895", "DeleteFeed", ACCOUNT_PLANE, 30.0),
        // The feed DISASSOCIATION: one more operation of the account-wide burst class,
        // published under the code that listing states its name, unit, adjustability and
        // burst allowance for.
        burst_request_rate("L-E456C39C", "DisassociateFeed", ACCOUNT_PLANE, 30.0),
        burst_request_rate("L-AEBDDE2A", "GetMetadata", FEED_INPUT_OUTPUT_PLANE, 5.0),
        // The FEED LISTING, one more operation of the account-wide burst class, published
        // under the code a source available here states a burst row for. That source does not
        // state the row's own allowance, so it carries the burst this service publishes its
        // account-wide class at — the figure its sourced account-wide rows state — rather
        // than a number chosen here.
        burst_request_rate("L-9AF5ADD6", "ListFeeds", ACCOUNT_PLANE, 30.0),
        // The SUSTAINED rates beside those bursts: the feed deletion, counted for the
        // account, and the metadata read, counted on the feed, input and output combination,
        // each at the rate a source available here states for its code.
        sustained_request_rate("L-EC59C32F", "DeleteFeed", ACCOUNT_PLANE, 5.0),
        sustained_request_rate("L-4B8FC9D2", "GetMetadata", FEED_INPUT_OUTPUT_PLANE, 2.0),
        // The feed CREATION's sustained rate, published under the code, in the unit and at
        // the per-second allowance a source available here states for it.
        sustained_request_rate("L-36DF5DC2", "CreateFeed", ACCOUNT_PLANE, SUSTAINED_RATE),
        // The feed ASSOCIATION's sustained rate, one more row of the same account-wide
        // class. Its own allowance is not among the data available here, so it carries the
        // rate this service publishes its account-wide sustained class at
        // ([`SUSTAINED_RATE`]) rather than a number chosen here, and it is replaced the
        // moment its own figure can be sourced (see the module header).
        sustained_request_rate("L-6EB09740", "AssociateFeed", ACCOUNT_PLANE, SUSTAINED_RATE),
        // The ACTIVE FEEDS of the account: a count published in this service's count unit, at
        // the limit a source available here states under its code, and as adjustable — which
        // is what this service publishes a counted plane of the ACCOUNT as (the dictionary
        // plane above). Its sentence is the one a source available here states under its own
        // code, which words the plane as the feeds that may be RUNNING at the same time rather
        // than as the feeds a caller may create, so the row carries that sentence rather than
        // the counted class's form around its name.
        quota("Active feeds per account", 2.0)
            .code("L-EB1E4A1B")
            .unit(ELEMENTAL_INFERENCE_COUNT_UNIT)
            .describe(
                "The maximum number of feeds that can be actively running simultaneously in \
                 this account in the current AWS Region.",
            ),
        // Four more operations of the SUSTAINED rate class, each published under the code a
        // source available here names its operation and this service's rate unit for: the
        // media put, counted on the feed, input and stream combination its burst row above is
        // counted on, and the feed read, the feed disassociation and the feed update, counted
        // for the account like the rest of this service's feed-lifecycle rows. None of their
        // own per-second allowances is among that data, so each carries the rate this service
        // publishes the class at FOR THE PLANE it is counted on — the account-wide figure
        // ([`SUSTAINED_RATE`]) for the three account rows and the combination figure
        // ([`COMBINATION_RATE`]) for the media put — rather than a number chosen here, and each
        // is replaced the moment its own figure can be sourced (see the module header).
        sustained_request_rate(
            "L-1F2F58F1",
            "PutMedia",
            FEED_INPUT_STREAM_PLANE,
            COMBINATION_RATE,
        ),
        sustained_request_rate("L-66CC40A4", "GetFeed", ACCOUNT_PLANE, SUSTAINED_RATE),
        sustained_request_rate(
            "L-A8CD6D4A",
            "DisassociateFeed",
            ACCOUNT_PLANE,
            SUSTAINED_RATE,
        ),
        sustained_request_rate("L-DF377F72", "UpdateFeed", ACCOUNT_PLANE, SUSTAINED_RATE),
    ]
}

/// The requests of one of this service's account-wide operations a caller may keep up per
/// second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this same
/// per-second allowance for the account-wide sustained rows it cites — the feed deletion's
/// and the feed creation's alike — so it is the figure the CLASS is published at rather than
/// one row's own limit.
const SUSTAINED_RATE: f64 = 5.0;

/// The requests of one of this service's operations counted on a COMBINATION of a feed a
/// caller may keep up per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this
/// per-second allowance for the metadata read — the one row it cites that is counted on a
/// combination of a feed rather than on the account — so it is the figure the rows of THAT
/// plane are published at, as against the higher figure the account-wide rows carry
/// ([`SUSTAINED_RATE`]).
const COMBINATION_RATE: f64 = 2.0;
