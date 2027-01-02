// SPDX-License-Identifier: CC0-1.0

//! The datashares this account's clusters' DATABASES hold, which only SQL
//! creates.
//!
//! A datashare is created on the PRODUCER's database — `CREATE DATASHARE`,
//! `ALTER DATASHARE … ADD`, `GRANT USAGE ON DATASHARE … TO` — and Amazon
//! Redshift publishes no API of this control plane that mints one: this service
//! only authorizes, associates and reports the shares a producer's database
//! already holds (`smithy_query(query="doc", operation="AuthorizeDataShare")` —
//! "authorizes the sharing of a datashare with one or more consumer accounts",
//! `smithy_query(query="doc", operation="DescribeDataShares")` — "shows the
//! status of all datashares of the account").
//!
//! Those databases live in the in-process SQL engine the Redshift Data API owns,
//! keyed by the warehouse a statement named, so the shares are read through that
//! crate's own seam ([`::service_com_amazonaws_redshiftdata_redshiftdata::state::data_shares`])
//! and MATERIALISED here as records of this store — the collection every
//! datashare read reports from and every datashare write acts on
//! ([`StoredDataShare`]). Materialising is what makes a producer's share one
//! resource rather than two: the authorization this control plane records lives
//! on the same record the producer's grant created, so a read after an
//! `AuthorizeDataShare` reports that authorization and not a share freshly
//! derived from SQL.
//!
//! WHICH shares are datashares of the account: the ones a producer's database
//! has SHARED. `AuthorizeDataShare` "authorizes the sharing of a datashare with
//! one or more consumer accounts or managing entities" and
//! `DescribeDataShares` shows "the status of all datashares of the account", so
//! what this control plane holds a record of is a share of the account WITH
//! somebody — a consumer the producer's database granted the usage to
//! (`GRANT USAGE ON DATASHARE … TO`), or the managing entity the share was
//! created under (`CREATE DATASHARE … MANAGEDBY`, reported as
//! `DataShare$ManagedBy`), which is a data consumer of the share from the moment
//! it was created and so carries an association of its own, pending the
//! producer's authorization. A share the producer has shared with nobody is an
//! object of its database and nothing more: this control plane neither reports
//! it nor resolves its ARN, and a consumer it was never shared with is no
//! consumer the producer can authorize ([`ProducerGrants`]).
//!
//! Nothing is assumed from silence: a warehouse the Data API cannot answer for
//! leaves this store's records exactly as they stand, and only a warehouse it
//! CAN answer for answers for all of them — which is what makes a `DROP
//! DATASHARE` or a revoked grant take the share away here too.

use super::*;

/// One datashare of a producer's database, as the crate that owns the engine
/// those databases live in reports it.
type ProducerDataShare =
    ::service_com_amazonaws_redshiftdata_redshiftdata::state::data_shares::ProducerDataShare;

/// One consumer a producer's database granted the usage of a datashare to, as
/// that same crate reports it.
type GrantedConsumer =
    ::service_com_amazonaws_redshiftdata_redshiftdata::state::data_shares::GrantedConsumer;

/// The consumer one SQL grant named, as THIS control plane names that consumer.
///
/// `DataShareAssociation$ConsumerIdentifier` is "the name of the consumer
/// accounts that have an association with a producer datashare", and the name a
/// consumer carries there follows how it reaches the share: an account that
/// reaches it through its Glue Data Catalog — the `VIA DATA CATALOG` form of the
/// grant — is named by that catalog
/// ([`namespace_data_shares::data_catalog_consumer`], the same name the datashare
/// a namespace REGISTRATION creates names its catalog consumer by), and an
/// account or namespace that reaches it directly is named by the identifier the
/// grant wrote. So the two forms of one account are two consumers of the share,
/// each with an association of its own.
#[must_use]
fn consumer_identifier(granted: &GrantedConsumer) -> String {
    if granted.via_data_catalog {
        data_catalog_consumer(&granted.identifier)
    } else {
        granted.identifier.clone()
    }
}

/// One data consumer a producer's database has SHARED a datashare with, as this
/// control plane reports that sharing.
///
/// The two things that share a datashare with somebody are a `GRANT USAGE ON
/// DATASHARE … TO` on the producer's database and the managing entity a `CREATE
/// DATASHARE … MANAGEDBY` created the share under; each is one consumer of the
/// share, with an association of its own.
struct SharedWith {
    /// The consumer as `DataShareAssociation$ConsumerIdentifier` names it.
    identifier: String,
    /// The `DataShareAssociation$Status` the sharing itself leaves the
    /// association in, before any write of this control plane moves it.
    status: &'static str,
    /// When the sharing was made, which is what the association was created at.
    since: SystemTime,
}

/// The managing entity `managed_by` names, under the name THIS control plane
/// knows that entity by — and `None` for a share created under no managing
/// entity at all.
///
/// `AuthorizeDataShareMessage$ConsumerIdentifier` is "an Amazon Web Services
/// account ID or a keyword, such as ADX"
/// ([`CONSUMER_IDENTIFIER_KEYWORDS`]), and a managing entity is named by that
/// keyword: `MANAGEDBY` writes it as a word of the producer's SQL, whose case is
/// the writer's, so it is matched without regard to case and reported under the
/// keyword's own spelling. An entity that is no consumer keyword of this control
/// plane names no consumer, so it shares the datashare with nobody.
#[must_use]
fn managing_entity(managed_by: Option<&str>) -> Option<&'static str> {
    let named = managed_by?;
    CONSUMER_IDENTIFIER_KEYWORDS
        .into_iter()
        .find(|keyword| keyword.eq_ignore_ascii_case(named))
}

/// Who the producer's database has shared the datashare `share` with, in the
/// order the sharings were made: its managing entity first, because a share is
/// created under one, then the consumers its usage was granted to.
///
/// An EMPTY list is a share the producer has shared with nobody, which is no
/// datashare of the account.
#[must_use]
fn shared_with(share: &ProducerDataShare) -> Vec<SharedWith> {
    let mut consumers = Vec::with_capacity(share.consumers.len() + 1);
    if let Some(entity) = managing_entity(share.managed_by.as_deref()) {
        consumers.push(SharedWith {
            identifier: entity.to_string(),
            // The managing entity is a data consumer outside the producer's own
            // account, so the producer still has to authorize the sharing
            // (`AuthorizeDataShare`) — exactly as for a grant to another
            // account — and the association waits for that authorization.
            status: DATA_SHARE_PENDING_AUTHORIZATION,
            // The share was created under that entity, so the association is as
            // old as the share.
            since: share.created_at,
        });
    }
    for consumer in &share.consumers {
        // The status the grant leaves the association in. A grant to a NAMESPACE
        // shares the datashare inside the producer's own account, where there is
        // no authorization step at all — the consumer namespace can use the
        // share as soon as its usage is granted — so that association is in
        // force; a grant to an ACCOUNT is the cross-account form, which the
        // producer still has to authorize. Each is dated the instant the grant
        // was made.
        consumers.push(SharedWith {
            // The consumer the grant named, under the name this control plane
            // knows that consumer by ([`consumer_identifier`]).
            identifier: consumer_identifier(consumer),
            status: if consumer.namespace {
                DATA_SHARE_ACTIVE
            } else {
                DATA_SHARE_PENDING_AUTHORIZATION
            },
            since: consumer.granted_at,
        });
    }
    consumers
}

/// `DataShare$DataShareType` of a datashare created on a producer's database.
///
/// Source: `smithy_query(query="shape", shape="DataShareType")`, whose enum
/// carries exactly one value ([`crate::ops::types::DATA_SHARE_TYPE_VALUES`]) —
/// the kind of share a datashare of this API is. What a share created on a
/// database does NOT carry is anything the SERVICE assigned: no identifier of its
/// own and no internal type (see
/// [`super::namespace_data_shares::REGISTRATION_DATA_SHARE_INTERNAL_TYPE`],
/// which is the service's own kind).
const PRODUCER_DATA_SHARE_TYPE: &str = DATA_SHARE_TYPE_INTERNAL;

/// Which consumers the producer databases of this account have SHARED each of
/// their datashares with.
///
/// What the SQL `GRANT USAGE ON DATASHARE … TO` and the `MANAGEDBY` of the
/// `CREATE DATASHARE` decided, carried back to the operation that needs it:
/// `AuthorizeDataShare` authorizes "the sharing of a datashare with one or more
/// consumer accounts or managing entities", and the sharing a producer can
/// authorize is the sharing its own database made ([`shared_with`]).
#[derive(Debug, Default)]
pub struct ProducerGrants {
    /// The consumers each datashare is shared with, by the share's ARN —
    /// one entry per share a producer database answers for, and none for any
    /// other datashare of this store.
    granted: Vec<(String, Vec<String>)>,
}

impl ProducerGrants {
    /// Whether the producer of the datashare `data_share_arn` has shared it with
    /// `consumer`.
    ///
    /// `true` for a datashare no producer database answers for — a share this
    /// control plane minted itself, or one in an emulator with no Data API —
    /// because nothing here knows of a sharing to hold such a share to, and
    /// nothing is assumed from silence.
    ///
    /// A sharing names a consumer as THIS control plane names one
    /// ([`consumer_identifier`], [`managing_entity`]), and the control plane may
    /// name the same consumer by the ARN of its namespace instead, so an ARN that
    /// names the shared-with namespace or its account names that consumer
    /// ([`association_names_consumer`], the one rule this service resolves a
    /// consumer name against a namespace ARN by).
    #[must_use]
    pub fn allows_consumer(&self, data_share_arn: &str, consumer: &str) -> bool {
        let Some((_arn, consumers)) = self
            .granted
            .iter()
            .find(|(arn, _consumers)| arn == data_share_arn)
        else {
            return true;
        };
        consumers.iter().any(|granted| {
            consumer.eq_ignore_ascii_case(granted) || association_names_consumer(granted, consumer)
        })
    }
}

/// Materialise the datashares the producer databases of this account's clusters
/// have SHARED into this store, so a datashare write acts on ONE record per
/// share, and report which consumers those producers shared each share with.
///
/// Called by each datashare WRITE before it resolves the ARN it acts on, which is
/// where the share a `CREATE DATASHARE` created becomes a record this control
/// plane can change: the write then records its association on the same record
/// the producer's grant created, which is what makes a later read report that
/// authorization. It carries no decision of its own — a share the producer holds
/// is a share of this account, one it has dropped is not — so calling it twice
/// leaves the same records, and the authorizations this control plane recorded on
/// a share are kept through it.
///
/// A datashare READ materialises nothing: it answers from a COPY
/// ([`account_data_shares`]), so reporting the account's datashares changes
/// nothing a later caller sees.
///
/// Call it with this store's guard held and no other: the Data API's own store is
/// locked for the read and released again before anything here is written.
pub fn ingest_producer_data_shares<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &mut ComAmazonawsRedshiftRedshiftserviceversion20121201State,
) -> ProducerGrants {
    let producers = producer_shares(engine, store);
    let mut grants = ProducerGrants::default();
    for (namespace_arn, held) in &producers {
        materialise(&mut store.data_shares, namespace_arn, held, &mut grants);
    }
    grants
}

/// Every datashare of this account, as a READ reports them: the records this
/// store holds, with the shares the producer databases hold materialised into a
/// COPY of them.
///
/// "Shows the status of all datashares of the account" is what the reads answer,
/// and the account's datashares are the ones this control plane minted plus the
/// ones its clusters' databases created — so the two are brought together here,
/// in the order this store holds its own records and then the producers'. A read
/// WRITES NOTHING: what it answers from is this copy, so the next caller sees
/// exactly what it would have seen had nobody read.
#[must_use]
pub fn account_data_shares<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsRedshiftRedshiftserviceversion20121201State,
) -> Vec<StoredDataShare> {
    let producers = producer_shares(engine, store);
    let mut shares = store.data_shares.clone();
    let mut grants = ProducerGrants::default();
    for (namespace_arn, held) in &producers {
        materialise(&mut shares, namespace_arn, held, &mut grants);
    }
    shares
}

/// The producer namespaces of this account's clusters, each with the datashares
/// that cluster's databases hold — the clusters the Data API can answer for, and
/// no others.
fn producer_shares<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsRedshiftRedshiftserviceversion20121201State,
) -> Vec<(String, Vec<ProducerDataShare>)> {
    store
        .clusters
        .iter()
        .filter_map(|stored| {
            let cluster_identifier = stored.cluster.cluster_identifier.clone()?;
            let namespace_arn = stored.cluster.cluster_namespace_arn.clone()?;
            let held = cluster_data_shares(engine, cluster_identifier)?;
            Some((namespace_arn, held))
        })
        .collect()
}

/// The datashares the databases of one provisioned cluster hold, as the Data API
/// reports them — and `None` when it cannot answer for that cluster at all.
fn cluster_data_shares<Eng: Send + Sync + 'static>(
    engine: &Eng,
    cluster_identifier: String,
) -> Option<Vec<ProducerDataShare>> {
    ::service_com_amazonaws_redshiftdata_redshiftdata::state::data_shares::producer_data_shares(
        engine,
        &::service_com_amazonaws_redshiftdata_redshiftdata::state::ConnectionTarget::Cluster(
            cluster_identifier,
        ),
    )
}

/// Make `shares` agree with the datashares `held` the producer namespace
/// `namespace_arn` holds, and record which consumers it shared each share with.
fn materialise(
    shares: &mut Vec<StoredDataShare>,
    namespace_arn: &str,
    held: &[ProducerDataShare],
    grants: &mut ProducerGrants,
) {
    // Who each share the producer holds has been shared with, beside the ARN
    // that names it. A share shared with nobody is no datashare of the account,
    // so it is not among the ones this store keeps a record of — while the
    // sharing it has none of is still reported to the writes, which refuse a
    // consumer a datashare was never shared with.
    let held: Vec<(String, &ProducerDataShare, Vec<SharedWith>)> = held
        .iter()
        .map(|share| {
            (
                namespace_data_shares::data_share_arn(namespace_arn, &share.name),
                share,
                shared_with(share),
            )
        })
        .collect();
    for (data_share_arn, _share, consumers) in &held {
        grants.granted.push((
            data_share_arn.clone(),
            consumers
                .iter()
                .map(|consumer| consumer.identifier.clone())
                .collect(),
        ));
    }
    // A share this producer's database no longer holds — one a `DROP DATASHARE`
    // took away — is gone from the account, and so are the associations it
    // carried; so is one it no longer shares with anybody. But only a share of
    // THIS producer that the service itself did not mint: the datashare a
    // namespace registration created is this service's own
    // ([`super::namespace_data_shares`]) and no statement of a database can take
    // it away.
    shares.retain(|share| {
        share.producer_namespace_arn.as_deref() != Some(namespace_arn)
            || share.data_share_internal_type.is_some()
            || share.data_share_arn.as_deref().is_some_and(|arn| {
                held.iter()
                    .any(|(known, _share, consumers)| known == arn && !consumers.is_empty())
            })
    });
    for (data_share_arn, share, consumers) in &held {
        if consumers.is_empty() {
            continue;
        }
        let position = shares
            .iter()
            .position(|stored| stored.data_share_arn.as_deref() == Some(data_share_arn.as_str()));
        let stored = match position {
            Some(position) => &mut shares[position],
            None => {
                shares.push(StoredDataShare {
                    data_share_arn: Some(data_share_arn.clone()),
                    // The namespace that PRODUCES the share is the namespace of
                    // the cluster whose database created it, which both producer
                    // members name.
                    producer_arn: Some(namespace_arn.to_string()),
                    producer_namespace_arn: Some(namespace_arn.to_string()),
                    data_share_associations: Some(Vec::new()),
                    data_share_type: Some(PRODUCER_DATA_SHARE_TYPE.to_string()),
                    // Nothing the SERVICE assigned: a share created on a
                    // database carries no identifier of this service's own and no
                    // internal type.
                    data_share_id: None,
                    data_share_internal_type: None,
                    allow_publicly_accessible_consumers: None,
                    managed_by: None,
                });
                shares
                    .last_mut()
                    .expect("the datashare pushed just above")
            }
        };
        // The properties the producer's own statements decide, read back on every
        // materialisation so an `ALTER DATASHARE` that changed one is reported.
        stored.allow_publicly_accessible_consumers = Some(share.publicly_accessible);
        stored.managed_by = managing_entity(share.managed_by.as_deref())
            .map(str::to_string)
            .or_else(|| share.managed_by.clone());
        for consumer in consumers {
            let associations = stored.data_share_associations.get_or_insert_default();
            // An association this control plane already holds is the one its own
            // writes moved — the authorization, the consumer's acceptance, the
            // rejection — so the sharing that created it does not move it back.
            if associations.iter().any(|association| {
                association.consumer_identifier.as_deref() == Some(consumer.identifier.as_str())
            }) {
                continue;
            }
            association_entry(
                associations,
                &consumer.identifier,
                consumer.status,
                ::aws_smithy_types::DateTime::from(consumer.since),
            );
        }
    }
}
