// SPDX-License-Identifier: CC0-1.0

//! The encrypted message a custom sender trigger's code travels in: the AWS Encryption SDK
//! message format, written here and read back here.
//!
//! A pool that routes its messages to a custom sender hands the function the code "encrypted
//! with the key that you provided in the `KMSKeyID` parameter" (`LambdaConfigType$KMSKeyID`,
//! this service's model, documents that key as the one "Amazon Cognito uses […] to encrypt
//! codes and temporary passwords"), and the function decrypts it with a client of that same
//! format. So the bytes are not an opaque blob of this emulator's own choosing: they are the
//! published format a decrypting client parses, and this module is the ONE place they are
//! laid out.
//!
//! What is written:
//!
//! * message format VERSION 2, which is the version of every message whose algorithm suite
//!   commits to its data key — the suites a current client accepts by default;
//! * algorithm suite [`ALGORITHM_SUITE_ID`], which is the suite a client of this format
//!   encrypts with unless it is told otherwise: AES-256-GCM content encryption, keys derived
//!   with HKDF-SHA512, a key commitment and an ECDSA P-384 signature over the whole message.
//!   A reader of the published format dispatches on this value, and one written for the
//!   format's own defaults knows this suite and the pre-commitment default beside it, so the
//!   suite a message states is part of what makes it readable at all;
//! * the ENCRYPTION CONTEXT the signature needs: a signed message carries the verifying key
//!   in its context under [`PUBLIC_KEY_CONTEXT_KEY`], as the compressed curve point that
//!   entry holds, and the context is bound into the wrap of the data key, so a reader asks
//!   the key service to unwrap it under the same context;
//! * one encrypted data key, whose provider is [`KEY_PROVIDER_ID`] and whose provider info
//!   is the key the pool configured — that is what tells the reader which key service call
//!   recovers the data key;
//! * framed content, one frame, because a verification code is far shorter than a frame;
//! * the FOOTER that suite asks for: the signature over everything in front of it, length
//!   prefixed.
//!
//! Under this message format version the HEADER's initialization vector is not carried: the
//! header authenticates under an all-zero one ([`header_nonce`]), so the header's
//! authentication is its tag alone. A frame of the body, in contrast, CARRIES its own
//! initialization vector, between the frame's sequence number and its content length, for
//! every message format version and every framed body; the value this writer puts there is
//! the deterministic one this suite derives from the sequence number ([`frame_iv`]), but the
//! field itself is part of the published layout. A message that left it out would not be the
//! published format at all: a reader of that format takes the twelve bytes after a frame's
//! sequence number as the IV, so a frame short of them makes the content length and every
//! field behind it read as something else and the code unreadable.
//!
//! The two directions are each other's inverse ([`seal`] and [`parse`] + [`Message::open`]),
//! which is what the round-trip tests below pin; nothing else in this crate reads a message.
//! What [`parse`] does NOT do is verify the signature: checking it needs the curve point the
//! context carries in its uncompressed form, which is the recovering a CLIENT of the format
//! does, and the message is read here only to check what was written.

use std::collections::BTreeMap;

use ::base64::Engine as _;
use ::ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ::ring::hkdf::{Salt, HKDF_SHA512};
use ::ring::signature::{EcdsaKeyPair, KeyPair as _, ECDSA_P384_SHA384_ASN1_SIGNING};

/// The message format this module writes: the version every committing algorithm suite's
/// message carries.
const MESSAGE_FORMAT_VERSION: u8 = 0x02;

/// The algorithm suite every message written here uses, which is the one a client of this
/// format encrypts with by default: AES-256-GCM with keys derived by HKDF-SHA512, a key
/// commitment and an ECDSA P-384 signature.
pub const ALGORITHM_SUITE_ID: u16 = 0x0578;

/// The encryption-context entry a SIGNED message carries the verifying key in: the public
/// key of the pair the signature was made with, as a compressed curve point.
pub const PUBLIC_KEY_CONTEXT_KEY: &str = "aws-crypto-public-key";

/// The key provider of an encrypted data key the key service holds the wrapping key for.
pub const KEY_PROVIDER_ID: &str = "aws-kms";

/// The content type of a message whose body is carried in frames.
const CONTENT_TYPE_FRAMED: u8 = 0x02;

/// The length of the data key the content key is derived from, which is the key length of
/// [`ALGORITHM_SUITE_ID`].
pub const DATA_KEY_LENGTH: usize = 32;

/// The length of a message id, of a commitment value and of a derived key under this suite.
pub const MESSAGE_ID_LENGTH: usize = 32;

/// The length of an AES-GCM authentication tag.
const TAG_LENGTH: usize = 16;

/// The frame length a written message declares. One frame holds the whole code.
const FRAME_LENGTH: u32 = 4096;

/// The label that separates the content key from the commitment value derived from the same
/// pseudo-random key.
const DERIVE_KEY_LABEL: &[u8] = b"DERIVEKEY";

/// The label of the commitment value, which a reader recomputes to check that the data key
/// it recovered is the one the writer used.
const COMMIT_KEY_LABEL: &[u8] = b"COMMITKEY";

/// The additional data that binds a frame to its place in the message: the last frame of a
/// framed body says so.
const FINAL_FRAME_LABEL: &[u8] = b"AWSKMSEncryptionClient Final Frame";

/// The marker that precedes the sequence number of a framed body's last frame.
const FINAL_FRAME_MARKER: u32 = 0xFFFF_FFFF;

/// The sequence number of the first frame, which is the only frame a code needs.
const FIRST_FRAME: u32 = 1;

/// Why a message could not be written or read.
///
/// It carries the sentence the caller reports, because what a failure here leaves an
/// operation to answer is the operation's own to decide.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageFault(String);

impl MessageFault {
    /// What went wrong, as a sentence.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl ::std::fmt::Display for MessageFault {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// The output length one HKDF expansion asks for.
struct Length(usize);

impl ::ring::hkdf::KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

/// The content key and the commitment value `data_key` derives for `message_id`.
///
/// Both come from ONE extraction, salted by the message id, so a different message with the
/// same data key encrypts under a different content key; the labels are what keep the two
/// expansions apart, and the suite id in the content key's label is what keeps a key derived
/// for this suite from being usable under another.
fn derived_keys(
    message_id: &[u8],
    data_key: &[u8],
) -> Result<([u8; DATA_KEY_LENGTH], [u8; MESSAGE_ID_LENGTH]), MessageFault> {
    if data_key.len() != DATA_KEY_LENGTH {
        return Err(MessageFault(format!(
            "a data key of {DATA_KEY_LENGTH} bytes is required, got {}",
            data_key.len()
        )));
    }
    let extracted = Salt::new(HKDF_SHA512, message_id).extract(data_key);
    let suite = ALGORITHM_SUITE_ID.to_be_bytes();
    let mut content_key = [0_u8; DATA_KEY_LENGTH];
    extracted
        .expand(&[&suite[..], DERIVE_KEY_LABEL], Length(DATA_KEY_LENGTH))
        .and_then(|derived| derived.fill(&mut content_key))
        .map_err(|_| MessageFault("the content key could not be derived".to_string()))?;
    let mut commitment = [0_u8; MESSAGE_ID_LENGTH];
    extracted
        .expand(&[COMMIT_KEY_LABEL], Length(MESSAGE_ID_LENGTH))
        .and_then(|derived| derived.fill(&mut commitment))
        .map_err(|_| MessageFault("the key commitment could not be derived".to_string()))?;
    Ok((content_key, commitment))
}

/// An AES-256-GCM key over `key`.
fn content_cipher(key: &[u8]) -> Result<LessSafeKey, MessageFault> {
    UnboundKey::new(&AES_256_GCM, key)
        .map(LessSafeKey::new)
        .map_err(|_| MessageFault("the content key could not be used".to_string()))
}

/// The initialization vector of the frame numbered `sequence`: the sequence number itself,
/// as a big-endian integer of the IV's own width, so no two frames of one message share one.
///
/// A committing suite derives it this way rather than drawing it, which is what lets a writer
/// compute it; it travels in the frame all the same, because the reader of this format takes
/// it from the bytes it reads rather than from the suite ([`seal`], [`parse`]).
fn frame_iv(sequence: u32) -> [u8; NONCE_LEN] {
    let mut iv = [0_u8; NONCE_LEN];
    iv[NONCE_LEN - 8..].copy_from_slice(&u64::from(sequence).to_be_bytes());
    iv
}

/// The initialization vector of the frame numbered `sequence`, as a nonce.
fn frame_nonce(sequence: u32) -> Nonce {
    Nonce::assume_unique_for_key(frame_iv(sequence))
}

/// The initialization vector the header's own authentication uses, which is fixed because a
/// message has exactly one header.
fn header_nonce() -> Nonce {
    Nonce::assume_unique_for_key([0_u8; NONCE_LEN])
}

/// The additional data that binds the one frame of `message_id` to its content length.
fn frame_aad(message_id: &[u8], sequence: u32, content_length: usize) -> Vec<u8> {
    let mut aad = Vec::with_capacity(message_id.len() + FINAL_FRAME_LABEL.len() + 12);
    aad.extend_from_slice(message_id);
    aad.extend_from_slice(FINAL_FRAME_LABEL);
    aad.extend_from_slice(&sequence.to_be_bytes());
    aad.extend_from_slice(&(content_length as u64).to_be_bytes());
    aad
}

/// The key pair ONE message is signed with, and the verifying key a reader recovers the
/// signature with.
///
/// The suite this module writes signs every message it writes, and a signed message carries
/// its verifying key in the encryption context ([`PUBLIC_KEY_CONTEXT_KEY`]) rather than
/// beside it — so the pair is minted before anything is encrypted: its public half goes in
/// the context, the context is bound into the wrap of the data key, and the private half
/// signs the message once it is laid out. A pair per message, which is what a client of the
/// format mints.
pub struct Signer {
    /// The pair itself, whose private half signs the message.
    key_pair: EcdsaKeyPair,
    /// The verifying key as the context entry states it, encoded once: the compressed curve
    /// point, base64. Held rather than re-derived so the context the wrap of the data key is
    /// bound to and the context the header carries are the same bytes by construction.
    public_key: String,
}

impl ::std::fmt::Debug for Signer {
    /// No key material: only that there is a pair, and the verifying key that travels in the
    /// clear anyway.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("Signer")
            .field("public_key", &self.public_key())
            .finish_non_exhaustive()
    }
}

impl Signer {
    /// A fresh pair for one message.
    pub fn new() -> Result<Self, MessageFault> {
        let random = ::ring::rand::SystemRandom::new();
        let document = EcdsaKeyPair::generate_pkcs8(&ECDSA_P384_SHA384_ASN1_SIGNING, &random)
            .map_err(|_| MessageFault("a signing key could not be minted".to_string()))?;
        let key_pair = EcdsaKeyPair::from_pkcs8(
            &ECDSA_P384_SHA384_ASN1_SIGNING,
            document.as_ref(),
            &random,
        )
        .map_err(|_| MessageFault("the minted signing key could not be used".to_string()))?;
        let compressed_public_key = compressed(key_pair.public_key().as_ref())?;
        Ok(Self {
            key_pair,
            public_key: ::base64::engine::general_purpose::STANDARD.encode(compressed_public_key),
        })
    }

    /// The verifying key as the context entry states it: the compressed curve point, base64.
    #[must_use]
    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    /// That same key as the curve point a VERIFIER takes, which is the uncompressed form every
    /// signature check of this format's suite is performed with.
    #[must_use]
    pub fn uncompressed_public_key(&self) -> Vec<u8> {
        self.key_pair.public_key().as_ref().to_vec()
    }

    /// The encryption context a message signed by this pair carries, which is also the
    /// context the wrap of its data key is bound to.
    #[must_use]
    pub fn encryption_context(&self) -> BTreeMap<String, String> {
        BTreeMap::from([(
            PUBLIC_KEY_CONTEXT_KEY.to_string(),
            self.public_key.clone(),
        )])
    }

    /// The signature over `message`, as the footer carries it.
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, MessageFault> {
        let random = ::ring::rand::SystemRandom::new();
        self.key_pair
            .sign(&random, message)
            .map(|signature| signature.as_ref().to_vec())
            .map_err(|_| MessageFault("the message could not be signed".to_string()))
    }
}

/// `point`, an uncompressed curve point, as the COMPRESSED point the context entry carries:
/// the parity of its `y` coordinate and then `x`, which is how every client of this format
/// publishes a verifying key.
fn compressed(point: &[u8]) -> Result<Vec<u8>, MessageFault> {
    let coordinate = point.len().saturating_sub(1) / 2;
    let (x, y) = match point.split_first() {
        Some((0x04, rest)) if coordinate > 0 && rest.len() == coordinate * 2 => {
            rest.split_at(coordinate)
        }
        _ => {
            return Err(MessageFault(
                "the signing key's public half is no uncompressed curve point".to_string(),
            ))
        }
    };
    let parity = y.last().copied().unwrap_or_default() & 1;
    let mut compressed = Vec::with_capacity(1 + x.len());
    compressed.push(if parity == 0 { 0x02 } else { 0x03 });
    compressed.extend_from_slice(x);
    Ok(compressed)
}

/// The encryption context as the header carries it: the number of entries, then each entry's
/// key and value, both length prefixed, in the order the format states (by key).
fn encoded_context(context: &BTreeMap<String, String>) -> Result<Vec<u8>, MessageFault> {
    if context.is_empty() {
        return Ok(Vec::new());
    }
    let count = u16::try_from(context.len())
        .map_err(|_| MessageFault("the encryption context carries too many entries".to_string()))?;
    let mut encoded = count.to_be_bytes().to_vec();
    for (key, value) in context {
        encoded.extend_from_slice(&length_prefixed(key.as_bytes())?);
        encoded.extend_from_slice(&length_prefixed(value.as_bytes())?);
    }
    Ok(encoded)
}

/// A two-byte length prefix and the bytes it measures.
fn length_prefixed(bytes: &[u8]) -> Result<Vec<u8>, MessageFault> {
    let length = u16::try_from(bytes.len())
        .map_err(|_| MessageFault("a message field is longer than its length prefix".to_string()))?;
    let mut field = length.to_be_bytes().to_vec();
    field.extend_from_slice(bytes);
    Ok(field)
}

/// Write the message that carries `plaintext` under `data_key`.
///
/// `encrypted_data_key` is that same data key as the key service wrapped it, and
/// `key_provider_info` names the wrapping key, so a reader knows which key to ask to unwrap
/// it. `message_id` is this message's own, which salts the key derivation and binds every
/// frame to this message; it must be fresh per message, and it is an input so a test can
/// pin the bytes a given message becomes. `signer` is the pair this message is signed with,
/// whose verifying key the encryption context carries — the SAME context the wrap of
/// `encrypted_data_key` was bound to, since a reader unwraps under the context it reads out
/// of the header.
pub fn seal(
    signer: &Signer,
    data_key: &[u8],
    encrypted_data_key: &[u8],
    key_provider_info: &str,
    message_id: &[u8; MESSAGE_ID_LENGTH],
    plaintext: &[u8],
) -> Result<Vec<u8>, MessageFault> {
    if plaintext.len() >= FRAME_LENGTH as usize {
        return Err(MessageFault(format!(
            "a message of {} bytes does not fit one frame",
            plaintext.len()
        )));
    }
    let (content_key, commitment) = derived_keys(message_id, data_key)?;
    let cipher = content_cipher(&content_key)?;

    let mut header = Vec::new();
    header.push(MESSAGE_FORMAT_VERSION);
    header.extend_from_slice(&ALGORITHM_SUITE_ID.to_be_bytes());
    header.extend_from_slice(message_id);
    // The encryption context this message is written under, which a signed message carries
    // its verifying key in: length prefixed, exactly as a reader walks it.
    header.extend_from_slice(&length_prefixed(&encoded_context(
        &signer.encryption_context(),
    )?)?);
    header.extend_from_slice(&1_u16.to_be_bytes());
    header.extend_from_slice(&length_prefixed(KEY_PROVIDER_ID.as_bytes())?);
    header.extend_from_slice(&length_prefixed(key_provider_info.as_bytes())?);
    header.extend_from_slice(&length_prefixed(encrypted_data_key)?);
    header.push(CONTENT_TYPE_FRAMED);
    header.extend_from_slice(&FRAME_LENGTH.to_be_bytes());
    header.extend_from_slice(&commitment);

    // The header is authenticated but not encrypted: every reader needs to read it before
    // it can recover a key, and the tag is what says it was not altered.
    let mut nothing: [u8; 0] = [];
    let header_tag = cipher
        .seal_in_place_separate_tag(header_nonce(), Aad::from(&header), &mut nothing)
        .map_err(|_| MessageFault("the message header could not be authenticated".to_string()))?;

    let mut body = plaintext.to_vec();
    let body_tag = cipher
        .seal_in_place_separate_tag(
            frame_nonce(FIRST_FRAME),
            Aad::from(frame_aad(message_id, FIRST_FRAME, plaintext.len())),
            &mut body,
        )
        .map_err(|_| MessageFault("the message body could not be encrypted".to_string()))?;

    let mut message = header;
    message.extend_from_slice(header_tag.as_ref());
    message.extend_from_slice(&FINAL_FRAME_MARKER.to_be_bytes());
    message.extend_from_slice(&FIRST_FRAME.to_be_bytes());
    // Every frame of a framed body carries the initialization vector its content is encrypted
    // under, right after its sequence number and before the content length a final frame
    // declares.
    message.extend_from_slice(&frame_iv(FIRST_FRAME));
    message.extend_from_slice(
        &u32::try_from(plaintext.len())
            .map_err(|_| MessageFault("the message is too long to frame".to_string()))?
            .to_be_bytes(),
    );
    message.extend_from_slice(&body);
    message.extend_from_slice(body_tag.as_ref());
    // The FOOTER this suite asks for: the signature over everything written so far, which is
    // what a reader holding the context's verifying key checks the message against.
    let signature = signer.sign(&message)?;
    message.extend_from_slice(&length_prefixed(&signature)?);
    Ok(message)
}

/// One written message, read back: what a reader learns before it holds any key, plus the
/// parts [`Message::open`] needs once it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The key provider of the one encrypted data key, which decides who can unwrap it.
    pub key_provider_id: String,
    /// The wrapping key, as the writer named it.
    pub key_provider_info: String,
    /// The data key as the key service wrapped it.
    pub encrypted_data_key: Vec<u8>,
    /// The encryption context the header carries, which is the context the wrap of that data
    /// key is bound to and which holds the signature's verifying key.
    pub encryption_context: BTreeMap<String, String>,
    /// The signature the footer carries, over everything in front of it.
    pub signature: Vec<u8>,
    /// This message's own id, which salts the key derivation.
    message_id: [u8; MESSAGE_ID_LENGTH],
    /// The commitment the header carries, which the recovered data key must reproduce.
    commitment: [u8; MESSAGE_ID_LENGTH],
    /// The header bytes, which the header's tag is over.
    header: Vec<u8>,
    /// The header's authentication tag.
    header_tag: Vec<u8>,
    /// The encrypted content of the one frame, with its tag.
    frame: Vec<u8>,
    /// The content length that frame declares.
    content_length: usize,
    /// The sequence number of that frame.
    sequence: u32,
    /// The initialization vector that frame carries, which its content is encrypted under.
    iv: [u8; NONCE_LEN],
}

/// A cursor over the bytes of a message being read.
struct Reader<'bytes> {
    bytes: &'bytes [u8],
    at: usize,
}

impl<'bytes> Reader<'bytes> {
    fn new(bytes: &'bytes [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'bytes [u8], MessageFault> {
        let end = self.at.checked_add(count).ok_or_else(truncated)?;
        let slice = self.bytes.get(self.at..end).ok_or_else(truncated)?;
        self.at = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, MessageFault> {
        let bytes: [u8; 1] = self.take(1)?.try_into().map_err(|_| truncated())?;
        Ok(u8::from_be_bytes(bytes))
    }

    fn be_u16(&mut self) -> Result<u16, MessageFault> {
        let bytes: [u8; 2] = self.take(2)?.try_into().map_err(|_| truncated())?;
        Ok(u16::from_be_bytes(bytes))
    }

    fn be_u32(&mut self) -> Result<u32, MessageFault> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| truncated())?;
        Ok(u32::from_be_bytes(bytes))
    }

    fn field(&mut self) -> Result<&'bytes [u8], MessageFault> {
        let length = self.be_u16()? as usize;
        self.take(length)
    }

    fn rest(&mut self) -> &'bytes [u8] {
        let rest = &self.bytes[self.at.min(self.bytes.len())..];
        self.at = self.bytes.len();
        rest
    }
}

/// The fault of a message that ends before a field it declares.
fn truncated() -> MessageFault {
    MessageFault("the message ends inside a field it declares".to_string())
}

/// The encryption context `encoded` carries: the number of entries, then each entry's key and
/// value, both length prefixed. A field carrying no bytes at all carries no context.
fn read_context(encoded: &[u8]) -> Result<BTreeMap<String, String>, MessageFault> {
    if encoded.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut reader = Reader::new(encoded);
    let count = reader.be_u16()?;
    let mut context: BTreeMap<String, String> = BTreeMap::new();
    for _ in 0..count {
        let key = String::from_utf8(reader.field()?.to_vec())
            .map_err(|_| MessageFault("an encryption context key is not text".to_string()))?;
        let value = String::from_utf8(reader.field()?.to_vec())
            .map_err(|_| MessageFault("an encryption context value is not text".to_string()))?;
        // The entries travel in the one order the format states, so an entry that does not
        // follow the one before it is no context of this format: reading it as a map would
        // report a context the bytes do not carry, a duplicated key's first value included.
        if context.keys().next_back().is_some_and(|last| *last >= key) {
            return Err(MessageFault(
                "the encryption context's entries are not in the order the format states"
                    .to_string(),
            ));
        }
        context.insert(key, value);
    }
    if !reader.rest().is_empty() {
        return Err(MessageFault(
            "the encryption context carries bytes behind its entries".to_string(),
        ));
    }
    Ok(context)
}

/// Read `bytes` as a message, or report why they are not one.
pub fn parse(bytes: &[u8]) -> Result<Message, MessageFault> {
    let mut reader = Reader::new(bytes);
    let version = reader.byte()?;
    if version != MESSAGE_FORMAT_VERSION {
        return Err(MessageFault(format!(
            "message format version {MESSAGE_FORMAT_VERSION} is required, got {version}"
        )));
    }
    let suite = reader.be_u16()?;
    if suite != ALGORITHM_SUITE_ID {
        return Err(MessageFault(format!(
            "algorithm suite {ALGORITHM_SUITE_ID:#06x} is required, got {suite:#06x}"
        )));
    }
    let mut message_id = [0_u8; MESSAGE_ID_LENGTH];
    message_id.copy_from_slice(reader.take(MESSAGE_ID_LENGTH)?);
    let encryption_context = read_context(reader.field()?)?;
    let keys = reader.be_u16()?;
    if keys != 1 {
        return Err(MessageFault(format!(
            "one encrypted data key is required, got {keys}"
        )));
    }
    let key_provider_id = String::from_utf8(reader.field()?.to_vec())
        .map_err(|_| MessageFault("the key provider is not text".to_string()))?;
    let key_provider_info = String::from_utf8(reader.field()?.to_vec())
        .map_err(|_| MessageFault("the key provider info is not text".to_string()))?;
    let encrypted_data_key = reader.field()?.to_vec();
    let content_type = reader.byte()?;
    if content_type != CONTENT_TYPE_FRAMED {
        return Err(MessageFault(format!(
            "a framed body is required, got content type {content_type}"
        )));
    }
    let frame_length = reader.be_u32()? as usize;
    let mut commitment = [0_u8; MESSAGE_ID_LENGTH];
    commitment.copy_from_slice(reader.take(MESSAGE_ID_LENGTH)?);
    let header = bytes
        .get(..reader.at)
        .ok_or_else(truncated)?
        .to_vec();
    let header_tag = reader.take(TAG_LENGTH)?.to_vec();
    let marker = reader.be_u32()?;
    if marker != FINAL_FRAME_MARKER {
        return Err(MessageFault(
            "the body's one frame must be a final frame".to_string(),
        ));
    }
    let sequence = reader.be_u32()?;
    let iv: [u8; NONCE_LEN] = reader.take(NONCE_LEN)?.try_into().map_err(|_| truncated())?;
    let content_length = reader.be_u32()? as usize;
    // A frame carries at most the content the header's frame length declares, which is what
    // the field is for: a frame claiming more is not a frame of this message.
    if content_length > frame_length {
        return Err(MessageFault(format!(
            "the frame declares {content_length} bytes of content, past the {frame_length} \
             bytes a frame of this message holds"
        )));
    }
    let frame = reader
        .take(
            content_length
                .checked_add(TAG_LENGTH)
                .ok_or_else(truncated)?,
        )?
        .to_vec();
    // The suite this format writes signs its messages, so the footer behind the body is the
    // signature over everything in front of it, and nothing follows it.
    let signature = reader.field()?.to_vec();
    if signature.is_empty() {
        return Err(MessageFault(
            "the message carries no signature for the suite it states".to_string(),
        ));
    }
    if !reader.rest().is_empty() {
        return Err(MessageFault(
            "the message carries bytes behind its signature".to_string(),
        ));
    }
    Ok(Message {
        key_provider_id,
        key_provider_info,
        encrypted_data_key,
        encryption_context,
        signature,
        message_id,
        commitment,
        header,
        header_tag,
        frame,
        content_length,
        sequence,
        iv,
    })
}

impl Message {
    /// The content of this message, under the `data_key` the key service unwrapped.
    ///
    /// Every check the format provides is made: the data key must reproduce the commitment
    /// the header carries, the header must authenticate under the key derived from it, and
    /// the frame must authenticate under its own place in the message. A data key that is
    /// not the one the message was written under fails the first of them.
    pub fn open(&self, data_key: &[u8]) -> Result<Vec<u8>, MessageFault> {
        let (content_key, commitment) = derived_keys(&self.message_id, data_key)?;
        if commitment != self.commitment {
            return Err(MessageFault(
                "the data key is not the one this message commits to".to_string(),
            ));
        }
        let cipher = content_cipher(&content_key)?;
        let mut header_tag = self.header_tag.clone();
        cipher
            .open_in_place(
                header_nonce(),
                Aad::from(&self.header),
                &mut header_tag,
            )
            .map_err(|_| MessageFault("the message header is not authentic".to_string()))?;
        let mut frame = self.frame.clone();
        let content = cipher
            .open_in_place(
                Nonce::assume_unique_for_key(self.iv),
                Aad::from(frame_aad(&self.message_id, self.sequence, self.content_length)),
                &mut frame,
            )
            .map_err(|_| MessageFault("the message body is not authentic".to_string()))?;
        Ok(content.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data key of 32 distinct bytes.
    fn data_key(seed: u8) -> Vec<u8> {
        (0..DATA_KEY_LENGTH)
            .map(|index| seed.wrapping_add(index as u8))
            .collect()
    }

    /// The pair one message of a test is signed with.
    fn signer() -> Signer {
        Signer::new().expect("a signing key is minted")
    }

    /// A message id of 32 distinct bytes.
    fn message_id(seed: u8) -> [u8; MESSAGE_ID_LENGTH] {
        let mut id = [0_u8; MESSAGE_ID_LENGTH];
        for (index, byte) in id.iter_mut().enumerate() {
            *byte = seed.wrapping_mul(3).wrapping_add(index as u8);
        }
        id
    }

    /// RULE: a message written here reads back as what was written, under the data key it
    /// was written with, whatever the content and whoever wrapped the key.
    ///
    /// The rows span what the format generalises over: the content (a six-digit code, an
    /// eight-digit one, one byte, bytes that are not text, the longest content one frame
    /// takes), the wrapped key's bytes and the key the provider info names.
    #[test]
    fn a_written_message_reads_back_as_what_was_written() {
        let longest = vec![b'9'; FRAME_LENGTH as usize - 1];
        let cases: [(&str, &[u8], &str); 5] = [
            ("a six-digit code", b"123456", "arn:aws:kms:us-east-1:000000000000:key/one"),
            ("an eight-digit code", b"87654321", "arn:aws:kms:eu-west-1:000000000000:key/two"),
            ("one byte", b"7", "alias/sender"),
            ("bytes that are not text", &[0, 159, 146, 150], "mrk-0123456789"),
            ("the longest content one frame takes", &longest, "arn:aws:kms:ap-south-1:000000000000:key/three"),
        ];
        for (index, (case, content, key)) in cases.into_iter().enumerate() {
            let key_bytes = data_key(index as u8);
            let wrapped = format!("wrapped-{index}").into_bytes();
            let written = seal(
                &signer(),
                &key_bytes,
                &wrapped,
                key,
                &message_id(index as u8),
                content,
            )
            .unwrap_or_else(|fault| panic!("case {case:?}: a message is written: {fault}"));
            let read = parse(&written)
                .unwrap_or_else(|fault| panic!("case {case:?}: the message parses: {fault}"));
            assert_eq!(
                (read.key_provider_id.as_str(), read.key_provider_info.as_str()),
                (KEY_PROVIDER_ID, key),
                "case {case:?}: expected the provider and the key the writer named, got {read:?}"
            );
            assert_eq!(
                read.encrypted_data_key, wrapped,
                "case {case:?}: expected the wrapped data key, got {:?}",
                read.encrypted_data_key
            );
            let opened = read
                .open(&key_bytes)
                .unwrap_or_else(|fault| panic!("case {case:?}: the message opens: {fault}"));
            assert_eq!(
                opened, content,
                "case {case:?}: expected the content that was written, got {opened:?}"
            );
        }
    }

    /// RULE: the header states the format a reader dispatches on before it holds any key: the
    /// message format version, and the algorithm suite a client of this format encrypts with
    /// unless it is told otherwise.
    #[test]
    fn the_header_states_the_format_and_the_suite() {
        let written = seal(
            &signer(),
            &data_key(5),
            b"wrapped",
            "alias/key",
            &message_id(5),
            b"135790",
        )
        .expect("a message is written");
        assert_eq!(
            written[0], MESSAGE_FORMAT_VERSION,
            "expected the message format version first, got {:?}",
            written.first()
        );
        assert_eq!(
            u16::from_be_bytes([written[1], written[2]]),
            ALGORITHM_SUITE_ID,
            "expected the committing algorithm suite, got {:#06x}",
            u16::from_be_bytes([written[1], written[2]])
        );
    }

    /// RULE: every field of a written message sits where the message format declares it, and a
    /// frame of the body CARRIES its own initialization vector: the twelve bytes a reader
    /// finds after the frame's sequence number are that IV, and the content length follows
    /// them.
    ///
    /// Walked here by an independent reader — offsets computed from the lengths the header
    /// itself declares, not from [`parse`] — so a message with a field this format does not
    /// have, or one short of a field it does, is caught however [`parse`] reads it back. The
    /// rows span what the layout generalises over: how long the content is, how long the
    /// wrapped data key is, and how long the key the provider info names is.
    #[test]
    fn a_written_message_is_laid_out_as_the_format_declares_it() {
        /// The big-endian `u16` at `at`.
        fn be_u16(bytes: &[u8], at: usize) -> u16 {
            u16::from_be_bytes([bytes[at], bytes[at + 1]])
        }
        /// The big-endian `u32` at `at`.
        fn be_u32(bytes: &[u8], at: usize) -> u32 {
            u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        }

        let longest = vec![b'1'; FRAME_LENGTH as usize - 1];
        let rows: [(&str, &[u8], &str, usize); 5] = [
            ("a six-digit code", b"123456", "arn:aws:kms:us-east-1:000000000000:key/a", 64),
            ("an eight-digit code", b"87654321", "arn:aws:kms:eu-west-1:000000000000:key/b", 97),
            ("one byte", b"7", "alias/sender", 1),
            ("bytes that are not text", &[0, 159, 146, 150], "mrk-0123456789", 200),
            ("the longest content one frame takes", &longest, "arn:aws:kms:ap-south-1:000000000000:key/c", 48),
        ];
        for (index, (case, content, key, wrapped_length)) in rows.into_iter().enumerate() {
            let key_bytes = data_key(index as u8);
            let wrapped = vec![0xAB_u8; wrapped_length];
            let signer = signer();
            let written = seal(
                &signer,
                &key_bytes,
                &wrapped,
                key,
                &message_id(index as u8),
                content,
            )
            .unwrap_or_else(|fault| panic!("case {case:?}: a message is written: {fault}"));

            let mut at = 0_usize;
            assert_eq!(
                written[at], MESSAGE_FORMAT_VERSION,
                "case {case:?}: expected the message format version first, got {}",
                written[at]
            );
            at += 1;
            assert_eq!(
                be_u16(&written, at),
                ALGORITHM_SUITE_ID,
                "case {case:?}: expected the committing algorithm suite, got {:#06x}",
                be_u16(&written, at)
            );
            at += 2 + MESSAGE_ID_LENGTH;
            // The encryption context, which a signed message carries its verifying key in: a
            // reader walks past it by the length the field itself declares.
            let context_length = be_u16(&written, at) as usize;
            assert_eq!(
                read_context(&written[at + 2..at + 2 + context_length]).ok(),
                Some(signer.encryption_context()),
                "case {case:?}: expected the encryption context to carry the verifying key"
            );
            at += 2 + context_length;
            assert_eq!(
                be_u16(&written, at),
                1,
                "case {case:?}: expected one encrypted data key, got {}",
                be_u16(&written, at)
            );
            at += 2;
            for (field, length) in [
                ("the key provider", KEY_PROVIDER_ID.len()),
                ("the key provider info", key.len()),
                ("the encrypted data key", wrapped.len()),
            ] {
                assert_eq!(
                    be_u16(&written, at) as usize,
                    length,
                    "case {case:?}: expected {field} to declare {length} bytes, got {}",
                    be_u16(&written, at)
                );
                at += 2 + length;
            }
            assert_eq!(
                written[at], CONTENT_TYPE_FRAMED,
                "case {case:?}: expected a framed body, got content type {}",
                written[at]
            );
            at += 1;
            assert_eq!(
                be_u32(&written, at),
                FRAME_LENGTH,
                "case {case:?}: expected the declared frame length, got {}",
                be_u32(&written, at)
            );
            // The frame length is followed by the algorithm suite data — the key commitment —
            // and then by the header's authentication tag, with no IV between them.
            at += 4 + MESSAGE_ID_LENGTH + TAG_LENGTH;
            assert_eq!(
                be_u32(&written, at),
                FINAL_FRAME_MARKER,
                "case {case:?}: expected the body's one frame to be a final frame, got {:#010x}",
                be_u32(&written, at)
            );
            at += 4;
            assert_eq!(
                be_u32(&written, at),
                FIRST_FRAME,
                "case {case:?}: expected the first frame's sequence number, got {}",
                be_u32(&written, at)
            );
            at += 4;
            // The field after the sequence number is the frame's own initialization vector,
            // and the content length follows it.
            assert_eq!(
                &written[at..at + NONCE_LEN],
                &frame_iv(FIRST_FRAME),
                "case {case:?}: expected the frame to carry its initialization vector after \
                 its sequence number, got {:?}",
                &written[at..at + NONCE_LEN]
            );
            at += NONCE_LEN;
            assert_eq!(
                be_u32(&written, at) as usize,
                content.len(),
                "case {case:?}: expected the content length right after the frame's IV, got {}",
                be_u32(&written, at)
            );
            at += 4;
            // The content and its tag, and then the FOOTER the signing suite asks for: the
            // signature over everything in front of it, length prefixed.
            at += content.len() + TAG_LENGTH;
            let signature_length = be_u16(&written, at) as usize;
            assert!(
                signature_length > 0 && written.len() == at + 2 + signature_length,
                "case {case:?}: expected the message to end after the signature its suite asks \
                 for, got {} bytes with a {signature_length}-byte signature declared",
                written.len()
            );
        }
    }

    /// RULE: a frame's content is recovered under the initialization vector the FRAME
    /// CARRIES, which is what a client of this format reads off the wire — it is handed the
    /// bytes and the data key, and nothing tells it how the writer chose that value.
    ///
    /// Read here by an independent reader that walks the tail of a final frame backwards from
    /// the end of the BODY — the content and its tag, the content length, the IV, the
    /// sequence number — so a frame missing the IV field cannot pass. The rows span what the
    /// layout generalises over: how long the content is and whether it is text at all.
    #[test]
    fn a_frame_opens_under_the_initialization_vector_it_carries() {
        let rows: [(&str, &[u8]); 4] = [
            ("a six-digit code", b"123456"),
            ("an eight-digit code", b"87654321"),
            ("one byte", b"7"),
            ("bytes that are not text", &[0, 159, 146, 150]),
        ];
        for (index, (case, content)) in rows.into_iter().enumerate() {
            let seed = (index as u8).wrapping_add(20);
            let key_bytes = data_key(seed);
            let id = message_id(seed);
            let written = seal(&signer(), &key_bytes, b"wrapped", "alias/key", &id, content)
                .unwrap_or_else(|fault| panic!("case {case:?}: a message is written: {fault}"));

            // Where the BODY ends is where the footer begins, and the footer is the signature
            // with its length in front of it: how long that signature is is the one thing this
            // reader takes from [`parse`], so every offset below is still its own.
            let signature_length = parse(&written)
                .map(|read| read.signature.len())
                .unwrap_or_else(|fault| panic!("case {case:?}: the message parses: {fault}"));
            let body_end = written.len() - signature_length - 2;
            let content_at = body_end - content.len() - TAG_LENGTH;
            let length_at = content_at - 4;
            let iv_at = length_at - NONCE_LEN;
            let sequence_at = iv_at - 4;
            let declared = u32::from_be_bytes(
                written[length_at..content_at]
                    .try_into()
                    .unwrap_or_default(),
            ) as usize;
            assert_eq!(
                declared,
                content.len(),
                "case {case:?}: expected the frame to declare its content length, got {declared}"
            );
            let sequence = u32::from_be_bytes(
                written[sequence_at..iv_at].try_into().unwrap_or_default(),
            );
            let mut iv = [0_u8; NONCE_LEN];
            iv.copy_from_slice(&written[iv_at..length_at]);

            let (content_key, _) = derived_keys(&id, &key_bytes)
                .unwrap_or_else(|fault| panic!("case {case:?}: the content key derives: {fault}"));
            let mut frame = written[content_at..body_end].to_vec();
            let opened = content_cipher(&content_key)
                .and_then(|cipher| {
                    cipher
                        .open_in_place(
                            Nonce::assume_unique_for_key(iv),
                            Aad::from(frame_aad(&id, sequence, declared)),
                            &mut frame,
                        )
                        .map(|opened| opened.to_vec())
                        .map_err(|_| MessageFault("the frame is not authentic".to_string()))
                })
                .unwrap_or_else(|fault| {
                    panic!("case {case:?}: the frame opens under the IV it carries: {fault}")
                });
            assert_eq!(
                opened, content,
                "case {case:?}: expected the content that was written, got {opened:?}"
            );
        }
    }

    /// RULE: the footer is the SIGNATURE this suite asks for — made by the pair whose
    /// verifying key the encryption context carries, over everything in front of it — so a
    /// client of the format checks the message against that key and nothing else.
    ///
    /// Verified here the way such a client verifies: with the curve point a verifier takes,
    /// recomputed from the signer's own key, and with the compressed point the context carries
    /// checked against it coordinate by coordinate. The rows span what the signature
    /// generalises over: the content, and the span the signature covers (the whole message
    /// before the footer, so a message altered anywhere in it no longer verifies).
    #[test]
    fn the_footer_is_the_signature_of_the_key_the_context_carries() {
        let rows: [(&str, &[u8]); 3] = [
            ("a six-digit code", b"123456"),
            ("an eight-digit code", b"87654321"),
            ("bytes that are not text", &[0, 159, 146, 150]),
        ];
        for (index, (case, content)) in rows.into_iter().enumerate() {
            let signer = signer();
            let seed = (index as u8).wrapping_add(40);
            let written = seal(
                &signer,
                &data_key(seed),
                b"wrapped",
                "alias/key",
                &message_id(seed),
                content,
            )
            .unwrap_or_else(|fault| panic!("case {case:?}: a message is written: {fault}"));
            let read = parse(&written)
                .unwrap_or_else(|fault| panic!("case {case:?}: the message parses: {fault}"));

            // The context's entry is the COMPRESSED form of the verifier's own point, composed
            // here from that point's own coordinates rather than through this module's writer:
            // the parity of `y` and then `x`.
            let point = signer.uncompressed_public_key();
            let coordinate = point.len().saturating_sub(1) / 2;
            let mut expected = vec![if point.last().copied().unwrap_or_default() & 1 == 0 {
                0x02
            } else {
                0x03
            }];
            expected.extend_from_slice(&point[1..1 + coordinate]);
            let carried = read
                .encryption_context
                .get(PUBLIC_KEY_CONTEXT_KEY)
                .unwrap_or_else(|| panic!("case {case:?}: the context carries the verifying key"));
            assert_eq!(
                carried.as_str(),
                ::base64::engine::general_purpose::STANDARD
                    .encode(&expected)
                    .as_str(),
                "case {case:?}: expected the context to carry the compressed verifying key"
            );

            let signed = written.len() - read.signature.len() - 2;
            let verifier = ::ring::signature::UnparsedPublicKey::new(
                &::ring::signature::ECDSA_P384_SHA384_ASN1,
                &point,
            );
            verifier
                .verify(&written[..signed], &read.signature)
                .unwrap_or_else(|_| {
                    panic!("case {case:?}: the footer verifies against the context's own key")
                });
            // And it covers the whole message in front of it: a message altered anywhere
            // before the footer no longer verifies under the same signature.
            for altered in [0_usize, 3, signed - 1] {
                let mut bytes = written[..signed].to_vec();
                bytes[altered] ^= 0xFF;
                assert!(
                    verifier.verify(&bytes, &read.signature).is_err(),
                    "case {case:?}: expected byte {altered} to be covered by the signature"
                );
            }
        }
    }

    /// RULE: every key but the one a message was written under is refused, and so is a
    /// message a byte of whose header or body changed — the parts this message format
    /// authenticates with the key derived from its data key. (What the FOOTER's own bytes say
    /// is checked against the verifying key the context carries, which is a client of the
    /// format's reading and not this one's.)
    #[test]
    fn a_message_is_refused_under_any_other_key_or_altered_bytes() {
        let written = seal(
            &signer(),
            &data_key(9),
            b"wrapped",
            "alias/key",
            &message_id(9),
            b"246810",
        )
        .expect("a message is written");
        let read = parse(&written).expect("the message parses");
        for (case, key) in [
            ("another data key", data_key(10)),
            ("a data key of the wrong length", vec![7; 16]),
        ] {
            let opened = read.open(&key);
            assert!(
                opened.is_err(),
                "case {case:?}: expected the message to be refused, got {opened:?}"
            );
        }
        // The last byte the header and the body cover: the footer behind it is the signature
        // and its length prefix.
        let authenticated = written.len() - read.signature.len() - 2 - 1;
        for altered in [0_usize, 1, 40, authenticated] {
            let mut bytes = written.clone();
            bytes[altered] ^= 0xFF;
            let refused = parse(&bytes).and_then(|message| message.open(&data_key(9)));
            assert!(
                refused.is_err(),
                "case \"byte {altered} altered\": expected the message to be refused, got \
                 {refused:?}"
            );
        }
    }

    /// RULE: content that does not fit one frame is not written at all.
    #[test]
    fn content_longer_than_one_frame_is_not_written() {
        let too_long = vec![b'0'; FRAME_LENGTH as usize];
        let written = seal(
            &signer(),
            &data_key(1),
            b"wrapped",
            "alias/key",
            &message_id(1),
            &too_long,
        );
        assert!(
            written.is_err(),
            "expected content of a whole frame to be refused, got {} bytes",
            written.map(|bytes| bytes.len()).unwrap_or_default()
        );
    }

    /// RULE: bytes that are not a message of this format are REPORTED as such — the reader
    /// is total, so no input ends a read any way but with a fault.
    ///
    /// The rows span the ways bytes fail to be a message: nothing at all, a prefix cut at
    /// every field boundary the header declares, a version and a suite this reader does not
    /// write, a message carrying trailing bytes, and bytes far larger than any message.
    #[test]
    fn bytes_that_are_not_a_message_are_reported_rather_than_read() {
        let written = seal(
            &signer(),
            &data_key(3),
            b"wrapped",
            "alias/key",
            &message_id(3),
            b"024680",
        )
        .expect("a message is written");
        let mut cases: Vec<(String, Vec<u8>)> = vec![
            ("no bytes at all".to_string(), Vec::new()),
            ("one byte".to_string(), vec![MESSAGE_FORMAT_VERSION]),
            (
                "another message format version".to_string(),
                [vec![0x01], written[1..].to_vec()].concat(),
            ),
            (
                "another algorithm suite".to_string(),
                [vec![written[0], 0x00, 0x14], written[3..].to_vec()].concat(),
            ),
            (
                "a message with trailing bytes".to_string(),
                [written.clone(), vec![0x00]].concat(),
            ),
            (
                "far more bytes than any message".to_string(),
                vec![0xAB; 1 << 20],
            ),
        ];
        // Every truncation of a message that IS well formed: each one ends inside a field
        // the header declares, and none of them may be read as a message.
        for cut in [1_usize, 2, 3, 20, 35, 40, 60, 90, written.len() - 1] {
            cases.push((format!("truncated at {cut} bytes"), written[..cut].to_vec()));
        }
        for (case, bytes) in cases {
            let read = parse(&bytes).and_then(|message| message.open(&data_key(3)));
            assert!(
                read.is_err(),
                "case {case:?}: expected the bytes to be refused, got {read:?}"
            );
        }
    }
}
