// SPDX-License-Identifier: CC0-1.0

//! The channel INSTANCES this registry has seen deleted, so an ARN minted for one of them
//! never resolves again.
//!
//! A `ChannelARN` names one resource INSTANCE: the control plane mints it with a creation
//! time of its own ([`super::ChannelArn`]'s trailing field), a delete retires that instance,
//! and a channel created afterwards under the same name is a DIFFERENT instance carrying a
//! different ARN. The registry itself resolves a request by the account and channel NAME the
//! ARN carries ([`super::ChannelKey`]), because a client that rebuilt an ARN — another
//! Region, the resource-type word, a placeholder creation time — still reaches the channel it
//! named. This module is what keeps that tolerance from reviving a DELETED instance: every
//! retirement is remembered here, and an ARN whose creation-time identity is a retired
//! instance's resolves to nothing, whatever the registry holds under that name now.
//!
//! So the three answers for one channel name stay distinct: the live instance's own ARN
//! resolves, an ARN carrying a creation time no instance of that name was ever minted with
//! resolves to the live instance, and the ARN of an instance that has been deleted does not
//! resolve at all.

use std::collections::{HashSet, VecDeque};

use super::{ChannelArn, ChannelKey};

/// How many retired channel instances this registry remembers at once.
///
/// Not an AWS quota — a chosen bound. Every delete adds a record, so a caller looping
/// create/delete would otherwise choose how much this process keeps. At the cap the
/// EARLIEST retirement is forgotten, which is the one a client is least likely to still be
/// holding an ARN for.
pub const MAX_RETIRED_INSTANCES: usize = 4096;

/// One channel instance that no longer exists: the account and channel name it was created
/// under, and the creation time its own ARN carried.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RetiredInstance {
    /// The registry key the instance was held under.
    pub channel: ChannelKey,
    /// The instance's creation-time id — the segment that tells two instances of one channel
    /// name apart.
    pub creation_id: String,
}

impl RetiredInstance {
    /// The instance the parsed `arn` names.
    #[must_use]
    pub fn of(arn: &ChannelArn) -> Self {
        Self {
            channel: arn.key(),
            creation_id: arn.creation_id.clone(),
        }
    }

    /// The instance a registry key and a creation-time id name.
    #[must_use]
    pub fn new(channel: ChannelKey, creation_id: String) -> Self {
        Self {
            channel,
            creation_id,
        }
    }
}

/// Every channel instance this registry has retired, oldest retirement first.
///
/// The set answers membership and the queue keeps the order the bound evicts in; both are
/// written only by this type's own methods, so they cannot drift apart.
#[derive(Debug, Default)]
pub struct RetiredInstances {
    held: HashSet<RetiredInstance>,
    order: VecDeque<RetiredInstance>,
}

impl RetiredInstances {
    /// Remember `instance` as deleted, dropping the earliest retirement the bound no longer
    /// leaves room for. Retiring one already remembered changes nothing.
    pub fn retire(&mut self, instance: RetiredInstance) {
        if !self.held.insert(instance.clone()) {
            return;
        }
        self.order.push_back(instance);
        while self.order.len() > MAX_RETIRED_INSTANCES {
            if let Some(evicted) = self.order.pop_front() {
                self.held.remove(&evicted);
            }
        }
    }

    /// Whether `instance` is one this registry saw deleted.
    #[must_use]
    pub fn holds(&self, instance: &RetiredInstance) -> bool {
        self.held.contains(instance)
    }

    /// Take `instance` back out, because the registry holds a live channel under exactly that
    /// identity again — the ARN a create just minted is never a retired one.
    pub fn revive(&mut self, instance: &RetiredInstance) {
        if self.held.remove(instance) {
            self.order.retain(|held| held != instance);
        }
    }

    /// How many retirements are remembered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// Whether nothing has been retired.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instance of `name` in the one account these cases use.
    fn instance(name: &str, creation_id: &str) -> RetiredInstance {
        RetiredInstance::new(
            ("123456789012".to_string(), name.to_string()),
            creation_id.to_string(),
        )
    }

    #[test]
    fn a_retired_instance_is_remembered_until_it_is_revived() {
        let mut retired = RetiredInstances::default();
        assert!(retired.is_empty(), "nothing is retired to begin with");

        // The rows span what identity generalises over: the channel name, and the creation
        // time two instances of one name carry.
        let rows = [
            ("a plain name", instance("demo-channel", "1700000001")),
            ("every character the name pattern admits", instance("a.b_c-D9", "42")),
            ("a one-character name", instance("a", "1")),
        ];
        for (case, retiring) in &rows {
            retired.retire(retiring.clone());
            assert!(
                retired.holds(retiring),
                "case {case:?}: expected the retired instance to be remembered, got {retired:?}"
            );
            // Another instance of the SAME name is a different instance.
            let sibling = RetiredInstance::new(retiring.channel.clone(), "999".to_string());
            assert!(
                !retired.holds(&sibling),
                "case {case:?}: only the retired creation time is retired, got {retired:?}"
            );
        }
        assert_eq!(
            retired.len(),
            rows.len(),
            "every row must be remembered once, got {retired:?}"
        );

        // Retiring one twice is one record, and reviving it takes it back out.
        let (case, first) = &rows[0];
        retired.retire(first.clone());
        assert_eq!(
            retired.len(),
            rows.len(),
            "case {case:?}: retiring one twice must not grow the record, got {retired:?}"
        );
        retired.revive(first);
        assert!(
            !retired.holds(first),
            "case {case:?}: a revived instance must not be retired, got {retired:?}"
        );
        assert_eq!(
            retired.len(),
            rows.len() - 1,
            "case {case:?}: reviving must drop exactly one record, got {retired:?}"
        );
    }

    #[test]
    fn the_record_is_bounded_at_its_cap_dropping_the_earliest_retirement() {
        let mut retired = RetiredInstances::default();
        let over_cap = MAX_RETIRED_INSTANCES + 8;
        for nth in 0..over_cap {
            retired.retire(instance("bounded", &nth.to_string()));
        }
        assert_eq!(
            retired.len(),
            MAX_RETIRED_INSTANCES,
            "the record must stay at its cap, got {}",
            retired.len()
        );
        for nth in 0..(over_cap - MAX_RETIRED_INSTANCES) {
            assert!(
                !retired.holds(&instance("bounded", &nth.to_string())),
                "case {nth}: the earliest retirements must be the ones dropped"
            );
        }
        for nth in (over_cap - MAX_RETIRED_INSTANCES)..over_cap {
            assert!(
                retired.holds(&instance("bounded", &nth.to_string())),
                "case {nth}: the latest retirements must be the ones kept"
            );
        }
    }
}
