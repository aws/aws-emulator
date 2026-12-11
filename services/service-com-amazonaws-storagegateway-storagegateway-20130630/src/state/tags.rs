// SPDX-License-Identifier: CC0-1.0

//! The tags a resource of this service carries, and which stored resource an ARN member
//! that accepts ANY taggable resource names.
//!
//! A tag is not a resource of its own: it lives on the record of the resource it was
//! created with, in the one map that resource lives in ([`super::Gateway::tags`],
//! [`super::FileShare::tags`], [`super::TapePool::tags`]). So a reading of a resource's
//! tags is a reading of that ONE record, and this module holds the one step that gets
//! there: the resource type spelled inside the ARN says which map to look in, exactly as
//! [`super::resource_arn`] reads it for a member that names a single type.
//!
//! The tag keys of one resource are unique — a tag is a key-value PAIR, so a key names at
//! most one value on a resource — which is what gives a reporting operation a stable total
//! order to page its answer by: the keys themselves.

use std::collections::BTreeMap;

use super::{
    after_marker, file_share_not_found, gateway_not_found, invalid_resource, names_resource,
    paginate, tape_pool_not_found, Page, FILE_SHARE_RESOURCE, GATEWAY_RESOURCE, TAPE_POOL_RESOURCE,
};
use crate::ops::types::{InvalidGatewayRequestException, Tag};

impl super::ComAmazonawsStoragegatewayStoragegateway20130630State {
    /// The tags the resource `resource_arn` names carries, or the refusal that ARN states.
    ///
    /// The resource type inside the ARN decides which stored resource it addresses, and
    /// the refusals are this service's two for an ARN member: a type this service stores
    /// but no record of — a resource that was deleted, or never created — is that kind's
    /// own `<Resource>NotFound`, while a value naming no resource this service holds tags
    /// on is a malformed parameter, told apart by `error.errorCode` (see
    /// [`super::resource_arn`]).
    pub fn tags_of(&self, resource_arn: &str) -> Result<&[Tag], InvalidGatewayRequestException> {
        if names_resource(resource_arn, GATEWAY_RESOURCE) {
            return self
                .gateways
                .get(resource_arn)
                .map(|gateway| gateway.tags.as_slice())
                .ok_or_else(gateway_not_found);
        }
        if names_resource(resource_arn, FILE_SHARE_RESOURCE) {
            return self
                .file_shares
                .get(resource_arn)
                .map(|share| share.tags.as_slice())
                .ok_or_else(file_share_not_found);
        }
        if names_resource(resource_arn, TAPE_POOL_RESOURCE) {
            return self
                .tape_pools
                .get(resource_arn)
                .map(|pool| pool.tags.as_slice())
                .ok_or_else(tape_pool_not_found);
        }
        Err(invalid_resource(resource_arn))
    }
}

/// The page of `tags` a request asked for: the tags after `marker`, at most `limit` of
/// them, and the marker a caller passes back while tags remain.
///
/// The page is cut out of the tags ORDERED BY KEY, the one total order a resource's tags
/// have (see the module docs), so a marker positions in it the same way whatever the
/// stored order is and a walk reaches every tag exactly once. `Marker` is modelled
/// `@length(min: 1, max: 2000)` and a `TagKey` `@length(min: 1, max: 128)`, so a key is a
/// marker this operation may answer with.
pub fn tag_page(tags: &[Tag], marker: Option<&str>, limit: Option<i32>) -> Page<Tag> {
    let ordered: BTreeMap<String, Tag> = tags
        .iter()
        .map(|tag| (tag.key.clone(), tag.clone()))
        .collect();
    paginate(
        after_marker(&ordered, marker).map(|(key, tag)| (key.clone(), tag.clone())),
        limit,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{tape_pool_arn, TapePool, MAX_PAGE_LIMIT};
    use std::time::SystemTime;

    /// A region and account the ARNs below are built for: neither takes part in the
    /// reading.
    const REGION: &str = "us-west-2";

    fn tag(key: &str, value: &str) -> Tag {
        Tag {
            key: key.to_string(),
            value: value.to_string(),
        }
    }

    /// Every tag key one page carries, in the order the page reports them.
    fn keys(page: &Page<Tag>) -> Vec<String> {
        page.items.iter().map(|tag| tag.key.clone()).collect()
    }

    /// Walk `tags` one `limit`-sized page at a time, as a paginating caller does, and
    /// answer every key reached in order.
    fn walked(tags: &[Tag], limit: Option<i32>) -> Vec<String> {
        let mut reached = Vec::new();
        let mut marker: Option<String> = None;
        loop {
            let page = tag_page(tags, marker.as_deref(), limit);
            reached.extend(keys(&page));
            match page.next_marker {
                Some(next) => marker = Some(next),
                None => return reached,
            }
            assert!(
                reached.len() <= tags.len(),
                "pagination did not terminate, walked {} of {} tags",
                reached.len(),
                tags.len()
            );
        }
    }

    /// RULE: a page carries at most `Limit` tags in key order, answers a marker exactly
    /// while tags remain, and a walk of the pages reaches every tag of the resource once.
    #[test]
    fn a_tag_page_is_bounded_and_a_walk_reaches_every_tag() {
        let tags = vec![
            tag("team", "backup"),
            tag("cost-center", "4711"),
            tag("env", "prod"),
            tag("owner", "storage"),
            tag("backup:window", "02:00"),
        ];
        // The tags as a caller paging them sees them: key order, each key once.
        let mut expected: Vec<String> = tags.iter().map(|tag| tag.key.clone()).collect();
        expected.sort();

        // One tag per page, several pages, exactly as many as there are, more than there
        // are, none asked for, and a limit above the page ceiling.
        for limit in [
            Some(1),
            Some(2),
            Some(3),
            Some(tags.len() as i32),
            Some(tags.len() as i32 + 1),
            None,
            Some(MAX_PAGE_LIMIT + 1),
        ] {
            let reached = walked(&tags, limit);
            assert_eq!(
                reached, expected,
                "case Limit={limit:?}: a walk must reach every tag once in key order, got \
                 {reached:?}"
            );
            let page = tag_page(&tags, None, limit);
            let size = limit
                .unwrap_or(MAX_PAGE_LIMIT)
                .clamp(1, MAX_PAGE_LIMIT) as usize;
            assert!(
                page.items.len() <= size,
                "case Limit={limit:?}: a page carries at most {size} tags, got {:?}",
                keys(&page)
            );
            assert_eq!(
                page.next_marker.is_some(),
                tags.len() > size,
                "case Limit={limit:?}: a marker is owed exactly while tags remain, got {:?}",
                page.next_marker
            );
        }

        // A resource carrying no tag is one empty page and no marker.
        let empty = tag_page(&[], None, None);
        assert!(
            empty.items.is_empty() && empty.next_marker.is_none(),
            "case no tag: expected an empty page and no marker, got {:?}",
            keys(&empty)
        );
    }

    /// RULE: the tags read are the ones stored on the record the ARN names, and an ARN
    /// naming no stored resource states a refusal rather than an empty answer.
    #[test]
    fn the_tags_read_are_the_ones_on_the_named_record() {
        let mut store =
            crate::state::ComAmazonawsStoragegatewayStoragegateway20130630State::default();
        let arn = tape_pool_arn(REGION, "pool-00001111");
        let tags = vec![tag("team", "backup"), tag("env", "prod")];
        store.tape_pools.insert(
            arn.clone(),
            TapePool {
                arn: arn.clone(),
                pool_id: "pool-00001111".to_string(),
                name: "archive".to_string(),
                storage_class: "GLACIER".to_string(),
                retention_lock_type: "NONE".to_string(),
                retention_lock_time_in_days: 0,
                tags: tags.clone(),
                status: "ACTIVE".to_string(),
                created_at: SystemTime::now(),
            },
        );

        let read = store.tags_of(&arn).expect("the stored pool answers its tags");
        assert_eq!(
            read.iter().map(|tag| tag.key.clone()).collect::<Vec<_>>(),
            tags.iter().map(|tag| tag.key.clone()).collect::<Vec<_>>(),
            "case a stored pool: expected the tags the record carries, got {read:?}"
        );

        let missing = tape_pool_arn(REGION, "pool-0000FFFF");
        let refusal = store
            .tags_of(&missing)
            .expect_err("an ARN naming no stored pool is refused");
        assert_eq!(
            refusal
                .error
                .as_ref()
                .and_then(|error| error.error_code.clone())
                .as_deref(),
            Some(crate::state::ERROR_CODE_POOL_NOT_FOUND),
            "case a pool nothing created: expected the pool kind's not-found code, got \
             {refusal:?}"
        );
    }
}
