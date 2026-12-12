// SPDX-License-Identifier: CC0-1.0

//! WHICH COUNTRY the records of an accepted call report, for every form of the destination
//! number a send may write.
//!
//! RULE: a call event reports the country whose E.164 numbering plan the destination number is
//! in, read off the NUMBER the sent value names — its content, the whitespace surrounding it
//! not being part of the number — so two sends naming one E.164 number report one country
//! however either wrote it, and a value whose content names no country reports none.
//!
//! `DestinationPhoneNumber` targets `NonEmptyString`, a form that admits a value whose content
//! is surrounded by whitespace and which this service records exactly as sent
//! (`send_voice_message_member_forms` pins both), so the padded form is one an accepted send
//! really carries into the records it publishes. This suite drives each form through the
//! operation itself and then reads the records that send publishes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::state::voice_events;
use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// One row of the table: the `DestinationPhoneNumber` a send carries, and the country the
/// records of that send therefore report.
struct CountryRow {
    case: &'static str,
    destination: &'static str,
    iso_country_code: Option<&'static str>,
}

/// Every form of a destination number this rule generalises over: which side the padding is
/// on, which whitespace it is made of, how long the country code is, whether the number
/// carries its leading `+`, and whether the content names a country at all. The countries are
/// the published E.164 country-code assignments `service_common::e164_numbering_plan` reads.
const COUNTRY_ROWS: &[CountryRow] = &[
    CountryRow {
        case: "a United States number, written without padding",
        destination: "+14255550182",
        iso_country_code: Some("US"),
    },
    CountryRow {
        case: "the same number, padded on both sides",
        destination: "  +14255550182  ",
        iso_country_code: Some("US"),
    },
    CountryRow {
        case: "the same number, padded with a tab and a newline",
        destination: "\t+14255550182\n",
        iso_country_code: Some("US"),
    },
    CountryRow {
        case: "a leading space only",
        destination: " +447700900123",
        iso_country_code: Some("GB"),
    },
    CountryRow {
        case: "a trailing space only, written without the leading +",
        destination: "46790645100 ",
        iso_country_code: Some("SE"),
    },
    CountryRow {
        case: "a three-digit country code, padded",
        destination: "  +35311234567  ",
        iso_country_code: Some("IE"),
    },
    CountryRow {
        case: "content that names no country, padded",
        destination: "  +99912345678  ",
        iso_country_code: None,
    },
    CountryRow {
        case: "content written with separators, padded",
        destination: "  +1-206-555-0100  ",
        iso_country_code: None,
    },
];

/// RULE: every record of an accepted send reports the country of the number the send named,
/// read off that number's content, and the number itself exactly as the send wrote it.
#[tokio::test]
async fn every_record_reports_the_country_of_the_number_the_send_named() {
    let harness = Harness::new();
    for row in COUNTRY_ROWS {
        let answered = harness
            .ok(
                row.case,
                "POST",
                "/v1/sms-voice/voice/message",
                Some(json!({
                    "DestinationPhoneNumber": row.destination,
                    "Content": { "PlainTextMessage": { "Text": "a call" } },
                })),
            )
            .await;
        let message_id = answered["MessageId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the send answers a MessageId, got {answered}",
                    row.case
                )
            })
            .to_string();

        let records = harness.records_of(&message_id);
        assert!(
            !records.is_empty(),
            "case {:?}: the accepted send publishes the records of a completed call, got none",
            row.case
        );
        for record in records {
            let reported = record.get("isoCountryCode").cloned();
            let expected = row.iso_country_code.map(|country| json!(country));
            assert_eq!(
                reported, expected,
                "case {:?} ({:?}): expected isoCountryCode {expected:?}, got {reported:?} in \
                 {record}",
                row.case, row.destination
            );
            assert_eq!(
                record.get("destinationPhoneNumber"),
                Some(&json!(row.destination)),
                "case {:?}: a record names the number the send sent, got {record}",
                row.case
            );
        }
    }
}

/// The emulator for this suite: only this service, over the one shared engine the suite also
/// grants the entitlement on.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The emulator verifies signatures itself; a service never checks them.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router, engine }
    }

    /// One request that must be served, as its parsed body.
    async fn ok(&self, case: &str, method: &str, path: &str, body: Option<Value>) -> Value {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://sms-voice.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request must build");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed: Value = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from {method} {path}, got {status} with {parsed}"
        );
        parsed
    }

    /// The records the accepted send `message_id` publishes, as the parsed JSON documents an
    /// event destination of its configuration set would take.
    fn records_of(&self, message_id: &str) -> Vec<Value> {
        let state = self
            .engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>();
        let store = state.lock();
        let message = store
            .sent_messages
            .iter()
            .find(|sent| sent.message_id == message_id)
            .unwrap_or_else(|| panic!("the accepted send {message_id:?} must be recorded"));
        voice_events::call_events(message)
            .iter()
            .map(|event| {
                serde_json::from_str(&event.record())
                    .unwrap_or_else(|error| panic!("every record is JSON, got {error}"))
            })
            .collect()
    }
}
