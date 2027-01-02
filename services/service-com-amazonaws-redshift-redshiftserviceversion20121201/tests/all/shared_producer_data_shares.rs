// SPDX-License-Identifier: CC0-1.0

//! WHICH datashares of a producer's databases are datashares of the ACCOUNT, end
//! to end over the awsQuery wire with the Redshift Data API mounted beside the
//! control plane on one engine.
//!
//! The rule under test, asserted over a TABLE of inputs rather than over the one
//! sequence the issue quoted: a datashare created on a producer's database is a
//! datashare of the account exactly when that producer has SHARED it — with the
//! managing entity the `CREATE DATASHARE … MANAGEDBY` names
//! (`DataShare$ManagedBy`, whose consumer keyword `AuthorizeDataShare` takes as a
//! `ConsumerIdentifier`) or with a consumer a `GRANT USAGE ON DATASHARE … TO`
//! named — so the control plane reports it with one association per sharing,
//! pending the producer's authorization where that authorization is still to
//! come, and a share its producer has shared with nobody is no datashare of the
//! account at all: no read lists it, no read resolves its ARN, and no write
//! authorizes a consumer for it.
//!
//! The rows differ along what that rule generalises over: whether the share was
//! created under a managing entity, the case the statement wrote that entity in,
//! whether its usage was granted to a consumer account, and both at once.
//!
//! The harness (the signed awsQuery call, the Data API call, the cluster create)
//! is shared with [`crate::cluster_lifecycle`] and [`crate::snapshot_data`],
//! which own it.

use crate::cluster_lifecycle::{all_text, Answer, Emulator};
use crate::snapshot_data::{create_cluster, run_sql};

/// The database every statement of this suite runs in.
const DATABASE: &str = "dev";

/// The managing entity AWS Data Exchange is named by, in both the `MANAGEDBY` of
/// the statement that creates a share under it and the `ConsumerIdentifier` of
/// the authorization: "an Amazon Web Services account ID or a keyword, such as
/// ADX" (`smithy_query(query="doc", shape="AuthorizeDataShareMessage",
/// member="ConsumerIdentifier")`).
const DATA_EXCHANGE: &str = "ADX";

/// `DataShareAssociation$Status` of a sharing the producer has yet to authorize,
/// and of one it has — two of the model's own `DataShareStatus` values
/// (`smithy_query(query="shape", shape="DataShareStatus")`).
const PENDING_AUTHORIZATION: &str = "PENDING_AUTHORIZATION";
const AUTHORIZED: &str = "AUTHORIZED";

/// The two fixed sentences the datashare fault carries: the one every operation
/// that ACTS on a datashare refuses an ARN that names none with, and the one the
/// READ refuses such an ARN with. Written out here rather than read from the
/// crate, so a wrong constant in the implementation cannot make this suite pass.
const DATA_SHARE_NOT_AVAILABLE: &str = "The data share isn't available because it doesn't exist.";
const DATA_SHARE_ARN_DOES_NOT_EXIST: &str = "The datashare Amazon Resource Name (ARN) isn't valid \
                                             because the ARN doesn't exist. Use a valid datashare \
                                             ARN.";

/// One row: a datashare the producer's database creates, and who it is shared
/// with at the moment it is created.
struct Share {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The datashare's own name, which its ARN ends with.
    name: &'static str,
    /// The statements that create it and share it, in order.
    statements: Vec<String>,
    /// `DataShare$ManagedBy` the control plane must report for it, under the
    /// keyword's own spelling however the statement wrote it.
    managed_by: Option<&'static str>,
    /// The associations the sharing itself leaves on it: the consumer each is
    /// with, and the status it is in before any authorization.
    associations: Vec<(String, String)>,
}

/// The datashare ARN a share of this producer is named by:
/// `arn:<partition>:redshift:<region>:<account>:datashare:<namespace>/<name>`,
/// built from the producer namespace ARN exactly as a client builds it.
fn data_share_arn(namespace_arn: &str, name: &str) -> String {
    format!(
        "{}/{name}",
        namespace_arn.replace(":namespace:", ":datashare:")
    )
}

/// The `(ConsumerIdentifier, Status)` pairs one datashare record in `answer`
/// carries, in document order.
///
/// Each association of an awsQuery `DataShare` writes its consumer and then its
/// status, so the two element runs pair up positionally for a body reporting one
/// share.
fn associations_of(answer: &Answer) -> Vec<(String, String)> {
    let consumers = all_text(&answer.body, "ConsumerIdentifier");
    let statuses = all_text(&answer.body, "Status");
    consumers.into_iter().zip(statuses).collect()
}

/// Assert the refusal `answer` carries the status, the awsQuery `<Code>` and the
/// fixed sentence named.
fn assert_refused(case: &str, answer: &Answer, code: &str, message: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case}: expected status 400, got {} with body {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code().as_deref(),
        Some(code),
        "case {case}: expected error code {code:?}, got {:?} with body {}",
        answer.error_code(),
        answer.body
    );
    assert_eq!(
        answer.text("Message").as_deref(),
        Some(message),
        "case {case}: expected the sentence {message:?}, got {:?}",
        answer.text("Message")
    );
}

/// Every datashare of the producer namespace `namespace_arn`, as
/// `DescribeDataSharesForProducer` reports them: their ARNs, in the order the
/// read answers.
async fn producer_view(emulator: &Emulator, case: &str, namespace_arn: &str) -> Vec<String> {
    let answer = emulator
        .call(
            "DescribeDataSharesForProducer",
            &[("ProducerArn", namespace_arn)],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: DescribeDataSharesForProducer expected 200, got {} with body {}",
        answer.status, answer.body
    );
    all_text(&answer.body, "DataShareArn")
}

/// A datashare of a producer's database is a datashare of the account exactly
/// when that producer has shared it — over a table spanning the ways a share is
/// shared and the one way it is not.
#[tokio::test]
async fn only_a_shared_datashare_is_a_datashare_of_the_account() {
    // The account this emulator serves, which a `GRANT USAGE ON DATASHARE … TO
    // ACCOUNT` names as the consumer and which the association then reports.
    let account = ::engine::emulator_account_id().to_string();
    let grant = |share: &str| format!("GRANT USAGE ON DATASHARE {share} TO ACCOUNT '{account}'");
    let pending = |consumer: &str| (consumer.to_string(), PENDING_AUTHORIZATION.to_string());

    let shares: Vec<Share> = vec![
        Share {
            case: "a share created under no managing entity and granted to nobody",
            name: "plainshare",
            statements: vec!["CREATE DATASHARE plainshare".to_string()],
            managed_by: None,
            associations: Vec::new(),
        },
        Share {
            case: "a share created MANAGEDBY ADX",
            name: "adxshare",
            statements: vec!["CREATE DATASHARE adxshare MANAGEDBY ADX".to_string()],
            managed_by: Some(DATA_EXCHANGE),
            associations: vec![pending(DATA_EXCHANGE)],
        },
        Share {
            case: "a share created managedby adx, the keyword written in lower case",
            name: "lowercaseshare",
            statements: vec!["CREATE DATASHARE lowercaseshare managedby adx".to_string()],
            // The entity is a keyword of the statement's grammar, not a name the
            // writer chose, so it is reported under the keyword's own spelling.
            managed_by: Some(DATA_EXCHANGE),
            associations: vec![pending(DATA_EXCHANGE)],
        },
        Share {
            case: "a share whose usage is granted to a consumer account",
            name: "grantedshare",
            statements: vec![
                "CREATE DATASHARE grantedshare".to_string(),
                grant("grantedshare"),
            ],
            managed_by: None,
            associations: vec![pending(&account)],
        },
        Share {
            case: "a share both MANAGEDBY ADX and granted to a consumer account",
            name: "bothshare",
            statements: vec![
                "CREATE DATASHARE bothshare MANAGEDBY ADX".to_string(),
                grant("bothshare"),
            ],
            managed_by: Some(DATA_EXCHANGE),
            associations: vec![pending(DATA_EXCHANGE), pending(&account)],
        },
    ];

    let emulator = Emulator::with_data_api();
    let cluster = "shared-datashare-cluster";
    create_cluster(&emulator, "seed", cluster, DATABASE).await;
    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
        .await;
    let namespace = described.text("ClusterNamespaceArn").unwrap_or_default();
    assert!(
        !namespace.is_empty(),
        "case seed: expected the cluster's namespace ARN, got body {}",
        described.body
    );

    for share in &shares {
        for statement in &share.statements {
            run_sql(&emulator, share.case, cluster, DATABASE, statement).await;
        }
    }

    // What the producer's own read reports: exactly the shares that are shared
    // with somebody, and nothing of the one that is not.
    let listed = producer_view(&emulator, "after the statements", &namespace).await;
    for share in &shares {
        let arn = data_share_arn(&namespace, share.name);
        let expected = !share.associations.is_empty();
        assert_eq!(
            listed.contains(&arn),
            expected,
            "case {}: expected the producer view to {} {arn}, got {listed:?}",
            share.case,
            if expected { "list" } else { "not list" }
        );
    }

    for share in &shares {
        let arn = data_share_arn(&namespace, share.name);
        let read = emulator
            .call("DescribeDataShares", &[("DataShareArn", arn.as_str())])
            .await;
        let authorize = emulator
            .call(
                "AuthorizeDataShare",
                &[
                    ("DataShareArn", arn.as_str()),
                    ("ConsumerIdentifier", DATA_EXCHANGE),
                ],
            )
            .await;
        let Some(managing_entity) = share.managed_by else {
            // A share shared with nobody, and a share shared only with a consumer
            // account, are both shares AWS Data Exchange is no consumer of: the
            // authorization names a sharing that is not there.
            assert_refused(
                share.case,
                &authorize,
                "InvalidDataShareFault",
                DATA_SHARE_NOT_AVAILABLE,
            );
            if share.associations.is_empty() {
                // And a share of nobody's is no datashare of the account, so the
                // read cannot resolve its ARN either.
                assert_refused(
                    share.case,
                    &read,
                    "InvalidDataShareFault",
                    DATA_SHARE_ARN_DOES_NOT_EXIST,
                );
                continue;
            }
            assert_eq!(
                read.status, 200,
                "case {}: DescribeDataShares expected 200, got {} with body {}",
                share.case, read.status, read.body
            );
            let reported = associations_of(&read);
            assert_eq!(
                reported, share.associations,
                "case {}: expected the associations {:?}, got {reported:?} with body {}",
                share.case, share.associations, read.body
            );
            continue;
        };

        // A share created under a managing entity: the read reports it, carrying
        // that entity and the association with it.
        assert_eq!(
            read.status, 200,
            "case {}: DescribeDataShares expected 200, got {} with body {}",
            share.case, read.status, read.body
        );
        assert_eq!(
            read.text("ManagedBy").as_deref(),
            Some(managing_entity),
            "case {}: expected ManagedBy {managing_entity:?}, got {:?} with body {}",
            share.case,
            read.text("ManagedBy"),
            read.body
        );
        let reported = associations_of(&read);
        assert_eq!(
            reported, share.associations,
            "case {}: expected the associations {:?}, got {reported:?} with body {}",
            share.case, share.associations, read.body
        );

        // And the producer can authorize the sharing its own statement made: the
        // association with the managing entity moves to AUTHORIZED, on the
        // response and on every later read.
        assert_eq!(
            authorize.status, 200,
            "case {}: AuthorizeDataShare expected 200, got {} with body {}",
            share.case, authorize.status, authorize.body
        );
        assert_eq!(
            authorize.text("ManagedBy").as_deref(),
            Some(managing_entity),
            "case {}: expected the authorization to report ManagedBy {managing_entity:?}, got \
             body {}",
            share.case,
            authorize.body
        );
        assert_eq!(
            authorize.text("ProducerArn").as_deref(),
            Some(namespace.as_str()),
            "case {}: expected the producer's own namespace ARN, got {:?} with body {}",
            share.case,
            authorize.text("ProducerArn"),
            authorize.body
        );
        let authorized = associations_of(&authorize);
        assert!(
            authorized.contains(&(managing_entity.to_string(), AUTHORIZED.to_string())),
            "case {}: expected the managing entity's association to read {AUTHORIZED}, got \
             {authorized:?} with body {}",
            share.case,
            authorize.body
        );
        let read_back = emulator
            .call("DescribeDataShares", &[("DataShareArn", arn.as_str())])
            .await;
        let settled = associations_of(&read_back);
        assert!(
            settled.contains(&(managing_entity.to_string(), AUTHORIZED.to_string())),
            "case {}: expected the read back to report {AUTHORIZED}, got {settled:?} with body {}",
            share.case,
            read_back.body
        );
        // The sharings a grant made are not moved by the authorization of
        // another consumer: each association is authorized on its own.
        for (consumer, status) in &share.associations {
            if consumer.as_str() == managing_entity {
                continue;
            }
            assert!(
                settled.contains(&(consumer.clone(), status.clone())),
                "case {}: expected {consumer}'s association to still read {status}, got \
                 {settled:?}",
                share.case
            );
        }
    }

    // A `DROP DATASHARE` takes the share away from the account too, which is the
    // other half of the records being the producer's: the authorized share stops
    // being listed and stops resolving.
    run_sql(
        &emulator,
        "the drop",
        cluster,
        DATABASE,
        "DROP DATASHARE adxshare",
    )
    .await;
    let dropped = data_share_arn(&namespace, "adxshare");
    let listed = producer_view(&emulator, "after the drop", &namespace).await;
    assert!(
        !listed.contains(&dropped),
        "case the drop: expected the dropped share to be gone from the producer view, got \
         {listed:?}"
    );
    let read = emulator
        .call("DescribeDataShares", &[("DataShareArn", dropped.as_str())])
        .await;
    assert_refused(
        "the drop",
        &read,
        "InvalidDataShareFault",
        DATA_SHARE_ARN_DOES_NOT_EXIST,
    );
}
