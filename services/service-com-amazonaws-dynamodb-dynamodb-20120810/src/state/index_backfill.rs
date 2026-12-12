// SPDX-License-Identifier: CC0-1.0

//! Whether an index is BACKFILLING the items its table already held when the index was
//! added, and when the clock owes that work its completion.
//!
//! "Backfilling is the process of reading items from the table and determining whether
//! they can be added to the index. ... After all items have been processed, the
//! backfilling operation is complete and `Backfilling` is false", and "For indexes that
//! were created during a `CreateTable` operation, the `Backfilling` attribute does not
//! appear in the `DescribeTable` output" (the `GlobalSecondaryIndexDescription$Backfilling`
//! doc). A vector index reports the same member for the same reason — "Specifies whether
//! the index is currently backfilling. During backfill, `SearchVectors` operations might
//! return incomplete results" (`VectorIndexDescription$Backfilling`) — so the three states
//! an index's `Backfilling` can be in are stated ONCE here and every index kind that
//! reports the member projects it from this.
//!
//! The three states are: an index defined WITH its table, which reports no member at all
//! because there was no table data to read when it was defined; an index ADDED to a table
//! that already held items, which is backfilling until those items have been processed;
//! and an index added to a table holding none, which has nothing to read and so is never
//! backfilling. `super` re-exports this module, so every caller still names it
//! `crate::state::…`.
//!
//! The same instants are what an index's BUILD is made of, so they live here too: an index
//! ADDED to a table has its resources allocated while the table's own update settles and
//! reads the table from there, so it is `ACTIVE` one backfill span after that update
//! ([`IndexBackfill::settled_at`]) — which is why an index added to a table is still being
//! built once the table reports itself settled, whatever it was given to read.

use ::std::time::{Duration, SystemTime};

use super::STATUS_TRANSITION;

/// How long an index ADDED to a table that already exists keeps BUILDING after the table's
/// own update has settled.
///
/// WHY THIS SPAN. AWS publishes no duration for an index build — it takes as long as the
/// data takes — so what is modelled is the ORDER a client observes: the table returns to
/// `ACTIVE` while the index it was given keeps building ("After the index begins
/// backfilling, you can use UpdateTable to perform other operations" — the `UpdateTable`
/// doc, a phase that exists only because the index outlasts the table's own update), and the
/// per-table limit on how many of a table's indexes may be built at once stays in force for
/// that whole span. A client meets that phase only AFTER its own wait for the table, which
/// costs it a poll interval of its own, so the span is generous rather than tight: twice the
/// span the table's own update takes. Nothing sleeps for it — the instant is stored and
/// materialised when a later request reads it.
pub const INDEX_BACKFILL_SPAN: Duration =
    Duration::from_secs(STATUS_TRANSITION.as_secs().saturating_mul(2));

/// The backfill one stored index has to do, as its description's `Backfilling` reports it.
///
/// Carried by every index kind whose description has that member, so the member's three
/// states ([`IndexBackfill::backfilling`]) are decided by one rule wherever an index is
/// described.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndexBackfill {
    /// Defined WITH the table: there were no items to read, and the member "does not
    /// appear in the DescribeTable output" at all.
    #[default]
    WithTable,
    /// ADDED to a table that already existed, with the instant the clock owes the reading
    /// of the items it already held. An index added to a table holding none has that
    /// instant already behind it, because there was nothing to read — which says nothing
    /// about when its BUILD ends ([`IndexBackfill::settled_at`]).
    Added {
        /// When every item the table already held has been processed, after which
        /// "the backfilling operation is complete and `Backfilling` is false".
        complete_at: SystemTime,
    },
}

impl IndexBackfill {
    /// The build an index ADDED to a table at `now` has ahead of it, where `span` is the
    /// span the table's own update takes and `holds_items` says whether the table already
    /// held items for the new index to read.
    ///
    /// Reading those items runs from the instant the table's own update settles and takes
    /// [`INDEX_BACKFILL_SPAN`], so an index added to a table that already holds items is
    /// still being built when the table reports itself settled, exactly as a client that
    /// waits for the TABLE and then looks at the index sees. An index added to a table
    /// holding none has nothing to read, so it reports no backfill at all — its build still
    /// outlasts the table's own update, because allocating an index's resources and building
    /// it is work on the index rather than on the table ([`Self::settled_at`]).
    pub fn added(holds_items: bool, now: SystemTime, span: Duration) -> Self {
        Self::Added {
            complete_at: if holds_items {
                now + span + INDEX_BACKFILL_SPAN
            } else {
                now
            },
        }
    }

    /// What an index's description reports as `Backfilling` at `now`: nothing for an index
    /// defined with its table, nothing once the items the table already held have been
    /// read, and `true` while they are still being processed.
    ///
    /// "After all items have been processed, the backfilling operation is complete and
    /// `Backfilling` is false" (the `Backfilling` doc), which the service reports by
    /// dropping the member: a settled index describes no backfill, exactly as an index
    /// defined with its table does.
    pub fn backfilling(&self, now: SystemTime) -> Option<bool> {
        match self {
            Self::WithTable => None,
            Self::Added { complete_at } => (now < *complete_at).then_some(true),
        }
    }

    /// When the clock owes this index its BUILD, which is when it becomes `ACTIVE`, where
    /// `with_table` is the instant the table's own update settles.
    ///
    /// An index ADDED to a table that already exists is built one [`INDEX_BACKFILL_SPAN`]
    /// after that update, whatever it was given to read: its resources are allocated while
    /// the table's update settles and it is built from there, so it keeps building once the
    /// table reports itself `ACTIVE` — which is the phase the operation's own doc names
    /// ("After the index begins backfilling, you can use UpdateTable to perform other
    /// operations") and the phase the per-table limit on simultaneous index builds is still
    /// in force in. How many items it has to read decides what its description reports as
    /// `Backfilling` ([`Self::backfilling`]) and not when the build ends, so an index added
    /// to an empty table is no more instant than one added to a full one. An index defined
    /// WITH its table settles with the table, because it was built as the table was created.
    pub fn settled_at(&self, with_table: SystemTime) -> SystemTime {
        match self {
            Self::WithTable => with_table,
            Self::Added { complete_at } => (with_table + INDEX_BACKFILL_SPAN).max(*complete_at),
        }
    }

    /// When this index's resource-ALLOCATION phase ends and its BACKFILLING phase begins,
    /// where `built_at` is the instant the index becomes `ACTIVE` ([`Self::settled_at`]).
    ///
    /// An index's build runs through two phases a caller can act differently in: its resources
    /// are allocated while the table's own update settles, and the items the table already held
    /// are read from there ([`INDEX_BACKFILL_SPAN`]). So an index ADDED to a table is allocating
    /// until one backfill span before it is built, and one defined WITH its table never reaches a
    /// backfilling phase at all: there was nothing for it to read, so its whole `CREATING` span
    /// is the allocation of its resources.
    pub fn backfill_starts_at(&self, built_at: SystemTime) -> SystemTime {
        match self {
            Self::WithTable => built_at,
            Self::Added { .. } => built_at
                .checked_sub(INDEX_BACKFILL_SPAN)
                .unwrap_or(built_at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One instant to count the schedule from, so every assertion below is about the stored
    /// instants rather than about how fast the host runs: nothing here reads a clock.
    const CALL: SystemTime = SystemTime::UNIX_EPOCH;

    #[test]
    fn an_added_index_is_still_building_when_the_tables_own_update_settles() {
        // The table's own update settles one transition span after the call that started it,
        // which is the instant a client's waiter for the TABLE returns on.
        let with_table = CALL + STATUS_TRANSITION;
        // Rows differ along what the rule generalises over: whether the table already held
        // items for the added index to read. Neither index is built with the table's update,
        // because building an index is work on the index.
        for (case, holds_items) in [
            ("an index added to a table that already holds items", true),
            ("an index added to a table holding no items at all", false),
        ] {
            let backfill = IndexBackfill::added(holds_items, CALL, STATUS_TRANSITION);
            let built_at = backfill.settled_at(with_table);
            assert_eq!(
                built_at,
                with_table + INDEX_BACKFILL_SPAN,
                "case {case:?}: the build must end one backfill span after the table's own \
                 update, got {built_at:?}"
            );
            assert!(
                built_at > with_table,
                "case {case:?}: the index must still be building when the table reports itself \
                 settled, got {built_at:?} against {with_table:?}"
            );
            // And what the description reports as `Backfilling` over that build is what the
            // table held: items to read, or nothing to read and so no member at all.
            assert_eq!(
                backfill.backfilling(with_table),
                holds_items.then_some(true),
                "case {case:?}: the backfill reported while the index builds must follow what \
                 the table held, got {:?}",
                backfill.backfilling(with_table)
            );
            assert_eq!(
                backfill.backfilling(built_at),
                None,
                "case {case:?}: a built index describes no backfill, got {:?}",
                backfill.backfilling(built_at)
            );
        }
    }

    #[test]
    fn an_index_defined_with_its_table_is_built_with_the_table() {
        let with_table = CALL + STATUS_TRANSITION;
        let backfill = IndexBackfill::WithTable;
        assert_eq!(
            backfill.settled_at(with_table),
            with_table,
            "an index defined with its table is built as the table is created, got {:?}",
            backfill.settled_at(with_table)
        );
        assert_eq!(
            backfill.backfilling(CALL),
            None,
            "an index defined with its table reports no Backfilling member, got {:?}",
            backfill.backfilling(CALL)
        );
    }
}
