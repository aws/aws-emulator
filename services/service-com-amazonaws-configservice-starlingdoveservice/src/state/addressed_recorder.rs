// SPDX-License-Identifier: CC0-1.0

//! How a request ADDRESSES one configuration recorder — by the ARN Config minted for it,
//! or by the service it is linked to — and how Config refuses a value that addresses none.
//!
//! An operation that takes an `Arn` or a `ConfigurationRecorderArn` names ONE recorder by
//! it, so the value has to BE a configuration recorder ARN before any lookup can say
//! whether this account holds the recorder it names ([`recorder_arn_parts`]): a value that
//! is no such ARN names no recorder anybody could hold, which is a request to correct
//! rather than a recorder Config cannot find. Each surface words that refusal as the
//! service states it — the resource-type association surface about the ARN it was given
//! ([`INVALID_RECORDER_ARN_MESSAGE`]), the recorder describe surface about the recorder id
//! inside it ([`INVALID_RECORDER_ID_MESSAGE`]) — while the well-formedness itself is this
//! one reading, so two surfaces cannot disagree about which values are ARNs.
//!
//! A `ServicePrincipal` names the service a service-linked recorder is linked to, and
//! Config resolves ONE recorder from it; a principal that links no recorder at all
//! ([`super::ComAmazonawsConfigserviceStarlingdoveserviceState::links_a_configuration_recorder`])
//! resolves none, which the model states as a request that is not valid
//! ("You have provided a service principal for service-linked configuration recorder that
//! is not valid", `ValidationException`) and Config words with
//! [`super::UNRECOGNIZED_RECORDER_SERVICE_PRINCIPAL_MESSAGE`].

use super::{
    ComAmazonawsConfigserviceStarlingdoveserviceState, ARN_SERVICE, RECORDER_ARN_RESOURCE_TYPE,
};

/// How Config words `ValidationException` for a `ConfigurationRecorderArn` that is no
/// configuration recorder ARN at all.
///
/// FIXED text, carrying no part of the request: what is wrong is that the value is not an
/// ARN of a configuration recorder, which the caller already holds, so the sentence states
/// the member's subject rather than echoing the value. Recorded on the resource-type
/// association surface, whose member IS the recorder the call acts on.
pub const INVALID_RECORDER_ARN_MESSAGE: &str = "The configuration recorder arn provided is not valid.";

/// How Config words `ValidationException` on the recorder DESCRIBE surface for an `Arn`
/// that is no configuration recorder ARN.
///
/// That surface states the refusal about the recorder ID the ARN carries — the segment
/// that identifies which recorder of the account is meant — rather than about the ARN as a
/// whole, and is FIXED for the same reason as [`INVALID_RECORDER_ARN_MESSAGE`]. Recorded
/// behaviour on that surface.
pub const INVALID_RECORDER_ID_MESSAGE: &str = "The configuration recorder id is not valid.";

/// How Config words `ValidationException` for a recorder read asked about MORE THAN ONE
/// recorder at a time.
///
/// Both recorder reads take a list of names and answer about at most one recorder ("When
/// making a request to this operation, you can only specify one configuration recorder",
/// `smithy_query(query="doc", shape="DescribeConfigurationRecorders")` and the same
/// sentence on the status read), so a request carrying several names is refused before any
/// lookup. FIXED text, carrying no part of the request: neither the member the names
/// arrived in nor how many there were is echoed, because the correction is the same
/// however many the caller sent.
pub const ONE_RECORDER_NAME_ONLY_MESSAGE: &str = "Only one recorder name may be specified.";

/// The longest either identifier segment of a recorder ARN may be: a recorder's NAME is
/// bounded by the model (`smithy_query(query="shape", shape="ConfigurationRecorder")`
/// gives `name` -> `RecorderName`, `@length(1, 256)`), and the id Config assigns sits
/// beside it in the same ARN as the other identifier segment, so neither names a recorder
/// past that bound. The ARN as a whole is bounded by `AmazonResourceName`'s own
/// `@length(1, 1000)`, which the request boundary checks, so a value reaching this reading
/// is already bounded by the model.
const RECORDER_ARN_SEGMENT_MAX_LEN: usize = 256;

/// The Region, the recorder NAME and the recorder ID an ARN names, or `None` when the
/// value is not a well-formed configuration recorder ARN of this service
/// (`arn:<partition>:config:<region>:<account>:configuration-recorder/<name>/<id>`).
///
/// A well-formed ARN of another partition, Region or account parses here and simply names
/// no recorder this store holds — "not found" rather than "not valid" — the way
/// [`super::connector_arn_parts`] draws the same line for a connector.
pub fn recorder_arn_parts(arn: &str) -> Option<(&str, &str, &str)> {
    let mut fields = arn.splitn(6, ':');
    if fields.next()? != "arn" {
        return None;
    }
    let partition = fields.next()?;
    let service = fields.next()?;
    let region = fields.next()?;
    let account = fields.next()?;
    let resource = fields.next()?;
    // A configuration recorder is a regional resource of one account, so its ARN names
    // both.
    if partition.is_empty() || service != ARN_SERVICE || region.is_empty() || account.is_empty() {
        return None;
    }
    let mut segments = resource
        .strip_prefix(RECORDER_ARN_RESOURCE_TYPE)?
        .strip_prefix('/')?
        .split('/');
    let name = segments.next()?;
    let id = segments.next()?;
    // Exactly `<name>/<id>` after the resource type: a resource portion carrying more
    // segments, or fewer, names no recorder.
    if segments.next().is_some() || !is_recorder_name(name) || !is_recorder_id(id) {
        return None;
    }
    Some((region, name, id))
}

/// Whether `arn` is a well-formed configuration recorder ARN ([`recorder_arn_parts`]).
pub fn is_recorder_arn(arn: &str) -> bool {
    recorder_arn_parts(arn).is_some()
}

/// Whether `name` can be the NAME segment of a recorder ARN: a recorder name the model
/// admits (`RecorderName` declares a length and no pattern, so any characters a name may
/// be created with stand), of at most [`RECORDER_ARN_SEGMENT_MAX_LEN`] characters.
fn is_recorder_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= RECORDER_ARN_SEGMENT_MAX_LEN
}

/// Whether `id` can be the ID segment of a recorder ARN: an identifier Config ASSIGNED,
/// which is one unbroken run of the characters an assigned identifier is written with —
/// the ASCII letters and digits of [`super::opaque_id`]'s alphabet, and the hyphen a
/// prefixed id is joined with — of at most [`RECORDER_ARN_SEGMENT_MAX_LEN`] characters.
fn is_recorder_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= RECORDER_ARN_SEGMENT_MAX_LEN
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

impl ComAmazonawsConfigserviceStarlingdoveserviceState {
    /// Whether `service_principal` names a service Config links a configuration recorder
    /// to: one of the services it creates a service-linked recorder for, on its own
    /// ([`super::supports_service_linked_recording`]) or through a connector
    /// ([`super::supports_third_party_service_linked_recording`]), or one a recorder this
    /// account already holds was created for.
    ///
    /// A principal naming none of them names no recorder AT ALL — a value that is no
    /// service principal of Config's is one such value — so an operation asked to resolve a
    /// recorder from it is refused as a request that is not valid, leaving
    /// `NoSuchConfigurationRecorderException` for a principal Config COULD link a recorder
    /// to and this account holds none of.
    ///
    /// One question, asked by every operation that resolves a recorder from a
    /// `ServicePrincipal`: the recorder reads and
    /// `DeleteServiceLinkedConfigurationRecorder` alike, so a value one of them calls no
    /// service principal of Config's cannot be a recorder to another.
    pub fn links_a_configuration_recorder(&self, service_principal: &str) -> bool {
        super::supports_service_linked_recording(service_principal)
            || super::supports_third_party_service_linked_recording(service_principal)
            || self
                .recorders
                .values()
                .any(|recorder| recorder.service_principal.as_deref() == Some(service_principal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ARN parses to the Region, name and id it names, and anything that is no
    /// configuration recorder ARN parses to nothing at all.
    #[test]
    fn a_recorder_arn_parses_to_the_recorder_it_names() {
        // Rows differ along what the ARN carries: an id Config minted here, a prefixed
        // id, a one-character id, a name with the service-linked prefix, another Region
        // and another account — each a well-formed ARN whatever recorder it names.
        for (region, name, id) in [
            ("us-east-1", "default", "vyzjmv9fhzv5rc1g"),
            ("eu-west-1", "default", "cr-abc123"),
            ("us-west-2", "probe", "y"),
            (
                "us-east-1",
                "AWSConfigurationRecorderForObservabilityAdmin",
                "0000000000000000",
            ),
        ] {
            let arn = format!("arn:aws:{ARN_SERVICE}:{region}:210987654321:{RECORDER_ARN_RESOURCE_TYPE}/{name}/{id}");
            assert_eq!(
                recorder_arn_parts(&arn),
                Some((region, name, id)),
                "case {arn:?}: expected the Region, the name and the id it names"
            );
        }

        // The ARN this service MINTS parses, so the reading and the minting agree.
        let minted =
            crate::state::recorder_arn("us-east-1", "default", &crate::state::mint_recorder_id());
        assert!(
            is_recorder_arn(&minted),
            "case {minted:?}: a minted recorder ARN is a well-formed one"
        );

        // Refused rows differ along HOW the value is no recorder ARN: not an ARN at all,
        // too few fields, another service, another resource type, no id segment, an empty
        // id, an empty name, a third segment, an id carrying a character no assigned id
        // carries, an id past the segment bound, a name past it, and an empty Region.
        let long_id = "a".repeat(RECORDER_ARN_SEGMENT_MAX_LEN + 1);
        let long_name = "n".repeat(RECORDER_ARN_SEGMENT_MAX_LEN + 1);
        for value in [
            "default".to_string(),
            "arn:aws:config:us-east-1:000000000000".to_string(),
            "arn:aws:s3:us-east-1:000000000000:configuration-recorder/default/cr-1".to_string(),
            "arn:aws:config:us-east-1:000000000000:connector/azure-tenant".to_string(),
            "arn:aws:config:us-east-1:000000000000:configuration-recorder/default".to_string(),
            "arn:aws:config:us-east-1:000000000000:configuration-recorder/default/".to_string(),
            "arn:aws:config:us-east-1:000000000000:configuration-recorder//cr-1".to_string(),
            "arn:aws:config:us-east-1:000000000000:configuration-recorder/default/cr-1/extra"
                .to_string(),
            "arn:aws:config:us-east-1:000000000000:configuration-recorder/default/cr 1".to_string(),
            format!("arn:aws:config:us-east-1:000000000000:configuration-recorder/default/{long_id}"),
            format!("arn:aws:config:us-east-1:000000000000:configuration-recorder/{long_name}/cr-1"),
            "arn:aws:config::000000000000:configuration-recorder/default/cr-1".to_string(),
            "arn:aws:config:us-east-1::configuration-recorder/default/cr-1".to_string(),
        ] {
            assert_eq!(
                recorder_arn_parts(&value),
                None,
                "case {value:?}: expected no recorder ARN"
            );
        }
    }

    /// A service principal links a recorder when Config creates one for that service or
    /// when this account already holds one created for it, and nothing else does.
    #[test]
    fn a_service_principal_links_a_recorder_or_names_none() {
        let mut store = ComAmazonawsConfigserviceStarlingdoveserviceState::default();

        // Rows differ along which published principal is named: every service Config
        // creates a service-linked recorder for, on its own or through a connector.
        for principal in crate::state::SERVICE_LINKED_PRINCIPALS
            .iter()
            .chain(crate::state::THIRD_PARTY_SERVICE_LINKED_PRINCIPALS.iter())
        {
            assert!(
                store.links_a_configuration_recorder(principal),
                "case {principal:?}: a published service principal links a recorder"
            );
        }

        // Rows differ along HOW the principal names no service Config links a recorder
        // to: another AWS service, a near-miss of a published principal, a value that is
        // no principal at all, and the empty value.
        for principal in [
            "backup.amazonaws.com",
            "telemetry.observabilityadmin.amazonaws.com.example",
            "not-a-principal",
            "",
        ] {
            assert!(
                !store.links_a_configuration_recorder(principal),
                "case {principal:?}: expected no recorder linked to it"
            );
        }

        // A recorder this account holds for a principal links it, whatever the published
        // sets carry.
        let recorder = crate::state::RecorderEntry {
            name: "AWSConfigurationRecorderForBespoke".to_string(),
            service_principal: Some("bespoke.amazonaws.com".to_string()),
            ..Default::default()
        };
        store.recorders.insert(recorder.name.clone(), recorder);
        assert!(
            store.links_a_configuration_recorder("bespoke.amazonaws.com"),
            "a recorder this account holds links the service it was created for"
        );
    }
}
