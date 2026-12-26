// SPDX-License-Identifier: CC0-1.0

//! The BUILT-IN MODULES a running function loads with `require`: the hashing and keyed-hashing
//! helpers of the `crypto` module, and the query-string reader and writer of the
//! `querystring` module.
//!
//! The runtime a CloudFront function runs under provides a small set of built-in modules
//! beside the language, and the form the code loads them by is `require('<name>')` — so
//! `require` is part of the environment a run is prepared with
//! ([`super::function_runtime::run_function`]), beside the console, rather than something the
//! caller's code can supply for itself. A specifier naming no built-in module is refused by
//! name, so nothing is ever looked for on a host path. (The `cloudfront` module the
//! `cloudfront-js-2.0` runtime adds is the one its documentation loads with an `import`
//! statement, and it is served by this crate's own module loader —
//! [`super::function_environment::CLOUDFRONT_MODULE`].)
//!
//! # What the modules are made of
//!
//! The ARITHMETIC is not written here. A digest and a keyed digest are the maintained
//! RustCrypto implementations this crate links ([`digest_hex`], [`keyed_digest_hex`]), and the
//! renderings around them are the maintained hex and base64 codecs
//! ([`text_hex`], [`bytes_hex`], [`encoded_digest`]). They are HOST functions because that is
//! where those implementations are, not because the running code is given any new reach: an
//! algorithm name and bytes go in, text comes out, and nothing in them opens a file, a socket,
//! an environment or a thread. Each is handed to the engine as a global that the module source
//! captures and then DELETES, before any of the caller's code can reach it, so only the
//! closures of `require`'s own modules still hold them — the way the console's writer is
//! handed over. A module is built when the code asks for it and not before, so a run that
//! names none carries nothing of them at all.
//!
//! The query-string module needs no host function at all: its percent-coding is the engine's
//! own `encodeURIComponent`/`decodeURIComponent`.
//!
//! # What bounds them
//!
//! The bytes a digest is computed over are the RUN's own: the code accumulates them inside the
//! engine, so the engine's memory ceiling ([`super::function_runtime`]'s `RUN_MEMORY_BYTES`)
//! caps what can reach a host call, and the run's wall-clock and step budgets are spent while
//! the code assembles them. The host copy of one call's data is proportional to that bounded
//! text and lives only for the call.

use ::rquickjs::function::Func;
use ::rquickjs::{CatchResultExt, Ctx, Value};
use ::base64::Engine as _;
use ::hmac::Mac as _;
use ::sha2::Digest as _;

/// The algorithms the runtime's `crypto` module names for a hash and for a keyed hash — the
/// set its documentation enumerates for `createHash` and `createHmac`.
///
/// A name that is not one of these is answered with nothing by the host calls below, which is
/// what makes the module report the algorithm as unsupported rather than hand back the digest
/// of another one.
pub const DIGEST_ALGORITHMS: &[&str] = &["md5", "sha1", "sha256"];

/// The encodings a digest may be asked for, and the ones text handed to `update` may be
/// written in: the three the runtime's `crypto` module names, over the UTF-8 the engine holds
/// a string as.
pub const DIGEST_ENCODINGS: &[&str] = &["hex", "base64", "base64url"];

/// The encoding `update` reads text under when the call names none, which is how a string is
/// held: a function's code has no byte-buffer type to hand over instead.
pub const DEFAULT_TEXT_ENCODING: &str = "utf8";

/// The hexadecimal digest of the bytes `data_hex` denotes, under `algorithm` — hex in, hex
/// out.
///
/// `None` for an algorithm this runtime does not name, and for data that is no hexadecimal
/// text (which only this module's own JavaScript writes).
#[must_use]
pub fn digest_hex(algorithm: &str, data_hex: &str) -> Option<String> {
    if !DIGEST_ALGORITHMS.contains(&algorithm) {
        return None;
    }
    let bytes = ::hex::decode(data_hex).ok()?;
    Some(match algorithm {
        "md5" => ::hex::encode(::md5::Md5::digest(&bytes)),
        "sha1" => ::hex::encode(::sha1::Sha1::digest(&bytes)),
        "sha256" => ::hex::encode(::sha2::Sha256::digest(&bytes)),
        _ => return None,
    })
}

/// The hexadecimal keyed digest of the bytes `data_hex` denotes, under `algorithm` with the
/// key `key_hex` — hex in, hex out.
///
/// The construction is HMAC as its own crate states it over the same hashes, so a digest
/// computed here is the one any other implementation computes from the same key and bytes.
#[must_use]
pub fn keyed_digest_hex(algorithm: &str, key_hex: &str, data_hex: &str) -> Option<String> {
    if !DIGEST_ALGORITHMS.contains(&algorithm) {
        return None;
    }
    let key = ::hex::decode(key_hex).ok()?;
    let data = ::hex::decode(data_hex).ok()?;
    // `new_from_slice` takes a key of any length, which is what HMAC is defined for; one arm
    // per hash, because the keyed construction is instantiated over the hash's own type.
    macro_rules! keyed {
        ($hash:ty) => {{
            let mut keyed = ::hmac::Hmac::<$hash>::new_from_slice(&key).ok()?;
            keyed.update(&data);
            ::hex::encode(keyed.finalize().into_bytes())
        }};
    }
    Some(match algorithm {
        "md5" => keyed!(::md5::Md5),
        "sha1" => keyed!(::sha1::Sha1),
        "sha256" => keyed!(::sha2::Sha256),
        _ => return None,
    })
}

/// The hexadecimal form of the bytes the text `text` denotes under `encoding`.
///
/// `utf8` is the encoding of the string itself, which is how the engine holds one; the other
/// three read the text AS a rendering of bytes, so a key or a message a function already holds
/// encoded is hashed as those bytes rather than as the characters spelling them. `None` for an
/// encoding this runtime does not name, and for text that is not that encoding's.
#[must_use]
pub fn text_hex(text: &str, encoding: &str) -> Option<String> {
    Some(match encoding {
        DEFAULT_TEXT_ENCODING | "utf-8" => ::hex::encode(text.as_bytes()),
        "hex" => {
            ::hex::decode(text).ok()?;
            text.to_ascii_lowercase()
        }
        "base64" => ::hex::encode(
            ::base64::engine::general_purpose::STANDARD
                .decode(text)
                .ok()?,
        ),
        "base64url" => ::hex::encode(
            ::base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(text)
                .ok()?,
        ),
        _ => return None,
    })
}

/// The hexadecimal form of a byte sequence the code handed over, each element read as the byte
/// it stands for.
///
/// A function's code reaches bytes as the element sequence its own runtime hands it (the key
/// value store's `bytes` read format answers one), so a sequence is rendered here rather than
/// in the module's JavaScript: an element outside a byte is taken modulo the 256 values a byte
/// has, which is what a byte sequence's elements denote.
#[must_use]
pub fn bytes_hex(bytes: &[i64]) -> String {
    ::hex::encode(
        bytes
            .iter()
            .map(|element| u8::try_from(element.rem_euclid(256)).unwrap_or_default())
            .collect::<Vec<u8>>(),
    )
}

/// The digest `hex` written in `encoding`, which is what a `digest(<encoding>)` call answers.
///
/// `None` for an encoding this runtime does not name, which is what makes the module refuse it
/// by name rather than answer another encoding's text.
#[must_use]
pub fn encoded_digest(hex: &str, encoding: &str) -> Option<String> {
    if !DIGEST_ENCODINGS.contains(&encoding) {
        return None;
    }
    let bytes = ::hex::decode(hex).ok()?;
    Some(match encoding {
        "hex" => hex.to_ascii_lowercase(),
        "base64" => ::base64::engine::general_purpose::STANDARD.encode(&bytes),
        "base64url" => ::base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&bytes),
        _ => return None,
    })
}

/// The specifier each built-in module is loaded by, as the runtime's documentation names it.
const CRYPTO_MODULE: &str = "crypto";
const QUERYSTRING_MODULE: &str = "querystring";

/// Install `require`, before any of the caller's code is compiled.
///
/// Only the `require` function itself is prepared here. A module is BUILT when the code asks
/// for it ([`built_module`]) and is remembered for the rest of that run, so a function that
/// loads none pays neither the engine memory nor the work of one it never names — which is also
/// what keeps the bounds a run is held to measuring the caller's own code and nothing else.
pub fn install_builtin_modules(ctx: &Ctx<'_>) -> Result<(), String> {
    let failed = |error: &dyn ::std::fmt::Display| {
        format!("the built-in modules could not be installed: {error}")
    };
    ctx.globals()
        .set(HOST_MODULE_NAME, Func::from(built_module))
        .map_err(|error| failed(&error))?;
    ctx.eval::<Value<'_>, _>(REQUIRE_SOURCE)
        .catch(ctx)
        .map(|_| ())
        .map_err(|caught| failed(&caught))
}

/// The built-in module `name`, or nothing for a specifier naming none — which is what makes
/// `require` refuse that specifier by name.
///
/// The module is this crate's own source, evaluated in the run's engine: no path is opened and
/// no text of the caller's reaches it. The `crypto` module's host computations are set as
/// globals immediately before its source is evaluated, and that source captures and DELETES
/// them, so the running code reaches them only through the module's own closures.
fn built_module<'js>(ctx: Ctx<'js>, name: String) -> ::rquickjs::Result<Option<Value<'js>>> {
    let source = match name.as_str() {
        CRYPTO_MODULE => {
            install_digest_computations(&ctx)?;
            CRYPTO_SOURCE
        }
        QUERYSTRING_MODULE => QUERYSTRING_SOURCE,
        _ => return Ok(None),
    };
    ctx.eval::<Value<'js>, _>(source).map(Some)
}

/// Hand the `crypto` module's host computations to the engine, as the globals
/// [`CRYPTO_SOURCE`] captures and then removes.
fn install_digest_computations(ctx: &Ctx<'_>) -> ::rquickjs::Result<()> {
    let globals = ctx.globals();
    globals.set(HOST_ALGORITHMS_NAME, DIGEST_ALGORITHMS.join(","))?;
    globals.set(
        HOST_TEXT_HEX_NAME,
        Func::from(|text: String, encoding: String| text_hex(&text, &encoding)),
    )?;
    globals.set(
        HOST_BYTES_HEX_NAME,
        Func::from(|bytes: Vec<i64>| bytes_hex(&bytes)),
    )?;
    globals.set(
        HOST_DIGEST_NAME,
        Func::from(|algorithm: String, data: String| digest_hex(&algorithm, &data)),
    )?;
    globals.set(
        HOST_KEYED_DIGEST_NAME,
        Func::from(|algorithm: String, key: String, data: String| {
            keyed_digest_hex(&algorithm, &key, &data)
        }),
    )?;
    globals.set(
        HOST_ENCODE_NAME,
        Func::from(|hex: String, encoding: String| encoded_digest(&hex, &encoding)),
    )
}

/// The global [`built_module`] is handed to the engine as, and which [`REQUIRE_SOURCE`] removes
/// again once `require` holds it.
const HOST_MODULE_NAME: &str = "__cfHostBuiltinModule";

/// The globals the `crypto` module's host computations are handed to the engine as, and which
/// [`CRYPTO_SOURCE`] removes again once that module holds them.
const HOST_ALGORITHMS_NAME: &str = "__cfHostDigestAlgorithms";
const HOST_TEXT_HEX_NAME: &str = "__cfHostTextHex";
const HOST_BYTES_HEX_NAME: &str = "__cfHostBytesHex";
const HOST_DIGEST_NAME: &str = "__cfHostDigest";
const HOST_KEYED_DIGEST_NAME: &str = "__cfHostKeyedDigest";
const HOST_ENCODE_NAME: &str = "__cfHostEncodeDigest";

/// `require` itself: the one function a function's code loads a built-in module by.
///
/// It asks the host for the module the specifier names, and REMEMBERS what it was handed, so a
/// module loaded twice in one run is the same object both times — as a module system's own
/// cache makes it. A specifier naming no built-in module is refused with that specifier in the
/// message, so nothing is resolved anywhere else.
const REQUIRE_SOURCE: &str = r#"
(function () {
    var build = globalThis.__cfHostBuiltinModule;
    delete globalThis.__cfHostBuiltinModule;
    var loaded = {};
    globalThis.require = function (named) {
        var name = String(named);
        if (Object.prototype.hasOwnProperty.call(loaded, name)) { return loaded[name]; }
        var module = build(name);
        if (module === undefined) {
            var error = new Error("Cannot find module '" + name + "'");
            error.code = "MODULE_NOT_FOUND";
            throw error;
        }
        loaded[name] = module;
        return module;
    };
})()
"#;

/// The `crypto` module: the hash and keyed-hash objects the runtime documents —
/// `createHash(algorithm)`, `createHmac(algorithm, key)`, each object's `update(data)` and its
/// `digest(encoding)` — over the host computations [`install_digest_computations`] hands over,
/// which this source captures and then deletes.
///
/// The bytes one object was handed are held as the hexadecimal text of them, which is the form
/// the host computations take and answer, so what crosses the boundary is one rendering of the
/// same bytes in both directions.
const CRYPTO_SOURCE: &str = r#"
(function () {
    var algorithms = String(globalThis.__cfHostDigestAlgorithms).split(",");
    var textHex = globalThis.__cfHostTextHex;
    var bytesHex = globalThis.__cfHostBytesHex;
    var hostDigest = globalThis.__cfHostDigest;
    var hostKeyedDigest = globalThis.__cfHostKeyedDigest;
    var hostEncode = globalThis.__cfHostEncodeDigest;
    delete globalThis.__cfHostDigestAlgorithms;
    delete globalThis.__cfHostTextHex;
    delete globalThis.__cfHostBytesHex;
    delete globalThis.__cfHostDigest;
    delete globalThis.__cfHostKeyedDigest;
    delete globalThis.__cfHostEncodeDigest;

    // The algorithm named, as this runtime spells it. A name it does not provide is refused
    // here, where the hash object is created, rather than when a digest is asked for.
    var algorithmOf = function (named) {
        var wanted = String(named).toLowerCase();
        for (var index = 0; index < algorithms.length; index += 1) {
            if (algorithms[index] === wanted) { return algorithms[index]; }
        }
        throw new Error("Digest method not supported");
    };

    // The bytes one `update` hands over: a string under the encoding the call names, or the
    // element sequence of a byte buffer the runtime handed the code.
    var hexOf = function (data, encoding) {
        if (typeof data === "string") {
            var named = encoding === undefined || encoding === null ? "utf8" : String(encoding);
            var hex = textHex(data, named);
            if (hex === undefined) {
                throw new TypeError("Unknown encoding: " + named);
            }
            return hex;
        }
        if (data !== null && data !== undefined && typeof data.length === "number") {
            return bytesHex(Array.prototype.slice.call(data));
        }
        throw new TypeError(
            "The data argument must be of type string or a sequence of bytes"
        );
    };

    var encodedDigest = function (hex, encoding) {
        // A function's code has no byte-buffer type to be handed a raw digest in, so a call
        // that names no encoding is answered the hexadecimal one.
        var named = encoding === undefined || encoding === null ? "hex" : String(encoding);
        var written = hostEncode(hex, named);
        if (written === undefined) {
            throw new TypeError("Unknown encoding: " + named);
        }
        return written;
    };

    var Hash = function (algorithm) {
        this.algorithm = algorithmOf(algorithm);
        this.parts = "";
        this.done = false;
    };
    Hash.prototype.update = function (data, encoding) {
        if (this.done) { throw new Error("Digest already called"); }
        this.parts += hexOf(data, encoding);
        return this;
    };
    Hash.prototype.digest = function (encoding) {
        if (this.done) { throw new Error("Digest already called"); }
        this.done = true;
        var computed = hostDigest(this.algorithm, this.parts);
        if (computed === undefined) { throw new Error("Digest method not supported"); }
        return encodedDigest(computed, encoding);
    };

    var Hmac = function (algorithm, key) {
        this.algorithm = algorithmOf(algorithm);
        this.key = hexOf(key, undefined);
        this.parts = "";
        this.done = false;
    };
    Hmac.prototype.update = function (data, encoding) {
        if (this.done) { throw new Error("Digest already called"); }
        this.parts += hexOf(data, encoding);
        return this;
    };
    Hmac.prototype.digest = function (encoding) {
        if (this.done) { throw new Error("Digest already called"); }
        this.done = true;
        var computed = hostKeyedDigest(this.algorithm, this.key, this.parts);
        if (computed === undefined) { throw new Error("Digest method not supported"); }
        return encodedDigest(computed, encoding);
    };

    return {
        createHash: function (algorithm) { return new Hash(algorithm); },
        createHmac: function (algorithm, key) { return new Hmac(algorithm, key); },
    };
})()
"#;

/// The `querystring` module: the reader and the writer of a URL query string, and the coding
/// each field is written in.
///
/// It needs no host computation: the percent-coding is the engine's own
/// `encodeURIComponent`/`decodeURIComponent`, and the `+` that stands for a space in a query
/// string is the one thing read around it.
const QUERYSTRING_SOURCE: &str = r#"
(function () {
    // Text that is no valid escape sequence is kept as it was written rather than failing the
    // read, because a query string is whatever arrived on the wire.
    var unescaped = function (text) {
        try {
            return decodeURIComponent(String(text).replace(/\+/g, " "));
        } catch (error) {
            return String(text);
        }
    };
    var escaped = function (text) { return encodeURIComponent(String(text)); };
    return {
        escape: escaped,
        unescape: unescaped,
        parse: function (text, separator, assignment) {
            var sep = separator === undefined ? "&" : String(separator);
            var eq = assignment === undefined ? "=" : String(assignment);
            var parsed = {};
            if (text === undefined || text === null || String(text) === "") { return parsed; }
            var fields = String(text).split(sep);
            for (var index = 0; index < fields.length; index += 1) {
                var field = fields[index];
                if (field === "") { continue; }
                var at = field.indexOf(eq);
                var name = at < 0 ? field : field.slice(0, at);
                var value = at < 0 ? "" : field.slice(at + eq.length);
                name = unescaped(name);
                value = unescaped(value);
                if (!Object.prototype.hasOwnProperty.call(parsed, name)) {
                    parsed[name] = value;
                } else if (Array.isArray(parsed[name])) {
                    parsed[name].push(value);
                } else {
                    parsed[name] = [parsed[name], value];
                }
            }
            return parsed;
        },
        stringify: function (held, separator, assignment) {
            var sep = separator === undefined ? "&" : String(separator);
            var eq = assignment === undefined ? "=" : String(assignment);
            if (held === null || typeof held !== "object") { return ""; }
            var fields = [];
            var names = Object.keys(held);
            for (var index = 0; index < names.length; index += 1) {
                var name = names[index];
                var value = held[name];
                if (Array.isArray(value)) {
                    for (var item = 0; item < value.length; item += 1) {
                        fields.push(escaped(name) + eq + escaped(value[item]));
                    }
                } else if (typeof value === "function" || value === undefined) {
                    fields.push(escaped(name) + eq);
                } else {
                    fields.push(escaped(name) + eq + escaped(value));
                }
            }
            return fields.join(sep);
        },
    };
})()
"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// The digests of `abc` published for each algorithm this runtime names (FIPS 180-4's own
    /// one-block message example for SHA-1 and SHA-256, RFC 1321 section A.5's test suite for
    /// MD5), so the host computation is held to a value from outside this crate.
    #[test]
    fn each_named_algorithm_computes_its_published_digest() {
        let message = ::hex::encode(b"abc");
        let rows: [(&str, &str); 3] = [
            ("md5", "900150983cd24fb0d6963f7d28e17f72"),
            ("sha1", "a9993e364706816aba3e25717850c26c9cd0d89d"),
            (
                "sha256",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
        ];
        for (algorithm, expected) in rows {
            let computed = digest_hex(algorithm, &message);
            assert_eq!(
                computed.as_deref(),
                Some(expected),
                "case {algorithm:?}: expected the published digest {expected:?}, got \
                 {computed:?}"
            );
        }
    }

    /// The keyed digests published for the first test case of RFC 2202 (HMAC-MD5 over a key of
    /// sixteen `0x0b` bytes, HMAC-SHA-1 over one of twenty) and of RFC 4231 (HMAC-SHA-256 over
    /// twenty), each over the data `Hi There`.
    #[test]
    fn each_named_algorithm_computes_its_published_keyed_digest() {
        let data = ::hex::encode(b"Hi There");
        let rows: [(&str, usize, &str); 3] = [
            ("md5", 16, "9294727a3638bb1c13f48ef8158bfc9d"),
            ("sha1", 20, "b617318655057264e28bc0b6fb378c8ef146be00"),
            (
                "sha256",
                20,
                "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
            ),
        ];
        for (algorithm, key_bytes, expected) in rows {
            let key = "0b".repeat(key_bytes);
            let computed = keyed_digest_hex(algorithm, &key, &data);
            assert_eq!(
                computed.as_deref(),
                Some(expected),
                "case {algorithm:?}: expected the published keyed digest {expected:?}, got \
                 {computed:?}"
            );
        }
    }

    /// An algorithm this runtime does not name is answered with nothing rather than with
    /// another algorithm's digest, on both the hash and the keyed-hash computation.
    #[test]
    fn an_algorithm_the_runtime_does_not_name_is_computed_by_nothing() {
        for algorithm in ["sha512", "sha384", "MD5", "rot13", ""] {
            assert!(
                digest_hex(algorithm, "").is_none(),
                "case {algorithm:?}: expected no digest, got {:?}",
                digest_hex(algorithm, "")
            );
            assert!(
                keyed_digest_hex(algorithm, "", "").is_none(),
                "case {algorithm:?}: expected no keyed digest, got {:?}",
                keyed_digest_hex(algorithm, "", "")
            );
        }
    }

    /// Each encoding the runtime names writes the same digest its own way, and an encoding it
    /// does not name is written by nothing.
    #[test]
    fn a_digest_is_written_in_each_encoding_the_runtime_names() {
        // The SHA-256 of the empty message, whose base64 forms are that digest's 32 bytes.
        let hex = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let rows: [(&str, &str); 3] = [
            ("hex", hex),
            (
                "base64",
                "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=",
            ),
            ("base64url", "47DEQpj8HBSa-_TImW-5JCeuQeRkm5NMpJWZG3hSuFU"),
        ];
        for (encoding, expected) in rows {
            let written = encoded_digest(hex, encoding);
            assert_eq!(
                written.as_deref(),
                Some(expected),
                "case {encoding:?}: expected {expected:?}, got {written:?}"
            );
        }
        for encoding in ["utf8", "latin1", "HEX", ""] {
            assert!(
                encoded_digest(hex, encoding).is_none(),
                "case {encoding:?}: expected no digest text, got {:?}",
                encoded_digest(hex, encoding)
            );
        }
    }

    /// Text handed to an update denotes the bytes its encoding says it does, so the same bytes
    /// written four ways are hashed as one message.
    #[test]
    fn text_denotes_the_bytes_of_the_encoding_it_is_written_in() {
        let rows: [(&str, &str, &str); 5] = [
            ("utf8", "abc", "616263"),
            ("utf-8", "abc", "616263"),
            ("hex", "616263", "616263"),
            ("base64", "YWJj", "616263"),
            ("base64url", "YWJj", "616263"),
        ];
        for (encoding, text, expected) in rows {
            let hex = text_hex(text, encoding);
            assert_eq!(
                hex.as_deref(),
                Some(expected),
                "case ({encoding:?}, {text:?}): expected {expected:?}, got {hex:?}"
            );
        }
        // A string outside ASCII is its own UTF-8, and text that is no rendering of bytes
        // under the encoding it names denotes none.
        assert_eq!(
            text_hex("é", "utf8").as_deref(),
            Some("c3a9"),
            "expected the string's own UTF-8"
        );
        for (encoding, text) in [("hex", "xyz"), ("base64", "*"), ("ucs2", "abc")] {
            assert!(
                text_hex(text, encoding).is_none(),
                "case ({encoding:?}, {text:?}): expected no bytes, got {:?}",
                text_hex(text, encoding)
            );
        }
    }

    /// A byte sequence the code hands over is rendered element by element, each taken as the
    /// byte it stands for.
    #[test]
    fn a_byte_sequence_is_rendered_element_by_element() {
        let rows: [(&[i64], &str); 4] = [
            (&[], ""),
            (&[0, 15, 16, 255], "000f10ff"),
            (&[97, 98, 99], "616263"),
            // An element outside a byte is the byte it denotes modulo the 256 a byte has.
            (&[256, 257, -1], "0001ff"),
        ];
        for (bytes, expected) in rows {
            let hex = bytes_hex(bytes);
            assert_eq!(
                hex, expected,
                "case {bytes:?}: expected {expected:?}, got {hex:?}"
            );
        }
    }
}
