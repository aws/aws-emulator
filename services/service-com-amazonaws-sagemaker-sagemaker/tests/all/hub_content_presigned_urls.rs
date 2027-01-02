// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `CreateHubContentPresignedUrls`.
//!
//! Every case goes over the wire (`POST /` with
//! `X-Amz-Target: SageMaker.CreateHubContentPresignedUrls`, `awsJson1_1`) through the same
//! `MultiServiceRouter` the production router uses, on the crate-shared harness from
//! [`crate::inference_deployment_lifecycle`].
//!
//! The rule under test: the operation hands out ONE time-limited download URL per file the
//! addressed hub content version declares — the dependency locations its stored document
//! states — each addressed at the endpoint this emulator is reached on and carrying the local
//! path a download writes it to, paged by `MaxResults`/`NextToken`; a hub or a content version
//! the account does not hold serves nothing.
//!
//! Contents whose documents declare a known set of files are seeded straight into the shared
//! engine's store (the same `state::ComAmazonawsSagemakerSagemakerState` the handler reads),
//! so the artifact set of each case is exactly what its document states. The last case drives
//! the whole flow over the wire instead — `CreateHub`, `CreateHubContentReference`, this
//! operation, `DeleteHubContentReference` — so what the published catalogue declares and what
//! a released reference serves are both observed through the API alone.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    self, ComAmazonawsSagemakerSagemakerState, Hub, HubContent, HubContentKey,
};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The region the harness signs for, and so the region every minted ARN names.
const REGION: &str = "us-east-1";

/// The hub every seeded case addresses.
const HUB: &str = "artifact-hub";

/// The `HubContentType` member the published catalogue's own content carries
/// (`smithy_query(query="shape",shape="HubContentType")`), and so the one type a request
/// naming the published hub addresses.
const MODEL: &str = "Model";

/// The `HubContentType` a hub of the ACCOUNT holds a published model as, which is the one
/// type a request naming a private hub addresses
/// (`state::presigned_urls_address_servable_content`).
const CONTENT_TYPE: &str = "ModelReference";

/// The `HubContentVersion` every seeded content is held at.
const VERSION: &str = "1.0.0";

/// The six query fields a SigV4 query-string signature puts on an address, in the order AWS
/// documents them (AWS General Reference, *Authenticating Requests: Using Query Parameters*).
const SIGNING_FIELDS: [&str; 6] = [
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// How long one of these URLs is valid, in seconds: "URLs expire within 15 minutes for
/// security purposes" (`smithy_query(query="doc",shape="AuthorizedUrl",member="Url")`).
const URL_VALIDITY_SECONDS: u64 = 15 * 60;

/// A document declaring `files` as the content's dependencies, each entry carrying the two
/// members the modelled `HubContentDependency` has.
fn document(files: &[(&str, Option<&str>)]) -> String {
    let declared: Vec<Value> = files
        .iter()
        .map(|(origin, copy_path)| match copy_path {
            Some(path) => json!({
                "DependencyOriginPath": origin,
                "DependencyCopyPath": path,
            }),
            None => json!({ "DependencyOriginPath": origin }),
        })
        .collect();
    json!({ "Dependencies": declared }).to_string()
}

/// A gated content's document: one declaring where the end-user licence agreement its
/// artifacts are subject to is published, beside the files themselves.
fn gated_document(files: &[(&str, Option<&str>)]) -> String {
    let mut parsed: Value = serde_json::from_str(&document(files)).expect("a document object");
    parsed["HostingEulaUri"] = json!("s3://artifact-cache/eula/agreement.txt");
    parsed.to_string()
}

/// Write `hub` and one content version per `(name, document)` into the shared store the
/// handler reads.
fn seed(emulator: &Emulator, hub: &str, contents: &[(&str, String)]) {
    let store = emulator
        .engine
        .state::<ComAmazonawsSagemakerSagemakerState>();
    let mut store = store.lock();
    store.hubs.insert(
        hub.to_string(),
        Hub {
            name: hub.to_string(),
            arn: state::resource_arn(REGION, state::HUB_KIND, hub),
            description: format!("{hub} description"),
            display_name: None,
            search_keywords: None,
            s3_storage_config: None,
            // A seeded hub names no customer managed key, which is what a hub created
            // without a `SecurityConfig` records.
            security_config: None,
            status: "InService".to_string(),
            failure_reason: None,
            tags: Vec::new(),
            created_by: state::ambient_user_context(),
            last_modified_by: state::ambient_user_context(),
            creation_time: SystemTime::UNIX_EPOCH,
            last_modified_time: SystemTime::UNIX_EPOCH,
            in_service_at: SystemTime::UNIX_EPOCH,
        },
    );
    for (name, document) in contents {
        store.hub_contents.insert(
            HubContentKey {
                hub_name: hub.to_string(),
                hub_content_type: CONTENT_TYPE.to_string(),
                hub_content_name: (*name).to_string(),
                version: state::version_key(VERSION),
                version_text: VERSION.to_string(),
            },
            HubContent {
                name: (*name).to_string(),
                arn: state::hub_content_arn(REGION, hub, CONTENT_TYPE, name, VERSION),
                content_type: CONTENT_TYPE.to_string(),
                version: VERSION.to_string(),
                document_schema_version: VERSION.to_string(),
                display_name: Some(format!("{name} display")),
                description: Some(format!("{name} description")),
                // The dependencies a reader reports are the ones the stored document
                // declares, resolved exactly where the import would have resolved them.
                dependencies: state::hub_content_dependencies(document),
                document: document.clone(),
                markdown: None,
                support_status: Some("Supported".to_string()),
                search_keywords: None,
                status: "Available".to_string(),
                creation_time: SystemTime::UNIX_EPOCH,
                original_creation_time: SystemTime::UNIX_EPOCH,
                last_modified_time: SystemTime::UNIX_EPOCH,
                available_at: SystemTime::UNIX_EPOCH,
                sage_maker_public_hub_content_arn: None,
                reference_min_version: None,
                tags: Vec::new(),
                created_by: state::ambient_user_context(),
                last_modified_by: state::ambient_user_context(),
            },
        );
    }
}

/// A `CreateHubContentPresignedUrls` body over `content` in [`HUB`], plus whatever `extra`
/// carries.
fn request(content: &str, extra: Value) -> Value {
    let mut body = json!({
        "HubName": HUB,
        "HubContentType": CONTENT_TYPE,
        "HubContentName": content,
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        body[member.clone()] = value.clone();
    }
    body
}

/// The `AuthorizedUrlConfigs` rows an answer carries.
fn configs(body: &Value) -> Vec<Value> {
    body.get("AuthorizedUrlConfigs")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an AuthorizedUrlConfigs list in {body}"))
        .clone()
}

/// The `(Url, LocalPath)` pairs an answer carries.
fn reported(body: &Value) -> Vec<(String, String)> {
    configs(body)
        .iter()
        .map(|config| (str_field(config, "Url"), str_field(config, "LocalPath")))
        .collect()
}

/// The OBJECT a reported URL names: the `/BUCKET/KEY` path the address carries, with its
/// authority and its signature — neither of which is part of WHICH object it names — left out.
fn named_object(url: &str) -> String {
    let address = url.split('?').next().unwrap_or(url);
    match address.split_once("://") {
        Some((_scheme, rest)) => match rest.split_once('/') {
            Some((_host, path)) => format!("/{path}"),
            None => String::new(),
        },
        None => address.to_string(),
    }
}

/// The value of query field `name` in `url`, exactly as it was written.
fn field(url: &str, name: &str) -> String {
    url.split_once('?')
        .map_or("", |(_path, query)| query)
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(written, value)| (written == name).then(|| value.to_string()))
        .unwrap_or_default()
}

/// One file a seeded document declares: the location it is published at, and the copy path the
/// document states for it (`None` for a declaration that states none).
type DeclaredFile<'a> = (&'a str, Option<&'a str>);

/// One row of the table in [`one_url_is_handed_out_per_declared_file`]: the case name, the
/// files the content's document declares, and the `(object, local path)` pairs the answer must
/// carry for them.
type DeclaredFilesCase<'a> = (&'a str, Vec<DeclaredFile<'a>>, Vec<(&'a str, &'a str)>);

/// RULE: the answer carries one URL per DISTINCT location the content's document declares, in
/// the order it declares them, each with the local path the document states for it rooted at
/// `/` — and a content whose document declares no location at all has none.
#[tokio::test]
async fn one_url_is_handed_out_per_declared_file() {
    // Rows differ along what the rule generalises over: how many files the document declares,
    // the form each copy path arrives in (rooted, unrooted, nested, absent), a location
    // declared twice, and a document declaring nothing.
    let cases: [DeclaredFilesCase; 6] = [
        (
            "one file with a rooted copy path",
            vec![("s3://artifact-cache/one/infer.tar.gz", Some("/infer.tar.gz"))],
            vec![("/artifact-cache/one/infer.tar.gz", "/infer.tar.gz")],
        ),
        (
            "an unrooted copy path",
            vec![("s3://artifact-cache/two/code.tar.gz", Some("code.tar.gz"))],
            vec![("/artifact-cache/two/code.tar.gz", "/code.tar.gz")],
        ),
        (
            "a nested copy path",
            vec![("s3://artifact-cache/three/script.py", Some("code/script.py"))],
            vec![("/artifact-cache/three/script.py", "/code/script.py")],
        ),
        (
            "no copy path at all",
            vec![("s3://artifact-cache/four/config.json", None)],
            vec![("/artifact-cache/four/config.json", "/config.json")],
        ),
        (
            "three files, one of them declared twice",
            vec![
                ("s3://artifact-cache/five/a.tar.gz", Some("/a.tar.gz")),
                ("s3://artifact-cache/five/b.bin", Some("weights/b.bin")),
                ("s3://artifact-cache/five/a.tar.gz", Some("/again.tar.gz")),
            ],
            vec![
                ("/artifact-cache/five/a.tar.gz", "/a.tar.gz"),
                ("/artifact-cache/five/b.bin", "/weights/b.bin"),
            ],
        ),
        ("a document declaring no file", vec![], vec![]),
    ];

    let emulator = Emulator::new();
    let seeded: Vec<(&str, String)> = cases
        .iter()
        .enumerate()
        .map(|(index, (_case, files, _expected))| {
            (
                ["content-0", "content-1", "content-2", "content-3", "content-4", "content-5"]
                    [index],
                document(files),
            )
        })
        .collect();
    seed(&emulator, HUB, &seeded);

    for (index, (case, _files, expected)) in cases.iter().enumerate() {
        let content = seeded[index].0;
        let answered = emulator
            .ok("CreateHubContentPresignedUrls", &request(content, json!({})))
            .await;
        let urls = reported(&answered);
        let named: Vec<(String, String)> = urls
            .iter()
            .map(|(url, local_path)| (named_object(url), local_path.clone()))
            .collect();
        let expected: Vec<(String, String)> = expected
            .iter()
            .map(|(object, local_path)| ((*object).to_string(), (*local_path).to_string()))
            .collect();
        assert_eq!(
            named, expected,
            "case {case:?}: expected {expected:?}, got {answered:?}"
        );
        assert!(
            answered.get("NextToken").is_none(),
            "case {case:?}: the whole set fits one page, so no token is issued, \
             got {answered:?}"
        );
    }
}

/// RULE: each URL addresses the object its location names, on the endpoint this emulator is
/// reached on, carrying a SigV4 query signature valid for the window the model publishes — so
/// the caller, which holds no credential of the hub's store, can follow it.
#[tokio::test]
async fn each_url_is_signed_for_this_emulator_and_expires_in_fifteen_minutes() {
    let files = [
        ("s3://artifact-cache/signed/infer.tar.gz", Some("/infer.tar.gz")),
        ("s3://artifact-cache/signed/nested/code.tar.gz", None),
    ];
    let emulator = Emulator::new();
    seed(&emulator, HUB, &[("signed-model", document(&files))]);

    let answered = emulator
        .ok(
            "CreateHubContentPresignedUrls",
            &request("signed-model", json!({})),
        )
        .await;
    let urls = reported(&answered);
    assert_eq!(
        urls.len(),
        files.len(),
        "case \"every declared file\": got {answered:?}"
    );
    for ((url, _local_path), (location, _copy_path)) in urls.iter().zip(files.iter()) {
        let case = *location;
        let object = location.trim_start_matches("s3://");
        assert_eq!(
            named_object(url),
            format!("/{object}"),
            "case {case:?}: the URL must name the declared object, got {url:?}"
        );
        assert!(
            url.starts_with("http://") || url.starts_with("https://"),
            "case {case:?}: the URL must be an address a client can fetch, got {url:?}"
        );
        for signing_field in SIGNING_FIELDS {
            assert!(
                !field(url, signing_field).is_empty(),
                "case {case:?}: the URL must carry {signing_field}, got {url:?}"
            );
        }
        assert_eq!(
            field(url, "X-Amz-Expires"),
            URL_VALIDITY_SECONDS.to_string(),
            "case {case:?}: the documented validity window, got {url:?}"
        );
        assert_eq!(
            field(url, "X-Amz-Algorithm"),
            "AWS4-HMAC-SHA256",
            "case {case:?}: the signature algorithm, got {url:?}"
        );
    }
}

/// RULE: walking `NextToken` from the first page hands out every file exactly once and in the
/// declared order, whatever page size the caller asked for, and the last page carries no
/// token.
#[tokio::test]
async fn walking_the_token_hands_out_every_file_exactly_once() {
    const FILES: usize = 5;
    let declared: Vec<String> = (0..FILES)
        .map(|index| format!("s3://artifact-cache/paged/file-{index}.tar.gz"))
        .collect();
    let files: Vec<(&str, Option<&str>)> = declared
        .iter()
        .map(|location| (location.as_str(), None))
        .collect();
    let emulator = Emulator::new();
    seed(&emulator, HUB, &[("paged-model", document(&files))]);

    // Rows differ along the page size asked for: one at a time, a size that divides the set,
    // one that does not, exactly the whole set, past the end of it, and no `MaxResults` at all.
    for (case, max_results, expected_first_page) in [
        ("one at a time", Some(1), 1),
        ("a size that divides the set", Some(5), FILES),
        ("a size that does not divide it", Some(2), 2),
        ("past the end of the set", Some(100), FILES),
        ("no MaxResults at all", None, FILES),
    ] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut first_page: Option<usize> = None;
        loop {
            let mut extra = json!({});
            if let Some(max) = max_results {
                extra["MaxResults"] = json!(max);
            }
            if let Some(next) = token.clone() {
                extra["NextToken"] = json!(next);
            }
            let answered = emulator
                .ok("CreateHubContentPresignedUrls", &request("paged-model", extra))
                .await;
            let page = reported(&answered);
            assert!(
                page.len() <= max_results.unwrap_or(FILES as i32) as usize,
                "case {case:?}: a page may not exceed the size asked for, got {answered:?}"
            );
            first_page.get_or_insert(page.len());
            seen.extend(page.iter().map(|(url, _)| named_object(url)));
            match answered.get("NextToken").and_then(Value::as_str) {
                None => break,
                Some(next) => token = Some(next.to_string()),
            }
        }
        assert_eq!(
            first_page,
            Some(expected_first_page),
            "case {case:?}: expected {expected_first_page} URLs on the first page, \
             got {first_page:?}"
        );
        let expected: Vec<String> = declared
            .iter()
            .map(|location| format!("/{}", location.trim_start_matches("s3://")))
            .collect();
        assert_eq!(
            seen, expected,
            "case {case:?}: expected every declared file once and in order, got {seen:?}"
        );
    }

    // A token this service did not issue for this content names no boundary of the set, so it
    // is refused rather than answered from an arbitrary position.
    let (status, body) = emulator
        .call(
            "CreateHubContentPresignedUrls",
            &request("paged-model", json!({ "NextToken": "not-a-token" })),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case \"a token naming no boundary\": got {body:?}"
    );
    assert_eq!(
        message(&body),
        state::STALE_PAGE_TOKEN,
        "case \"a token naming no boundary\": got {body:?}"
    );
}

/// RULE: content the account does not hold serves no URL — the hub, the content name, the
/// content type and the version all have to name a version the store holds. An absent HUB is
/// stated in the class this service's hub family states an absent resource in; hub content
/// that is not there is stated as a refusal of the request, naming the content by the fully
/// qualified hub-content ARN the request addresses.
#[tokio::test]
async fn content_the_account_does_not_hold_serves_no_url() {
    let emulator = Emulator::new();
    seed(
        &emulator,
        HUB,
        &[(
            "held-model",
            document(&[("s3://artifact-cache/held/infer.tar.gz", None)]),
        )],
    );

    // Rows differ along WHICH part of the address names nothing, and along the owner of the
    // hub named: a hub of this account and the catalogue Amazon Web Services publishes, whose
    // content is ARN'd under the literal `aws` rather than under an account id.
    let cases: [(&str, Value, &str, String); 5] = [
        (
            "a hub the account does not hold",
            json!({
                "HubName": "no-such-hub",
                "HubContentType": CONTENT_TYPE,
                "HubContentName": "held-model",
            }),
            "ResourceNotFound",
            state::hub_not_found("no-such-hub"),
        ),
        (
            "a content the hub does not hold",
            request("no-such-content", json!({})),
            "ValidationException",
            state::hub_content_not_found(&format!(
                "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{HUB}/{CONTENT_TYPE}/\
                 no-such-content"
            )),
        ),
        (
            "a version the hub does not hold",
            request("held-model", json!({ "HubContentVersion": "9.9.9" })),
            "ValidationException",
            state::hub_content_not_found(&format!(
                "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{HUB}/{CONTENT_TYPE}/held-model"
            )),
        ),
        (
            "the hub addressed by its ARN",
            json!({
                "HubName": state::resource_arn(REGION, state::HUB_KIND, HUB),
                "HubContentType": CONTENT_TYPE,
                "HubContentName": "no-such-content",
            }),
            "ValidationException",
            state::hub_content_not_found(&format!(
                "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{HUB}/{CONTENT_TYPE}/\
                 no-such-content"
            )),
        ),
        (
            "content the published catalogue does not publish",
            json!({
                "HubName": state::PUBLIC_HUB_NAME,
                "HubContentType": MODEL,
                "HubContentName": "definitely-nonexistent-probe-model",
            }),
            "ValidationException",
            state::hub_content_not_found(&format!(
                "arn:aws:sagemaker:{REGION}:aws:hub-content/{}/{MODEL}/\
                 definitely-nonexistent-probe-model",
                state::PUBLIC_HUB_NAME
            )),
        ),
    ];
    for (case, body, code, expected) in cases {
        let (status, answered) = emulator
            .call("CreateHubContentPresignedUrls", &body)
            .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, code),
            "case {case:?}: got {answered:?}"
        );
        assert_eq!(
            message(&answered),
            expected,
            "case {case:?}: got {answered:?}"
        );
    }
}

/// RULE: only two addressings name content this operation serves — the hub Amazon Web Services
/// publishes at `Model`, and a hub of the account at `ModelReference` — and any other pairing
/// of `HubName` and `HubContentType` is refused as a refusal of the request, before either the
/// hub or the content is resolved.
#[tokio::test]
async fn only_the_two_served_hub_and_content_type_pairings_are_addressed() {
    let emulator = Emulator::new();
    seed(
        &emulator,
        HUB,
        &[(
            "held-model",
            document(&[("s3://artifact-cache/paired/infer.tar.gz", None)]),
        )],
    );
    let public_hub_arn = format!(
        "arn:aws:sagemaker:{REGION}:aws:hub/{}",
        state::PUBLIC_HUB_NAME
    );

    // Rows pair each hub the operation can be pointed at — the published catalogue by name and
    // by ARN, a hub of this account, and a hub that does not exist — with each member of the
    // modelled `HubContentType` enum
    // (`smithy_query(query="shape",shape="HubContentType")`) the case needs. `true` means the
    // pairing is not one this operation serves. The absent hub shows the pairing is decided
    // before the hub is resolved: the same hub answers the pairing refusal under one type and
    // the hub refusal under the other.
    let cases: [(&str, Value, &str, bool); 11] = [
        ("the published hub, a model", json!(state::PUBLIC_HUB_NAME), MODEL, false),
        (
            "the published hub by ARN, a model",
            json!(public_hub_arn),
            MODEL,
            false,
        ),
        (
            "the published hub, a reference",
            json!(state::PUBLIC_HUB_NAME),
            CONTENT_TYPE,
            true,
        ),
        (
            "the published hub, a notebook",
            json!(state::PUBLIC_HUB_NAME),
            "Notebook",
            true,
        ),
        (
            "the published hub, a data set",
            json!(state::PUBLIC_HUB_NAME),
            "DataSet",
            true,
        ),
        ("a hub of this account, a reference", json!(HUB), CONTENT_TYPE, false),
        ("a hub of this account, a model", json!(HUB), MODEL, true),
        ("a hub of this account, a notebook", json!(HUB), "Notebook", true),
        ("a hub of this account, a document", json!(HUB), "JsonDoc", true),
        ("a hub that does not exist, a model", json!("no-such-hub"), MODEL, true),
        (
            "a hub that does not exist, a reference",
            json!("no-such-hub"),
            CONTENT_TYPE,
            false,
        ),
    ];
    for (case, hub_name, content_type, refused) in cases {
        let (status, answered) = emulator
            .call(
                "CreateHubContentPresignedUrls",
                &json!({
                    "HubName": hub_name,
                    "HubContentType": content_type,
                    "HubContentName": "held-model",
                }),
            )
            .await;
        if refused {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: got {answered:?}"
            );
            assert_eq!(
                message(&answered),
                state::PRESIGNED_URL_HUB_CONTENT_TYPE_COMBINATION,
                "case {case:?}: got {answered:?}"
            );
            continue;
        }
        assert_ne!(
            message(&answered),
            state::PRESIGNED_URL_HUB_CONTENT_TYPE_COMBINATION,
            "case {case:?}: the pairing is one this operation serves, got {answered:?}"
        );
    }

    // The pairing this account's hub serves is served all the way through: the seeded content
    // hands out its file rather than being refused for either member.
    let served = emulator
        .ok("CreateHubContentPresignedUrls", &request("held-model", json!({})))
        .await;
    assert_eq!(
        reported(&served)
            .iter()
            .map(|(url, _)| named_object(url))
            .collect::<Vec<String>>(),
        vec!["/artifact-cache/paired/infer.tar.gz".to_string()],
        "case \"the served pairing hands out the file\": got {served:?}"
    );
}

/// RULE: gated content — one whose document declares the end-user licence agreement its
/// artifacts are subject to — hands out nothing until the request acknowledges that
/// agreement, and content that declares none is served whatever the request says about it.
#[tokio::test]
async fn gated_content_serves_nothing_until_the_agreement_is_accepted() {
    let files = [("s3://artifact-cache/gated/infer.tar.gz", Some("/infer.tar.gz"))];
    let emulator = Emulator::new();
    seed(
        &emulator,
        HUB,
        &[
            ("gated-model", gated_document(&files)),
            ("open-model", document(&files)),
        ],
    );

    // Rows differ along what the request says about the agreement and whether the content is
    // gated at all.
    let cases: [(&str, &str, Value, bool); 6] = [
        ("gated, no AccessConfig", "gated-model", json!({}), false),
        (
            "gated, an AccessConfig saying nothing about it",
            "gated-model",
            json!({ "AccessConfig": { "ExpectedS3Url": "s3://artifact-cache/" } }),
            false,
        ),
        (
            "gated, the agreement declined",
            "gated-model",
            json!({ "AccessConfig": { "AcceptEula": false } }),
            false,
        ),
        (
            "gated, the agreement accepted",
            "gated-model",
            json!({ "AccessConfig": { "AcceptEula": true } }),
            true,
        ),
        ("not gated, no AccessConfig", "open-model", json!({}), true),
        (
            "not gated, the agreement declined",
            "open-model",
            json!({ "AccessConfig": { "AcceptEula": false } }),
            true,
        ),
    ];
    for (case, content, extra, served) in cases {
        let (status, answered) = emulator
            .call("CreateHubContentPresignedUrls", &request(content, extra))
            .await;
        if served {
            assert_eq!(status, 200, "case {case:?}: got {answered:?}");
            assert_eq!(
                configs(&answered).len(),
                files.len(),
                "case {case:?}: every declared file is handed out, got {answered:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: got {answered:?}"
        );
        assert_eq!(
            message(&answered),
            state::hub_content_eula_not_accepted("gated-model"),
            "case {case:?}: got {answered:?}"
        );
    }
}

/// RULE: an `ExpectedS3Url` the content's files are not all published under refuses the call,
/// naming the location it does not cover, while one that covers them is served.
#[tokio::test]
async fn an_expected_s3_url_the_files_are_not_published_under_refuses_the_call() {
    let files = [
        ("s3://artifact-cache/expected/infer.tar.gz", None),
        ("s3://artifact-cache/expected/code.tar.gz", None),
    ];
    let emulator = Emulator::new();
    seed(&emulator, HUB, &[("expected-model", document(&files))]);

    // Rows differ along how the stated prefix relates to the locations the document declares:
    // the whole bucket, the exact prefix, one file's own location (which the other is not
    // under), and another bucket entirely.
    let cases: [(&str, &str, Option<&str>); 4] = [
        ("the bucket itself", "s3://artifact-cache/", None),
        ("the files' own prefix", "s3://artifact-cache/expected/", None),
        (
            "one file's own location",
            "s3://artifact-cache/expected/infer.tar.gz",
            Some("s3://artifact-cache/expected/code.tar.gz"),
        ),
        (
            "another bucket entirely",
            "s3://other-cache/",
            Some("s3://artifact-cache/expected/infer.tar.gz"),
        ),
    ];
    for (case, expected_url, outside) in cases {
        let (status, answered) = emulator
            .call(
                "CreateHubContentPresignedUrls",
                &request(
                    "expected-model",
                    json!({ "AccessConfig": { "ExpectedS3Url": expected_url } }),
                ),
            )
            .await;
        match outside {
            None => {
                assert_eq!(status, 200, "case {case:?}: got {answered:?}");
                assert_eq!(
                    configs(&answered).len(),
                    files.len(),
                    "case {case:?}: every declared file is handed out, got {answered:?}"
                );
            }
            Some(location) => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: got {answered:?}"
                );
                assert_eq!(
                    message(&answered),
                    state::hub_content_artifact_outside_expected_url(expected_url, location),
                    "case {case:?}: got {answered:?}"
                );
            }
        }
    }
}

/// RULE: a reference to a model the public catalogue publishes serves the files that
/// catalogue's entry declares, and the reference that was RELEASED serves nothing — the whole
/// flow over the wire, with nothing seeded.
#[tokio::test]
async fn a_reference_serves_the_published_files_until_it_is_released() {
    const PRIVATE_HUB: &str = "reference-hub";
    const MODEL_ID: &str = "huggingface-text2text-flan-t5-base";
    const REFERENCE: &str = "flan-reference";
    const REFERENCE_TYPE: &str = "ModelReference";

    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateHub",
            &json!({ "HubName": PRIVATE_HUB, "HubDescription": "a private hub" }),
        )
        .await;
    emulator
        .ok(
            "CreateHubContentReference",
            &json!({
                "HubName": PRIVATE_HUB,
                "HubContentName": REFERENCE,
                "SageMakerPublicHubContentArn": format!(
                    "arn:aws:sagemaker:{REGION}:aws:hub-content/{}/Model/{MODEL_ID}",
                    state::PUBLIC_HUB_NAME
                ),
            }),
        )
        .await;

    let urls = json!({
        "HubName": PRIVATE_HUB,
        "HubContentType": REFERENCE_TYPE,
        "HubContentName": REFERENCE,
        "AccessConfig": { "AcceptEula": true },
    });
    let answered = emulator.ok("CreateHubContentPresignedUrls", &urls).await;
    let served = reported(&answered);
    assert!(
        !served.is_empty(),
        "case \"a published entry declares the files it publishes\": got {answered:?}"
    );
    // What the reference serves is what the entry it points at DECLARES: the dependencies
    // `DescribeHubContent` reports for the same content, and nothing composed per answer.
    let described = emulator
        .ok(
            "DescribeHubContent",
            &json!({
                "HubName": PRIVATE_HUB,
                "HubContentType": REFERENCE_TYPE,
                "HubContentName": REFERENCE,
            }),
        )
        .await;
    let declared: Vec<String> = described
        .get("HubContentDependencies")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected the declared dependencies in {described:?}"))
        .iter()
        .map(|dependency| str_field(dependency, "DependencyOriginPath"))
        .collect();
    assert_eq!(
        served
            .iter()
            .map(|(url, _)| named_object(url))
            .collect::<Vec<String>>(),
        declared
            .iter()
            .map(|location| format!("/{}", location.trim_start_matches("s3://")))
            .collect::<Vec<String>>(),
        "case \"the files the entry declares\": got {answered:?} against {described:?}"
    );
    for (_url, local_path) in &served {
        assert!(
            local_path.starts_with('/'),
            "case \"every local path is rooted\": got {served:?}"
        );
    }

    // Released: the hub holds the reference no longer, so there is nothing to hand out.
    emulator
        .ok(
            "DeleteHubContentReference",
            &json!({
                "HubName": PRIVATE_HUB,
                "HubContentType": REFERENCE_TYPE,
                "HubContentName": REFERENCE,
            }),
        )
        .await;
    let (status, refused) = emulator.call("CreateHubContentPresignedUrls", &urls).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case \"a released reference\": got {refused:?}"
    );
    assert_eq!(
        message(&refused),
        state::hub_content_not_found(&format!(
            "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/\
             {PRIVATE_HUB}/{REFERENCE_TYPE}/{REFERENCE}"
        )),
        "case \"a released reference\": got {refused:?}"
    );

    // The hub itself is untouched by the refusal, and the account's own ARN namespace is what
    // the reference was held under.
    let hub = emulator
        .ok("DescribeHub", &json!({ "HubName": PRIVATE_HUB }))
        .await;
    assert_eq!(
        str_field(&hub, "HubArn"),
        format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub/{PRIVATE_HUB}"),
        "case \"the hub is still held\": got {hub:?}"
    );
}
