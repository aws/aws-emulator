// SPDX-License-Identifier: CC0-1.0

//! The code a pool's custom email sender is handed, read by a client of the PUBLISHED message
//! format and nothing else, on an emulator that verifies every request signature.
//!
//! The rule pinned here: a pool whose `LambdaConfig` carries a `CustomEmailSender` hands that
//! function the code "encrypted with the key that you provided in the `KMSKeyID` parameter"
//! (`LambdaConfigType$KMSKeyID`, this service's model), and the bytes it is handed are an AWS
//! Encryption SDK message in the layout that format declares — so a reader that knows only the
//! format recovers the code: it walks the header by the lengths the header itself states, asks
//! the key service to unwrap the one encrypted data key, derives the content key and the key
//! commitment the header must match, and opens the single frame under the initialization
//! vector this format version DERIVES from that frame's sequence number. Under that version no
//! IV travels in the message, so the field behind a frame's sequence number is its content
//! length; a message carrying one field more or less than the format declares is unreadable to
//! every client of it, whatever this crate's own reader makes of it.
//!
//! The reader below is written against the format alone — its offsets are computed here and
//! its cryptography is `ring`'s, with nothing imported from the service's own writer — so it
//! stands in for the client that really takes delivery of these codes, and the rows span the
//! stages that issue one for the same pool and user: the registration's own confirmation code
//! and the one a resend issues after it. Each row asserts the delivery (its trigger source and
//! the account), the code it carried, and that the code is the credential this service's own
//! `ConfirmSignUp` then acts on.
//!
//! Every call is SigV4-signed with the keys this process publishes and served by a router with
//! request authentication on, which is how the assembled emulator serves traffic: the trigger's
//! own in-process calls — the key service's wrapping of the data key and Lambda's invocation —
//! are signed and verified the same way.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::hkdf::{KeyType, Salt, HKDF_SHA512};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// A well-formed execution role ARN, satisfying Lambda's `Role` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// How many decimal digits a sign-up's confirmation code carries.
const VERIFICATION_CODE_DIGITS: usize = 6;

/// The one sentence `ConfirmSignUp` refuses a value that would take another user's alias with.
const ALIAS_TAKEN_MESSAGE: &str = "An account with the email already exists.";

/// How long this suite waits for a function to become `Active` and for a delivery to reach the
/// queue, and how often it looks again. Generous: each wait is for a CONDITION, and a loaded
/// host takes far longer than an idle one.
const CONDITION_BUDGET: Duration = Duration::from_secs(60);
/// See [`CONDITION_BUDGET`].
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long one poll of the queue waits for a message to appear.
const RECEIVE_WAIT_SECONDS: u64 = 1;

/// The length of an AES-GCM authentication tag, and of this suite's message id and derived
/// keys, as the algorithm suite the message names states them.
const TAG_LENGTH: usize = 16;
/// See [`TAG_LENGTH`].
const MESSAGE_ID_LENGTH: usize = 32;

/// The message format version every message whose algorithm suite commits to its data key
/// carries.
const MESSAGE_FORMAT_VERSION: u8 = 0x02;

/// The content type of a message whose body travels in frames.
const CONTENT_TYPE_FRAMED: u8 = 0x02;

/// The marker in front of the final frame's own sequence number.
const FINAL_FRAME_MARKER: u32 = 0xFFFF_FFFF;

/// The key provider of a data key the key service holds the wrapping key for.
const KEY_PROVIDER: &[u8] = b"aws-kms";

/// The labels this message format derives the content key and the key commitment under.
const DERIVE_KEY_LABEL: &[u8] = b"DERIVEKEY";
/// See [`DERIVE_KEY_LABEL`].
const COMMIT_KEY_LABEL: &[u8] = b"COMMITKEY";

/// The additional data that binds the last frame of a framed body to its place in the message.
const FINAL_FRAME_LABEL: &[u8] = b"AWSKMSEncryptionClient Final Frame";

/// Cognito, the key service, Lambda and Amazon SQS over ONE shared engine, as
/// `core/router/src/lib.rs` mounts them, with request authentication ON.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// The keys this emulator process publishes, which a caller signs with and the emulator
/// verifies against.
fn published_keys() -> (String, String) {
    let keys = ::emulator_server::request_authentication::SigV4Authenticator::for_this_process();
    (keys.access_key_id.clone(), keys.secret_access_key.clone())
}

/// One SigV4-signed call to the service whose signing name is `signing_name`, as its status and
/// parsed body.
async fn signed(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, Value) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder.body(body).expect("the test request is well formed");
    let (key_id, secret) = published_keys();
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request,
        signing_name,
        REGION,
        &key_id,
        &secret,
    )
    .await
    .expect("the test request must sign");
    let (parts, payload) = request.into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, Bytes::from(payload)))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body())
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(response.body()).into()))
    };
    (status, parsed)
}

/// One RPC call addressed by `X-Amz-Target`.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    content_type: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    signed(
        router,
        signing_name,
        "POST",
        "/",
        &[("content-type", content_type), ("x-amz-target", target)],
        body.to_string().into_bytes(),
    )
    .await
}

/// One Cognito call, as its status and parsed body.
async fn cognito(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    rpc(
        router,
        "cognito-idp",
        "application/x-amz-json-1.1",
        &format!("AWSCognitoIdentityProviderService.{operation}"),
        body,
    )
    .await
}

/// One Cognito call that must answer 200.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = cognito(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// One key-service call that must answer 200.
async fn kms(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = rpc(
        router,
        "kms",
        "application/x-amz-json-1.1",
        &format!("TrentService.{operation}"),
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "KMS {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// One Amazon SQS call that must answer 200.
async fn sqs(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = rpc(
        router,
        "sqs",
        "application/x-amz-json-1.0",
        &format!("AmazonSQS.{operation}"),
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "SQS {operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// One Lambda `restJson1` call, as its status and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    signed(
        router,
        "lambda",
        method,
        path,
        &[("content-type", "application/json")],
        body.map(|body| body.to_string().into_bytes())
            .unwrap_or_default(),
    )
    .await
}

/// A .zip deployment package holding `source` as `module`, and nothing else.
fn package(module: &str, source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(module, options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The handler the trigger function runs: it forwards what it was handed to a queue and
/// decrypts nothing, so the code travels on exactly as this service wrote it.
const FORWARDER: &str = r#"
import json, os, boto3

_sqs = boto3.client("sqs")


def handler(event, context):
    _sqs.send_message(
        QueueUrl=os.environ["CODE_QUEUE"],
        MessageBody=json.dumps({
            "source": event["triggerSource"],
            "user": event["userName"],
            "code": event["request"].get("code"),
        }),
    )
    return event
"#;

/// Create the forwarder and wait until Lambda reports it `Active`, which is the state an
/// invocation needs: that transition is the CLOCK's, so this looks again until it holds.
async fn create_forwarder(router: &MultiServiceRouter, name: &str, queue_url: &str) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "sender.handler",
            "Timeout": 60,
            "Environment": { "Variables": { "CODE_QUEUE": queue_url } },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package("sender.py", FORWARDER)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "CreateFunction must answer 201, got {status} with {created}"
    );
    let deadline = Instant::now() + CONDITION_BUDGET;
    loop {
        let (_, read) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            None,
        )
        .await;
        if read["State"].as_str() == Some("Active") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the function {name:?} never became Active within {CONDITION_BUDGET:?}, got {read}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    // Amazon Cognito invokes a trigger as its OWN service principal, so the function's
    // resource-based policy has to admit it.
    let (status, granted) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/policy"),
        Some(&json!({
            "StatementId": "cognito-idp-trigger-invoke",
            "Action": "lambda:InvokeFunction",
            "Principal": "cognito-idp.amazonaws.com",
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "AddPermission must answer 201, got {status} with {granted}"
    );
    created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateFunction must mint an ARN, got {created}"))
        .to_string()
}

/// One delivery the trigger function forwarded, waited for until [`CONDITION_BUDGET`] is spent.
async fn next_delivery(router: &MultiServiceRouter, case: &str, queue_url: &str) -> Value {
    let deadline = Instant::now() + CONDITION_BUDGET;
    while Instant::now() < deadline {
        let received = sqs(
            router,
            "ReceiveMessage",
            &json!({
                "QueueUrl": queue_url,
                "MaxNumberOfMessages": 1,
                "WaitTimeSeconds": RECEIVE_WAIT_SECONDS,
            }),
        )
        .await;
        if let Some(body) = received["Messages"]
            .as_array()
            .and_then(|messages| messages.first())
            .and_then(|first| first["Body"].as_str())
        {
            return serde_json::from_str(body).unwrap_or_else(|error| {
                panic!("case {case:?}: the delivery is not JSON ({error}): {body}")
            });
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!("case {case:?}: no delivery reached the queue within {CONDITION_BUDGET:?}");
}

/// How many bytes one HKDF expansion asks for.
struct Length(usize);

impl KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

/// The big-endian `u16` of `bytes` at `at`, and the `u32`.
fn be_u16(case: &str, bytes: &[u8], at: usize) -> usize {
    let pair: [u8; 2] = bytes
        .get(at..at + 2)
        .and_then(|slice| slice.try_into().ok())
        .unwrap_or_else(|| panic!("case {case:?}: the message ends inside a field at {at}"));
    usize::from(u16::from_be_bytes(pair))
}

/// See [`be_u16`].
fn be_u32(case: &str, bytes: &[u8], at: usize) -> u32 {
    let quad: [u8; 4] = bytes
        .get(at..at + 4)
        .and_then(|slice| slice.try_into().ok())
        .unwrap_or_else(|| panic!("case {case:?}: the message ends inside a field at {at}"));
    u32::from_be_bytes(quad)
}

/// The code `encoded` carries, read the way a client of the published message format reads
/// one: every offset computed from the lengths the message itself declares, the one encrypted
/// data key unwrapped by the key service, and the single frame opened under the key and the
/// initialization vector this format derives.
async fn opened_by_a_reader_of_the_format(
    router: &MultiServiceRouter,
    case: &str,
    encoded: &str,
) -> String {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap_or_else(|error| panic!("case {case:?}: the code travels base64 ({error})"));

    assert_eq!(
        bytes.first().copied(),
        Some(MESSAGE_FORMAT_VERSION),
        "case {case:?}: expected a committing message format version, got {:?}",
        bytes.first()
    );
    let suite = u16::try_from(be_u16(case, &bytes, 1)).expect("two bytes are a u16");
    let mut at = 3;
    let message_id = bytes[at..at + MESSAGE_ID_LENGTH].to_vec();
    at += MESSAGE_ID_LENGTH;
    let context_length = be_u16(case, &bytes, at);
    at += 2;
    // The encryption context the message was written under, which is also the context the wrap
    // of its data key is bound to: a reader walks its entries and asks the key service to
    // unwrap under the same ones.
    let mut context = ::serde_json::Map::new();
    let context_end = at + context_length;
    if context_length > 0 {
        let entries = be_u16(case, &bytes, at);
        at += 2;
        for _ in 0..entries {
            let mut text = || {
                let length = be_u16(case, &bytes, at);
                at += 2;
                let value = String::from_utf8(bytes[at..at + length].to_vec())
                    .unwrap_or_else(|error| panic!("case {case:?}: a context entry is text ({error})"));
                at += length;
                value
            };
            let name = text();
            let value = text();
            context.insert(name, Value::String(value));
        }
    }
    assert_eq!(
        at, context_end,
        "case {case:?}: expected the context's entries to fill the {context_length} bytes it \
         declares"
    );
    assert!(
        context.contains_key("aws-crypto-public-key"),
        "case {case:?}: expected the signed message's context to carry its verifying key, got \
         {context:?}"
    );
    let keys = be_u16(case, &bytes, at);
    assert_eq!(
        keys, 1,
        "case {case:?}: expected one encrypted data key, got {keys}"
    );
    at += 2;
    let provider_length = be_u16(case, &bytes, at);
    at += 2;
    assert_eq!(
        &bytes[at..at + provider_length],
        KEY_PROVIDER,
        "case {case:?}: expected the key service's own provider id"
    );
    at += provider_length;
    let info_length = be_u16(case, &bytes, at);
    at += 2;
    let key_arn = String::from_utf8(bytes[at..at + info_length].to_vec())
        .unwrap_or_else(|error| panic!("case {case:?}: the provider info is text ({error})"));
    at += info_length;
    let wrapped_length = be_u16(case, &bytes, at);
    at += 2;
    let wrapped = bytes[at..at + wrapped_length].to_vec();
    at += wrapped_length;
    assert_eq!(
        bytes[at], CONTENT_TYPE_FRAMED,
        "case {case:?}: expected a framed body, got content type {}",
        bytes[at]
    );
    at += 1 + 4; // the content type and the frame length the header declares
    let commitment = bytes[at..at + MESSAGE_ID_LENGTH].to_vec();
    at += MESSAGE_ID_LENGTH;
    let header = bytes[..at].to_vec();
    let header_tag = bytes[at..at + TAG_LENGTH].to_vec();
    at += TAG_LENGTH;
    assert_eq!(
        be_u32(case, &bytes, at),
        FINAL_FRAME_MARKER,
        "case {case:?}: expected the body's one frame to be a final frame"
    );
    at += 4;
    let sequence = be_u32(case, &bytes, at);
    at += 4;
    // The frame carries the initialization vector its content is encrypted under, between its
    // sequence number and the content length a final frame declares.
    let mut iv = [0_u8; NONCE_LEN];
    iv.copy_from_slice(&bytes[at..at + NONCE_LEN]);
    at += NONCE_LEN;
    let content_length = be_u32(case, &bytes, at) as usize;
    at += 4;
    // The frame carries its declared content and that content's tag; behind them stands the
    // footer this message's algorithm suite asks for — the signature, length prefixed — so a
    // reader bounds the frame by the lengths the frame itself declared.
    let frame = bytes[at..at + content_length + TAG_LENGTH].to_vec();
    at += content_length + TAG_LENGTH;
    let signature_length = be_u16(case, &bytes, at);
    assert_eq!(
        bytes.len(),
        at + 2 + signature_length,
        "case {case:?}: expected the message to end after the signature its suite asks for, got \
         {} bytes with a {signature_length}-byte signature declared",
        bytes.len()
    );

    // The key service is the only holder of the wrapping key, so it is asked to unwrap the one
    // data key, exactly as a client of this format asks it.
    let unwrapped = kms(
        router,
        "Decrypt",
        &json!({
            "CiphertextBlob": base64::engine::general_purpose::STANDARD.encode(&wrapped),
            "KeyId": key_arn,
            "EncryptionContext": Value::Object(context),
        }),
    )
    .await;
    let data_key = base64::engine::general_purpose::STANDARD
        .decode(
            unwrapped["Plaintext"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a data key, got {unwrapped}")),
        )
        .unwrap_or_else(|error| panic!("case {case:?}: the data key is base64 ({error})"));

    let extracted = Salt::new(HKDF_SHA512, &message_id).extract(&data_key);
    let mut content_key = [0_u8; MESSAGE_ID_LENGTH];
    extracted
        .expand(&[&suite.to_be_bytes()[..], DERIVE_KEY_LABEL], Length(32))
        .and_then(|derived| derived.fill(&mut content_key))
        .unwrap_or_else(|_| panic!("case {case:?}: the content key derives"));
    let mut derived_commitment = [0_u8; MESSAGE_ID_LENGTH];
    extracted
        .expand(&[COMMIT_KEY_LABEL], Length(MESSAGE_ID_LENGTH))
        .and_then(|derived| derived.fill(&mut derived_commitment))
        .unwrap_or_else(|_| panic!("case {case:?}: the key commitment derives"));
    assert_eq!(
        derived_commitment.to_vec(),
        commitment,
        "case {case:?}: expected the header to commit to the data key it was written under"
    );

    let cipher = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &content_key)
            .unwrap_or_else(|_| panic!("case {case:?}: the content key is an AES-256 key")),
    );
    let mut checked = header_tag;
    cipher
        .open_in_place(
            Nonce::assume_unique_for_key([0_u8; NONCE_LEN]),
            Aad::from(&header),
            &mut checked,
        )
        .unwrap_or_else(|_| panic!("case {case:?}: the header authenticates under the content key"));

    let mut aad = message_id.clone();
    aad.extend_from_slice(FINAL_FRAME_LABEL);
    aad.extend_from_slice(&sequence.to_be_bytes());
    aad.extend_from_slice(&(content_length as u64).to_be_bytes());
    let mut opened = frame;
    let content = cipher
        .open_in_place(
            Nonce::assume_unique_for_key(iv),
            Aad::from(&aad),
            &mut opened,
        )
        .unwrap_or_else(|_| {
            panic!("case {case:?}: the frame opens under the derived key and the IV it carries")
        });
    String::from_utf8(content.to_vec())
        .unwrap_or_else(|error| panic!("case {case:?}: the code is text ({error})"))
}

/// The error code of an error body (`__type`), without its namespace, and its message.
fn refusal(body: &Value) -> (String, String) {
    (
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string(),
        body.get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// What `AdminGetUser` reports `attribute` as for `username`, or `<absent>`.
async fn attribute_of(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    attribute: &str,
) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserAttributes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["Name"].as_str() == Some(attribute))
        .and_then(|held| held["Value"].as_str())
        .unwrap_or("<absent>")
        .to_string()
}

/// RULE: every code a pool's custom email sender is handed travels in the published message
/// format, so a reader of that format alone recovers it — and the code it recovers is the
/// credential `ConfirmSignUp` acts on.
#[tokio::test]
async fn every_delivered_code_is_read_by_a_client_of_the_published_format() {
    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": "published-format-codes" }),
    )
    .await;
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must mint a URL, got {queue}"))
        .to_string();
    let created = kms(
        &router,
        "CreateKey",
        &json!({ "Description": "the custom sender's key" }),
    )
    .await;
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must mint a key ARN, got {created}"))
        .to_string();
    let function_arn = create_forwarder(&router, "published-format-forwarder", &queue_url).await;

    let pool = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "published-format-pool",
            "AutoVerifiedAttributes": ["email"],
            "AliasAttributes": ["email"],
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "KMSKeyID": key_arn,
            },
        }),
    )
    .await;
    let user_pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {pool}"))
        .to_string();
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "published-format-app" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();

    // The address the registration presents is already another user's VERIFIED alias, so the
    // confirmation the first code answers is the one refused and the resend is what issues the
    // code that takes the alias.
    let address = "shared@example.test";
    ok(
        &router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": "holder",
            "MessageAction": "SUPPRESS",
            "UserAttributes": [
                { "Name": "email", "Value": address },
                { "Name": "email_verified", "Value": "true" },
            ],
        }),
    )
    .await;
    let registered = ok(
        &router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": "newcomer",
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "email", "Value": address }],
        }),
    )
    .await;
    assert_eq!(
        registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
        Some("EMAIL"),
        "expected the registration to report the code it handed over, got {registered}"
    );

    // One row per stage that issues a code for this account: the registration's own, and the
    // one the resend issues.
    let mut codes: Vec<String> = Vec::new();
    for (case, source) in [
        ("the registration's own confirmation code", "CustomEmailSender_SignUp"),
        ("the code a resend issues after it", "CustomEmailSender_ResendCode"),
    ] {
        if !codes.is_empty() {
            // The first code was presented below; a fresh one is what the resend hands over.
            ok(
                &router,
                "ResendConfirmationCode",
                &json!({ "ClientId": client_id, "Username": "newcomer" }),
            )
            .await;
        }
        let delivery = next_delivery(&router, case, &queue_url).await;
        assert_eq!(
            (delivery["source"].as_str(), delivery["user"].as_str()),
            (Some(source), Some("newcomer")),
            "case {case:?}: expected this stage's delivery for this account, got {delivery}"
        );
        let encoded = delivery["code"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a code in the delivery, got {delivery}"));
        let code = opened_by_a_reader_of_the_format(&router, case, encoded).await;
        assert!(
            code.len() == VERIFICATION_CODE_DIGITS
                && code.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected the {VERIFICATION_CODE_DIGITS} digits a confirmation code \
             carries, got {code:?}"
        );
        assert!(
            !codes.contains(&code),
            "case {case:?}: expected a code of this stage's own, got one already delivered \
             ({code:?})"
        );

        // The recovered code is the credential this service acts on: the first one is answered
        // unforced, which the alias another user holds refuses, and the second takes the alias.
        let (status, answered) = cognito(
            &router,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": "newcomer",
                "ConfirmationCode": code,
                "ForceAliasCreation": !codes.is_empty(),
            }),
        )
        .await;
        if codes.is_empty() {
            assert_eq!(
                (status, refusal(&answered)),
                (
                    400,
                    (
                        "AliasExistsException".to_string(),
                        ALIAS_TAKEN_MESSAGE.to_string(),
                    ),
                ),
                "case {case:?}: expected the unforced confirmation to be refused the alias, got \
                 {status} with {answered}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the forced confirmation to be served, got {status} with \
                 {answered}"
            );
        }
        codes.push(code);
    }

    // The forced confirmation moved the alias: the registrant holds the verified address and
    // the previous holder no longer vouches for it.
    assert_eq!(
        attribute_of(&router, &user_pool_id, "newcomer", "email_verified").await,
        "true",
        "expected the confirmed registrant to hold the verified address"
    );
    assert_eq!(
        attribute_of(&router, &user_pool_id, "holder", "email_verified").await,
        "false",
        "expected the previous holder to stop vouching for the address"
    );
}
