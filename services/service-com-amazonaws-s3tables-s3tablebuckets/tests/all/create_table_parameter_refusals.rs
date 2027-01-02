// SPDX-License-Identifier: CC0-1.0

//! WHEN `CreateTable` refuses a request member, and WHICH refusal a caller is
//! told about.
//!
//! RULE: S3 Tables answers a refusal of a CreateTable request MEMBER whose class
//! it words itself with the one client-input error its model declares —
//! `BadRequestException`, HTTP 400 — carrying that fixed sentence, and a member
//! whose value a modelled constraint on its SHAPE rules out with the request
//! validator's own code (`ValidationException`, HTTP 400) and envelope; either
//! way it answers from the request alone: the member is judged before the table
//! bucket and the
//! namespace the request addresses are resolved, so the same request is refused
//! the same way whether those resources exist or not, and the modelled
//! `NotFoundException` (HTTP 404) is reserved for a request whose every member is
//! acceptable and whose bucket or namespace is genuinely not in state. The
//! model's own errors for this operation are `BadRequestException`(400),
//! `ConflictException`(409), `ForbiddenException`(403), `NotFoundException`(404),
//! `TooManyRequestsException`(429) and `InternalServerErrorException`(500)
//! (`smithy_query(query="operation", operation="CreateTable")`) — no validation
//! shape at all, which is what tells a client a refusal under that validator's
//! code is of the request's shape rather than of anything the service decided.
//!
//! The classes and the constraints the rows below span are the model's own
//! (`smithy_query(query="shape", shape="CreateTableRequest,Tags,TagKey,TagValue,
//! StorageClassConfiguration,StorageClass,TableName,EncryptionConfiguration")`):
//! `name` is `TableName` `@length(1, 255)` `@pattern(^[0-9a-z_]*$)`,
//! `storageClassConfiguration.storageClass` targets the `StorageClass` enum
//! (`STANDARD`, `INTELLIGENT_TIERING`), the `tags` map keys `TagKey`
//! `@length(1, 128)` and values `TagValue` `@length(0, 256)`, and
//! `encryptionConfiguration.kmsKeyArn` is `@length(1, 2048)` with
//! `@pattern(^(arn:aws[-a-z0-9]*:kms:[-a-z0-9]*:[0-9]{12}:key/.+)$)`.
//!
//! Each table spans what the rule generalises over rather than one recorded
//! request: WHICH member class is refused, WHERE in the admissible space the value
//! sits (each published bound and one past it, either end of a length, a value
//! inside an enumerated type's spelling but outside its set), and — the point of
//! this suite — the STATE of the resources the create addresses (a bucket and
//! namespace that hold the create, a namespace the bucket does not hold, and a
//! bucket ARN nothing was ever created under), which is what the refusal must not
//! depend on.
//!
//! The accepted rows keep the refusals honest: a value AT each published bound is
//! served and the table is read back through `GetTable`, so what is refused is
//! the values outside the bound and not the member.

use serde_json::{json, Map, Value};

use crate::harness::{expected_bucket_arn, Emulator};

/// The region every case works in.
const REGION: &str = "us-east-1";

/// The namespace the bucket below holds, and so the one a served create names.
const NAMESPACE: &str = "ledger";

/// The one client-input error this service's model declares, and the code a
/// refusal the service words itself must carry.
const BAD_REQUEST: &str = "BadRequestException";

/// The code the request validator in front of the service answers under, for a
/// member whose SHAPE a modelled constraint rules out.
const PARAMETER_VALIDATION: &str = "ValidationException";

/// The fixed sentences, spelled out here rather than read from the crate, so this
/// suite pins the wording itself. The two tag sentences close with no period, as
/// the service's own tag sentences do not.
const TABLE_NAME_NOT_SPECIFIED: &str = "A table name is not specified";
const INVALID_TABLE_NAME: &str = "The specified table name is not valid.";
const INVALID_TAG_KEY_LENGTH: &str =
    "The provided tags are invalid. Tag key is empty or exceeds max length";
const INVALID_TAG_VALUE_LENGTH: &str =
    "The provided tags are invalid. Tag value exceeds max length";
const INVALID_KMS_KEY_ARN: &str = "The specified KMS key ARN is invalid. Only key ARN format \
                                   'arn:<partition>:kms:<region>:<account-id>:key/<key-id>' is \
                                   supported.";
const KMS_KEY_ARN_NOT_FOUND: &str = "The specified KMS key ARN does not exist.";
const CROSS_REGION_KMS_KEY: &str = "Cross region KMS keys are not supported.";

/// The requirement the validator states over `StorageClass`'s value set: the
/// values the model declares for the type (`STANDARD`, `INTELLIGENT_TIERING`),
/// stated sorted.
const STORAGE_CLASS_REQUIREMENT: &str =
    "Member must satisfy enum value set: [INTELLIGENT_TIERING, STANDARD]";

/// The modelled bounds the rows are built from, so a row names a bound rather
/// than a literal.
const TABLE_NAME_MAX: usize = 255;
const TAG_KEY_MAX: usize = 128;
const TAG_VALUE_MAX: usize = 256;
const KMS_KEY_ARN_MAX: usize = 2048;

/// Which resources the create is addressed at — the variable the refusals must
/// hold constant over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressed {
    /// The bucket and the namespace a served create needs.
    Resident,
    /// A resident bucket, and a namespace it does not hold: a well-formed create
    /// is the modelled 404.
    NoSuchNamespace,
    /// A bucket ARN of the modelled form that nothing was created under: a
    /// well-formed create is the modelled 404 as well.
    NoSuchBucket,
}

impl Addressed {
    fn label(self) -> &'static str {
        match self {
            Self::Resident => "the resident bucket and namespace",
            Self::NoSuchNamespace => "a namespace the bucket does not hold",
            Self::NoSuchBucket => "a bucket nothing was created under",
        }
    }
}

/// One refused create: what it carries, the code it must be refused under, and
/// the sentence it must be answered with.
struct Case {
    label: String,
    /// The members the create's body carries beside `format`.
    body: Value,
    /// The error code the refusal must arrive under.
    code: &'static str,
    message: String,
}

/// A create body naming `name`, with whatever `members` adds.
fn request(name: &str, members: Value) -> Value {
    let mut body = Map::new();
    body.insert("name".to_string(), json!(name));
    // The one value the modelled `OpenTableFormat` enum declares.
    body.insert("format".to_string(), json!("ICEBERG"));
    if let Value::Object(members) = members {
        for (member, value) in members {
            body.insert(member, value);
        }
    }
    Value::Object(body)
}

/// A `tags` member holding the one pair `key`/`value`.
fn tags(key: &str, value: &str) -> Value {
    json!({ "tags": { key: value } })
}

/// A `storageClassConfiguration` naming `class`.
fn storage_class(class: &str) -> Value {
    json!({ "storageClassConfiguration": { "storageClass": class } })
}

/// An SSE-KMS `encryptionConfiguration` naming `key`.
fn encryption(key: &str) -> Value {
    json!({ "encryptionConfiguration": { "sseAlgorithm": "aws:kms", "kmsKeyArn": key } })
}

/// The whole sentence the request validator states for one refused member.
fn validation_message(member_path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// Every member class a create is refused for, with `resident_key` — a key KMS
/// holds in the Region of the request — for the rows that are about something
/// other than the key.
fn cases(resident_key: &str) -> Vec<Case> {
    let mut cases = vec![
        // The name: no name supplied at all, which is the one value the modelled
        // length rules out at its lower end, against names that WERE supplied and
        // will not do (each character class the pattern excludes, and one past
        // the maximum).
        Case {
            label: "an empty table name".to_string(),
            body: request("", json!({})),
            code: BAD_REQUEST,
            message: TABLE_NAME_NOT_SPECIFIED.to_string(),
        },
        Case {
            label: "a table name holding an uppercase letter".to_string(),
            body: request("Ledger", json!({})),
            code: BAD_REQUEST,
            message: INVALID_TABLE_NAME.to_string(),
        },
        Case {
            label: "a table name holding a hyphen".to_string(),
            body: request("daily-orders", json!({})),
            code: BAD_REQUEST,
            message: INVALID_TABLE_NAME.to_string(),
        },
        Case {
            label: "a table name holding a space".to_string(),
            body: request("daily orders", json!({})),
            code: BAD_REQUEST,
            message: INVALID_TABLE_NAME.to_string(),
        },
        Case {
            label: "a table name one character over the modelled maximum".to_string(),
            body: request(&"t".repeat(TABLE_NAME_MAX + 1), json!({})),
            code: BAD_REQUEST,
            message: INVALID_TABLE_NAME.to_string(),
        },
    ];

    // The storage class: values outside the enumerated set, spelled as a class of
    // another service, an admitted value in the wrong case, a name no class
    // carries, and nothing at all. The member's constraint is on its SHAPE, so
    // the refusal is the request validator's, naming the member path and the set
    // the type admits (`storage_class_enum_refusals.rs` spans the rule).
    for class in [
        "GLACIER",
        "standard",
        "intelligent_tiering",
        "ULTRA_FAST_TIER",
        "",
    ] {
        cases.push(Case {
            label: format!("the storage class {class:?}"),
            body: request("storage_class_row", storage_class(class)),
            code: PARAMETER_VALIDATION,
            message: validation_message(
                "storageClassConfiguration.storageClass",
                STORAGE_CLASS_REQUIREMENT,
            ),
        });
    }

    // The tag KEY, at either end of its modelled length: nothing at all, and one
    // character past the maximum.
    for (label, key) in [
        ("an empty tag key", String::new()),
        (
            "a tag key one character over the modelled maximum",
            "k".repeat(TAG_KEY_MAX + 1),
        ),
    ] {
        cases.push(Case {
            label: label.to_string(),
            body: request("tag_key_row", tags(&key, "value")),
            code: BAD_REQUEST,
            message: INVALID_TAG_KEY_LENGTH.to_string(),
        });
    }

    // The tag VALUE: one character past its modelled maximum, and far past it —
    // the minimum is zero, so no value is under it.
    for (label, value) in [
        (
            "a tag value one character over the modelled maximum",
            "v".repeat(TAG_VALUE_MAX + 1),
        ),
        (
            "a tag value far over the modelled maximum",
            "v".repeat(TAG_VALUE_MAX * 4),
        ),
    ] {
        cases.push(Case {
            label: label.to_string(),
            body: request("tag_value_row", tags("owner", &value)),
            code: BAD_REQUEST,
            message: INVALID_TAG_VALUE_LENGTH.to_string(),
        });
    }

    // The KMS key, in each of the three classes the service tells apart: a value
    // that is no key ARN of the modelled form at all, a value of that form whose
    // Region is not the one the request was made against, and a value of that
    // form in this Region that KMS resolves no key for.
    for (label, key) in [
        ("a value that is not an ARN", "not-a-kms-key-arn".to_string()),
        (
            "an ARN naming the alias resource type",
            format!("arn:aws:kms:{REGION}:000000000000:alias/an-alias"),
        ),
        (
            "an ARN naming another service",
            format!("arn:aws:s3tables:{REGION}:000000000000:key/1234abcd"),
        ),
        (
            "an ARN with nothing after key/",
            format!("arn:aws:kms:{REGION}:000000000000:key/"),
        ),
        (
            "an account id one digit short of the modelled twelve",
            format!("arn:aws:kms:{REGION}:00000000000:key/1234abcd"),
        ),
        (
            "a key ARN one character over the modelled maximum",
            kms_key_arn_of_length(REGION, KMS_KEY_ARN_MAX + 1),
        ),
    ] {
        cases.push(Case {
            label: format!("the KMS key ARN: {label}"),
            body: request("kms_form_row", encryption(&key)),
            code: BAD_REQUEST,
            message: INVALID_KMS_KEY_ARN.to_string(),
        });
    }
    for (label, key) in [
        (
            "another Region of this partition",
            "arn:aws:kms:eu-west-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab"
                .to_string(),
        ),
        (
            "another partition's Region",
            "arn:aws-cn:kms:cn-north-1:000000000000:key/2f6b9a1c-7d84-4e35-91ab-0c5d8e7f6a2b"
                .to_string(),
        ),
        (
            "a Region field left empty",
            "arn:aws:kms::000000000000:key/8c3d5e71-24fb-4a09-b6de-1f20a4c8795e".to_string(),
        ),
        (
            "a Region field no Region name is as long as, at the modelled maximum length",
            kms_key_arn_of_length("a".repeat(96).as_str(), KMS_KEY_ARN_MAX),
        ),
    ] {
        cases.push(Case {
            label: format!("the KMS key ARN in {label}"),
            body: request("kms_region_row", encryption(&key)),
            code: BAD_REQUEST,
            message: CROSS_REGION_KMS_KEY.to_string(),
        });
    }
    for (label, key) in [
        (
            "a key id nothing minted",
            format!("arn:aws:kms:{REGION}:000000000000:key/no-key-was-ever-minted-under-this-id"),
        ),
        (
            "another 12-digit account's key",
            resident_key.replace("000000000000", "444455556666"),
        ),
        (
            "a key id at the modelled maximum length",
            kms_key_arn_of_length(REGION, KMS_KEY_ARN_MAX),
        ),
    ] {
        cases.push(Case {
            label: format!("the KMS key ARN naming {label}"),
            body: request("kms_absent_row", encryption(&key)),
            code: BAD_REQUEST,
            message: KMS_KEY_ARN_NOT_FOUND.to_string(),
        });
    }

    // And one request breaking two classes at once, so the refusal is shown to be
    // of a member rather than of whichever lookup came first: the name is judged
    // whatever else the body carries.
    cases.push(Case {
        label: "a name and a storage class both outside their constraints".to_string(),
        body: request("Mixed_Case", storage_class("GLACIER")),
        code: BAD_REQUEST,
        message: INVALID_TABLE_NAME.to_string(),
    });
    cases
}

/// A KMS key ARN of `region` padded with key-id characters to exactly `length`
/// characters, for the rows about the modelled `@length(1, 2048)` bound.
fn kms_key_arn_of_length(region: &str, length: usize) -> String {
    let prefix = format!("arn:aws:kms:{region}:000000000000:key/");
    let padding = length.saturating_sub(prefix.chars().count()).max(1);
    format!("{prefix}{}", "a".repeat(padding))
}

/// The bucket ARN and the namespace a row addresses: the resident pair, or a
/// coordinate of the modelled form that the store holds nothing at.
fn addressed(state: Addressed, bucket_arn: &str) -> (String, String) {
    match state {
        Addressed::Resident => (bucket_arn.to_string(), NAMESPACE.to_string()),
        Addressed::NoSuchNamespace => (bucket_arn.to_string(), "absent_namespace".to_string()),
        Addressed::NoSuchBucket => (
            expected_bucket_arn(REGION, "create-table-nothing-created"),
            NAMESPACE.to_string(),
        ),
    }
}

/// A table bucket with [`NAMESPACE`] in it, by its ARN.
async fn fixture(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .create_table_bucket(REGION, &json!({ "name": name }))
        .await;
    assert_eq!(
        created.status, 200,
        "the bucket {name:?} must be created, got {status} {body}",
        status = created.status,
        body = created.body
    );
    let arn = created.text("arn");
    let namespace = emulator
        .create_namespace(REGION, &arn, &json!({ "namespace": [NAMESPACE] }))
        .await;
    assert_eq!(
        namespace.status, 200,
        "the namespace must be created, got {status} {body}",
        status = namespace.status,
        body = namespace.body
    );
    arn
}

#[tokio::test]
async fn every_member_class_is_refused_with_its_own_sentence_whatever_is_addressed() {
    let emulator = Emulator::new();
    let bucket_arn = fixture(&emulator, "create-table-member-refusals").await;
    // A key KMS itself holds in the Region of these requests, so the rows about a
    // key that does not resolve are about the key and not about SSE-KMS.
    let resident_key = emulator.create_kms_key(REGION).await;

    for state in [
        Addressed::Resident,
        Addressed::NoSuchNamespace,
        Addressed::NoSuchBucket,
    ] {
        let (addressed_bucket, namespace) = addressed(state, &bucket_arn);
        for case in cases(&resident_key) {
            let label = format!("{} addressed at {}", case.label, state.label());
            let refused = emulator
                .create_table(REGION, &addressed_bucket, &namespace, &case.body)
                .await;
            assert_eq!(
                refused.status, 400,
                "case {label:?}: expected status 400, got {status} {body}",
                status = refused.status,
                body = refused.body
            );
            assert_eq!(
                refused.error_code.as_deref(),
                Some(case.code),
                "case {label:?}: expected error type {code}, got {actual:?}",
                code = case.code,
                actual = refused.error_code
            );
            assert_eq!(
                refused.message(),
                case.message,
                "case {label:?}: expected the refusal's sentence, got {actual:?}",
                actual = refused.message()
            );
        }
    }

    // A refused create created nothing: the namespace still holds no table under
    // any of the names the rows above named.
    let listed = emulator
        .list_tables(REGION, &bucket_arn, &[("namespace", NAMESPACE.to_string())])
        .await;
    assert_eq!(
        listed.status, 200,
        "the listing must be served, got {status} {body}",
        status = listed.status,
        body = listed.body
    );
    assert!(
        listed.list("tables").is_empty(),
        "every create above was refused, so the namespace must hold no table, got {body}",
        body = listed.body
    );
}

#[tokio::test]
async fn a_well_formed_create_reaches_the_lookup_the_member_refusals_preceded() {
    let emulator = Emulator::new();
    let bucket_arn = fixture(&emulator, "create-table-lookup-reach").await;
    let resident_key = emulator.create_kms_key(REGION).await;

    // The SAME body that is served against the resident resources is the modelled
    // not-found against each absent one, which is what shows the refusals above
    // are about the members and this one is about the resources.
    let body = |name: &str| {
        request(
            name,
            json!({
                "encryptionConfiguration": {
                    "sseAlgorithm": "aws:kms",
                    "kmsKeyArn": resident_key,
                },
                "storageClassConfiguration": { "storageClass": "INTELLIGENT_TIERING" },
                "tags": { "owner": "platform" },
            }),
        )
    };

    for (state, sentence) in [
        (Addressed::NoSuchNamespace, "The specified namespace does not exist."),
        (Addressed::NoSuchBucket, "The specified bucket does not exist."),
    ] {
        let (addressed_bucket, namespace) = addressed(state, &bucket_arn);
        let refused = emulator
            .create_table(REGION, &addressed_bucket, &namespace, &body("absent_target"))
            .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected the lookup's 404, got {status} {body}",
            case = state.label(),
            status = refused.status,
            body = refused.body
        );
        assert_eq!(
            refused.error_code.as_deref(),
            Some("NotFoundException"),
            "case {case:?}: expected the modelled not-found, got {actual:?}",
            case = state.label(),
            actual = refused.error_code
        );
        assert_eq!(
            refused.message(),
            sentence,
            "case {case:?}: expected {sentence:?}, got {actual:?}",
            case = state.label(),
            actual = refused.message()
        );
    }

    let served = emulator
        .create_table(REGION, &bucket_arn, NAMESPACE, &body("resident_target"))
        .await;
    assert_eq!(
        served.status, 200,
        "the same body must be served against the resident resources, got {status} {body}",
        status = served.status,
        body = served.body
    );
    let read = emulator
        .get_table(REGION, &bucket_arn, NAMESPACE, "resident_target")
        .await;
    assert_eq!(
        read.text("tableARN"),
        served.text("tableARN"),
        "the read must report the table the create minted"
    );
}

#[tokio::test]
async fn a_value_at_every_published_bound_is_served_and_reads_back() {
    let emulator = Emulator::new();
    let bucket_arn = fixture(&emulator, "create-table-published-bounds").await;
    let resident_key = emulator.create_kms_key(REGION).await;

    // (case, the table's name, the members beside it)
    let rows: Vec<(&str, String, Value)> = vec![
        (
            "a table name at the modelled minimum of one character",
            "t".to_string(),
            json!({}),
        ),
        (
            "a table name at the modelled maximum",
            "u".repeat(TABLE_NAME_MAX),
            json!({}),
        ),
        (
            "a tag key at the modelled minimum of one character",
            "tag_key_min".to_string(),
            tags("k", "value"),
        ),
        (
            "a tag key at the modelled maximum",
            "tag_key_max".to_string(),
            tags(&"k".repeat(TAG_KEY_MAX), "value"),
        ),
        (
            "a tag value at the modelled minimum of none",
            "tag_value_min".to_string(),
            tags("owner", ""),
        ),
        (
            "a tag value at the modelled maximum",
            "tag_value_max".to_string(),
            tags("owner", &"v".repeat(TAG_VALUE_MAX)),
        ),
        (
            "each storage class the modelled set admits: STANDARD",
            "class_standard".to_string(),
            storage_class("STANDARD"),
        ),
        (
            "each storage class the modelled set admits: INTELLIGENT_TIERING",
            "class_tiering".to_string(),
            storage_class("INTELLIGENT_TIERING"),
        ),
        (
            "a key of this Region that KMS resolves",
            "kms_resident".to_string(),
            encryption(&resident_key),
        ),
    ];

    for (case, name, members) in rows {
        let created = emulator
            .create_table(REGION, &bucket_arn, NAMESPACE, &request(&name, members))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: a value at a published bound must be served, got {status} {body}",
            status = created.status,
            body = created.body
        );
        let read = emulator.get_table(REGION, &bucket_arn, NAMESPACE, &name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the table must read back, got {status} {body}",
            status = read.status,
            body = read.body
        );
        assert_eq!(
            read.text("tableARN"),
            created.text("tableARN"),
            "case {case:?}: the read must report the table the create minted"
        );
    }
}
