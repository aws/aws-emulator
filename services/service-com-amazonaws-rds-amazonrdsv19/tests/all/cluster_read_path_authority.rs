// SPDX-License-Identifier: CC0-1.0

//! WHAT a client dials a DB cluster's READ path at, published by the control plane alone.
//!
//! The rule under test, one level above any one cluster: an endpoint member a client DIALS
//! publishes the AUTHORITY the plane behind it is answered at. A cluster whose own engine wire
//! this emulator serves is answered on TWO sockets over one volume — the write path's and a
//! read-only one ([`crate::read_only_engine_endpoints`]) — while the modelled envelope carries
//! ONE `Port` ("the port that the database engine is listening on"), which names the write
//! path's socket. So `DBCluster$ReaderEndpoint` carries the read path's own port beside the one
//! host both sockets are bound on: a reader member a client cannot open a session on would be
//! no reader endpoint at all, and one that resolved to the WRITE path would have the writes it
//! is supposed to refuse taken instead.
//!
//! What this suite drives is therefore ONLY what the control plane published: the reader member
//! and, where it carries no port of its own, the cluster's `Port`. A stock driver splits a
//! `host:port` authority exactly that way, and a cluster whose plane is answered at ONE socket
//! for both paths (or at none of this emulator's) keeps a member with no port — the contrast
//! rows below.
//!
//! The rows span what the rule generalises over: both wires this emulator speaks (PostgreSQL
//! and MySQL), both cluster types that get a listener (an Aurora cluster and a Multi-AZ DB
//! cluster), a cluster holding no member instance at all (the read path exists whatever the
//! membership is), and a cluster this emulator answers NO plane for, which publishes the name
//! AWS publishes and no port anywhere but in `Port`.

use crate::db_clusters::{dialable_endpoint, describe_one, split_authority, the_cluster};
use crate::db_instance_engine_endpoint::{
    wire_login, Wire, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, emulator_with_engine, expect_ok, text, wait_for_settle};

/// One cluster of the table.
struct Row {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// The wire a session on the cluster's endpoints speaks, or `None` for a cluster this
    /// emulator answers no data plane for.
    wire: Option<Wire>,
    /// The parameters the create adds beyond the identifier, engine, database and master user.
    extra: &'static [(&'static str, &'static str)],
}

/// The database the rows create and open their sessions in.
const DATABASE: &str = "appdb";

/// The four settings a Multi-AZ DB cluster is required to be created with, with an `Iops`
/// inside the documented ratio of the allocated storage — the same four the sibling cluster
/// suites use.
const MULTI_AZ_SETTINGS: &[(&str, &str)] = &[
    ("AllocatedStorage", "400"),
    ("DBClusterInstanceClass", "db.m5d.large"),
    ("Iops", "3000"),
    ("StorageType", "gp3"),
];

const ROWS: &[Row] = &[
    Row {
        case: "an Aurora PostgreSQL cluster holding no member",
        identifier: "emu-readauth-apg",
        engine: "aurora-postgresql",
        wire: Some(Wire::Postgres),
        extra: &[],
    },
    Row {
        case: "an Aurora MySQL cluster holding no member",
        identifier: "emu-readauth-amy",
        engine: "aurora-mysql",
        wire: Some(Wire::MySql),
        extra: &[],
    },
    Row {
        case: "a Multi-AZ DB cluster, the other cluster type",
        identifier: "emu-readauth-multiaz",
        engine: "postgres",
        wire: Some(Wire::Postgres),
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        case: "a Multi-AZ DB cluster on the other wire",
        identifier: "emu-readauth-multiaz-my",
        engine: "mysql",
        wire: Some(Wire::MySql),
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        // The contrast row: this emulator speaks no graph protocol, so the cluster gets no
        // listener and keeps the names AWS publishes for it — neither of which carries a port.
        case: "a cluster whose wire this emulator serves nothing for",
        identifier: "emu-readauth-neptune",
        engine: "neptune",
        wire: None,
        extra: &[],
    },
];

/// Create the row's cluster and answer with the envelope the create published.
async fn create(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> String {
    let mut params: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
    ];
    if row.wire.is_some() {
        // The engines whose wire this emulator serves take a database and a master user, which
        // the sessions below log in as. A graph cluster admits neither.
        params.push(("DatabaseName", DATABASE.to_string()));
        params.push(("MasterUsername", MASTER_USER.to_string()));
        params.push(("MasterUserPassword", MASTER_PASSWORD.to_string()));
    }
    params.extend(
        row.extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    the_cluster(
        row.case,
        &expect_ok(row.case, call(router, "CreateDBCluster", &params).await),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clusters_reader_member_publishes_the_authority_its_read_path_is_answered_at() {
    let (router, engine) = emulator_with_engine();
    for row in ROWS {
        let created = create(&router, row).await;
        // A client connects once the cluster reports `available`, which the clock makes due.
        wait_for_settle();
        let settled = describe_one(&router, row.case, row.identifier).await;
        for member in ["Endpoint", "ReaderEndpoint", "Port"] {
            assert_eq!(
                text(&settled, member),
                text(&created, member),
                "case {:?}: the {member} the create published must be the one the describe \
                 reports",
                row.case
            );
        }
        let writer = text(&settled, "Endpoint");
        let reader = text(&settled, "ReaderEndpoint");
        let published_port = text(&settled, "Port");
        let port: u16 = published_port.parse().unwrap_or_else(|_| {
            panic!(
                "case {:?}: expected the port the engine listens on, got {published_port:?}",
                row.case
            )
        });
        assert!(
            port != 0,
            "case {:?}: expected a port a client can dial, got {port}",
            row.case
        );
        // The WRITE path's member leaves its port to `Port`, which names its socket, whatever
        // plane answers the cluster.
        assert_eq!(
            split_authority(&writer).1,
            None,
            "case {:?}: <Endpoint> leaves the port to <Port>, got {writer:?}",
            row.case
        );
        // Whatever the plane, the two members are DISTINCT: a client that cannot tell the read
        // path from the write path cannot split its reads at all.
        assert_ne!(
            writer, reader,
            "case {:?}: the read path must be told apart from the write path, got {writer:?} \
             for both",
            row.case
        );

        let Some(wire) = row.wire else {
            // A cluster this emulator answers no plane for keeps the pair AWS publishes: two
            // minted names, told apart by the role label alone and carrying no port either.
            assert_eq!(
                split_authority(&reader).1,
                None,
                "case {:?}: an unserved cluster's <ReaderEndpoint> carries no port, got \
                 {reader:?}",
                row.case
            );
            assert_eq!(
                reader,
                writer.replacen(".cluster-", ".cluster-ro-", 1),
                "case {:?}: expected the reader name AWS publishes beside {writer:?}, got \
                 {reader:?}",
                row.case
            );
            continue;
        };

        // The READ path's own socket, which the cluster's `Port` does not name: its port
        // travels in the reader member, beside the one host both of the cluster's sockets are
        // bound on.
        let reader_port =
            crate::db_clusters::cluster_reader_listener_port(&engine, row.case, row.identifier);
        let dialled = dialable_endpoint(&reader, port);
        assert_eq!(
            dialled,
            (writer.clone(), reader_port),
            "case {:?}: expected the authority the read-only listener is answered at \
             ({writer}:{reader_port}), got {reader:?}",
            row.case
        );
        assert_ne!(
            dialled.1, port,
            "case {:?}: the read path is a socket of its own, so the pair a client composes \
             from {reader:?} must not be the writer's, got port {port}",
            row.case
        );

        // And what a client DOES with the two published values: the writer's pair takes a
        // write, and the reader's pair — composed out of nothing but what the control plane
        // published — reads that row back and refuses to write.
        let mut writes = wire_login(row.case, wire, &writer, port, DATABASE).await;
        writes
            .query("CREATE TABLE ledger (id integer PRIMARY KEY, note varchar(64))")
            .await
            .unwrap_or_else(|refusal| {
                panic!(
                    "case {:?}: the writer's pair must take a table create, got {refusal:?}",
                    row.case
                )
            });
        writes
            .query("INSERT INTO ledger (id, note) VALUES (1, 'committed by the writer')")
            .await
            .unwrap_or_else(|refusal| {
                panic!(
                    "case {:?}: the writer's pair must take a row insert, got {refusal:?}",
                    row.case
                )
            });
        let mut reads = wire_login(row.case, wire, &dialled.0, dialled.1, DATABASE).await;
        let read_back = reads
            .value(row.case, "SELECT note FROM ledger WHERE id = 1")
            .await;
        assert_eq!(
            read_back, "committed by the writer",
            "case {:?}: expected the published reader pair to read the writer's committed row, \
             got {read_back:?}",
            row.case
        );
        let refusal = reads
            .query("INSERT INTO ledger (id, note) VALUES (2, 'from the reader')")
            .await
            .err()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: a write on the published reader pair must be refused — that \
                     pair is the read-only plane's",
                    row.case
                )
            });
        assert!(
            !refusal.code.is_empty() && !refusal.message.is_empty(),
            "case {:?}: expected the engine's own refusal of a write on the read path, got \
             {refusal:?}",
            row.case
        );
        // Nothing of that refused write reached the volume the writer committed to.
        let rows = reads.value(row.case, "SELECT count(*) FROM ledger").await;
        assert_eq!(
            rows, "1",
            "case {:?}: expected the refused write to have changed nothing, got {rows:?} rows",
            row.case
        );
    }
}
