// SPDX-License-Identifier: CC0-1.0

//! What a search of an instance's USERS admits a stored account by, the summary it reports and
//! the page it answers with.
//!
//! One concern, so one file, beside the record itself in [`super::users`] — the split the queue
//! plane keeps too ([`super::queue_search`]). A user search's criteria carries leaves no other
//! plane of this service models — a condition on the hierarchy group the account belongs to and
//! one on the entries of a list it holds — so which fields an account publishes, and what those
//! leaves mean for a stored one, are stated here and read by the one AND/OR walk every
//! control-plane search of this service shares ([`super::resource_search`]).

use crate::ops::types::{
    AttributeAndCondition as UserAttributeAndCondition, ControlPlaneUserAttributeFilter,
    HierarchyGroupCondition, StringCondition, TagCondition, UserIdentityInfoLite,
    UserSearchCriteria, UserSearchFilter, UserSearchSummary,
};

use super::{
    attribute_filter_admits_in_hierarchy, criteria_admits_by, hierarchy_group_condition_admits,
    string_condition_admits, tag_filter_admits, tags_out, AttributeAndCondition, AttributeFilter,
    InstanceRecord, SearchCriteria, SearchableFields, UserRecord,
};

/// The `FieldName` values a user-search string condition is compared against, from the model's
/// own note on the criteria's leaf
/// (`smithy_query(query="doc",shape="UserSearchCriteria",member="StringCondition")` -> "The
/// currently supported values for FieldName are Username, FirstName, LastName,
/// RoutingProfileId, SecurityProfileId, resourceId."), paired here with the record member each
/// one reads ([`UserRecord::searchable_fields`]).
pub const USER_SEARCH_FIELDS: [&str; 6] = [
    "Username",
    "FirstName",
    "LastName",
    "RoutingProfileId",
    "SecurityProfileId",
    "resourceId",
];

/// The page size `SearchUsers` reports when the caller sends no `MaxResults`: its page-size
/// member documents no default
/// (`smithy_query(query="doc",shape="SearchUsersRequest",member="MaxResults")` -> "The maximum
/// number of results to return per page."), so the modelled maximum of the shape it targets
/// (`MaxResult500`, range 1..500) stands in, for the reason
/// [`super::LIST_INSTANCES_DEFAULT_PAGE_SIZE`] gives: an unpaginated caller sees as much as one
/// page can legally hold.
pub const SEARCH_USERS_DEFAULT_PAGE_SIZE: usize = 500;

/// The criteria `SearchUsers` narrows by, read as [`super::resource_search`] reads every
/// control-plane search criteria of this service. The leaves this shape carries beyond the
/// string one are this plane's own, so they are read against the stored account by
/// [`UserRecord::admitted_by`] rather than by the shared walk.
impl SearchCriteria for UserSearchCriteria {
    fn and_conditions(&self) -> &[Self] {
        self.and_conditions.as_deref().unwrap_or_default()
    }

    fn or_conditions(&self) -> &[Self] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn string_condition(&self) -> Option<&StringCondition> {
        self.string_condition.as_ref()
    }
}

/// The attribute conditions a user search's filter carries, read as every attribute filter of
/// this service is read, plus the hierarchy group condition this one also models.
impl AttributeFilter for ControlPlaneUserAttributeFilter {
    type And = UserAttributeAndCondition;

    fn or_conditions(&self) -> &[Self::And] {
        self.or_conditions.as_deref().unwrap_or_default()
    }

    fn and_condition(&self) -> Option<&Self::And> {
        self.and_condition.as_ref()
    }

    fn tag_condition(&self) -> Option<&TagCondition> {
        self.tag_condition.as_ref()
    }

    fn hierarchy_group_condition(&self) -> Option<&HierarchyGroupCondition> {
        self.hierarchy_group_condition.as_ref()
    }
}

/// One AND node of that filter: the tag conditions every attribute filter's node carries, and
/// the hierarchy group condition this plane's node carries beside them.
impl AttributeAndCondition for UserAttributeAndCondition {
    fn tag_conditions(&self) -> &[TagCondition] {
        self.tag_conditions.as_deref().unwrap_or_default()
    }

    fn hierarchy_group_condition(&self) -> Option<&HierarchyGroupCondition> {
        self.hierarchy_group_condition.as_ref()
    }
}

impl UserRecord {
    /// The fields a search condition names this account by ([`USER_SEARCH_FIELDS`]), each
    /// paired with the value this record holds for it.
    ///
    /// ONE ENTRY PER VALUE: the security profiles an account is granted are a list, so the
    /// record publishes one `SecurityProfileId` entry per profile and a condition on that field
    /// is admitted by any one of them, the same profiles a read of the account reports. A field
    /// the account holds nothing for — the names of an identity it was created without — is
    /// published with no value, which no condition admits.
    #[must_use]
    pub fn searchable_fields(&self) -> Vec<(&str, Option<&str>)> {
        let identity = self.identity_info.as_ref();
        let mut fields = vec![
            (USER_SEARCH_FIELDS[0], Some(self.username.as_str())),
            (
                USER_SEARCH_FIELDS[1],
                identity.and_then(|info| info.first_name.as_deref()),
            ),
            (
                USER_SEARCH_FIELDS[2],
                identity.and_then(|info| info.last_name.as_deref()),
            ),
            (
                USER_SEARCH_FIELDS[3],
                Some(self.routing_profile_id.as_str()),
            ),
            (USER_SEARCH_FIELDS[5], Some(self.id.as_str())),
        ];
        fields.extend(
            self.security_profile_ids
                .iter()
                .map(|id| (USER_SEARCH_FIELDS[4], Some(id.as_str()))),
        );
        fields
    }

    /// Whether the search `criteria` admit this account.
    ///
    /// The AND/OR tree is the one every control-plane search of this service walks
    /// ([`criteria_admits_by`]); the leaves are read against the STORED account, so a search can
    /// never report a user whose values do not satisfy them:
    ///
    /// * the string leaf compares one of the fields this record publishes
    ///   ([`UserRecord::searchable_fields`]);
    /// * the hierarchy group leaf names the group the account belongs to
    ///   ([`hierarchy_group_condition_admits`]);
    /// * a `ListCondition` names the entries of a list the account holds — the proficiencies
    ///   its target enum names (`smithy_query(query="shape",shape="TargetListType")` ->
    ///   PROFICIENCIES). A proficiency is put on an account only by the operations that
    ///   associate one with it, and this service stores none, so no account holds such an entry
    ///   and a condition over them narrows the answer to nothing rather than widening it to
    ///   everything — the reading [`super::resource_search`] gives every condition a search
    ///   cannot evaluate.
    #[must_use]
    pub fn admitted_by(&self, criteria: &UserSearchCriteria) -> bool {
        let fields = self.searchable_fields();
        let fields: SearchableFields<'_> = &fields;
        criteria_admits_by(criteria, &|node: &UserSearchCriteria| {
            node.string_condition
                .as_ref()
                .is_none_or(|condition| string_condition_admits(condition, fields))
                && node.hierarchy_group_condition.as_ref().is_none_or(|condition| {
                    hierarchy_group_condition_admits(condition, self.hierarchy_group_id.as_deref())
                })
                && node.list_condition.is_none()
        })
    }

    /// The modelled `UserSearchSummary` a search of this instance's users reports.
    ///
    /// The same stored record [`UserRecord::to_user`] projects, cut to the members the summary
    /// shape declares (`smithy_query(query="shape",shape="UserSearchSummary")`): the identity is
    /// reported as the `UserIdentityInfoLite` that shape names — the two name members of it, and
    /// none of the addresses the full identity carries — and the last-modified members a read
    /// reports are no members of it at all. Every other member is the one the create stored, so
    /// a search and the read behind it can never disagree about an account they both report.
    #[must_use]
    pub fn to_search_summary(&self) -> UserSearchSummary {
        UserSearchSummary {
            arn: Some(self.arn.clone()),
            directory_user_id: self.directory_user_id.clone(),
            hierarchy_group_id: self.hierarchy_group_id.clone(),
            id: Some(self.id.clone()),
            identity_info: self.identity_info.as_ref().map(|info| UserIdentityInfoLite {
                first_name: info.first_name.clone(),
                last_name: info.last_name.clone(),
            }),
            phone_config: self.phone_config.clone(),
            routing_profile_id: Some(self.routing_profile_id.clone()),
            security_profile_ids: Some(self.security_profile_ids.clone()),
            tags: tags_out(&self.tags),
            username: Some(self.username.clone()),
            auto_accept_configs: self.auto_accept_configs.clone(),
            after_contact_work_configs: self.after_contact_work_configs.clone(),
            phone_number_configs: self.phone_number_configs.clone(),
            persistent_connection_configs: self.persistent_connection_configs.clone(),
            voice_enhancement_configs: self.voice_enhancement_configs.clone(),
        }
    }
}

impl InstanceRecord {
    /// Every user of this instance the search `criteria` and `filter` admit, each paired with
    /// the identifier a page of them is cut on and projected as the modelled summary a search
    /// reports.
    ///
    /// A pure read of the store: the page a search answers with is cut out of this by
    /// [`super::paginate`] once the guard is released, and the count it reports is how many
    /// entries this hands back. Criteria and filters the request leaves out narrow nothing, so a
    /// search carrying neither reports every user the instance holds — in ascending identifier
    /// order, the order the records are kept in and the key a page cursor names.
    #[must_use]
    pub fn searched_users(
        &self,
        criteria: Option<&UserSearchCriteria>,
        filter: Option<&UserSearchFilter>,
    ) -> Vec<(String, UserSearchSummary)> {
        let tag_filter = filter.and_then(|filter| filter.tag_filter.as_ref());
        let attribute_filter = filter.and_then(|filter| filter.user_attribute_filter.as_ref());
        self.users
            .values()
            .filter(|record| {
                criteria.is_none_or(|criteria| record.admitted_by(criteria))
                    && tag_filter.is_none_or(|filter| tag_filter_admits(filter, &record.tags))
                    && attribute_filter.is_none_or(|filter| {
                        attribute_filter_admits_in_hierarchy(
                            filter,
                            &record.tags,
                            record.hierarchy_group_id.as_deref(),
                        )
                    })
            })
            .map(|record| (record.id.clone(), record.to_search_summary()))
            .collect()
    }
}
