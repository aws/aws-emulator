// SPDX-License-Identifier: CC0-1.0

//! The DATASHARING statements of Amazon Redshift's dialect, over the Data API,
//! and the control-plane datashare operations that report what they left.
//!
//! The rule under test, stated over every datashare rather than over one
//! recorded statement: **a datashare is created, filled and granted on the
//! PRODUCER's database with SQL — nothing else mints one — and the share a
//! producer has granted the usage of is a datashare of the account, which the
//! Redshift control plane resolves, reports and authorizes; a share nothing has
//! granted is an object of that database alone, and so is no datashare the
//! control plane holds.**
//!
//! The rows span what the rule generalises over rather than repeating one
//! statement: every statement of the family, the optional clauses each form
//! admits (`SET PUBLICACCESSIBLE`, `MANAGEDBY`, `VIA DATA CATALOG`), the kinds
//! of object a share may carry (a schema, named tables, every table of a schema),
//! the two kinds of consumer a grant may name, and the case a statement is
//! written in. The one statement the issue recorded (`CREATE DATASHARE <name>`)
//! is one row of the first table.
//!
//! Amazon Redshift is mounted beside the Data API on one engine, the way the
//! router mounts them, because the producer's shares are what THAT service's
//! datashare operations report: the suite creates them here and reads them back
//! there.

use crate::warehouse_data_plane::Harness;

/// The cluster every case of one test runs on, created with the database the
/// statements run in.
const PRODUCER: &str = "datashare-producer";

/// A consumer account of this partition that is not the emulator's own — a
/// datashare is shared ACROSS accounts, so the grants below name one.
const CONSUMER_ACCOUNT: &str = "111122223333";

/// A consumer namespace, in the form Amazon Redshift identifies one by: the
/// identifier a namespace ARN ends with.
const CONSUMER_NAMESPACE: &str = "13b8833d-17c6-4f16-8fe4-1a018f5ed00d";

/// The text of the first `<tag>` element of an awsQuery body, or `None` when the
/// body carries none.
fn element(body: &str, tag: &str) -> Option<String> {
    let opening = format!("<{tag}>");
    let closing = format!("</{tag}>");
    let start = body.find(&opening)? + opening.len();
    let end = body[start..].find(&closing)? + start;
    Some(body[start..end].to_string())
}

/// The namespace ARN Amazon Redshift publishes for the cluster `identifier`.
async fn namespace_arn(harness: &Harness, identifier: &str) -> String {
    let body = harness
        .redshift_ok("DescribeClusters", &[("ClusterIdentifier", identifier)])
        .await;
    element(&body, "ClusterNamespaceArn")
        .unwrap_or_else(|| panic!("a cluster publishes its namespace ARN: {body}"))
}

/// The ARN of the datashare `name` produced by the namespace `namespace_arn`.
///
/// A datashare ARN names the producer namespace and the share's own name
/// (`arn:aws:redshift:<region>:<account>:datashare:<namespace>/<name>`), so it
/// is DERIVED here from the namespace the control plane published rather than
/// written out: a client that holds the namespace holds the share's address.
fn data_share_arn(namespace_arn: &str, name: &str) -> String {
    let token = namespace_arn
        .rsplit([':', '/'])
        .next()
        .unwrap_or_default()
        .to_string();
    let prefix = namespace_arn
        .split_once(":namespace")
        .map(|(head, _)| head.to_string())
        .unwrap_or_default();
    format!("{prefix}:datashare:{token}/{name}")
}

/// Read every datashare of the account, as `DescribeDataShares` reports them.
async fn described(harness: &Harness) -> String {
    harness.redshift_ok("DescribeDataShares", &[]).await
}

/// The `Status` of the association `body` reports with the consumer `consumer`,
/// or `None` when it reports none with that consumer.
///
/// One datashare carries one association per consumer, each a `<member>` of
/// `<DataShareAssociations>`, so the blocks are read apart before the consumer's
/// own is matched.
fn association_status(body: &str, consumer: &str) -> Option<String> {
    body.split("<member")
        .filter(|block| element(block, "ConsumerIdentifier").as_deref() == Some(consumer))
        .find_map(|block| element(block, "Status"))
}

/// RULE: every form of the datasharing grammar runs on the warehouse's own
/// shares and FINISHES.
///
/// The rows are the whole family and every optional clause its grammar admits,
/// run in an order where each one's share and objects are already there.
#[tokio::test]
async fn every_datasharing_statement_runs_on_the_warehouses_own_shares() {
    let harness = Harness::new();
    harness.create_cluster(PRODUCER).await;
    for (case, sql) in [
        // The statement the issue recorded, on its own.
        ("a share of no properties", "CREATE DATASHARE consumerforms"),
        (
            "a share open to publicly accessible consumers",
            "CREATE DATASHARE publicshare SET PUBLICACCESSIBLE TRUE",
        ),
        (
            "the same property written with an equals sign",
            "CREATE DATASHARE equalsshare PUBLICACCESSIBLE = FALSE",
        ),
        (
            "a share with a managing entity",
            "CREATE DATASHARE adxshare MANAGEDBY ADX",
        ),
        ("a share named in upper case", "CREATE DATASHARE MixedShare"),
        ("the schema the objects below live in", "CREATE SCHEMA sales"),
        (
            "a table of that schema",
            "CREATE TABLE sales.orders (id INT, amount DECIMAL(9,2))",
        ),
        (
            "a table of the default schema",
            "CREATE TABLE public.items (id INT)",
        ),
        (
            "a schema put into a share",
            "ALTER DATASHARE consumerforms ADD SCHEMA sales",
        ),
        (
            "the default schema, which every database holds",
            "ALTER DATASHARE consumerforms ADD SCHEMA public",
        ),
        (
            "a table of a schema put into a share",
            "ALTER DATASHARE consumerforms ADD TABLE sales.orders",
        ),
        (
            "two tables at once",
            "ALTER DATASHARE consumerforms ADD TABLE sales.orders, public.items",
        ),
        (
            "every table of a schema",
            "ALTER DATASHARE consumerforms ADD ALL TABLES IN SCHEMA sales",
        ),
        (
            "every function of a schema",
            "ALTER DATASHARE consumerforms ADD ALL FUNCTIONS IN SCHEMA sales",
        ),
        (
            "an object taken back out",
            "ALTER DATASHARE consumerforms REMOVE TABLE public.items",
        ),
        (
            "a property changed on a share that exists",
            "ALTER DATASHARE publicshare SET PUBLICACCESSIBLE FALSE",
        ),
        (
            "usage granted to another account",
            &format!("GRANT USAGE ON DATASHARE consumerforms TO ACCOUNT '{CONSUMER_ACCOUNT}'"),
        ),
        (
            "usage granted to an account that reaches it through its catalog",
            &format!(
                "GRANT USAGE ON DATASHARE publicshare TO ACCOUNT '{CONSUMER_ACCOUNT}' \
                 VIA DATA CATALOG"
            ),
        ),
        (
            "usage granted to one namespace",
            &format!("GRANT USAGE ON DATASHARE adxshare TO NAMESPACE '{CONSUMER_NAMESPACE}'"),
        ),
        (
            "usage revoked from an account",
            &format!("REVOKE USAGE ON DATASHARE publicshare FROM ACCOUNT '{CONSUMER_ACCOUNT}'"),
        ),
        (
            "a statement written in lower case throughout",
            "create datashare lowershare",
        ),
        ("a share dropped", "DROP DATASHARE lowershare"),
        (
            "a share dropped in another case than it was created in",
            "DROP DATASHARE mixedshare",
        ),
    ] {
        harness.run_ok(case, PRODUCER, sql).await;
    }
}

/// RULE, the other half: the shares a statement of the family wrote are what the
/// next statement of it reads — so a share that is there cannot be created
/// twice, one that is not there cannot be altered, granted or dropped, and a
/// schema the database does not hold cannot be shared.
#[tokio::test]
async fn the_shares_are_read_back_by_the_family_that_wrote_them() {
    let harness = Harness::new();
    harness.create_cluster("datashare-refusals").await;
    harness
        .run_ok(
            "the share this test reads back",
            "datashare-refusals",
            "CREATE DATASHARE salesshare",
        )
        .await;
    for (case, sql, expected) in [
        (
            "a share the warehouse already holds",
            "CREATE DATASHARE salesshare".to_string(),
            "ERROR: datashare \"salesshare\" already exists",
        ),
        (
            "the same name in another case",
            "CREATE DATASHARE SalesShare".to_string(),
            "ERROR: datashare \"SalesShare\" already exists",
        ),
        (
            "a share that was never created",
            "DROP DATASHARE nosuchshare".to_string(),
            "ERROR: datashare \"nosuchshare\" does not exist",
        ),
        (
            "an object added to a share that was never created",
            "ALTER DATASHARE nosuchshare ADD SCHEMA public".to_string(),
            "ERROR: datashare \"nosuchshare\" does not exist",
        ),
        (
            "a property set on a share that was never created",
            "ALTER DATASHARE nosuchshare SET PUBLICACCESSIBLE TRUE".to_string(),
            "ERROR: datashare \"nosuchshare\" does not exist",
        ),
        (
            "usage granted on a share that was never created",
            format!("GRANT USAGE ON DATASHARE nosuchshare TO ACCOUNT '{CONSUMER_ACCOUNT}'"),
            "ERROR: datashare \"nosuchshare\" does not exist",
        ),
        (
            "usage revoked on a share that was never created",
            format!("REVOKE USAGE ON DATASHARE nosuchshare FROM ACCOUNT '{CONSUMER_ACCOUNT}'"),
            "ERROR: datashare \"nosuchshare\" does not exist",
        ),
        (
            "a schema the database does not hold",
            "ALTER DATASHARE salesshare ADD SCHEMA nosuchschema".to_string(),
            "ERROR: schema \"nosuchschema\" does not exist",
        ),
        (
            "a table of a schema the database does not hold",
            "ALTER DATASHARE salesshare ADD TABLE nosuchschema.orders".to_string(),
            "ERROR: schema \"nosuchschema\" does not exist",
        ),
        (
            "every table of a schema the database does not hold",
            "ALTER DATASHARE salesshare ADD ALL TABLES IN SCHEMA nosuchschema".to_string(),
            "ERROR: schema \"nosuchschema\" does not exist",
        ),
    ] {
        let reported = harness.run_failing(case, "datashare-refusals", &sql).await;
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
    }
    // And the share a refused statement named is still exactly where it was: it
    // can be dropped, and then it is gone — which is the warehouse answering for
    // both halves of its own state.
    harness
        .run_ok(
            "the share is still there",
            "datashare-refusals",
            "DROP DATASHARE salesshare",
        )
        .await;
    let reported = harness
        .run_failing(
            "the share is gone",
            "datashare-refusals",
            "ALTER DATASHARE salesshare ADD SCHEMA public",
        )
        .await;
    assert_eq!(
        reported, "ERROR: datashare \"salesshare\" does not exist",
        "case the share is gone: a dropped share may not be altered, got {reported:?}"
    );
}

/// How this control plane names a consumer that reaches a datashare through its
/// Glue Data Catalog rather than through a namespace of its own: the `VIA DATA
/// CATALOG` form of the grant.
fn data_catalog_consumer(account: &str) -> String {
    format!("DataCatalog/{account}")
}

/// Call `AuthorizeDataShare` for one consumer of the datashare `arn` and answer
/// the status and body.
async fn authorize(harness: &Harness, arn: &str, consumer: &str) -> (u16, String) {
    harness
        .query(
            "redshift",
            "2012-12-01",
            "AuthorizeDataShare",
            &[("DataShareArn", arn), ("ConsumerIdentifier", consumer)],
        )
        .await
}

/// RULE, end to end: the consumer a producer's SQL granted is the consumer the
/// control plane reports and authorizes, under the name THIS control plane knows
/// that consumer by — an account reaching the share through its Glue Data Catalog
/// is named `DataCatalog/<account>`, an account or a namespace reaching it
/// directly by the identifier the grant wrote — so each FORM of a consumer is a
/// consumer of its own, with an association of its own, and a form the producer
/// has not granted is no consumer it can authorize.
///
/// The rows span the forms a grant names a consumer by (an account, the same
/// account through its catalog, a namespace), each on ONE share, which is what
/// makes the two forms of one account two associations rather than one.
#[tokio::test]
async fn every_form_of_a_granted_consumer_is_reported_and_authorized_on_its_own() {
    let harness = Harness::new();
    harness.create_cluster("datashare-consumer-forms").await;
    let namespace = namespace_arn(&harness, "datashare-consumer-forms").await;
    let arn = data_share_arn(&namespace, "consumerforms");
    harness
        .run_ok(
            "the share every form is granted on",
            "datashare-consumer-forms",
            "CREATE DATASHARE consumerforms",
        )
        .await;

    // A value that names no data consumer at all is refused on the REQUEST,
    // before any datashare is resolved.
    let (status, refused) = authorize(&harness, &arn, "12345").await;
    assert_eq!(
        status, 400,
        "case a malformed consumer identifier: expected the parameter refusal, got {status} \
         {refused}"
    );
    assert_eq!(
        element(&refused, "Code").as_deref(),
        Some("InvalidParameterValue"),
        "case a malformed consumer identifier: expected the parameter refusal, got {refused}"
    );
    assert_eq!(
        element(&refused, "Message")
            .unwrap_or_default()
            .replace("&apos;", "'"),
        "The consumer identifier isn't valid.",
        "case a malformed consumer identifier: expected the consumer-identifier sentence, got \
         {refused}"
    );

    // (case, the consumer clause the grant names, the identifier the control
    // plane names that consumer by, the status the grant leaves the association
    // in)
    let catalog = data_catalog_consumer(CONSUMER_ACCOUNT);
    let forms: Vec<(&str, String, String, &str)> = vec![
        (
            "an account reaching the share directly",
            format!("ACCOUNT '{CONSUMER_ACCOUNT}'"),
            CONSUMER_ACCOUNT.to_string(),
            "PENDING_AUTHORIZATION",
        ),
        (
            "the same account reaching it through its Glue Data Catalog",
            format!("ACCOUNT '{CONSUMER_ACCOUNT}' VIA DATA CATALOG"),
            catalog.clone(),
            "PENDING_AUTHORIZATION",
        ),
        (
            "a namespace, which needs no authorization at all",
            format!("NAMESPACE '{CONSUMER_NAMESPACE}'"),
            CONSUMER_NAMESPACE.to_string(),
            "ACTIVE",
        ),
    ];

    for (case, clause, consumer, status) in &forms {
        // Until the producer's own SQL grants that FORM its usage, it is no
        // consumer the producer can authorize — asked of the forms the producer
        // authorizes at all, which are the ones a grant leaves waiting for that
        // authorization.
        if *status == "PENDING_AUTHORIZATION" {
            let (code, refused) = authorize(&harness, &arn, consumer).await;
            assert_eq!(
                code, 400,
                "case {case}: an ungranted consumer must be refused, got {code} {refused}"
            );
            assert_eq!(
                element(&refused, "Code").as_deref(),
                Some("InvalidDataShareFault"),
                "case {case}: expected the datashare's own fault, got {refused}"
            );
            assert_eq!(
                element(&refused, "Message")
                    .unwrap_or_default()
                    .replace("&apos;", "'"),
                "The data share isn't available because it doesn't exist.",
                "case {case}: expected the datashare-availability sentence, got {refused}"
            );
        }

        harness
            .run_ok(
                case,
                "datashare-consumer-forms",
                &format!("GRANT USAGE ON DATASHARE consumerforms TO {clause}"),
            )
            .await;
        let described = harness
            .redshift_ok("DescribeDataShares", &[("DataShareArn", arn.as_str())])
            .await;
        assert_eq!(
            association_status(&described, consumer).as_deref(),
            Some(*status),
            "case {case}: expected the association with {consumer} to read {status}, got \
             {described}"
        );
    }

    // Each form the producer still has to authorize is authorized on its own, and
    // the producer's own read agrees.
    for (case, _clause, consumer, status) in &forms {
        if *status != "PENDING_AUTHORIZATION" {
            continue;
        }
        let (code, authorized) = authorize(&harness, &arn, consumer).await;
        assert_eq!(
            code, 200,
            "case {case}: authorizing a granted consumer must succeed, got {code} {authorized}"
        );
        assert_eq!(
            association_status(&authorized, consumer).as_deref(),
            Some("AUTHORIZED"),
            "case {case}: expected the consumer to be authorized, got {authorized}"
        );
        let block = authorized
            .split("<member")
            .find(|block| element(block, "ConsumerIdentifier").as_deref() == Some(consumer))
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            element(&block, "ProducerAllowedWrites").as_deref(),
            Some("false"),
            "case {case}: an authorization that asked for no writes allowed none, got {authorized}"
        );
        let for_producer = harness
            .redshift_ok(
                "DescribeDataSharesForProducer",
                &[("ProducerArn", namespace.as_str())],
            )
            .await;
        assert_eq!(
            association_status(&for_producer, consumer).as_deref(),
            Some("AUTHORIZED"),
            "case {case}: the producer's own read reports that authorization, got {for_producer}"
        );
    }

    // And the forms of one account stayed apart: the share carries one
    // association per form, each naming its own consumer.
    let described = harness
        .redshift_ok("DescribeDataShares", &[("DataShareArn", arn.as_str())])
        .await;
    for (case, _clause, consumer, _status) in &forms {
        let reported = described
            .split("<member")
            .filter(|block| element(block, "ConsumerIdentifier").as_deref() == Some(consumer))
            .count();
        assert_eq!(
            reported, 1,
            "case {case}: expected exactly one association with {consumer}, got {reported} in \
             {described}"
        );
    }
}

/// RULE, end to end: the share a producer's database has SHARED is a datashare of
/// the account — the control plane reports it, carrying one association per
/// consumer the producer GRANTED its usage to, while a share it has shared with
/// nobody is an object of that database and nothing more — and the consumer a
/// producer may authorize is a consumer its own SQL granted: one it has not is
/// refused the datashare's own fault.
#[tokio::test]
async fn a_granted_share_is_the_datashare_the_control_plane_reports() {
    let harness = Harness::new();
    harness.create_cluster("datashare-authorizer").await;
    let namespace = namespace_arn(&harness, "datashare-authorizer").await;
    let arn = data_share_arn(&namespace, "consumerforms");

    // An account whose databases have created nothing has no datashare.
    let empty = described(&harness).await;
    assert!(
        element(&empty, "DataShareArn").is_none(),
        "case before any statement: expected no datashare of the account, got {empty}"
    );

    // The share is created on the producer's database, but one its producer has
    // shared with nobody is an object of that database and nothing more: it is no
    // datashare of the account, so no read of the control plane reports it.
    harness
        .run_ok(
            "the created share",
            "datashare-authorizer",
            "CREATE DATASHARE consumerforms",
        )
        .await;
    let created = described(&harness).await;
    assert!(
        element(&created, "DataShareArn").is_none(),
        "case the created share: expected a share shared with nobody to be no datashare of the \
         account, got {created}"
    );

    // Until its usage is granted to a consumer, that consumer is none the
    // producer can authorize: the call is refused the datashare's own fault.
    let (status, refused) = harness
        .query(
            "redshift",
            "2012-12-01",
            "AuthorizeDataShare",
            &[
                ("DataShareArn", arn.as_str()),
                ("ConsumerIdentifier", CONSUMER_ACCOUNT),
            ],
        )
        .await;
    assert_eq!(
        status, 400,
        "case before the grant: authorizing an ungranted consumer must be refused, got {status} \
         {refused}"
    );
    assert_eq!(
        element(&refused, "Code").as_deref(),
        Some("InvalidDataShareFault"),
        "case before the grant: expected the datashare's own fault, got {refused}"
    );
    // The wire escapes the apostrophes of the sentence, so the text is read back
    // as the service worded it.
    let message = element(&refused, "Message")
        .unwrap_or_default()
        .replace("&apos;", "'");
    assert_eq!(
        message, "The data share isn't available because it doesn't exist.",
        "case before the grant: expected the datashare-availability sentence, got {refused}"
    );

    // The SQL grant is what makes that consumer one of the share's.
    harness
        .run_ok(
            "the grant",
            "datashare-authorizer",
            &format!("GRANT USAGE ON DATASHARE consumerforms TO ACCOUNT '{CONSUMER_ACCOUNT}'"),
        )
        .await;
    let granted = described(&harness).await;
    assert_eq!(
        element(&granted, "DataShareArn").as_deref(),
        Some(arn.as_str()),
        "case the granted share: the grant makes it a datashare of the account, got {granted}"
    );
    assert_eq!(
        element(&granted, "ProducerArn").as_deref(),
        Some(namespace.as_str()),
        "case the granted share: expected the producing namespace, got {granted}"
    );
    assert_eq!(
        element(&granted, "ConsumerIdentifier").as_deref(),
        Some(CONSUMER_ACCOUNT),
        "case the granted share: expected the consumer the grant named, got {granted}"
    );
    assert_eq!(
        association_status(&granted, CONSUMER_ACCOUNT).as_deref(),
        Some("PENDING_AUTHORIZATION"),
        "case the granted share: a granted consumer is one the producer has not authorized yet, \
         got {granted}"
    );

    // And the producer's own authorization is recorded on that same share.
    let authorized = harness
        .redshift_ok(
            "AuthorizeDataShare",
            &[
                ("DataShareArn", arn.as_str()),
                ("ConsumerIdentifier", CONSUMER_ACCOUNT),
            ],
        )
        .await;
    assert_eq!(
        association_status(&authorized, CONSUMER_ACCOUNT).as_deref(),
        Some("AUTHORIZED"),
        "case the authorization: expected the consumer to be authorized, got {authorized}"
    );
    assert_eq!(
        element(&authorized, "ProducerAllowedWrites").as_deref(),
        Some("false"),
        "case the authorization: an authorization that asked for no writes allowed none, got \
         {authorized}"
    );
    let read_back = harness
        .redshift_ok("DescribeDataShares", &[("DataShareArn", arn.as_str())])
        .await;
    assert_eq!(
        association_status(&read_back, CONSUMER_ACCOUNT).as_deref(),
        Some("AUTHORIZED"),
        "case the authorization read back: a later read reports the authorization, got {read_back}"
    );

    // The consumer's side of the same share: the consumer takes the datashare up,
    // and a consumer NAMESPACE of that account then reads it back through the
    // consumer's own read — an association with the entire account is an
    // association with every namespace of it.
    let associated = harness
        .redshift_ok(
            "AssociateDataShareConsumer",
            &[
                ("DataShareArn", arn.as_str()),
                ("AssociateEntireAccount", "true"),
            ],
        )
        .await;
    assert_eq!(
        association_status(&associated, ::engine::emulator_account_id()).as_deref(),
        Some("ACTIVE"),
        "case the association: expected the consumer to hold the datashare, got {associated}"
    );
    let for_consumer = harness
        .redshift_ok(
            "DescribeDataSharesForConsumer",
            &[("ConsumerArn", namespace.as_str())],
        )
        .await;
    assert_eq!(
        element(&for_consumer, "DataShareArn").as_deref(),
        Some(arn.as_str()),
        "case the consumer's read: expected the datashare the consumer holds, got {for_consumer}"
    );

    // A share the producer's database no longer holds is no datashare of the
    // account any more.
    harness
        .run_ok(
            "the dropped share",
            "datashare-authorizer",
            "DROP DATASHARE consumerforms",
        )
        .await;
    let dropped = described(&harness).await;
    assert!(
        element(&dropped, "DataShareArn").is_none(),
        "case the dropped share: expected no datashare of the account, got {dropped}"
    );
}
