// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the five Amazon IVS low-latency streaming types and what
//! `Fn::GetAtt` reads off it — one concern of [`super`], carried here so that family's rows live
//! together and that file stays inside the line bound this project holds a file to.
//!
//! Each type's `Ref` returns the ARN that service minted (its primary identifier) and
//! `Fn::GetAtt` reads that ARN as `Arn`. The ARNs are that service's own — none of its creates
//! takes one, and each answers the ARN it drew — so the values here are STAND-INS of those
//! forms, which `crate::state::provisioning` re-points at what the create really answered
//! ([`crate::state::provisioner::Provisioner::IvsResource`]). The read-only values the owning
//! service decides — a channel's `IngestEndpoint` and `PlaybackUrl`, a stream key's `Value`, a
//! playback key pair's `Fingerprint` and a recording configuration's `State` — are not computed
//! here: each reaches the resource off that service's own report of it.

use super::*;

/// What `Ref` returns for a resource of one of these types, and what `Fn::GetAtt` reads off it.
///
/// `attributes` is the map the caller is building for the resource, so a row here adds to the
/// one map every row of the table adds to.
pub(super) fn ivs_return_values(
    resource_type: &str,
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let (salt, path, service_assigned): (&str, &str, &[&str]) = match resource_type {
        IVS_CHANNEL => (
            IVS_CHANNEL_ID_SALT,
            IVS_CHANNEL_PATH,
            &["IngestEndpoint", "PlaybackUrl"],
        ),
        IVS_STREAM_KEY => (IVS_STREAM_KEY_ID_SALT, IVS_STREAM_KEY_PATH, &["Value"]),
        IVS_PLAYBACK_KEY_PAIR => (
            IVS_PLAYBACK_KEY_PAIR_ID_SALT,
            IVS_PLAYBACK_KEY_PAIR_PATH,
            &["Fingerprint"],
        ),
        IVS_RECORDING_CONFIGURATION => (
            IVS_RECORDING_CONFIGURATION_ID_SALT,
            IVS_RECORDING_CONFIGURATION_PATH,
            &["State"],
        ),
        // The one remaining arm of the five this branch is reached for.
        _ => (
            IVS_PLAYBACK_RESTRICTION_POLICY_ID_SALT,
            IVS_PLAYBACK_RESTRICTION_POLICY_PATH,
            &[],
        ),
    };
    let resource_id = derived_digits(salt, name, IVS_ID_CHARACTERS, Alphabet::Lower);
    let arn = ::emulator_server::emulator_arn(
        IVS_ARN_NAMESPACE,
        region,
        &format!("{path}/{resource_id}"),
    );
    attributes.insert("Arn".to_string(), arn.clone());
    for attribute in service_assigned {
        attributes.insert(
            (*attribute).to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (arn, attributes)
}
