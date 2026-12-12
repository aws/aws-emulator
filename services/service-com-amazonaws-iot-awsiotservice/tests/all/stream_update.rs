// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of `UpdateStream`: what one changes about a stream the account
//! already holds, what it leaves alone, and how it refuses a request it cannot apply.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see, and every change is read back through `DescribeStream`.
//!
//! The rules under test:
//!
//! * `UpdateStream` is bound to HTTP `PUT` on `/streams/{streamId}` with `description`,
//!   `files` and `roleArn` all OPTIONAL, so each member the request PROVIDES is what the
//!   stream carries afterwards and each member it OMITS leaves the stored one exactly as it
//!   was; a provided `files` list REPLACES the stored one. "The stream version will be
//!   incremented by one" on every accepted update, whichever members it moved, and
//!   `lastUpdatedAt` is that write's instant while `streamId`, `streamArn` and `createdAt`
//!   survive it.
//! * What the update ANSWERS is the record it just wrote, so the next `DescribeStream`
//!   reports the same stream, member for member.
//! * A `streamId` the account holds no stream under is the modelled
//!   `ResourceNotFoundException` (404), worded the way every operation addressing one stream
//!   words that miss, and nothing is written.
//! * A `files` entry naming no S3 object names no file at all, which is the modelled
//!   `InvalidRequestException` (400) with the stored stream left as it was — the same rule
//!   `CreateStream` enforces about the same member.
//! * `streamVersion` is modelled `@range 0..65535`, so a stream already at that maximum
//!   cannot take the increment an update makes: the modelled `LimitExceededException` (410),
//!   with the record untouched.
//!
//! The tables span what those rules generalise over rather than one recorded request: which
//! members the update provides (each alone, all together, none), how many files it sends and
//! whether the list is shorter or longer than the stored one, a description at the modelled
//! maximum length, several updates of one stream in sequence, and the version ceiling with
//! its published bound and the value past it.

use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::{
    service_state, FIRST_STREAM_VERSION, MAX_STREAM_VERSION,
};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";
/// The region every call below is signed for; the ARN assertions read it back.
const REGION: &str = "eu-west-2";
/// The role IoT reads a stream's S3 files under, and the second one an update may move it to.
const STREAM_ROLE: &str = "arn:aws:iam::000000000000:role/IoTStreamRole";
const OTHER_STREAM_ROLE: &str = "arn:aws:iam::000000000000:role/IoTOtherStreamRole";

/// The `x-amzn-errortype` of each modelled refusal, as this service names it.
const NOT_FOUND: &str = "ResourceNotFoundException";
const INVALID_REQUEST: &str = "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";
const LIMIT_EXCEEDED: &str = "LimitExceededException";

/// One emulator: the shared engine plus a router with this service mounted. The engine is
/// kept beside the router so a case can seed a stored version instead of calling the update
/// sixty-five thousand times.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn dispatch(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(payload)
            .expect("the stream request is well formed");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    async fn create_stream(&self, stream_id: &str, body: &Value) -> Reply {
        self.dispatch("POST", &format!("/streams/{stream_id}"), Some(body))
            .await
    }

    async fn update_stream(&self, stream_id: &str, body: &Value) -> Reply {
        self.dispatch("PUT", &format!("/streams/{stream_id}"), Some(body))
            .await
    }

    async fn describe_stream(&self, stream_id: &str) -> Reply {
        self.dispatch("GET", &format!("/streams/{stream_id}"), None)
            .await
    }

    /// Put the stored stream at `stream_version`, so a case can stand at the modelled
    /// ceiling without making that many calls. Nothing a request can reach does this.
    fn set_stored_version(&self, stream_id: &str, stream_version: i32) {
        let state = service_state(&*self.engine).expect("the IoT service store");
        let mut store = state.lock();
        let stream = store
            .streams
            .get_mut(stream_id)
            .unwrap_or_else(|| panic!("the store holds the stream {stream_id:?}"));
        stream.stream_version = stream_version;
    }

    /// When the stored stream was last written, as the record holds it.
    fn stored_last_updated_at(&self, stream_id: &str) -> SystemTime {
        let state = service_state(&*self.engine).expect("the IoT service store");
        let store = state.lock();
        store
            .streams
            .get(stream_id)
            .unwrap_or_else(|| panic!("the store holds the stream {stream_id:?}"))
            .last_updated_at
    }
}

/// A dispatched response, reduced to what the assertions read.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// A member of the body, or `Value::Null` when it carries none.
    fn member(&self, name: &str) -> Value {
        self.body.get(name).cloned().unwrap_or(Value::Null)
    }

    /// The `streamInfo` a `DescribeStream` reports.
    fn info(&self) -> Value {
        self.body.get("streamInfo").cloned().unwrap_or(Value::Null)
    }

    /// A member of that `streamInfo`.
    fn reported(&self, name: &str) -> Value {
        self.info().get(name).cloned().unwrap_or(Value::Null)
    }

    /// The `message` a modelled error carries.
    fn message(&self) -> Option<&str> {
        self.body.get("message").and_then(Value::as_str)
    }
}

/// One file of a stream: the id a device asks for it by and the S3 object it is.
fn stream_file(file_id: i64, key: &str) -> Value {
    json!({
        "fileId": file_id,
        "s3Location": { "bucket": "firmware-images", "key": key, "version": "1" },
    })
}

/// The create every case starts from: two files, a description and the role.
fn create_body() -> Value {
    json!({
        "files": [stream_file(0, "boot.bin"), stream_file(1, "kernel.bin")],
        "roleArn": STREAM_ROLE,
        "description": "sensor image v1",
    })
}

/// What the stream must report after a case's update: the members the update provided, and
/// the created ones where it provided none.
struct Expected {
    description: Value,
    files: Value,
    role_arn: Value,
}

/// One case of the member-wise update rule: the request body and what the stream then holds.
struct Case {
    label: &'static str,
    update: Value,
    expected: Expected,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "the description alone replaces it and leaves the files and the role",
            update: json!({ "description": "sensor image v2" }),
            expected: Expected {
                description: json!("sensor image v2"),
                files: create_body()["files"].clone(),
                role_arn: json!(STREAM_ROLE),
            },
        },
        Case {
            label: "a single-file list REPLACES the two stored files",
            update: json!({ "files": [stream_file(7, "rootfs.img")] }),
            expected: Expected {
                description: json!("sensor image v1"),
                files: json!([stream_file(7, "rootfs.img")]),
                role_arn: json!(STREAM_ROLE),
            },
        },
        Case {
            label: "a longer file list than the stored one",
            update: json!({
                "files": [
                    stream_file(0, "boot.bin"),
                    stream_file(1, "kernel.bin"),
                    stream_file(2, "rootfs.img"),
                ]
            }),
            expected: Expected {
                description: json!("sensor image v1"),
                files: json!([
                    stream_file(0, "boot.bin"),
                    stream_file(1, "kernel.bin"),
                    stream_file(2, "rootfs.img"),
                ]),
                role_arn: json!(STREAM_ROLE),
            },
        },
        Case {
            label: "the role alone",
            update: json!({ "roleArn": OTHER_STREAM_ROLE }),
            expected: Expected {
                description: json!("sensor image v1"),
                files: create_body()["files"].clone(),
                role_arn: json!(OTHER_STREAM_ROLE),
            },
        },
        Case {
            label: "every member at once",
            update: json!({
                "description": "sensor image v3",
                "files": [stream_file(9, "firmware.bin")],
                "roleArn": OTHER_STREAM_ROLE,
            }),
            expected: Expected {
                description: json!("sensor image v3"),
                files: json!([stream_file(9, "firmware.bin")]),
                role_arn: json!(OTHER_STREAM_ROLE),
            },
        },
        Case {
            label: "an update stating no member changes nothing but the version",
            update: json!({}),
            expected: Expected {
                description: json!("sensor image v1"),
                files: create_body()["files"].clone(),
                role_arn: json!(STREAM_ROLE),
            },
        },
        Case {
            // The modelled `description` is `length 0..2028`.
            label: "a description at the modelled maximum length",
            update: json!({ "description": "d".repeat(2028) }),
            expected: Expected {
                description: json!("d".repeat(2028)),
                files: create_body()["files"].clone(),
                role_arn: json!(STREAM_ROLE),
            },
        },
    ]
}

#[tokio::test]
async fn an_update_applies_the_members_it_states_and_increments_the_version() {
    let emulator = Emulator::new();

    for (index, case) in cases().iter().enumerate() {
        let label = case.label;
        let stream_id = format!("update-case-{index}");
        let created = emulator.create_stream(&stream_id, &create_body()).await;
        assert_eq!(
            (created.status, created.member("streamVersion")),
            (200, json!(FIRST_STREAM_VERSION)),
            "case {label:?}: CreateStream must answer 200 at version {FIRST_STREAM_VERSION}, \
             got {created:?}"
        );
        let created_at = emulator.describe_stream(&stream_id).await.reported("createdAt");
        let stream_arn = format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:stream/{stream_id}");

        let updated = emulator.update_stream(&stream_id, &case.update).await;
        assert_eq!(
            updated.status, 200,
            "case {label:?}: UpdateStream must succeed, got {updated:?}"
        );
        assert_eq!(
            (
                updated.member("streamId"),
                updated.member("streamArn"),
                updated.member("description"),
                updated.member("streamVersion"),
            ),
            (
                json!(stream_id),
                json!(stream_arn),
                case.expected.description.clone(),
                json!(FIRST_STREAM_VERSION + 1),
            ),
            "case {label:?}: the update must answer the record it wrote, got {updated:?}"
        );

        // What the update answered is what the reader reports: one record, not two.
        let read = emulator.describe_stream(&stream_id).await;
        assert_eq!(
            (
                read.status,
                read.reported("streamId"),
                read.reported("streamArn"),
                read.reported("description"),
                read.reported("files"),
                read.reported("roleArn"),
                read.reported("streamVersion"),
                read.reported("createdAt"),
            ),
            (
                200,
                json!(stream_id),
                json!(stream_arn),
                case.expected.description.clone(),
                case.expected.files.clone(),
                case.expected.role_arn.clone(),
                json!(FIRST_STREAM_VERSION + 1),
                created_at.clone(),
            ),
            "case {label:?}: the stored stream must be the updated one, got {read:?}"
        );
        let last_updated = read.reported("lastUpdatedAt").as_f64().unwrap_or_default();
        assert!(
            last_updated >= created_at.as_f64().unwrap_or_default(),
            "case {label:?}: lastUpdatedAt must not precede createdAt, got {read:?}"
        );
    }
}

#[tokio::test]
async fn each_accepted_update_of_one_stream_moves_the_version_on_by_one() {
    let emulator = Emulator::new();
    let stream_id = "versioned";
    let created = emulator.create_stream(stream_id, &create_body()).await;
    assert_eq!(
        created.status, 200,
        "CreateStream must succeed, got {created:?}"
    );

    // Three updates in sequence, each stating a different member set: the version moves by
    // one per accepted call, whichever members it moved.
    let sequence = [
        json!({ "description": "sensor image v2" }),
        json!({ "files": [stream_file(3, "patch.bin")] }),
        json!({}),
    ];
    let mut previous_write = emulator.stored_last_updated_at(stream_id);
    for (index, body) in sequence.iter().enumerate() {
        let expected_version = FIRST_STREAM_VERSION + i32::try_from(index).unwrap_or_default() + 1;
        let updated = emulator.update_stream(stream_id, body).await;
        assert_eq!(
            (updated.status, updated.member("streamVersion")),
            (200, json!(expected_version)),
            "case update {index}: expected version {expected_version}, got {updated:?}"
        );
        let read = emulator.describe_stream(stream_id).await;
        assert_eq!(
            read.reported("streamVersion"),
            json!(expected_version),
            "case update {index}: the reader must report version {expected_version}, got {read:?}"
        );
        let written_at = emulator.stored_last_updated_at(stream_id);
        assert!(
            written_at >= previous_write,
            "case update {index}: lastUpdatedAt must not go backwards"
        );
        previous_write = written_at;
    }
}

#[tokio::test]
async fn an_update_of_an_id_the_account_holds_no_stream_under_is_not_found() {
    // The ids span the class the rule generalises over: one nobody created, one carrying
    // every character class the `StreamId` pattern admits, one at the modelled maximum
    // length of 128, and one differing only in case from a stream that DOES exist.
    let held = "Firmware";
    let missing = vec![
        "absent-stream".to_string(),
        "A_b-1".to_string(),
        "s".repeat(128),
        held.to_lowercase(),
    ];

    let emulator = Emulator::new();
    let created = emulator.create_stream(held, &create_body()).await;
    assert_eq!(
        created.status, 200,
        "the stream that exists must be created, got {created:?}"
    );

    for stream_id in &missing {
        let refused = emulator
            .update_stream(stream_id, &json!({ "description": "whatever" }))
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (404, Some(NOT_FOUND)),
            "case {stream_id:?}: expected 404 ResourceNotFoundException, got {refused:?}"
        );
        let expected = format!(
            "Requested stream {stream_id} does not exist in given account {ACCOUNT_ID}"
        );
        assert_eq!(
            refused.message(),
            Some(expected.as_str()),
            "case {stream_id:?}: expected message {expected:?}, got {:?}",
            refused.message()
        );
        // A refused update records nothing: the id is still one the account holds no
        // stream under.
        let read = emulator.describe_stream(stream_id).await;
        assert_eq!(
            read.status, 404,
            "case {stream_id:?}: a refused update must write nothing, got {read:?}"
        );
    }

    // The stream that does exist was not touched by any of those refusals.
    let read = emulator.describe_stream(held).await;
    assert_eq!(
        (read.reported("description"), read.reported("streamVersion")),
        (json!("sensor image v1"), json!(FIRST_STREAM_VERSION)),
        "the stream that exists must keep what it was created with, got {read:?}"
    );
}

#[tokio::test]
async fn an_update_whose_file_names_no_object_is_refused_and_changes_nothing() {
    // The rows span the forms an entry can fail to name an object in.
    let rows: Vec<(&str, Value)> = vec![
        ("an entry with no s3Location at all", json!({ "fileId": 0 })),
        (
            "an s3Location naming no bucket",
            json!({ "fileId": 0, "s3Location": { "key": "firmware.bin" } }),
        ),
        (
            "an s3Location naming no key",
            json!({ "fileId": 0, "s3Location": { "bucket": "firmware-images" } }),
        ),
        (
            "an s3Location naming neither bucket nor key",
            json!({ "fileId": 0, "s3Location": { "version": "1" } }),
        ),
        (
            "a second entry that names no object",
            json!({ "fileId": 1 }),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, entry)) in rows.iter().enumerate() {
        let stream_id = format!("file-case-{index}");
        let created = emulator.create_stream(&stream_id, &create_body()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateStream must succeed, got {created:?}"
        );

        let files = if *case == "a second entry that names no object" {
            json!([stream_file(0, "boot.bin"), entry.clone()])
        } else {
            json!([entry.clone()])
        };
        let refused = emulator
            .update_stream(&stream_id, &json!({ "files": files }))
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some(INVALID_REQUEST)),
            "case {case:?}: expected 400 InvalidRequestException, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            Some("every entry of files must carry an s3Location naming a bucket and a key"),
            "case {case:?}: expected the files refusal's sentence, got {:?}",
            refused.message()
        );

        // Nothing moved — not the files, and not the version an accepted update increments.
        let read = emulator.describe_stream(&stream_id).await;
        assert_eq!(
            (read.reported("files"), read.reported("streamVersion")),
            (create_body()["files"].clone(), json!(FIRST_STREAM_VERSION)),
            "case {case:?}: a refused update must leave the stream alone, got {read:?}"
        );
    }
}

#[tokio::test]
async fn an_update_of_a_stream_at_the_modelled_version_ceiling_is_refused() {
    // The published bound, one short of it, and the bound itself: a stream one short takes
    // the increment and lands exactly on the maximum, and one already there cannot.
    let rows: [(&str, i32, bool); 2] = [
        ("one short of the ceiling", MAX_STREAM_VERSION - 1, true),
        ("at the ceiling", MAX_STREAM_VERSION, false),
    ];

    let emulator = Emulator::new();
    for (index, (case, stored_version, accepted)) in rows.iter().enumerate() {
        let stream_id = format!("ceiling-case-{index}");
        let created = emulator.create_stream(&stream_id, &create_body()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateStream must succeed, got {created:?}"
        );
        emulator.set_stored_version(&stream_id, *stored_version);

        let updated = emulator
            .update_stream(&stream_id, &json!({ "description": "sensor image v2" }))
            .await;
        if *accepted {
            assert_eq!(
                (updated.status, updated.member("streamVersion")),
                (200, json!(MAX_STREAM_VERSION)),
                "case {case:?}: the increment must land on {MAX_STREAM_VERSION}, got {updated:?}"
            );
            continue;
        }

        assert_eq!(
            (updated.status, updated.error_code.as_deref()),
            (410, Some(LIMIT_EXCEEDED)),
            "case {case:?}: expected 410 LimitExceededException, got {updated:?}"
        );
        let expected = format!(
            "Stream {stream_id} is already at stream version {MAX_STREAM_VERSION}, the highest \
             a stream can reach"
        );
        assert_eq!(
            updated.message(),
            Some(expected.as_str()),
            "case {case:?}: expected message {expected:?}, got {:?}",
            updated.message()
        );

        // The refused update wrote nothing: the description and the version are as they were.
        let read = emulator.describe_stream(&stream_id).await;
        assert_eq!(
            (read.reported("description"), read.reported("streamVersion")),
            (json!("sensor image v1"), json!(MAX_STREAM_VERSION)),
            "case {case:?}: a refused update must leave the stream alone, got {read:?}"
        );
    }
}
