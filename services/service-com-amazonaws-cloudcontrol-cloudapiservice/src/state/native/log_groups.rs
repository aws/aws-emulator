// SPDX-License-Identifier: CC0-1.0

//! `AWS::Logs::LogGroup`, as it lives in the CloudWatch Logs service's own store.
//!
//! A log group is a resource of the CloudWatch Logs service: `logs:CreateLogGroup` creates
//! it, `logs:DescribeLogGroups` reports it and `logs:DeleteLogGroup` removes it, and the
//! record of it lives in that service's state in the same shared engine. So this provider
//! holds a handle to THAT store and nothing of its own: a group this emulator holds is one
//! Cloud Control API resolves, whichever API created it, and a group CloudWatch Logs no
//! longer holds is one Cloud Control API reports as not found.
//!
//! The resource model is the type's registry schema, and ONLY it: a field the owning
//! service's own reader answers that the schema does not declare is no property of this type
//! and is not projected into the model, exactly as `storedBytes` is not. Catalog source: the
//! `AWS::Logs::LogGroup` resource provider schema's `properties` — `LogGroupName`, `Tags`,
//! `RetentionInDays`, `LogGroupClass` and the read-only `Arn` and `LogGroupArn`, each carried
//! by the owning record and each applied here. The schema declares a property for BOTH ARN
//! spellings that service's own reader answers, and they are deliberately different values —
//! `Arn` carries the trailing `:*` that scopes the group's events and `LogGroupArn` does not —
//! so a read reports each under its own property rather than collapsing the two.
//!
//! The schema's remaining properties are ones THIS path cannot apply, so a model that asks
//! for one is refused rather than accepted and dropped — a property a caller sets has to be
//! one a later read reports:
//!
//! * `KmsKeyId`, because whether a key may encrypt a group is the KEY's policy's answer and
//!   lives in KMS, which the owning service asks on its own create
//!   (`logs::kms_key_grant::refusal_for`) and this path, applying the work the clock owes
//!   under the store's guard, cannot;
//! * `DataProtectionPolicy` and `FieldIndexPolicies`, because the owning service keeps each
//!   as a document of its own that a call of its own installs (`PutDataProtectionPolicy`,
//!   `PutIndexPolicy`) rather than as a field of the group's record;
//! * `DeletionProtectionEnabled` and `BearerTokenAuthenticationEnabled`, each a switch the
//!   owning service turns with a call of its own (`PutLogGroupDeletionProtection`,
//!   `PutBearerTokenAuthentication`).
//!
//! A model may still CARRY any of them with the value the group already holds — every read
//! reports them, so a model a client round-trips carries them — which is what lets an
//! update patch something else on a group that has one.
//!
//! Each of those four IS part of every model read here ([`unapplied_properties`]): the
//! owning record carries the state behind it, and where that service holds nothing for one
//! the model reports the value that service answers with anyway — no policy document, no
//! field index policy, and a switch nothing has turned. A read of a resource reports the
//! type's whole model rather than only the properties a caller set, so a client reading one
//! of them is answered its effective value instead of an absent key.

use ::std::collections::BTreeMap;
use ::std::time::SystemTime;

use ::serde_json::{Map, Value};
use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::service as logs_surface;
use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state as logs;

/// The workspace's ONE rendering of the envelope an SDK layer states around a call it relayed,
/// which is how this provider reports the owning service's refusal of the call its read handler
/// could not make.
use ::service_common::relayed_refusal::{relayed_refusal_message, RelayedCall};

use super::{
    epoch_millis, require_held, require_value, text, window, LogsState, NativeRefusal,
    NativeResourceProvider, UnreadableReference,
};

/// The classes of log group the owning service's model admits, which is the catalogue a
/// `LogGroupClass` outside it is refused against.
use ::service_com_amazonaws_cloudwatchlogs_logs_20140328::ops::types::LOG_GROUP_CLASS_VALUES;

/// The `TypeName` this provider stands behind.
pub const TYPE_NAME: &str = "AWS::Logs::LogGroup";

/// The property that carries the type's primary identifier, which the schema's
/// `primaryIdentifier` points at (`/properties/LogGroupName`).
const IDENTIFIER_PROPERTY: &str = "LogGroupName";

/// The read-only property that carries the group's ARN in the spelling with the trailing
/// `:*` the owning service scopes a log group's events with
/// (`readOnlyProperties: ["/properties/Arn"]`, the `logs:DescribeLogGroups$logGroups$arn`
/// that service answers: "This version of the ARN includes a trailing :* after the log group
/// name").
const ARN: &str = "Arn";

/// The read-only property that carries the group's ARN in the spelling WITHOUT that trailing
/// `:*` — the value the `logGroupIdentifier` and `resourceArn` members of the owning service's
/// own API take (`readOnlyProperties: ["/properties/LogGroupArn"]`, the
/// `logs:DescribeLogGroups$logGroups$logGroupArn` that service answers: "This version of the
/// ARN doesn't include a trailing :* after the log group name").
const LOG_GROUP_ARN: &str = "LogGroupArn";

/// The member of the call this type's READ handler makes that carries the reference it was
/// handed: the read reports the group through `logs:DescribeLogGroups`, which takes the name
/// as "the prefix to match" (`logGroupNamePrefix`) — a member whose shape is the owning
/// service's own `LogGroupName`, which is the same domain this type's schema publishes for
/// its `LogGroupName` property.
const READ_PREFIX_MEMBER: &str = "logGroupNamePrefix";

/// The owning service's API action that call IS, as an IAM action names it: what the role a
/// request hands this service has to be allowed to do for a read or a listing of this type to
/// happen at all ([`super::RolePermissions`]).
const DESCRIBE_CALL: &str = "logs:DescribeLogGroups";

/// The owning service's own operation the UPDATE handler reads the group through, as that
/// service's API names it — the call whose members a reference the update carries is held to.
const UPDATE_READ_CALL: &str = "DescribeLogGroups";

/// The member of that call the UPDATE handler names the group on: "use this array
/// [`logGroupIdentifiers`] to filter the list of log groups returned", whose elements are "the
/// names and ARNs of the log groups" — so a reference that is an ARN is submitted there rather
/// than at the name filter the read builds ([`READ_PREFIX_MEMBER`]).
const UPDATE_IDENTIFIER_MEMBER: &str = "logGroupIdentifiers";

/// The CloudWatch Logs client this type's handler reaches the owning service through, named as
/// that client's rendering of an exception names the service.
///
/// Stated for the refusals this provider relays THAT client's rendering of
/// ([`unreadable_reference`]): a reference the handler could not turn into a `resourceArn` at
/// all is refused by the owning service, so its own sentence travels out with the client's
/// account of the refused call around it — which service answered, with what status and under
/// which request id.
///
/// Published to this module's siblings because the handler of every type of the SAME owning
/// service reaches it through that one client, so no two of them may name it differently.
pub(super) const SDK_CLIENT: &str = "CloudWatchLogs";

/// The class of the log group (`LogGroupClass`).
const LOG_GROUP_CLASS: &str = "LogGroupClass";

/// How long the group keeps its events (`RetentionInDays`).
const RETENTION_IN_DAYS: &str = "RetentionInDays";

/// The KMS key the group's data is encrypted with (`KmsKeyId`) — reported by a read, and
/// applied by nothing here (see this module's header).
const KMS_KEY_ID: &str = "KmsKeyId";

/// The data protection policy the owning service keeps on the group (`DataProtectionPolicy`),
/// installed by a call of its own and applied by nothing here.
const DATA_PROTECTION_POLICY: &str = "DataProtectionPolicy";

/// The field index policies the owning service keeps on the group (`FieldIndexPolicies`),
/// installed by a call of its own and applied by nothing here.
const FIELD_INDEX_POLICIES: &str = "FieldIndexPolicies";

/// Whether the group is protected from deletion (`DeletionProtectionEnabled`), which the
/// owning service turns with `PutLogGroupDeletionProtection` and applied by nothing here.
const DELETION_PROTECTION_ENABLED: &str = "DeletionProtectionEnabled";

/// Whether bearer token authentication is allowed on the group
/// (`BearerTokenAuthenticationEnabled`), which the owning service turns with
/// `PutBearerTokenAuthentication` and applied by nothing here.
const BEARER_TOKEN_AUTHENTICATION_ENABLED: &str = "BearerTokenAuthenticationEnabled";

/// The group's tag set (`Tags`), a list of `{ Key, Value }` pairs — read and rendered by
/// the shared reading of a tag set every provider uses.
const TAGS: &str = "Tags";

/// EVERY property this type's registry schema declares, which is the set a resource model of
/// it may carry and no more.
///
/// Catalog source: the `properties` object of the `AWS::Logs::LogGroup` resource provider
/// schema, as CloudFormation publishes it (`DescribeType`) — the same properties the model
/// reading below has an arm for, named by the constants above, so the set and the reading
/// cannot name different things. Published for the stage that judges a model's SHAPE against
/// the schema before any handler is asked ([`crate::state::registry_schema`]).
pub const DECLARED_PROPERTIES: &[&str] = &[
    ARN,
    BEARER_TOKEN_AUTHENTICATION_ENABLED,
    DATA_PROTECTION_POLICY,
    DELETION_PROTECTION_ENABLED,
    FIELD_INDEX_POLICIES,
    KMS_KEY_ID,
    LOG_GROUP_ARN,
    LOG_GROUP_CLASS,
    IDENTIFIER_PROPERTY,
    RETENTION_IN_DAYS,
    TAGS,
];

/// The properties of the type's schema THIS path does not apply, each of which every read
/// of a group reports ([`unapplied_properties`]) and a model may therefore carry with the
/// value the group holds.
const UNAPPLIED_PROPERTIES: &[&str] = &[
    BEARER_TOKEN_AUTHENTICATION_ENABLED,
    DATA_PROTECTION_POLICY,
    DELETION_PROTECTION_ENABLED,
    FIELD_INDEX_POLICIES,
];

/// The CloudWatch Logs log groups of one engine, as Cloud Control API resources.
pub struct LogGroupProvider {
    /// The owning service's store. A handle, so every answer is read from the live store.
    state: ::engine::ServiceState<LogsState>,
}

impl LogGroupProvider {
    /// The provider for the CloudWatch Logs store THIS engine carries, or `None` when it
    /// carries none.
    pub fn for_engine<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<Self> {
        logs::service_state(engine).map(|state| Self { state })
    }
}

impl NativeResourceProvider for LogGroupProvider {
    fn type_name(&self) -> &'static str {
        TYPE_NAME
    }

    fn identifier_property(&self) -> &'static str {
        IDENTIFIER_PROPERTY
    }

    /// The owning service's calls this provider's handler makes: `logs:CreateLogGroup`, which
    /// creates a group, `logs:DeleteLogGroup`, which removes one, and `logs:DescribeLogGroups`,
    /// which is how both the read and the listing report one. The properties an
    /// update applies are each changed by a call of that service's own — a retention policy,
    /// a tag set, a key association — so this catalogue names none for an update and nothing
    /// about one is decided here.
    fn handler_calls(&self, operation: &str) -> &'static [&'static str] {
        // The create.
        const CREATE: &[&str] = &["logs:CreateLogGroup"];
        // The removal.
        const REMOVE: &[&str] = &["logs:DeleteLogGroup"];
        // The read and the listing alike: both report a group through the same call of the
        // owning service, filtered by name for the one and unfiltered for the other.
        const DESCRIBE: &[&str] = &[DESCRIBE_CALL];
        match operation {
            crate::state::OPERATION_CREATE => CREATE,
            crate::state::OPERATION_DELETE => REMOVE,
            crate::state::ACTION_READ | crate::state::ACTION_LIST => DESCRIBE,
            _ => &[],
        }
    }

    /// The group's own ARN, as the OWNING service builds it from the Region and the name —
    /// the same spelling this provider reports as the group's `Arn`.
    fn resource_arn(&self, region: &str, identifier: &str) -> Option<String> {
        Some(logs::log_group_arn(region, identifier, true))
    }

    /// The resource the owning service authorizes its unfiltered `logs:DescribeLogGroups` on:
    /// a listing names no group, so the ARN that call is taken on carries neither a group nor a
    /// stream — the form that service builds for a call that names neither
    /// (`logs::log_stream_arn`).
    fn enumerated_resource(&self, region: &str) -> Option<String> {
        Some(logs::log_stream_arn(region, "", ""))
    }

    /// The owning service's own refusal of a `nextToken` its group listing will not resume
    /// from, which is what a listing of this type hands that call
    /// ([`logs::INVALID_NEXT_TOKEN_MESSAGE`]), inside this handler's client's account of the
    /// refused call.
    fn unresumable_page_token_detail(&self) -> Option<String> {
        Some(relayed_refusal_message(
            logs::INVALID_NEXT_TOKEN_MESSAGE,
            RelayedCall::once(SDK_CLIENT, crate::state::HANDLER_REFUSED_CALL_STATUS),
        ))
    }

    /// The owning service's refusal of a call the role may not make, inside this handler's
    /// client's account of it: that service answers such a call under the client-error status
    /// its own model gives every refusal of the class
    /// ([`crate::state::HANDLER_REFUSED_CALL_STATUS`]).
    fn withheld_call_account(&self, sentence: &str) -> Option<String> {
        Some(relayed_refusal_message(
            sentence,
            RelayedCall::once(SDK_CLIENT, crate::state::HANDLER_REFUSED_CALL_STATUS),
        ))
    }

    /// The read forwards the reference to `logs:DescribeLogGroups` at its
    /// [`READ_PREFIX_MEMBER`], so a reference outside what the owning service takes there —
    /// a value past either end of that shape's length or carrying a character its class
    /// excludes — is refused by that call, in that service's own words, before any group is
    /// looked for. No log group can carry such a name, so it is invalid input from the user
    /// rather than a group that is not there.
    ///
    /// A reference that is an ARN is a different fault, answered first: this type's primary
    /// identifier is the group's NAME, and the read handler builds the group's own
    /// `resourceArn` from it for the tag read it makes — so a reference that is ALREADY an ARN
    /// yields no `resourceArn` the owning service will take, and that service's own refusal of
    /// the member ([`logs_surface::INVALID_RESOURCE_ARN_MESSAGE`]) is what the handler fails
    /// with, inside its client's account of the refused call. Reported as the ARN it could not
    /// use rather than as a violation of a name filter the caller never wrote.
    fn unreadable_reference(&self, identifier: &str) -> Option<UnreadableReference> {
        if logs::is_arn(identifier) {
            return Some(UnreadableReference::Invalid(relayed_refusal_message(
                logs_surface::INVALID_RESOURCE_ARN_MESSAGE,
                RelayedCall::once(SDK_CLIENT, crate::state::HANDLER_REFUSED_CALL_STATUS),
            )));
        }
        logs::log_group_name_member_refusal(READ_PREFIX_MEMBER, identifier)
            .map(UnreadableReference::Invalid)
    }

    /// The UPDATE handler names the group it is to patch by the reference it was handed, at
    /// the member of `logs:DescribeLogGroups` that takes "the names and ARNs of the log groups"
    /// ([`UPDATE_IDENTIFIER_MEMBER`]) — so a reference that is an ARN travels on THAT member
    /// rather than on the name filter the read builds, and a value outside that member's
    /// element shape is refused by the owning service on it, in that service's own words
    /// ([`logs::log_group_identifiers::log_group_identifier_member_refusal`]), before any group
    /// is looked for. A group's own `Arn` is such a value: it ends in the wildcard that scopes
    /// the group's events, which the member's character class excludes.
    ///
    /// Everything else is the READ handler's own answer, because the update makes the read's
    /// calls too: an ARN that member DOES admit still yields no `resourceArn` for the tag read
    /// ([`Self::unreadable_reference`]), and a reference that is no ARN at all is the name
    /// filter's to refuse.
    fn unreadable_update_reference(&self, identifier: &str) -> Option<UnreadableReference> {
        if logs::is_arn(identifier) {
            if let Some(refusal) =
                logs::log_group_identifiers::log_group_identifier_member_refusal(
                    UPDATE_READ_CALL,
                    UPDATE_IDENTIFIER_MEMBER,
                    identifier,
                )
            {
                return Some(UnreadableReference::Invalid(relayed_refusal_message(
                    &refusal,
                    RelayedCall::once(SDK_CLIENT, crate::state::HANDLER_REFUSED_CALL_STATUS),
                )));
            }
        }
        self.unreadable_reference(identifier)
    }

    fn read(&self, region: &str, identifier: &str) -> Option<Value> {
        // The owning service holds its log groups in ONE namespace, so a group is the same
        // group whichever Region a call that names it was signed for.
        let _ = region;
        self.state.lock().log_groups.get(identifier).map(model)
    }

    fn list(&self, region: &str, after: Option<&str>, limit: usize) -> Vec<(String, Value)> {
        let _ = region;
        // The owning store keys its groups by name, so its own ordered range IS the
        // window a listing pages over — nothing is sorted, and nothing outside the
        // window is read.
        let store = self.state.lock();
        window(&store.log_groups, after, limit)
            .map(|(name, group)| (name.clone(), model(group)))
            .collect()
    }

    fn create(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        // The name a group is created under is the OWNING service's to accept: the domain
        // its model gives `logGroupName` (the shared reading of it,
        // `::service_common::cloudwatch_logs`) and the prefix that service keeps for
        // groups of its own — so nothing is created here under a name that service's own
        // API would refuse.
        if !::service_common::cloudwatch_logs::is_log_group_name(identifier) {
            return Err(NativeRefusal::Invalid(format!(
                "{IDENTIFIER_PROPERTY} {}",
                ::service_common::cloudwatch_logs::log_group_name_requirement()
            )));
        }
        if ::service_common::cloudwatch_logs::is_reserved_log_group_name(identifier) {
            return Err(NativeRefusal::Rejected(
                ::service_common::cloudwatch_logs::reserved_log_group_name_message(),
            ));
        }
        let desired = DesiredModel::read(
            identifier,
            properties,
            &Held {
                arn: &logs::log_group_arn(region, identifier, true),
                log_group_arn: &logs::log_group_arn(region, identifier, false),
                // No group holds a class or a key yet: this create is what settles the
                // class, and a key is one this path cannot apply at all.
                class: None,
                kms_key_id: None,
                // What the group this create provisions will report for the properties it
                // does not apply.
                unapplied: unapplied_properties(None),
            },
        )?;
        let mut store = self.state.lock();
        // The group is created in the owning service's store under its own rules: a name
        // it already holds is that service's own already-exists verdict, and its quota
        // bounds what this create may add.
        if store.log_groups.contains_key(identifier) {
            return Err(NativeRefusal::AlreadyExists);
        }
        if store.log_groups.len() >= logs::MAX_LOG_GROUPS {
            return Err(NativeRefusal::AtCapacity(logs::log_groups_quota_message()));
        }
        let mut group = logs::LogGroupRecord::new(region, identifier, epoch_millis(at));
        desired.apply(&mut group);
        let created = model(&group);
        store.log_groups.insert(identifier.to_string(), group);
        Ok(created)
    }

    fn update(
        &self,
        region: &str,
        identifier: &str,
        properties: &Value,
        at: SystemTime,
    ) -> Result<Value, NativeRefusal> {
        // One namespace per account, and a group's record carries no instant a model
        // changes.
        let _ = (region, at);
        let mut store = self.state.lock();
        let held = store
            .log_groups
            .get(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        let (arn, log_group_arn, class, kms_key_id) = (
            held.arn.clone(),
            held.log_group_arn.clone(),
            held.log_group_class.clone(),
            held.kms_key_id.clone(),
        );
        let unapplied = unapplied_properties(Some(held));
        let desired = DesiredModel::read(
            identifier,
            properties,
            &Held {
                arn: &arn,
                log_group_arn: &log_group_arn,
                class: Some(&class),
                kms_key_id: kms_key_id.as_deref(),
                unapplied,
            },
        )?;
        let group = store
            .log_groups
            .get_mut(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        desired.apply(group);
        Ok(model(group))
    }

    fn delete(&self, region: &str, identifier: &str, at: SystemTime) -> Result<(), NativeRefusal> {
        let _ = (region, at);
        let mut store = self.state.lock();
        let group = store
            .log_groups
            .get(identifier)
            .ok_or(NativeRefusal::NotFound)?;
        // Deletion protection "blocks all deletion operations until it is explicitly
        // disabled", so the owning service raises its own error about the group as it is —
        // a verdict the handler maps to none of its own — and the resource stays.
        if group.deletion_protection_enabled {
            return Err(NativeRefusal::Rejected(
                logs::log_group_delete_protected_message(),
            ));
        }
        store.log_groups.remove(identifier);
        Ok(())
    }
}

/// The resource model one log group renders as — the schema's properties the owning record
/// carries: the ones a group HAS (a group under no retention, no key and no tags carries
/// none of those properties, the same way the owning service's own reader reports none),
/// and the ones the type's read handler reports whether or not anything set them
/// ([`unapplied_properties`]).
fn model(group: &logs::LogGroupRecord) -> Value {
    let mut model = Map::new();
    model.insert(IDENTIFIER_PROPERTY.to_string(), Value::from(group.name.clone()));
    model.insert(ARN.to_string(), Value::from(group.arn.clone()));
    model.insert(
        LOG_GROUP_ARN.to_string(),
        Value::from(group.log_group_arn.clone()),
    );
    model.insert(
        LOG_GROUP_CLASS.to_string(),
        Value::from(group.log_group_class.clone()),
    );
    if let Some(days) = group.retention_in_days {
        model.insert(RETENTION_IN_DAYS.to_string(), Value::from(days));
    }
    if let Some(key) = &group.kms_key_id {
        model.insert(KMS_KEY_ID.to_string(), Value::from(key.clone()));
    }
    if !group.tags.is_empty() {
        model.insert(TAGS.to_string(), super::tag_list(group.tags.iter()));
    }
    model.extend(unapplied_properties(Some(group)));
    Value::Object(model)
}

/// What a read of a log group reports for the properties of the type's schema this path does
/// not apply ([`UNAPPLIED_PROPERTIES`]) — read off the owning record, and for `None`, the
/// group a create is about to provision, which holds none of them yet.
///
/// Every one of them is part of the model whether or not anything set it: the owning service
/// answers for a group it holds no policy document, no field index policy and no switch for
/// exactly as it answers for one that has never had any — no policy, no policies, and a
/// switch that is off — so the model carries that effective value rather than leaving the
/// property out. The same values are what a model submitted here may carry for them
/// ([`require_unapplied`]), so what a read reports and what a write accepts cannot disagree.
fn unapplied_properties(group: Option<&logs::LogGroupRecord>) -> Map<String, Value> {
    let data_protection_policy = group
        .and_then(|group| group.data_protection_policy.as_ref())
        .map_or_else(
            || Value::Object(Map::new()),
            |policy| policy_document(&policy.policy_document),
        );
    let field_index_policies = group
        .and_then(|group| group.index_policy.as_ref())
        .map_or_else(
            || Value::Array(Vec::new()),
            |policy| Value::Array(vec![policy_document(&policy.policy_document)]),
        );
    Map::from_iter([
        (DATA_PROTECTION_POLICY.to_string(), data_protection_policy),
        (FIELD_INDEX_POLICIES.to_string(), field_index_policies),
        (
            DELETION_PROTECTION_ENABLED.to_string(),
            Value::Bool(group.is_some_and(|group| group.deletion_protection_enabled)),
        ),
        (
            BEARER_TOKEN_AUTHENTICATION_ENABLED.to_string(),
            Value::Bool(
                group
                    .and_then(|group| group.bearer_token_authentication_enabled)
                    .unwrap_or(false),
            ),
        ),
    ])
}

/// One policy document the owning service holds, as a resource model carries it: the JSON
/// document itself, where a template and a resource model both write a policy as the object
/// it is, rather than as the text that service keeps it verbatim as.
///
/// A document that is not JSON at all is carried as no document: the owning service's own
/// calls take only a JSON policy, so there is none such to report.
fn policy_document(document: &str) -> Value {
    ::serde_json::from_str(document).unwrap_or_else(|_| Value::Object(Map::new()))
}

/// What the owning service already HOLDS for a group a model is read against: the values
/// the properties this path does not apply may be carried with, and nothing else.
struct Held<'a> {
    /// The group's own ARN in the spelling that carries the trailing `:*`, which every read
    /// reports.
    arn: &'a str,
    /// The group's own ARN in the spelling WITHOUT that trailing `:*`, which every read
    /// reports beside it.
    log_group_arn: &'a str,
    /// The class the group is of — `None` where no group holds one yet, which is the create
    /// that settles it.
    class: Option<&'a str>,
    /// The key the group's data is encrypted with, if any.
    kms_key_id: Option<&'a str>,
    /// What a read reports for the properties this path does not apply
    /// ([`unapplied_properties`]) — for a create, what the group it provisions will report.
    unapplied: Map<String, Value>,
}

/// What a resource model asks a log group to be: the properties this path APPLIES, having
/// been checked against the owning service's own rules.
struct DesiredModel {
    /// The class the group is to be of, or `None` to leave the record's own.
    log_group_class: Option<String>,
    /// The retention the group is to be under — `None` for a model that names none, which
    /// is a group that keeps its events forever.
    retention_in_days: Option<i32>,
    /// The tag set the group is to carry.
    tags: BTreeMap<String, String>,
}

impl DesiredModel {
    /// Read `properties` as the model of the group `identifier`, which the owning service
    /// holds `held` for — or state why that service would not take it.
    ///
    /// The identity, the read-only ARNs and every property this path does not apply may be
    /// CARRIED (a read reports them, so a model a client round-trips carries them) but only
    /// with the value the group already holds: a value accepted here and never applied
    /// would be one no later read reports.
    fn read(
        identifier: &str,
        properties: &Value,
        held: &Held<'_>,
    ) -> Result<Self, NativeRefusal> {
        let Some(model) = properties.as_object() else {
            return Err(NativeRefusal::Invalid(format!(
                "{TYPE_NAME} requires a resource model of its properties"
            )));
        };
        let mut desired = Self {
            log_group_class: None,
            retention_in_days: None,
            tags: BTreeMap::new(),
        };
        for (property, value) in model {
            match property.as_str() {
                IDENTIFIER_PROPERTY => require_value(property, value, identifier)?,
                ARN => require_value(property, value, held.arn)?,
                LOG_GROUP_ARN => require_value(property, value, held.log_group_arn)?,
                // Whether this key may encrypt this group is the key policy's answer, which
                // lives in KMS; see this module's header.
                KMS_KEY_ID => require_held(TYPE_NAME, property, value, held.kms_key_id)?,
                LOG_GROUP_CLASS => match held.class {
                    // The class is settled when the group is created: the owning service
                    // publishes no operation that moves a group from one class to another.
                    Some(held) => require_value(property, value, held)?,
                    None => {
                        let class = text(property, value)?;
                        if !LOG_GROUP_CLASS_VALUES.contains(&class.as_str()) {
                            return Err(NativeRefusal::Invalid(logs::invalid_value_message(
                                "logGroupClass",
                                LOG_GROUP_CLASS_VALUES.iter().copied(),
                            )));
                        }
                        desired.log_group_class = Some(class);
                    }
                },
                RETENTION_IN_DAYS => {
                    let days = value
                        .as_i64()
                        .and_then(|days| i32::try_from(days).ok())
                        .filter(|days| logs::RETENTION_IN_DAYS_VALUES.contains(days))
                        .ok_or_else(|| {
                            NativeRefusal::Invalid(logs::invalid_value_message(
                                "retention",
                                logs::RETENTION_IN_DAYS_VALUES,
                            ))
                        })?;
                    desired.retention_in_days = Some(days);
                }
                TAGS => desired.tags = tag_set(value)?,
                // Properties of the type the OWNING service installs or turns with a call of
                // its own, which this path does not make: every read reports them, so a model
                // may carry one with the value the group holds and nothing else; see this
                // module's header.
                other if UNAPPLIED_PROPERTIES.contains(&other) => {
                    require_unapplied(other, value, &held.unapplied)?;
                }
                other => {
                    return Err(NativeRefusal::Invalid(format!(
                        "{other} is not a property of {TYPE_NAME}"
                    )));
                }
            }
        }
        Ok(desired)
    }

    /// Write this model onto `group`. A property the model does not carry is CLEARED, so
    /// the record holds exactly the model that was applied rather than a mixture of it and
    /// whatever the group was before.
    fn apply(self, group: &mut logs::LogGroupRecord) {
        if let Some(class) = self.log_group_class {
            group.log_group_class = class;
        }
        group.retention_in_days = self.retention_in_days;
        group.tags = self.tags;
    }
}

/// The refusal for a property of the type's schema that THIS path does not apply — the
/// shared wording, so a caller can tell it from a property the type does not declare at
/// all.
fn unsupported(property: &str) -> NativeRefusal {
    super::unsupported(TYPE_NAME, property)
}

/// Check that a property this path does not apply carries exactly what a read of the group
/// reports for it.
///
/// Every read reports every one of them, so a model a client round-trips carries them, and
/// carrying one unchanged asks for nothing; any other value asks for the call the owning
/// service installs or turns it with, which this path does not make — refused as that
/// ([`unsupported`]) rather than accepted and dropped.
fn require_unapplied(
    property: &str,
    value: &Value,
    reported: &Map<String, Value>,
) -> Result<(), NativeRefusal> {
    (reported.get(property) == Some(value))
        .then_some(())
        .ok_or_else(|| unsupported(property))
}

/// The tag set `value` carries: the shared reading of a tag set, bounded by the owning
/// service's own per-resource tag quota.
fn tag_set(value: &Value) -> Result<BTreeMap<String, String>, NativeRefusal> {
    // The quota is on what the LIST carries, judged before any two entries of one key are
    // folded together, so a list past the quota is refused however many keys it repeats.
    let entries = super::tag_entries(value)?;
    if entries.len() > logs::MAX_TAGS_PER_RESOURCE {
        return Err(NativeRefusal::Rejected(logs::too_many_tags_message()));
    }
    let tags: BTreeMap<String, String> = entries.into_iter().collect();
    // The tag-key namespace the owning service keeps for Amazon Web Services' own tags is
    // not a caller's to assign, in its own words: a model naming one is refused here for
    // the same reason that service's own tagging operations refuse it, so nothing writes a
    // tag set into its store that its own API would not take.
    if logs::names_reserved_tag_key(tags.keys().map(String::as_str)) {
        return Err(NativeRefusal::Rejected(
            logs::RESERVED_TAG_KEY_MESSAGE.to_string(),
        ));
    }
    Ok(tags)
}
