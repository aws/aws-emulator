// SPDX-License-Identifier: CC0-1.0

//! The change-set resource of this service's store.
//!
//! A change set is how a write reaches an agent context: it is created, evaluated
//! against the agent context's curation policies, and then applied. Everything a read
//! of one reports is on the record, and the status it reports is the STORED one —
//! materialised when the instant the application was due has passed, never slept for.
//!
//! The derivations (the id, the status lifecycle) live beside the record rather than
//! in one operation's file, because the operations that create change sets and the
//! operations that read them are not the same ones.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use super::*;
use crate::ops::types::{
    AccessControlConfig, AccessDeniedException, ChangeSetOperation, ChangeSetSummary,
};

/// The sequence a change-set page cursor names, so a cursor minted for one
/// collection cannot be replayed against another.
const CHANGE_SET_PAGE_TOKEN_PREFIX: &str = "change-sets:";

/// The prefix of a `ChangeSetId`, as the model's own examples write one
/// (`cs-8e1f3a5c7b9d4e2f6a0c1b3d5e7f9a2b`).
pub const CHANGE_SET_ID_PREFIX: &str = "cs-";

/// `ChangeSetStatus`: "AWS Context is evaluating the change set against the agent
/// context's curation policies."
pub const CHANGE_SET_STATUS_DRAFT: &str = "DRAFT";

/// `ChangeSetStatus`: "AWS Context applied the change set. This status is final."
pub const CHANGE_SET_STATUS_PUBLISHED: &str = "PUBLISHED";

/// `ChangeSetStatus`: "Held for review as a curation proposal. It moves to
/// AUTHORIZED or SUPPRESSED when the proposal is decided … While the change set is
/// PENDING, you can remove operations from it with UpdateChangeSet."
pub const CHANGE_SET_STATUS_PENDING: &str = "PENDING";

/// `AccessControl`: "Every caller may read the content."
pub const ACCESS_CONTROL_NO_ACL: &str = "NO_ACL";

/// `AccessControl`: "Some callers can't read the content."
pub const ACCESS_CONTROL_ACL_RESTRICTED: &str = "ACL_RESTRICTED";

/// The `principalId` that stands for "every reader authorized on the resource",
/// from the member's own doc.
pub const EVERY_READER_PRINCIPAL: &str = "*";

/// `AccessEffect`'s value for the entry that refuses access, which an access control
/// list resolves before any ALLOW: "Deny wins."
pub const ACCESS_EFFECT_DENY: &str = "DENY";

/// The `Activity` a change set a `CreateChangeSet` call wrote carries:
/// `generatedBy`'s own doc — "one that a CreateChangeSet call makes carries
/// DIRECT_MODIFICATION".
pub const ACTIVITY_DIRECT_MODIFICATION: &str = "DIRECT_MODIFICATION";

/// How many change sets one agent context holds before `CreateChangeSet` refuses.
///
/// The emulator's OWN ceiling rather than a claim about any account's quota, for the
/// same reason as [`MAX_AGENT_CONTEXTS`]: it is what stops a caller looping on
/// `CreateChangeSet` from growing the store until the process runs out of memory.
pub const MAX_CHANGE_SETS_PER_AGENT_CONTEXT: usize = 1_000;

/// The `quotaCode` a change-set-count refusal names, so a caller can look the quota
/// up.
pub const CHANGE_SETS_QUOTA_CODE: &str = "ChangeSetsPerAgentContext";

/// The `changeSetVersion` a freshly created change set carries, from the member's own
/// `@range(min: 1)`.
pub const FIRST_CHANGE_SET_VERSION: i32 = 1;

/// How long after it was created a change set's application falls due.
///
/// `ChangeSetStatus` walks DRAFT -> … -> PUBLISHED, so a change set is not applied at
/// the instant it is created. The span is the emulator's own choice — the model
/// documents no duration — and it is recorded as a due INSTANT on the record rather
/// than waited for, so no request ever blocks on it.
pub const CHANGE_SET_APPLIES_AFTER: Duration = STATUS_SETTLE_AFTER;

/// A stored change set: what created it, and where it has reached in its lifecycle.
#[derive(Debug, Clone)]
pub struct StoredChangeSet {
    pub id: String,
    /// The agent context the change set writes to, by its `agentContextId`.
    pub agent_context_id: String,
    pub status: String,
    /// `accessControl`: who may read the change set's content.
    pub access_control: String,
    /// `generatedBy`: the activity that produced it, or `None` for a change set no
    /// activity of this API version claims.
    pub generated_by: Option<String>,
    /// The ARN of the connection whose data source produced this change set, or `None`
    /// for "a change that no connection produced, such as a direct `CreateChangeSet`
    /// call" (`GetChangeSet`'s `connectionArn`).
    pub connection_arn: Option<String>,
    /// `changeSetVersion`, which "increases on each edit and each status change".
    pub version: i32,
    /// The items the change set writes — "the nodes and relationships it adds,
    /// updates, or deletes" — in the order the write carried them, which is the
    /// order `ListChangeSetOperations` pages them back in.
    pub operations: Vec<ChangeSetOperation>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// When the change set's application falls due, or `None` once it has been
    /// applied. Recorded as an instant rather than waited for.
    pub applies_at: Option<SystemTime>,
    /// Position in this store's insertion order, so a listing pages deterministically.
    pub seq: u64,
}

impl StoredChangeSet {
    /// A change set an activity has just written, which AWS Context has yet to apply:
    /// DRAFT, at its first version, due to be applied one span from `now`.
    pub fn drafted(
        id: &str,
        agent_context_id: &str,
        generated_by: &str,
        now: SystemTime,
        seq: u64,
    ) -> Self {
        Self {
            id: id.to_string(),
            agent_context_id: agent_context_id.to_string(),
            status: CHANGE_SET_STATUS_DRAFT.to_string(),
            // The content an import task writes is readable by every reader of the
            // agent context, which `AccessControl.NO_ACL` is: "Every caller may read
            // the content."
            access_control: ACCESS_CONTROL_NO_ACL.to_string(),
            generated_by: Some(generated_by.to_string()),
            // A task writes into the agent context it was started on; no connection's
            // data source produced its content.
            connection_arn: None,
            version: FIRST_CHANGE_SET_VERSION,
            // A task reports the change sets it wrote as its `outputs`; the items
            // each one carries are not part of what the task's own input records.
            operations: Vec::new(),
            created_at: now,
            // `updatedAt` is when the change set last changed, which is its creation
            // until its status moves.
            updated_at: now,
            applies_at: Some(now + CHANGE_SET_APPLIES_AFTER),
            seq,
        }
    }

    /// A change set a `CreateChangeSet` call has just proposed: the operations it
    /// carries, the access control the nodes it writes are readable under, and the
    /// status its evaluation against the agent context's curation policies reached.
    ///
    /// `CreateChangeSet`'s own `status` is "PENDING (held for curator review) or
    /// PUBLISHED (applied)", which are where the two ends of `ChangeSetStatus`'s
    /// DRAFT walk come out: DRAFT "moves … to PENDING if a policy holds it for
    /// review, or to AUTHORIZED if the policies permit it", and an AUTHORIZED change
    /// set "is approved, and AWS Context is applying it", reaching PUBLISHED. So a
    /// change set no policy holds is applied by the time the call answers, and one a
    /// policy holds waits for its curator rather than for the clock — neither has a
    /// transition left that a span would owe.
    pub fn proposed(
        id: &str,
        agent_context_id: &str,
        operations: Vec<ChangeSetOperation>,
        access_control: String,
        held_for_review: bool,
        now: SystemTime,
        seq: u64,
    ) -> Self {
        Self {
            id: id.to_string(),
            agent_context_id: agent_context_id.to_string(),
            status: if held_for_review {
                CHANGE_SET_STATUS_PENDING.to_string()
            } else {
                CHANGE_SET_STATUS_PUBLISHED.to_string()
            },
            access_control,
            generated_by: Some(ACTIVITY_DIRECT_MODIFICATION.to_string()),
            // "Absent for a change that no connection produced, such as a direct
            // CreateChangeSet call."
            connection_arn: None,
            version: FIRST_CHANGE_SET_VERSION,
            operations,
            created_at: now,
            // `updatedAt` is when the change set last changed, which is its creation
            // until its status moves.
            updated_at: now,
            // Nothing is owed: a PUBLISHED change set stands in a status
            // `ChangeSetStatus` calls final, and a PENDING one moves "when the
            // proposal is decided", which is a curator's call rather than the
            // clock's.
            applies_at: None,
            seq,
        }
    }

    /// Materialise the application the clock has made due, if any.
    ///
    /// The change set was owed PUBLISHED at [`applies_at`](Self::applies_at) whether
    /// or not anybody called, so reporting it is not a change the caller caused. The
    /// version moves with the status, which `ChangeSetStatus` requires:
    /// "`changeSetVersion` increases on each edit and each status change."
    pub fn settle(&mut self, now: SystemTime) {
        let Some(due) = self.applies_at.filter(|due| now >= *due) else {
            return;
        };
        self.status = CHANGE_SET_STATUS_PUBLISHED.to_string();
        self.version = self.version.saturating_add(1);
        self.updated_at = due;
        self.applies_at = None;
    }

    /// Whether the change set has been applied — the status `ChangeSetStatus` calls
    /// final: "AWS Context applied the change set."
    pub fn is_published(&self) -> bool {
        self.status == CHANGE_SET_STATUS_PUBLISHED
    }

    /// Drop the items standing at the positions `named` from the change set, answering
    /// whether any were dropped.
    ///
    /// The version moves with the edit — "`changeSetVersion` increases on each edit and
    /// each status change" — and only with one: "Versions are immutable, so a version
    /// number names one exact state of the change set", so an edit that names no item
    /// leaves the change set, its version and its `updatedAt` exactly as they stood.
    pub fn drop_operations(&mut self, named: &[usize], now: SystemTime) -> bool {
        if named.is_empty() {
            return false;
        }
        let dropped: HashSet<usize> = named.iter().copied().collect();
        self.operations = ::std::mem::take(&mut self.operations)
            .into_iter()
            .enumerate()
            .filter(|(index, _)| !dropped.contains(index))
            .map(|(_, operation)| operation)
            .collect();
        self.version = self.version.saturating_add(1);
        // `updatedAt` is "when the change set was last updated, such as when its status
        // changed or its operations were edited".
        self.updated_at = write_instant(now, self.updated_at);
        true
    }

    /// Whether the node IDs this change set's items name are ones AWS CONTEXT BUILT,
    /// rather than ones a caller sent.
    ///
    /// `PutOperation.entity`: a node put a CALLER sends carries an `entity.nodeId` "AWS
    /// Context ignores", because "a node's ID comes from its properties" and the ID "comes
    /// from the ID rules of the node type's ontology" — which the read answers as "a
    /// placeholder of the form `~operations/<index>`, which isn't the node's ID in the
    /// agent context". A change set a `CreateChangeSet` call made "carries
    /// DIRECT_MODIFICATION" (`generatedBy`), so that is the write whose node IDs are not
    /// settled.
    ///
    /// Every other change set here was written by AWS Context ITSELF, which had to build
    /// each node's ID to write the edges that name it ("An edge names its endpoints by
    /// these built IDs") — so for those the stored `entity.nodeId` IS the node's ID in the
    /// agent context, and a read that replaced it with a placeholder would report an
    /// endpoint its own edges name as a node the caller cannot find.
    pub fn node_ids_are_built(&self) -> bool {
        self.generated_by
            .as_deref()
            .is_some_and(|activity| activity != ACTIVITY_DIRECT_MODIFICATION)
    }

    /// The ARN of the connection that produced the change set, as a read reports it.
    ///
    /// `GetChangeSet`'s `connectionArn`: "Absent for a change that no connection produced,
    /// such as a direct `CreateChangeSet` call, and for every `ACL_RESTRICTED` change set,
    /// because the connection would identify the source of the restricted content."
    pub fn reported_connection_arn(&self) -> Option<String> {
        (self.access_control != ACCESS_CONTROL_ACL_RESTRICTED)
            .then(|| self.connection_arn.clone())
            .flatten()
    }

    /// The record as a listing reports it: "A summary of a change set's latest
    /// version, as returned by ListChangeSets", which carries the change set's
    /// metadata and none of its operations.
    ///
    /// Every member comes from the stored record, so a listed summary and a
    /// `GetChangeSet` of the same change set can never disagree.
    pub fn summary(&self) -> ChangeSetSummary {
        ChangeSetSummary {
            id: self.id.clone(),
            agent_context_id: self.agent_context_id.clone(),
            status: self.status.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            access_control: Some(self.access_control.clone()),
            generated_by: self.generated_by.clone(),
            // "Absent when AWS Context gave no reason": the activities this service
            // writes change sets for give none, which is what `GetChangeSet` reports
            // for the same record.
            status_reason: None,
        }
    }
}

impl ComAmazonawsContextContextState {
    /// Mint a `changeSetId` no stored change set holds.
    pub fn mint_change_set_id(&self) -> String {
        loop {
            let candidate = format!("{CHANGE_SET_ID_PREFIX}{}", fresh_hex32());
            if !self.change_sets.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// Materialise every change-set application the clock has already made due.
    pub fn settle_change_sets(&mut self, now: SystemTime) {
        for change_set in self.change_sets.values_mut() {
            change_set.settle(now);
        }
    }

    /// How many change sets the agent context `agent_context_id` holds, which is
    /// what a create is held against the per-agent-context ceiling by.
    pub fn change_set_count_of(&self, agent_context_id: &str) -> usize {
        self.change_sets
            .values()
            .filter(|record| record.agent_context_id == agent_context_id)
            .count()
    }

    /// Whether a change to the agent context `agent_context_id` is HELD for a
    /// curator's review rather than applied.
    ///
    /// A curation policy carries "rules that decide whether a change to an agent
    /// context is held for review as curation proposals instead of applied
    /// automatically", and `CurationPolicyStatus.ACTIVE` is "The policy has a
    /// published version, which the agent contexts associated with it enforce" —
    /// while DRAFT is "The policy has never been published, so no agent context
    /// enforces it" and DELETED is "Nothing enforces it". So a change is held
    /// exactly when the agent context it writes to enforces a policy, and applied
    /// when it enforces none.
    pub fn change_is_held_for_review(&self, agent_context_id: &str) -> bool {
        self.agent_contexts
            .get(agent_context_id)
            .is_some_and(|context| {
                context.curation_policy_ids.iter().any(|identifier| {
                    self.curation_policy(identifier)
                        .is_some_and(|policy| policy.status == CURATION_POLICY_STATUS_ACTIVE)
                })
            })
    }

    /// The stored change set `change_set_id` names under the agent context
    /// `identifier` addresses, after the items `operations_to_remove` names have been
    /// dropped from it, as the edit reports it.
    ///
    /// The rules are the ones the operation and the shapes it answers with state. An
    /// edit "Drops operations from a change set that is held for curator review", and
    /// `ChangeSetStatus` says "While the change set is PENDING, you can remove
    /// operations from it with UpdateChangeSet" — so a change set standing in any other
    /// status refuses the edit and keeps every item it holds. `ACL_RESTRICTED` is "Only
    /// an allowed end user can read the content (its operations), and the change set
    /// can't be edited". And the version the request presents has to be the one the
    /// change set stands at: "The edit applies only if it's still the latest version.
    /// Otherwise, the request fails with ConflictException."
    ///
    /// The checks run before anything is written, so a refused edit leaves the change
    /// set exactly as it stood.
    pub fn edited_change_set(
        &mut self,
        identifier: &str,
        change_set_id: &str,
        change_set_version: i32,
        operations_to_remove: &[ChangeSetOperation],
        now: SystemTime,
    ) -> Result<StoredChangeSet, ChangeSetEditRejection> {
        // Every transition the clock already owed is materialised first — the settle of
        // the tasks that write change sets settles the change sets themselves too
        // ([`ComAmazonawsContextContextState::settle_tasks`]) — so the status the edit is
        // held against is the one a read of the change set reports.
        self.settle_tasks(now);
        let agent_context_id = self
            .settled_agent_context(identifier, now)
            .map(|agent_context| agent_context.id.clone());
        let edited = match self.change_sets.get_mut(change_set_id) {
            // A change set is held under the agent context it writes to, so one
            // addressed under any other agent context is a change set this request names
            // nothing of: "If the change set belongs to another agent context, the
            // request fails with ResourceNotFoundException."
            Some(record) if Some(&record.agent_context_id) == agent_context_id.as_ref() => {
                if record.access_control == ACCESS_CONTROL_ACL_RESTRICTED {
                    return Err(ChangeSetEditRejection::Restricted(
                        change_set_content_restricted(),
                    ));
                }
                if record.status != CHANGE_SET_STATUS_PENDING {
                    return Err(ChangeSetEditRejection::Conflict(change_set_not_editable(
                        &record.id,
                        &record.status,
                    )));
                }
                // `changeSetVersion`: "The change set version that you read with
                // GetChangeSet. The edit applies only if it's still the latest version.
                // Otherwise, the request fails with ConflictException." A version that is
                // not the one the change set stands at, and an item the change set no
                // longer holds, are the same thing: what the caller read is no longer
                // what the change set is.
                if record.version != change_set_version {
                    return Err(ChangeSetEditRejection::Conflict(
                        change_set_changed_since_read(&record.id),
                    ));
                }
                let Some(named) = record.named_operations(operations_to_remove) else {
                    return Err(ChangeSetEditRejection::Conflict(
                        change_set_changed_since_read(&record.id),
                    ));
                };
                // An edge of the change set names its endpoints by the IDs the node puts
                // of that same change set build, so an edit that drops a put an edge still
                // names would leave the change set unappliable.
                if let Some(endpoint) = record.orphaned_endpoint(&named) {
                    return Err(ChangeSetEditRejection::Conflict(
                        change_set_edge_needs_endpoint(&record.id, &endpoint),
                    ));
                }
                record.drop_operations(&named, now);
                record.clone()
            }
            _ => {
                return Err(ChangeSetEditRejection::NotFound(change_set_not_found(
                    change_set_id,
                )))
            }
        };
        Ok(edited)
    }

    /// The stored change set `change_set_id` names under the agent context
    /// `identifier` addresses, settled against `now` — or `None` when this account
    /// holds no such change set, which includes one whose agent context is gone.
    ///
    /// Every transition the clock owes is materialised first, the tasks that write
    /// change sets included, so one walk both reports and settles the store.
    pub fn settled_change_set(
        &mut self,
        identifier: &str,
        change_set_id: &str,
        now: SystemTime,
    ) -> Option<StoredChangeSet> {
        self.settle_tasks(now);
        let agent_context_id = self.settled_agent_context(identifier, now)?.id.clone();
        self.change_sets
            .get(change_set_id)
            .filter(|change_set| change_set.agent_context_id == agent_context_id)
            .cloned()
    }

    /// One page of the change-set listing of the agent context `agent_context_id`:
    /// the summaries of the stored change sets the request's filters admit, at most
    /// `page_size` of them, and the token the NEXT page resumes after — `None` when
    /// nothing is left over. The whole answer is `None` when `next_token` is a value
    /// this store did not mint, which the caller refuses.
    ///
    /// The filters are the operation's own: `status` is required, so only the change
    /// sets standing in it are reported; `accessControl` keeps only the change sets
    /// carrying the value it names ("If you omit it, every change set in the status
    /// is listed"); and `generatedBy` keeps only the change sets that activity wrote
    /// ("If you omit it, change sets from every activity are listed. A change set
    /// without a `generatedBy` … matches no value").
    ///
    /// The order is the operation's own — "Lists an agent context's change sets that
    /// have the specified `status`, newest first" — so the walk is over when each
    /// change set was CREATED, the insertion sequence breaking a tie between two
    /// created in the same instant, which is what makes the order total and so a
    /// cursor over it sound.
    pub fn change_set_page(
        &self,
        agent_context_id: &str,
        status: &str,
        access_control: Option<&str>,
        generated_by: Option<&str>,
        next_token: Option<&str>,
        page_size: usize,
    ) -> Option<(Vec<ChangeSetSummary>, Option<String>)> {
        let resume_after = match next_token {
            None => None,
            Some(token) => Some(decode_page_cursor(
                &self.page_token_key,
                CHANGE_SET_PAGE_TOKEN_PREFIX,
                token,
            )?),
        };
        let (page, resume_at) = page_of(
            self.change_sets
                .values()
                .filter(|record| record.agent_context_id == agent_context_id)
                .filter(|record| record.status == status)
                .filter(|record| {
                    access_control.is_none_or(|wanted| record.access_control == wanted)
                })
                .filter(|record| {
                    generated_by
                        .is_none_or(|wanted| record.generated_by.as_deref() == Some(wanted))
                })
                .map(|record| (record_cursor(record.created_at, record.seq), record)),
            resume_after,
            page_size,
        );
        Some((
            page.iter().map(|record| record.summary()).collect(),
            resume_at.map(|cursor| {
                encode_page_cursor(&self.page_token_key, CHANGE_SET_PAGE_TOKEN_PREFIX, cursor)
            }),
        ))
    }
}

/// Why an edit of a change set cannot be applied, each variant carrying the modelled
/// error that states it: the change set the request addressed is not one this account
/// holds, its content is not readable, or its own state refuses the edit.
#[derive(Debug)]
pub enum ChangeSetEditRejection {
    NotFound(ResourceNotFoundException),
    Restricted(AccessDeniedException),
    Conflict(ConflictException),
}

/// The modelled 409 for an edit the change set's own status refuses: "While the change
/// set is PENDING, you can remove operations from it with UpdateChangeSet", so every
/// other status holds no edit open.
///
/// `ResourceType` carries no value for a change set, as [`change_set_not_found`] says, so
/// the member is absent here, and so is `resourceId`, as the modelled conflict of this
/// operation carries neither. The sentence names the change set the request addressed and
/// the status it has reached, which is how this service states a refusal that the
/// addressed resource's own status decided.
pub fn change_set_not_editable(change_set_id: &str, status: &str) -> ConflictException {
    ConflictException {
        message: format!(
            "ChangeSet {change_set_id} is {status} and can no longer be edited."
        ),
        resource_id: None,
        resource_type: None,
    }
}

/// The modelled 409 for an edit whose view of the change set is not the current one: the
/// `changeSetVersion` it presents names a state the change set has not reached, or an
/// item it names is one the change set no longer holds.
///
/// `changeSetVersion` is "The change set version that you read with GetChangeSet. The
/// edit applies only if it's still the latest version. Otherwise, the request fails with
/// ConflictException", and the sentence is the one the model states for exactly that
/// case: it says that the change set moved on after the caller read it and names the read
/// that answers the version the next edit has to present. It takes no version and no item
/// at all — what the caller presented is the value this service refuses, not part of the
/// sentence that refuses it, and the current state is what the read it points at answers.
pub fn change_set_changed_since_read(change_set_id: &str) -> ConflictException {
    ConflictException {
        message: format!(
            "ChangeSet {change_set_id} changed since it was read. Read it again with \
             GetChangeSet for its current changeSetVersion and review it again."
        ),
        resource_id: None,
        resource_type: None,
    }
}

/// The modelled 409 for an edit that would drop the node put an edge of the same change
/// set names as an endpoint.
///
/// `PutOperation`: "An edge names its endpoints by these built IDs", so an edge left
/// naming a node no operation of the change set writes is a change AWS Context cannot
/// apply. The sentence names the change set the request addressed, the endpoint that would
/// be left naming nothing, and what the caller does about it — which is how this service
/// states a refusal another resource's dependency decided.
pub fn change_set_edge_needs_endpoint(change_set_id: &str, node_id: &str) -> ConflictException {
    ConflictException {
        message: format!(
            "Node {node_id} cannot be removed while ChangeSet {change_set_id} holds an edge \
             that names it. Remove the edge in the same request."
        ),
        resource_id: None,
        resource_type: None,
    }
}

/// The modelled 403 for a request that would reach the CONTENT of an `ACL_RESTRICTED`
/// change set — the items it holds — whether to page them or to drop one.
///
/// `AccessControl.ACL_RESTRICTED` is "Only an allowed end user can read the content (its
/// operations), and the change set can't be edited", and an access control list allows a
/// reader only by naming its principal or every reader through `*`, so a request
/// carrying no end-user identity at all is "every other reader", which
/// `AccessControlConfig` denies.
///
/// One copy, so the read that pages a change set's items and the edit that drops them
/// cannot disagree about what they refuse.
pub fn change_set_content_restricted() -> AccessDeniedException {
    AccessDeniedException {
        message: CONTENT_RESTRICTED.to_string(),
    }
}

/// Why a caller carrying no allowed end-user identity cannot reach an `ACL_RESTRICTED`
/// change set's content, worded as the modelled error itself states the condition: "You
/// don't have sufficient access to perform this operation. Verify that you have
/// permission to perform the operation on the resource."
const CONTENT_RESTRICTED: &str = "You don't have sufficient access to perform this \
     operation. Verify that you have permission to perform the operation on the resource.";

/// The modelled 404 for a change set this account does not hold under the agent
/// context the request named.
///
/// `ResourceType` carries no value for a change set, so the member every refusal of
/// this service fills with the kind it addressed is absent here; a change set carries
/// no ARN in this model either ("The change set's opaque instance ID. Requests take
/// it as `changeSetId`"), so the sentence names it by the id the request sent, and
/// spells the kind the way the service's own refusal does — one word, as the shape
/// `ChangeSetId` and the member `changeSetId` write it.
pub fn change_set_not_found(change_set_id: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("ChangeSet not found: {change_set_id}"),
        resource_id: Some(change_set_id.to_string()),
        resource_type: None,
    }
}

/// The modelled 404 a CHANGE-SET request answers when the agent context whose change
/// sets it addresses is not one this account holds.
///
/// A change-set request addresses a change set, or the collection of them, INSIDE an
/// agent context: the agent context it names is the CONTAINER the call reaches through
/// rather than the resource the call is about. The refusal for that container therefore
/// states the rule and nothing else — a fixed sentence naming the resource kind, with no
/// part of the request or of this account in it: not the identifier the caller sent, not
/// the ARN it resolves to, not the account or the Region. What the caller reads the
/// addressed value back from is `resourceId`, which `ResourceNotFoundException` models
/// for exactly that ("The ID of the resource that was not found"), beside the kind in
/// `resourceType`.
///
/// This is not the sentence an operation whose OWN addressed resource is the agent
/// context answers with ([`crate::state::agent_context_not_found`]): that one reports
/// the agent context it was asked about, by ARN.
pub fn change_set_agent_context_not_found(identifier: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: AGENT_CONTEXT_DOES_NOT_EXIST.to_string(),
        resource_id: Some(identifier.to_string()),
        resource_type: Some(RESOURCE_TYPE_AGENT_CONTEXT.to_string()),
    }
}

/// The whole sentence [`change_set_agent_context_not_found`] states: the resource kind
/// the request reached through, spelled as the service names it, and the rule it broke.
/// It takes no variable part at all.
const AGENT_CONTEXT_DOES_NOT_EXIST: &str = "The specified agent context does not exist.";

/// The `accessControl` a change set written under `requested` carries.
///
/// `AccessControl.ACL_RESTRICTED` is "Some callers can't read the content", and one
/// of the restrictions it names is "the change set's `accessControlConfig`";
/// `NO_ACL` is "None of these restrictions applies". Whether the requested list
/// restricts anybody is read off the list the way `AccessControlConfig` resolves it:
/// "Deny wins: a reader matched by a DENY entry … is denied even when an ALLOW entry
/// also matches. Otherwise a reader matched by an ALLOW entry is allowed. Every
/// other reader is denied." So every reader is allowed only when the list allows
/// every reader (`*`) and denies none — and "an absent or empty `accessControlList`
/// lets nobody read them", which restricts every caller.
///
/// An absent `accessControlConfig` restricts nobody: "If you omit it, every reader
/// of the agent context can read a node that the change creates."
pub fn change_set_access_control(requested: Option<&AccessControlConfig>) -> String {
    let Some(config) = requested else {
        return ACCESS_CONTROL_NO_ACL.to_string();
    };
    let entries = config.access_control_list.as_deref().unwrap_or_default();
    let allows_every_reader = entries.iter().any(|entry| {
        entry.access == ACCESS_EFFECT_ALLOW && entry.principal_id == EVERY_READER_PRINCIPAL
    });
    let denies_anybody = entries
        .iter()
        .any(|entry| entry.access == ACCESS_EFFECT_DENY);
    if allows_every_reader && !denies_anybody {
        ACCESS_CONTROL_NO_ACL.to_string()
    } else {
        ACCESS_CONTROL_ACL_RESTRICTED.to_string()
    }
}

/// Why a requested `accessControlConfig` cannot be written with these operations,
/// or `None` when it can.
///
/// The member's own doc: "Who can read the nodes that this change set writes. AWS
/// Context refuses it on a change set that only deletes" — a change that writes no
/// node has nothing for the access control to apply to.
pub fn change_set_access_control_rejection(
    requested: Option<&AccessControlConfig>,
    operations: &[ChangeSetOperation],
) -> Option<ValidationException> {
    let only_deletes = operations
        .iter()
        .all(|operation| matches!(operation, ChangeSetOperation::Delete(_)));
    (requested.is_some() && only_deletes).then(|| {
        field_validation(
            "accessControlConfig",
            "accessControlConfig cannot be specified on a change set that only deletes.",
        )
    })
}

/// The modelled 402 for a `CreateChangeSet` that would grow one agent context's
/// change sets past the ceiling this emulator holds them at.
pub fn change_sets_quota_exceeded(agent_context_id: &str) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: format!(
            "This agent context already holds the maximum of \
             {MAX_CHANGE_SETS_PER_AGENT_CONTEXT} change sets."
        ),
        quota_code: Some(CHANGE_SETS_QUOTA_CODE.to_string()),
        service_code: Some(SERVICE_CODE.to_string()),
        resource_id: Some(agent_context_id.to_string()),
        resource_type: Some(RESOURCE_TYPE_AGENT_CONTEXT.to_string()),
    }
}
