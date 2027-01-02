// SPDX-License-Identifier: CC0-1.0

//! The FORM of the message a custom sender's code travels in: the algorithm suite it states,
//! the encryption context it carries and the signature it ends with.
//!
//! The rule pinned here: a pool whose `LambdaConfig` carries a `CustomEmailSender` hands that
//! function the code "encrypted with the key that you provided in the `KMSKeyID` parameter"
//! (`LambdaConfigType$KMSKeyID`, this service's model), and the bytes it is handed are an AWS
//! Encryption SDK message written as a client of that format writes one when it is told
//! nothing else — the format's own DEFAULT algorithm suite. So every delivery, whichever
//! stage issued the code:
//!
//! * states message format version 2 and algorithm suite [`DEFAULT_SUITE`]: AES-256-GCM
//!   content encryption, keys derived with HKDF-SHA512, a key commitment and an ECDSA P-384
//!   signature. A reader of the published format dispatches on that value — the consumer of
//!   these codes knows the format's defaults and nothing else — so a message under any other
//!   suite is unreadable to it however well formed the rest of it is;
//! * carries, as that signing suite requires, the signature's verifying key in its ENCRYPTION
//!   CONTEXT under [`PUBLIC_KEY_ENTRY`], as the compressed curve point of
//!   [`COMPRESSED_POINT_BYTES`] bytes such an entry holds;
//! * has its data key wrapped BOUND to that context, so the unwrap that recovers it asks the
//!   key service under the same entries and one that asks under none is refused;
//! * ends with the signature that suite asks for, length prefixed behind the body.
//!
//! The rows span the stages that issue a code on one pool — the registration's own
//! confirmation code, the code a resend issues, and the password-reset code of the account
//! once it is confirmed — because the form is the TRIGGER's and not one operation's. Nothing
//! here is read out of the service's own state: the key ARN, the queue URL, the function ARN
//! and the pool all come back from the calls that created them, and the message is read off
//! what the function forwarded.

use base64::Engine as _;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use cognito_idp::state::lambda_triggers::esdk;

use crate::custom_email_sender_node_handler::{
    cognito, create_runtime_function, json_call, kms, next_report, ok, router, sqs, GOOD_PASSWORD,
};
use crate::custom_email_sender_sign_up_delivery::{forwarder_deployment, FORWARDER};

/// The message format version every message whose suite commits to its data key states.
const COMMITTING_FORMAT_VERSION: u8 = 0x02;

/// The algorithm suite a client of this message format encrypts with unless it is told
/// otherwise, which is the suite these deliveries are written under: AES-256-GCM with keys
/// derived by HKDF-SHA512, a key commitment and an ECDSA P-384 signature.
///
/// Source: the suite this service writes (`esdk::ALGORITHM_SUITE_ID`, asserted against this
/// value below so the two cannot drift apart), which is the format's own default and the one
/// a reader written for that format's defaults knows.
const DEFAULT_SUITE: u16 = 0x0578;

/// The encryption-context entry a SIGNED message carries its verifying key in.
const PUBLIC_KEY_ENTRY: &str = "aws-crypto-public-key";

/// How many bytes a compressed P-384 point takes: the parity byte and the 48 bytes of the
/// `x` coordinate of that curve.
const COMPRESSED_POINT_BYTES: usize = 49;

/// The parity bytes a compressed curve point begins with.
const COMPRESSED_POINT_PREFIXES: [u8; 2] = [0x02, 0x03];

/// How many decimal digits a confirmation or reset code carries.
const CODE_DIGITS: usize = 6;

/// The address the registration presents, which every code below is addressed to.
const ADDRESS: &str = "suite@example.test";

/// The account every row issues a code for.
const USERNAME: &str = "ada";

/// The class the key service refuses an unwrap whose context is not the one the wrap was bound
/// to with: "the request was rejected because the specified ciphertext, or additional
/// authenticated data incorporated into the ciphertext, such as the encryption context, is
/// corrupted, missing, or otherwise invalid" (`InvalidCiphertextException`,
/// `smithy_query(query="shape",shape="InvalidCiphertextException",model_path=services/
/// service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json)`).
const UNBOUND_CONTEXT_REFUSAL: &str = "InvalidCiphertextException";

/// One row: the stage that issues the code and the `triggerSource` its delivery carries.
struct Row {
    /// The case every assertion of this row names.
    case: &'static str,
    /// What the delivery's `source` must be.
    source: &'static str,
}

/// The rows, in the order they are driven: each stage issues its code for the same account on
/// the same pool.
const ROWS: [Row; 3] = [
    Row {
        case: "the registration's own confirmation code",
        source: "CustomEmailSender_SignUp",
    },
    Row {
        case: "the code a resend issues after it",
        source: "CustomEmailSender_ResendCode",
    },
    Row {
        case: "the password-reset code of the confirmed account",
        source: "CustomEmailSender_ForgotPassword",
    },
];

/// The plaintext code of `delivered`, recovered the way a client of this format recovers one,
/// with every form check this suite's rule states made on the way.
async fn code_of(router: &MultiServiceRouter, case: &str, delivered: &str) -> String {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(delivered)
        .unwrap_or_else(|error| panic!("case {case:?}: the code travels base64 ({error})"));

    assert_eq!(
        (bytes.first().copied(), bytes.get(1..3)),
        (
            Some(COMMITTING_FORMAT_VERSION),
            Some(&DEFAULT_SUITE.to_be_bytes()[..])
        ),
        "case {case:?}: expected the committing message format version and the format's own \
         default algorithm suite, got version {:?} and suite {:?}",
        bytes.first(),
        bytes.get(1..3)
    );

    let parsed = esdk::parse(&bytes)
        .unwrap_or_else(|fault| panic!("case {case:?}: the delivery is not a message: {fault}"));
    let verifying_key = parsed
        .encryption_context
        .get(PUBLIC_KEY_ENTRY)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the signed message's context to carry its verifying \
                 key, got {:?}",
                parsed.encryption_context
            )
        });
    let point = base64::engine::general_purpose::STANDARD
        .decode(verifying_key)
        .unwrap_or_else(|error| panic!("case {case:?}: the verifying key is base64 ({error})"));
    assert!(
        point.len() == COMPRESSED_POINT_BYTES
            && COMPRESSED_POINT_PREFIXES.contains(&point.first().copied().unwrap_or_default()),
        "case {case:?}: expected a compressed curve point of {COMPRESSED_POINT_BYTES} bytes, \
         got {} bytes beginning {:?}",
        point.len(),
        point.first()
    );
    assert!(
        !parsed.signature.is_empty(),
        "case {case:?}: expected the message to end with the signature its suite asks for"
    );

    // The wrap of the data key is BOUND to that context: the unwrap that recovers it asks
    // under the same entries, and the same unwrap asking under none is refused.
    let wrapped = base64::engine::general_purpose::STANDARD.encode(&parsed.encrypted_data_key);
    let (status, refused) = json_call(
        router,
        "kms",
        "application/x-amz-json-1.1",
        "TrentService.Decrypt",
        &json!({ "CiphertextBlob": wrapped }),
    )
    .await;
    assert_eq!(
        (
            status,
            refused["__type"]
                .as_str()
                .unwrap_or_default()
                .rsplit('#')
                .next()
                .unwrap_or_default()
        ),
        (400, UNBOUND_CONTEXT_REFUSAL),
        "case {case:?}: expected the unwrap asking under no context to be refused for the \
         context it did not carry, got {status} with {refused}"
    );
    let unwrapped = kms(
        router,
        "Decrypt",
        &json!({
            "CiphertextBlob": wrapped,
            "EncryptionContext": parsed.encryption_context,
        }),
    )
    .await;
    let data_key = base64::engine::general_purpose::STANDARD
        .decode(
            unwrapped["Plaintext"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: Decrypt answered no plaintext")),
        )
        .unwrap_or_else(|error| panic!("case {case:?}: the data key is base64 ({error})"));

    let opened = parsed
        .open(&data_key)
        .unwrap_or_else(|fault| panic!("case {case:?}: the message does not open: {fault}"));
    String::from_utf8(opened)
        .unwrap_or_else(|error| panic!("case {case:?}: the code is text ({error})"))
}

/// RULE: every code a pool's custom email sender is handed travels as an AWS Encryption SDK
/// message in that format's own default algorithm suite, with the signature's verifying key in
/// an encryption context the wrap of its data key is bound to, and the signature that suite
/// asks for behind its body.
#[tokio::test]
async fn every_delivered_code_is_written_in_the_formats_default_suite() {
    assert_eq!(
        esdk::ALGORITHM_SUITE_ID, DEFAULT_SUITE,
        "expected this service to write the format's own default suite, got {:#06x}",
        esdk::ALGORITHM_SUITE_ID
    );

    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": "default-suite-codes" }),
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
    let function_arn = create_runtime_function(
        &router,
        "default-suite-forwarder",
        &forwarder_deployment(&queue_url),
        FORWARDER,
    )
    .await;

    let pool = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "default-suite-pool",
            "AutoVerifiedAttributes": ["email"],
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
        &json!({ "UserPoolId": user_pool_id, "ClientName": "default-suite-app" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();

    let mut codes: Vec<String> = Vec::new();
    for row in ROWS {
        // Each stage in turn issues this account's code: the registration, the resend after
        // it, and the reset once the registration is confirmed with the first code.
        match codes.len() {
            0 => {
                ok(
                    &router,
                    "SignUp",
                    &json!({
                        "ClientId": client_id,
                        "Username": USERNAME,
                        "Password": GOOD_PASSWORD,
                        "UserAttributes": [{ "Name": "email", "Value": ADDRESS }],
                    }),
                )
                .await;
            }
            1 => {
                ok(
                    &router,
                    "ResendConfirmationCode",
                    &json!({ "ClientId": client_id, "Username": USERNAME }),
                )
                .await;
            }
            _ => {
                let code = codes.last().cloned().unwrap_or_default();
                ok(
                    &router,
                    "ConfirmSignUp",
                    &json!({
                        "ClientId": client_id,
                        "Username": USERNAME,
                        "ConfirmationCode": code,
                    }),
                )
                .await;
                ok(
                    &router,
                    "ForgotPassword",
                    &json!({ "ClientId": client_id, "Username": USERNAME }),
                )
                .await;
            }
        }

        let delivered = next_report(&router, row.case, &queue_url).await;
        assert_eq!(
            (delivered["source"].as_str(), delivered["user"].as_str()),
            (Some(row.source), Some(USERNAME)),
            "case {:?}: expected this stage's delivery for this account, got {delivered}",
            row.case
        );
        let carried = delivered["code"].as_str().unwrap_or_else(|| {
            panic!("case {:?}: expected a code in the delivery, got {delivered}", row.case)
        });
        let code = code_of(&router, row.case, carried).await;
        assert!(
            code.len() == CODE_DIGITS && code.chars().all(|digit| digit.is_ascii_digit()),
            "case {:?}: expected the {CODE_DIGITS} digits this stage's code carries, got \
             {code:?}",
            row.case
        );
        assert!(
            !codes.contains(&code),
            "case {:?}: expected a code of this stage's own, got one already delivered \
             ({code:?})",
            row.case
        );
        codes.push(code);
    }

    // The last code is the credential its own operation acts on, which is what says the
    // message every row read was the real delivery rather than a document of its own.
    let (status, answered) = cognito(
        &router,
        "ConfirmForgotPassword",
        &json!({
            "ClientId": client_id,
            "Username": USERNAME,
            "ConfirmationCode": codes.last().cloned().unwrap_or_default(),
            "Password": "Passw0rd!2026",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the delivered reset code to be the credential the reset accepts, got {status} \
         with {answered}"
    );
}
