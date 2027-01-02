// SPDX-License-Identifier: CC0-1.0

//! What ONE CONNECTOR publishes about itself, beside what every connector reached the same
//! way publishes.
//!
//! A catalog row states how a connection of its type REACHES its source
//! ([`ConnectionFamily`]), and that decides the keys every connector reached that way is
//! configured with. What it does NOT decide is the connector's own configuration: the
//! provider's authorization and token endpoints, the keys the provider's credential map is
//! keyed by, the tenant a request addresses, the versions of the provider's API a job may
//! read through and what each of those is. Those are published PER CONNECTOR, so a read of
//! one connection type answers that connector's own catalog and two connectors reached the
//! same way answer differently wherever their own catalogs differ.
//!
//! A connector's profile is recorded here as the DIFFERENCE from what its family publishes:
//! each descriptor either adds a key no connector of that family carries (the tenant keys of
//! a multi-tenant SaaS product, the options its own API takes) or states that connector's own
//! descriptor for a key the family publishes a shared one for (the prose, the values and the
//! default of its API version). What a descriptor records is everything the catalog publishes
//! about that key: beside the values and the default, the label it is published under, the
//! position it is presented at, the phase its value is due at, the form the value takes and
//! the page it is documented on. A connection type no profile is recorded for publishes its
//! family's shared descriptors alone, because the catalog holds nothing else about it.
//!
//! The AUTHENTICATION a connector takes follows the same rule: the grant its own authorization
//! flow obtains a token by — which every conditional requirement of its credentials names — and
//! its own descriptors for the members of its OAuth2 configuration, the address of each endpoint
//! of the provider, who writes that address and the form it is written in. So two connectors
//! authorized the same way still answer the grant, the endpoints and the forms their own
//! catalogs record.

use super::*;

/// Who supplies a property's value, which is what the property's own type says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppliedBy {
    /// The caller, as a plain value ([`PROPERTY_TYPE_USER_INPUT`]).
    Caller,
    /// The caller, as a credential — held on the connection or in the secret it names
    /// ([`PROPERTY_TYPE_SECRET`]).
    Credential,
    /// The service itself, which the caller reads rather than sets
    /// ([`PROPERTY_TYPE_READ_ONLY`]).
    Service,
}

/// One value a published property admits: the value as a request writes it, what that
/// value IS where the catalog publishes an account of it, and the label the catalog publishes
/// it under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedValue {
    /// The value itself.
    pub value: &'static str,
    /// What the value is, or `None` where the catalog publishes nothing but the value.
    pub description: Option<&'static str>,
    /// The label the catalog publishes the value under — the environment of the product it
    /// addresses, say — or `None` where the value AS WRITTEN is its only name.
    pub display_name: Option<&'static str>,
}

/// One value the catalog publishes no account of beyond the value itself.
pub const fn value(value: &'static str) -> PublishedValue {
    PublishedValue {
        value,
        description: None,
        display_name: None,
    }
}

/// One value the catalog publishes an account of beside the value.
pub const fn described_value(value: &'static str, description: &'static str) -> PublishedValue {
    PublishedValue {
        value,
        description: Some(description),
        display_name: None,
    }
}

impl PublishedValue {
    /// The same value, under the label the catalog publishes it under: what the value
    /// addresses — the environment of the product, the version of the provider's API — rather
    /// than the value as written, which a client would otherwise have to render to a user.
    pub const fn named(mut self, display_name: &'static str) -> Self {
        self.display_name = Some(display_name);
        self
    }
}

/// One value a published property admits, as a reported document carries it: the value, what
/// it is, and the label the catalog publishes it under — the value as written where the
/// catalog publishes no other label.
#[must_use]
pub fn published_allowed_value(published: &PublishedValue) -> AllowedValue {
    let mut admitted = allowed_value(
        published.value,
        published.description.map(ToString::to_string),
    );
    if let Some(display_name) = published.display_name {
        admitted.display_name = Some(display_name.to_string());
    }
    admitted
}

/// One descriptor a connector publishes: the key a request addresses the value by, what the
/// value is, whether it has to be supplied, who supplies it, the phase it is supplied at, the
/// values it admits, the value it takes when none is supplied, the data operations it applies
/// to, the form its value takes and where it is documented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropertySpec {
    /// The key the value is addressed by, which is the descriptor's own name.
    pub name: &'static str,
    /// What the value is, as this connector's catalog publishes it.
    pub description: &'static str,
    /// Whether a create or a job has to supply the value.
    pub required: bool,
    /// Who supplies the value.
    pub supplied_by: SuppliedBy,
    /// The values the property admits, or the empty list for one admitting any value.
    pub allowed_values: &'static [PublishedValue],
    /// The value the property takes when none is supplied.
    pub default_value: Option<&'static str>,
    /// The data operations the property applies to, or the empty list for one that applies to
    /// every operation of the type.
    pub data_operation_scopes: &'static [&'static str],
    /// The label the catalog publishes the property under, or `None` where it publishes none
    /// of its own and the label is the one composed from the key.
    pub display_name: Option<&'static str>,
    /// The phase the value is supplied at, where the catalog records one for this property
    /// rather than leaving it to follow who supplies the value: a property the connector's
    /// AUTHORIZATION exchange itself consumes is due before the connection exists.
    pub phase: Option<&'static str>,
    /// The form the value must take, where the catalog publishes one: the pattern a client
    /// matches the value against, with what the pattern requires of it.
    pub validation: Option<PublishedForm>,
    /// Where in the request the connector writes the value travels, where the catalog
    /// publishes a place for it (the modelled `PropertyLocation`): the body of the request a
    /// credential or a scope is exchanged in, say. `None` where the catalog publishes none.
    pub property_location: Option<&'static str>,
    /// The key the connector sends the value under where that key is not the descriptor's own
    /// name (`ConnectorProperty$KeyOverride`, the key to send the property under "if different
    /// from the display name"): the header a provider takes its credential in, say. `None`
    /// where the connector sends the value under the key the descriptor is named by.
    pub key_override: Option<&'static str>,
    /// The template the value is written into where the connector sends it as part of a larger
    /// one: a credential sent as a bearer token is written into that scheme's own template,
    /// which carries the value in place of its placeholder. `None` where the connector sends
    /// the value as written.
    pub format: Option<&'static str>,
    /// The position the catalog presents the property at within the map it is published in,
    /// where it records one of its own for it rather than the position the list it belongs to
    /// is published in ([`published_in_order`]).
    pub order: Option<i32>,
    /// Whether the catalog documents the property on the section of this service's own
    /// connection-properties documentation that describes the connection type
    /// ([`connection_properties_section_url`]).
    pub documented: bool,
    /// The create property this descriptor's value is read from where the caller states none
    /// under this key, where the catalog records one: a driver's own option for the database
    /// or the schema a job works in is filled from the connection property that names it.
    /// `None` where the catalog records no such reference.
    pub reference: Option<&'static str>,
    /// Whether the value may still be changed once the connection has been created, where the
    /// catalog records that at all. `None` where it records nothing of it.
    pub updatable: Option<bool>,
    /// Whether the value is one the connector's own AUTHORIZATION EXCHANGE calls for — a
    /// parameter of the leg that obtains the token — so that it is due of a create stating the
    /// grant that exchange obtains its token by and of no other
    /// ([`ConnectorProfile::grant`]), exactly as every member of the shared OAuth2
    /// configuration that one grant's leg calls for is.
    pub due_of_the_connectors_grant: bool,
    /// The grants whose creates this value is due of, where the catalog records cases of its
    /// own for the descriptor rather than the connector's own grant
    /// ([`Self::due_of_the_connectors_grant`]): a connector admitting SEVERAL grants calls for
    /// the parameters of each leg from the creates that state that leg's grant, so the key a
    /// credential of one of them is stated under is due of those creates alone.
    pub due_of_these_grants: &'static [&'static str],
    /// Whether the catalog publishes NO form for this value where the shared descriptor of the
    /// same member publishes one: a member the catalog matches against a pattern for one
    /// connector is matched against none for another, and a descriptor recording no form of its
    /// own would otherwise be published with the shared one
    /// ([`ConnectorProfile::published_oauth2_properties`]).
    pub publishes_no_form: bool,
}

/// The form a published property's value must take: the pattern the catalog publishes and
/// what that pattern requires of the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedForm {
    /// The pattern the value is matched against.
    pub pattern: &'static str,
    /// What the pattern requires of the value.
    pub description: &'static str,
}

impl PropertySpec {
    /// A descriptor of a value the caller supplies and may leave unset.
    pub const fn new(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            description,
            required: false,
            supplied_by: SuppliedBy::Caller,
            allowed_values: &[],
            default_value: None,
            data_operation_scopes: &[],
            display_name: None,
            phase: None,
            validation: None,
            property_location: None,
            key_override: None,
            format: None,
            order: None,
            documented: false,
            reference: None,
            updatable: None,
            due_of_the_connectors_grant: false,
            due_of_these_grants: &[],
            publishes_no_form: false,
        }
    }

    /// A descriptor restating a member the shared configuration already publishes an account
    /// of: what the catalog states the value IS stays the one account, and this descriptor adds
    /// what the connector's own entry records BESIDE it — who supplies the value, whether a
    /// create has to carry it, the form it takes, the position it is presented at. One account
    /// per member, held once ([`ConnectorProfile::published_oauth2_properties`] is where it is
    /// read from).
    pub const fn restating(name: &'static str) -> Self {
        Self::new(name, "")
    }

    /// The same descriptor, of a value that has to be supplied.
    pub const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// The same descriptor, of a value a create or a job may leave unstated: a value the SERVICE
    /// publishes is read through whether or not a create states one, so the catalog records per
    /// property whether a create still has to carry it.
    pub const fn optional(mut self) -> Self {
        self.required = false;
        self
    }

    /// The same descriptor, of a CREDENTIAL — a value held on the connection or in the secret
    /// it names.
    pub const fn credential(mut self) -> Self {
        self.supplied_by = SuppliedBy::Credential;
        self
    }

    /// The same descriptor, of a value the SERVICE supplies and the caller reads.
    pub const fn published(mut self) -> Self {
        self.supplied_by = SuppliedBy::Service;
        self
    }

    /// The same descriptor, admitting these values and no other.
    pub const fn admitting(mut self, values: &'static [PublishedValue]) -> Self {
        self.allowed_values = values;
        self
    }

    /// The same descriptor, taking this value when none is supplied.
    pub const fn defaulting_to(mut self, default_value: &'static str) -> Self {
        self.default_value = Some(default_value);
        self
    }

    /// The same descriptor, narrowed to the data operations it applies to.
    pub const fn scoped_to(mut self, operations: &'static [&'static str]) -> Self {
        self.data_operation_scopes = operations;
        self
    }

    /// The same descriptor, under the label the catalog publishes the property under.
    pub const fn labelled(mut self, display_name: &'static str) -> Self {
        self.display_name = Some(display_name);
        self
    }

    /// The same descriptor, of a value the connector's AUTHORIZATION exchange itself consumes
    /// — the environment of the product it authorizes against, the tenant the provider's
    /// authorization URL is built from — and which is therefore due at that phase rather than
    /// when the connection is created.
    pub const fn supplied_at_authentication(mut self) -> Self {
        self.phase = Some(PHASE_AUTHENTICATION);
        self
    }

    /// The same descriptor, of a value stated when the CONNECTION IS CREATED, whoever
    /// supplies it: a value the SERVICE supplies is read in the authorization exchange
    /// unless the catalog records that the connection carries it from its creation, which
    /// is the phase such a descriptor then publishes.
    pub const fn supplied_at_connection_creation(mut self) -> Self {
        self.phase = Some(PHASE_CONNECTION_CREATION);
        self
    }

    /// The same descriptor, whose value takes this form: the pattern the catalog publishes
    /// for it and what that pattern requires.
    pub const fn matching(mut self, pattern: &'static str, description: &'static str) -> Self {
        self.validation = Some(PublishedForm {
            pattern,
            description,
        });
        self
    }

    /// The same descriptor, whose value travels in this part of the request the connector
    /// writes, as the catalog publishes it — a value the exchange carries in the body rather
    /// than in a header or the query, say.
    pub const fn located_in(mut self, location: &'static str) -> Self {
        self.property_location = Some(location);
        self
    }

    /// The same descriptor, presented at this position within the map it is published in: the
    /// position the catalog records for the property itself, which a client renders the field
    /// of its form at.
    pub const fn at_position(mut self, order: i32) -> Self {
        self.order = Some(order);
        self
    }

    /// The same descriptor, whose value the connector sends under this key rather than under
    /// the key the descriptor is named by: the header name a provider takes its own credential
    /// in, say.
    pub const fn sent_as(mut self, key: &'static str) -> Self {
        self.key_override = Some(key);
        self
    }

    /// The same descriptor, whose value the connector writes into this template: the scheme a
    /// credential is sent under, which carries the value in place of its placeholder.
    pub const fn formatted_as(mut self, format: &'static str) -> Self {
        self.format = Some(format);
        self
    }

    /// The same descriptor, documented on the section of this service's own documentation
    /// that describes the connection type it belongs to.
    pub const fn documented(mut self) -> Self {
        self.documented = true;
        self
    }

    /// The same descriptor, whose value is read from this CREATE PROPERTY where the caller
    /// states none under the descriptor's own key: a driver's option for the database or the
    /// schema a job works in is filled from the connection property that names it, so the
    /// catalog publishes which property that is beside the template the value is written into.
    pub const fn referencing(mut self, property: &'static str) -> Self {
        self.reference = Some(property);
        self
    }

    /// The same descriptor, of a value a later update may NOT rewrite: the catalog records
    /// that of a value the service itself fills in for its own exchange, which the caller
    /// reads and never restates.
    pub const fn fixed_once_created(mut self) -> Self {
        self.updatable = Some(false);
        self
    }

    /// The same descriptor, of a value the connector's own authorization exchange calls for: due
    /// of a create that states the grant that exchange obtains its token by, and of no other.
    pub const fn due_of_the_connectors_grant(mut self) -> Self {
        self.due_of_the_connectors_grant = true;
        self
    }

    /// The same descriptor, of a value the leg of THESE grants calls for: due of a create that
    /// states one of them and of no other, which is what a connector admitting several grants
    /// records for a parameter only one of those legs is called with.
    pub const fn due_of_the_grants(mut self, grants: &'static [&'static str]) -> Self {
        self.due_of_these_grants = grants;
        self
    }

    /// The same descriptor, whose value this connector's catalog matches against no pattern at
    /// all, where the shared descriptor of the same member publishes one.
    pub const fn publishing_no_form(mut self) -> Self {
        self.publishes_no_form = true;
        self
    }

    /// The same descriptor, of a value a later update MAY rewrite, where the catalog records
    /// that of the value ([`Self::fixed_once_created`] records the other answer).
    pub const fn updatable_after_creation(mut self) -> Self {
        self.updatable = Some(true);
        self
    }

    /// This descriptor as the document reports it: the property every catalog descriptor is
    /// built by ([`property`]), carrying the values, default and scopes recorded for it.
    ///
    /// `documentation_url` is where the catalog documents the connection type this descriptor
    /// belongs to, which is the page a property it records as documented names.
    #[must_use]
    pub fn property(&self, documentation_url: &str) -> Property {
        let mut reported = match self.supplied_by {
            SuppliedBy::Caller => property(
                self.name,
                self.description,
                self.required,
                PROPERTY_TYPE_USER_INPUT,
            ),
            SuppliedBy::Credential => {
                let mut credential = secret_property(self.name, self.description);
                credential.required = self.required;
                credential
            }
            SuppliedBy::Service => {
                let mut published = read_only_property(self.name, self.description);
                published.required = self.required;
                published
            }
        };
        if !self.allowed_values.is_empty() {
            reported.allowed_values = Some(
                self.allowed_values
                    .iter()
                    .map(published_allowed_value)
                    .collect(),
            );
        }
        if let Some(default_value) = self.default_value {
            reported = defaulting(reported, default_value);
        }
        if !self.data_operation_scopes.is_empty() {
            reported = scoped(reported, self.data_operation_scopes);
        }
        if let Some(display_name) = self.display_name {
            reported = labelled(reported, display_name);
        }
        if let Some(phase) = self.phase {
            reported = supplied_at(reported, phase);
        }
        if let Some(form) = self.validation {
            reported.validations =
                Some(vec![regex_validation(form.pattern, form.description)]);
        }
        if let Some(location) = self.property_location {
            reported.property_location = Some(location.to_string());
        }
        if let Some(key) = self.key_override {
            reported.key_override = Some(key.to_string());
        }
        if let Some(format) = self.format {
            reported.format = Some(format.to_string());
        }
        if let Some(order) = self.order {
            reported = ordered(reported, order);
        }
        if let Some(documentation_url) = self.documented.then_some(documentation_url) {
            reported = documented(reported, documentation_url);
        }
        if let Some(reference) = self.reference {
            reported.reference = Some(reference.to_string());
        }
        if let Some(updatable) = self.updatable {
            reported.updatable = Some(updatable);
        }
        reported
    }
}

/// Everything ONE connector publishes about itself beyond its family's shared descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectorProfile {
    /// The connection type this profile is the connector's own catalog of.
    pub connection_type: &'static str,
    /// The create properties this connector publishes: the tenant its requests address, the
    /// environment of the product they are sent to, and its own descriptor for any key its
    /// family publishes a shared one for.
    pub connection_properties: &'static [PropertySpec],
    /// The script options this connector publishes, under the same rule.
    pub connection_options: &'static [PropertySpec],
    /// The keys the connector's own credential map is keyed by
    /// (`AuthenticationConfigurationInput$CustomAuthenticationCredentials`, whose keys "the
    /// connector itself defines"), each with what that credential is.
    pub credentials: &'static [PropertySpec],
    /// Whether a create of a connection of this connector MUST name the Secrets Manager secret
    /// its credentials are held in, as the catalog publishes it: recorded per connector, like
    /// everything else of its row — two connectors reached with credentials their own
    /// connectors define the keys of are published with whatever each of them records, so this
    /// follows no authentication type and no family, and deriving it from either would answer
    /// one of those two connectors with the other's requirement.
    pub secret_required: bool,
    /// The label the catalog publishes that secret under for THIS connector, where its row
    /// records one: what the caller picks is recorded per connector like the requirement above
    /// is, so a row stating its own label is published with it over the one its kind of
    /// connector records ([`secret_arn_property`](super::secret_arn_property)).
    pub secret_display_name: Option<&'static str>,
    /// The form that secret's value is matched against, where this connector's row records one:
    /// the pattern the catalog publishes for it and what that pattern requires, under the same
    /// rule the label follows.
    pub secret_form: Option<PublishedForm>,
    /// What an admitted AUTHENTICATION TYPE is, as THIS connector's catalog publishes it: the
    /// mechanism the provider itself names, which a connector reached with a credential of its
    /// own names after that credential rather than after the kind of authentication it is.
    /// Keyed by the value of the modelled `AuthenticationType` enum the account belongs to; a
    /// value no row names is published with the account every connection type carries for it
    /// ([`authentication_type_description`]).
    pub authentication_type_descriptions: &'static [(&'static str, &'static str)],
    /// The label THIS connector's catalog publishes an admitted AUTHENTICATION TYPE under,
    /// where its row records one apart from the value as written: a provider that authenticates
    /// an account by a mechanism of its own — the key pair of a warehouse user, say — is
    /// published under the name that provider gives the mechanism, while the value a create
    /// states stays the modelled one. Keyed by the value of the modelled `AuthenticationType`
    /// enum, exactly as the accounts above are; a value no row names is published under the
    /// value as written ([`allowed_value`](super::allowed_value)).
    pub authentication_type_labels: &'static [(&'static str, &'static str)],
    /// What the client application the CALLER registered with the provider IS, as THIS
    /// connector's catalog publishes the pair of accounts: the account of its id and the account
    /// of its secret, in that order. Both spellings of each value are published from it — the
    /// member of the OAuth2 configuration and the key a create states the value under — because
    /// the two name ONE value. `None` where the catalog records no account of its own, which is
    /// published with the account every connector authorized through a provider's authorization
    /// server carries
    /// ([`user_managed_client_id_description`](super::user_managed_client_id_description)).
    pub client_application_descriptions: Option<(&'static str, &'static str)>,
    /// This connector's own descriptors for members of its OAuth2 configuration, under the
    /// same rule its create properties follow: a member the catalog records the connector's
    /// own descriptor of is published from that descriptor, over the one every connector
    /// authorized the same way publishes — the address of the provider's own token endpoint
    /// and who writes it, the form that address is written in, the values it admits.
    pub oauth2_properties: &'static [PropertySpec],
    /// This connector's own descriptors for the halves of an account's own credential
    /// (`AuthenticationConfigurationInput$BasicAuthenticationCredentials`), under the same
    /// rule: what the PROVIDER calls the user name and the password it issues, and what each
    /// of them is, where the catalog records the connector's own account of them.
    pub basic_authentication_properties: &'static [PropertySpec],
    /// The keys this connector's FAMILY publishes that its own catalog does not: a value it
    /// publishes under a key of its own instead, which would otherwise be published twice —
    /// once under the key every connector reached the same way states it under, and once under
    /// this connector's.
    pub replaced_family_properties: &'static [&'static str],
    /// The OAuth2 grant this connector's authorization flow obtains its token by, where the
    /// catalog records one other than the authorization-code grant: the grant every
    /// conditional requirement of its credentials names, because a credential only one grant
    /// calls for is due of a create that states THAT grant.
    pub grant: Option<&'static str>,
    /// The addresses of the provider's token endpoints, as the connector publishes them —
    /// one per environment of the product a connection may be created against.
    pub token_urls: &'static [PublishedValue],
    /// The addresses of the provider's authorization endpoints, under the same rule.
    pub authorization_code_urls: &'static [PublishedValue],
    /// The scopes this connector asks its access token for, as the provider names them.
    pub scope: Option<&'static str>,
    /// The port this connector's server listens on unless a create states another, where the
    /// catalog publishes one: the engine's own default port, which is what makes the create's
    /// port a property it may leave unset.
    pub default_port: Option<&'static str>,
    /// The members of its OAuth2 configuration whose REQUIREMENT this connector's own entry
    /// records, over the one the shared descriptor carries: whether the caller's own connected
    /// app has to be named at all is recorded per connector, because one provider issues an
    /// application the connection cannot be authorized without and another authorizes a caller
    /// that names none.
    pub oauth2_requirements: &'static [(&'static str, bool)],
    /// What this connector publishes about the compute environments it supports, one row per
    /// environment the catalog records anything of its own for ([`EnvironmentProfile`]).
    pub environments: &'static [EnvironmentProfile],
    /// The PROVIDER the caller's own connected app is registered with, where the catalog names
    /// it differently from the product the type is listed under: the descriptors of that app
    /// name the provider it was built with
    /// ([`user_managed_client_id_description`](super::user_managed_client_id_description)), and
    /// a vendor whose product the listing names is still that vendor. `None` where the
    /// provider is the product's own published name.
    pub provider: Option<&'static str>,
    /// Whether the catalog publishes NO FORM for the ENTITY option of this connector: what a job
    /// may name is the set of entities ONE source holds, so the catalog records per connector
    /// either the pattern those names take ([`Self::connection_options`]) or that it publishes
    /// none at all — a source whose entities are picked from a list it serves rather than written
    /// out is matched against nothing.
    pub publishes_no_entity_form: bool,
}

/// A profile recording nothing yet, which every row below states its own data over.
pub(super) const fn profile(connection_type: &'static str) -> ConnectorProfile {
    ConnectorProfile {
        connection_type,
        connection_properties: &[],
        connection_options: &[],
        credentials: &[],
        secret_required: false,
        secret_display_name: None,
        secret_form: None,
        authentication_type_descriptions: &[],
        authentication_type_labels: &[],
        client_application_descriptions: None,
        oauth2_properties: &[],
        basic_authentication_properties: &[],
        replaced_family_properties: &[],
        grant: None,
        token_urls: &[],
        authorization_code_urls: &[],
        scope: None,
        default_port: None,
        oauth2_requirements: &[],
        environments: &[],
        provider: None,
        publishes_no_entity_form: false,
    }
}

impl ConnectorProfile {
    /// The same profile, publishing these create properties.
    pub(super) const fn properties(mut self, properties: &'static [PropertySpec]) -> Self {
        self.connection_properties = properties;
        self
    }

    /// The same profile, publishing these script options.
    const fn options(mut self, options: &'static [PropertySpec]) -> Self {
        self.connection_options = options;
        self
    }

    /// The same profile, whose connector defines these credential keys.
    pub(super) const fn credentials(mut self, credentials: &'static [PropertySpec]) -> Self {
        self.credentials = credentials;
        self
    }

    /// The same profile, every create of whose connections names the secret its credentials are
    /// held in.
    const fn requiring_the_stored_secret(mut self) -> Self {
        self.secret_required = true;
        self
    }

    /// The same profile, publishing the secret its credentials may be held in under this label.
    const fn publishing_the_secret_as(mut self, display_name: &'static str) -> Self {
        self.secret_display_name = Some(display_name);
        self
    }

    /// The same profile, whose stored secret takes this form: the pattern the catalog publishes
    /// for it and what that pattern requires of the value.
    const fn matching_the_secret(
        mut self,
        pattern: &'static str,
        description: &'static str,
    ) -> Self {
        self.secret_form = Some(PublishedForm {
            pattern,
            description,
        });
        self
    }

    /// The same profile, publishing its own account of these admitted authentication types.
    const fn describing_authentication(
        mut self,
        descriptions: &'static [(&'static str, &'static str)],
    ) -> Self {
        self.authentication_type_descriptions = descriptions;
        self
    }

    /// What this connector's catalog publishes an admitted authentication type as, or `None`
    /// where it records nothing of its own for that type.
    #[must_use]
    pub fn authentication_type_description(&self, kind: &str) -> Option<&'static str> {
        self.authentication_type_descriptions
            .iter()
            .find(|(published, _)| *published == kind)
            .map(|(_, description)| *description)
    }

    /// The same profile, publishing these labels for the authentication types it admits.
    const fn labelling_authentication(
        mut self,
        labels: &'static [(&'static str, &'static str)],
    ) -> Self {
        self.authentication_type_labels = labels;
        self
    }

    /// The label this connector's catalog publishes an admitted authentication type under, or
    /// `None` where its row records none of its own for that type.
    #[must_use]
    pub fn authentication_type_label(&self, kind: &str) -> Option<&'static str> {
        self.authentication_type_labels
            .iter()
            .find(|(published, _)| *published == kind)
            .map(|(_, label)| *label)
    }

    /// The same profile, publishing these accounts of the client application the CALLER
    /// registered with its provider: the account of the application's id and the account of its
    /// secret.
    const fn describing_the_client_application(
        mut self,
        client_id: &'static str,
        client_secret: &'static str,
    ) -> Self {
        self.client_application_descriptions = Some((client_id, client_secret));
        self
    }

    /// What this connector's catalog publishes the ID of that application as, or `None` where
    /// its row records no account of its own.
    #[must_use]
    pub fn client_application_id_description(&self) -> Option<&'static str> {
        self.client_application_descriptions
            .map(|(client_id, _)| client_id)
    }

    /// What it publishes that application's SECRET as; see
    /// [`Self::client_application_id_description`].
    #[must_use]
    pub fn client_application_secret_description(&self) -> Option<&'static str> {
        self.client_application_descriptions
            .map(|(_, client_secret)| client_secret)
    }

    /// The same profile, publishing these descriptors of its OAuth2 configuration.
    pub(super) const fn oauth2(mut self, properties: &'static [PropertySpec]) -> Self {
        self.oauth2_properties = properties;
        self
    }

    /// The same profile, whose entry records these requirements of members of its OAuth2
    /// configuration.
    const fn requiring(mut self, properties: &'static [(&'static str, bool)]) -> Self {
        self.oauth2_requirements = properties;
        self
    }

    /// The same profile, publishing these descriptors of an account's own credential.
    pub(super) const fn basic_credentials(mut self, properties: &'static [PropertySpec]) -> Self {
        self.basic_authentication_properties = properties;
        self
    }

    /// The same profile, whose own create properties are published INSTEAD of these keys of
    /// its family's: the same values, under the keys this connector's own catalog states them
    /// under.
    const fn replacing(mut self, family_properties: &'static [&'static str]) -> Self {
        self.replaced_family_properties = family_properties;
        self
    }

    /// The same profile, whose connector obtains its access token by this grant.
    const fn granting(mut self, grant: &'static str) -> Self {
        self.grant = Some(grant);
        self
    }

    /// The grant this connector's own authorization flow obtains its token by: the grant its row
    /// records, and the authorization-code grant where it records none — the one reading of it,
    /// so the conditions the shared configuration states and the ones a row's own descriptors
    /// carry cannot name different grants.
    #[must_use]
    pub fn obtained_by_the_grant(&self) -> &'static str {
        self.grant.unwrap_or(OAUTH2_GRANT_AUTHORIZATION_CODE)
    }

    /// The same profile, publishing these token endpoints.
    pub(super) const fn token_urls(mut self, urls: &'static [PublishedValue]) -> Self {
        self.token_urls = urls;
        self
    }

    /// The same profile, publishing these authorization endpoints.
    pub(super) const fn authorization_urls(mut self, urls: &'static [PublishedValue]) -> Self {
        self.authorization_code_urls = urls;
        self
    }

    /// The same profile, whose access token is asked for these scopes.
    pub(super) const fn asking_for(mut self, scope: &'static str) -> Self {
        self.scope = Some(scope);
        self
    }

    /// The same profile, whose engine's server listens on this port unless a create states
    /// another.
    const fn listening_on(mut self, port: &'static str) -> Self {
        self.default_port = Some(port);
        self
    }

    /// The same profile, publishing its own configuration of these compute environments.
    const fn in_environments(mut self, environments: &'static [EnvironmentProfile]) -> Self {
        self.environments = environments;
        self
    }

    /// The same profile, whose caller-managed connected app is registered with this provider.
    const fn registered_with(mut self, provider: &'static str) -> Self {
        self.provider = Some(provider);
        self
    }

    /// The same profile, for whose ENTITY option the catalog publishes no form at all; see
    /// [`ConnectorProfile::publishes_no_entity_form`].
    const fn publishing_no_entity_form(mut self) -> Self {
        self.publishes_no_entity_form = true;
        self
    }

    /// The endpoints of the provider's own AUTHORIZATION SERVER this connector's catalog
    /// publishes: the addresses its row records for that server, and the ones its OAuth2
    /// descriptors publish as the value a create that states none is served with.
    ///
    /// The base address of the API the connector CALLS is not one of them: that address is
    /// where the SOURCE is read, not where an authorization exchange is addressed, so a key
    /// written into it is a key of the connection and of no exchange.
    fn published_authorization_endpoints(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.authorization_code_urls
            .iter()
            .chain(self.token_urls)
            .map(|published| published.value)
            .chain(
                self.oauth2_properties
                    .iter()
                    .filter_map(|spec| spec.default_value),
            )
    }

    /// Whether the endpoints of the provider's own authorization server are addressed BY `key`:
    /// whether any of them writes that key as one LABEL of the provider's host
    /// ([`written_as_a_host_label`]), which is what makes the value it is filled with the TENANT
    /// that server authorizes an account of.
    #[must_use]
    pub(super) fn addresses_a_tenant_by(&self, key: &str) -> bool {
        self.published_authorization_endpoints()
            .any(|address| written_as_a_host_label(address, key))
    }

    /// What this connector publishes about `environment`, or `None` where its catalog records
    /// nothing of its own for that environment.
    #[must_use]
    pub fn environment_profile(&self, environment: &str) -> Option<&EnvironmentProfile> {
        self.environments
            .iter()
            .find(|published| published.environment == environment)
    }

    /// The options the driver `published` is this connector's configuration of takes, over the
    /// ones the type publishes for every environment, in the order the catalog lists them.
    #[must_use]
    pub fn published_environment_options(
        &self,
        published: &EnvironmentProfile,
        shared_options: Vec<Property>,
    ) -> Vec<Property> {
        published.listed_connection_options(
            shared_options,
            &connection_properties_section_url(self.connection_type),
        )
    }

    /// The connection's properties as that same environment addresses them, under the keys its
    /// own driver takes them under, or `None` where the catalog records none for it.
    #[must_use]
    pub fn published_environment_properties(
        &self,
        published: &EnvironmentProfile,
    ) -> Option<HashMap<String, Property>> {
        published.published_connection_properties(&connection_properties_section_url(
            self.connection_type,
        ))
    }

    /// The create properties of this connector, over the ones its family publishes.
    #[must_use]
    pub fn published_connection_properties(
        &self,
        family_properties: HashMap<String, Property>,
    ) -> HashMap<String, Property> {
        let mut family_properties = family_properties;
        // A key this connector publishes a value of its own under is published once, under
        // that key: the family's key for the same value is not published beside it.
        for replaced in self.replaced_family_properties {
            family_properties.remove(*replaced);
        }
        let mut published = published_in_order(
            family_properties,
            self.connection_properties,
            &connection_properties_section_url(self.connection_type),
        );
        // The port the engine's own server listens on is published as the value the property
        // takes when a create states none; whether a create must state one is what the
        // family's own descriptor says, because an engine with a default port is reached on
        // the port the create states just the same.
        if let (Some(port), Some(descriptor)) = (self.default_port, published.get_mut(PORT_PROPERTY))
        {
            descriptor.default_value = Some(port.to_string());
        }
        // A create property the endpoints of this connector's own AUTHORIZATION SERVER are
        // addressed on — written as one LABEL of the provider's host — is the TENANT that server
        // authorizes an account of: its value is read when the user is sent to that server rather
        // than when the connection is created, and what it admits is what one label of a host
        // admits. A descriptor whose own row records either of those keeps what the catalog
        // records for it, and a key only the address of the API the connector CALLS is written
        // over is the connection's own, published with the phase and the form its row records and
        // with no form the catalog records none of.
        for (key, descriptor) in &mut published {
            if !self.addresses_a_tenant_by(key) {
                continue;
            }
            if descriptor.phase.is_none() {
                descriptor.phase = Some(PHASE_AUTHENTICATION.to_string());
            }
            if descriptor
                .validations
                .as_ref()
                .is_none_or(|published| published.is_empty())
            {
                descriptor.validations = Some(vec![regex_validation(
                    HOST_LABEL_PATTERN,
                    HOST_LABEL_VALIDATION,
                )]);
            }
        }
        published
    }

    /// The descriptors of this connector's OAuth2 configuration, over the ones every
    /// connector authorized through an OAuth2 authorization server publishes.
    ///
    /// The CASES a value has to be supplied in are published per member of the configuration
    /// — the grant a credential belongs to, the client application it is presented for — so a
    /// connector's own descriptor of such a member is published under the condition the shared
    /// descriptor of that member states, which already names this connector's own grant. What
    /// the connector's descriptor states nothing of stays as the shared descriptor publishes it
    /// — the addresses the member admits, the one it takes when a create states none, and the
    /// form its value is written in — since those are this connector's own recorded endpoints to
    /// begin with and the form every address of this document takes is published for one whose
    /// own catalog records no form of its own.
    #[must_use]
    pub fn published_oauth2_properties(
        &self,
        shared: HashMap<String, Property>,
    ) -> HashMap<String, Property> {
        let documentation_url = connection_properties_section_url(self.connection_type);
        let mut published = shared;
        for spec in self.oauth2_properties {
            let mut descriptor = spec.property(&documentation_url);
            if let Some(shared) = published.get(spec.name) {
                descriptor.conditionally_required = shared.conditionally_required.clone();
                // A descriptor restating a member the shared configuration already publishes an
                // account of keeps that account ([`PropertySpec::restating`]): the catalog
                // states what a value IS once, so the two cannot drift apart.
                if spec.description.is_empty() {
                    descriptor.description = shared.description.clone();
                }
                if descriptor.allowed_values.is_none() {
                    descriptor.allowed_values = shared.allowed_values.clone();
                }
                if descriptor.default_value.is_none() {
                    descriptor.default_value = shared.default_value.clone();
                }
                // The form the value is written in is published for a value the CALLER writes:
                // a client matches what it is about to send against it. Where this connector
                // publishes the value ITSELF and the caller only reads it, there is nothing of
                // the caller's to match, so such a descriptor carries the form its own catalog
                // records and no form inherited from the shared descriptor of a member another
                // connector's caller writes.
                if spec.validation.is_none()
                    && !spec.publishes_no_form
                    && spec.supplied_by != SuppliedBy::Service
                {
                    descriptor.validations = shared.validations.clone();
                }
                // The LABEL a member is published under, the place in the exchange its value
                // travels in and the PHASE the value is read at are the catalog's own statements
                // about the MEMBER rather than about this connector: a row recording none of them
                // leaves each as the configuration publishes it, so a member the catalog labels
                // for what the value is keeps that label and an endpoint the exchange itself
                // reads keeps that phase, whatever else the row states about it.
                if spec.display_name.is_none() {
                    descriptor.display_name.clone_from(&shared.display_name);
                }
                if spec.property_location.is_none() {
                    descriptor
                        .property_location
                        .clone_from(&shared.property_location);
                }
                if spec.phase.is_none() {
                    descriptor.phase = shared.phase.clone();
                }
            }
            // A value the connector's own authorization exchange calls for is due of the creates
            // that state the grant that exchange obtains its token by, exactly as the members of
            // the shared configuration that grant's leg calls for are.
            if spec.due_of_the_connectors_grant {
                descriptor = required_for_grants(descriptor, &[self.obtained_by_the_grant()]);
            }
            // A value only ONE of several admitted grants' legs calls for is due of the creates
            // that state that grant, which is the case this connector's own row records for it.
            if !spec.due_of_these_grants.is_empty() {
                descriptor = required_for_grants(descriptor, spec.due_of_these_grants);
            }
            published.insert(spec.name.to_string(), descriptor);
        }
        // A member whose requirement this connector's entry records is published with THAT
        // requirement, beside the case the shared descriptor states it in: whether a create has
        // to state the caller's own connected app follows the provider and not the member.
        for (member, required) in self.oauth2_requirements {
            if let Some(descriptor) = published.get_mut(*member) {
                descriptor.required = *required;
            }
        }
        published
    }

    /// The script options of this connector, over the ones its family publishes, in the order
    /// the catalog lists them.
    #[must_use]
    pub fn listed_connection_options(&self, family_options: Vec<Property>) -> Vec<Property> {
        published_over(
            family_options,
            self.connection_options,
            &connection_properties_section_url(self.connection_type),
        )
    }
}

/// The descriptors `published` state, over the ones `shared` lists: a key only `published`
/// names is added after them, and a key both name is the connector's own descriptor stated
/// where the shared list already holds it, because what the connector publishes about its own
/// key is what a read of that connector answers and the catalog lists a key once.
pub(super) fn published_over(
    mut shared: Vec<Property>,
    published: &[PropertySpec],
    documentation_url: &str,
) -> Vec<Property> {
    for spec in published {
        let stated = spec.property(documentation_url);
        match shared.iter_mut().find(|listed| listed.name == stated.name) {
            Some(listed) => *listed = stated,
            None => shared.push(stated),
        }
    }
    shared
}

/// The same descriptors, each published at the POSITION the catalog records for it: the
/// position a descriptor's own row states where it states one ([`PropertySpec::at_position`]),
/// and otherwise the position the connector's own catalog lists it at, the first of them at
/// `1` — the order the catalog records a connector's create properties in is the order a
/// client collects them in, which is what a console renders the fields of its form in. A
/// SCRIPT option is addressed by its key in a map a job writes, so the catalog publishes no
/// position for one.
fn published_in_order(
    mut shared: HashMap<String, Property>,
    published: &[PropertySpec],
    documentation_url: &str,
) -> HashMap<String, Property> {
    for (position, spec) in published.iter().enumerate() {
        let listed = i32::try_from(position + 1).unwrap_or(i32::MAX);
        let order = spec.order.unwrap_or(listed);
        shared.insert(
            spec.name.to_string(),
            ordered(spec.property(documentation_url), order),
        );
    }
    shared
}

/// The catalog of `connection_type`'s own connector, or `None` where the catalog records
/// nothing about that connector beyond what its family publishes.
///
/// The rows of the connectors read over their PROVIDER'S OWN API are recorded beside these
/// ([`PROVIDER_API_CONNECTORS`](super::provider_api_connectors::PROVIDER_API_CONNECTORS)), and a
/// read resolves a connector against both: which table a row is written in is how the catalog is
/// organised, not something a read of one type answers.
#[must_use]
pub fn connector_profile(connection_type: &str) -> Option<&'static ConnectorProfile> {
    CONNECTOR_PROFILES
        .iter()
        .chain(super::provider_api_connectors::PROVIDER_API_CONNECTORS)
        .find(|profile| profile.connection_type == connection_type)
}

/// Whether `address` writes `key` as one LABEL of its host: the `{key}` placeholder stands in
/// the AUTHORITY of the address ([`authority_of`]) and is closed by the separator that ends one
/// label of a host, so what fills it names a tenant the provider serves an account under rather
/// than a whole address a connection reaches or a segment of a request's path.
fn written_as_a_host_label(address: &str, key: &str) -> bool {
    let placeholder = format!("{{{key}}}");
    let authority = authority_of(address);
    authority
        .match_indices(placeholder.as_str())
        .any(|(at, _)| authority[at + placeholder.len()..].starts_with('.'))
}

/// The authority of `address`: what stands between the scheme's own separator and the path,
/// which is the part of an address a HOST is written in. The addresses this catalog records
/// carry neither a user name nor a port, so neither is stripped from it.
fn authority_of(address: &str) -> &str {
    let after_scheme = address.split_once("://").map_or(address, |(_, rest)| rest);
    // Splitting yields at least one part for any input: the authority of an address whose path
    // begins at the first separator, and the whole of one that carries no path.
    after_scheme.split('/').next().unwrap_or_default()
}

/// The form the catalog publishes for a key a provider's own address writes as one LABEL of its
/// host: what one label of a host name admits — the letters, digits and hyphens a host name is
/// written with, and at most the sixty-three characters one label holds.
const HOST_LABEL_PATTERN: &str = r"^[a-zA-Z0-9-]{1,63}$";

/// What that form requires of the value.
const HOST_LABEL_VALIDATION: &str = "Entry must be in valid subdomain format";

/// What the API version option of a SaaS connector IS, as that connector's catalog publishes
/// it: the version of THAT product's API, named as the product names it, applying to the
/// operation it is read through — the same scope the shared descriptor of that option carries
/// ([`ConnectionFamily::listed_connection_options`]).
const fn api_version(description: &'static str) -> PropertySpec {
    PropertySpec::new("API_VERSION", description).scoped_to(&[DATA_OPERATION_READ])
}

/// What the ENTITY option of a SaaS connector IS, as that connector's catalog publishes it:
/// the entity of THAT product a job works on, named as the product names it, matched against
/// the form such a name is written in — a connector whose catalog records neither is published
/// with what every connector reached over a vendor's API states instead
/// ([`ConnectionFamily::listed_connection_options`]).
const fn entity_name(description: &'static str) -> PropertySpec {
    PropertySpec::new(ENTITY_NAME_OPTION, description)
        .required()
        .scoped_to(&[DATA_OPERATION_READ])
        .matching(ENTITY_NAME_PATTERN, ENTITY_NAME_VALIDATION)
}

/// The same descriptor for a connector whose catalog records nothing of that option beyond the
/// PRODUCT whose entity the value is: what the option IS is composed from the name the catalog
/// publishes that product under
/// ([`naming_the_entity_of_the_product`](super::naming_the_entity_of_the_product)), so a row
/// states the account once rather than spelling the same sentence per connector.
const fn entity_name_of_the_product() -> PropertySpec {
    entity_name(ENTITY_NAME_DESCRIPTION)
}

/// The form the name of an entity of a SaaS product is written in: the name the product's own
/// API addresses the entity by, written as its words and the separators a nested one is
/// addressed through.
pub(super) const ENTITY_NAME_PATTERN: &str = r"^[A-Za-z0-9_][A-Za-z0-9_./-]*$";

/// The form the entity option of the CRM read over the provider's v1.0 API takes: the entities
/// that provider's own API publishes and no other name, which is what its row records for the
/// option instead of the form every entity name is written in ([`ENTITY_NAME_PATTERN`]).
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const FRESHSALES_ENTITY_PATTERN: &str = "^(sales_accounts|contacts)$";

/// The form the entity option of the product-analytics platform takes: the PATH that provider's
/// own API addresses an entity by — the segments of the report the value names and the project
/// the reading is scoped to — which is what its row records for the option instead of the form
/// every entity name is written in ([`ENTITY_NAME_PATTERN`]).
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const MIXPANEL_ENTITY_PATTERN: &str =
    r"^(/[a-z]{6,12})(/[a-z]{4,21})?(/[a-z]{3,6})?(\?project_id=\d+)$";

/// What that form requires of the value, as this connector's own row states it: an entity that
/// product publishes. Recorded beside the pattern, because the catalog publishes the pair
/// together.
const MIXPANEL_ENTITY_VALIDATION: &str = "Entity name must be a valid Mixpanel entity";

/// The form the catalog publishes for the authorization endpoint of the collaboration
/// platform's own provider: the authorize endpoint of ONE tenant on that provider's identity
/// host, the tenant being the label of the path a create fills in. Recorded per connector, like
/// every other published form of an address.
const MICROSOFT_TEAMS_AUTHORIZATION_CODE_URL_PATTERN: &str =
    r"^https:\/\/login\.microsoftonline\.com\/([-0-9a-zA-Z]+)\/oauth2\/v2.0\/authorize";

/// What that form requires of the value.
const MICROSOFT_TEAMS_AUTHORIZATION_CODE_URL_VALIDATION: &str =
    "Entry must be in valid Microsoft Teams Authorization Code URL format.";

/// What that form requires of the value.
pub(super) const ENTITY_NAME_VALIDATION: &str = "Entry must be in entity name format";

/// The create properties a relational engine this service ships both a runtime driver and a
/// FEDERATED-CATALOG connector for publishes: the server it runs on and the port it listens
/// on, the database a job reads or writes, whether the connection to it is encrypted, the
/// parameters the driver appends to the URL it connects with, and the casing a federated
/// catalog matches the engine's own object names by. Published in the order a client collects
/// them in.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): none of it
/// follows from the engine's name, which is why it is recorded per connector.
const FEDERATED_JDBC_PROPERTIES: &[PropertySpec] = &[
    ENGINE_HOST,
    ENGINE_PORT,
    ENGINE_DATABASE,
    ENGINE_ENCRYPTION,
    ENGINE_DRIVER_PARAMETERS,
    ENGINE_CATALOG_CASING,
];

/// The same, for an engine a connection reaches AS a database user of its own: the warehouse
/// runs a job's SQL as that user, so which user it is, is a property of the connection.
const FEDERATED_WAREHOUSE_PROPERTIES: &[PropertySpec] = &[
    ENGINE_HOST,
    ENGINE_PORT,
    ENGINE_DATABASE,
    ENGINE_DATABASE_USER,
    ENGINE_ENCRYPTION,
    ENGINE_DRIVER_PARAMETERS,
    ENGINE_CATALOG_CASING,
];

/// The create properties a DOCUMENT STORE publishes beside the connection string its driver
/// connects with: the server and port the store is reached on where a connection states its
/// address in parts, the database the credentials are authenticated against, whether the
/// connection is encrypted, and the parameters the driver appends to the address it connects
/// with.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const DOCUMENT_STORE_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::new(HOST_PROPERTY, "Hostname.")
        .matching(HOST_NAME_PATTERN, HOST_NAME_VALIDATION)
        .documented(),
    PropertySpec::new(PORT_PROPERTY, "Port number.")
        .matching(PORT_NUMBER_PATTERN, PORT_NUMBER_VALIDATION)
        .documented(),
    // RECORDED: the database the credentials are authenticated against is published as a
    // property of the data a job reads AND writes through such a store, so the descriptor
    // carries both operations as the scopes it applies to.
    PropertySpec::new("AUTHENTICATION_DATABASE", "Authentication database.")
        .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE])
        .documented(),
    ENGINE_ENCRYPTION,
    ENGINE_DRIVER_PARAMETERS,
];

/// The server a relational engine runs on, as its catalog publishes the descriptor: what the
/// value IS, in the catalog's own words — the thing asked for rather than a sentence about the
/// server — and the characters a host name is written with, as the form the catalog publishes
/// for it ([`HOST_NAME_PATTERN`]).
const ENGINE_HOST: PropertySpec = PropertySpec::new(HOST_PROPERTY, "Hostname.")
    .required()
    .matching(HOST_NAME_PATTERN, HOST_NAME_VALIDATION)
    .documented();

/// The port that server listens on; see [`ENGINE_HOST`].
const ENGINE_PORT: PropertySpec = PropertySpec::new(PORT_PROPERTY, "Port number.")
    .required()
    .matching(PORT_NUMBER_PATTERN, PORT_NUMBER_VALIDATION)
    .documented();

/// The database of that engine a job reads or writes; see [`ENGINE_HOST`].
const ENGINE_DATABASE: PropertySpec = PropertySpec::new(DATABASE_PROPERTY, "Database name.")
    .required()
    .documented();

/// The database user a connection reaches such an engine as; see [`ENGINE_HOST`].
const ENGINE_DATABASE_USER: PropertySpec =
    PropertySpec::new("DB_USER", "Database user.").documented();

/// Whether the connection to the engine is encrypted; see [`ENGINE_HOST`].
const ENGINE_ENCRYPTION: PropertySpec = PropertySpec::new(
    ENGINE_ENCRYPTION_PROPERTY,
    "Select whether the connection to the data store is encrypted.",
)
.admitting(BOOLEAN_CHOICES)
.defaulting_to("false")
.documented();

/// The parameters the driver appends to the address it connects with; see [`ENGINE_HOST`].
const ENGINE_DRIVER_PARAMETERS: PropertySpec =
    PropertySpec::new("JDBC_PARAMS", "JDBC parameters.").documented();

/// The casing a federated catalog matches the engine's own object names by; see
/// [`ENGINE_HOST`].
const ENGINE_CATALOG_CASING: PropertySpec =
    PropertySpec::new("CATALOG_CASING_FILTER", "Catalog casing filter.").documented();

/// The form a port is written in: the number a server listens on, which is a whole number
/// between one and the highest port a TCP endpoint is served on.
const PORT_NUMBER_PATTERN: &str =
    r"^([1-9]\d{0,3}|[1-5]\d{4}|6[0-4]\d{3}|65[0-4]\d{2}|655[0-2]\d|6553[0-5])$";

/// What that form requires of the value.
const PORT_NUMBER_VALIDATION: &str = "Entry must be a port number";

/// The form the catalog publishes for the ADDRESS a connection reaches its source at: the
/// characters a host name is written with, which is every character but the ones that would
/// end the host of an address or open a part of one — the separators a query string, a path
/// and a parameter list are written with.
pub(super) const HOST_NAME_PATTERN: &str = r"^[^?&=;/\\()]+$";

/// What that form requires of the value.
pub(super) const HOST_NAME_VALIDATION: &str = "Host contains invalid characters";

/// The key a multi-tenant SaaS product's own subdomain is addressed by.
const SUBDOMAIN: &str = "SUBDOMAIN";

/// The key the identity provider's own catalog addresses the organization's subdomain by: the
/// provider names its keys itself, so this connector's are the provider's own names and not
/// the keyed names the catalog addresses a tenant by elsewhere ([`SUBDOMAIN`]).
const OKTA_SUBDOMAIN: &str = "yourOktaSubdomain";

/// The key that same catalog addresses the organization's own domain by; see
/// [`OKTA_SUBDOMAIN`].
const OKTA_DOMAIN: &str = "oktaDomain";

/// The key the address of a tenant's own instance of a product is addressed by.
const INSTANCE_URL: &str = "INSTANCE_URL";

/// The form a value admitting the two boolean literals is matched against where the
/// connector publishes the match rather than the pair of values: either literal, however it
/// is capitalised.
const BOOLEAN_LITERAL_PATTERN: &str = "^(?i)(true|false)$";

/// What that form requires of the value, as the catalog words it: the value is one of the two
/// literals and nothing else.
const BOOLEAN_LITERAL_VALIDATION: &str = "Entry must be 'true' or 'false' value only";

/// The form a COUNT is written in: a whole number of at least one, which is the form a
/// descriptor the catalog records as taking a count publishes for its value.
const WHOLE_NUMBER_PATTERN: &str = r"^[1-9]\d*$";

/// What that form requires of the value.
const WHOLE_NUMBER_VALIDATION: &str = "Entry must be a whole number";

/// The edge locations of the messaging platform's own network a connection may send its
/// requests through, each under the location the provider names it by: RECORDED catalog data,
/// as every connector row is ([`CONNECTOR_PROFILES`]).
const TWILIO_EDGE_LOCATIONS: &[PublishedValue] = &[
    value("ashburn").named("Ashburn"),
    value("umatilla").named("Umatilla"),
    value("dublin").named("Dublin"),
    value("frankfurt").named("Frankfurt"),
    value("sao-paulo").named("Sao Paulo"),
    value("singapore").named("Singapore"),
    value("sydney").named("Sydney"),
    value("tokyo").named("Tokyo"),
    value("roaming").named("Roaming"),
];

/// The form such an edge location is written in: the location's own name, in the lower-case
/// words the provider writes it as.
const EDGE_LOCATION_PATTERN: &str = r"^[a-z]+(-[a-z]+)*$";

/// What that form requires of the value.
const EDGE_LOCATION_VALIDATION: &str = "Entry must be in valid edge location format";

/// The environments of a product a connection may be created against, where the product runs
/// a separate one for the customer's own trials of it.
const PRODUCT_ENVIRONMENTS: &[PublishedValue] = &[
    described_value(
        PRODUCTION_ENVIRONMENT,
        "The production environment of the product.",
    ),
    described_value(
        SANDBOX_ENVIRONMENT,
        "The customer's own test environment of the product.",
    ),
];

/// The environment of a product its customers' own data lives in, as the catalog names it —
/// the name an environment is published under wherever the document names one: as a value the
/// environment selector admits, and as the label of the address of the authorization server
/// that environment is authorized against.
pub const PRODUCTION_ENVIRONMENT: &str = "Production";

/// The environment a customer tests against; see [`PRODUCTION_ENVIRONMENT`].
pub const SANDBOX_ENVIRONMENT: &str = "Sandbox";

/// The environment a customer runs a release candidate against, as the providers that publish one
/// name it; see [`PRODUCTION_ENVIRONMENT`].
pub const STAGING_ENVIRONMENT: &str = "Staging";

/// Where in the request a connector writes a value travels when it travels in the request's
/// BODY, one of the modelled `PropertyLocation` values
/// ([`crate::ops::types::PROPERTY_LOCATION_VALUES`]): the place a token exchange carries the
/// values it posts.
pub(super) const PROPERTY_LOCATION_BODY: &str = "BODY";

/// The form the token endpoint of a LAKEHOUSE WORKSPACE is written in: the address of the
/// workspace's own identity endpoint on any of the clouds the vendor serves a workspace on,
/// the workspace itself being the labels of the host a create writes. See
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a
/// connector's own published form follows.
const DATABRICKS_TOKEN_URL_PATTERN: &str = r"^https://[A-Za-z0-9-]+([.][A-Za-z0-9-]+)*[.](cloud[.]databricks[.]com|databricks[.]com|azuredatabricks[.]net|gcp[.]databricks[.]com)/oidc/v1/token$";

/// What that form requires of the value.
const DATABRICKS_TOKEN_URL_VALIDATION: &str =
    "Entry must be the /oidc/v1/token endpoint of a Databricks workspace.";

/// What the token endpoint of a lakehouse WORKSPACE is, as that connector's row publishes the
/// account: the identity endpoint of the SAME workspace the instance address names, with an
/// address of one written out.
///
/// RECORDED catalog text, as every connector row is ([`CONNECTOR_PROFILES`]).
const DATABRICKS_TOKEN_URL_DESCRIPTION: &str =
    "The OIDC token endpoint of the same Databricks workspace as the instance URL, for example \
     https://my-workspace.cloud.databricks.com/oidc/v1/token.";

/// The form the token endpoint of the same vendor's TABLE CATALOG is written in, as that
/// connector's own row records it: the identity endpoint of a workspace on the vendor's own
/// cloud, whose trailing separator the form admits. RECORDED per row, which is why the lakehouse
/// warehouse and the table catalog of one vendor publish forms of their own
/// ([`DATABRICKS_TOKEN_URL_PATTERN`]).
const DATABRICKS_REST_CATALOG_TOKEN_URL_PATTERN: &str =
    r"^https://[a-zA-Z0-9-]+\.cloud\.databricks\.com/oidc/v1/token/?$";

/// The descriptor a connector's row publishes for the SCOPES its token is asked for where the
/// catalog publishes the access under the label it gives the OAuth scopes: the access such a row
/// records is the value the property takes, and the caller reads it as it reads the access of
/// every other connector's token.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the label follows
/// from neither the member's name nor the access the row publishes.
const PUBLISHED_OAUTH_SCOPES: PropertySpec = PropertySpec::restating("Scope")
    .published()
    .labelled(OAUTH_SCOPES_DISPLAY_NAME);

/// The label such a row publishes that member under: the scopes of an OAuth2 authorization,
/// named as the catalog names them rather than as the member is spelled.
const OAUTH_SCOPES_DISPLAY_NAME: &str = "OAuth Scopes";

/// What an authentication with the credentials the CONNECTOR ITSELF defines the keys of is, as
/// the rows of the table catalogs publish the account: authentication of the connector's own
/// kind, named as those rows word it rather than as the modelled value is written
/// ([`authentication_type_description`](super::authentication_type_description) composes the
/// account of a mechanism no row words itself).
const CONNECTOR_DEFINED_AUTHENTICATION_ACCOUNT: &str = "Custom Authentication";

/// What an authentication with an ACCOUNT of the source is, as the rows of the engines reached
/// by a JDBC driver publish the account, and the label they publish that mechanism under: the
/// mechanism named as a sentence names it, where the value a create states stays the modelled
/// one.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): two connectors
/// reached with an account of their own are published with whatever each of their rows records,
/// which is why neither the account nor the label follows the modelled value.
const ACCOUNT_AUTHENTICATION_ACCOUNT: &str = "Basic Authentication";

/// See [`ACCOUNT_AUTHENTICATION_ACCOUNT`].
const ACCOUNT_AUTHENTICATION_LABEL: &str = "Basic";

/// The create properties a LAKEHOUSE WAREHOUSE publishes: the path the workspace publishes the
/// warehouse on and the identifier of the warehouse itself, the casing a federated catalog
/// matches its object names by, how the connection vends the credentials a job reads the
/// tables with, the certificate the workspace presents, and the proxy the caller routes the
/// connector's traffic through — the host and port it listens on, how the connector uses it
/// and the protocol it is addressed over.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const LAKEHOUSE_WAREHOUSE_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::new(
        "HTTP_PATH",
        "Enter the HTTP path of the SQL warehouse a job runs its statements against.",
    )
    .required(),
    PropertySpec::new(
        "WAREHOUSE_ID",
        "Enter the identifier of the SQL warehouse a job runs its statements against.",
    )
    .documented(),
    ENGINE_CATALOG_CASING,
    PropertySpec::new(
        "CREDENTIAL_VENDING_MODE",
        "Select how this connection vends the credentials a job reads the warehouse's tables \
         with.",
    )
    .documented(),
    PropertySpec::new(
        "CUSTOM_CERT_S3_LOCATION",
        "Enter the Amazon S3 location of the certificate the workspace presents.",
    )
    .documented(),
    PROXY_HOST,
    PROXY_PORT,
    PROXY_MODE,
    PROXY_PROTOCOL,
];

/// The server a proxy of the caller's runs on; see [`LAKEHOUSE_WAREHOUSE_PROPERTIES`].
const PROXY_HOST: PropertySpec = PropertySpec::new(
    "PROXY_HOST",
    "Enter the host name of the proxy this connection's traffic is routed through.",
)
.documented();

/// The port that proxy listens on; see [`LAKEHOUSE_WAREHOUSE_PROPERTIES`].
const PROXY_PORT: PropertySpec = PropertySpec::new(
    "PROXY_PORT",
    "Enter the port that proxy listens on.",
)
.matching(PORT_NUMBER_PATTERN, PORT_NUMBER_VALIDATION)
.documented();

/// How the connector uses that proxy; see [`LAKEHOUSE_WAREHOUSE_PROPERTIES`].
const PROXY_MODE: PropertySpec = PropertySpec::new(
    "PROXY_MODE",
    "Select how the connector routes its traffic through that proxy.",
)
.documented();

/// The protocol that proxy is addressed over; see [`LAKEHOUSE_WAREHOUSE_PROPERTIES`].
const PROXY_PROTOCOL: PropertySpec = PropertySpec::new(
    "PROXY_PROTOCOL",
    "Select the protocol that proxy is addressed over.",
)
.documented();

/// The two values a property that takes a boolean admits, each under the label a console
/// renders it as, because the value as written is the literal a request sends rather than a
/// word a user reads.
pub(super) const BOOLEAN_CHOICES: &[PublishedValue] = &[
    described_value("true", "True").named("True"),
    described_value("false", "False").named("False"),
];

/// The form the short code of a Commerce Cloud realm is written in: the realm's own
/// identifier, which is written as letters, digits and separators and addresses the
/// provider's token endpoint.
const SHORT_CODE_PATTERN: &str = r"^[a-zA-Z0-9_-]+$";

/// The form the id of a Commerce Cloud organization is written in: the prefix the provider
/// writes such an id under, followed by the realm and instance it names.
const ORGANIZATION_ID_PATTERN: &str = r"^f_ecom_[a-zA-Z0-9_]+$";

/// The form the id of a Commerce Cloud site is written in: the site's own identifier.
const SITE_ID_PATTERN: &str = r"^[a-zA-Z0-9_-]+$";

/// One row per connector whose own catalog this service records, over the shared descriptors
/// of the family the connector's type is reached by.
///
/// RECORDED catalog data. Each row is the connector's own published configuration: the
/// addresses of the provider's own authorization server, the keys the provider's credential
/// map is keyed by, the tenant keys the product addresses an account by, and the versions of
/// the provider's API the connector reads through. None of it follows from the connection
/// type's name or from its family, which is why it is recorded per connector.
pub const CONNECTOR_PROFILES: &[ConnectorProfile] = &[
    profile("SALESFORCE")
        .properties(&[
            PropertySpec::new(INSTANCE_URL, "Enter your Salesforce instance URL.")
                .required()
                // The address of a tenant's own instance takes the form every address of
                // this document does ([`ENDPOINT_URL_PATTERN`]).
                .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
                .documented(),
            PropertySpec::new(
                "SALESFORCE_ENVIRONMENT",
                "Select the Salesforce environment to connect to.",
            )
            .required()
            // The environment decides which of the provider's authorization servers the user
            // is sent to, so it is supplied in that exchange rather than on the create.
            .supplied_at_authentication()
            .admitting(PRODUCT_ENVIRONMENTS)
            .defaulting_to(PRODUCTION_ENVIRONMENT)
            .documented(),
        ])
        .options(&[
            api_version("Select the Salesforce API version.")
                .required()
                .admitting(SALESFORCE_API_VERSIONS)
                .defaulting_to(SALESFORCE_DEFAULT_API_VERSION)
                .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "TRANSFER_MODE",
                "Select the Salesforce API the records are transferred through.",
            )
            .admitting(&[
                described_value("AUTOMATIC", "The API the record volume calls for.")
                    .named("Automatic"),
                described_value("BULKV2", "The Salesforce Bulk API.").named("Bulk API"),
                described_value("REST_SYNC", "The Salesforce REST API.").named("REST API"),
            ])
            .defaulting_to("AUTOMATIC")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "ALLOW_SKIP_COMPOUND_FIELDS",
                "Select whether the compound fields of an entity are skipped rather than read.",
            )
            .admitting(BOOLEAN_CHOICES)
            .defaulting_to("false")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "FAIL_ON_FIRST_ERROR",
                "Select whether a transfer stops at the first record Salesforce rejects.",
            )
            .admitting(BOOLEAN_CHOICES)
            .defaulting_to("false")
            .scoped_to(&[DATA_OPERATION_READ]),
        ])
        .authorization_urls(SALESFORCE_AUTHORIZATION_URLS)
        .token_urls(SALESFORCE_TOKEN_URLS)
        // The caller PICKS which of the provider's authorization servers the connection is
        // authorized against, and the connector states in its own words what picking one means.
        // The choice is made in the authorization exchange the address is read in, which is the
        // phase this connector's catalog records for it; the catalog publishes no form for the
        // address, because what the caller writes is one of the published addresses rather than
        // an address of its own tenant.
        .oauth2(&[PropertySpec::new(
            "AuthorizationCodeUrl",
            SALESFORCE_AUTHORIZATION_CODE_URL_DESCRIPTION,
        )
        .supplied_at_authentication()])
        // The provider issues the client application of this service as well, so a connection
        // authorized through it names no application of the caller's own.
        .requiring(&[("UserManagedClientApplicationClientId", false)])
        .asking_for("api refresh_token id"),
    profile("SALESFORCEPARDOT")
        .properties(&[
            PropertySpec::new(INSTANCE_URL, "Enter your Salesforce Pardot instance URL.")
                .required()
                // The provider serves this product's API at one address for every tenant, so
                // that address is the one value the property admits and the value a create
                // that states none is served with.
                .admitting(PARDOT_INSTANCE_URLS)
                .defaulting_to(PARDOT_INSTANCE_URL)
                // The address of a tenant's own instance takes the form every address of this
                // document does ([`ENDPOINT_URL_PATTERN`]).
                .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
            PropertySpec::new(
                "SALESFORCE_ENVIRONMENT",
                "Select the Salesforce environment to connect to.",
            )
            .required()
            // The same selector the other products of this vendor publish, and for the same
            // reason: it decides which of the provider's authorization servers the user is
            // sent to, so it is supplied in that exchange.
            .supplied_at_authentication()
            .admitting(PRODUCT_ENVIRONMENTS)
            .defaulting_to(PRODUCTION_ENVIRONMENT),
            // The BUSINESS UNIT whose prospects the connection reads, matched against the form
            // that vendor writes the identifier of one of its records in
            // ([`PARDOT_BUSINESS_UNIT_ID_PATTERN`]).
            PropertySpec::new(
                "PARDOT_BUSINESS_UNIT_ID",
                "Enter your Pardot business unit ID.",
            )
            .required()
            .matching(
                PARDOT_BUSINESS_UNIT_ID_PATTERN,
                "Entry must be in valid Pardot business unit ID format",
            ),
        ])
        .authorization_urls(SALESFORCE_AUTHORIZATION_URLS)
        .token_urls(SALESFORCE_TOKEN_URLS)
        // Both of the provider's endpoints are published per ENVIRONMENT of the product and the
        // caller picks the one its account lives on, which this connector states in its own
        // words: picking an authorization server picks the environment of THIS product, and
        // picking a token endpoint picks the environment of the vendor's platform the token is
        // issued on. A token cannot be obtained at all without that address, so it is due of
        // every create of such a connection.
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCodeUrl",
                "Select an authentication code URL to access Salesforce Pardot Production \
                 (default option) or Sandbox (2nd option) environment.",
            )
            .supplied_at_authentication(),
            PropertySpec::new(
                "TokenUrl",
                "Select a token URL to access Salesforce Production (default option) or Sandbox \
                 (2nd option) environment.",
            )
            .required(),
        ])
        // The connected app the caller registers is registered with the VENDOR's own platform,
        // which this product is one of, and the provider authorizes a caller that registers
        // none: its credential is not due of a create that presents it.
        .registered_with("Salesforce")
        .requiring(&[(USER_MANAGED_CLIENT_SECRET_PROPERTY, false)])
        .asking_for("pardot_api refresh_token api offline_access"),
    // The marketing platform whose provider authorizes the client APPLICATION of the tenant
    // rather than a user, so the grant its token is obtained by is the client-credentials one
    // and every conditional requirement of its credentials names that grant.
    profile("SALESFORCEMARKETINGCLOUD")
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .properties(&[
            PropertySpec::new(
                SUBDOMAIN,
                "The subdomain of the Salesforce Marketing Cloud tenant this connection reads.",
            )
            .required(),
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the Salesforce Marketing Cloud tenant this connection reads.",
            )
            .required()
            // The provider serves this tenant's own API on the tenant's own host, so the
            // address of that host is the value a create that states none is served with,
            // written over the same tenant key its endpoints are
            // ([`MARKETING_CLOUD_INSTANCE_URL`]).
            .defaulting_to(MARKETING_CLOUD_INSTANCE_URL)
            // The address of a tenant's own instance takes the form every address of this
            // document does ([`ENDPOINT_URL_PATTERN`]).
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .authorization_urls(&[described_value(
            "https://{SUBDOMAIN}.auth.marketingcloudapis.com/v2/authorize",
            "SalesforceMarketingCloud auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://{SUBDOMAIN}.auth.marketingcloudapis.com/v2/token",
            "SalesforceMarketingCloud Production token URL.",
        )])
        // The provider runs one token endpoint per TENANT, on that tenant's own subdomain, so
        // the address is the caller's to write when the connection is created and its value is
        // matched against the form a Marketing Cloud token endpoint is written in. The access
        // the exchange asks for outlives the user's own session, which is what a refresh token
        // is issued for, and the provider is asked for the tenant's consent to it: both are
        // values this connector supplies and the caller reads, each due of a create stating the
        // grant whose exchange reads them.
        .oauth2(&[
            PropertySpec::new("TokenUrl", "SalesforceMarketingCloud Production token URL.")
                .required()
                .supplied_at_connection_creation()
                .matching(
                    MARKETING_CLOUD_TOKEN_URL_PATTERN,
                    "entry must be a valid Salesforce Marketing Cloud token url",
                ),
            PropertySpec::new("AccessType", ACCESS_TYPE_DESCRIPTION)
                .published()
                .supplied_at_authentication()
                .defaulting_to(OFFLINE_ACCESS)
                .due_of_the_connectors_grant(),
            prompt(ASK_FOR_THE_USERS_CONSENT_PROMPT),
        ]),
    profile("SALESFORCECOMMERCECLOUD")
        // The provider authorizes the client APPLICATION of the realm rather than a user, so
        // the grant its token is obtained by is the client-credentials one and the credentials
        // that grant calls for are the ones a create of such a connection states.
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .properties(&[
            PropertySpec::new(
                "SHORT_CODE",
                "Enter the short code of your Commerce Cloud realm.",
            )
            .required()
            // The realm's short code is what the provider's token endpoint is addressed by,
            // so it is supplied in the authorization exchange and not on the create.
            .supplied_at_authentication()
            .matching(SHORT_CODE_PATTERN, "Entry must be in valid short code format"),
            PropertySpec::new(
                "ORGANIZATION_ID",
                "Enter the organization ID of your Commerce Cloud instance.",
            )
            .required()
            .matching(
                ORGANIZATION_ID_PATTERN,
                "Entry must be in valid organization ID format",
            ),
            PropertySpec::new(
                "SITE_ID",
                "Enter the site ID of your Commerce Cloud instance.",
            )
            .required()
            .matching(SITE_ID_PATTERN, "Entry must be in valid site ID format"),
        ])
        .authorization_urls(&[described_value(
            "https://account.demandware.com/dwsso/oauth2/authorize",
            "SalesforceCommerceCloud Production auth code URL.",
        )
        .named(PRODUCTION_ENVIRONMENT)])
        // The provider issues the realm's tokens at ONE endpoint of its own, which the catalog
        // publishes as the value the property takes when a create states none and matches the
        // value against that endpoint's own address; its authorization server is asked for the
        // realm's consent to the access the token is issued against; and the access itself is
        // one the CALLER states for this connector, under the label and the account its own
        // catalog publishes for that key.
        .oauth2(&[
            PropertySpec::new(
                "TokenUrl",
                "SalesforceCommerceCloud Production token URL.",
            )
            .required()
            .supplied_at_connection_creation()
            .defaulting_to(COMMERCE_CLOUD_TOKEN_URL)
            .matching(
                COMMERCE_CLOUD_TOKEN_URL_PATTERN,
                "Entry must be a valid Salesforce Commerce Cloud token url",
            ),
            PropertySpec::new(
                "OAuthScopes",
                "Add one or more scopes. Separate each scope with a space.",
            )
            .required()
            .labelled("OAuth scopes"),
            prompt(ASK_FOR_THE_USERS_CONSENT_PROMPT),
        ])
        // The connected app the caller registers is registered with the product as this catalog
        // names it, and the credentials it is authorized with are held in a secret of this
        // cloud, which every create of such a connection names.
        .registered_with("SalesforceCommerceCloud")
        .requiring_the_stored_secret(),
    profile("FACEBOOKADS")
        .options(&[api_version("Select the Facebook Ads API version.")
            .required()
            .admitting(FACEBOOK_GRAPH_API_VERSIONS)
            .defaulting_to("v21.0")])
        .authorization_urls(&[
            described_value(
                "https://www.facebook.com/v17.0/dialog/oauth",
                "FacebookAds v17.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v18.0/dialog/oauth",
                "FacebookAds v18.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v19.0/dialog/oauth",
                "FacebookAds v19.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v20.0/dialog/oauth",
                "FacebookAds v20.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v21.0/dialog/oauth",
                "FacebookAds v21.0 auth code URL.",
            ),
        ])
        .token_urls(&[
            described_value(
                "https://graph.facebook.com/v17.0/oauth/access_token",
                "FacebookAds v17.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v18.0/oauth/access_token",
                "FacebookAds v18.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v19.0/oauth/access_token",
                "FacebookAds v19.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v20.0/oauth/access_token",
                "FacebookAds v20.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v21.0/oauth/access_token",
                "FacebookAds v21.0 token URL.",
            ),
        ])
        .asking_for("ads_management,ads_read,read_insights,business_management")
        // The provider is asked for access that outlives the user's own session, which is what
        // a refresh token is issued for, and to show the user its consent screen when they are
        // sent to it: the exchange states both and the caller reads them, so each is due of a
        // create stating the grant whose leg that exchange is.
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCodeUrl",
                "Select an authentication code URL to access FacebookAds instance.",
            ),
            PropertySpec::new("AccessType", ACCESS_TYPE_DESCRIPTION)
                .published()
                .supplied_at_authentication()
                .defaulting_to(OFFLINE_ACCESS)
                .due_of_the_connectors_grant(),
            prompt(ASK_FOR_THE_USERS_CONSENT_PROMPT),
        ]),
    // The page-metrics connector of the same Graph API: authorized against the same releases of
    // it, one address per release, and the one the exchange is sent to follows the release this
    // connector reads through rather than being picked by the caller — so its row publishes the
    // address as the SERVICE's to supply.
    profile("FACEBOOKPAGEINSIGHTS")
        .authorization_urls(FACEBOOK_PAGE_INSIGHTS_AUTHORIZATION_URLS)
        .token_urls(FACEBOOK_PAGE_INSIGHTS_TOKEN_URLS)
        .oauth2(&[PropertySpec::restating("AuthorizationCodeUrl").published()])
        .asking_for("pages_read_engagement read_insights"),
    profile("INSTAGRAMADS")
        .authorization_urls(INSTAGRAM_ADS_AUTHORIZATION_URLS)
        .token_urls(&[described_value(
            "https://api.instagram.com/oauth/access_token",
            "InstagramAds token URL.",
        )])
        .asking_for("instagram_basic ads_read"),
    profile("DATADOG")
        .credentials(&[
            PropertySpec::new("API_KEY", "Your Datadog API key.")
                .required()
                .credential(),
            PropertySpec::new("APPLICATION_KEY", "Your Datadog application key.")
                .required()
                .credential(),
        ])
        .options(&[api_version("Select the Datadog API version.")
            .required()
            .admitting(&[
                described_value("v1", "The v1 release of the Datadog API."),
                described_value("v2", "The v2 release of the Datadog API."),
            ])
            .defaulting_to("v2")])
        // The credentials this connector's own provider issues are held in a secret of this
        // cloud, which every create of such a connection names.
        .requiring_the_stored_secret(),
    profile("DYNATRACE").credentials(&[PropertySpec::new(
        "apiToken",
        "Your Dynatrace instance's REST API token.",
    )
    .required()
    .credential()]),
    // The CRM read with the pair of credentials the account issues, under the keys that provider
    // names them by and with the provider's own instruction for the first of them: one version of
    // its API a job reads through, and the entities that version publishes.
    profile("FRESHSALES")
        .credentials(&[
            // The provider names the keys it issues itself, and this connector's row publishes
            // each of them under the key as that provider writes it, with the provider's own
            // instruction for what to supply under it: the first key carries the literal the
            // provider's scheme names, the second the API key the account was issued.
            PropertySpec::new("apiKey", "Please provide 'token' as value.")
                .required()
                .credential()
                .labelled("apiKey"),
            PropertySpec::new(
                "apiSecretKey",
                "Please provide your Freshsales API key as value.",
            )
            .required()
            .credential()
            .labelled("apiSecretKey"),
        ])
        .options(&[
            api_version("Select the Freshsales API version.")
                .required()
                .admitting(&[value("v1.0")])
                .defaulting_to("v1.0"),
            // The entities of this product a job reads are the ones the provider's own API
            // publishes, so the form the option's value takes admits those names and no other.
            entity_name("Select the Freshsales entity a job reads.")
                .matching(FRESHSALES_ENTITY_PATTERN, ENTITY_NAME_VALIDATION),
        ]),
    // The delivery platform read with the API key the account issues, under the key the provider
    // names it by: the key itself, the one version of its API a job reads through, and the secret
    // of this cloud every create of such a connection names the credentials in.
    profile("SENDGRID")
        .credentials(&[PropertySpec::new("apiKey", "Enter your SendGrid API key.")
            .required()
            .credential()
            .labelled("API Key")])
        .options(&[api_version("Select the SendGrid API version.")
            .required()
            .admitting(&[described_value("v3", "SendGrid v3 API version.")])
            .defaulting_to("v3")
            .scoped_to(&[DATA_OPERATION_READ])])
        .requiring_the_stored_secret()
        // The label this row records is the one the catalog publishes for a connector it files
        // under the protocol token, which is not the label a row recording none of its own is
        // served for a type published under its vendor id
        // ([`secret_arn_property`](super::secret_arn_property) answers this type from the row).
        .publishing_the_secret_as(REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME)
        .matching_the_secret(SECRET_ARN_PATTERN, SECRETS_MANAGER_ARN_VALIDATION),
    profile("PENDO")
        .credentials(&[PropertySpec::new(
            "apiKey",
            "Your Pendo integration key.",
        )
        .required()
        .credential()])
        .options(&[
            api_version("Select the Pendo API version.")
                .required()
                .admitting(&[value("v1")])
                .defaulting_to("v1")
                .scoped_to(&[DATA_OPERATION_READ]),
            entity_name("Select the Pendo entity a job reads."),
        ]),
    // The delivery platform whose API is called with the token the account issues, sent under
    // the key that provider names its token header by — which is the key the connector defines
    // and the one a create states the credential under.
    profile("CIRCLECI")
        .credentials(&[PropertySpec::new(
            "Circle-Token",
            "Your CircleCI personal API token.",
        )
        .required()
        .credential()
        // The label the provider publishes its own token under, which names the platform the
        // token is issued by and is not the label the key's own words compose.
        .labelled("CircleCI Token")
        .located_in(PROPERTY_LOCATION_HEADER)])
        // The one version of the provider's API a job reads this platform through, published
        // with what that version is and as the version a job that names none reads through.
        .options(&[api_version("Select the CircleCI API version.")
            .required()
            .admitting(&[described_value("v2", "The v2 release of the CircleCI API.")])
            .defaulting_to("v2")])
        // The token this provider issues is held in a secret of this cloud, which every create
        // of such a connection names.
        .requiring_the_stored_secret(),
    // The work-tracking platform reached either through its own authorization server or with a
    // PERSONAL ACCESS TOKEN the account issues, which is what that provider calls the
    // credential its connector defines the key of — and what its catalog publishes the custom
    // mechanism as.
    profile("ASANA")
        .properties(&[PropertySpec::new(
            INSTANCE_URL,
            "Enter the address of the Asana API this connection reads through.",
        )
        .required()
        // The address of a tenant's own instance takes the form every address of this
        // document does ([`ENDPOINT_URL_PATTERN`]).
        .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
        .documented()])
        .credentials(&[PropertySpec::new("patToken", "Your Asana PAT Token.")
            .required()
            .credential()
            .labelled("PAT Token")])
        // The credential this connector defines is the personal access token the provider
        // issues, so the authentication type it stands for is published as that token's own.
        .describing_authentication(&[(AUTHENTICATION_TYPE_CUSTOM, "PAT Authentication")])
        .authorization_urls(&[described_value(
            "https://app.asana.com/-/oauth_authorize",
            "Select an authentication code URL to access Asana instance.",
        )])
        .token_urls(&[described_value(
            "https://app.asana.com/-/oauth_token",
            "Asana Production token URL.",
        )])
        // Every create of such a connection WRITES the address of the provider's token
        // endpoint, which the catalog publishes as the value to write and matches against the
        // form that provider's own endpoint is written in — the account of the endpoint being
        // the one this row already publishes with the address.
        .oauth2(&[PropertySpec::restating("TokenUrl")
            .required()
            .supplied_at_connection_creation()
            .matching(
                ASANA_TOKEN_URL_PATTERN,
                "Entry must be in valid Asana token url format",
            )])
        .asking_for("default"),
    // The vendor's own warehouse, whose connector THIS SERVICE maintains: a connection is
    // created with the members of the service-account key the vendor issues, whose keys the
    // connector itself defines, beside the encoded key file its Spark driver loads; it names the
    // project the warehouse's data lives in and how a catalog federation folds the names it
    // reports; and the one connector is what every runtime loads, so each of them is configured
    // with that connector's own parameters ([`BIGQUERY_ENVIRONMENTS`]).
    profile("BIGQUERY")
        .properties(&[
            PropertySpec::new(
                "PROJECT_ID",
                "Enter the id of the Google Cloud project this connection reads.",
            )
            .required()
            .documented(),
            PropertySpec::new(
                "CATALOG_CASING_FILTER",
                "Select how a federated catalog folds the case of the names it reports.",
            )
            .documented(),
        ])
        .credentials(BIGQUERY_SERVICE_ACCOUNT_KEY)
        .in_environments(BIGQUERY_ENVIRONMENTS),
    // The ads platform whose API is called with a developer token issued to the account the
    // calls are made under, and on behalf of the manager account that account belongs to: both
    // are the connection's own properties rather than credentials, because neither authorizes
    // the call — the access token does.
    profile("GOOGLEADS")
        .properties(&[
            PropertySpec::new(
                "DEVELOPER_TOKEN",
                "Enter the developer token the Google Ads API Center granted your account's \
                 API access under.",
            )
            .required()
            .matching(
                GOOGLE_ADS_DEVELOPER_TOKEN_PATTERN,
                "Entry must be in valid developer token format",
            )
            .documented(),
            PropertySpec::new(
                "MANAGER_ID",
                "Enter the customer ID of the Google Ads manager account the API calls are made \
                 on behalf of.",
            )
            // A connection reading the account's own data names no manager account, so the
            // value is one a create may leave unset.
            .labelled("Manager Account ID")
            .matching(
                GOOGLE_ADS_CUSTOMER_ID_PATTERN,
                "Entry must be in valid customer ID format",
            )
            .documented(),
        ])
        .authorization_urls(GOOGLE_ADS_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_ADS_TOKEN_URLS)
        .oauth2(GOOGLE_AUTHORIZED_OAUTH2_PROPERTIES)
        // The provider authorizes a caller that names no connected app of its own, so the
        // credential of the caller's application is not due of a create that presents it.
        .requiring(GOOGLE_AUTHORIZED_OAUTH2_REQUIREMENTS)
        .asking_for("https://www.googleapis.com/auth/adwords"),
    profile("GOOGLESHEETS")
        .authorization_urls(GOOGLE_SHEETS_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_SHEETS_TOKEN_URLS)
        // The code itself is published with this connector's own account of what it is: the
        // value the third leg of the authorization-code grant exchanges for a token. So is the
        // token the exchange yields, named as this product's own catalog names it. The ACCESS
        // the token is asked for is published as the configuration publishes it for every
        // connector — one account of what a scope is, under one label — with this connector's
        // own scopes as the value it takes.
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCode",
                "The OAuth2 authorization code that can be exchanged for an access token or refresh \
                 token.",
            ),
            PropertySpec::new(
                "ACCESS_TOKEN",
                "OAuth2 access token for authenticating with Google Sheets.",
            )
            .credential(),
            GOOGLE_TOKEN_URL,
            GOOGLE_OFFLINE_ACCESS_TYPE,
            GOOGLE_PROMPT,
        ])
        .requiring(GOOGLE_AUTHORIZED_OAUTH2_REQUIREMENTS)
        .asking_for("https://www.googleapis.com/auth/spreadsheets.readonly"),
    profile("GOOGLEANALYTICS4")
        .authorization_urls(GOOGLE_ANALYTICS_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_ANALYTICS_TOKEN_URLS)
        .oauth2(GOOGLE_AUTHORIZED_OAUTH2_PROPERTIES)
        .requiring(GOOGLE_AUTHORIZED_OAUTH2_REQUIREMENTS)
        .asking_for("https://www.googleapis.com/auth/analytics.readonly"),
    profile("GOOGLESEARCHCONSOLE")
        .authorization_urls(GOOGLE_SEARCH_CONSOLE_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_SEARCH_CONSOLE_TOKEN_URLS)
        .oauth2(GOOGLE_AUTHORIZED_OAUTH2_PROPERTIES)
        .requiring(GOOGLE_AUTHORIZED_OAUTH2_REQUIREMENTS)
        .asking_for("https://www.googleapis.com/auth/webmasters.readonly"),
    // The object store of the same vendor, reached not through its authorization server but
    // with the service-account key its connector is given — the same credential the vendor's
    // warehouse connector takes, under the key that connector publishes.
    profile("GOOGLECLOUDSTORAGE").credentials(&[PropertySpec::new(
        "credentials",
        "Your Google Cloud service account key, base64 encoded.",
    )
    .required()
    .credential()]),
    profile("HUBSPOT")
        .authorization_urls(&[described_value(
            "https://app.hubspot.com/oauth/authorize",
            "HubSpot auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.hubapi.com/oauth/v1/token",
            "HubSpot token URL.",
        )])
        .oauth2(&[PropertySpec::new("AuthorizationCode", "Authorization Code.")])
        .asking_for("crm.objects.contacts.read"),
    // The messaging platform whose authorization server the CALLER addresses when the connection
    // is created, and whose token is asked for the conversation histories and listings its own
    // catalog names.
    profile("SLACK")
        .authorization_urls(&[described_value(
            "https://slack.com/oauth/v2/authorize",
            "Slack auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://slack.com/api/oauth.v2.access",
            "Slack token URL.",
        )])
        .oauth2(&[PropertySpec::restating("AuthorizationCodeUrl").supplied_at_authentication()])
        .asking_for(SLACK_SCOPE),
    profile("ZENDESK")
        // Every create of a connection of this connector names the secret its credentials are
        // held in, as the catalog publishes it for this row.
        .requiring_the_stored_secret()
        // The entities this connector reads are picked from the ones the account holds rather
        // than written out, so the catalog publishes no form for that option on this row.
        .publishing_no_entity_form()
        .properties(&[
            PropertySpec::new(
                SUBDOMAIN,
                "The subdomain of the Zendesk account this connection reads.",
            )
            .required(),
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the Zendesk account this connection reads.",
            )
            .required()
            // The provider serves this account's own endpoints on the tenant's own host, so
            // the address of that host is the value a create that states none is served with,
            // written over the same tenant key its endpoints are
            // ([`ZENDESK_INSTANCE_URL`]).
            .defaulting_to(ZENDESK_INSTANCE_URL)
            // The address of a tenant's own instance takes the form every address of this
            // document does ([`ENDPOINT_URL_PATTERN`]).
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        // The one version of the provider's API this connector reads and writes entities
        // through, published with what that version IS and with both operations a job performs
        // through it.
        .options(&[api_version("Select the Zendesk API version.")
            .required()
            .admitting(&[described_value("v2", "Zendesk v2 API version.")])
            .defaulting_to("v2")
            .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE])])
        .authorization_urls(&[described_value(
            "https://{SUBDOMAIN}.zendesk.com/oauth/authorizations/new",
            "Zendesk auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://{SUBDOMAIN}.zendesk.com/oauth/tokens",
            "Zendesk token URL.",
        )])
        // The connector publishes its own account of each endpoint, which names the product and
        // the environment of it the published address addresses. Both are addressed on the
        // TENANT's own host, so the value is the caller's to pick rather than one the service
        // supplies, and the token endpoint — without which no token can be obtained — is due of
        // every create and matched against the form that provider writes it in.
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCodeUrl",
                "Select an authentication code URL to access Zendesk Production (default \
                 option).",
            ),
            PropertySpec::new(
                "TokenUrl",
                "Select a token URL to access Zendesk Production (default option).",
            )
            .required()
            .matching(ZENDESK_TOKEN_URL_PATTERN, ZENDESK_TOKEN_URL_VALIDATION),
        ])
        .asking_for("read write"),
    profile("JIRACLOUD")
        // The site the issues are read from is the tenant's own Atlassian domain, which is what
        // a create of such a connection has to name.
        .properties(&[PropertySpec::new(
            "DOMAIN_URL",
            "Enter the URL of the Jira Cloud site this connection reads.",
        )
        .required()
        .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)])
        .authorization_urls(&[described_value(
            "https://auth.atlassian.com/authorize",
            "JiraCloud auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://auth.atlassian.com/oauth/token",
            "JiraCloud token URL.",
        )])
        .asking_for("read:jira-work offline_access"),
    profile("SERVICENOW")
        .properties(&[
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the ServiceNow instance this connection reads.",
            )
            .required()
            .defaulting_to(SERVICENOW_INSTANCE_URL)
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
            PropertySpec::new(
                SUBDOMAIN,
                "The subdomain of the ServiceNow instance this connection reads.",
            )
            .required(),
        ])
        // What the platform calls the halves of an account's own credential, and what each of
        // them is on a ServiceNow instance: the user the connection reads the instance as,
        // rather than "the data source" every family states.
        .basic_credentials(&[
            PropertySpec::new(
                USERNAME_PROPERTY,
                "ServiceNow Basic auth login username.",
            )
            .required()
            .credential()
            .labelled("ServiceNow Username"),
            PropertySpec::new(
                PASSWORD_PROPERTY,
                "ServiceNow Basic auth login password.",
            )
            .required()
            .credential()
            .labelled("ServiceNow Password"),
        ])
        .authorization_urls(&[described_value(
            "https://{SUBDOMAIN}.service-now.com/oauth_auth.do",
            "ServiceNow auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://{SUBDOMAIN}.service-now.com/oauth_token.do",
            "ServiceNow token URL.",
        )])
        // Both endpoints of the exchange are served by the INSTANCE itself, so the caller
        // writes each of them when the connection is created and no connection of this type is
        // authorized without them: the published address is what the property takes when a
        // create states none, and the form is the one an endpoint of such an instance is
        // written in.
        .oauth2(&[
            PropertySpec::new("AuthorizationCodeUrl", AUTHORIZATION_CODE_URL_DESCRIPTION)
                .required()
                .supplied_at_connection_creation()
                .matching(
                    SERVICENOW_AUTHORIZATION_URL_PATTERN,
                    "Entry must be a valid ServiceNow auth code url",
                ),
            PropertySpec::new("TokenUrl", TOKEN_URL_DESCRIPTION)
                .required()
                .supplied_at_connection_creation()
                .matching(
                    SERVICENOW_TOKEN_URL_PATTERN,
                    "Entry must be a valid ServiceNow token url",
                ),
        ]),
    // The marketing automation product whose REST API is addressed on the account's own
    // Munchkin-identified endpoint: the account id is what both the provider's token endpoint
    // and the API itself are addressed by, so the catalog publishes it as a create property
    // beside the address of the account's instance.
    // The provider authorizes the client APPLICATION rather than a user, so the grant its
    // token is obtained by is the client-credentials one, and it runs one token endpoint per
    // subscription, addressed by the subscription's own Munchkin id: the address is the
    // caller's to write when the connection is created, and the form it takes is the one a
    // Marketo token endpoint is written in.
    profile("MARKETO")
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .properties(&[
            PropertySpec::new(
                "MUNCHKIN_ID",
                "Enter the Munchkin ID of your Marketo account.",
            )
            .required(),
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the URL of your Marketo instance.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .token_urls(&[described_value(
            "https://{MUNCHKIN_ID}.mktorest.com/identity/oauth/token",
            "Marketo token URL.",
        )])
        .oauth2(&[PropertySpec::new("TokenUrl", TOKEN_URL_DESCRIPTION)
            .required()
            .matching(
                MARKETO_TOKEN_URL_PATTERN,
                "entry must be in valid marketo token url",
            )]),
    // The meetings platform whose provider runs ONE authorization server for every account, so
    // each endpoint of the exchange admits the one address that server answers on — which is the
    // form this connector's catalog publishes for it.
    profile("ZOOM")
        .authorization_urls(&[described_value(
            "https://zoom.us/oauth/authorize",
            "Zoom auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://zoom.us/oauth/token",
            "Zoom token URL.",
        )])
        .oauth2(&[
            PropertySpec::restating("AuthorizationCodeUrl")
                .matching(ZOOM_AUTHORIZATION_URL_PATTERN, PUBLISHED_FORM_VALIDATION),
            PropertySpec::restating("TokenUrl")
                .required()
                .matching(ZOOM_TOKEN_URL_PATTERN, PUBLISHED_FORM_VALIDATION),
        ]),
    // The messaging platform whose authorization server is run once per REGION of the product,
    // each on its own host: the caller states which of them its own workspace lives in, so no
    // connection of this type is authorized without an address and the one it states is matched
    // against the form such an address is written in.
    profile("INTERCOM")
        .authorization_urls(INTERCOM_AUTHORIZATION_URLS)
        .token_urls(&[described_value(
            "https://api.intercom.io/auth/eagle/token",
            "Intercom token URL.",
        )])
        .oauth2(&[PropertySpec::new(
            "AuthorizationCodeUrl",
            "Select an authentication code URL to access Intercom instance.",
        )
        .required()
        .supplied_at_authentication()
        .matching(
            INTERCOM_AUTHORIZATION_URL_PATTERN,
            PUBLISHED_FORM_VALIDATION,
        )]),
    profile("QUICKBOOKS")
        .properties(&[
            PropertySpec::new(
                "REALM_ID",
                "The id of the QuickBooks company this connection reads.",
            )
            .required(),
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the QuickBooks API this connection reads the company through.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .authorization_urls(&[described_value(
            "https://appcenter.intuit.com/connect/oauth2",
            "QuickBooks auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://oauth.platform.intuit.com/oauth2/v1/tokens/bearer",
            "QuickBooks token URL.",
        )])
        .asking_for("com.intuit.quickbooks.accounting"),
    profile("MAILCHIMP")
        .authorization_urls(&[described_value(
            "https://login.mailchimp.com/oauth2/authorize",
            "Mailchimp auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.mailchimp.com/oauth2/token",
            "Mailchimp token URL.",
        )]),
    // The sales CRM authorized through the provider's own authorization server, which runs ONE
    // address for each of its endpoints. The catalog records the same connector under both the
    // spellings the modelled `ConnectionType` enum declares for this product, because a read of
    // either answers the same published connector ([`pipedrive`] is that one row).
    pipedrive("PIPEDRIVE"),
    pipedrive("PIPEDIVE"),
    profile("GITLAB")
        .authorization_urls(&[described_value(
            "https://gitlab.com/oauth/authorize",
            "GitLab auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://gitlab.com/oauth/token",
            "GitLab token URL.",
        )])
        .asking_for("read_api"),
    profile("LINKEDIN")
        .authorization_urls(&[described_value(
            "https://www.linkedin.com/oauth/v2/authorization",
            "LinkedIn auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://www.linkedin.com/oauth/v2/accessToken",
            "LinkedIn token URL.",
        )])
        .asking_for("r_ads_reporting r_organization_social"),
    // The ads platform whose provider is asked for access that outlives the user's own session
    // and shows its logon screen when the user is sent to it, and whose own connected app the
    // caller has to register: the credential of that app is due of every create that authorizes
    // through it.
    profile("SNAPCHATADS")
        .authorization_urls(&[described_value(
            "https://accounts.snapchat.com/accounts/oauth2/auth",
            "Snapchat Ads Production auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://accounts.snapchat.com/login/oauth2/access_token",
            "Snapchat Ads Production token URL.",
        )])
        .oauth2(&[
            PropertySpec::new("AccessType", ACCESS_TYPE_DESCRIPTION)
                .published()
                .supplied_at_authentication()
                .defaulting_to("offline"),
            prompt(ASK_FOR_THE_USERS_CONSENT_PROMPT),
        ])
        .asking_for("snapchat-marketing-api"),
    // The collaboration platform whose records are read through the provider's graph API: the
    // tenant its authorization server is addressed by is what a create of such a connection
    // names, because both endpoints of the exchange are that tenant's own.
    profile("MICROSOFTTEAMS")
        .properties(&[PropertySpec::new("TENANT_ID", "Microsoft Teams Tenant ID")
            .required()
            // The tenant is what the provider's endpoints are addressed by, so it is supplied in
            // the authorization exchange rather than on the create.
            .supplied_at_authentication()
            .documented()])
        // The form the catalog publishes for this provider's authorization endpoint: the
        // address of the tenant's own authorize endpoint on the provider's identity host, the
        // tenant being the part of it a create fills in. Recorded per connector, like every
        // other published form of an address ([`PublishedForm`]).
        .oauth2(&[PropertySpec::restating("AuthorizationCodeUrl")
            .published()
            .matching(
                MICROSOFT_TEAMS_AUTHORIZATION_CODE_URL_PATTERN,
                MICROSOFT_TEAMS_AUTHORIZATION_CODE_URL_VALIDATION,
            )])
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/{TENANT_ID}/oauth2/v2.0/authorize",
            "Microsoft Teams Authorization code URL",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/{TENANT_ID}/oauth2/v2.0/token",
            "Microsoft Teams Token URL",
        )])
        .asking_for("offline_access https://graph.microsoft.com/.default"),
    profile("MICROSOFTDYNAMICS365CRM")
        // The provider addresses the tenant's own authorization server and the organization's
        // own API host, so a create of such a connection names both: the tenant it authorizes
        // against and the instance of the product the records are read from.
        .properties(&[
            PropertySpec::new(
                "TENANT_URL",
                "Enter the URL of the Microsoft Entra tenant this connection authorizes against.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the URL of the Dynamics 365 organization this connection reads.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "Select an authentication code URL to access Microsoft Dynamics 365 CRM instance.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "Microsoft Dynamics 365 CRM's token URL.",
        )])
        // The token this connector's exchange obtains is published as the provider names it,
        // and the address that exchange posts to is the CALLER's to write — the provider issues
        // the token on the tenant's own authorization host — so the address is due of every
        // create and matched against the form that host's token endpoint is written in.
        .oauth2(&[
            PropertySpec::new(
                "ACCESS_TOKEN",
                "OAuth2 access token for authenticating with Microsoft Dynamics 365.",
            )
            .credential(),
            PropertySpec::restating("TokenUrl").required().matching(
                MICROSOFT_IDENTITY_TOKEN_URL_PATTERN,
                MICROSOFT_IDENTITY_TOKEN_URL_VALIDATION,
            ),
        ])
        // The access this connector's token is asked for: the renewal of the token itself,
        // which is what its authorization exchange asks the provider for.
        .asking_for("refresh_token"),
    profile("MICROSOFTDYNAMIC365FINANCEANDOPS")
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "MicrosoftDynamic365FinanceAndOps auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "MicrosoftDynamic365FinanceAndOps token URL.",
        )]),
    // The CRM whose provider runs its authorization server once per DATA CENTRE of the product,
    // each on its own host: the caller states which of them its own account lives on, so both
    // endpoints of the exchange admit the five published addresses and the connector's own
    // descriptors say that the value is picked. The connected app the caller registers is
    // registered with the provider itself rather than with this one product of it
    // ([`ZOHO_PROVIDER`]).
    profile("ZOHOCRM")
        .registered_with(ZOHO_PROVIDER)
        .authorization_urls(ZOHO_AUTHORIZATION_URLS)
        .token_urls(ZOHO_TOKEN_URLS)
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCodeUrl",
                "Select an authentication code URL to access Zoho instance.",
            ),
            PropertySpec::new(
                "TokenUrl",
                "Select a token URL to access Zoho instance.",
            )
            .required(),
        ])
        .asking_for("ZohoCRM.modules.READ"),
    // The work-management platform whose authorization server is run once per REGION of the
    // product, each on its own host, and whose token is asked for the access its own catalog
    // names.
    profile("SMARTSHEET")
        .authorization_urls(SMARTSHEET_AUTHORIZATION_URLS)
        .token_urls(&[described_value(
            "https://api.smartsheet.com/2.0/token",
            "Smartsheet token URL.",
        )])
        .asking_for("READ_SHEETS,READ_EVENTS,WRITE_SHEETS"),
    // The provider runs one authorization server per environment of the product — the
    // production one and the developer one — so a create of such a connection picks the
    // environment its account lives on.
    profile("DOCUSIGNMONITOR")
        // The provider runs one authorization server per environment of the product and the
        // CALLER writes the one its own account lives on, picked from the two the catalog
        // publishes — which it reads in the authorization exchange, like every published
        // authorization endpoint. What the row records beside them is this connector's own
        // account of what picking one of them does.
        .authorization_urls(DOCUSIGN_AUTHORIZATION_URLS)
        .oauth2(&[PropertySpec::new(
            "AuthorizationCodeUrl",
            "Select an authentication code URL to access DocusignMonitor instance.",
        )])
        .token_urls(DOCUSIGN_TOKEN_URLS)
        .asking_for("extended"),
    // The payments platform whose provider authorizes the client APPLICATION rather than a user,
    // so the grant its token is obtained by is the client-credentials one and every conditional
    // requirement of its credentials names that grant.
    profile("PAYPAL")
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        // The version of the provider's API a job reads and writes an entity through, and the
        // entity itself, as this connector's own catalog publishes them.
        .options(&[
            api_version("Select the PayPal API version.")
                .required()
                .admitting(PAYPAL_API_VERSIONS)
                .defaulting_to("v1")
                .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
            entity_name_of_the_product()
                .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
        ])
        .authorization_urls(&[described_value(
            "https://www.paypal.com/connect",
            "PayPal auth code URL.",
        )])
        .token_urls(PAYPAL_TOKEN_URLS)
        // The provider runs one token endpoint per environment of the product and the CALLER
        // writes the one its account lives on, so the address is stated when the connection is
        // created and matched against the form a PayPal token endpoint is written in.
        .oauth2(&[PropertySpec::new(
            "TokenUrl",
            "Token URL to access PayPal instance.",
        )
        .required()
        .matching(
            PAYPAL_TOKEN_URL_PATTERN,
            "Entry must be a valid PayPal token URL.",
        )])
        .asking_for("https://uri.paypal.com/services/reporting/search/read"),
    profile("ADOBEANALYTICS")
        .properties(&[
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the address of the Adobe Analytics API this connection reads through.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
            .documented(),
            PropertySpec::new(
                "X_API_KEY",
                "Enter the API key of the Adobe developer project this connection reads as.",
            )
            .required()
            .documented(),
        ])
        .options(&[api_version("Select the Adobe Analytics API version.")
            .required()
            .admitting(&[value("2.0")])
            .defaulting_to("2.0")
            .scoped_to(&[DATA_OPERATION_READ])])
        .authorization_urls(&[described_value(
            "https://ims-na1.adobelogin.com/ims/authorize/v2",
            "Adobe Analytics auth code URL.",
        )])
        // The provider issues the tokens of every account at ONE endpoint of its own, which the
        // catalog publishes as the value a create that writes none takes and matches the value
        // against that endpoint's own address; and its authorization server asks the user both
        // to sign in and to consent, which is the prompt the connector publishes.
        .oauth2(&[
            PropertySpec::new("TokenUrl", "Adobe Analytics token URL.")
                .required()
                .supplied_at_connection_creation()
                .defaulting_to(ADOBE_TOKEN_URL)
                .matching(
                    ADOBE_TOKEN_URL_PATTERN,
                    "Entry must be a valid Adobe Analytics token url",
                ),
            PropertySpec::new("Prompt", PROMPT_DESCRIPTION)
                .published()
                .supplied_at_authentication()
                .defaulting_to("login,consent"),
            // This connector's own account of the access its token is asked for: the same
            // sentence every connector authorized that way publishes, opening on the PHASES the
            // provider's own catalog names them by rather than on the scopes
            // ([`SCOPE_DESCRIPTION`](super::SCOPE_DESCRIPTION) is the shared one). What the
            // descriptor states nothing of — the label it is published under, where in the
            // exchange it travels — stays as the shared one publishes it.
            PropertySpec::new("Scope", ADOBE_SCOPE_DESCRIPTION).published(),
        ])
        .asking_for(
            "openid,read_organizations,additional_info.projectedProductContext,\
             additional_info.job_function",
        )
        // The provider issues the client application of the account itself, so a connection
        // authorized through the caller's own application names that application's id on every
        // create that uses it.
        .requiring(&[("UserManagedClientApplicationClientId", true)])
        // The credentials this connector is authorized with are held in a secret of this cloud,
        // which every create of such a connection names.
        .requiring_the_stored_secret(),
    profile("BLACKBAUD")
        // The provider the caller's own connected app is registered with is the VENDOR, which
        // the catalog names without the product the type is listed under.
        .registered_with("Blackbaud")
        .properties(&[PropertySpec::new(
            "SUBSCRIPTION_KEY",
            "Enter the subscription key of your Blackbaud SKY API subscription.",
        )
        .required()
        .documented()])
        .options(&[api_version("Select the Blackbaud SKY API version.")
            .required()
            .admitting(&[described_value(
                "v1",
                "The v1 release of the Blackbaud SKY API.",
            )])
            .defaulting_to("v1")
            .scoped_to(&[DATA_OPERATION_READ])])
        .authorization_urls(&[described_value(
            "https://app.blackbaud.com/oauth/authorize",
            "Select an authorization code URL to access Blackbaud instance.",
        )])
        .token_urls(&[described_value(
            "https://oauth2.sky.blackbaud.com/token",
            "Blackbaud's token URL.",
        )])
        // The address of the provider's token endpoint is written by every create of such a
        // connection, matched against the form that endpoint is written in; and its
        // authorization server asks the user to consent, which is the prompt the connector
        // publishes.
        .oauth2(&[
            PropertySpec::restating("TokenUrl")
                .required()
                .supplied_at_connection_creation()
                .matching(
                    BLACKBAUD_TOKEN_URL_PATTERN,
                    "Entry must be in a valid Blackbaud token URL format.",
                ),
            PropertySpec::new("Prompt", PROMPT_DESCRIPTION)
                .published()
                .supplied_at_authentication()
                .defaulting_to("consent"),
        ]),
    // The provider authorizes the client APPLICATION rather than a user, so the grant its
    // token is obtained by is the client-credentials one and the credentials that grant calls
    // for are the ones a create of such a connection states. Its own account of the OAUTH2
    // mechanism, of the token it issues and of the prompt its authorization server shows are
    // what the catalog records for it.
    profile("DOMO")
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .describing_authentication(&[(
            AUTHENTICATION_TYPE_OAUTH2,
            "OAUTH2 Authentication.",
        )])
        .token_urls(&[described_value(
            "https://api.domo.com/oauth/token",
            "The Token URL used to access Domo instance.",
        )])
        .oauth2(&[
            PropertySpec::new("ACCESS_TOKEN", "Access Token.").credential(),
            // The provider authorizes the client APPLICATION, so the one grant its flow obtains
            // a token by is the only value its grant property admits, published under the label
            // and with the account this row records for it.
            PropertySpec::restating("OAuth2GrantType")
                .required()
                .admitting(&[described_value(
                    OAUTH2_GRANT_CLIENT_CREDENTIALS,
                    "Client Credentials.",
                )
                .named("Client Credentials")]),
            // The token endpoint is the provider's own single address, which the service
            // supplies and every create of such a connection carries.
            PropertySpec::restating("TokenUrl").published().required(),
            // What the provider's authorization server asks the user for is published by this
            // connector as the consent its own exchange asks for, with this row's own account
            // of what the prompt does.
            PropertySpec::new("Prompt", DOMO_PROMPT_DESCRIPTION)
                .published()
                .supplied_at_authentication()
                .defaulting_to(ASK_FOR_THE_USERS_CONSENT_PROMPT),
        ])
        // The provider authorizes a caller that registers no connected app of its own, so the
        // credential of the caller's application is not due of a create that presents it.
        .requiring(&[(USER_MANAGED_CLIENT_SECRET_PROPERTY, false)])
        .asking_for("data"),
    // The work-management platform reached either through its provider's own authorization
    // server or with the PERSONAL ACCESS TOKEN the account issues, whose key the connector
    // itself defines: the mechanism that credential authenticates by is the one the provider
    // names it after, which is what this row publishes it as.
    profile("MONDAY")
        // The connected app the caller registers is registered with the product as this catalog
        // names it, which is not the domain the product is addressed on.
        .registered_with("Monday")
        .describing_authentication(&[(AUTHENTICATION_TYPE_CUSTOM, "PAT Authentication")])
        .credentials(&[PropertySpec::new("personalAccessToken", "Your Monday PAT Token.")
            .required()
            .credential()])
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCodeUrl",
                "Select an authorization code URL to access Monday instance.",
            )
            .published()
            .defaulting_to("https://auth.monday.com/oauth2/authorize"),
            // The provider issues every account's tokens at ONE endpoint of its own, so the
            // address a create writes is matched against that endpoint's own address rather
            // than against the form every address of this document takes.
            PropertySpec::new("TokenUrl", "Monday Production token URL.")
                .required()
                .defaulting_to("https://auth.monday.com/oauth2/token")
                .matching(
                    MONDAY_TOKEN_URL_PATTERN,
                    "Entry must be in valid Monday token url format",
                ),
        ])
        .asking_for("me:read boards:read"),
    profile("NETSUITEERP")
        .properties(&[
            PropertySpec::new(
                "ACCOUNT_ID",
                "Enter the id of the NetSuite account this connection reads.",
            )
            .required()
            .documented(),
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the address of the NetSuite REST endpoint of that account.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
            .documented(),
        ])
        // Both endpoints of the provider are the ACCOUNT's own, addressed by the account id,
        // so the authorization server the user is sent to is published per account and the
        // token endpoint is written by the caller.
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCodeUrl",
                "Select an authentication code URL to access NetSuiteERP instance.",
            )
            .published()
            .defaulting_to("https://{ACCOUNT_ID}.app.netsuite.com/app/login/oauth2/authorize.nl"),
            // The token endpoint is the ACCOUNT's own SuiteTalk endpoint, so the address a
            // create writes is matched against the form that endpoint is written in rather than
            // against the form every address of this document takes.
            PropertySpec::new("TokenUrl", "NetSuiteERP Production token URL.")
                .required()
                .defaulting_to(
                    "https://{ACCOUNT_ID}.suitetalk.api.netsuite.com/services/rest/auth/oauth2/v1/token",
                )
                .matching(
                    NETSUITE_TOKEN_URL_PATTERN,
                    "entry must be in valid NetSuite token url format",
                ),
        ])
        // The connected app the caller registers is registered with the product as this catalog
        // names it rather than as the listing spells the vendor's product.
        .registered_with("NetSuiteERP")
        // The provider authorizes a caller that names no connected app of its own, so neither
        // half of that application's credential is due of a create that presents it.
        .requiring(&[
            (USER_MANAGED_CLIENT_SECRET_PROPERTY, false),
            ("UserManagedClientApplicationClientId", false),
        ])
        .asking_for("rest_webservices"),
    // The product-management platform reached either through its provider's own authorization
    // server or with the signed token the account issues, whose key the connector itself
    // defines: that token is a JSON Web Token, which is the mechanism this row publishes the
    // connector's own credential as.
    profile("PRODUCTBOARD")
        .describing_authentication(&[(AUTHENTICATION_TYPE_CUSTOM, "JWT Authentication")])
        .credentials(&[PropertySpec::new(
            "access_token",
            "Enter a valid value for Access Token.",
        )
        .required()
        .credential()])
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCodeUrl",
                "Select an authentication code URL to access Productboard instance.",
            )
            .published()
            .defaulting_to("https://app.productboard.com/oauth2/authorize"),
            // The provider issues every account's tokens at ONE endpoint of its own; see the
            // token endpoint of the work-management platform above for the rule.
            PropertySpec::new("TokenUrl", "Productboard Production token URL.")
                .required()
                .defaulting_to("https://app.productboard.com/oauth2/token")
                .matching(
                    PRODUCTBOARD_TOKEN_URL_PATTERN,
                    "Entry must be in valid Productboard token url format",
                ),
        ])
        .asking_for(
            "product_hierarchy_data:read custom_fields:read notes:create notes:read \
             product_hierarchy_data:create product_hierarchy_data:manage",
        ),
    // The customer-service platform whose API is called with the API key the account issues for
    // its own instance, whose key the connector itself defines, read one version of that API at
    // a time.
    profile("FRESHDESK")
        .properties(&[PropertySpec::new(
            SUBDOMAIN,
            "The subdomain of the Freshdesk account this connection reads.",
        )
        .required()])
        .credentials(&[
            PropertySpec::new("apiKey", "Your Freshdesk instance's API key.")
                .required()
                .credential(),
        ])
        .options(&[api_version("Select the Freshdesk API version.")
            .required()
            .admitting(&[described_value(
                "v2",
                "The v2 release of the Freshdesk API.",
            )])
            .defaulting_to("v2")
            .scoped_to(&[DATA_OPERATION_READ])]),
    // The customer-service platform whose API is called with an API key the account issues,
    // read one version of that API at a time.
    profile("KUSTOMER")
        .credentials(&[PropertySpec::new("apiKey", "Your Kustomer API key.")
            .required()
            .credential()])
        .options(&[api_version("Select the Kustomer API version.")
            .required()
            .admitting(&[value("v1")])
            .defaulting_to("v1")
            .scoped_to(&[DATA_OPERATION_READ])]),
    // The identity provider reached either through its own authorization server or with an API
    // token the organization issues, whose key the connector itself defines. Both its
    // endpoints are the organization's own, addressed on the tenant's subdomain.
    profile("OKTA")
        .properties(&[
            PropertySpec::new(
                OKTA_SUBDOMAIN,
                "Enter the subdomain of the Okta organization this connection reads.",
            )
            .required()
            // The subdomain is what the provider's endpoints are addressed by, so it is
            // supplied in the authorization exchange rather than on the create.
            .supplied_at_authentication(),
            PropertySpec::new(
                OKTA_DOMAIN,
                "Enter the URL of that organization's own Okta domain.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .credentials(&[PropertySpec::new("OktaApiToken", "Your Okta Api Token.")
            .required()
            .credential()
            .labelled("Api Token")])
        .describing_authentication(&[(
            AUTHENTICATION_TYPE_CUSTOM,
            "Okta API Token Authentication",
        )])
        .authorization_urls(&[described_value(
            "https://{yourOktaSubdomain}.okta.com/oauth2/v1/authorize",
            "Authorization Code URL for your Okta account. Okta domain can be one of okta.com, \
             okta-emea.com and oktapreview.com.",
        )])
        .token_urls(&[described_value(
            "https://{yourOktaSubdomain}.okta.com/oauth2/v1/token",
            "Okta token URL.",
        )])
        // The organization's own authorization server is addressed on whichever of the
        // provider's domains that organization is served on, so the address is the CALLER's to
        // write and is matched against the form such an authorize endpoint is written in.
        .oauth2(&[PropertySpec::restating("AuthorizationCodeUrl").matching(
            OKTA_AUTHORIZATION_URL_PATTERN,
            "Entry must be in valid Okta Auth URL format.",
        )])
        .asking_for(
            "offline_access okta.apps.read okta.devices.read okta.groups.read okta.users.read \
             okta.userTypes.read",
        ),
    // The payment platforms reached with a token the vendor issues to the ACCOUNT, under the
    // key that vendor's own API takes it under: a bearer token the connector presents, or the
    // key pair a store's REST API is called with.
    profile("STRIPE")
        .options(&[
            api_version("Select the Stripe API version.")
                .required()
                .admitting(STRIPE_API_VERSIONS)
                .defaulting_to(STRIPE_DEFAULT_API_VERSION),
            entity_name_of_the_product(),
        ])
        .credentials(&[PropertySpec::new("bearerToken", "Enter your Stripe API key.")
            .required()
            .credential()
            // Recorded: the provider calls the value it issues an API KEY, which is the label
            // the catalog publishes it under rather than the scheme the connector presents it
            // in.
            .labelled("API Key")])
        // Recorded: a create of one of these names the secret its credential is held in.
        .requiring_the_stored_secret(),
    // The store platform whose REST API is called with the consumer key and secret of a key pair
    // the store issues, whose keys the connector itself defines: the provider names that
    // mechanism as the value spells it, and the version of its API applies to a read and to a
    // write alike.
    profile("WOOCOMMERCE")
        .properties(&[PropertySpec::new(
            INSTANCE_URL,
            "The URL of the WooCommerce store this connection reads.",
        )
        .required()
        .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)])
        .options(&[
            api_version("Select the WooCommerce REST API version.")
                .required()
                .admitting(WOOCOMMERCE_API_VERSIONS)
                .defaulting_to(WOOCOMMERCE_DEFAULT_API_VERSION)
                .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
            // Recorded: the resource of that API is both read and written through this
            // connector, so the entity option applies to each of those operations.
            entity_name("The resource of the WooCommerce REST API a job reads.")
                .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
        ])
        .credentials(&[
            PropertySpec::new(
                "consumerKey",
                "Your WooCommerce instance's REST API consumer key.",
            )
            .required()
            .credential(),
            PropertySpec::new(
                "consumerSecret",
                "Your WooCommerce instance's REST API consumer secret.",
            )
            .required()
            .credential(),
        ]),
    // The ERP suite's OData services, reached on the application host that serves them: a
    // connection names the host, the service path the entities are served under, the port the
    // host listens on, the client of the SAP system the connection logs on to and the language
    // it logs on with — each published under the label and the prose this connector's own
    // catalog records, which names the product rather than describing a host in general.
    profile("SAPODATA")
        .properties(&[
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the SAP application host this connection reads.",
            )
            .required()
            .labelled("Application host URL")
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
            PropertySpec::new("SERVICE_PATH", "Enter the application service path.")
                .required()
                .labelled("Application service path"),
            // Recorded: the application host's port and the client of the SAP system are
            // published with the connector's own label and prose and with no value form, unlike
            // the port of an engine this service reaches through a driver of its own
            // ([`PORT_NUMBER_PATTERN`]) — what a descriptor publishes is what the catalog
            // records for THAT connector.
            PropertySpec::new("PORT_NUMBER", "Enter the port number.")
                .required()
                .labelled("Port number"),
            PropertySpec::new("CLIENT_NUMBER", "Enter the client number.")
                .required()
                .labelled("Client number"),
            // Recorded: the logon states the language it is made in, so a create of such a
            // connection carries one.
            PropertySpec::new("LOGON_LANGUAGE", "Enter the logon language.")
                .required()
                .labelled("Logon language"),
        ])
        // The connector reads the pages its own default sizes where a job states none, and the
        // value is written as a count. It is no part of one data operation: the connector pages
        // whatever it is asked for, so the catalog records no operation scope for it.
        .options(&[PropertySpec::new("PAGE_SIZE", "Enter the page size.")
            .labelled("Page size")
            .defaulting_to("5000")
            .matching(WHOLE_NUMBER_PATTERN, WHOLE_NUMBER_VALIDATION)])
        .credentials(&[
            PropertySpec::new("basicAuthUsername", "Your SAP basic auth username.")
                .required()
                .credential(),
            PropertySpec::new("basicAuthPassword", "Your SAP basic auth password.")
                .required()
                .credential(),
            // Recorded: the logon states whether it bypasses the system's single sign-on, and
            // the value is matched against the two literals, as the connector words it.
            PropertySpec::new("basicAuthDisableSSO", "Your SAP basic auth disable SSO flag.")
                .required()
                .credential()
                .matching(BOOLEAN_LITERAL_PATTERN, BOOLEAN_LITERAL_VALIDATION),
            PropertySpec::new(
                "customAuthenticationType",
                "Enter the custom authentication type.",
            )
            .required()
            .credential(),
        ]),
    // The messaging platform reached with the account SID and the auth token the vendor issues,
    // under the keys and the labels that vendor names them by, through one of the edge
    // locations of its own network.
    profile("TWILIO")
        .properties(&[
            PropertySpec::new("EDGE_LOCATION", "Enter the edge location.")
                .required()
                .admitting(TWILIO_EDGE_LOCATIONS)
                .matching(EDGE_LOCATION_PATTERN, EDGE_LOCATION_VALIDATION),
        ])
        .options(&[api_version("Select the Twilio API version.")
            .required()
            .admitting(&[value("v1"), value("2010-04-01")])
            .defaulting_to("v1")
            .scoped_to(&[DATA_OPERATION_READ])])
        .credentials(&[
            PropertySpec::new("accountSID", "Enter a valid Twilio Account SID.")
                .required()
                .credential()
                .labelled("Twilio Account SID"),
            PropertySpec::new("authToken", "Enter a valid Twilio Auth Token.")
                .required()
                .credential()
                .labelled("Twilio Auth Token"),
        ])
        // Recorded: a create of one of these names the secret its credentials are held in.
        .requiring_the_stored_secret(),
    // The relational engines, each publishing the port its own server listens on unless a
    // create states another. The engines this service ships a FEDERATED-CATALOG connector for
    // beside the runtime driver publish their own create properties and their own
    // per-environment configurations too ([`FEDERATED_JDBC_PROPERTIES`],
    // [`FEDERATED_JDBC_ENVIRONMENTS`]): such an engine states the encryption of the connection
    // under its own key, which both runtimes address by the legacy JDBC key instead.
    profile("MYSQL")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("3306")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("POSTGRESQL")
        .properties(FEDERATED_WAREHOUSE_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("5432")
        // An account of the engine is named as the provider names it, which this row records
        // apart from the value the modelled enum writes — and the secret its credentials may be
        // held in is matched against the form of an identity resource's ARN, which is what this
        // row records for that value ([`ConnectorProfile::secret_form`]).
        .describing_authentication(&[(AUTHENTICATION_TYPE_BASIC, ACCOUNT_AUTHENTICATION_ACCOUNT)])
        .labelling_authentication(&[(AUTHENTICATION_TYPE_BASIC, ACCOUNT_AUTHENTICATION_LABEL)])
        .matching_the_secret(SECRET_ARN_PATTERN, ARN_VALIDATION_DESCRIPTION)
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("ORACLE")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("1521")
        .describing_authentication(&[(AUTHENTICATION_TYPE_BASIC, ACCOUNT_AUTHENTICATION_ACCOUNT)])
        .labelling_authentication(&[(AUTHENTICATION_TYPE_BASIC, ACCOUNT_AUTHENTICATION_LABEL)])
        .matching_the_secret(SECRET_ARN_PATTERN, ARN_VALIDATION_DESCRIPTION)
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("SQLSERVER")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("1433")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("AZURESQL").listening_on("1433"),
    profile("SYNAPSE")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("1433")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    // The engines of the same vendor this service ships both a runtime driver and a
    // FEDERATED-CATALOG connector for, configured the way every such engine is
    // ([`FEDERATED_JDBC_PROPERTIES`], [`FEDERATED_JDBC_ENVIRONMENTS`]).
    profile("DB2")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("50000")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("DB2AS400")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("446")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("SAPHANA").listening_on("30015"),
    // The engines the catalog publishes as FEDERATED-CATALOG connectors ALONE
    // ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG) records their rows): each is
    // still a relational engine reached over JDBC, so each publishes that engine's own create
    // properties ([`FEDERATED_JDBC_PROPERTIES`]) — the server and the port it listens on, the
    // database, the encryption of the connection under the engine's OWN key in place of the
    // legacy one its family carries, the parameters the driver appends to the address it
    // connects with and the casing a federated catalog matches its object names by — on the
    // port that engine's own server listens on, and the engine running the federated query is
    // handed what it is handed for every relational engine it queries
    // ([`FEDERATED_ENGINE_ENVIRONMENTS`]).
    profile("CLOUDERAHIVE")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("10000")
        .in_environments(FEDERATED_ENGINE_ENVIRONMENTS),
    profile("CLOUDERAIMPALA")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("21050")
        .in_environments(FEDERATED_ENGINE_ENVIRONMENTS),
    // The wide-column store reached through two servers rather than one: its own master node
    // and the ZooKeeper quorum the cluster's state is held in, each on the port that service
    // listens on. A federated query reaches the cluster through this service's own connector,
    // which is handed the cluster's Kerberos configuration beside the bucket it spills through
    // ([`HBASE_ENVIRONMENTS`]).
    profile("HBASE")
        .properties(&[
            // RECORDED: the catalog publishes the ADDRESS of the cluster at the second position
            // of this connector's form, states what the value is in the catalog's own words —
            // the thing asked for, not a sentence about the cluster — and matches it against
            // the characters a host name is written with ([`HOST_NAME_PATTERN`]).
            PropertySpec::new(HOST_PROPERTY, "Hostname.")
                .required()
                .at_position(2)
                .matching(HOST_NAME_PATTERN, HOST_NAME_VALIDATION)
                .documented(),
            // RECORDED: the catalog publishes no FORM for either of the cluster's two ports —
            // unlike the port a database server listens on ([`ENGINE_PORT`]) — so neither
            // descriptor carries a pattern a client would match the value against. Each is
            // published under the label its own key composes ([`display_label`]) and described
            // as the port it is, at the position the catalog presents it at.
            PropertySpec::new("HBASE_PORT", "Hbase Port number.")
                .required()
                .at_position(3)
                .documented(),
            PropertySpec::new("ZOOKEEPER_PORT", "Zookeeper Port number.")
                .required()
                .at_position(4)
                .documented(),
        ])
        .in_environments(HBASE_ENVIRONMENTS),
    // The warehouse whose Spark connector WRITES through a staged bulk load
    // ([`STAGED_LOAD_ENVIRONMENTS`]): its own server listens on the port the catalog publishes,
    // which a create may leave unset because the connector reaches it there.
    profile("TERADATA")
        .listening_on("1025")
        .in_environments(STAGED_LOAD_ENVIRONMENTS),
    profile("TERADATANOS").listening_on("1025"),
    profile("VERTICA")
        .listening_on("5433")
        .in_environments(EXPORTING_WAREHOUSE_ENVIRONMENTS),
    // The Amazon Web Services services whose Spark options are the service client's own.
    //
    // What the key-value store's own connector takes is DOCUMENTED by this service, and the
    // catalog lists those options the way that documentation does: the options of a READ first
    // — the table it reads, the share of the table's read capacity it consumes, the number of
    // splits it is parallelised over and the frame it is loaded into — and then the options of
    // a WRITE, its table and the share of the write capacity it consumes. Each table has to be
    // named, each capacity share defaults to half of the table's, and a read is split once
    // unless the job asks for more.
    profile("DYNAMODB")
        .options(&[
            PropertySpec::new(
                "dynamodb.input.tableName",
                "The DynamoDB table to read from.",
            )
            .required()
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "dynamodb.throughput.read.percent",
                "The percentage of read capacity units (RCU) to use.",
            )
            .defaulting_to("0.5")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "dynamodb.splits",
                "The number of splits this DynamoDB table is partitioned into while reading.",
            )
            .defaulting_to("1")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "dynamodb.use.dataframe",
                "Whether the table is read into a DataFrame rather than a DynamicFrame.",
            )
            .admitting(BOOLEAN_CHOICES)
            .defaulting_to("false")
            .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
            PropertySpec::new(
                "dynamodb.output.tableName",
                "The DynamoDB table to write to.",
            )
            .required()
            .scoped_to(&[DATA_OPERATION_WRITE]),
            PropertySpec::new(
                "dynamodb.throughput.write.percent",
                "The percentage of write capacity units (WCU) to use.",
            )
            .defaulting_to("0.5")
            .scoped_to(&[DATA_OPERATION_WRITE]),
            REGION_OPTION,
        ])
        // Recorded: the store is queried through a FEDERATED CATALOG as well as from the Spark
        // runtime, and the federated query's own spill is what that environment is configured
        // with ([`FEDERATED_QUERY_ENVIRONMENTS`]).
        .in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("CLOUDWATCH").options(&[REGION_OPTION]),
    profile("CLOUDWATCHMETRICS").options(&[REGION_OPTION]),
    profile("TIMESTREAM").options(&[REGION_OPTION]),
    // The LAKEHOUSE and TABLE-CATALOG connectors
    // ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG) records their rows): each
    // publishes the port its engine's server listens on or the address of the provider's own
    // token endpoint, and the table catalogs publish the key their bearer token is supplied
    // under.
    profile("DATABRICKS")
        // The SQL warehouse of a workspace is reached over HTTPS on the workspace's own host,
        // and the warehouse within it by the path the workspace publishes it on. The provider
        // authorizes the client APPLICATION rather than a user, and its token endpoint is the
        // WORKSPACE's own, which only the caller knows: a create of such a connection writes
        // that address, matched against the form a workspace's token endpoint is written in.
        .listening_on("443")
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .properties(LAKEHOUSE_WAREHOUSE_PROPERTIES)
        // The client application this provider authorizes is a SERVICE PRINCIPAL of the
        // workspace, which is what its row publishes the pair of the caller's own credentials
        // as.
        .describing_the_client_application(
            "Enter the OAuth client ID (application ID) of your Databricks service principal.",
            "Enter the OAuth secret of your Databricks service principal.",
        )
        .oauth2(&[
            PropertySpec::new("TokenUrl", DATABRICKS_TOKEN_URL_DESCRIPTION)
                .required()
                // The label this connector publishes its token endpoint under: the endpoint the
                // authorization of a workspace is obtained at, named as the vendor names it.
                .labelled("Authorization Token URL")
                .matching(
                    DATABRICKS_TOKEN_URL_PATTERN,
                    DATABRICKS_TOKEN_URL_VALIDATION,
                ),
            // The grant this provider's own flow obtains its token by, as its row publishes the
            // admitted value: what the grant authorizes, which names the principal it is
            // obtained for rather than the grant's own words.
            PropertySpec::restating("OAuth2GrantType")
                .required()
                .admitting(&[described_value(
                    OAUTH2_GRANT_CLIENT_CREDENTIALS,
                    "Client Credentials (machine-to-machine, service principal)",
                )
                .named("Client Credentials")]),
            PUBLISHED_OAUTH_SCOPES,
        ])
        .asking_for("all-apis"),
    // The table catalog of the same provider: authorized the same way, against the same
    // workspace token endpoint, with the scopes that provider's catalog asks for — which the
    // exchange carries in the body of the request it posts, as every OAuth2 scope of this
    // document does.
    profile("DATABRICKSICEBERGRESTCATALOG")
        .properties(ICEBERG_REST_CATALOG_PROPERTIES)
        .credentials(ICEBERG_REST_CATALOG_CREDENTIALS)
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .describing_authentication(&[(
            AUTHENTICATION_TYPE_CUSTOM,
            CONNECTOR_DEFINED_AUTHENTICATION_ACCOUNT,
        )])
        .oauth2(&[
            PropertySpec::new("TokenUrl", "Databricks Iceberg REST Catalog token URL.")
                .required()
                .matching(
                    DATABRICKS_REST_CATALOG_TOKEN_URL_PATTERN,
                    PUBLISHED_FORM_VALIDATION,
                ),
            PUBLISHED_OAUTH_SCOPES,
        ])
        .asking_for("all-apis"),
    // The table catalog of the Apache protocol's own kind: reached either with the bearer token
    // the catalog issues or through a token endpoint the CALLER names, which the provider
    // authorizes the client APPLICATION at rather than sending a user to an authorization
    // server, so that grant is the one every conditional requirement of its credentials names
    // and the scopes its token is asked for are the caller's to state.
    profile("ICEBERGRESTCATALOG")
        .properties(ICEBERG_REST_CATALOG_SERVER_PROPERTIES)
        .credentials(ICEBERG_REST_CATALOG_CREDENTIALS)
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .describing_authentication(&[(
            AUTHENTICATION_TYPE_CUSTOM,
            CONNECTOR_DEFINED_AUTHENTICATION_ACCOUNT,
        )])
        // The client application the caller registered is registered with the CATALOG, which is
        // what this row publishes the pair of its credentials as.
        .describing_the_client_application(
            "Enter the clientId of your Iceberg REST catalog.",
            "Enter the ClientSecret of your Iceberg REST catalog.",
        )
        .oauth2(&[
            PropertySpec::new("TokenUrl", "Apache Iceberg REST Catalog token URL.")
                .required()
                .supplied_at_connection_creation()
                .matching(
                    ICEBERG_REST_TOKEN_URL_PATTERN,
                    ICEBERG_REST_TOKEN_URL_VALIDATION,
                ),
            // What stating the grant does, as this row words it: asking the CATALOG for access
            // to the tables it publishes, under the label it publishes the member by.
            PropertySpec::new(
                "OAuth2GrantType",
                "The authorization grant type used when requesting access to your Iceberg REST \
                 catalog.",
            )
            .required()
            .labelled("OAuth grant type"),
            PUBLISHED_OAUTH_SCOPES,
        ]),
    // The table catalog of the warehouse vendor, served by a catalog server of the POLARIS kind:
    // the catalog's token exchange authorizes the client APPLICATION rather than sending a user
    // to an authorization server, so the client-credentials grant is the one every conditional
    // requirement of its credentials names, its token is asked for the scope such a catalog's own
    // principal roles are granted under, and the endpoint that exchange is served at is one of
    // the vendor's own — the account's host under that vendor's domain, on the path a Polaris
    // catalog serves its token exchange at, which is the form the address a create states is
    // matched against. What a connection of it names beside the catalog is what every table
    // catalog read over this protocol publishes ([`ICEBERG_REST_CATALOG_SERVER_PROPERTIES`]).
    profile("SNOWFLAKEICEBERGRESTCATALOG")
        .properties(ICEBERG_REST_CATALOG_SERVER_PROPERTIES)
        .credentials(ICEBERG_REST_CATALOG_CREDENTIALS)
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .describing_authentication(&[(
            AUTHENTICATION_TYPE_CUSTOM,
            CONNECTOR_DEFINED_AUTHENTICATION_ACCOUNT,
        )])
        .describing_the_client_application(
            "Enter the clientId of your Snowflake Iceberg REST catalog.",
            "Enter the ClientSecret of your Iceberg REST catalog.",
        )
        .oauth2(&[
            PropertySpec::new("TokenUrl", "Snowflake Iceberg REST Catalog token URL.")
                .required()
                .supplied_at_connection_creation()
                .matching(
                    SNOWFLAKE_POLARIS_TOKEN_URL_PATTERN,
                    PUBLISHED_FORM_VALIDATION,
                ),
            PUBLISHED_OAUTH_SCOPES,
        ])
        .asking_for(POLARIS_PRINCIPAL_ROLE_SCOPE),
    // The table catalog of the human-capital vendor, served by a catalog server of the Polaris
    // kind: its token exchange is called with the credential and the REALM of that catalog, each
    // in a header of the request the exchange posts, and asks for the scope such a catalog's own
    // principal roles are granted under, which the exchange carries in the body. The token the
    // connection is authorized with is obtained by presenting a refresh token of the catalog's
    // own, which is the grant every conditional credential of it names. A connection also names
    // the TENANT of the vendor the catalog belongs to.
    profile("WORKDAYICEBERGRESTCATALOG")
        .properties(WORKDAY_REST_CATALOG_PROPERTIES)
        .granting(OAUTH2_GRANT_REFRESH_TOKEN)
        .describing_the_client_application(
            "OAuth2.0 client_id of your Workday Tenant, used with the refresh token to obtain \
             an access token.",
            "OAuth2.0 client_secret of your Workday Tenant, used with the refresh token to \
             obtain an access token.",
        )
        .oauth2(WORKDAY_CATALOG_OAUTH2_PROPERTIES)
        .asking_for(POLARIS_PRINCIPAL_ROLE_SCOPE),
    // The warehouse reached by the connector that addresses it under its own `sf`-prefixed
    // keys: a connection names the schema a job reads, the warehouse a statement runs on and how
    // deep the warehouse's own namespace the tables it publishes are addressed through, and
    // what a job states beside them is the time zone its timestamps are read and written in.
    // Its own authorization is the warehouse USER a statement runs as and the key pair that
    // user authenticates with, beside the credentials of the provider's authorization server —
    // of which the two the CALLER fills in are presented as an ordered pair, at the positions
    // this row lists them at, the first at `1`, which is the rule the catalog presents a
    // connector's own create properties at too ([`published_in_order`]).
    profile("SNOWFLAKE")
        .listening_on("443")
        .properties(SNOWFLAKE_WAREHOUSE_PROPERTIES)
        // The mechanism this provider authenticates a warehouse user by is the KEY PAIR of that
        // user, which is what its row publishes the connector-defined credentials as: the
        // account and the label are the provider's own name for the mechanism, while the value
        // a create states stays the modelled one.
        .describing_authentication(&[(
            AUTHENTICATION_TYPE_CUSTOM,
            "KEY_PAIR Authentication",
        )])
        .labelling_authentication(&[(AUTHENTICATION_TYPE_CUSTOM, "KEY_PAIR")])
        .credentials(SNOWFLAKE_KEY_PAIR_CREDENTIALS)
        .options(&[PropertySpec::new(
            "TIMEZONE",
            "Select the time zone a job's timestamps are read and written in.",
        )
        .labelled("Time Zone")
        // The time zone is the one a transfer's timestamps are converted through, so it
        // applies to a read and to a write alike.
        .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE])])
        .oauth2(&[
            PropertySpec::new(
                "USERNAME",
                "Enter the warehouse user a job's statements are run as.",
            )
            .required(),
            PropertySpec::new(
                "PRIVATE_KEY_PEM",
                "The PEM-encoded private key of that warehouse user's key pair.",
            )
            .credential(),
            // The credential of the client application the caller registered with THIS
            // provider, restating the one account the configuration publishes of it
            // ([`PropertySpec::restating`]) at the position this row presents it at.
            PropertySpec::restating("USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET")
                .credential()
                .labelled(USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME)
                .at_position(1),
            PropertySpec::new("REFRESH_TOKEN", REFRESH_TOKEN_DESCRIPTION)
                .credential()
                .at_position(2),
        ])
        .in_environments(EXPORTING_WAREHOUSE_SF_ENVIRONMENTS),
    // The warehouse a job's SQL is run by AS a database user of the warehouse, which is what
    // its own create properties publish beside the ones every federated engine does
    // ([`FEDERATED_WAREHOUSE_PROPERTIES`]).
    profile("REDSHIFT")
        .properties(FEDERATED_WAREHOUSE_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("5439")
        .in_environments(FEDERATED_WAREHOUSE_ENVIRONMENTS),
    // The document stores, reached by the one connection string their driver connects with and
    // publishing the parts of that address, the database their credentials are authenticated
    // against and the encryption of the connection beside it ([`DOCUMENT_STORE_PROPERTIES`]),
    // on the port such a store's own server listens on. The one a FEDERATED CATALOG queries too
    // is configured in that environment with the connector that query reaches it through
    // ([`FEDERATED_DOCUMENT_STORE_ENVIRONMENTS`]).
    profile("MONGODB")
        .properties(DOCUMENT_STORE_PROPERTIES)
        .listening_on("27017")
        // The form this connector's row records for the secret its credentials may be held in:
        // what the catalog publishes of that value is recorded per connector
        // ([`ConnectorProfile::secret_form`]), and this row states the ARN form of an identity
        // resource over the one a row recording none is served.
        .matching_the_secret(SECRET_ARN_PATTERN, ARN_VALIDATION_DESCRIPTION)
        .in_environments(DOCUMENT_STORE_ENVIRONMENTS),
    profile("DOCUMENTDB")
        .properties(DOCUMENT_STORE_PROPERTIES)
        .listening_on("27017")
        // The form this row records for the secret its credentials may be held in, as the row
        // of the other store reached by that same driver records it
        // ([`ConnectorProfile::secret_form`]): the ARN form of an identity resource, over the
        // one a row recording none is served.
        .matching_the_secret(SECRET_ARN_PATTERN, ARN_VALIDATION_DESCRIPTION)
        .in_environments(FEDERATED_DOCUMENT_STORE_ENVIRONMENTS),
    // The search engine reached over its own HTTP API: a create names the endpoint of the
    // domain it serves, and what each runtime is configured with is its own connector's
    // settings ([`SEARCH_ENGINE_ENVIRONMENTS`]).
    profile("OPENSEARCH")
        .properties(&[PropertySpec::new(
            "DOMAIN_ENDPOINT",
            "Enter the endpoint of the search domain this connection reads and writes.",
        )
        .required()
        .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
        .documented()])
        .in_environments(SEARCH_ENGINE_ENVIRONMENTS),
    // The product-analytics platform whose API is called with the user name and the secret of a
    // SERVICE ACCOUNT of the project, which is what that provider calls the two halves of an
    // account's own credential, read one version of that API at a time.
    profile("MIXPANEL")
        .basic_credentials(&[
            PropertySpec::new(USERNAME_PROPERTY, "Mixpanel Basic auth login username.")
                .required()
                .credential()
                .labelled("Mixpanel Username"),
            PropertySpec::new(PASSWORD_PROPERTY, "Mixpanel Basic auth login password.")
                .required()
                .credential()
                .labelled("Mixpanel Password"),
        ])
        .options(&[
            api_version("Select the Mixpanel API version.")
                .required()
                .admitting(&[value("2.0")])
                .defaulting_to("2.0")
                .scoped_to(&[DATA_OPERATION_READ]),
            // Recorded: the names this provider publishes its entities under are the paths its
            // own API addresses them by, so the form the catalog publishes for the option is that
            // provider's own path form rather than the one a SaaS entity name takes in general.
            entity_name_of_the_product()
                .matching(MIXPANEL_ENTITY_PATTERN, MIXPANEL_ENTITY_VALIDATION),
        ]),
    // The stores a FEDERATED CATALOG queries through a connector of this service's own
    // ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG) records their rows): the
    // engine running the federated query hands the connector a bucket to spill to, so what that
    // environment is configured with is where the spill is written and how it is encrypted
    // ([`FEDERATED_QUERY_ENVIRONMENTS`]), exactly as it is for the stores the catalog already
    // publishes for a federated query.
    profile("HORTONWORKSHIVE").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("MSK").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("NEPTUNE").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("REDIS").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
];

/// The create properties a table catalog read over the Iceberg REST protocol publishes beside
/// the ones every source reached by REST requests carries: the WAREHOUSE the catalog serves,
/// which is the one thing a client has to name beyond the catalog's own address — the
/// identifier the protocol's own catalog configuration is addressed with — and the catalogs of
/// that warehouse a job reads through it.
const ICEBERG_REST_CATALOG_PROPERTIES: &[PropertySpec] =
    &[ICEBERG_REST_CATALOG_WAREHOUSE, ICEBERG_REST_SOURCE_CATALOGS];

/// The warehouse such a catalog serves; see [`ICEBERG_REST_CATALOG_PROPERTIES`].
const ICEBERG_REST_CATALOG_WAREHOUSE: PropertySpec = PropertySpec::new(
    "WAREHOUSE",
    "Enter the identifier of the warehouse the REST catalog serves.",
)
.required();

/// The catalogs of that warehouse a job reads through the connection; see
/// [`ICEBERG_REST_CATALOG_PROPERTIES`].
const ICEBERG_REST_SOURCE_CATALOGS: PropertySpec = PropertySpec::new(
    "SOURCE_CATALOG_LIST",
    "Enter the catalogs of that warehouse a job reads through this connection, separated by \
     commas.",
)
.documented();

/// The create properties the table catalog of the HUMAN-CAPITAL vendor publishes beside those:
/// the TENANT of that vendor the catalog belongs to, how the connection vends the credentials a
/// job reads the tables with, the certificate the catalog's server presents, and the proxy the
/// caller routes the connector's traffic through — the host and port it listens on and the
/// protocol it is addressed over.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const WORKDAY_REST_CATALOG_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::new(
        "TENANT_ID",
        "Enter the identifier of the Workday tenant this catalog belongs to.",
    )
    .required()
    .documented(),
    ICEBERG_REST_CATALOG_WAREHOUSE,
    ICEBERG_REST_SOURCE_CATALOGS,
    REST_CATALOG_CREDENTIAL_VENDING,
    REST_CATALOG_CUSTOM_CERTIFICATE,
    PROXY_HOST,
    PROXY_PORT,
    PROXY_PROTOCOL,
];

/// The create properties the WAREHOUSE addressed by its connector's own `sf`-prefixed keys
/// publishes beside the ones every relational engine does: the warehouse a statement runs on, the
/// schema a job reads, how deep the warehouse's own namespace the tables a job addresses are
/// published through, the parameters the driver appends to the address it connects with, the
/// casing a federated catalog matches the warehouse's object names by, and how the connection
/// vends the credentials a job reads its tables with.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the warehouse a
/// statement runs on is a property a create may leave unset, because a job states the warehouse
/// its own statements run on just the same.
const SNOWFLAKE_WAREHOUSE_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::new(
        WAREHOUSE_PROPERTY,
        "Enter the name of the warehouse a job's statements are run on.",
    )
    .documented(),
    PropertySpec::new(
        SCHEMA_PROPERTY,
        "Enter the name of the schema a job reads or writes through this connection.",
    )
    .documented(),
    PropertySpec::new(
        "TABLE_DEPTH",
        "Enter the number of levels of the warehouse's own namespace the tables a job reads \
         are addressed through.",
    )
    .documented(),
    ENGINE_DRIVER_PARAMETERS,
    ENGINE_CATALOG_CASING,
    REST_CATALOG_CREDENTIAL_VENDING,
];

/// The scope the token of a catalog server of the POLARIS kind is asked for: the access its own
/// principal roles are granted under, which is what such a catalog's token exchange asks for.
const POLARIS_PRINCIPAL_ROLE_SCOPE: &str = "PRINCIPAL_ROLE:ALL";

/// The descriptors the OAuth2 configuration of the HUMAN-CAPITAL vendor's catalog server, served
/// by a catalog server of the POLARIS kind, publishes over the shared ones: the two HEADERS its
/// own token exchange is called with — the credential and the realm the exchange is addressed in,
/// each a value the SERVICE fills in for that exchange and the caller only reads, so each is
/// published with the stand-in the catalog records for it, at the phase the exchange happens in,
/// and as a value no later update rewrites — the endpoint the exchange is served at, the grants it
/// admits, the subject and the key a signed assertion is issued for and with, the two credentials
/// the CALLER fills in, presented as an ordered pair at the positions this row lists them at, and
/// the access its token is asked for.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): this is THIS
/// connector's row and not every catalog of that kind — the stand-in value, the header prose, the
/// account of the endpoint and of the assertion's subject, the grants, the label of the caller's
/// own client secret and the positions of the pair follow from neither the member names nor the
/// grant.
const WORKDAY_CATALOG_OAUTH2_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::new(
        "Authorization",
        "Authorization header for Polaris token endpoint",
    )
    .published()
    .located_in(PROPERTY_LOCATION_HEADER)
    .supplied_at_authentication()
    .defaulting_to(POLARIS_HEADER_PLACEHOLDER)
    .fixed_once_created(),
    PropertySpec::new(
        "Polaris-Realm",
        "Polaris realm header for Polaris token endpoint",
    )
    .published()
    .located_in(PROPERTY_LOCATION_HEADER)
    .supplied_at_authentication()
    .defaulting_to(POLARIS_HEADER_PLACEHOLDER)
    .fixed_once_created(),
    // The endpoint that exchange is served at, which the caller writes: the catalog publishes
    // what the address IS and matches it against NO pattern at all, which is why this row
    // records that it publishes no form rather than leaving the shared one to stand
    // ([`PropertySpec::publishing_no_form`]).
    PropertySpec::new("TokenUrl", "Workday Data Connect token URL.")
        .required()
        .supplied_at_connection_creation()
        .publishing_no_form(),
    // The grants this catalog's token exchange admits: the refresh token the exchange presents,
    // which is the grant the row records as its own, and the signed assertion it takes for the
    // SUBJECT a statement is run as instead.
    PropertySpec::restating("OAuth2GrantType")
        .required()
        .admitting(WORKDAY_CATALOG_GRANTS),
    // The subject that assertion is issued for: the integration user of the tenant, which is a
    // value only the assertion's own leg is called with and so is due of the creates that state
    // that grant.
    PropertySpec::new("USERNAME", "JWT subject (Workday Integration System User)")
        .due_of_the_grants(&[OAUTH2_GRANT_JWT_BEARER]),
    // The key that assertion is signed with, due of the same creates the subject is.
    PropertySpec::new(
        "PRIVATE_KEY_PEM",
        "The PEM-encoded private key the JWT assertion is signed with.",
    )
    .credential()
    .labelled("Private Key PEM")
    .due_of_the_grants(&[OAUTH2_GRANT_JWT_BEARER]),
    // The credential of the client application the caller registered with THIS provider,
    // restating the one account the configuration publishes of it
    // ([`PropertySpec::restating`]) under the label this row records for it and at the
    // position it presents it at.
    PropertySpec::restating("USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET")
        .credential()
        .labelled(POLARIS_USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME)
        .at_position(1),
    PropertySpec::new("REFRESH_TOKEN", REFRESH_TOKEN_DESCRIPTION)
        .credential()
        .at_position(2),
    PUBLISHED_OAUTH_SCOPES,
];

/// The grants the token exchange of THAT catalog admits, in the order its row lists them: the
/// refresh token it presents, and the signed assertion it takes for the subject a statement is
/// run as. Each is published under the label of the grant, with that label as its account, as
/// the catalog publishes an admitted value it names at all.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the grants are
/// this connector's own, so another catalog served the same way publishes whatever its row
/// records rather than this pair.
const WORKDAY_CATALOG_GRANTS: &[PublishedValue] = &[
    described_value(OAUTH2_GRANT_REFRESH_TOKEN, "Refresh Token").named("Refresh Token"),
    described_value(OAUTH2_GRANT_JWT_BEARER, "JWT Bearer").named("JWT Bearer"),
];

/// The keys the connector of the warehouse addressed by its own `sf`-prefixed keys defines its
/// credential map by: the warehouse USER a statement runs as and the PEM-encoded private key of
/// that user's key pair, which is the mechanism that provider authenticates such a user by.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the keys are the
/// connector's own and follow from neither the family nor the product.
const SNOWFLAKE_KEY_PAIR_CREDENTIALS: &[PropertySpec] = &[
    PropertySpec::new(
        "sfUser",
        "Enter the warehouse user a job's statements are run as.",
    )
    .required()
    .credential(),
    PropertySpec::new(
        "pem_private_key",
        "The PEM-encoded private key of that warehouse user's key pair.",
    )
    .required()
    .credential(),
];

/// The value the catalog publishes for a header its own token exchange fills in: a STAND-IN,
/// which is what the catalog records as the value of a header no create supplies — the exchange
/// writes the real one when it runs.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const POLARIS_HEADER_PLACEHOLDER: &str = "PLACE_HOLDER_FOR_NOW";

/// The label such a catalog's row publishes the caller's own client secret under: the client
/// application the secret belongs to, spelled in full, over the shorter label the shared
/// descriptor carries
/// ([`USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME`](super::USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME)).
const POLARIS_USER_MANAGED_CLIENT_SECRET_DISPLAY_NAME: &str =
    "User Managed Client Application Client Secret";

/// The address the Commerce Cloud provider issues a realm's tokens at, which is the one such
/// endpoint it runs.
const COMMERCE_CLOUD_TOKEN_URL: &str = "https://account.demandware.com/dwsso/oauth2/access_token";

/// The form that address is written in: the provider's own token endpoint and no other
/// address. See [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a
/// connector's own published form follows.
const COMMERCE_CLOUD_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/account\.demandware\.com\/dwsso\/oauth2\/access_token$";

/// See [`COMMERCE_CLOUD_TOKEN_URL_PATTERN`]: the token endpoint of ONE Marketing Cloud tenant,
/// addressed on that tenant's own subdomain of the provider's authorization host.
const MARKETING_CLOUD_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/mc[\w-]{26}\.auth\.marketingcloudapis\.com\/v2\/token$";

/// The address the identity service of the Adobe products issues tokens at, which is the one
/// such endpoint it runs for every account.
const ADOBE_TOKEN_URL: &str = "https://ims-na1.adobelogin.com/ims/token/v3";

/// The form that address is written in; see [`COMMERCE_CLOUD_TOKEN_URL_PATTERN`].
const ADOBE_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/ims-na1\.adobelogin\.com\/ims\/token\/v3$";

/// What the scopes an Adobe Analytics connection's token is asked for ARE, as that connector's
/// own catalog publishes the descriptor: the same account every connector authorized through an
/// OAuth2 authorization server publishes, opening on the PHASES the provider's own catalog names
/// the access by.
///
/// RECORDED catalog text, as every connector row is ([`CONNECTOR_PROFILES`]): what the catalog
/// states a member IS is published per connector wherever its row records an account of its own.
const ADOBE_SCOPE_DESCRIPTION: &str =
    "Phases further define the type of protected resources that the connected app can access. \
     You assign scopes to a connected app when you build it, and they're included with the \
     OAuth2 tokens during the authorization flow.";

/// The form the token endpoint of the work-tracking platform is written in; see
/// [`COMMERCE_CLOUD_TOKEN_URL_PATTERN`].
const ASANA_TOKEN_URL_PATTERN: &str = r"^https://app\.asana\.com/-/oauth_token$";

/// The form the token endpoint of the fundraising platform is written in; see
/// [`COMMERCE_CLOUD_TOKEN_URL_PATTERN`].
const BLACKBAUD_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/oauth2\.sky\.blackbaud\.com\/token$";

/// The create properties the table catalog of the APACHE protocol's own kind publishes beside
/// those: the casing a federated catalog matches its object names by, how the connection vends
/// the credentials a job reads the tables with, the certificate the catalog's server presents,
/// and the proxy the caller routes the connector's traffic through — the host and port it
/// listens on, how the connector uses it and the protocol it is addressed over.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const ICEBERG_REST_CATALOG_SERVER_PROPERTIES: &[PropertySpec] = &[
    ICEBERG_REST_CATALOG_WAREHOUSE,
    ICEBERG_REST_SOURCE_CATALOGS,
    ENGINE_CATALOG_CASING,
    REST_CATALOG_CREDENTIAL_VENDING,
    REST_CATALOG_CUSTOM_CERTIFICATE,
    PROXY_HOST,
    PROXY_PORT,
    PROXY_MODE,
    PROXY_PROTOCOL,
];

/// How a connection to such a catalog vends the credentials a job reads its tables with, as the
/// rows of the table catalogs publish the descriptor; see [`ICEBERG_REST_CATALOG_PROPERTIES`].
const REST_CATALOG_CREDENTIAL_VENDING: PropertySpec = PropertySpec::new(
    "CREDENTIAL_VENDING_MODE",
    "Select how this connection vends the credentials a job reads the catalog's tables with.",
)
.documented();

/// The certificate such a catalog's own server presents; see
/// [`REST_CATALOG_CREDENTIAL_VENDING`].
const REST_CATALOG_CUSTOM_CERTIFICATE: PropertySpec = PropertySpec::new(
    "CUSTOM_CERT_S3_LOCATION",
    "Enter the Amazon S3 location of the certificate the catalog's server presents.",
)
.documented();

/// The form the token endpoint of such a catalog is written in, as that connector's row records
/// it: the address of any server the catalog's own token exchange is served by, which the caller
/// names. See [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a
/// connector's own published form follows.
const ICEBERG_REST_TOKEN_URL_PATTERN: &str = r"^https?://[a-zA-Z0-9_\-.]+(:\d+)?(\/[^\s]*)?$";

/// The form the token endpoint of the WAREHOUSE VENDOR's own catalog server is written in, as
/// that connector's row records it: the account's host under that vendor's domain — a private
/// link to it included, and in either of the regions the vendor serves an account in — on the
/// path a catalog server of the Polaris kind serves its token exchange at, so an address of any
/// other host or path is rejected before a connection is created with it. See
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a connector's own
/// published form follows.
const SNOWFLAKE_POLARIS_TOKEN_URL_PATTERN: &str = r"^https:\/\/([a-zA-Z0-9_-]+(?:\.[a-zA-Z0-9_-]+(?:-[a-zA-Z0-9_-]+)*)*(?:\.privatelink)?)\.snowflakecomputing\.(com|cn)\/polaris\/api\/catalog\/v1\/oauth\/tokens$";

/// What a form the catalog publishes as a PATTERN requires of the value, as the catalog words
/// it for a connector whose row records a form of its own: the value matches the pattern
/// published beside it.
pub(super) const PUBLISHED_FORM_VALIDATION: &str = "Entry must match the regular expression.";

/// What that form requires of the value, as this connector's row words it: the value matches the
/// pattern published beside it.
const ICEBERG_REST_TOKEN_URL_VALIDATION: &str = PUBLISHED_FORM_VALIDATION;

/// The key such a catalog's own credential map is keyed by: the bearer token its REST API is
/// called with, which is the credential a connection of it carries where the caller holds a
/// token of the vendor's rather than authorizing through the vendor's authorization server. What
/// the catalog publishes about it is the token itself — as its account and as the label it is
/// rendered under alike, which is how the catalog publishes a credential it states nothing more
/// about ([`ACCESS_TOKEN_DESCRIPTION`](super::ACCESS_TOKEN_DESCRIPTION)).
const ICEBERG_REST_CATALOG_CREDENTIALS: &[PropertySpec] =
    &[PropertySpec::new("BEARER_TOKEN", BEARER_TOKEN_DESCRIPTION)
        .required()
        .credential()
        .labelled(BEARER_TOKEN_DESCRIPTION)];

/// What the bearer token of such a catalog IS, as the catalog publishes the descriptor: the
/// token itself, written as the catalog writes it rather than title-cased from the key.
const BEARER_TOKEN_DESCRIPTION: &str = "Bearer token";

/// The `URL` descriptor a connector reached over the vendor's own API publishes: the key a
/// create states the base address under ([`BASE_URL_PROPERTY`](super::BASE_URL_PROPERTY)),
/// published with what that value is, with the address the connector reaches when a create
/// states none, and with the form such an address is written in — the one form the catalog
/// publishes for that key, whoever states the value
/// ([`published_base_url`](super::published_base_url) publishes it for a type an account
/// registered).
///
/// `default_address` is the base address of the VENDOR's own API, which is the value the
/// connector is configured with unless a create overrides it — an account on a tenant of its
/// own states that tenant's address instead.
pub(super) const fn published_base_address(default_address: &'static str) -> PropertySpec {
    PropertySpec::new(BASE_URL_PROPERTY, REST_CONNECTOR_BASE_URL_DESCRIPTION)
        .labelled(REST_CONNECTOR_BASE_URL_DISPLAY_NAME)
        .defaulting_to(default_address)
        .matching(BASE_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
}

/// The keys the credential map of the vendor's own warehouse is keyed by: the members of the
/// SERVICE-ACCOUNT KEY that vendor issues, each supplied as a credential, beside the encoded key
/// file the Spark driver loads the same account from.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the keys are the
/// members of the key document the vendor issues, which is what "the connector itself defines
/// the keys of" means for this connector. What the catalog states about such a member is the
/// INSTRUCTION to supply it — the member of the key document named as the document names it —
/// and every one of them is presented at the one position the catalog presents this connector's
/// credentials at ([`SERVICE_ACCOUNT_MEMBER_ORDER`]).
const BIGQUERY_SERVICE_ACCOUNT_KEY: &[PropertySpec] = &[
    service_account_member("project_id", "Enter your project_id."),
    service_account_member("private_key", "Enter your private_key."),
    service_account_member("private_key_id", "Enter your private_key_id."),
    service_account_member("client_email", "Enter your client_email."),
    service_account_member("client_id", "Enter your client_id."),
    service_account_member("auth_uri", "Enter your auth_uri."),
    service_account_member("token_uri", "Enter your token_uri."),
    service_account_member(
        "auth_provider_x509_cert_url",
        "Enter your auth_provider_x509_cert_url.",
    ),
    service_account_member("client_x509_cert_url", "Enter your client_x509_cert_url."),
    service_account_member("universe_domain", "Enter your universe_domain."),
    service_account_member("type", "Enter your type."),
    PropertySpec::new(
        "credentials",
        "Your Google Cloud service account key, base64 encoded.",
    )
    .required()
    .credential()
    .labelled("credentials")
    .at_position(SERVICE_ACCOUNT_MEMBER_ORDER),
];

/// The position this connector's catalog presents each of its credentials at; see
/// [`BIGQUERY_SERVICE_ACCOUNT_KEY`]. RECORDED: the key document is supplied as one document, so
/// the catalog presents every member of it at the same position rather than numbering them.
const SERVICE_ACCOUNT_MEMBER_ORDER: i32 = 1;

/// One member of that key document; see [`BIGQUERY_SERVICE_ACCOUNT_KEY`]. A member of the key is
/// a credential the caller supplies, and the key document names them all, so a create that
/// supplies the key supplies every one of them.
///
/// RECORDED: this row publishes each member under the key AS THE KEY DOCUMENT WRITES IT rather
/// than under a label composed from that key's words ([`crate::state::display_label`] composes
/// that other label), because what the caller copies the value from is the document's own
/// member.
const fn service_account_member(
    name: &'static str,
    description: &'static str,
) -> PropertySpec {
    PropertySpec::new(name, description)
        .required()
        .credential()
        .labelled(name)
        .at_position(SERVICE_ACCOUNT_MEMBER_ORDER)
}

/// The option a job names the Region of the Amazon Web Services service it reaches under,
/// which is the service client's own setting rather than a property of the connection: it
/// applies to a read and to a write alike, because it is where the service is reached and not
/// what is done there, and its value is written in the form this cloud names its Regions in.
const REGION_OPTION: PropertySpec = PropertySpec::new(
    "REGION",
    "The Region the service is reached in, when it is not the Region the job runs in.",
)
.scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE])
.matching(REGION_PATTERN, REGION_VALIDATION);

/// The form a Region of this cloud is named in: the geography it is in, the areas within that
/// geography it is named by, and the number of the Region there — so `us-east-1` and
/// `us-gov-west-1` alike are admitted and a name written in any other form is not.
const REGION_PATTERN: &str = r"^[a-z]{2}(-[a-z]+)+-\d+$";

/// What that form requires of the value.
const REGION_VALIDATION: &str = "Entry must be in AWS Region format";

/// The address of the Salesforce authorization server, one per environment of the product,
/// each under the label of the environment it authorizes against
/// ([`PRODUCTION_ENVIRONMENT`]).
const SALESFORCE_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://login.salesforce.com/services/oauth2/authorize",
        "Salesforce Production auth code URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://test.salesforce.com/services/oauth2/authorize",
        "Salesforce Sandbox auth code URL.",
    )
    .named(SANDBOX_ENVIRONMENT),
];

/// The form the identifier of one of that vendor's own records is written in: the three
/// characters its object's key prefix is written as, then the twelve that complete the
/// fifteen-character identifier, then the three the eighteen-character form adds to it — the
/// identifier of a Pardot business unit, as that vendor documents the two forms a record
/// identifier takes.
const PARDOT_BUSINESS_UNIT_ID_PATTERN: &str = r"^0Uv[a-zA-Z0-9]{12}([a-zA-Z0-9]{3})?$";

/// The address of the Salesforce token endpoint, one per environment of the product; see
/// [`SALESFORCE_AUTHORIZATION_URLS`].
const SALESFORCE_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://login.salesforce.com/services/oauth2/token",
        "Salesforce Production token URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://test.salesforce.com/services/oauth2/token",
        "Salesforce Sandbox token URL.",
    )
    .named(SANDBOX_ENVIRONMENT),
];

/// The form the catalog publishes for the token endpoint of the identity host the CRM product
/// of the other vendor is authorized through: the token endpoint of ONE tenant on that host,
/// the tenant being the label of the path a create fills in. See
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a connector's own
/// published form follows.
const MICROSOFT_IDENTITY_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/login\.microsoftonline\.com\/([-0-9a-zA-Z]+)\/oauth2\/v2.0\/token$";

/// What that form requires of the value.
const MICROSOFT_IDENTITY_TOKEN_URL_VALIDATION: &str =
    "Entry must be in valid Microsoft Dynamics 365 CRM Token URL format.";

/// The form the token endpoint of the work-management platform is written in: the ONE token
/// endpoint that provider runs, and no other address.
const MONDAY_TOKEN_URL_PATTERN: &str = r"^https:\/\/auth\.monday\.com\/oauth2\/token$";

/// The form the token endpoint of the product-management platform is written in; see
/// [`MONDAY_TOKEN_URL_PATTERN`].
const PRODUCTBOARD_TOKEN_URL_PATTERN: &str = r"^https:\/\/app\.productboard\.com\/oauth2\/token$";

/// The form the token endpoint of the ERP suite is written in: the SuiteTalk token endpoint of
/// ONE account of that provider, the account being the label of the host a create fills in.
const NETSUITE_TOKEN_URL_PATTERN: &str = r"^https:\/\/([a-zA-Z0-9-_]{1,20})\.suitetalk\.api\.netsuite\.com\/services\/rest\/auth\/oauth2\/v1\/token$";

/// The form the authorize endpoint of an identity-provider organization is written in: that
/// organization's own authorize endpoint on any of the three domains the provider serves an
/// organization on, the organization being the label of the host a create fills in.
const OKTA_AUTHORIZATION_URL_PATTERN: &str =
    r"^https:\/\/([-_0-9a-zA-Z]+)\.(okta|okta-emea|oktapreview)\.com\/oauth2\/v1\/authorize$";

/// The versions of the payments platform's API this connector reads and writes an entity
/// through, each under the release of that API it names.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const PAYPAL_API_VERSIONS: &[PublishedValue] =
    &[described_value("v1", "PayPal v1 API version.")];

/// What picking one of those addresses means, as this connector's catalog states it: the
/// environment of the product the connection is authorized against, named in the order the
/// addresses are published in.
const SALESFORCE_AUTHORIZATION_CODE_URL_DESCRIPTION: &str =
    "Select an authentication code URL to access Salesforce Production (default option) or \
     Sandbox (2nd option) environment.";

/// The versions of the Salesforce REST API this connector reads an entity through, each under
/// the release of that API it names.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the catalog
/// publishes every release of that API this connector reads through, not the newest ones alone.
const SALESFORCE_API_VERSIONS: &[PublishedValue] = &[
    described_value("v52.0", "The v52.0 release of the Salesforce REST API."),
    described_value("v53.0", "The v53.0 release of the Salesforce REST API."),
    described_value("v54.0", "The v54.0 release of the Salesforce REST API."),
    described_value("v55.0", "The v55.0 release of the Salesforce REST API."),
    described_value("v56.0", "The v56.0 release of the Salesforce REST API."),
    described_value("v57.0", "The v57.0 release of the Salesforce REST API."),
    described_value("v58.0", "The v58.0 release of the Salesforce REST API."),
    described_value("v59.0", "The v59.0 release of the Salesforce REST API."),
    described_value("v60.0", "The v60.0 release of the Salesforce REST API."),
    described_value("v61.0", "The v61.0 release of the Salesforce REST API."),
    described_value("v62.0", "The v62.0 release of the Salesforce REST API."),
];

/// The version of that API a read goes through unless a job states another; see
/// [`SALESFORCE_API_VERSIONS`].
const SALESFORCE_DEFAULT_API_VERSION: &str = "v60.0";

/// The one address the marketing-automation product serves its own API at, as the value that
/// product's instance address admits: the product serves every tenant at it, so the one address
/// the catalog publishes is the one value a create may write.
const PARDOT_INSTANCE_URLS: &[PublishedValue] = &[value(PARDOT_INSTANCE_URL)];

/// The prompt a provider asked to show the user its CONSENT screen is published with, which is
/// the access the token a connection is authorized with is issued against.
const ASK_FOR_THE_USERS_CONSENT_PROMPT: &str = "consent";

/// What the prompt parameter IS, as the row of the business-intelligence platform records it:
/// the same account the shared descriptor carries, in that row's own words.
///
/// RECORDED catalog text, as every connector row is ([`CONNECTOR_PROFILES`]): what the catalog
/// states a member IS is published per connector wherever its row records an account of its
/// own, so the wording of one connector's sentence is that connector's and is not composed from
/// another's ([`PROMPT_DESCRIPTION`](super::PROMPT_DESCRIPTION)).
const DOMO_PROMPT_DESCRIPTION: &str =
    "Prompt provide helpful content to users where they are working.";

/// What a provider's authorization server prompts the user for when the user is sent to it, as
/// the connector whose row records a value for it publishes: a value the SERVICE supplies and
/// the caller reads, in the exchange that uses it, taking the prompt that connector's own row
/// records.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const fn prompt(default_value: &'static str) -> PropertySpec {
    PropertySpec::new("Prompt", PROMPT_DESCRIPTION)
        .published()
        .supplied_at_authentication()
        .defaulting_to(default_value)
}

/// The addresses of the authorization server the ads platform of the Graph API is authorized
/// against, one per RELEASE of that API a connection may be created against, each under what the
/// catalog records that address to be.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const INSTAGRAM_ADS_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://api.instagram.com/oauth/authorize",
        "InstagramAds v17.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v18.0/dialog/oauth",
        "InstagramAds v18.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v19.0/dialog/oauth",
        "InstagramAds v19.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v20.0/dialog/oauth",
        "InstagramAds v20.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v21.0/dialog/oauth",
        "InstagramAds v21.0 auth code URL.",
    ),
];

/// The addresses of the messaging platform's authorization server, one per REGION of the product
/// a workspace lives in, each under what the catalog records that address to be.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const INTERCOM_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value("https://app.intercom.com/oauth", "Intercom auth code URL (US)."),
    described_value(
        "https://app.eu.intercom.com/oauth",
        "Intercom auth code URL (EUROPE).",
    ),
    described_value(
        "https://app.au.intercom.com/oauth",
        "Intercom auth code URL (AUSTRALIA).",
    ),
];

/// The form such an address is written in: the authorize endpoint of the product in any of the
/// regions it is served in and no other address. See
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a connector's own
/// published form follows.
const INTERCOM_AUTHORIZATION_URL_PATTERN: &str =
    r"^https:\/\/app(\.eu|\.au)?\.intercom\.com\/oauth$";

/// The address the sales CRM's authorization server sends a user to for an authorization code,
/// which is the one such endpoint that provider runs, under what the catalog records that
/// address to be.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const PIPEDRIVE_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    "https://oauth.pipedrive.com/oauth/authorize",
    "Pipedrive auth code URL.",
)];

/// The address that same server issues tokens at; see [`PIPEDRIVE_AUTHORIZATION_URLS`].
const PIPEDRIVE_TOKEN_URLS: &[PublishedValue] = &[described_value(
    "https://oauth.pipedrive.com/oauth/token",
    "Pipedrive token URL.",
)];

/// The access that provider's token is asked for, as it names its scopes: the access an
/// application of it is granted by default.
const PIPEDRIVE_SCOPE: &str = "base";

/// The row of that connector, under the spelling `connection_type` names it by: the service
/// supplies both of its endpoints and the caller reads them, the token is asked for the access the
/// provider grants an application by default, and the endpoint the user is sent to is published
/// with this connector's own account of what picking it does, over the account every such endpoint
/// carries. One row for both spellings the modelled enum declares, so the two cannot drift apart.
const fn pipedrive(connection_type: &'static str) -> ConnectorProfile {
    profile(connection_type)
        .authorization_urls(PIPEDRIVE_AUTHORIZATION_URLS)
        .token_urls(PIPEDRIVE_TOKEN_URLS)
        .oauth2(PIPEDRIVE_AUTHORIZATION_CODE_URL)
        .asking_for(PIPEDRIVE_SCOPE)
}

/// The descriptor that connector publishes for the endpoint the USER is sent to: what picking an
/// address DOES, as this connector's own catalog states it, for a value the service supplies and
/// the caller reads in the authorization exchange itself. What the descriptor states nothing of
/// stays as the shared one publishes it, the published address and the values it admits among it
/// ([`ConnectorProfile::published_oauth2_properties`]).
const PIPEDRIVE_AUTHORIZATION_CODE_URL: &[PropertySpec] = &[PropertySpec::new(
    "AuthorizationCodeUrl",
    "Select an authorization code URL to access Pipedrive instance.",
)
.published()
.supplied_at_authentication()];

/// The addresses of the work-management platform's authorization server, one per REGION of the
/// product an account lives in; see [`INTERCOM_AUTHORIZATION_URLS`].
const SMARTSHEET_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://app.smartsheet.com/b/authorize",
        "Smartsheet Authorization URL (US).",
    ),
    described_value(
        "https://app.smartsheet.eu/b/authorize",
        "Smartsheet Authorization URL (EUROPE).",
    ),
];

/// The access the messaging platform's own token is asked for, as that provider names its
/// scopes: the conversation histories a job reads and the listings it reads them from.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const SLACK_SCOPE: &str = "channels:history,groups:history,im:history,mpim:history,channels:read,\
                           groups:read,im:read,mpim:read";

/// The address a ServiceNow instance serves its own OAuth2 endpoints on, as the catalog
/// publishes the value the instance's own address takes: the host of the instance, addressed
/// by the subdomain the account's own tenant is served under.
const SERVICENOW_INSTANCE_URL: &str = "https://{SUBDOMAIN}.service-now.com";

/// The address a Zendesk account is served on, under the same rule; see
/// [`SERVICENOW_INSTANCE_URL`].
const ZENDESK_INSTANCE_URL: &str = "https://{SUBDOMAIN}.zendesk.com";

/// The form that provider's own TOKEN endpoint is written in, as this connector's row records
/// it: the token endpoint of ONE Zendesk account, addressed on that account's own subdomain of
/// the provider's host — the subdomain written as one label of a host name. See
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a connector's own
/// published form follows.
const ZENDESK_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/[\w-]{1,63}\.zendesk\.com\/oauth\/tokens$";

/// What that form requires of the value, as this connector's row words it.
const ZENDESK_TOKEN_URL_VALIDATION: &str = "entry must be in valid zendesk token url";

/// The form the meetings platform's own AUTHORIZE endpoint is written in, as this connector's
/// row records it: the provider runs ONE authorization server for every account, so the form
/// admits that one address and nothing else. See
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a connector's own
/// published form follows.
const ZOOM_AUTHORIZATION_URL_PATTERN: &str = r"^https:\/\/zoom\.us\/oauth\/authorize$";

/// The form its TOKEN endpoint is written in; see [`ZOOM_AUTHORIZATION_URL_PATTERN`].
const ZOOM_TOKEN_URL_PATTERN: &str = r"^https:\/\/zoom\.us\/oauth\/token$";

/// The PROVIDER the connected app of a Zoho product is registered with: the vendor's own
/// identity service, which authorizes every product of that vendor, rather than the one product
/// a connection type is listed under — so the descriptors of the caller's own connected app and
/// the published endpoints name the vendor
/// ([`ConnectorProfile::provider`]).
const ZOHO_PROVIDER: &str = "Zoho";

/// The addresses that vendor's authorization server sends a user to for an authorization code,
/// one per DATA CENTRE of the product: the vendor runs its identity service once per region and
/// an account lives in exactly one of them, each addressed on that region's own host. Published
/// in the order the catalog lists them, so the first is the address a create that states none is
/// served with.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const ZOHO_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://accounts.zoho.com/oauth/v2/auth?access_type=offline",
        "Zoho auth code URL (US).",
    ),
    described_value(
        "https://accounts.zoho.eu/oauth/v2/auth?access_type=offline",
        "Zoho auth code URL (EUROPE).",
    ),
    described_value(
        "https://accounts.zoho.in/oauth/v2/auth?access_type=offline",
        "Zoho auth code URL (INDIA).",
    ),
    described_value(
        "https://accounts.zoho.com.au/oauth/v2/auth?access_type=offline",
        "Zoho auth code URL (AUSTRALIA).",
    ),
    described_value(
        "https://accounts.zoho.jp/oauth/v2/auth?access_type=offline",
        "Zoho auth code URL (JAPAN).",
    ),
];

/// The token endpoints of those same data centres, one per region and in the same order; see
/// [`ZOHO_AUTHORIZATION_URLS`].
const ZOHO_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://accounts.zoho.com/oauth/v2/token",
        "Zoho token URL (US).",
    ),
    described_value(
        "https://accounts.zoho.eu/oauth/v2/token",
        "Zoho token URL (EUROPE).",
    ),
    described_value(
        "https://accounts.zoho.in/oauth/v2/token",
        "Zoho token URL (INDIA).",
    ),
    described_value(
        "https://accounts.zoho.com.au/oauth/v2/token",
        "Zoho token URL (AUSTRALIA).",
    ),
    described_value(
        "https://accounts.zoho.jp/oauth/v2/token",
        "Zoho token URL (JAPAN).",
    ),
];

/// The address a Salesforce Marketing Cloud tenant's own REST API is served on, under the same
/// rule; see [`SERVICENOW_INSTANCE_URL`].
const MARKETING_CLOUD_INSTANCE_URL: &str = "https://{SUBDOMAIN}.rest.marketingcloudapis.com";

/// The one address that vendor's marketing-automation product serves its own API at, which the
/// catalog publishes as the value the instance's own address takes: the product serves every
/// tenant at it, so no tenant key is written over it.
const PARDOT_INSTANCE_URL: &str = "https://pi.pardot.com";

/// The form the authorize endpoint of such an instance is written in; see
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN).
const SERVICENOW_AUTHORIZATION_URL_PATTERN: &str =
    r"^https:\/\/[a-zA-Z0-9-]+\.service-now\.com\/oauth_auth\.do$";

/// The form its token endpoint is written in; see [`SERVICENOW_AUTHORIZATION_URL_PATTERN`].
const SERVICENOW_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/[a-zA-Z0-9-]+\.service-now\.com\/oauth_token\.do$";

/// The versions of the WooCommerce REST API this connector reads a resource through, each
/// under the release of that API it names.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the catalog
/// publishes the ONE release of that API this connector reads through, not every release the
/// provider has shipped.
const WOOCOMMERCE_API_VERSIONS: &[PublishedValue] = &[described_value(
    "v3",
    "The v3 release of the WooCommerce REST API.",
)];

/// The version of that API a read goes through unless a job states another; see
/// [`WOOCOMMERCE_API_VERSIONS`].
const WOOCOMMERCE_DEFAULT_API_VERSION: &str = "v3";

/// The versions of the Stripe API this connector reads an entity through, each under the
/// release of that API it names.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): the catalog
/// publishes the ONE release of that API this connector reads through, under the label the
/// provider names that release by.
const STRIPE_API_VERSIONS: &[PublishedValue] =
    &[described_value("v1", "Stripe v1 API version.").named("v1")];

/// The version of that API a read goes through unless a job states another; see
/// [`STRIPE_API_VERSIONS`].
const STRIPE_DEFAULT_API_VERSION: &str = "v1";

/// The address of the PayPal token endpoint, one per environment of the product, each under
/// the label of the environment it issues tokens for ([`PRODUCTION_ENVIRONMENT`]) and with the
/// catalog's own account of the endpoint, which names that environment as the provider names it.
const PAYPAL_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://api-m.paypal.com/v1/oauth2/token",
        "PayPal Token URL (Live).",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://api-m.sandbox.paypal.com/v1/oauth2/token",
        "PayPal Token URL (SANDBOX).",
    )
    .named(SANDBOX_ENVIRONMENT),
];

/// The form a connector's own token endpoint is written in, where the catalog publishes one
/// rather than the form every address of this document takes: the address of THAT provider's
/// token endpoint, with the tenant, environment or account part of it left to the value. What
/// such a form requires of the value is worded the way the catalog words it for the connector
/// — a valid token URL of that connector — rather than the form of an address in general
/// ([`ENDPOINT_URL_PATTERN`]).
const PAYPAL_TOKEN_URL_PATTERN: &str =
    r"^https:\/\/api-m\.(sandbox\.)?paypal\.com\/v1\/oauth2\/token$";

/// See [`PAYPAL_TOKEN_URL_PATTERN`]: the endpoint of ONE subscription of the product,
/// addressed by that subscription's own Munchkin id.
const MARKETO_TOKEN_URL_PATTERN: &str =
    r"^https://[a-zA-Z0-9-]+\.mktorest\.com/identity/oauth/token$";

/// The address of Google's own authorization server, as the catalog publishes it for the
/// connector reading that vendor's ADS product: the one authorization server every connector
/// reading a Google product is authorized through, published with this product's own account
/// of the endpoint, because what the catalog publishes about a member is recorded per connector
/// even where two connectors are authorized at one address.
const GOOGLE_ADS_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Ads Production auth code URL.",
)];

/// The address of Google's own token endpoint, as that same connector publishes it; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_ADS_TOKEN_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_TOKEN_ENDPOINT,
    "Google Ads Production token URL.",
)];

/// The same two addresses, as the SPREADSHEET connector publishes them; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_SHEETS_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Sheets Production auth code URL.",
)];

/// See [`GOOGLE_SHEETS_AUTHORIZATION_URLS`].
const GOOGLE_SHEETS_TOKEN_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_TOKEN_ENDPOINT,
    "Google Sheets Production token URL.",
)];

/// The same two addresses, as the ANALYTICS connector publishes them; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_ANALYTICS_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Analytics 4 Production auth code URL.",
)];

/// See [`GOOGLE_ANALYTICS_AUTHORIZATION_URLS`].
const GOOGLE_ANALYTICS_TOKEN_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_TOKEN_ENDPOINT,
    "Google Analytics 4 Production token URL.",
)];

/// The same two addresses, as the SEARCH CONSOLE connector publishes them; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_SEARCH_CONSOLE_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Search Console Production auth code URL.",
)];

/// See [`GOOGLE_SEARCH_CONSOLE_AUTHORIZATION_URLS`].
const GOOGLE_SEARCH_CONSOLE_TOKEN_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_TOKEN_ENDPOINT,
    "Google Search Console Production token URL.",
)];

/// The authorization server every connector reading a Google product sends the user to.
const GOOGLE_AUTHORIZATION_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";

/// The endpoint that same provider issues tokens at.
const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";

/// The form that endpoint is written in, as the rows of the Google products record it: that
/// provider's own token endpoint and no other address. See
/// [`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN) for the rule a connector's own
/// published form follows.
const GOOGLE_TOKEN_URL_PATTERN: &str = r"^https:\/\/oauth2\.googleapis\.com\/token$";

/// The descriptor those rows publish for that endpoint: the address is the CALLER's to state
/// — every create of such a connection carries it — and the value it states is matched against
/// the form the provider's token endpoint is written in. What the descriptor states nothing of
/// stays as the shared one publishes it, that provider's own published address among it
/// ([`ConnectorProfile::published_oauth2_properties`]).
const GOOGLE_TOKEN_URL: PropertySpec = PropertySpec::restating("TokenUrl")
    .required()
    .supplied_at_connection_creation()
    .matching(GOOGLE_TOKEN_URL_PATTERN, GOOGLE_TOKEN_URL_VALIDATION);

/// What that form requires of the value, as the rows of the Google products word it: a valid
/// token URL of that provider, which is the address the pattern beside it admits — the same
/// rule a connector recording a form of its own words it by
/// ([`PAYPAL_TOKEN_URL_PATTERN`](super::PAYPAL_TOKEN_URL_PATTERN)), rather than the sentence a
/// form published as nothing but a pattern carries ([`PUBLISHED_FORM_VALIDATION`]).
const GOOGLE_TOKEN_URL_VALIDATION: &str = "entry must be a valid Google token url";

/// The access the exchange of a connector authorized through that provider's authorization
/// server asks for, as those rows publish it: access that outlives the user's own session, which
/// is what the provider issues a refresh token for. A value the SERVICE fills into the exchange
/// and the caller only reads, in the exchange that uses it, and due of a create stating the
/// grant whose leg that exchange is.
const GOOGLE_OFFLINE_ACCESS_TYPE: PropertySpec = PropertySpec::new(
    "AccessType",
    ACCESS_TYPE_DESCRIPTION,
)
.published()
.supplied_at_authentication()
.defaulting_to(OFFLINE_ACCESS)
.due_of_the_connectors_grant();

/// The access a provider is asked for when the token it issues has to outlive the user's own
/// session, as that parameter's value is written.
const OFFLINE_ACCESS: &str = "offline";

/// What the authorization server of the Google products prompts the user for when the user is
/// sent to it, as those rows publish it: the provider is asked to show its consent screen, and
/// the account the rows record of the parameter is what the parameter DOES rather than what a
/// prompt is in general ([`PROMPT_DESCRIPTION`](super::PROMPT_DESCRIPTION)).
const GOOGLE_PROMPT: PropertySpec = PropertySpec::new("Prompt", GOOGLE_PROMPT_DESCRIPTION)
    .published()
    .supplied_at_authentication()
    .defaulting_to(ASK_FOR_THE_USERS_CONSENT_PROMPT);

/// What the prompt parameter IS, as the rows of the Google products publish it.
///
/// RECORDED catalog text, as every connector row is ([`CONNECTOR_PROFILES`]).
const GOOGLE_PROMPT_DESCRIPTION: &str =
    "OAuth2 Prompt parameter controls the authentication and consent behavior of the \
     application.";

/// The descriptors every connector authorized through Google's own authorization server
/// publishes over the shared OAuth2 configuration: the token endpoint the CALLER writes and the
/// form it is written in, the access the exchange asks for so that a refresh token is issued,
/// and the prompt the user is shown when they are sent to that server. Recorded once for the
/// provider, because these are statements about ONE authorization server rather than about one
/// of the products read through it.
const GOOGLE_AUTHORIZED_OAUTH2_PROPERTIES: &[PropertySpec] =
    &[GOOGLE_TOKEN_URL, GOOGLE_OFFLINE_ACCESS_TYPE, GOOGLE_PROMPT];

/// The key a create states the credential of the client application the CALLER registered with
/// the provider under: the member whose requirement a connector's own row records, because one
/// provider issues an application the connection cannot be authorized without and another
/// authorizes a caller that registers none.
pub(super) const USER_MANAGED_CLIENT_SECRET_PROPERTY: &str =
    "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET";

/// The members of that configuration whose REQUIREMENT those rows record: the provider
/// authorizes a caller that names no connected app of its own, so the credential of the
/// caller's application is not due of a create that presents it.
const GOOGLE_AUTHORIZED_OAUTH2_REQUIREMENTS: &[(&str, bool)] =
    &[(USER_MANAGED_CLIENT_SECRET_PROPERTY, false)];

/// The form the developer token of a Google Ads account is written in: the token the provider's
/// API Center issues, which is twenty-two characters of its own alphabet.
const GOOGLE_ADS_DEVELOPER_TOKEN_PATTERN: &str = r"^[A-Za-z0-9_-]{22}$";

/// The form a Google Ads customer id is written in: the ten digits the provider numbers an
/// account by, written out or in the three groups the provider separates them into.
const GOOGLE_ADS_CUSTOMER_ID_PATTERN: &str = r"^\d{3}-?\d{3}-?\d{4}$";

/// The versions of the Facebook Graph API the ads connector reads through, each under the
/// release of that API it names.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const FACEBOOK_GRAPH_API_VERSIONS: &[PublishedValue] = &[
    described_value("v17.0", "The v17.0 release of the Facebook Graph API."),
    described_value("v18.0", "The v18.0 release of the Facebook Graph API."),
    described_value("v19.0", "The v19.0 release of the Facebook Graph API."),
    described_value("v20.0", "The v20.0 release of the Facebook Graph API."),
    described_value("v21.0", "The v21.0 release of the Facebook Graph API."),
];

/// The addresses the PAGE-METRICS connector of that API is authorized against, one per release
/// of it, each under what the catalog records that address to be — every release the connector
/// reads through, so a connection pinned to any of them can be created.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const FACEBOOK_PAGE_INSIGHTS_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://www.facebook.com/v17.0/dialog/oauth",
        "FacebookPageInsights v17.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v18.0/dialog/oauth",
        "FacebookPageInsights v18.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v19.0/dialog/oauth",
        "FacebookPageInsights v19.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v20.0/dialog/oauth",
        "FacebookPageInsights v20.0 auth code URL.",
    ),
    described_value(
        "https://www.facebook.com/v21.0/dialog/oauth",
        "FacebookPageInsights v21.0 auth code URL.",
    ),
];

/// The token endpoints of the same connector, one per release of that API; see
/// [`FACEBOOK_PAGE_INSIGHTS_AUTHORIZATION_URLS`].
const FACEBOOK_PAGE_INSIGHTS_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://graph.facebook.com/v17.0/oauth/access_token",
        "FacebookPageInsights v17.0 token URL.",
    ),
    described_value(
        "https://graph.facebook.com/v18.0/oauth/access_token",
        "FacebookPageInsights v18.0 token URL.",
    ),
    described_value(
        "https://graph.facebook.com/v19.0/oauth/access_token",
        "FacebookPageInsights v19.0 token URL.",
    ),
    described_value(
        "https://graph.facebook.com/v20.0/oauth/access_token",
        "FacebookPageInsights v20.0 token URL.",
    ),
    described_value(
        "https://graph.facebook.com/v21.0/oauth/access_token",
        "FacebookPageInsights v21.0 token URL.",
    ),
];

/// What the `AccessType` property IS, as the catalog publishes the descriptor for a connector
/// whose provider takes it: what the authorization exchange asks that provider for — access
/// that outlives the user's own session, which is the access a REFRESH TOKEN is issued for, so
/// the sentence states what asking for it yields rather than naming the parameter again.
const ACCESS_TYPE_DESCRIPTION: &str = "Access type for generating refresh token";

/// The addresses of the Docusign authorization server, one per environment of the product an
/// account lives on, each under the label of that environment: the account the user is sent to
/// is the one their own account was created on, so the caller writes which of the two it is.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const DOCUSIGN_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://account.docusign.com/oauth/auth",
        "DocuSign Production auth code URL",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://account-d.docusign.com/oauth/auth",
        "DocuSign Developer auth code URL",
    )
    .named(DEVELOPER_ENVIRONMENT),
];

/// The addresses of the Docusign TOKEN endpoint, one per environment of the product an account
/// lives on and under the same labels its authorization server is published under
/// ([`DOCUSIGN_AUTHORIZATION_URLS`]): the token of a connection is obtained from the environment
/// that authorized it, so the catalog publishes one address per environment here too and the
/// caller writes which of the two its own account lives on.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const DOCUSIGN_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://account.docusign.com/oauth/token",
        "DocuSign Production token URL",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://account-d.docusign.com/oauth/token",
        "DocuSign Developer token URL",
    )
    .named(DEVELOPER_ENVIRONMENT),
];

/// The environment of a product its customers build against before they go live, as the catalog
/// names it; see [`PRODUCTION_ENVIRONMENT`].
pub const DEVELOPER_ENVIRONMENT: &str = "Developer";
