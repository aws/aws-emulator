// SPDX-License-Identifier: CC0-1.0

//! What an event source mapping on an Amazon MSK cluster commits when the CONSUMER GROUP it
//! reads the cluster as is one another consumer of that cluster already holds.
//!
//! RULE: a consumer group holds MANY members — a group's coordinator admits every consumer that
//! joins it, which is what a group IS — and the position a member commits is the group's. So a
//! mapping whose `AmazonManagedKafkaEventSourceConfig$ConsumerGroupId` names a group another
//! consumer already holds is admitted into that group BESIDE it and commits the position it has
//! handled there, where every other reader of the group sees it ("Lambda reads items from the
//! event source and invokes the function"): the records it delivers and the offsets it commits
//! are the same whether the group was empty or already held a member. A mapping whose offsets
//! never reach its group is a consumer whose progress no client can observe — the group reports
//! nothing committed while the records have in fact been handled.
//!
//! The rows differ along what the rule generalises over: WHO already holds the group when the
//! mapping's poller joins it (another mapping of the same cluster reading another topic in the
//! same group, and a client that joined the group over the brokers' own `JoinGroup`/`SyncGroup`),
//! and how many partitions the topic each mapping reads has.
//!
//! Every verdict is computed from what the HANDLER was handed — the sink items it wrote through
//! the SDK the runtime supplies — and from what the GROUP COORDINATOR answers an `OffsetFetch`,
//! which is where every other consumer of that group sees how far each member has got. The
//! records are produced over the Apache Kafka endpoint the cluster itself published.
//!
//! Nothing here waits for a span of wall clock: every observation is a CONDITION looked at again
//! under a generous deadline — the sink holding the records, the group reporting the positions it
//! has committed, and the group reporting the members it holds — so a loaded host delays a case
//! instead of failing it.

use std::time::Instant;

use bytes::Bytes;
use kafka_protocol::messages::{
    join_group_request::JoinGroupRequestProtocol, sync_group_request::SyncGroupRequestAssignment,
    ApiKey, DescribeGroupsRequest, DescribeGroupsResponse, GroupId, JoinGroupRequest,
    JoinGroupResponse, SyncGroupRequest, SyncGroupResponse,
};
use kafka_protocol::protocol::StrBytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{allow, given_role, logs_only};
use crate::event_source_mappings::{create_running_function_as, LOOK_AGAIN};
use crate::msk_event_source_mapping_delivery::given_cluster;
use crate::msk_mapping_catch_up_and_header_bytes::{
    committed, committed_reaching, emulator, given_enabled, given_table, handler_source,
    published_bootstrap, sent, sink_holding, Client, Sent, BUDGET, CLUSTER_ARN_VARIABLE,
    CLUSTER_READS, FUNCTION_TIMEOUT, SINK_TABLE_VARIABLE, SINK_WRITES, TRIM_HORIZON,
};

/// The `BatchSize` each mapping below reads with: "the maximum number of records in each batch
/// that Lambda pulls from your stream or queue".
const BATCH_SIZE: usize = 10;

/// The protocol a consumer joins a group with, and the assignor it names: the pair Apache Kafka's
/// own consumer sends in a `JoinGroup` (`protocol_type` "consumer", one protocol named "range").
const CONSUMER_PROTOCOL: &str = "consumer";
/// See [`CONSUMER_PROTOCOL`].
const RANGE_ASSIGNOR: &str = "range";

/// The session and rebalance windows the wire client below states, in milliseconds. Generous
/// rather than tight: the member must still hold the group while the mapping is polling, and no
/// row here tests a session timing out, so nothing about the test turns on how fast the host is.
const SESSION_TIMEOUT_MS: i32 = 300_000;

/// One record a row produces: its own value, in the one partition named, under the case it
/// belongs to.
fn record(case: &str, partition: i32, value: &str) -> Sent {
    sent(case, partition, None, Some(value.as_bytes()), &[])
}

/// Stand the pipeline up: a cluster, the topics `topics` names (each with its own partition
/// count) created over the brokers' own admin protocol, a sink table and a function whose handler
/// writes one item per delivered record — answered as the client dialled at the address the
/// cluster published, the sink table's name and the function's name.
async fn given_pipeline(
    router: &MultiServiceRouter,
    case: &str,
    slug: &str,
    topics: &[(&str, i32)],
) -> (String, Client, String, String) {
    let cluster = given_cluster(router, case, &format!("{slug}-cluster")).await;
    let address = published_bootstrap(router, case, &cluster).await;
    let mut client = Client::dial(case, &address).await;
    for (topic, partitions) in topics {
        client.create_topic(case, topic, *partitions).await;
    }
    for (topic, partitions) in topics {
        client
            .await_topic(case, topic, *partitions as usize)
            .await;
    }
    let table = format!("{slug}-sink");
    let function = format!("{slug}-fn");
    let table_arn = given_table(router, case, &table).await;
    // The grants a client gives this pipeline: the reads AWS's own managed policy for an
    // MSK-triggered function grants Lambda on the cluster, and the ONE write the handler makes.
    let role = given_role(
        router,
        case,
        &format!("{slug}-role"),
        Some(json!([
            logs_only(),
            allow("kafka", &CLUSTER_READS, &cluster),
            allow("dynamodb", &SINK_WRITES, &table_arn),
        ])),
    )
    .await;
    create_running_function_as(
        router,
        case,
        &function,
        &role,
        &handler_source(),
        FUNCTION_TIMEOUT,
        &json!({
            SINK_TABLE_VARIABLE: table.clone(),
            CLUSTER_ARN_VARIABLE: cluster.clone(),
        }),
    )
    .await;
    (cluster, client, table, function)
}

/// The create body of a mapping on `topic` of `cluster` reading the cluster as the group `group`.
fn mapping_body(cluster: &str, topic: &str, function: &str, group: &str) -> Value {
    json!({
        "FunctionName": function,
        "EventSourceArn": cluster,
        "Topics": [topic],
        "StartingPosition": TRIM_HORIZON,
        "BatchSize": BATCH_SIZE,
        "Enabled": true,
        "AmazonManagedKafkaEventSourceConfig": { "ConsumerGroupId": group },
    })
}

/// Produce one record to each partition of `topic`, answering the coordinates
/// (`<topic>-<partition>#<offset>`) the sink items the handler writes are keyed by.
async fn produce_one_per_partition(
    client: &mut Client,
    case: &str,
    topic: &str,
    partitions: i32,
) -> Vec<String> {
    let mut coordinates = Vec::new();
    for partition in 0..partitions {
        let value = format!("{topic}-{partition}-record");
        let produced = record(case, partition, &value);
        let offset = client
            .produce(case, topic, partition, &[&produced])
            .await;
        coordinates.push(format!("{topic}-{partition}#{offset}"));
    }
    coordinates
}

/// Join the group `group` over the brokers' own protocol and complete the rebalance that join
/// starts, as a consumer that joins a group does: `JoinGroup` names the protocol the group runs
/// and `SyncGroup` states the assignment this member — the generation's leader, since it is the
/// only one to have rejoined — computed for itself. The member it joined as is answered.
async fn wire_member(client: &mut Client, case: &str, group: &str) -> String {
    let joined: JoinGroupResponse = client
        .call(
            case,
            ApiKey::JoinGroup,
            5,
            &JoinGroupRequest::default()
                .with_group_id(GroupId(StrBytes::from_string(group.to_string())))
                .with_session_timeout_ms(SESSION_TIMEOUT_MS)
                .with_rebalance_timeout_ms(SESSION_TIMEOUT_MS)
                .with_member_id(StrBytes::from_static_str(""))
                .with_protocol_type(StrBytes::from_static_str(CONSUMER_PROTOCOL))
                .with_protocols(vec![JoinGroupRequestProtocol::default()
                    .with_name(StrBytes::from_static_str(RANGE_ASSIGNOR))
                    .with_metadata(Bytes::new())]),
        )
        .await;
    assert_eq!(
        joined.error_code, 0,
        "case {case:?}: a client must be able to join the group {group:?}, got error {}",
        joined.error_code
    );
    let member = joined.member_id.to_string();
    let synced: SyncGroupResponse = client
        .call(
            case,
            ApiKey::SyncGroup,
            3,
            &SyncGroupRequest::default()
                .with_group_id(GroupId(StrBytes::from_string(group.to_string())))
                .with_generation_id(joined.generation_id)
                .with_member_id(StrBytes::from_string(member.clone()))
                .with_assignments(vec![SyncGroupRequestAssignment::default()
                    .with_member_id(StrBytes::from_string(member.clone()))
                    .with_assignment(Bytes::new())]),
        )
        .await;
    assert_eq!(
        synced.error_code, 0,
        "case {case:?}: the member {member:?} must complete its sync, got error {}",
        synced.error_code
    );
    member
}

/// RULE: two mappings of one cluster reading it as the SAME consumer group are both members of
/// that group, so each of them delivers the records of the topic it reads and commits the
/// position it has handled into that one group — the second mapping's offsets reach the group
/// exactly as the first one's do.
///
/// The two mappings differ along what the rule generalises over: how many partitions the topic
/// each of them reads has (one, and three), and which of them joined the group first.
#[tokio::test]
async fn two_mappings_sharing_one_consumer_group_both_commit_into_it() {
    let case = "two mappings sharing one consumer group";
    let group = "msk-shared-group";
    let first_topic = "msk-shared-first";
    let second_topic = "msk-shared-second";
    let first_partitions = 1;
    let second_partitions = 3;
    let router = emulator();
    let (cluster, mut client, table, function) = given_pipeline(
        &router,
        case,
        "msk-shared",
        &[
            (first_topic, first_partitions),
            (second_topic, second_partitions),
        ],
    )
    .await;

    // The mapping that joins the group FIRST, and the one that joins a group a member already
    // holds — the case this rule is about.
    given_enabled(
        &router,
        case,
        &mapping_body(&cluster, first_topic, &function, group),
    )
    .await;
    given_enabled(
        &router,
        case,
        &mapping_body(&cluster, second_topic, &function, group),
    )
    .await;

    // The ONE client action: the records are produced where a Kafka client produces them.
    let mut wanted = produce_one_per_partition(&mut client, case, first_topic, first_partitions)
        .await;
    wanted.extend(
        produce_one_per_partition(&mut client, case, second_topic, second_partitions).await,
    );
    let held = sink_holding(&router, case, &table, &wanted).await;
    let delivered: Vec<&String> = held.keys().collect();
    assert!(
        wanted.iter().all(|key| held.contains_key(key)),
        "case {case:?}: both mappings must deliver the records of their own topic, expected \
         {wanted:?}, got {delivered:?}"
    );

    // A committed offset is the one a consumer reads FROM next, so a member that has handled the
    // one record of a partition commits 1 for it — and BOTH mappings' positions are in the one
    // group, which is where every other consumer of it reads them.
    for (topic, partitions) in [
        (first_topic, first_partitions),
        (second_topic, second_partitions),
    ] {
        let wanted: Vec<Option<i64>> = (0..partitions).map(|_| Some(1)).collect();
        committed_reaching(&mut client, case, group, topic, &wanted).await;
    }
}

/// RULE: a mapping whose consumer group a CLIENT of the cluster already holds — one that joined
/// over the brokers' own protocol and is holding its membership — is admitted into that group
/// beside it, delivers its topic's records and commits the position it handled into the group,
/// which still holds the client's own member.
#[tokio::test]
async fn a_mapping_joins_a_group_a_wire_consumer_already_holds() {
    let case = "a mapping sharing a group with a wire consumer";
    let group = "msk-wire-held-group";
    let topic = "msk-wire-held-topic";
    let partitions = 2;
    let router = emulator();
    let (cluster, mut client, table, function) =
        given_pipeline(&router, case, "msk-wire-held", &[(topic, partitions)]).await;

    // A consumer of the cluster joins the group and holds its membership throughout.
    let member = wire_member(&mut client, case, group).await;

    given_enabled(
        &router,
        case,
        &mapping_body(&cluster, topic, &function, group),
    )
    .await;
    let wanted = produce_one_per_partition(&mut client, case, topic, partitions).await;
    let held = sink_holding(&router, case, &table, &wanted).await;
    assert!(
        wanted.iter().all(|key| held.contains_key(key)),
        "case {case:?}: the mapping must deliver its topic's records, expected {wanted:?}, got \
         {:?}",
        held.keys().collect::<Vec<&String>>()
    );
    let wanted_offsets: Vec<Option<i64>> = (0..partitions).map(|_| Some(1)).collect();
    committed_reaching(&mut client, case, group, topic, &wanted_offsets).await;

    // The client's own member is still the group's, and the mapping's consumer is a member of it
    // beside it: a consumer joining a group takes nobody out of it, and the group reports every
    // member it holds. The membership is a CONDITION looked at again rather than one reading
    // taken at an instant of this suite's choosing ([`group_holding_beside`]), so a host that
    // gets the mapping's consumer into the group later delays this case instead of failing it.
    let members = group_holding_beside(&mut client, case, group, &member).await;
    assert!(
        members.contains(&member),
        "case {case:?}: the group must still hold the client's own member {member:?}, got \
         {members:?}"
    );
    assert!(
        members.len() >= 2,
        "case {case:?}: the group must report the mapping's consumer beside the client's member, \
         got {members:?} (positions {:?})",
        committed(&mut client, case, group, topic, partitions).await
    );
}

/// Wait until the group `group` reports the member `held` AND at least one member beside it,
/// answering every member it holds.
///
/// What the group holds is the membership its consumers keep renewing, so the condition is
/// looked at again under a generous deadline rather than read once: nothing here turns on how
/// fast the host runs the poller whose consumer joins the group, and the assertions the caller
/// makes are on the membership this answers.
async fn group_holding_beside(
    client: &mut Client,
    case: &str,
    group: &str,
    held: &str,
) -> Vec<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let members = group_members(client, case, group).await;
        if members.iter().any(|member| member == held) && members.len() >= 2 {
            return members;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group {group:?} must hold the client's own member {held:?} and \
             the mapping's consumer beside it, got {members:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The member ids the group `group` reports, as the coordinator answers a `DescribeGroups` —
/// which is where an operator tool sees who is consuming as that group.
async fn group_members(client: &mut Client, case: &str, group: &str) -> Vec<String> {
    let described: DescribeGroupsResponse = client
        .call(
            case,
            ApiKey::DescribeGroups,
            3,
            &DescribeGroupsRequest::default()
                .with_groups(vec![GroupId(StrBytes::from_string(group.to_string()))]),
        )
        .await;
    described
        .groups
        .iter()
        .filter(|described| described.group_id.0.as_str() == group)
        .flat_map(|described| {
            described
                .members
                .iter()
                .map(|member| member.member_id.to_string())
        })
        .collect()
}
