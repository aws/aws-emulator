// SPDX-License-Identifier: CC0-1.0

//! What the SOURCE of a migration HOLDS: the Data Catalog table the migration
//! reads, and the objects that stand under that table's own location in the
//! object store.
//!
//! A migration reports statistics about its source — "the number of source
//! objects that the migration found under the source table's location"
//! (`PlanningStats$objectsScanned`), the objects its plan covers
//! (`PlanningStats$objectsPlanned`) and what became of them
//! (`MigrationStats`) — so those counts have to be COUNTED at the source.
//! Neither half of the source belongs to this service: the table is a record of
//! the Amazon Web Services Glue Data Catalog and the objects are Amazon S3's, so
//! both are ASKED FOR over the framework's in-process callback
//! ([`::smithy_server_runtime::OperationContext::callback`]) and this crate keeps
//! no copy of either that could drift. A migration therefore reports what the
//! account really holds, and a source neither service answers for is reported as
//! no counts at all rather than as counts nothing scanned.
//!
//! Nothing here opens a socket or leaves the host: the callback dispatches every
//! request back into this same emulator, the only values that reach a request are
//! the source the caller named and the emulator's own credential — which the
//! shared signer ([`::service_common::in_process_sigv4`]) puts in the
//! `Authorization` header and nowhere else — and nothing is written anywhere,
//! since a scan is a READ of two other services.
//!
//! Every walk is BOUNDED ([`MAX_SOURCE_OBJECTS`], [`MAX_CATALOG_ANSWER_BYTES`]):
//! a source holding more objects than one scan walks is counted as far as the
//! scan reached, so no caller can make one migration read without end.

use std::collections::BTreeSet;

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::serde_json::Value;
use ::smithy_server_runtime::OperationContext;

use super::{GlueTableSourceRecord, MigrationSource};

/// How many keys one listing page of a source scan asks for: `ListObjectsV2`
/// "returns up to 1,000 of the objects in a bucket with each request", so this is
/// the largest page and therefore the fewest pages a scan has to walk.
const SOURCE_LISTING_PAGE_SIZE: i32 = 1_000;

/// The most listing pages one scan of a source walks.
const MAX_SOURCE_LISTING_PAGES: usize = 10;

/// The most objects one scan of a source counts: [`MAX_SOURCE_LISTING_PAGES`]
/// pages of [`SOURCE_LISTING_PAGE_SIZE`] keys.
///
/// An EMULATOR ceiling, not an AWS quota: a scan walks a listing whose length the
/// account chooses, so the walk needs a declared end. A source holding more than
/// this is counted as far as the scan reached.
pub const MAX_SOURCE_OBJECTS: usize = 10_000;

/// How much of the Data Catalog's answer about one table a scan reads.
///
/// An EMULATOR ceiling, for the same reason: the two members read out of that
/// answer are a location and a list of partition keys, so the bytes a read of it
/// costs are fixed here rather than by whatever the catalog answers.
const MAX_CATALOG_ANSWER_BYTES: usize = 256 * 1024;

/// The signing name the Data Catalog serves under, which is also its endpoint
/// prefix (`smithy_query(query="service_info")` of the Glue model:
/// `endpointPrefix` and `sigv4Name` are both `glue`).
const CATALOG_SIGNING_NAME: &str = "glue";

/// The operation the source table is read with, as the `awsJson1_1` protocol
/// addresses one: the service shape's name and the operation's
/// (`AWSGlue`/`GetTable` in that same model).
const CATALOG_GET_TABLE_TARGET: &str = "AWSGlue.GetTable";

/// What one scan of a migration's source found there.
///
/// The counts a migration reports are these: the objects found under the source
/// table's location, the ones the plan covers, and the partitions those stand
/// under.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceObjects {
    /// "The number of source objects that the migration found under the source
    /// table's location, whether or not it migrates them"
    /// (`PlanningStats$objectsScanned`).
    pub scanned: u64,
    /// The objects of those the migration MIGRATES: "the source objects in the
    /// Amazon Web Services Glue table's partitions, or under the table's location
    /// if the table isn't partitioned" (`PlanningStats$objectsPlanned`).
    pub planned: u64,
    /// "The number of partitions in the destination table after this migration,
    /// or 0 if the source table isn't partitioned"
    /// (`PlanningStats$partitionCount`) — the distinct partitions the planned
    /// objects stand under.
    pub partitions: u64,
}

/// The table a migration reads from, as far as a scan of it needs: where its data
/// stands, and how many partition keys it is partitioned by.
#[derive(Debug, Clone)]
struct SourceTable {
    /// `StorageDescriptor$Location` — "the physical location of the table".
    location: String,
    /// How many partition keys the table declares (`Table$PartitionKeys`), which
    /// is the depth its data stands at under that location.
    partition_keys: usize,
}

/// What the source `source` holds, as a scan of it counts: `None` when the source
/// could not be READ at all — no table is held under the name the migration
/// names, the table names no Amazon S3 location, or the object store did not
/// answer the listing — which establishes no count rather than a count of zero.
///
/// Call it with NO guard on this service's store held: it awaits two other
/// services.
pub async fn scanned_source_objects(
    ctx: &OperationContext<'_>,
    region: &str,
    source: &MigrationSource,
) -> Option<SourceObjects> {
    // The Region both calls are addressed in ends up in the AUTHORITY of the
    // in-process endpoint, which is the one place a Region is not just data, so
    // it is held to the Region-label grammar first: a value that is no Region
    // label addresses nothing, and the scan establishes no counts rather than
    // reaching an address read off a request.
    let region = ::service_common::arn::region_label(region)?;
    let table = match source {
        MigrationSource::GlueTable(named) => catalog_source_table(ctx, region, named).await?,
    };
    let (bucket, prefix) = ::service_common::s3_uri::bucket_and_prefix(&table.location)?;
    counted_objects(ctx, region, &bucket, &prefix, table.partition_keys).await
}

/// The source table the Data Catalog holds under the catalog, database and table
/// the migration names, or `None` when it holds none, answers no location for it,
/// or could not be asked at all.
async fn catalog_source_table(
    ctx: &OperationContext<'_>,
    region: &str,
    source: &GlueTableSourceRecord,
) -> Option<SourceTable> {
    let payload = ::serde_json::json!({
        "CatalogId": source.catalog_id,
        "DatabaseName": source.database_name,
        "Name": source.table_name,
    })
    .to_string()
    .into_bytes();
    let host = format!("{CATALOG_SIGNING_NAME}.{region}.amazonaws.com");
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        // The media type the catalog's own protocol trait implies, read from the
        // workspace's one statement of it
        // (`::service_common::response_media_type`).
        .header(
            "content-type",
            ::service_common::response_media_type::AWS_JSON_1_1,
        )
        .header("x-amz-target", CATALOG_GET_TABLE_TARGET)
        .body(payload)
        .ok()?;
    // The emulator verifies every request signature, so this read carries one
    // too: the credential the framework hands this handler, signed through the
    // tree's one in-process signer under the name the catalog authenticates.
    ::service_common::in_process_sigv4::sign_in_process_request(
        &mut request,
        CATALOG_SIGNING_NAME,
        region,
        ctx,
    )
    .await
    .ok()?;
    let (parts, body) = request.into_parts();
    let request = ::aws_smithy_runtime_api::http::Request::try_from(::http::Request::from_parts(
        parts,
        ::aws_smithy_types::body::SdkBody::from(::bytes::Bytes::from(body)),
    ))
    .ok()?;
    let connector = ctx.callback().http_connector();
    let answered = HttpConnector::call(&connector, request).await.ok()?;
    if !(200..300).contains(&answered.status().as_u16()) {
        return None;
    }
    // Only the prefix one answer may occupy is read: everything past the cap is
    // dropped, which leaves a long answer one this reader cannot read rather than
    // an allocation the answer chose the size of.
    let payload: Vec<u8> = answered
        .body()
        .bytes()
        .unwrap_or_default()
        .iter()
        .take(MAX_CATALOG_ANSWER_BYTES)
        .copied()
        .collect();
    let document: Value = ::serde_json::from_slice(&payload).ok()?;
    let table = document.get("Table")?;
    let location = table
        .get("StorageDescriptor")?
        .get("Location")?
        .as_str()?
        .trim()
        .to_string();
    let partition_keys = table
        .get("PartitionKeys")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    (!location.is_empty()).then_some(SourceTable {
        location,
        partition_keys,
    })
}

/// The objects the bucket `bucket` holds under the table location `prefix`,
/// counted as the statistics of a migration report them, or `None` when the
/// object store did not answer the listing.
async fn counted_objects(
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
    prefix: &str,
    partition_keys: usize,
) -> Option<SourceObjects> {
    // A table's location names a PLACE, so what stands UNDER it are the keys
    // below that path — the path followed by the layout's own separator, however
    // the catalog entry spelled the location.
    let under = match prefix {
        "" => String::new(),
        path if path.ends_with('/') => path.to_string(),
        path => format!("{path}/"),
    };
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    let mut counted = SourceObjects::default();
    let mut partitions: BTreeSet<String> = BTreeSet::new();
    let mut continuation: Option<String> = None;
    // BOUNDED: at most [`MAX_SOURCE_OBJECTS`] keys are walked, whatever the
    // listing still holds after them.
    for _ in 0..MAX_SOURCE_LISTING_PAGES {
        let page = client
            .list_objects_v2()
            .bucket(bucket)
            .prefix(&under)
            .max_keys(SOURCE_LISTING_PAGE_SIZE)
            .set_continuation_token(continuation.clone())
            .send()
            .await
            .ok()?;
        for object in page.contents() {
            let Some(key) = object.key() else { continue };
            // A key ending in the layout's own separator is a prefix marker a
            // console write leaves behind rather than a source object.
            if key.ends_with('/') {
                continue;
            }
            counted.scanned = counted.scanned.saturating_add(1);
            // What the migration MIGRATES, of what it found: an object Hive and
            // every engine over it leave out of a table's data is no part of the
            // plan (`::service_common::catalog_table_rows::is_hidden_key`), and
            // neither is one standing outside the partitions a partitioned
            // table's data stands in.
            if ::service_common::catalog_table_rows::is_hidden_key(key) {
                continue;
            }
            let Some(relative) = key.strip_prefix(under.as_str()) else {
                continue;
            };
            let Some(partition) = partition_of(relative, partition_keys) else {
                continue;
            };
            counted.planned = counted.planned.saturating_add(1);
            if !partition.is_empty() {
                partitions.insert(partition);
            }
        }
        match page.next_continuation_token() {
            Some(token) => continuation = Some(token.to_string()),
            None => break,
        }
    }
    counted.partitions = u64::try_from(partitions.len()).unwrap_or(u64::MAX);
    Some(counted)
}

/// The partition the object at the relative path `relative` stands in, or `None`
/// when it stands in no partition of a table that declares `partition_keys` of
/// them.
///
/// "For a start, these are the source objects in the Amazon Web Services Glue
/// table's partitions, or under the table's location if the table isn't
/// partitioned" (`PlanningStats$objectsPlanned`): a table that declares no
/// partition keys holds every object under its location — one partition that is
/// no partition, the empty path — while a partitioned table holds the objects
/// standing under one directory per partition key, each named `<key>=<value>` as
/// the Hive layout writes it.
fn partition_of(relative: &str, partition_keys: usize) -> Option<String> {
    if partition_keys == 0 {
        return Some(String::new());
    }
    let mut folders: Vec<&str> = relative.split('/').collect();
    // The last segment is the object's own name, not a directory.
    folders.pop()?;
    let named: Vec<&str> = folders.into_iter().take(partition_keys).collect();
    if named.len() < partition_keys || !named.iter().all(|folder| folder.contains('=')) {
        return None;
    }
    Some(named.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an object of a table's data stands under one directory per partition
    /// key the table declares, each spelled `<key>=<value>`; a table that
    /// declares none holds every object under its location, and an object
    /// standing outside those directories is part of no partition of the table.
    #[test]
    fn an_objects_partition_is_the_hive_directories_it_stands_under() {
        /// (case, the path under the location, how many partition keys the table
        /// declares, the partition it stands in)
        type Row<'a> = (&'a str, &'a str, usize, Option<&'a str>);
        let rows: &[Row<'_>] = &[
            (
                "an object directly under the location of an unpartitioned table",
                "part-00000.parquet",
                0,
                Some(""),
            ),
            (
                "an object in a sub-prefix of an unpartitioned table's location",
                "nested/part-00000.parquet",
                0,
                Some(""),
            ),
            (
                "an object under the one partition directory its table declares",
                "dt=2026-01-01/part-00000.parquet",
                1,
                Some("dt=2026-01-01"),
            ),
            (
                "an object under both partition directories its table declares",
                "dt=2026-01-01/region=eu-west-1/part-00000.parquet",
                2,
                Some("dt=2026-01-01/region=eu-west-1"),
            ),
            (
                "an object deeper than the partitions its table declares, which \
                 stands in the partition its first directories name",
                "dt=2026-01-01/nested/part-00000.parquet",
                1,
                Some("dt=2026-01-01"),
            ),
            (
                "an object directly under the location of a partitioned table",
                "part-00000.parquet",
                1,
                None,
            ),
            (
                "an object under a directory that names no partition key",
                "daily/part-00000.parquet",
                1,
                None,
            ),
            (
                "an object one directory short of the partitions its table \
                 declares",
                "dt=2026-01-01/part-00000.parquet",
                2,
                None,
            ),
        ];
        for (case, relative, partition_keys, expected) in rows {
            let actual = partition_of(relative, *partition_keys);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected the partition {expected:?}, got {actual:?}"
            );
        }
    }
}
