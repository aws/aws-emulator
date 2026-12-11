// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the writer endpoint an Aurora GLOBAL database publishes.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope
//! the router keys on. The assertions read the XML the emulator answers with, so a handler
//! that computed nothing could not pass them.
//!
//! The rule under test: **`GlobalCluster$Endpoint` is a value a client RESOLVES and then DIALS,
//! so a global database of this process publishes the ADDRESS this emulator answers its writer
//! sessions at — the address its CURRENT PRIMARY member cluster publishes for its own writer
//! endpoint, and for a global database holding no primary the address this emulator was reached
//! at.** Never a name composed from the resource's identifier: this emulator owns no DNS zone
//! and runs no name service, so such a name resolves nowhere on the machine a client runs on and
//! is no writer endpoint at all.
//!
//! `GlobalCluster$Endpoint` is "the writer endpoint for the new global database cluster. This
//! endpoint always points to the writer DB instance in the current primary cluster", and the
//! shape carries no port, so the address is composed with the PRIMARY member cluster's own
//! `Port`: the last test dials that pair and runs a statement on it, which is what holds the
//! published value to a plane this emulator really answers.
//!
//! The rows below span what the rule generalises over: both engines a global database runs on,
//! both create paths (created empty and joined by its members, and created AROUND the cluster
//! it adopts as its primary), the member count (none, one, two), the Region a member sits in,
//! which member is the primary, and the address the client is talking to (an address of this
//! emulator's own, reached by loopback name, and this service's own AWS host).

use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::assert_own_endpoint_host;
use crate::db_instance_engine_endpoint::{
    wire_login as login, Wire, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{
    call, call_addressed_to, emulator, expect_ok, optional_text, text, texts, AWS_ENDPOINT,
    REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// A second region, so a global database's members can sit in different Regions — "a single
/// database that spans multiple Amazon Web Services Regions" — and the endpoint rule is
/// exercised across one.
const OTHER_REGION: &str = "eu-west-1";

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The ARN of the DB cluster `identifier` in `region`, which is how a promotion and a detach
/// name a member that lives in another Region than the call was signed for.
fn cluster_arn(region: &str, identifier: &str) -> String {
    format!("arn:aws:rds:{region}:{ACCOUNT}:cluster:{identifier}")
}

/// One row of the endpoint table.
struct EndpointCase {
    case: &'static str,
    engine: &'static str,
    /// The endpoint the client is configured with, which is the address this emulator was
    /// reached at.
    endpoint: &'static str,
    /// The `GlobalClusterIdentifier` the row creates.
    global: &'static str,
    /// The primary member cluster's identifier.
    primary: &'static str,
    /// The secondary member cluster's identifier, and the Region it is created in.
    secondary: (&'static str, &'static str),
    /// Whether the global database is created AROUND the primary
    /// (`CreateGlobalCluster$SourceDBClusterIdentifier`) rather than created empty and
    /// joined by the cluster's own `CreateDBCluster$GlobalClusterIdentifier`.
    adopts_primary: bool,
}

/// The global databases the rule is read over.
const ENDPOINT_CASES: &[EndpointCase] = &[
    EndpointCase {
        case: "aurora-mysql, created empty at this emulator's own address and joined by its \
               members",
        engine: "aurora-mysql",
        endpoint: "https://localhost:41509/",
        global: "emu-gwe-mysql",
        primary: "emu-gwe-mysql-primary",
        secondary: ("emu-gwe-mysql-secondary", OTHER_REGION),
        adopts_primary: false,
    },
    EndpointCase {
        case: "aurora-postgresql, created around the cluster it adopts, through this \
               service's own AWS host",
        engine: "aurora-postgresql",
        endpoint: AWS_ENDPOINT,
        global: "emu-gwe-pg",
        primary: "emu-gwe-pg-primary",
        secondary: ("emu-gwe-pg-secondary", REGION),
        adopts_primary: true,
    },
];

/// Assert the shape of the rule on ONE envelope that reports a global database: it publishes a
/// writer endpoint, and that endpoint is an ADDRESS this emulator answers on rather than a name
/// announced beneath a zone or in one AWS serves, carrying no port of its own
/// ([`assert_own_endpoint_host`], the one reading this service's endpoint members are held to).
///
/// Answers the endpoint, so a caller can hold two envelopes to the same value.
fn assert_publishes_an_own_address(case: &str, what: &str, envelope: &str) -> String {
    let endpoint = optional_text(envelope, "Endpoint").unwrap_or_else(|| {
        panic!(
            "case {case:?}: {what}: a global database publishes a writer endpoint, got \
             {envelope}"
        )
    });
    assert_own_endpoint_host(case, &format!("global writer ({what})"), &endpoint);
    endpoint
}

/// One call of a row, ADDRESSED to the endpoint that row's client is configured with and
/// signed for `region`.
async fn call_row(
    router: &MultiServiceRouter,
    row: &EndpointCase,
    region: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    expect_ok(
        row.case,
        call_addressed_to(router, row.endpoint, region, action, params).await,
    )
}

/// `CreateDBCluster` in `region`, joining the global database `global` when one is named.
async fn create_cluster(
    router: &MultiServiceRouter,
    row: &EndpointCase,
    region: &str,
    identifier: &str,
    global: Option<&str>,
) -> String {
    let mut params: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", identifier.to_string()),
        ("Engine", row.engine.to_string()),
    ];
    if let Some(global) = global {
        params.push(("GlobalClusterIdentifier", global.to_string()));
    }
    call_row(router, row, region, "CreateDBCluster", &params).await
}

/// The global database of `row`, read back through `DescribeGlobalClusters` under
/// `identifier`.
async fn described_global(
    router: &MultiServiceRouter,
    row: &EndpointCase,
    identifier: &str,
) -> String {
    call_row(
        router,
        row,
        REGION,
        "DescribeGlobalClusters",
        &[("GlobalClusterIdentifier", identifier.to_string())],
    )
    .await
}

/// The DB cluster `identifier` in `region`, read back through `DescribeDBClusters` — the
/// envelope whose own `Endpoint` the global database's has to agree with.
async fn described_cluster(
    router: &MultiServiceRouter,
    row: &EndpointCase,
    region: &str,
    identifier: &str,
) -> String {
    call_row(
        router,
        row,
        region,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier.to_string())],
    )
    .await
}

/// `RemoveFromGlobalCluster`, detaching the member `db_cluster` names.
async fn detach(router: &MultiServiceRouter, row: &EndpointCase, db_cluster: &str) -> String {
    call_row(
        router,
        row,
        REGION,
        "RemoveFromGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("DbClusterIdentifier", db_cluster.to_string()),
        ],
    )
    .await
}

/// RULE: a global database publishes the address this emulator answers the writer in its
/// current primary cluster at — the address that primary publishes for its own writer endpoint
/// — on the create, the read, the modify and the detach alike, and the address this emulator
/// was reached at while it holds no primary at all.
#[tokio::test]
async fn the_writer_endpoint_is_the_address_the_primary_cluster_is_answered_at() {
    for row in ENDPOINT_CASES {
        let case = row.case;
        let router = emulator();
        let primary_arn = cluster_arn(REGION, row.primary);
        let (secondary, secondary_region) = row.secondary;

        if row.adopts_primary {
            // The cluster exists first and the global database adopts it as its primary, so
            // the endpoint it publishes from its create onwards is that cluster's own.
            let created_cluster = create_cluster(&router, row, REGION, row.primary, None).await;
            let created = call_row(
                &router,
                row,
                REGION,
                "CreateGlobalCluster",
                &[
                    ("GlobalClusterIdentifier", row.global.to_string()),
                    ("SourceDBClusterIdentifier", row.primary.to_string()),
                ],
            )
            .await;
            let published =
                assert_publishes_an_own_address(case, "the create that adopts a primary", &created);
            assert_eq!(
                published,
                text(&created_cluster, "Endpoint"),
                "case {case:?}: the global writer endpoint must be the address the primary's own \
                 writer endpoint publishes, got {created}"
            );
        } else {
            // "You can create a global database that is initially empty": it holds no member
            // cluster, and it publishes the address this emulator was reached at — the one
            // address this process answers on — all the same.
            let created = call_row(
                &router,
                row,
                REGION,
                "CreateGlobalCluster",
                &[
                    ("GlobalClusterIdentifier", row.global.to_string()),
                    ("Engine", row.engine.to_string()),
                ],
            )
            .await;
            let empty = assert_publishes_an_own_address(
                case,
                "the create of an empty global database",
                &created,
            );
            let read_back = described_global(&router, row, row.global).await;
            assert_eq!(
                optional_text(&read_back, "Endpoint").as_deref(),
                Some(empty.as_str()),
                "case {case:?}: the read of an empty global database publishes that same \
                 address, got {read_back}"
            );
            create_cluster(&router, row, REGION, row.primary, Some(row.global)).await;
        }

        // Whichever create path it came through, the global database now holds a primary, and
        // what it publishes is the address that primary's writer plane is answered at.
        let primary_endpoint = text(
            &described_cluster(&router, row, REGION, row.primary).await,
            "Endpoint",
        );
        let read_back = described_global(&router, row, row.global).await;
        let published = assert_publishes_an_own_address(case, "with one member", &read_back);
        assert_eq!(
            published, primary_endpoint,
            "case {case:?}: the global writer endpoint must be its primary's own writer address, \
             got {read_back}"
        );
        // The MUTATION envelope agrees with the read: a caller re-reading its endpoint from
        // the modify's answer gets the same address.
        let modified = call_row(
            &router,
            row,
            REGION,
            "ModifyGlobalCluster",
            &[
                ("GlobalClusterIdentifier", row.global.to_string()),
                ("DeletionProtection", "false".to_string()),
            ],
        )
        .await;
        assert_eq!(
            optional_text(&modified, "Endpoint").as_deref(),
            Some(published.as_str()),
            "case {case:?}: the modify envelope must publish the same address, got {modified}"
        );

        // A SECONDARY joining leaves the writer where it is: the endpoint still names the
        // primary's plane, not the secondary's.
        let joined_secondary =
            create_cluster(&router, row, secondary_region, secondary, Some(row.global)).await;
        assert!(
            !text(&joined_secondary, "Endpoint").is_empty(),
            "case {case:?}: the secondary must publish an address of its own too, got \
             {joined_secondary}"
        );
        let with_two = described_global(&router, row, row.global).await;
        assert_eq!(
            optional_text(&with_two, "Endpoint").as_deref(),
            Some(published.as_str()),
            "case {case:?}: a secondary joining must not move the writer endpoint, got {with_two}"
        );
        let detached = detach(&router, row, &cluster_arn(secondary_region, secondary)).await;
        assert_eq!(
            optional_text(&detached, "Endpoint").as_deref(),
            Some(published.as_str()),
            "case {case:?}: detaching a secondary must not move the writer endpoint, got \
             {detached}"
        );
        // Its last member leaving leaves no writer plane to point at, so the global database
        // falls back to the address this emulator is reached at — still an address of this
        // process, and still no name of its own composing.
        let emptied = detach(&router, row, &primary_arn).await;
        let after_detach =
            assert_publishes_an_own_address(case, "after its last member left", &emptied);
        assert_eq!(
            optional_text(&described_global(&router, row, row.global).await, "Endpoint").as_deref(),
            Some(after_detach.as_str()),
            "case {case:?}: the read after the detach publishes the same address, got {emptied}"
        );

        // A RENAME changes no address: the endpoint is where the writer is answered, not a
        // name read off the identifier the global database is addressed by.
        let renamed_to = format!("{}-renamed", row.global);
        let renamed = call_row(
            &router,
            row,
            REGION,
            "ModifyGlobalCluster",
            &[
                ("GlobalClusterIdentifier", row.global.to_string()),
                ("NewGlobalClusterIdentifier", renamed_to.clone()),
            ],
        )
        .await;
        assert_eq!(
            optional_text(&renamed, "Endpoint").as_deref(),
            Some(after_detach.as_str()),
            "case {case:?}: a rename moves no address, got {renamed}"
        );
        let after_rename = described_global(&router, row, &renamed_to).await;
        assert_eq!(
            optional_text(&after_rename, "Endpoint").as_deref(),
            Some(after_detach.as_str()),
            "case {case:?}: the read after the rename publishes the same address, got \
             {after_rename}"
        );
    }
}

/// RULE: the endpoint "always points to the writer DB instance in the current primary cluster",
/// so a promotion that makes a secondary the primary moves it onto THAT cluster's writer plane —
/// which is also the member `GlobalClusterMember$IsWriter` marks.
#[tokio::test]
async fn a_promotion_moves_the_endpoint_onto_the_new_primarys_writer_plane() {
    let row = &EndpointCase {
        case: "a switchover between two members",
        engine: "aurora-mysql",
        endpoint: "https://127.0.0.1:9297/",
        global: "emu-gwe-switchover",
        primary: "emu-gwe-switchover-primary",
        secondary: ("emu-gwe-switchover-secondary", REGION),
        adopts_primary: false,
    };
    let case = row.case;
    let router = emulator();
    let secondary = row.secondary.0;

    let created = call_row(
        &router,
        row,
        REGION,
        "CreateGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("Engine", row.engine.to_string()),
        ],
    )
    .await;
    assert_publishes_an_own_address(case, "the create", &created);
    create_cluster(&router, row, REGION, row.primary, Some(row.global)).await;
    create_cluster(&router, row, REGION, secondary, Some(row.global)).await;

    // A secondary that is not running yet cannot take over the writes, so the promotion
    // waits for the CONDITION the service owes it: the secondary reporting `available`.
    let probe = [("DBClusterIdentifier", secondary)];
    poll_until(
        case,
        "the secondary to become available",
        || call(&router, "DescribeDBClusters", &probe),
        |_, body| text(body, "Status") == "available",
    )
    .await;

    let promoted = call_row(
        &router,
        row,
        REGION,
        "SwitchoverGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("TargetDbClusterIdentifier", cluster_arn(REGION, secondary)),
        ],
    )
    .await;
    assert_eq!(
        texts(&promoted, "DBClusterArn").first().map(String::as_str),
        Some(cluster_arn(REGION, secondary).as_str()),
        "case {case:?}: the promoted cluster must be the global database's writer, got {promoted}"
    );
    let moved = assert_publishes_an_own_address(case, "the promotion", &promoted);
    let new_primary = text(
        &described_cluster(&router, row, REGION, secondary).await,
        "Endpoint",
    );
    assert_eq!(
        moved, new_primary,
        "case {case:?}: the promotion must point the endpoint at the new primary's writer \
         address, got {promoted}"
    );
    let read_back = described_global(&router, row, row.global).await;
    assert_eq!(
        optional_text(&read_back, "Endpoint").as_deref(),
        Some(moved.as_str()),
        "case {case:?}: the read after the promotion publishes the same address, got {read_back}"
    );
}

/// RULE: the endpoint a global database publishes is an ADDRESS a client dials — this emulator
/// answers the writer in its primary cluster there, so the pair it forms with that cluster's own
/// `Port` ("the port that the database engine is listening on", the only port either shape
/// carries) opens a session on that writer.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_published_writer_endpoint_reaches_the_writer_in_the_primary_cluster() {
    let row = &EndpointCase {
        case: "the writer of the primary cluster of a global database",
        engine: "aurora-postgresql",
        endpoint: "https://127.0.0.1:9297/",
        global: "emu-gwe-dialled",
        primary: "emu-gwe-dialled-primary",
        secondary: ("emu-gwe-dialled-secondary", REGION),
        adopts_primary: false,
    };
    let case = row.case;
    let router = emulator();

    let created = call_row(
        &router,
        row,
        REGION,
        "CreateGlobalCluster",
        &[
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("Engine", row.engine.to_string()),
        ],
    )
    .await;
    assert_publishes_an_own_address(case, "the create", &created);
    // The primary carries the credentials a session on the global writer endpoint is admitted
    // against: an Aurora member's password "is managed by the DB cluster".
    call_row(
        &router,
        row,
        REGION,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", row.primary.to_string()),
            ("Engine", row.engine.to_string()),
            ("GlobalClusterIdentifier", row.global.to_string()),
            ("DatabaseName", DATABASE.to_string()),
            ("MasterUsername", MASTER_USER.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ],
    )
    .await;
    // A cluster still coming up refuses a session exactly as the real one does, so the dial
    // waits for the CONDITION the service owes: the primary reporting `available`.
    let probe = [("DBClusterIdentifier", row.primary)];
    let (settled, _polls) = poll_until(
        case,
        "the primary to become available",
        || call(&router, "DescribeDBClusters", &probe),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    let port: u16 = text(&settled, "Port")
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: the primary publishes a port, got {settled}"));
    // The address the global database publishes NOW that it holds a primary, which is what a
    // client reads out of the global-database envelope and dials.
    let published = assert_publishes_an_own_address(
        case,
        "the global database with a primary",
        &described_global(&router, row, row.global).await,
    );

    let mut session = login(case, Wire::Postgres, &published, port, DATABASE).await;
    session
        .run(
            case,
            "CREATE TABLE global_writer (id integer PRIMARY KEY, note varchar(64))",
        )
        .await;
    session
        .run(
            case,
            "INSERT INTO global_writer (id, note) VALUES (1, 'wrote through the global endpoint')",
        )
        .await;
    let read = session
        .run(case, "SELECT note FROM global_writer WHERE id = 1")
        .await;
    assert_eq!(
        read.only(),
        Some("wrote through the global endpoint"),
        "case {case:?}: expected the row the session on {published:?} wrote, got {read:?}"
    );
}
