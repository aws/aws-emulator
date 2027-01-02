// SPDX-License-Identifier: CC0-1.0

//! The media types this service's responses announce, and which layer announces which.
//!
//! # What the wire shows
//!
//! The model declares `aws.protocols#awsJson1_0`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json")`),
//! which implies `application/x-amz-json-1.0`, and that is the value the framework's renderers
//! stamp — `AwsJson10()` for a serialized body, the service macro's per-protocol pre-dispatch
//! declaration for a framework-rendered one. The recorded wire of this service announces
//! `application/x-amz-json-1.1` on what its FRONT DOOR answers: a dashboard read of a
//! dashboard the CALLER stores, a dashboard update, a dashboard delete, a resource-policy
//! read, a scheduled-report listing and the 400 a read of a dashboard or of a scheduled report
//! nothing is stored under is refused with all carry it.
//!
//! One announcer of this API answers under the protocol-implied value instead: the CURATED
//! catalog of dashboards Amazon Web Services publishes itself, which every account already
//! holds ([`crate::state::managed_dashboard_catalog`]). A response that reports those
//! dashboards and no other — the read of one curated dashboard, and a listing page holding
//! curated references alone — is recorded under `application/x-amz-json-1.0`, while the read
//! of a dashboard the caller created and the 400 a read of a dashboard nothing stores is
//! refused with carry the door's own `1.1`. So which value such a response announces is read
//! off the dashboards the RESPONSE reports, and never off the operation the request named:
//! one operation answers for both tiers.
//!
//! A refusal reporting the REQUEST as invalid is answered by the request validator in FRONT of
//! that door and keeps the media type the protocol trait implies, as do the responses rendered
//! before this service is asked anything: an unroutable request, a transport-level failure and
//! the authentication refusal. So does everything the resource-TAGGING tier answers: its
//! recorded not-found carries the protocol-implied value, and tagging is a plane of its own on
//! this API — which is why that tier is served by the generated table untouched
//! (`crate::service`).
//!
//! So this service is the two-announcer case of the shared rule
//! ([`service_common::response_media_type`]): [`RESPONSE_MEDIA_TYPE`] is its pair, applied
//! through `Service::override_operation` to the responses the front door produced — which
//! [`announced_by_the_dashboard_front_door`] names, built on the shared predicate
//! [`not_an_input_validation_refusal`](service_common::response_media_type::not_an_input_validation_refusal)
//! so two services on that wire cannot disagree about which announcer answered a refusal.
//! `tests/all/response_media_type.rs` pins both values across the layers that answer, and
//! `tests/all/shared_media_type_rule.rs` pins them across the media type the REQUEST
//! announced.
//!
//! The REQUEST side is untouched by it: the media type a caller sends is never re-read,
//! requests route by `X-Amz-Target: AWSBCMDashboardsService.<Operation>`, and the awsJson
//! `1.0` and `1.1` codecs are the same JSON over the same body, so a call sent under either
//! one reads byte for byte.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use serde_json::Value;
use service_common::response_media_type::{
    not_an_input_validation_refusal, ResponseMediaType, AWS_JSON_1_0, AWS_JSON_1_1,
};

use crate::state::DASHBOARD_TYPE_AWS_MANAGED;

/// The media type this service's protocol trait implies, which every response but the front
/// door's carries: the request validator's refusal, the resource-tagging tier's answers, the
/// curated catalog's own reports, an unroutable request, a transport-level failure and the
/// authentication refusal. Taken from the tree's single statement of that value
/// ([`service_common::response_media_type`]).
pub const PROTOCOL_MEDIA_TYPE: &str = AWS_JSON_1_0;

/// The media type this service's FRONT DOOR announces on what it answers — every success
/// about a dashboard the caller stores, and every error a handler raises about stored state.
pub const ANNOUNCED_MEDIA_TYPE: &str = AWS_JSON_1_1;

/// The pair the front door's responses are re-announced across: the media type the model's
/// protocol trait implies, and the one that door's recorded answers carry. Named once, so the
/// seam that re-announces and the suites that pin it read the same two values.
pub const RESPONSE_MEDIA_TYPE: ResponseMediaType =
    ResponseMediaType::new(PROTOCOL_MEDIA_TYPE, ANNOUNCED_MEDIA_TYPE);

/// Which responses the front door's own media type reaches: everything it answers EXCEPT a
/// report of the curated AWS-managed catalog ([`reports_the_curated_catalog`]) and a refusal
/// reporting the REQUEST as invalid ([`not_an_input_validation_refusal`]), each of which is
/// another announcer's.
///
/// Read off the response a CLIENT receives, like every predicate of the shared rule: which
/// internal seam rendered a response is the emulator's business, and what the response reports
/// is the service's wire.
#[must_use]
pub fn announced_by_the_dashboard_front_door(resp: &RtResponse) -> bool {
    not_an_input_validation_refusal(resp) && !reports_the_curated_catalog(resp)
}

/// Whether `resp` reports the CURATED dashboards Amazon Web Services publishes itself and no
/// others — the responses the catalog tier answers, under the media type this service's
/// protocol trait implies.
///
/// A response reports a dashboard in one of two shapes: the single dashboard a read answers
/// with, and the reference list a listing pages through. Every dashboard reported carries the
/// `type` that says which tier owns it (`AWS_MANAGED` for the curated catalog, `CUSTOM` for a
/// dashboard the caller created), so a response is the catalog's exactly while it reports at
/// least one dashboard and every one of them is curated. A response that reports no dashboard
/// at all — an error, a write's answer, anything about another resource — is the front door's.
#[must_use]
pub fn reports_the_curated_catalog(resp: &RtResponse) -> bool {
    if !resp.status().is_success() {
        return false;
    }
    let Some(body) = resp.body().bytes() else {
        return false;
    };
    let Ok(document) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    let reported = reported_dashboards(&document);
    !reported.is_empty()
        && reported.iter().all(|dashboard| {
            dashboard.get("type").and_then(Value::as_str) == Some(DASHBOARD_TYPE_AWS_MANAGED)
        })
}

/// Every dashboard `document` reports: each reference of a dashboard LISTING's page, or the
/// one dashboard a READ answers with — a document carrying the `type` member that only a
/// dashboard report holds.
fn reported_dashboards(document: &Value) -> Vec<&Value> {
    if let Some(references) = document.get("dashboards").and_then(Value::as_array) {
        return references.iter().collect();
    }
    match document.get("type").is_some() {
        true => vec![document],
        false => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;
    use serde_json::json;

    use super::*;

    /// A response of `status` carrying `body` as its document.
    fn response(status: u16, body: &Value) -> RtResponse {
        RtResponse::new(
            StatusCode::try_from(status).expect("a status code"),
            SdkBody::from(serde_json::to_vec(body).expect("the body serializes")),
        )
    }

    /// RULE: the two values are the two awsJson media types — the protocol trait's own on what
    /// the framework renders, and the `1.1` one on what this service's front door answers.
    #[test]
    fn the_pair_is_the_protocols_value_re_announced_as_the_front_doors() {
        assert_eq!(
            RESPONSE_MEDIA_TYPE.implied(),
            "application/x-amz-json-1.0",
            "case \"the implied media type\": expected the awsJson1_0 media type, got {}",
            RESPONSE_MEDIA_TYPE.implied()
        );
        assert_eq!(
            RESPONSE_MEDIA_TYPE.announced(),
            "application/x-amz-json-1.1",
            "case \"the announced media type\": expected the awsJson1_1 media type, got {}",
            RESPONSE_MEDIA_TYPE.announced()
        );
    }

    /// RULE: a response reporting curated AWS-managed dashboards and no others is the catalog
    /// tier's; every other response the door produced is the door's own.
    ///
    /// The table spans the shape the dashboards are reported in (one read, a listing page), how
    /// many are reported, and which tiers own them — the dimensions the rule generalises over.
    #[test]
    fn only_a_report_of_curated_dashboards_alone_is_the_catalogs() {
        let managed = json!({"arn": "arn:aws:bcm-dashboards::000000000000:dashboard/managed-1",
                             "name": "Compute", "type": "AWS_MANAGED"});
        let custom = json!({"arn": "arn:aws:bcm-dashboards::000000000000:dashboard/0a1b",
                            "name": "Mine", "type": "CUSTOM"});
        let cases: [(&str, RtResponse, bool); 7] = [
            ("a read of a curated dashboard", response(200, &managed), true),
            ("a read of the caller's own dashboard", response(200, &custom), false),
            (
                "a listing page of curated references alone",
                response(200, &json!({"dashboards": [managed, managed]})),
                true,
            ),
            (
                "a listing page holding one of the caller's own",
                response(200, &json!({"dashboards": [managed, custom]})),
                false,
            ),
            (
                "an empty listing page",
                response(200, &json!({"dashboards": []})),
                false,
            ),
            (
                "a write's answer, which reports no dashboard",
                response(200, &json!({"arn": "arn:aws:bcm-dashboards::000000000000:dashboard/0a1b"})),
                false,
            ),
            (
                "an error about stored state",
                response(400, &json!({"__type": "ResourceNotFoundException", "message": "no"})),
                false,
            ),
        ];
        for (case, resp, catalogs) in cases {
            assert_eq!(
                reports_the_curated_catalog(&resp),
                catalogs,
                "case {case:?}: expected the catalog tier={catalogs}, got {}",
                reports_the_curated_catalog(&resp)
            );
            assert_eq!(
                announced_by_the_dashboard_front_door(&resp),
                !catalogs,
                "case {case:?}: expected the front door={}, got {}",
                !catalogs,
                announced_by_the_dashboard_front_door(&resp)
            );
        }
    }

    /// RULE: a refusal reporting the REQUEST as invalid is the validator's, whatever it reports
    /// about dashboards — the shared predicate's half of the pair.
    #[test]
    fn an_input_validation_refusal_is_not_the_front_doors() {
        let refusal = response(
            400,
            &json!({"__type": "ValidationException",
                    "message": "1 validation error detected: Value '101' at 'maxResults' failed \
                                to satisfy constraint: Member must have value less than or equal \
                                to 100"}),
        );
        assert!(
            !announced_by_the_dashboard_front_door(&refusal),
            "case \"an input-validation refusal\": expected the validator's own media type to \
             stand"
        );
    }
}
