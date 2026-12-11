// SPDX-License-Identifier: CC0-1.0

//! The `SdkType` collection: the SERVICE's published catalog of the languages API Gateway
//! can generate a client SDK in for a deployed stage.
//!
//! It is the same collection for every account, no operation of this service creates,
//! updates or deletes an entry of it, and an `SdkType` id is exactly what `GetSdk`'s
//! `sdkType` label names. So the catalog here IS the collection: `GetSdkTypes` pages it and
//! `GetSdkType` resolves one id out of it, the same way an uncustomized gateway response is
//! derived from a catalog rather than from a stored record.

use super::*;

/// One configuration property of an SDK type, as the catalog spells it:
/// `(name, friendlyName, description, required)`. `name` is the key a `GetSdk`
/// `parameters` entry carries for that property.
type SdkPropertyRow = (&'static str, &'static str, &'static str, bool);

/// One SDK type of the catalog:
/// `(id, friendlyName, description, configurationProperties)`.
type SdkTypeRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [SdkPropertyRow],
);

/// The SDK types API Gateway can generate a client SDK for.
///
/// Hand-written because this service's model declares no shape enumerating them and places
/// no constraint on their prose: the catalog is REFERENCE DATA the service authors, so what
/// belongs in it is exactly the generators API Gateway offers today, each spelled with the
/// service's own published text — a console, a CLI or a generator front-end renders these
/// strings to a user verbatim and enumerates the ids to decide which SDKs it may ask
/// `GetSdk` for, so an entry the service does not publish advertises a generator that does
/// not exist and a paraphrased sentence is user-visible drift.
///
/// The set is the two generators the service publishes, `java` and `ruby`, in that order.
/// `GetSdkRequest$sdkType`'s documentation (`smithy_query(query="doc",
/// shape="GetSdkRequest", member="sdkType")`: "The language for the generated SDK.
/// Currently `java`, `javascript`, `android`, `objectivec` (for iOS), `swift` (for iOS),
/// and `ruby` are supported") also names `javascript`, `android`, `objectivec` and `swift`,
/// but the catalog the service answers with holds neither of those four: that model prose
/// is older than the catalog, and the catalog — not the prose — is what a client
/// enumerates, so those ids resolve to nothing here, exactly as `GetSdkType` refuses any
/// other id the catalog does not hold.
///
/// Each entry is the GENERATOR the id names: the `friendlyName` is the label a developer
/// picks the generator by, the `description` names the language it generates a client for,
/// and the configuration properties are the keys a `GetSdk` `parameters` entry carries for
/// that generator — the dotted names those generators publish (`service.name`, `java.*`,
/// `ruby.*`), of which only the service name and the Java package name have no default and
/// so are `required`. Those dotted names SUPERSEDE the `serviceName`/`javaPackageName`
/// `GetSdkRequest$parameters` names for `java`, for the same reason: what the service
/// answers for a generator is what that generator publishes.
///
/// Every string below is the service's published text, including each property's
/// `description` — the sentence that states a property's default is the service's own
/// wording of it, not a paraphrase of the default.
///
/// Nothing here is per account or per request, so the whole collection is this constant.
/// `tests/all/sdk_types.rs` pins it entry for entry over the wire, so a re-worded string or
/// an added id fails there rather than reaching a client.
const SDK_TYPES: &[SdkTypeRow] = &[
    (
        "java",
        "Java SDK",
        "Java SDK generator for API Gateway APIs",
        &[
            (
                "service.name",
                "Service Name",
                "Name of the service which is used to derive the Java interface name for your client",
                true,
            ),
            (
                "java.package-name",
                "Java Package Name",
                "Name of the Java package your code will be generated under",
                true,
            ),
            (
                "java.build-system",
                "Java Build System",
                "Build system to setup for project; Currently supported: maven, gradle",
                false,
            ),
            (
                "java.group-id",
                "Java Group Id",
                "Group id for your Maven or Gradle project. Defaults to package name",
                false,
            ),
            (
                "java.artifact-id",
                "Java Artifact Id",
                "Artifact Id for your Maven project or project name for your Gradle project. Defaults to service name",
                false,
            ),
            (
                "java.artifact-version",
                "Java Artifact Version",
                "Version of your Maven or Gradle project. Defaults to 1.0-SNAPSHOT",
                false,
            ),
            (
                "java.license-text",
                "Source Code License Text",
                "Customer provided license to inject into source file headers",
                false,
            ),
        ],
    ),
    (
        "ruby",
        "Ruby",
        "Ruby SDK generator for API Gateway APIs",
        &[
            (
                "service.name",
                "Service Name",
                "Name of the service which is used to derive the name for your client",
                true,
            ),
            (
                "ruby.gem-name",
                "Ruby Gem Name",
                "Name of the Ruby gem your code will be generated under",
                false,
            ),
            (
                "ruby.gem-version",
                "Ruby Gem Version",
                "Version number for your service gem. Defaults to 1.0.0",
                false,
            ),
        ],
    ),
];

/// Every SDK type's id, in the catalog's order: the stable sequence `GetSdkTypes` pages
/// and a `position` cursor walks, which [`page_of`] cuts a page out of.
pub fn sdk_type_ids() -> Vec<String> {
    SDK_TYPES.iter().map(|(id, ..)| (*id).to_string()).collect()
}

/// The SDK type `id` names, or `None` when the catalog holds no type under that id.
///
/// Shared by `GetSdkType` and `GetSdkTypes`, so one entry of the listed collection and a
/// direct read of the same id are the same record member for member.
pub fn sdk_type(id: &str) -> Option<GetSdkTypeOutput> {
    SDK_TYPES
        .iter()
        .find(|(type_id, ..)| *type_id == id)
        .map(|(type_id, friendly_name, description, properties)| GetSdkTypeOutput {
            id: Some((*type_id).to_string()),
            friendly_name: Some((*friendly_name).to_string()),
            description: Some((*description).to_string()),
            // Always reported, and empty for a generator that takes no configuration:
            // the member says what a `GetSdk` call may set for this generator.
            configuration_properties: Some(
                properties
                    .iter()
                    .map(
                        |(name, property_friendly_name, property_description, required)| {
                            SdkConfigurationProperty {
                                name: Some((*name).to_string()),
                                friendly_name: Some((*property_friendly_name).to_string()),
                                description: Some((*property_description).to_string()),
                                required: *required,
                                // Each property's own default, where it has one, is stated
                                // in its description; no separate default value is
                                // published for any of them.
                                default_value: None,
                            }
                        },
                    )
                    .collect(),
            ),
        })
}

/// The `NotFoundException` message for an `id` that names no SDK type of the catalog.
///
/// API Gateway refuses an unresolvable SDK type by the GENERATOR it has none of, in fixed
/// text that quotes the id the request asked for: there is no SDK generator under that
/// name. The id is the only variable part, taken from the request's own path label.
pub fn no_such_sdk_type(id: &str) -> String {
    format!("No SDK generator for '{id}'")
}
