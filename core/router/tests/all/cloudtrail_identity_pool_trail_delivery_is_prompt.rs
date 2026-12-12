// SPDX-License-Identifier: CC0-1.0

//! WHEN a logging trail's log file is in its bucket, on the emulator a customer STARTS: the
//! binary on its own port, reached over TLS with SigV4-signed calls and — for the identity
//! data plane — with none.
//!
//! RULE: a trail's delivery is made while the call that caused it is being SERVED, so the
//! FIRST read a client makes after that call's response observes the log file; and a trail's
//! area that is still empty at such a moment is empty because the selectors in force withheld
//! the record, never because the write had not landed yet. The sibling suite
//! `cloudtrail_cognito_identity_trail_delivery_on_a_started_emulator` pins WHICH records a
//! selector admits, waiting on the condition with a generous deadline; what this one adds is
//! the WHEN — every assertion below is made on a single look taken straight after the
//! response, with no polling anywhere in the suite, so a delivery that only arrived on a later
//! poll would fail it.
//!
//! It is the property a consumer of a trail bucket actually depends on: a reader that polls
//! for a record it cannot find cannot tell a withheld record from a late one, and an absence
//! is only readable at all once promptness is established — which is why the withheld leg
//! below is asserted after the delivered one has shown that a record is in the bucket by the
//! time its call has answered.
//!
//! Two trails of one account are the instrument, each delivering under its own `S3KeyPrefix`
//! into one bucket, so what arrived for one class is never read as the other's:
//!
//! * the MANAGEMENT trail keeps the selectors a create gives it ("trails created without
//!   specific event selectors will be configured to log all read and write management events,
//!   and no data events"), so only management records land under its prefix — the account's
//!   own bucket listings among them, which are themselves management calls;
//! * the DATA trail carries an advanced event selector naming the `Data` category throughout
//!   and no management events at all, so ONLY data events can land under its prefix — first
//!   one naming a resource type this account never serves, then the identity-pool one.
//!
//! What a delivered FILE is (a gzip stream whose JSON holds its records under `Records`) and
//! what each RECORD carries are pinned where the gzip reader lives — the CloudTrail crate's
//! own `tests/all/trail_delivery_of_identity_pool_calls.rs`. `core/router/Cargo.toml` is a
//! pinned path in this repository, so this test crate can take no decompressor: here a
//! delivered file is asserted by its key layout, by WHICH trail's prefix it arrived under, and
//! by the moment it is already there.
//!
//! The started binary is driven through the harness this test crate publishes for exactly that
//! ([`crate::cfn_deployed_pipeline_on_a_started_emulator::Started`]).

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};
use crate::query_wire::elements;

/// The account every generated emulator presents (`engine::EMULATOR_ACCOUNT_ID`), which owns
/// the bucket, the pools and the trails, and names every delivered log file's prefix.
const ACCOUNT: &str = "000000000000";

/// The one bucket both trails deliver into, and the key prefix each of them delivers under.
const BUCKET: &str = "identity-pool-prompt-delivery";
const MANAGEMENT_PREFIX: &str = "mgmt";
const DATA_PREFIX: &str = "data";

/// The two trails: the one that keeps a create's own selectors, and the one whose advanced
/// event selector names the `Data` category.
const MANAGEMENT_TRAIL: &str = "identity-pool-prompt-management";
const DATA_TRAIL: &str = "identity-pool-prompt-data";

/// The `X-Amz-Target` prefix of each service called below, and the `awsJson1_1` content type
/// all three speak.
const CLOUDTRAIL_TARGET_PREFIX: &str = "CloudTrail_20131101.";
const IDENTITY_TARGET_PREFIX: &str = "AWSCognitoIdentityService.";
const USER_POOLS_TARGET_PREFIX: &str = "AWSCognitoIdentityProviderService.";
const JSON_CONTENT_TYPE: &str = "application/x-amz-json-1.1";

/// The `eventCategory` an advanced event selector pins a data event by, and the resource type
/// an identity pool is named by in a record's `resources` and in a selector's `resources.type`
/// field.
const DATA_CATEGORY: &str = "Data";
const IDENTITY_POOL_TYPE: &str = "AWS::Cognito::IdentityPool";

/// Another data-event resource type, naming a class this account never serves at all — no
/// function is created, let alone invoked, anywhere in this suite — which is what the data
/// trail's FIRST selector admits (`DataResource$Type` lists it among the basic types).
const FUNCTION_TYPE: &str = "AWS::Lambda::Function";

/// The segments of a CloudTrail log-file key, and what such a file's name ends with.
const LOG_FILE_ROOT_SEGMENT: &str = "AWSLogs";
const LOG_FILE_SERVICE_SEGMENT: &str = "CloudTrail";
const LOG_FILE_SUFFIX: &str = ".json.gz";

/// The user the fixture user pool signs in, and the password it signs in with.
const POOL_USER: &str = "prompt-delivery-user";
const POOL_PASSWORD: &str = "Prompt-Passw0rd!1";

/// One answered call, reduced to what the assertions read.
struct Answer {
    status: u16,
    text: String,
}

impl Answer {
    fn of((status, text): (u16, String)) -> Self {
        Self { status, text }
    }

    fn json(&self) -> Value {
        if self.text.is_empty() {
            return Value::Null;
        }
        serde_json::from_str(&self.text).unwrap_or(Value::Null)
    }
}

/// The emulator this suite starts, with the calls it makes on it.
struct Account<'a> {
    started: &'a Started,
}

impl Account<'_> {
    /// One SIGNED `awsJson1_1` call that has to be served.
    fn served(&self, signing_name: &str, target: &str, operation: &str, body: &Value) -> Value {
        let answer = Answer::of(self.started.rpc(
            signing_name,
            &format!("{target}{operation}"),
            JSON_CONTENT_TYPE,
            body,
        ));
        assert_eq!(
            answer.status,
            200,
            "{signing_name} {operation} must answer 200, got {} with {}; the log:\n{}",
            answer.status,
            answer.text,
            self.started.log()
        );
        answer.json()
    }

    /// One CloudTrail call that has to be served.
    fn cloudtrail(&self, operation: &str, body: &Value) -> Value {
        self.served("cloudtrail", CLOUDTRAIL_TARGET_PREFIX, operation, body)
    }

    /// One SIGNED Cognito Identity call — the identity-pool administration, which a client
    /// makes with AWS developer credentials.
    fn identity(&self, operation: &str, body: &Value) -> Value {
        self.served("cognito-identity", IDENTITY_TARGET_PREFIX, operation, body)
    }

    /// One Amazon Cognito user pools call.
    fn user_pools(&self, operation: &str, body: &Value) -> Value {
        self.served("cognito-idp", USER_POOLS_TARGET_PREFIX, operation, body)
    }

    /// One UNSIGNED Cognito Identity call, carrying no credential at all — the way an end user
    /// holding no AWS credential makes a call of the identity flow, whose model marks it
    /// `@optionalAuth`.
    fn identity_anonymously(&self, operation: &str, body: &Value) -> Value {
        let answer = Answer::of(self.started.unsigned(
            &self.started.authority(),
            "POST",
            "/",
            &[
                ("content-type", JSON_CONTENT_TYPE),
                (
                    "x-amz-target",
                    &format!("{IDENTITY_TARGET_PREFIX}{operation}"),
                ),
            ],
            body.to_string().into_bytes(),
        ));
        assert_eq!(
            answer.status,
            200,
            "an unsigned Cognito Identity {operation} must answer 200, got {} with {}; \
             the log:\n{}",
            answer.status,
            answer.text,
            self.started.log()
        );
        answer.json()
    }

    /// The one bucket both trails deliver into, with the policy CloudTrail's own documentation
    /// states for a destination: the ACL check on the bucket, and the object write scoped to
    /// the AREA each trail delivers into — `<prefix>/AWSLogs/<account-id>/*` — rather than to
    /// the whole bucket.
    fn log_bucket(&self) {
        let created = Answer::of(self.started.call(
            "s3",
            "PUT",
            &format!("/{BUCKET}"),
            &[("content-type", "application/xml")],
            Vec::new(),
        ));
        assert_eq!(
            created.status, 200,
            "CreateBucket({BUCKET:?}) must succeed, got {} with {}",
            created.status, created.text
        );
        let written = |prefix: &str| {
            json!({
                "Effect": "Allow",
                "Principal": { "Service": "cloudtrail.amazonaws.com" },
                "Action": "s3:PutObject",
                "Resource":
                    format!("arn:aws:s3:::{BUCKET}/{prefix}/{LOG_FILE_ROOT_SEGMENT}/{ACCOUNT}/*"),
                "Condition": {
                    "StringEquals": { "s3:x-amz-acl": "bucket-owner-full-control" },
                },
            })
        };
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Effect": "Allow",
                    "Principal": { "Service": "cloudtrail.amazonaws.com" },
                    "Action": "s3:GetBucketAcl",
                    "Resource": format!("arn:aws:s3:::{BUCKET}"),
                },
                written(MANAGEMENT_PREFIX),
                written(DATA_PREFIX),
            ],
        })
        .to_string();
        let policied = Answer::of(self.started.call(
            "s3",
            "PUT",
            &format!("/{BUCKET}?policy"),
            &[("content-type", "application/json")],
            policy.into_bytes(),
        ));
        assert!(
            (200..300).contains(&policied.status),
            "PutBucketPolicy({BUCKET:?}) must succeed, got {} with {}",
            policied.status,
            policied.text
        );
    }

    /// Every object key the bucket holds under one trail's whole log-file area, as Amazon S3's
    /// own list reports them — ONE look, taken where the caller asks for it.
    fn delivered_keys(&self, key_prefix: &str) -> Vec<String> {
        let prefix = format!("{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{ACCOUNT}/");
        let listed = Answer::of(self.started.call(
            "s3",
            "GET",
            &format!("/{BUCKET}?list-type=2&prefix={prefix}"),
            &[],
            Vec::new(),
        ));
        assert_eq!(
            listed.status, 200,
            "ListObjectsV2({BUCKET:?}, {prefix:?}) must succeed, got {} with {}",
            listed.status, listed.text
        );
        let mut keys = elements(&listed.text, "Key");
        keys.sort();
        keys
    }

    /// A user pool with one password client and one confirmed user, and the ID token that
    /// user's sign-in answers: the provider name an identity pool trusts, that client's id,
    /// and the token a login presents under the provider.
    fn user_pool_login(&self) -> (String, String, String) {
        let created = self.user_pools("CreateUserPool", &json!({ "PoolName": "prompt-pool" }));
        let pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateUserPool must report an Id, got {created}"))
            .to_string();
        let client = self.user_pools(
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": pool_id,
                "ClientName": "prompt-client",
                "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
            }),
        );
        let client_id = client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateUserPoolClient must report a ClientId, got {client}"))
            .to_string();
        self.user_pools(
            "AdminCreateUser",
            &json!({
                "UserPoolId": pool_id,
                "Username": POOL_USER,
                "TemporaryPassword": "Temporary-Passw0rd!1",
                "MessageAction": "SUPPRESS",
            }),
        );
        self.user_pools(
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": pool_id,
                "Username": POOL_USER,
                "Password": POOL_PASSWORD,
                "Permanent": true,
            }),
        );
        let signed_in = self.user_pools(
            "InitiateAuth",
            &json!({
                "ClientId": client_id,
                "AuthFlow": "USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": POOL_USER, "PASSWORD": POOL_PASSWORD },
            }),
        );
        let id_token = signed_in["AuthenticationResult"]["IdToken"]
            .as_str()
            .unwrap_or_else(|| panic!("InitiateAuth must report an IdToken, got {signed_in}"))
            .to_string();
        // "Amazon Cognito user pool: `cognito-idp.<region>.amazonaws.com/<YOUR_USER_POOL_ID>`"
        // — the provider name Cognito Identity's model publishes for a user pool.
        (
            format!("cognito-idp.{REGION}.amazonaws.com/{pool_id}"),
            client_id,
            id_token,
        )
    }

    /// One identity pool that admits no unauthenticated identity and trusts `provider`'s
    /// `client_id`, answering the pool's id.
    fn identity_pool(&self, name: &str, provider: &str, client_id: &str) -> String {
        let created = self.identity(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": false,
                "CognitoIdentityProviders": [
                    { "ProviderName": provider, "ClientId": client_id },
                ],
            }),
        );
        created["IdentityPoolId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateIdentityPool must report an id, got {created}"))
            .to_string()
    }

    /// The two calls of the identity flow against one pool, made anonymously with the login the
    /// user pool issued: mint the identity, then mint its OpenID token.
    fn identity_flow(&self, identity_pool_id: &str, provider: &str, id_token: &str) {
        let minted = self.identity_anonymously(
            "GetId",
            &json!({
                "IdentityPoolId": identity_pool_id,
                "Logins": { provider: id_token },
            }),
        );
        let identity_id = minted["IdentityId"]
            .as_str()
            .unwrap_or_else(|| panic!("GetId must report an IdentityId, got {minted}"))
            .to_string();
        self.identity_anonymously(
            "GetOpenIdToken",
            &json!({
                "IdentityId": identity_id,
                "Logins": { provider: id_token },
            }),
        );
    }

    /// A management call of the identity-pool control plane, which every trail that logs
    /// management events receives: the tagging write a consumer of a trail bucket uses as its
    /// positive control.
    fn management_marker(&self, identity_pool_id: &str, value: &str) {
        self.identity(
            "TagResource",
            &json!({
                "ResourceArn":
                    format!("arn:aws:cognito-identity:{REGION}:{ACCOUNT}:identitypool/{identity_pool_id}"),
                "Tags": { "delivery": value },
            }),
        );
    }

    /// Create one trail delivering under `key_prefix`, answering its ARN. It is not logging
    /// yet: a trail delivers nothing until [`Self::start_logging`], which is what lets a
    /// selector be installed BEFORE the trail logs anything at all.
    fn create_trail(&self, name: &str, key_prefix: &str) -> String {
        let created = self.cloudtrail(
            "CreateTrail",
            &json!({
                "Name": name,
                "S3BucketName": BUCKET,
                "S3KeyPrefix": key_prefix,
                "IsMultiRegionTrail": false,
                "IncludeGlobalServiceEvents": false,
            }),
        );
        created["TrailARN"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateTrail must report a TrailARN, got {created}"))
            .to_string()
    }

    /// Start `trail_arn` logging, and read back that it is.
    fn start_logging(&self, trail_arn: &str) {
        self.cloudtrail("StartLogging", &json!({ "Name": trail_arn }));
        let status = self.cloudtrail("GetTrailStatus", &json!({ "Name": trail_arn }));
        assert_eq!(
            status["IsLogging"],
            json!(true),
            "trail {trail_arn:?} must report it is logging, got {status}; the log:\n{}",
            self.started.log()
        );
    }
}

/// One advanced event selector admitting the data events of one resource type, as
/// `AdvancedEventSelector` carries it: the category, and the type of the resource the call
/// acted on.
fn data_event_selector(name: &str, resource_type: &str) -> Value {
    json!([{
        "Name": name,
        "FieldSelectors": [
            { "Field": "eventCategory", "Equals": [DATA_CATEGORY] },
            { "Field": "resources.type", "Equals": [resource_type] },
        ],
    }])
}

/// Assert `key` is a log-file key of the trail delivering under `key_prefix`: the documented
/// layout down to the DAY, and a file name carrying the account, the service and the Region.
fn assert_log_file_key(case: &str, key_prefix: &str, key: &str) {
    let area = format!(
        "{key_prefix}/{LOG_FILE_ROOT_SEGMENT}/{ACCOUNT}/{LOG_FILE_SERVICE_SEGMENT}/{REGION}/"
    );
    let Some(rest) = key.strip_prefix(&area) else {
        panic!("case {case:?}: expected a key under {area:?}, got {key:?}");
    };
    let (day, name) = rest
        .rsplit_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected a day folder in {rest:?}"));
    let parts: Vec<&str> = day.split('/').collect();
    let dated = parts.len() == 3
        && parts[0].len() == 4
        && parts[1].len() == 2
        && parts[2].len() == 2
        && parts
            .iter()
            .all(|part| part.chars().all(|digit| digit.is_ascii_digit()));
    assert!(
        dated,
        "case {case:?}: expected the YYYY/MM/DD of the records, got {day:?} in {key:?}"
    );
    let expected_name = format!("{ACCOUNT}_{LOG_FILE_SERVICE_SEGMENT}_{REGION}_");
    assert!(
        name.starts_with(&expected_name) && name.ends_with(LOG_FILE_SUFFIX),
        "case {case:?}: expected a file named {expected_name}<minute>_<unique>\
         {LOG_FILE_SUFFIX}, got {name:?}"
    );
}

#[test]
fn a_logging_trails_log_file_is_in_its_bucket_by_the_time_the_call_has_answered() {
    let started = Started::start();
    let account = Account { started: &started };
    account.log_bucket();

    // The MANAGEMENT trail: a create's own selectors, which is "all read and write management
    // events, and no data events". The DATA trail: an advanced event selector naming the `Data`
    // category throughout, installed BEFORE it logs anything, so no management event can ever
    // land under its prefix and its first selector names a resource type this account never
    // serves.
    let management_trail = account.create_trail(MANAGEMENT_TRAIL, MANAGEMENT_PREFIX);
    let data_trail = account.create_trail(DATA_TRAIL, DATA_PREFIX);
    let withholding = data_event_selector("functions-only", FUNCTION_TYPE);
    account.cloudtrail(
        "PutEventSelectors",
        &json!({ "TrailName": data_trail, "AdvancedEventSelectors": withholding }),
    );
    account.start_logging(&data_trail);
    account.start_logging(&management_trail);

    // The pools of the account, each trusting the user pool that signs its users in: one
    // addressed while no selector names identity-pool data events, one addressed after.
    let (provider, client_id, id_token) = account.user_pool_login();
    let withheld_pool = account.identity_pool("prompt-withheld", &provider, &client_id);
    let selected_pool = account.identity_pool("prompt-selected", &provider, &client_id);

    // LEG 1 — the WHEN of a management delivery: one tagging write, then ONE look. No poll, no
    // sleep: the record has to be in the bucket already, because the delivery is made while the
    // call that caused it is being served.
    account.management_marker(&selected_pool, "first-marker");
    let management_keys = account.delivered_keys(MANAGEMENT_PREFIX);
    assert!(
        !management_keys.is_empty(),
        "case \"the first read after a management call\": expected its log file already \
         delivered under {MANAGEMENT_PREFIX:?}, got none; the log:\n{}",
        started.log()
    );
    for key in &management_keys {
        assert_log_file_key("the first read after a management call", MANAGEMENT_PREFIX, key);
    }
    // ...and the trail reports that delivery at once, on the same first read.
    let status = account.cloudtrail("GetTrailStatus", &json!({ "Name": management_trail }));
    assert!(
        status["LatestDeliveryTime"].is_number(),
        "case \"the first read after a management call\": expected a LatestDeliveryTime \
         already reported, got {status}"
    );
    assert_eq!(
        status.get("LatestDeliveryError"),
        None,
        "case \"the first read after a management call\": expected no delivery error, got \
         {status}"
    );

    // LEG 2 — the WITHHELD leg, readable only because of LEG 1: the identity flow of the first
    // pool while the only data-event selector of the account names another resource type.
    // Nothing may be under the data trail's prefix on the look taken straight afterwards, and
    // that emptiness is a withholding rather than a delay precisely because a record of a call
    // made a moment ago was already there above.
    account.identity_flow(&withheld_pool, &provider, &id_token);
    let withheld_keys = account.delivered_keys(DATA_PREFIX);
    assert!(
        withheld_keys.is_empty(),
        "case \"a data call no selector of the account names\": expected nothing delivered \
         under {DATA_PREFIX:?}, got {withheld_keys:?}; the log:\n{}",
        started.log()
    );

    // The selector that names identity-pool data events, read back verbatim — and reported in
    // place of the basic selectors, not beside them.
    let naming = data_event_selector("identity-pools", IDENTITY_POOL_TYPE);
    let put = account.cloudtrail(
        "PutEventSelectors",
        &json!({ "TrailName": data_trail, "AdvancedEventSelectors": naming }),
    );
    assert_eq!(
        put["AdvancedEventSelectors"], naming,
        "case \"the identity-pool data selector\": PutEventSelectors must echo it, got {put}"
    );
    let read = account.cloudtrail("GetEventSelectors", &json!({ "TrailName": data_trail }));
    assert_eq!(
        read["AdvancedEventSelectors"], naming,
        "case \"the identity-pool data selector\": GetEventSelectors must report it verbatim, \
         got {read}"
    );
    assert_eq!(
        read.get("EventSelectors"),
        None,
        "case \"the identity-pool data selector\": GetEventSelectors must no longer report \
         EventSelectors, got {read}"
    );

    // LEG 3 — the WHEN of a data delivery: the identical two calls against the pool the
    // selector now names, then ONE look.
    account.identity_flow(&selected_pool, &provider, &id_token);
    let delivered = account.delivered_keys(DATA_PREFIX);
    assert!(
        !delivered.is_empty(),
        "case \"the first read after the identity flow of a pool a selector names\": expected \
         its log files already delivered under {DATA_PREFIX:?}, got none; the log:\n{}",
        started.log()
    );
    // At most one file per call, so a record of the withheld pair that arrived late would show
    // up here as a third key: a selector change delivers nothing retroactively.
    assert!(
        delivered.len() <= 2,
        "case \"the first read after the identity flow of a pool a selector names\": expected \
         at most one file per call under {DATA_PREFIX:?}, got {delivered:?}; the log:\n{}",
        started.log()
    );
    for key in &delivered {
        assert_log_file_key(
            "the first read after the identity flow of a pool a selector names",
            DATA_PREFIX,
            key,
        );
    }

    // LEG 4 — the management trail is still delivering past the other trail's selector change,
    // and every object under its prefix is one of its own log files: a consumer reading that
    // area finds log files and nothing else, however many calls of the account it has logged
    // (its own listings above among them).
    account.management_marker(&withheld_pool, "second-marker");
    let management_keys = account.delivered_keys(MANAGEMENT_PREFIX);
    assert!(
        !management_keys.is_empty(),
        "case \"the first read after a later management call\": expected its log file already \
         delivered under {MANAGEMENT_PREFIX:?}, got none; the log:\n{}",
        started.log()
    );
    for key in &management_keys {
        assert_log_file_key(
            "the first read after a later management call",
            MANAGEMENT_PREFIX,
            key,
        );
    }
}
