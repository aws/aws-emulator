// SPDX-License-Identifier: CC0-1.0

//! One entry of the Extension's local cache: the configuration it holds for a triple,
//! the content both reads are computed from, and the revision derived from that content.

use std::collections::{BTreeMap, HashMap};

use sha2::{Digest, Sha256};

use super::flags::{CachedFlag, ResolvedFlag};

/// The media type a rendered feature flag document is served with: it IS a JSON
/// document, so a feature flag profile's `contentType` is not a free choice.
pub const JSON_CONTENT_TYPE: &str = "application/json";

/// How many leading bytes of the content's digest a revision is written from
/// ([`CachedConfiguration::revision_of`]): 64 bits, which the alphabet a revision is written
/// in spells in exactly the eleven characters one carries.
const REVISION_DIGEST_BYTES: usize = 8;

/// The configuration the Extension currently holds for one triple.
#[derive(Debug, Clone)]
pub struct CachedConfiguration {
    /// The media type the deployed configuration declares, reported as `contentType`.
    content_type: String,
    /// The label of the deployed configuration version, when it carries one; reported
    /// as `versionLabel`, which is "present only when the version has a label".
    version_label: Option<String>,
    /// What this profile holds, which is what the served content is made of.
    profile: CachedProfile,
}

/// What a cached configuration profile holds.
///
/// A freeform profile's configuration IS its bytes; a feature flag profile's is its
/// flags, and the bytes a consumer receives are those flags rendered — "For a feature
/// flag profile, the flags rendered as JSON without request context". Keeping the flags
/// rather than a second copy of the document is what makes `GetConfiguration` and
/// `GetFlag` two views of ONE stored profile.
#[derive(Debug, Clone)]
pub enum CachedProfile {
    /// The deployed bytes, served unchanged.
    Freeform(Vec<u8>),
    /// The profile's flags, by flag key. Sorted, so the rendered document's key order
    /// is the flag keys' own and not an insertion order.
    FeatureFlags(BTreeMap<String, CachedFlag>),
}

impl CachedConfiguration {
    /// A freeform configuration: `content` served unchanged as `content_type`.
    pub fn freeform(content_type: impl Into<String>, content: impl Into<Vec<u8>>) -> Self {
        Self {
            content_type: content_type.into(),
            version_label: None,
            profile: CachedProfile::Freeform(content.into()),
        }
    }

    /// A feature flag configuration holding `flags`, served as a JSON document
    /// ([`JSON_CONTENT_TYPE`]).
    ///
    /// Two flags with one key are one flag: the document is keyed by flag key, so the
    /// last of them is what the profile configures for that key.
    pub fn feature_flags(flags: impl IntoIterator<Item = CachedFlag>) -> Self {
        Self {
            content_type: JSON_CONTENT_TYPE.to_string(),
            version_label: None,
            profile: CachedProfile::FeatureFlags(
                flags
                    .into_iter()
                    .map(|flag| (flag.key().to_string(), flag))
                    .collect(),
            ),
        }
    }

    /// Label the deployed version this configuration came from.
    #[must_use]
    pub fn with_version_label(mut self, version_label: impl Into<String>) -> Self {
        self.version_label = Some(version_label.into());
        self
    }

    /// The media type the configuration declares, reported as `contentType`.
    pub fn content_type(&self) -> &str {
        &self.content_type
    }

    /// The version's label, reported as `versionLabel` when it has one.
    pub fn version_label(&self) -> Option<&str> {
        self.version_label.as_deref()
    }

    /// What this profile holds.
    pub fn profile(&self) -> &CachedProfile {
        &self.profile
    }

    /// The content a read serves: a freeform profile's bytes unchanged, and a feature
    /// flag profile's flags rendered as JSON with NO request context — every flag
    /// resolved exactly as `GetFlag` resolves it for a request that sent no context
    /// ([`CachedFlag::resolve`]) and rendered from that resolution
    /// ([`ResolvedFlag::document_entry`], which carries the selected variant's name
    /// beside the flag's own values), so the document and the per-flag answer cannot
    /// disagree.
    ///
    /// Derived on every read rather than stored beside the flags, so the bytes served
    /// always follow the flags the Extension currently holds.
    pub fn content(&self) -> Vec<u8> {
        match &self.profile {
            CachedProfile::Freeform(bytes) => bytes.clone(),
            CachedProfile::FeatureFlags(flags) => {
                let no_context = HashMap::new();
                let document: serde_json::Map<String, serde_json::Value> = flags
                    .iter()
                    .map(|(key, flag)| (key.clone(), flag.resolve(&no_context).document_entry()))
                    .collect();
                // `Value`'s own rendering, which is infallible: a document built from
                // flag keys and attribute values has no key that is not a string and no
                // value that cannot be written, so there is no failure to report here.
                serde_json::Value::Object(document).to_string().into_bytes()
            }
        }
    }

    /// The revision of the content this entry serves: "A value that changes whenever
    /// the served content changes. Compare it with an earlier value to detect a
    /// change."
    ///
    /// It is therefore a function OF that content and not a counter or a per-call value:
    /// repeated reads of an unchanged entry report the same revision, and an entry
    /// re-polled with different content reports a different one without anything having
    /// to be kept in step by hand.
    ///
    /// A caller that already has the served bytes passes them to
    /// [`CachedConfiguration::revision_of`] rather than rendering them twice.
    pub fn revision(&self) -> String {
        Self::revision_of(&self.content())
    }

    /// The revision of `content`; see [`CachedConfiguration::revision`].
    ///
    /// The FORM is the one AWS publishes a revision in: eleven characters of the URL-safe
    /// base64 alphabet (`[A-Za-z0-9_-]`), which is what a client matching the value it reads
    /// back is held to. It is derived from the content alone — the leading 64 bits of its
    /// SHA-256 digest, written in that alphabet without padding, which is exactly eleven
    /// characters — so two reads of the same bytes report one revision and a re-poll that
    /// found other bytes reports another.
    pub fn revision_of(content: &[u8]) -> String {
        use ::base64::Engine as _;

        let digest = Sha256::digest(content);
        let leading = &digest[..REVISION_DIGEST_BYTES];
        ::base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(leading)
    }

    /// Whether this profile is one flags can be READ from at all: a feature flag profile
    /// holds flags, and a freeform profile holds bytes — "Returns one flag of a feature flag
    /// configuration profile" (`smithy_query(query="doc",shape="GetFlag")`), so a flag read
    /// of a profile that is not one cannot be answered under ANY key, however flag-shaped the
    /// content it happens to hold is. That is a different failure from a flag key a flag
    /// profile does not configure, and the two are told apart by this.
    pub fn holds_flags(&self) -> bool {
        matches!(self.profile, CachedProfile::FeatureFlags(_))
    }

    /// The flag `key` of this profile, or `None` when the profile configures no such
    /// flag — which a freeform profile never does, since it configures no flags at all,
    /// however flag-shaped the content it holds happens to be.
    pub fn flag(&self, key: &str) -> Option<&CachedFlag> {
        match &self.profile {
            CachedProfile::Freeform(_) => None,
            CachedProfile::FeatureFlags(flags) => flags.get(key),
        }
    }

    /// What the flag `key` answers for `context`, or `None` when the profile configures
    /// no such flag.
    pub fn resolved_flag(
        &self,
        key: &str,
        context: &HashMap<String, String>,
    ) -> Option<ResolvedFlag> {
        self.flag(key).map(|flag| flag.resolve(context))
    }

    /// Every flag key this profile configures, in key order; empty for a freeform
    /// profile.
    pub fn flag_keys(&self) -> Vec<&str> {
        match &self.profile {
            CachedProfile::Freeform(_) => Vec::new(),
            CachedProfile::FeatureFlags(flags) => flags.keys().map(String::as_str).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a revision is eleven characters of the URL-safe base64 alphabet, and a function of
    /// the served content alone — the same for two entries serving the same bytes, and different
    /// for two serving different bytes.
    ///
    /// The rows differ along what the rule generalises over: the size of the content (none, one
    /// byte, a document, every byte value), its bytes, and a pair of contents one byte apart.
    #[test]
    fn a_revision_is_eleven_characters_of_the_content_it_describes() {
        let contents: Vec<(&str, Vec<u8>)> = vec![
            ("no content at all", Vec::new()),
            ("one byte", b"x".to_vec()),
            ("a JSON document", br#"{"limit":7}"#.to_vec()),
            ("the same document with another value", br#"{"limit":8}"#.to_vec()),
            ("every byte value", (0u8..=255).collect()),
            ("text", "limit = 7\n".as_bytes().to_vec()),
        ];
        let mut revisions: Vec<(&str, String)> = Vec::new();
        for (case, content) in &contents {
            let revision = CachedConfiguration::revision_of(content);
            assert_eq!(
                revision.chars().count(),
                11,
                "case {case:?}: expected eleven characters, got {revision:?}"
            );
            assert!(
                revision
                    .chars()
                    .all(|written| written.is_ascii_alphanumeric() || written == '-' || written == '_'),
                "case {case:?}: expected the URL-safe alphabet, got {revision:?}"
            );
            assert_eq!(
                revision,
                CachedConfiguration::revision_of(content),
                "case {case:?}: expected one revision for one content"
            );
            revisions.push((case, revision));
        }
        for (case, revision) in &revisions {
            for (other, other_revision) in &revisions {
                assert_eq!(
                    revision == other_revision,
                    case == other,
                    "case {case:?} vs {other:?}: a revision describes one content"
                );
            }
        }
    }
}
