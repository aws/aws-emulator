// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN MODULES a CloudFront function loads with `require`, end to end over the wire of
//! `TestFunction`.
//!
//! **The rule under test.** The runtime a function runs under provides a set of built-in
//! modules beside the language, loaded by the code with `require('<name>')`: the `crypto`
//! module, whose `createHash`/`createHmac` objects compute a digest and a keyed digest over the
//! bytes handed to `update` and hand it back in the encoding `digest` names, and the
//! `querystring` module, which reads and writes a URL query string. So a function that loads
//! one of them RUNS: `TestFunction` answers 200 with a `TestResult` whose `FunctionOutput`
//! carries the event object the handler returned — digest and all — and whose
//! `FunctionErrorMessage` is the empty string ("if the result of testing the function was an
//! error, this field contains the error message"). A specifier naming no built-in module, and
//! an algorithm the `crypto` module does not name, are each refused by name, which is the run
//! failing.
//!
//! The rows differ along everything the rule generalises over: WHICH algorithm the digest is
//! computed under, whether it is keyed, WHICH encoding it is written in, HOW the bytes reach
//! `update` (one string, two chained strings, text already written in an encoding, a byte
//! sequence), and WHICH runtime the stored configuration names — because the modules are a
//! property of the runtime rather than of any one script.
//!
//! Every expectation is computed HERE, by this test's own implementations of the same
//! published algorithms, so nothing of the crate under test is restated.

use ::base64::Engine as _;
use ::hmac::Mac as _;
use ::sha2::Digest as _;
use ::serde_json::Value as Json;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer};
use crate::function_lifecycle::{create_function, Create};
use crate::function_test_run::{test_function, VIEWER_REQUEST_EVENT};

/// The two values `FunctionRuntime` admits (`smithy_query(query="shape",
/// shape="FunctionRuntime")`), spelled out here so a wrong constant in the crate cannot make
/// these assertions pass.
const RUNTIME_MODULES: &str = "cloudfront-js-2.0";
const RUNTIME_SCRIPT: &str = "cloudfront-js-1.0";

/// The request header every program below hands its computed value back in. A header of the
/// event object, because a function's result IS the event object it returned.
const PROBE_HEADER: &str = "x-probe";

// ---------------------------------------------------------------------------
// The algorithms, computed here
// ---------------------------------------------------------------------------

/// The digest of `data` under `algorithm`, computed by this test's own implementation of the
/// published algorithm.
fn digest(algorithm: &str, data: &[u8]) -> Vec<u8> {
    match algorithm {
        "md5" => ::md5::Md5::digest(data).to_vec(),
        "sha1" => ::sha1::Sha1::digest(data).to_vec(),
        "sha256" => ::sha2::Sha256::digest(data).to_vec(),
        other => panic!("the suite computes no digest under {other:?}"),
    }
}

/// The keyed digest of `data` under `algorithm` with `key`, the HMAC construction over the same
/// hashes.
fn keyed_digest(algorithm: &str, key: &[u8], data: &[u8]) -> Vec<u8> {
    macro_rules! keyed {
        ($hash:ty) => {{
            let mut keyed = ::hmac::Hmac::<$hash>::new_from_slice(key)
                .expect("HMAC takes a key of any length");
            keyed.update(data);
            keyed.finalize().into_bytes().to_vec()
        }};
    }
    match algorithm {
        "md5" => keyed!(::md5::Md5),
        "sha1" => keyed!(::sha1::Sha1),
        "sha256" => keyed!(::sha2::Sha256),
        other => panic!("the suite computes no keyed digest under {other:?}"),
    }
}

/// `bytes` written in `encoding`, which is what the `digest(<encoding>)` call must answer.
fn written(bytes: &[u8], encoding: &str) -> String {
    match encoding {
        "hex" => ::hex::encode(bytes),
        "base64" => ::base64::engine::general_purpose::STANDARD.encode(bytes),
        "base64url" => ::base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes),
        other => panic!("the suite writes no digest in {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The runs under test
// ---------------------------------------------------------------------------

/// One run: the code the function was stored with, the runtime its configuration names, and the
/// value the returned event object must carry in [`PROBE_HEADER`].
struct Row {
    case: String,
    runtime: &'static str,
    code: String,
    probe: String,
}

/// The message `Hi There` and the twenty-byte key of the first keyed-digest test case of RFC
/// 2202 and RFC 4231, so one row of each algorithm is held to a published vector as well as to
/// this suite's own computation.
const PUBLISHED_MESSAGE: &str = "Hi There";
const PUBLISHED_KEY_BYTE: u8 = 0x0b;

/// The handler every row wraps its program in: it loads the module, computes, reports the value
/// in the probe header and returns the request it was handed.
fn program(body: &str) -> String {
    format!(
        "function handler(event) {{\n\
         \x20   var crypto = require('crypto');\n\
         {body}\
         \x20   event.request.headers['{PROBE_HEADER}'] = {{ value: String(probe) }};\n\
         \x20   return event.request;\n\
         }}\n"
    )
}

/// Every row the rule is asserted over.
fn rows() -> Vec<Row> {
    let message = PUBLISHED_MESSAGE.as_bytes();
    let key: Vec<u8> = vec![PUBLISHED_KEY_BYTE; 20];
    let key_text = ::hex::encode(&key);
    let mut rows = Vec::new();

    // Each algorithm the module names, hashed and keyed, under both runtimes: the modules are
    // the runtime family's, so the same program answers the same digest under either value of
    // `FunctionConfig$Runtime`.
    for algorithm in ["md5", "sha1", "sha256"] {
        for runtime in [RUNTIME_MODULES, RUNTIME_SCRIPT] {
            rows.push(Row {
                case: format!("a {algorithm} hash under {runtime}"),
                runtime,
                code: program(&format!(
                    "\x20   var hash = crypto.createHash('{algorithm}');\n\
                     \x20   hash.update('{PUBLISHED_MESSAGE}');\n\
                     \x20   var probe = hash.digest('hex');\n"
                )),
                probe: written(&digest(algorithm, message), "hex"),
            });
            rows.push(Row {
                case: format!("a {algorithm} keyed hash under {runtime}"),
                runtime,
                code: program(&format!(
                    "\x20   var hmac = crypto.createHmac('{algorithm}', '{key_text}');\n\
                     \x20   hmac.update('{PUBLISHED_MESSAGE}');\n\
                     \x20   var probe = hmac.digest('hex');\n"
                )),
                // The program hands the key over as a STRING, so the bytes it is keyed with
                // are that string's own: the hexadecimal characters, not the twenty bytes they
                // spell. The byte-sequence row below is the other half of that pair.
                probe: written(
                    &keyed_digest(algorithm, key_text.as_bytes(), message),
                    "hex",
                ),
            });
        }
    }

    // Each encoding a digest may be written in, over one algorithm: the encoding is a property
    // of how the digest is handed back rather than of which digest it is.
    for encoding in ["hex", "base64", "base64url"] {
        rows.push(Row {
            case: format!("a sha256 hash written in {encoding}"),
            runtime: RUNTIME_MODULES,
            code: program(&format!(
                "\x20   var probe = crypto.createHash('sha256')\n\
                 \x20       .update('{PUBLISHED_MESSAGE}').digest('{encoding}');\n"
            )),
            probe: written(&digest("sha256", message), encoding),
        });
    }

    // A digest asked for with no encoding at all, which this runtime hands back in the
    // hexadecimal one: a function's code has no byte-buffer type to be handed raw bytes in.
    rows.push(Row {
        case: "a sha256 hash asked for with no encoding".to_string(),
        runtime: RUNTIME_MODULES,
        code: program(&format!(
            "\x20   var probe = crypto.createHash('sha256').update('{PUBLISHED_MESSAGE}')\n\
             \x20       .digest();\n"
        )),
        probe: written(&digest("sha256", message), "hex"),
    });

    // The ways the bytes reach `update`: two chained calls, text already written in an
    // encoding, and a byte sequence the runtime hands the code. Each denotes the SAME message,
    // so each must come to the same digest as the single-string row above.
    rows.push(Row {
        case: "a sha256 hash over two chained updates".to_string(),
        runtime: RUNTIME_MODULES,
        code: program(
            "\x20   var hash = crypto.createHash('sha256');\n\
             \x20   var probe = hash.update('Hi ').update('There').digest('hex');\n",
        ),
        probe: written(&digest("sha256", message), "hex"),
    });
    rows.push(Row {
        case: "a sha256 hash over text written in hexadecimal".to_string(),
        runtime: RUNTIME_MODULES,
        code: program(&format!(
            "\x20   var probe = crypto.createHash('sha256')\n\
             \x20       .update('{}', 'hex').digest('hex');\n",
            ::hex::encode(message)
        )),
        probe: written(&digest("sha256", message), "hex"),
    });
    rows.push(Row {
        case: "a sha256 hash over text written in base64".to_string(),
        runtime: RUNTIME_MODULES,
        code: program(&format!(
            "\x20   var probe = crypto.createHash('sha256')\n\
             \x20       .update('{}', 'base64').digest('hex');\n",
            ::base64::engine::general_purpose::STANDARD.encode(message)
        )),
        probe: written(&digest("sha256", message), "hex"),
    });
    rows.push(Row {
        case: "a sha256 hash over a byte sequence".to_string(),
        runtime: RUNTIME_MODULES,
        code: program(&format!(
            "\x20   var bytes = new Uint8Array([{}]);\n\
             \x20   var probe = crypto.createHash('sha256').update(bytes).digest('hex');\n",
            message
                .iter()
                .map(|byte| byte.to_string())
                .collect::<Vec<String>>()
                .join(", ")
        )),
        probe: written(&digest("sha256", message), "hex"),
    });

    // A keyed digest over a key that is itself a byte sequence, which is the other half of the
    // pair: the key is bytes the same way the message is.
    rows.push(Row {
        case: "a sha256 keyed hash over a byte-sequence key".to_string(),
        runtime: RUNTIME_MODULES,
        code: program(&format!(
            "\x20   var key = new Uint8Array([{}]);\n\
             \x20   var probe = crypto.createHmac('sha256', key)\n\
             \x20       .update('{PUBLISHED_MESSAGE}').digest('hex');\n",
            key.iter()
                .map(|byte| byte.to_string())
                .collect::<Vec<String>>()
                .join(", ")
        )),
        probe: written(&keyed_digest("sha256", &key, message), "hex"),
    });

    rows
}

/// The keyed digests published for the first test case of RFC 2202 (HMAC-MD5 over a key of
/// sixteen `0x0b` bytes, HMAC-SHA-1 over one of twenty) and of RFC 4231 (HMAC-SHA-256 over
/// twenty), each over the data `Hi There`.
///
/// Asserted against this suite's OWN computation, so the expectations the rows above carry are
/// held to a value from outside this repository before any of them runs.
#[test]
fn the_suites_own_computation_matches_the_published_vectors() {
    let rows: [(&str, usize, &str); 3] = [
        ("md5", 16, "9294727a3638bb1c13f48ef8158bfc9d"),
        ("sha1", 20, "b617318655057264e28bc0b6fb378c8ef146be00"),
        (
            "sha256",
            20,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
        ),
    ];
    for (algorithm, key_bytes, published) in rows {
        let key: Vec<u8> = vec![PUBLISHED_KEY_BYTE; key_bytes];
        let computed = ::hex::encode(keyed_digest(
            algorithm,
            &key,
            PUBLISHED_MESSAGE.as_bytes(),
        ));
        assert_eq!(
            computed, published,
            "case {algorithm:?}: expected the published keyed digest {published:?}, got \
             {computed:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Calling the service
// ---------------------------------------------------------------------------

/// Create the function `name` with `code` under `runtime`, and answer the version token of its
/// `DEVELOPMENT` stage.
async fn create_under(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    runtime: &'static str,
    code: &str,
) -> String {
    let create = Create {
        case: "a function loading a built-in module",
        name: name.to_string(),
        comment: "loads a built-in module".to_string(),
        runtime,
        code: code.as_bytes().to_vec(),
        associations: Vec::new(),
        tags: Vec::new(),
    };
    let answer = create_function(router, &create.xml()).await;
    assert_eq!(
        answer.status, 201,
        "case {case}: the create of {name} must answer HTTP 201, got {} with {}",
        answer.status, answer.raw
    );
    answer.header("etag").to_string()
}

/// The error message the result reports, which is the empty string for a run that failed at
/// nothing.
fn error_message(case: &str, answer: &Answer) -> String {
    answer
        .root()
        .text_at("FunctionErrorMessage")
        .unwrap_or_else(|| {
            panic!("case {case}: the result carries no FunctionErrorMessage: {}", answer.raw)
        })
        .to_string()
}

/// The event object the result reports, as the document it is.
fn output_document(case: &str, answer: &Answer) -> Json {
    let text = answer
        .root()
        .text_at("FunctionOutput")
        .unwrap_or_else(|| {
            panic!("case {case}: the result carries no FunctionOutput: {}", answer.raw)
        });
    ::serde_json::from_str(text)
        .unwrap_or_else(|error| panic!("case {case}: expected JSON, got {text:?} ({error})"))
}

/// Run `code` under `runtime` and answer what the test reported.
async fn run(case: &str, router: &MultiServiceRouter, name: &str, row: &Row) -> Answer {
    let etag = create_under(case, router, name, row.runtime, &row.code).await;
    let answer = test_function(router, name, None, VIEWER_REQUEST_EVENT.as_bytes(), &etag).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: the test must answer HTTP 200, got {} with {}",
        answer.status, answer.raw
    );
    answer
}

// ---------------------------------------------------------------------------
// The rules
// ---------------------------------------------------------------------------

/// RULE: a function that loads the runtime's `crypto` module with `require` runs, and the digest
/// it computes is the one the published algorithm defines for the bytes it was handed, written
/// in the encoding it asked for.
#[tokio::test]
async fn the_crypto_module_computes_the_digest_the_algorithm_defines() {
    let router = emulator();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case.clone();
        let name = format!("require_crypto_{index}");
        let answer = run(&case, &router, &name, &row).await;

        let message = error_message(&case, &answer);
        assert!(
            message.is_empty(),
            "case {case}: a run that loads a built-in module must report no error, got \
             {message:?}"
        );
        let output = output_document(&case, &answer);
        let probe = output
            .pointer(&format!("/request/headers/{PROBE_HEADER}/value"))
            .and_then(Json::as_str)
            .unwrap_or_else(|| {
                panic!("case {case}: the returned event object carries no probe: {output}")
            });
        assert_eq!(
            probe, row.probe,
            "case {case}: expected the digest {:?}, got {probe:?}",
            row.probe
        );
    }
}

/// RULE: the digest a function signs a request with reaches the result as part of the event
/// object the handler returned — the whole request, with every member it carried and the header
/// the run added.
///
/// The recorded shape of such a run: the handler keys an HMAC with a secret the code holds,
/// signs the request's own URI and reports the digest in a header of the request it returns.
#[tokio::test]
async fn a_signed_request_reaches_the_result_as_the_event_object_it_is() {
    let router = emulator();
    let secret = "a-shared-secret";
    let case = "a request signed with a keyed digest";
    let row = Row {
        case: case.to_string(),
        runtime: RUNTIME_MODULES,
        code: format!(
            "function handler(event) {{\n\
             \x20   var crypto = require('crypto');\n\
             \x20   var request = event.request;\n\
             \x20   var signature = crypto.createHmac('sha256', '{secret}')\n\
             \x20       .update(request.method + ':' + request.uri).digest('hex');\n\
             \x20   request.headers['x-hmac'] = {{ value: signature }};\n\
             \x20   return request;\n\
             }}\n"
        ),
        probe: String::new(),
    };
    let answer = run(case, &router, "require_crypto_signed", &row).await;

    let message = error_message(case, &answer);
    assert!(
        message.is_empty(),
        "case {case}: a run that signs the request must report no error, got {message:?}"
    );
    let output = output_document(case, &answer);
    let expected = ::hex::encode(keyed_digest(
        "sha256",
        secret.as_bytes(),
        b"GET:/old",
    ));
    assert_eq!(
        output
            .pointer("/request/headers/x-hmac/value")
            .and_then(Json::as_str),
        Some(expected.as_str()),
        "case {case}: expected the request to carry the digest {expected:?}, got {output}"
    );
    // The rest of the event object the handler was handed comes back with it: the result is the
    // request it returned, not a document assembled around the digest.
    assert_eq!(
        output
            .pointer("/request/headers/host/value")
            .and_then(Json::as_str),
        Some("example.com"),
        "case {case}: expected the returned request to keep the header it was handed, got \
         {output}"
    );
    assert_eq!(
        output.pointer("/request/uri").and_then(Json::as_str),
        Some("/old"),
        "case {case}: expected the returned request to keep its uri, got {output}"
    );
}

/// RULE: a specifier naming no built-in module is refused BY NAME, and an algorithm the `crypto`
/// module does not name is refused rather than answered with another algorithm's digest — either
/// way the run fails and reports no event object of its own.
#[tokio::test]
async fn a_module_or_an_algorithm_the_runtime_does_not_provide_is_refused_by_name() {
    let router = emulator();
    // Each row: the program, and the text the reported failure must carry. The module rows name
    // specifiers a developer would reach for (a Node core module, a package from the registry);
    // the algorithm rows name digests outside the set the module provides.
    let rows: [(&str, &str, &str); 5] = [
        (
            "a Node core module this runtime does not provide",
            "\x20   var fs = require('fs');\n\x20   var probe = typeof fs;\n",
            "fs",
        ),
        (
            "a registry package this runtime does not provide",
            "\x20   var held = require('crypto-js');\n\x20   var probe = typeof held;\n",
            "crypto-js",
        ),
        (
            "the key value store module, which is loaded with an import rather than require",
            "\x20   var cf = require('cloudfront');\n\x20   var probe = typeof cf;\n",
            "cloudfront",
        ),
        (
            "a hash algorithm the crypto module does not name",
            "\x20   var probe = crypto.createHash('sha512').update('a').digest('hex');\n",
            "not supported",
        ),
        (
            "a keyed hash algorithm the crypto module does not name",
            "\x20   var probe = crypto.createHmac('ripemd160', 'k').update('a').digest('hex');\n",
            "not supported",
        ),
    ];
    for (index, (case, body, fragment)) in rows.into_iter().enumerate() {
        let row = Row {
            case: case.to_string(),
            runtime: RUNTIME_MODULES,
            code: program(body),
            probe: String::new(),
        };
        let name = format!("require_refused_{index}");
        let answer = run(case, &router, &name, &row).await;

        let message = error_message(case, &answer);
        assert!(
            message.contains(fragment),
            "case {case}: expected the reported failure to name {fragment:?}, got {message:?}"
        );
        assert_eq!(
            output_document(case, &answer),
            ::serde_json::json!({}),
            "case {case}: a run that failed produced no event object, got {}",
            answer.raw
        );
    }
}

/// RULE: the `querystring` module reads a query string into the values it carries and writes
/// those values back as one, over the percent-coding and the `+` a query string is written with.
#[tokio::test]
async fn the_querystring_module_reads_and_writes_a_query_string() {
    let router = emulator();
    // Each row: the query string the program parses, the member it reports, and the value that
    // member must carry. The rows differ along what the coding generalises over — a plain pair,
    // a percent-escaped value, a `+` standing for a space, a repeated name, a name with no
    // value — and the last row writes a string rather than reading one.
    let rows: [(&str, &str, &str, &str); 6] = [
        ("a plain pair", "a=1&b=2", "parsed.b", "2"),
        (
            "a percent-escaped value",
            "path=%2Findex.html%3Fx%3D1",
            "parsed.path",
            "/index.html?x=1",
        ),
        ("a plus standing for a space", "q=two+words", "parsed.q", "two words"),
        (
            "a repeated name",
            "tag=a&tag=b&tag=c",
            "parsed.tag.join('|')",
            "a|b|c",
        ),
        ("a name with no value", "flag", "parsed.flag + '.'", "."),
        (
            "a written query string",
            "",
            "querystring.stringify({ q: 'two words', path: '/a b' })",
            "q=two%20words&path=%2Fa%20b",
        ),
    ];
    for (index, (case, query, reported, expected)) in rows.into_iter().enumerate() {
        let code = format!(
            "function handler(event) {{\n\
             \x20   var querystring = require('querystring');\n\
             \x20   var parsed = querystring.parse('{query}');\n\
             \x20   event.request.headers['{PROBE_HEADER}'] = {{ value: String({reported}) }};\n\
             \x20   return event.request;\n\
             }}\n"
        );
        let row = Row {
            case: case.to_string(),
            runtime: RUNTIME_MODULES,
            code,
            probe: expected.to_string(),
        };
        let name = format!("require_querystring_{index}");
        let answer = run(case, &router, &name, &row).await;

        let message = error_message(case, &answer);
        assert!(
            message.is_empty(),
            "case {case}: a run that loads the query-string module must report no error, got \
             {message:?}"
        );
        let output = output_document(case, &answer);
        let probe = output
            .pointer(&format!("/request/headers/{PROBE_HEADER}/value"))
            .and_then(Json::as_str)
            .unwrap_or_else(|| {
                panic!("case {case}: the returned event object carries no probe: {output}")
            });
        assert_eq!(
            probe, expected,
            "case {case}: expected {expected:?}, got {probe:?}"
        );
    }
}
