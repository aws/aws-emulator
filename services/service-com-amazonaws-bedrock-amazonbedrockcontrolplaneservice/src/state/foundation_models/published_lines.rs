// SPDX-License-Identifier: CC0-1.0

//! Reading a published per-model capability table for a model the table does not NAME.
//!
//! A capability table of [`super`] is keyed by `modelId`, and a model the table names reports
//! what its own row states. The entries of one published LINE are not independent of each
//! other, though: Amazon Bedrock publishes a capability with the line a provider serves its
//! models under, so a later entry of a line the catalog already carries is published with what
//! that line publishes unless its own entry departs from it. Reading a table by exact id alone
//! therefore answers "published for no-one" for every entry of a line added after the table was
//! written — which is not a published "no", it is a gap in the reading.
//!
//! So each table is read per MODEL first and per LINE second, the way a generation ceiling and
//! a provider-specific field schema are already read per model and then per PROVIDER
//! ([`super::model_max_output_tokens`], [`super::model_additional_request_fields_schema`]) — a
//! line is narrower than a provider: it is this catalog's other entries of the same
//! `providerName` AND `modelFamily` published no later than the model itself
//! ([`line_entries`]), and the entry the table names most RECENTLY among them is the one the
//! line published by then, because a capability a line gains is published from the entry that
//! gained it onwards. A model whose line the table names nowhere publishes nothing of that
//! kind, and keeps reporting none.

use super::*;

/// The entries of `model`'s line this catalog publishes NO LATER than `model` itself — the
/// other models offered under the same `providerName` and the same `modelFamily` that launched
/// before it or beside it — in the catalog's own order.
///
/// Published no later because a capability a line gains is published from the entry that gained
/// it onwards and not backwards: an entry published BEFORE the one that states a capability
/// states what was published when IT was published, so it is not read off a successor.
fn line_entries(model: &FoundationModel) -> impl Iterator<Item = &'static FoundationModel> + '_ {
    FOUNDATION_MODELS.iter().filter(move |entry| {
        entry.model_id != model.model_id
            && entry.provider_name == model.provider_name
            && entry.model_family == model.model_family
            && entry.start_of_life_time <= model.start_of_life_time
    })
}

/// The same entries MOST RECENTLY PUBLISHED FIRST, for a reading that has to pick one of them.
///
/// The launch instant orders them because it is the order the provider published them in — RFC
/// 3339 instants in the one format this catalog writes sort lexicographically in time order
/// ([`start_of_life_time_is_one_canonical_instant`] holds the catalog to that format) — and the
/// sort is stable, so entries published at one instant keep the catalog's own `modelId` order;
/// the entries of one line published at one instant state one capability, which
/// [`one_published_line_states_one_capability`] holds.
fn line_entries_by_recency(model: &FoundationModel) -> Vec<&'static FoundationModel> {
    let mut entries: Vec<&'static FoundationModel> = line_entries(model).collect();
    entries.sort_by(|left, right| right.start_of_life_time.cmp(left.start_of_life_time));
    entries
}

/// What `rows` states for the entry of `model`'s line it names most recently, or `None` for a
/// line the table names nowhere.
pub(super) fn line_published_value<T: Copy>(
    rows: &[(&'static str, T)],
    model: &FoundationModel,
) -> Option<T> {
    line_entries_by_recency(model).into_iter().find_map(|entry| {
        rows.iter()
            .find(|(model_id, _)| *model_id == entry.model_id)
            .map(|(_, value)| *value)
    })
}

/// Whether `ids` names any entry of `model`'s line: whether the line publishes the capability
/// the table lists the models of at all.
///
/// A membership table answers one bit, so no order over the line is needed for it.
pub(super) fn line_publishes(ids: &[&str], model: &FoundationModel) -> bool {
    line_entries(model).any(|entry| ids.contains(&entry.model_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every published launch instant is written in the ONE canonical RFC 3339 form this
    /// module's ordering reads them in: a date, a `T`, a second-precision time and the `Z`
    /// offset. A second spelling of an offset or of the fractional second would order a line
    /// by string where the order has to be by time.
    #[test]
    fn start_of_life_time_is_one_canonical_instant() {
        let canonical = |instant: &str| {
            instant.len() == 20
                && instant.ends_with('Z')
                && instant.as_bytes()[4] == b'-'
                && instant.as_bytes()[7] == b'-'
                && instant.as_bytes()[10] == b'T'
                && instant.as_bytes()[13] == b':'
                && instant.as_bytes()[16] == b':'
                && instant
                    .as_bytes()
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| ![4, 7, 10, 13, 16, 19].contains(at))
                    .all(|(_, byte)| byte.is_ascii_digit())
        };
        for model in FOUNDATION_MODELS.iter().chain(PAST_END_OF_LIFE_MODELS) {
            assert!(
                canonical(model.start_of_life_time),
                "case {:?}: a launch instant is written as YYYY-MM-DDThh:mm:ssZ so one line \
                 orders by time, got {:?}",
                model.model_id,
                model.start_of_life_time
            );
        }
    }

    /// The entries of one line published at ONE instant state one capability, so which of them
    /// a reading picks cannot change the answer: the stable sort leaves them in the catalog's
    /// own order, and that order is only a tie-break.
    #[test]
    fn one_published_line_states_one_capability() {
        for model in FOUNDATION_MODELS {
            let together: Vec<&FoundationModel> = line_entries(model)
                .filter(|entry| entry.start_of_life_time == model.start_of_life_time)
                .collect();
            for entry in together {
                let stated = |rows: &[(&str, bool)], id: &str| {
                    rows.iter()
                        .find(|(model_id, _)| *model_id == id)
                        .map(|(_, value)| *value)
                };
                let mine = stated(REASONING_MODELS, model.model_id);
                let theirs = stated(REASONING_MODELS, entry.model_id);
                assert!(
                    mine.is_none() || theirs.is_none() || mine == theirs,
                    "case {:?} and {:?}: two entries of one line published at {:?} state two \
                     reasoning integrations ({mine:?} and {theirs:?}), so which one a later \
                     entry reads off would be arbitrary",
                    model.model_id,
                    entry.model_id,
                    model.start_of_life_time
                );
            }
        }
    }
}
