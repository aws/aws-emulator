// SPDX-License-Identifier: CC0-1.0

//! The `FleetAttributes` contract, over the wire: what the service decides for a fleet
//! the request left unset, that create and describe report the SAME record, that every
//! ARN it mints names the owning account, that `UpdateFleetAttributes` is persisted, and
//! that a deleted fleet stops being reported.
//!
//! Beside those, the fleet's remote locations and the EVENT LOG the fleet keeps of every
//! change this service makes to it and to those locations, which `DescribeFleetEvents`
//! reports.
//!
//! The harness (`GameLift`, `REGION`, `gamelift_arn`, `wait_for_due_transitions`) is the
//! one `hosting_loop` already drives the production dispatch path with.

use serde_json::{json, Value};

use super::hosting_loop::{
    anywhere_fleet, create_fleet, ec2_fleet, error_code, error_message, gamelift_arn,
    wait_for_due_transitions, GameLift, REGION,
};

/// The custom location every Anywhere fleet in this suite is deployed to, which
/// `CreateFleet` requires for that compute type.
const CUSTOM_LOCATION: &str = "custom-attributes";

/// The `FleetAttributes` `DescribeFleetAttributes` reports for one fleet.
async fn describe_fleet(gamelift: &GameLift, fleet_id: &str) -> Value {
    let described = gamelift
        .ok("DescribeFleetAttributes", json!({"FleetIds": [fleet_id]}))
        .await;
    described["FleetAttributes"][0].clone()
}

/// A member the request leaves unset is decided by the service, stored on the fleet, and
/// reported by every projection of it: `CreateFleet`'s response and `DescribeFleetAttributes`
/// carry the same record.
///
/// The values a row sets are drawn from the modelled enums — `CertificateType`
/// (DISABLED | GENERATED) and `PlayerGatewayMode` (DISABLED | ENABLED | REQUIRED), from
/// `smithy_query shape=CertificateType,PlayerGatewayMode` — so each enum is exercised on
/// values beyond the defaults, and the rows differ in compute type, in which members the
/// request sets and in the size of `MetricGroups`.
#[tokio::test]
async fn fleet_attributes_defaults_are_decided_once_and_reported_by_every_read() {
    struct Case {
        label: &'static str,
        request: Value,
        certificate_type: &'static str,
        metric_groups: Value,
        player_gateway_mode: &'static str,
    }

    let cases = vec![
        Case {
            label: "Anywhere, nothing set",
            request: anywhere_fleet("defaults-anywhere", &[CUSTOM_LOCATION]),
            certificate_type: "DISABLED",
            metric_groups: json!(["default"]),
            player_gateway_mode: "DISABLED",
        },
        Case {
            label: "EC2, nothing set",
            request: ec2_fleet("defaults-ec2"),
            certificate_type: "DISABLED",
            metric_groups: json!(["default"]),
            player_gateway_mode: "DISABLED",
        },
        Case {
            label: "EC2 asking for a generated certificate",
            request: json!({
                "Name": "generated-certificate",
                "ComputeType": "EC2",
                "ScriptId": "script-attributes",
                "EC2InstanceType": "r6i.large",
                "CertificateConfiguration": {"CertificateType": "GENERATED"},
            }),
            certificate_type: "GENERATED",
            metric_groups: json!(["default"]),
            player_gateway_mode: "DISABLED",
        },
        Case {
            label: "Anywhere naming its own metric group",
            request: json!({
                "Name": "own-metric-group",
                "ComputeType": "ANYWHERE",
                "Locations": [{"Location": CUSTOM_LOCATION}],
                "MetricGroups": ["team-metrics"],
            }),
            certificate_type: "DISABLED",
            metric_groups: json!(["team-metrics"]),
            player_gateway_mode: "DISABLED",
        },
        Case {
            label: "Anywhere naming no metric group at all",
            request: json!({
                "Name": "no-metric-group",
                "ComputeType": "ANYWHERE",
                "Locations": [{"Location": CUSTOM_LOCATION}],
                "MetricGroups": [],
            }),
            certificate_type: "DISABLED",
            metric_groups: json!([]),
            player_gateway_mode: "DISABLED",
        },
        Case {
            label: "EC2 with player gateway enabled",
            request: json!({
                "Name": "player-gateway-enabled",
                "ComputeType": "EC2",
                "BuildId": "build-attributes",
                "EC2InstanceType": "c5.large",
                "PlayerGatewayMode": "ENABLED",
            }),
            certificate_type: "DISABLED",
            metric_groups: json!(["default"]),
            player_gateway_mode: "ENABLED",
        },
        Case {
            label: "Anywhere with player gateway required and a certificate",
            request: json!({
                "Name": "player-gateway-required",
                "ComputeType": "ANYWHERE",
                "Locations": [{"Location": CUSTOM_LOCATION}],
                "PlayerGatewayMode": "REQUIRED",
                "CertificateConfiguration": {"CertificateType": "GENERATED"},
                "MetricGroups": ["required-metrics"],
            }),
            certificate_type: "GENERATED",
            metric_groups: json!(["required-metrics"]),
            player_gateway_mode: "REQUIRED",
        },
    ];

    let gamelift = GameLift::new();
    for case in cases {
        let label = case.label;
        let created = gamelift.ok("CreateFleet", case.request.clone()).await;
        let attributes = created["FleetAttributes"].clone();
        let fleet_id = attributes["FleetId"]
            .as_str()
            .expect("CreateFleet must report a FleetId")
            .to_string();

        assert_eq!(
            attributes["CertificateConfiguration"],
            json!({"CertificateType": case.certificate_type}),
            "case {label:?}: CreateFleet must report the fleet's certificate configuration, got {}",
            attributes["CertificateConfiguration"]
        );
        assert_eq!(
            attributes["MetricGroups"], case.metric_groups,
            "case {label:?}: CreateFleet must report the fleet's metric group, got {}",
            attributes["MetricGroups"]
        );
        assert_eq!(
            attributes["PlayerGatewayMode"],
            json!(case.player_gateway_mode),
            "case {label:?}: CreateFleet must report the fleet's player gateway mode, got {}",
            attributes["PlayerGatewayMode"]
        );
        // `FleetAttributes$TerminationTime` is "a time stamp indicating when this data
        // object was terminated", so a fleet that has not been terminated reports none:
        // the member is served from the record, never invented.
        assert!(
            attributes["TerminationTime"].is_null(),
            "case {label:?}: a fleet that has not been terminated must report no TerminationTime, got {}",
            attributes["TerminationTime"]
        );

        // The describe path serves the SAME stored record, member for member. Read it
        // past the span the fleet-creation workflow is due on, so the only member the
        // clock may have moved — `Status`, which a managed fleet starts `NEW` in and the
        // workflow leaves `ACTIVE` — has settled, and compare against the created record
        // with that settled status.
        wait_for_due_transitions();
        let mut expected = attributes.clone();
        expected["Status"] = json!("ACTIVE");
        let described = describe_fleet(&gamelift, &fleet_id).await;
        assert_eq!(
            described, expected,
            "case {label:?}: DescribeFleetAttributes must report the record CreateFleet reported, got {described}"
        );

        // And so does the unfiltered list, which reports every fleet of the account.
        let listed = gamelift.ok("DescribeFleetAttributes", json!({})).await;
        let from_list = listed["FleetAttributes"]
            .as_array()
            .expect("DescribeFleetAttributes must report a list")
            .iter()
            .find(|fleet| fleet["FleetId"] == json!(&fleet_id))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            from_list, expected,
            "case {label:?}: the unfiltered describe must report the same record, got {from_list}"
        );
    }
}

/// Every ARN this service mints carries the account that owns the resource in the
/// account segment, so a client can recover the owning account from the ARN and match it
/// against an IAM resource pattern.
///
/// The rows are the resource kinds the fleet path mints an ARN for; the account is
/// `engine::emulator_account_id()`, the one account every emulated response presents.
#[tokio::test]
async fn every_minted_arn_names_the_owning_account() {
    let gamelift = GameLift::new();
    let created = gamelift
        .ok(
            "CreateFleet",
            json!({
                "Name": "arn-fleet",
                "ComputeType": "EC2",
                "BuildId": "build-arn",
                "EC2InstanceType": "c5.large",
                "EC2InboundPermissions": [
                    {"FromPort": 7777, "ToPort": 7780, "IpRange": "0.0.0.0/0", "Protocol": "UDP"}
                ],
            }),
        )
        .await;
    let fleet = created["FleetAttributes"].clone();
    let fleet_id = fleet["FleetId"]
        .as_str()
        .expect("CreateFleet must report a FleetId")
        .to_string();
    let script_fleet = gamelift
        .ok(
            "CreateFleet",
            json!({
                "Name": "arn-script-fleet",
                "ComputeType": "EC2",
                "ScriptId": "script-arn",
                "EC2InstanceType": "c5.large",
            }),
        )
        .await;

    wait_for_due_transitions();
    let described = describe_fleet(&gamelift, &fleet_id).await;
    let session = gamelift
        .ok(
            "CreateGameSession",
            json!({"FleetId": &fleet_id, "MaximumPlayerSessionCount": 2}),
        )
        .await;
    let game_session_id = session["GameSession"]["GameSessionId"]
        .as_str()
        .expect("CreateGameSession must report a GameSessionId")
        .to_string();
    wait_for_due_transitions();
    let player = gamelift
        .ok(
            "CreatePlayerSession",
            json!({"GameSessionId": &game_session_id, "PlayerId": "player-arn"}),
        )
        .await;

    let cases: Vec<(&str, Value)> = vec![
        ("CreateFleet FleetArn", fleet["FleetArn"].clone()),
        ("CreateFleet BuildArn", fleet["BuildArn"].clone()),
        (
            "CreateFleet ScriptArn",
            script_fleet["FleetAttributes"]["ScriptArn"].clone(),
        ),
        (
            "DescribeFleetAttributes FleetArn",
            described["FleetArn"].clone(),
        ),
        (
            "CreateGameSession GameSessionId",
            json!(&game_session_id),
        ),
        (
            "CreateGameSession FleetArn",
            session["GameSession"]["FleetArn"].clone(),
        ),
        (
            "CreatePlayerSession FleetArn",
            player["PlayerSession"]["FleetArn"].clone(),
        ),
    ];

    let account = engine::emulator_account_id();
    for (label, arn) in cases {
        let arn = arn.as_str().unwrap_or("").to_string();
        let segments: Vec<&str> = arn.split(':').collect();
        assert!(
            segments.len() >= 6,
            "case {label:?}: an ARN must have the six ARN segments, got {arn:?}"
        );
        assert_eq!(
            segments.get(4).copied().unwrap_or_default(),
            account,
            "case {label:?}: the account segment must name the owning account, got {arn:?}"
        );
        assert_eq!(
            segments.get(2).copied().unwrap_or_default(),
            "gamelift",
            "case {label:?}: the service segment must be gamelift, got {arn:?}"
        );
        assert_eq!(
            segments.get(3).copied().unwrap_or_default(),
            REGION,
            "case {label:?}: the region segment must be the signed-for region, got {arn:?}"
        );
    }

    // The documented format, rebuilt from the id, is exactly what the fleet reports.
    assert_eq!(
        fleet["FleetArn"],
        json!(gamelift_arn(&format!("fleet/{fleet_id}"))),
        "the fleet ARN must be the documented format with the account populated, got {}",
        fleet["FleetArn"]
    );
}

/// `UpdateFleetAttributes` writes the members the request names into the fleet record and
/// leaves every other member as it was, so the next describe serves the updated fleet.
#[tokio::test]
async fn update_fleet_attributes_is_persisted_on_the_fleet_record() {
    struct Case {
        label: &'static str,
        update: Value,
        /// The members the update must change, as they must read back.
        expected: Vec<(&'static str, Value)>,
    }

    let cases = vec![
        Case {
            label: "description only",
            update: json!({"Description": "updated by the test"}),
            expected: vec![("Description", json!("updated by the test"))],
        },
        Case {
            label: "protection policy FullProtection",
            update: json!({"NewGameSessionProtectionPolicy": "FullProtection"}),
            expected: vec![("NewGameSessionProtectionPolicy", json!("FullProtection"))],
        },
        Case {
            label: "protection policy NoProtection",
            update: json!({"NewGameSessionProtectionPolicy": "NoProtection"}),
            expected: vec![("NewGameSessionProtectionPolicy", json!("NoProtection"))],
        },
        Case {
            label: "name only",
            update: json!({"Name": "renamed-by-the-test"}),
            expected: vec![("Name", json!("renamed-by-the-test"))],
        },
        Case {
            label: "a new metric group",
            update: json!({"MetricGroups": ["moved-metrics"]}),
            expected: vec![("MetricGroups", json!(["moved-metrics"]))],
        },
        Case {
            label: "out of every metric group",
            update: json!({"MetricGroups": []}),
            expected: vec![("MetricGroups", json!([]))],
        },
        Case {
            label: "a resource creation limit policy",
            update: json!({
                "ResourceCreationLimitPolicy": {
                    "NewGameSessionsPerCreator": 4,
                    "PolicyPeriodInMinutes": 10,
                }
            }),
            expected: vec![(
                "ResourceCreationLimitPolicy",
                json!({"NewGameSessionsPerCreator": 4, "PolicyPeriodInMinutes": 10}),
            )],
        },
        Case {
            label: "an Anywhere configuration",
            update: json!({"AnywhereConfiguration": {"Cost": "0.5"}}),
            expected: vec![("AnywhereConfiguration", json!({"Cost": "0.5"}))],
        },
        Case {
            label: "several members at once",
            update: json!({
                "Description": "several at once",
                "NewGameSessionProtectionPolicy": "FullProtection",
                "MetricGroups": ["several-metrics"],
            }),
            expected: vec![
                ("Description", json!("several at once")),
                ("NewGameSessionProtectionPolicy", json!("FullProtection")),
                ("MetricGroups", json!(["several-metrics"])),
            ],
        },
        Case {
            label: "no mutable member at all",
            update: json!({}),
            expected: vec![],
        },
    ];

    let gamelift = GameLift::new();
    for case in cases {
        let label = case.label;
        let fleet_id =
            create_fleet(&gamelift, anywhere_fleet("update-target", &[CUSTOM_LOCATION])).await;
        let before = describe_fleet(&gamelift, &fleet_id).await;

        let mut request = case.update.clone();
        request["FleetId"] = json!(&fleet_id);
        let updated = gamelift.ok("UpdateFleetAttributes", request).await;
        assert_eq!(
            updated,
            json!({
                "FleetId": &fleet_id,
                "FleetArn": gamelift_arn(&format!("fleet/{fleet_id}")),
            }),
            "case {label:?}: UpdateFleetAttributes must report the updated fleet's identifiers, got {updated}"
        );

        let after = describe_fleet(&gamelift, &fleet_id).await;
        for (member, value) in &case.expected {
            assert_eq!(
                &after[member], value,
                "case {label:?}: {member} must read back as the update set it, got {}",
                after[member]
            );
        }
        // Every member the update did not name is untouched.
        let changed: Vec<&str> = case.expected.iter().map(|(member, _)| *member).collect();
        let mut expected_record = before.clone();
        for (member, value) in &case.expected {
            expected_record[member] = value.clone();
        }
        assert_eq!(
            after, expected_record,
            "case {label:?}: the update must change only {changed:?}, got {after}"
        );
    }
}

/// An update is refused when there is no fleet to update, or when the fleet it names is
/// being torn down.
#[tokio::test]
async fn update_fleet_attributes_refuses_an_absent_or_deleting_fleet() {
    let gamelift = GameLift::new();

    let (status, code) = gamelift
        .err(
            "UpdateFleetAttributes",
            json!({"FleetId": "fleet-does-not-exist", "Description": "nope"}),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "NotFoundException"),
        "an update of an unknown fleet must be refused: got {status} {code}"
    );

    // A managed EC2 fleet passes through DELETING while its instances are shut down.
    let fleet_id = create_fleet(&gamelift, ec2_fleet("deleting-update-target")).await;
    gamelift
        .ok("DeleteFleet", json!({"FleetId": &fleet_id}))
        .await;
    let (status, code) = gamelift
        .err(
            "UpdateFleetAttributes",
            json!({"FleetId": &fleet_id, "Description": "too late"}),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "InvalidFleetStatusException"),
        "an update of a fleet being deleted must be refused: got {status} {code}"
    );
}

/// `DeleteFleet` "deletes all resources and information related to a fleet and shuts down
/// any currently running fleet instances": a fleet with no instances for the service to
/// shut down is gone as soon as the call returns, while one whose instances it manages
/// passes through `DELETING` — carrying its termination time — and leaves state when the
/// deletion completes. Either way, a fleet that has left state is reported by no describe.
#[tokio::test]
async fn a_deleted_fleet_stops_being_reported_once_its_deletion_completes() {
    struct Case {
        label: &'static str,
        request: Value,
        /// Whether the deletion still has instances to shut down, so the fleet is
        /// reported as `DELETING` before it leaves state.
        passes_through_deleting: bool,
    }

    let cases = vec![
        Case {
            label: "Anywhere fleet: no managed instances",
            request: anywhere_fleet("delete-anywhere", &[CUSTOM_LOCATION]),
            passes_through_deleting: false,
        },
        Case {
            label: "managed EC2 fleet",
            request: ec2_fleet("delete-ec2"),
            passes_through_deleting: true,
        },
    ];

    for case in cases {
        let label = case.label;
        let gamelift = GameLift::new();
        let fleet_id = create_fleet(&gamelift, case.request.clone()).await;
        gamelift
            .ok("DeleteFleet", json!({"FleetId": &fleet_id}))
            .await;

        if case.passes_through_deleting {
            let described = describe_fleet(&gamelift, &fleet_id).await;
            assert_eq!(
                described["Status"],
                json!("DELETING"),
                "case {label:?}: the fleet must be reported as DELETING while it is torn down, got {described}"
            );
            assert!(
                described["TerminationTime"].is_number(),
                "case {label:?}: a fleet being deleted must carry its termination time, got {described}"
            );
            wait_for_due_transitions();
        }

        let listed = gamelift.ok("DescribeFleetAttributes", json!({})).await;
        assert_eq!(
            listed["FleetAttributes"],
            json!([]),
            "case {label:?}: a deleted fleet must be reported by no describe, got {}",
            listed["FleetAttributes"]
        );
        // Naming a fleet that has left state selects nothing: "Attribute objects are
        // returned only for fleets that currently exist."
        let named = gamelift
            .ok("DescribeFleetAttributes", json!({"FleetIds": [&fleet_id]}))
            .await;
        assert_eq!(
            named["FleetAttributes"],
            json!([]),
            "case {label:?}: a describe that names a fleet that has left state must report an empty page, got {named}"
        );
    }
}

/// `DescribeFleetLocationAttributes` "retrieves information on a fleet's REMOTE locations,
/// including life-cycle status": one `LocationAttributes` object per requested location the
/// fleet has, out of the one record the create wrote.
///
/// The fleet's HOME Region is no remote location of it, so it is reported by no row — the
/// asymmetry that model states, since `CreateFleetOutput$LocationStates` is documented the
/// other way ("This list includes an entry for the fleet's home Region"). "Location data is
/// returned in the order that it is requested"; "to get data for all locations, provide a
/// fleet identifier only".
///
/// `Locations` selects AMONG the fleet's own locations, so an entry naming a location the
/// fleet does not deploy to is refused with the modelled `NotFoundException` rather than
/// narrowing the answer to nothing — `locations_the_fleet_does_not_have_are_refused` below
/// walks that refusal.
///
/// The rows differ along what the read generalises over: how the request selects locations
/// (none named, one named, several named in an order of the caller's own, reversed), and
/// whether a selected location is the fleet's home Region.
#[tokio::test]
async fn a_fleets_remote_locations_are_reported_as_requested() {
    let gamelift = GameLift::new();
    // The two custom locations this fleet is deployed to, beside the home Region its create
    // records for it. `CreateLocation`'s `LocationName` is modelled
    // `^custom-[A-Za-z0-9\-]+$`, len 8..64.
    let (first, second) = ("custom-remote-one", "custom-remote-two");
    for location in [first, second] {
        gamelift
            .ok("CreateLocation", json!({"LocationName": location}))
            .await;
    }
    let fleet_id = create_fleet(
        &gamelift,
        anywhere_fleet("remote-locations", &[first, second]),
    )
    .await;

    /// The `(Location, Status)` pairs one answer reports, as a client reads them off it.
    fn reported(answered: &Value) -> Vec<(String, String)> {
        answered["LocationAttributes"]
            .as_array()
            .map(|attributes| {
                attributes
                    .iter()
                    .map(|entry| {
                        let state = &entry["LocationState"];
                        (
                            state["Location"].as_str().unwrap_or_default().to_string(),
                            state["Status"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    // "All fleets are placed in NEW status on creation" for a managed fleet; an Anywhere
    // fleet, whose compute the service neither owns nor launches, is ACTIVE at once.
    let active = |location: &str| (location.to_string(), "ACTIVE".to_string());

    struct Case {
        label: &'static str,
        /// What the request selects beside the fleet, or `None` for a request that names no
        /// location at all.
        locations: Option<Vec<&'static str>>,
        expected: Vec<(String, String)>,
    }
    let cases = vec![
        Case {
            label: "no location named: every remote location, and not the home Region",
            locations: None,
            expected: vec![active(first), active(second)],
        },
        Case {
            label: "one location named",
            locations: Some(vec![second]),
            expected: vec![active(second)],
        },
        Case {
            label: "both named, in the order they are requested",
            locations: Some(vec![second, first]),
            expected: vec![active(second), active(first)],
        },
        Case {
            label: "the same two named the other way round, reported that way round",
            locations: Some(vec![first, second]),
            expected: vec![active(first), active(second)],
        },
        Case {
            label: "the fleet's own home Region, which is no remote location of it",
            locations: Some(vec![REGION]),
            expected: Vec::new(),
        },
    ];

    for case in cases {
        let label = case.label;
        let mut request = json!({"FleetId": &fleet_id});
        if let Some(locations) = &case.locations {
            request["Locations"] = json!(locations);
        }
        let answered = gamelift
            .ok("DescribeFleetLocationAttributes", request.clone())
            .await;
        let got = reported(&answered);
        assert_eq!(
            got, case.expected,
            "case {label:?}: expected {:?}, got {got:?} ({answered})",
            case.expected
        );
        // Every answer names the fleet it is about, by both handles that service knows it by.
        assert_eq!(
            (
                answered["FleetId"].as_str(),
                answered["FleetArn"].as_str(),
            ),
            (
                Some(fleet_id.as_str()),
                Some(gamelift_arn(&format!("fleet/{fleet_id}")).as_str()),
            ),
            "case {label:?}: the answer must name the fleet it is about, got {answered}"
        );
        // No page is handed out, so no token is: `Limit`'s own doc is "this limit is not
        // currently enforced".
        assert!(
            answered["NextToken"].is_null(),
            "case {label:?}: expected no pagination token, got {answered}"
        );
    }

    // A fleet this service does not hold is the modelled `NotFoundException` rather than an
    // empty page: the caller named a resource that is not there.
    let absent = "fleet-00000000-0000-4000-8000-000000000000";
    let (status, answered) = gamelift
        .call(
            "DescribeFleetLocationAttributes",
            &json!({"FleetId": absent}),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "NotFoundException"),
        "a fleet nothing created must be refused NotFoundException, got {status} {answered}"
    );
    assert_eq!(
        error_message(&answered),
        format!("Fleet {absent} is not found"),
        "the refusal must name the identifier the caller supplied, got {answered}"
    );

    // And a token this service never minted is refused as the request fault it is, in the one
    // sentence every paginated reader of this service answers that with.
    let (status, answered) = gamelift
        .call(
            "DescribeFleetLocationAttributes",
            &json!({"FleetId": &fleet_id, "NextToken": "not-a-token"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "InvalidRequestException"),
        "a token this service never minted must be refused, got {status} {answered}"
    );
    assert_eq!(
        error_message(&answered),
        "NextToken is not a pagination token this service issued.",
        "the refusal must read as every other paginated reader's does, got {answered}"
    );
}

/// The `Location`s a `DescribeFleetLocationAttributes` answer reports, in the order it
/// reports them.
fn reported_locations(answered: &Value) -> Vec<String> {
    answered["LocationAttributes"]
        .as_array()
        .map(|attributes| {
            attributes
                .iter()
                .map(|entry| {
                    entry["LocationState"]["Location"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// What one row of the location-filter walk must be answered with.
enum Filtered {
    /// Every named location is one of the fleet's, so the read is served and reports these
    /// locations in this order.
    Reports(Vec<String>),
    /// A named location the fleet does not deploy to: the read is refused with the modelled
    /// `NotFoundException` naming THIS location, the first such entry in request order.
    NotFoundAt(String),
    /// The list is outside the published constraints of `Locations`, so the request walk
    /// refuses it before the read runs.
    OutsideTheConstraints,
}

/// `Locations` selects among the locations OF THAT FLEET: a named location the fleet does not
/// deploy to — one never added to it, or one no longer part of it — is a resource that is not
/// there, so the read is refused with HTTP 400 `NotFoundException`
/// (`smithy_query operation=DescribeFleetLocationAttributes`: `NotFoundException`, client
/// error, httpError 400) rather than answered with a success a caller cannot tell from "that
/// location is the fleet's and reported nothing". The refusal names the fleet identifier and
/// the location the REQUEST supplied.
///
/// The rows differ along what the rule generalises over: where in the list the absent entry
/// sits (its only entry, the first of several, a middle one, the last), how many entries are
/// absent and in which order (the first one in request order is the one refused), the kind of
/// location named (a stored custom location no fleet location was added for, a custom name no
/// location resource carries at all, an Amazon Web Services Region the fleet is not deployed
/// to, the fleet's own home Region), the number of entries — up to the published maximum of
/// `Locations` (`smithy_query shape=LocationList`: len 1..100) and one past it — the fleet's
/// compute type, and which form of `FleetIdOrArn` names the fleet.
#[tokio::test]
async fn a_location_the_fleet_does_not_have_is_refused_rather_than_narrowing_the_answer() {
    let gamelift = GameLift::new();
    // Three custom location resources: two the fleet is deployed to and one that exists as a
    // location but that no fleet location was ever added for. `CreateLocation`'s
    // `LocationName` is modelled `^custom-[A-Za-z0-9\-]+$`, len 8..64.
    let (held_one, held_two, spare) = ("custom-filter-one", "custom-filter-two", "custom-spare");
    for location in [held_one, held_two, spare] {
        gamelift
            .ok("CreateLocation", json!({"LocationName": location}))
            .await;
    }
    // A name no location resource carries at all, and an Amazon Web Services Region neither
    // fleet below is deployed to. Both satisfy `LocationStringModel`
    // (`smithy_query shape=LocationStringModel`: len 1..64, pattern `^[A-Za-z0-9\-]+$`).
    let (unknown, other_region) = ("custom-never-created", "eu-central-1");

    let anywhere = create_fleet(
        &gamelift,
        anywhere_fleet("location-filter", &[held_one, held_two]),
    )
    .await;
    // A managed fleet deployed to its home Region only: it has no remote location at all, so
    // every entry but its home Region is one it does not have.
    let managed = create_fleet(&gamelift, ec2_fleet("location-filter-ec2")).await;
    let anywhere_arn = gamelift_arn(&format!("fleet/{anywhere}"));
    // The published maximum number of entries (len 1..100), all of them the same location the
    // fleet has, with the last one absent: the list is at its bound and still refused.
    let mut at_the_bound: Vec<String> = vec![held_one.to_string(); 99];
    at_the_bound.push(spare.to_string());
    let past_the_bound: Vec<String> = vec![held_one.to_string(); 101];

    struct Case {
        label: &'static str,
        /// The `FleetId` the request carries, in either form `FleetIdOrArn` accepts.
        selector: String,
        locations: Vec<String>,
        expected: Filtered,
    }
    let owned = |locations: &[&str]| -> Vec<String> {
        locations.iter().map(|name| (*name).to_string()).collect()
    };
    let cases = vec![
        Case {
            label: "its only entry is a stored location the fleet is not deployed to",
            selector: anywhere.clone(),
            locations: owned(&[spare]),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "its only entry is a name no location resource carries",
            selector: anywhere.clone(),
            locations: owned(&[unknown]),
            expected: Filtered::NotFoundAt(unknown.to_string()),
        },
        Case {
            label: "an Amazon Web Services Region the fleet is not deployed to",
            selector: anywhere.clone(),
            locations: owned(&[other_region]),
            expected: Filtered::NotFoundAt(other_region.to_string()),
        },
        Case {
            label: "the absent entry last, after a location the fleet has",
            selector: anywhere.clone(),
            locations: owned(&[held_one, spare]),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "the absent entry first, before a location the fleet has",
            selector: anywhere.clone(),
            locations: owned(&[spare, held_one]),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "the absent entry between two locations the fleet has",
            selector: anywhere.clone(),
            locations: owned(&[held_one, spare, held_two]),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "two absent entries: the first in request order is the one refused",
            selector: anywhere.clone(),
            locations: owned(&[spare, unknown]),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "the same two absent entries the other way round",
            selector: anywhere.clone(),
            locations: owned(&[unknown, spare]),
            expected: Filtered::NotFoundAt(unknown.to_string()),
        },
        Case {
            label: "the fleet named by its ARN rather than its id",
            selector: anywhere_arn.clone(),
            locations: owned(&[spare]),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "a managed fleet deployed to its home Region only",
            selector: managed.clone(),
            locations: owned(&[spare]),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "a managed fleet asked about its own home Region, which it has",
            selector: managed.clone(),
            locations: owned(&[REGION]),
            expected: Filtered::Reports(Vec::new()),
        },
        Case {
            label: "the fleet's own home Region, a location it has but no remote location",
            selector: anywhere.clone(),
            locations: owned(&[REGION]),
            expected: Filtered::Reports(Vec::new()),
        },
        Case {
            label: "locations the fleet has, reported in the order they are requested",
            selector: anywhere.clone(),
            locations: owned(&[held_two, held_one]),
            expected: Filtered::Reports(owned(&[held_two, held_one])),
        },
        Case {
            label: "the fleet by ARN, asked about a location it has",
            selector: anywhere_arn.clone(),
            locations: owned(&[held_one]),
            expected: Filtered::Reports(owned(&[held_one])),
        },
        Case {
            label: "the published maximum number of entries, the last of them absent",
            selector: anywhere.clone(),
            locations: at_the_bound.clone(),
            expected: Filtered::NotFoundAt(spare.to_string()),
        },
        Case {
            label: "one entry past the published maximum",
            selector: anywhere.clone(),
            locations: past_the_bound.clone(),
            expected: Filtered::OutsideTheConstraints,
        },
    ];

    for case in &cases {
        let label = case.label;
        let request = json!({"FleetId": &case.selector, "Locations": &case.locations});
        let (status, body) = gamelift
            .call("DescribeFleetLocationAttributes", &request)
            .await;
        match &case.expected {
            Filtered::Reports(locations) => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: a filter naming only locations the fleet has must be \
                     served, got HTTP {status} with body {body}"
                );
                let got = reported_locations(&body);
                assert_eq!(
                    &got, locations,
                    "case {label:?}: expected the locations {locations:?}, got {got:?} ({body})"
                );
            }
            Filtered::NotFoundAt(location) => {
                let got = format!("{}|{}", error_code(&body), error_message(&body));
                let wanted = format!(
                    "NotFoundException|Fleet {} is not present in location {location}",
                    case.selector
                );
                assert_eq!(
                    (status, got.as_str()),
                    (400, wanted.as_str()),
                    "case {label:?}: expected HTTP 400 with {wanted:?}, got HTTP {status} with \
                     {got:?}"
                );
            }
            Filtered::OutsideTheConstraints => {
                let got = error_code(&body);
                assert_eq!(
                    (status, got.as_str()),
                    (400, "ValidationException"),
                    "case {label:?}: a list outside the published constraints must be refused \
                     by the request walk, got HTTP {status} with body {body}"
                );
            }
        }

        // The read changed nothing: the fleet still reports exactly the remote locations it
        // was created with, whichever way the filtered call was answered.
        let unfiltered = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &anywhere}),
            )
            .await;
        let still = reported_locations(&unfiltered);
        assert_eq!(
            still,
            vec![held_one.to_string(), held_two.to_string()],
            "case {label:?}: the fleet's own locations must be untouched by the read, got \
             {still:?}"
        );
    }
}

/// How long a poll for a change the service owes its own clock waits before giving up.
///
/// Generous on purpose: it bounds nothing the cases below measure, since none of them asserts
/// on how long a transition took — only that the state the service owes is the state a later
/// read observes.
const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// Look again at what `read` answers until `condition` holds of it, then return that answer;
/// fail with `what` when the deadline passes first.
///
/// The wait is for the CONDITION, never for a duration: the service decides for itself when a
/// location it is preparing or releasing comes due.
async fn poll_until<Read, Answered, Holds>(what: &str, mut read: Read, condition: Holds) -> Value
where
    Read: FnMut() -> Answered,
    Answered: std::future::Future<Output = Value>,
    Holds: Fn(&Value) -> bool,
{
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let answered = read().await;
        if condition(&answered) {
            return answered;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{what}: the condition never held; the last answer was {answered}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// The `(Location, Status, PlayerGatewayStatus)` triples a `LocationStateList` carries, in
/// the order the answer lists them.
fn location_states(states: &Value) -> Vec<(String, String, String)> {
    states
        .as_array()
        .map(|states| {
            states
                .iter()
                .map(|state| {
                    let read = |member: &str| {
                        state[member].as_str().unwrap_or_default().to_string()
                    };
                    (
                        read("Location"),
                        read("Status"),
                        read("PlayerGatewayStatus"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `CreateFleetLocations` "adds remote locations to a fleet": the locations it adds go into
/// the ONE record the fleet holds, so the call reports exactly what it added and every later
/// read of that fleet's locations reports them too.
///
/// "This list does not include the fleet home Region or any remote locations that were
/// already added to the fleet", so a location the fleet already deploys to is neither added a
/// second time nor reported as added.
///
/// The rows differ along what the rule generalises over: how many locations one call names,
/// the kind of each (a custom location, an Amazon Web Services Region), whether a named
/// location is already one of the fleet's (a remote one, or its home Region), and whether one
/// call names the same location twice.
#[tokio::test]
async fn created_fleet_locations_go_into_the_record_every_read_reports() {
    /// The custom location every fleet in this suite starts out deployed to, and the custom
    /// locations the calls add. `CreateLocation`'s `LocationName` is modelled
    /// `^custom-[A-Za-z0-9\-]+$`, len 8..64.
    const HELD: &str = "custom-added-held";

    struct Case {
        label: &'static str,
        /// What the one `CreateFleetLocations` call names, in order.
        requested: Vec<&'static str>,
        /// The locations the call reports adding, in order.
        added: Vec<&'static str>,
    }
    let cases = vec![
        Case {
            label: "one new custom location",
            requested: vec!["custom-added-one"],
            added: vec!["custom-added-one"],
        },
        Case {
            label: "two new locations: a custom one and an Amazon Web Services Region",
            requested: vec!["custom-added-two", "eu-central-1"],
            added: vec!["custom-added-two", "eu-central-1"],
        },
        Case {
            label: "a remote location the fleet already deploys to",
            requested: vec![HELD],
            added: Vec::new(),
        },
        Case {
            label: "the fleet's own home Region, which it already deploys to",
            requested: vec![REGION],
            added: Vec::new(),
        },
        Case {
            label: "a new location named twice in the one call",
            requested: vec!["custom-added-twice", "custom-added-twice"],
            added: vec!["custom-added-twice"],
        },
        Case {
            label: "a new location beside one the fleet already deploys to",
            requested: vec![HELD, "custom-added-beside"],
            added: vec!["custom-added-beside"],
        },
    ];

    for case in &cases {
        let label = case.label;
        let gamelift = GameLift::new();
        let fleet_id = create_fleet(&gamelift, anywhere_fleet("added-locations", &[HELD])).await;

        let created = gamelift
            .ok(
                "CreateFleetLocations",
                json!({"FleetId": &fleet_id, "Locations": case.requested
                    .iter()
                    .map(|location| json!({"Location": location}))
                    .collect::<Vec<_>>()}),
            )
            .await;
        // Every answer names the fleet it is about, by both handles the service knows it by.
        assert_eq!(
            (created["FleetId"].as_str(), created["FleetArn"].as_str()),
            (
                Some(fleet_id.as_str()),
                Some(gamelift_arn(&format!("fleet/{fleet_id}")).as_str()),
            ),
            "case {label:?}: the answer must name the fleet it is about, got {created}"
        );
        // A fleet whose compute the service neither owns nor launches has no instance to
        // start in a new location, so the location is ready as soon as it is added; player
        // gateway is available in none of a fleet's locations unless the fleet turns it on.
        let expected_states: Vec<(String, String, String)> = case
            .added
            .iter()
            .map(|location| {
                (
                    (*location).to_string(),
                    "ACTIVE".to_string(),
                    "DISABLED".to_string(),
                )
            })
            .collect();
        let got = location_states(&created["LocationStates"]);
        assert_eq!(
            got, expected_states,
            "case {label:?}: expected the added locations {expected_states:?}, got {got:?} \
             ({created})"
        );

        // Read back: the fleet's remote locations are the one it was created with followed by
        // the ones this call added, each exactly once.
        let mut expected_locations = vec![HELD.to_string()];
        expected_locations.extend(case.added.iter().map(|location| (*location).to_string()));
        let described = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &fleet_id}),
            )
            .await;
        let reported = reported_locations(&described);
        assert_eq!(
            reported, expected_locations,
            "case {label:?}: expected the fleet's locations {expected_locations:?}, got \
             {reported:?} ({described})"
        );
        // And each added location answers a filter that names it, rather than the refusal a
        // location the fleet does not have gets.
        for location in &expected_locations {
            let filtered = gamelift
                .ok(
                    "DescribeFleetLocationAttributes",
                    json!({"FleetId": &fleet_id, "Locations": [location]}),
                )
                .await;
            let got = reported_locations(&filtered);
            assert_eq!(
                got,
                vec![location.clone()],
                "case {label:?}: the fleet's location {location:?} must answer a filter that \
                 names it, got {got:?} ({filtered})"
            );
        }

        // The same call again adds nothing: every location it names is one of the fleet's by
        // now, so nothing is re-created and the fleet's locations are unchanged.
        let repeated = gamelift
            .ok(
                "CreateFleetLocations",
                json!({"FleetId": &fleet_id, "Locations": case.requested
                    .iter()
                    .map(|location| json!({"Location": location}))
                    .collect::<Vec<_>>()}),
            )
            .await;
        let got = location_states(&repeated["LocationStates"]);
        assert_eq!(
            got,
            Vec::new(),
            "case {label:?}: a repeat must report no location added, got {got:?} ({repeated})"
        );
        let described = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &fleet_id}),
            )
            .await;
        let reported = reported_locations(&described);
        assert_eq!(
            reported, expected_locations,
            "case {label:?}: the repeat must leave the fleet's locations as they were, got \
             {reported:?}"
        );
    }

    // A fleet this service does not hold is the modelled `NotFoundException`, by the one
    // template this service's per-location plane answers a missing fleet with (asserted over
    // a table of identifiers and operations in `error_message_templates.rs`).
    let gamelift = GameLift::new();
    let absent = "fleet-00000000-0000-4000-8000-000000000000";
    let (status, body) = gamelift
        .call(
            "CreateFleetLocations",
            &json!({"FleetId": absent, "Locations": [{"Location": "eu-central-1"}]}),
        )
        .await;
    let got = format!("{}|{}", error_code(&body), error_message(&body));
    let wanted = format!("NotFoundException|Fleet {absent} is not found");
    assert_eq!(
        (status, got.as_str()),
        (400, wanted.as_str()),
        "a fleet nothing created must be refused: expected {wanted:?}, got HTTP {status} with \
         {got:?}"
    );
}

/// `DeleteFleetLocations` "removes locations from a multi-location fleet": the location, and
/// everything hosted in it, leaves the fleet — so a read that names it afterwards is refused
/// as naming a location the fleet does not have, and the fleet's other locations and
/// everything on them are untouched.
///
/// The rows differ along what the rule generalises over: how many of the fleet's locations
/// one call names and which of them (the first, the last, several at once), whether a named
/// location is one the fleet has at all, whether it is the fleet's home Region, and whether
/// one call names the same location twice.
#[tokio::test]
async fn deleting_a_fleet_location_takes_it_and_what_is_hosted_there_out_of_the_fleet() {
    /// The fleet's remote locations, in the order its create records them.
    const DEPLOYED: [&str; 3] = [
        "custom-deleted-one",
        "custom-deleted-two",
        "custom-deleted-three",
    ];

    /// What one `DeleteFleetLocations` call must be answered with.
    enum Deleted {
        /// The call is served and these locations leave the fleet, in this order.
        Removes(Vec<&'static str>),
        /// The named location is not one of the fleet's, so the modelled `NotFoundException`
        /// is the answer and nothing leaves the fleet.
        NotFoundAt(&'static str),
        /// The named location is the fleet's home Region, which this call cannot remove.
        RefusesTheHomeRegion(&'static str),
    }

    struct Case {
        label: &'static str,
        requested: Vec<&'static str>,
        expected: Deleted,
    }
    let cases = vec![
        Case {
            label: "the first of the fleet's remote locations",
            requested: vec![DEPLOYED[0]],
            expected: Deleted::Removes(vec![DEPLOYED[0]]),
        },
        Case {
            label: "the last of them",
            requested: vec![DEPLOYED[2]],
            expected: Deleted::Removes(vec![DEPLOYED[2]]),
        },
        Case {
            label: "two of them at once, in an order of the caller's own",
            requested: vec![DEPLOYED[2], DEPLOYED[0]],
            expected: Deleted::Removes(vec![DEPLOYED[2], DEPLOYED[0]]),
        },
        Case {
            label: "every remote location of the fleet",
            requested: DEPLOYED.to_vec(),
            expected: Deleted::Removes(DEPLOYED.to_vec()),
        },
        Case {
            label: "the same location named twice in the one call",
            requested: vec![DEPLOYED[1], DEPLOYED[1]],
            expected: Deleted::Removes(vec![DEPLOYED[1]]),
        },
        Case {
            label: "a location the fleet does not have",
            requested: vec!["custom-not-deployed"],
            expected: Deleted::NotFoundAt("custom-not-deployed"),
        },
        Case {
            label: "a location the fleet does not have, beside ones it does",
            requested: vec![DEPLOYED[0], "custom-not-deployed"],
            expected: Deleted::NotFoundAt("custom-not-deployed"),
        },
        Case {
            label: "the fleet's own home Region",
            requested: vec![REGION],
            expected: Deleted::RefusesTheHomeRegion(REGION),
        },
    ];

    for case in &cases {
        let label = case.label;
        let gamelift = GameLift::new();
        let fleet_id = create_fleet(&gamelift, anywhere_fleet("deleted-locations", &DEPLOYED)).await;
        // One compute registered in each of the fleet's locations: what is hosted in a
        // location must go with that location and with no other.
        for location in DEPLOYED {
            gamelift
                .ok(
                    "RegisterCompute",
                    json!({
                        "FleetId": &fleet_id,
                        "ComputeName": format!("compute-{location}"),
                        "Location": location,
                        "IpAddress": "10.0.0.4",
                    }),
                )
                .await;
        }

        let request = json!({"FleetId": &fleet_id, "Locations": &case.requested});
        let (status, body) = gamelift.call("DeleteFleetLocations", &request).await;
        let removed: Vec<&str> = match &case.expected {
            Deleted::Removes(removed) => {
                assert_eq!(
                    status, 200,
                    "case {label:?}: a call naming only locations of the fleet must be served, \
                     got HTTP {status} with body {body}"
                );
                // "The remote locations that are being deleted, with each location status set
                // to DELETING."
                let expected_states: Vec<(String, String, String)> = removed
                    .iter()
                    .map(|location| {
                        (
                            (*location).to_string(),
                            "DELETING".to_string(),
                            "DISABLED".to_string(),
                        )
                    })
                    .collect();
                let got = location_states(&body["LocationStates"]);
                assert_eq!(
                    got, expected_states,
                    "case {label:?}: expected the deleted locations {expected_states:?}, got \
                     {got:?} ({body})"
                );
                removed.clone()
            }
            Deleted::NotFoundAt(location) => {
                let got = format!("{}|{}", error_code(&body), error_message(&body));
                let wanted =
                    format!("NotFoundException|Fleet {fleet_id} is not present in location {location}");
                assert_eq!(
                    (status, got.as_str()),
                    (400, wanted.as_str()),
                    "case {label:?}: expected HTTP 400 with {wanted:?}, got HTTP {status} with \
                     {got:?}"
                );
                Vec::new()
            }
            Deleted::RefusesTheHomeRegion(location) => {
                let got = format!("{}|{}", error_code(&body), error_message(&body));
                let wanted = format!(
                    "InvalidRequestException|Location {location} is the home Region of fleet \
                     {fleet_id} and cannot be deleted."
                );
                assert_eq!(
                    (status, got.as_str()),
                    (400, wanted.as_str()),
                    "case {label:?}: expected HTTP 400 with {wanted:?}, got HTTP {status} with \
                     {got:?}"
                );
                Vec::new()
            }
        };

        // The fleet's locations afterwards: short by exactly the deleted ones, in the order
        // the create recorded the rest. A fleet whose compute the service neither owns nor
        // launches has nothing left to shut down in a location, so the removal is complete
        // when the call returns.
        let surviving: Vec<String> = DEPLOYED
            .iter()
            .filter(|location| !removed.contains(*location))
            .map(|location| (*location).to_string())
            .collect();
        let described = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &fleet_id}),
            )
            .await;
        let reported = reported_locations(&described);
        assert_eq!(
            reported, surviving,
            "case {label:?}: expected the fleet's locations {surviving:?}, got {reported:?} \
             ({described})"
        );

        for location in DEPLOYED {
            let compute_name = format!("compute-{location}");
            let (status, body) = gamelift
                .call(
                    "DescribeFleetLocationAttributes",
                    &json!({"FleetId": &fleet_id, "Locations": [location]}),
                )
                .await;
            let (compute_status, compute_body) = gamelift
                .call(
                    "DescribeCompute",
                    &json!({"FleetId": &fleet_id, "ComputeName": &compute_name}),
                )
                .await;
            if removed.contains(&location) {
                // A location that has left the fleet is refused by the read that names it,
                // and the compute hosted there has gone with it.
                let got = format!("{}|{}", error_code(&body), error_message(&body));
                let wanted =
                    format!("NotFoundException|Fleet {fleet_id} is not present in location {location}");
                assert_eq!(
                    (status, got.as_str()),
                    (400, wanted.as_str()),
                    "case {label:?}: the deleted {location:?} must be refused: expected \
                     {wanted:?}, got HTTP {status} with {got:?}"
                );
                let got = format!("{}|{}", error_code(&compute_body), error_message(&compute_body));
                let wanted = format!("NotFoundException|Host ({compute_name}) not found.");
                assert_eq!(
                    (compute_status, got.as_str()),
                    (400, wanted.as_str()),
                    "case {label:?}: the compute hosted in the deleted {location:?} must have \
                     gone with it: expected {wanted:?}, got HTTP {compute_status} with {got:?}"
                );
            } else {
                assert_eq!(
                    (status, reported_locations(&body)),
                    (200, vec![location.to_string()]),
                    "case {label:?}: the surviving {location:?} must still be reported, got \
                     HTTP {status} with {body}"
                );
                assert_eq!(
                    (
                        compute_status,
                        compute_body["Compute"]["ComputeName"].as_str()
                    ),
                    (200, Some(compute_name.as_str())),
                    "case {label:?}: the compute hosted in the surviving {location:?} must be \
                     untouched, got HTTP {compute_status} with {compute_body}"
                );
            }
        }
    }

    // A fleet this service does not hold is the modelled `NotFoundException`, by the one
    // template this service's per-location plane answers a missing fleet with (asserted over
    // a table of identifiers and operations in `error_message_templates.rs`).
    let gamelift = GameLift::new();
    let absent = "fleet-00000000-0000-4000-8000-000000000000";
    let (status, body) = gamelift
        .call(
            "DeleteFleetLocations",
            &json!({"FleetId": absent, "Locations": ["eu-central-1"]}),
        )
        .await;
    let got = format!("{}|{}", error_code(&body), error_message(&body));
    let wanted = format!("NotFoundException|Fleet {absent} is not found");
    assert_eq!(
        (status, got.as_str()),
        (400, wanted.as_str()),
        "a fleet nothing created must be refused: expected {wanted:?}, got HTTP {status} with \
         {got:?}"
    );
}

/// A location of a MANAGED fleet has instances to start and to shut down, so its life cycle
/// takes the service's own span: it is added `NEW` and becomes `ACTIVE` once the instances
/// started there are ready, and a delete leaves it `DELETING` until it is released from the
/// fleet, after which the read that names it is refused.
///
/// Every wait below is a poll for the CONDITION the service owes its clock, so no case
/// depends on how fast the host runs.
#[tokio::test]
async fn a_managed_fleets_location_is_prepared_and_released_on_the_services_own_clock() {
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet("managed-locations")).await;
    // "All fleets are placed in NEW status on creation": locations can only be added to a
    // fleet that is live, so the fleet's own creation is waited out first.
    let fleet_status = || async {
        let described = gamelift
            .ok("DescribeFleetAttributes", json!({"FleetIds": [&fleet_id]}))
            .await;
        described["FleetAttributes"][0]["Status"].clone()
    };
    poll_until(
        "the created fleet must become ACTIVE",
        fleet_status,
        |status| status == &json!("ACTIVE"),
    )
    .await;

    // A fleet that is not live yet cannot be given locations: the modelled
    // `InvalidFleetStatusException`, which a second fleet still in NEW answers here.
    let new_fleet = create_fleet(&gamelift, ec2_fleet("managed-locations-new")).await;
    let (status, body) = gamelift
        .call(
            "CreateFleetLocations",
            &json!({"FleetId": &new_fleet, "Locations": [{"Location": "eu-central-1"}]}),
        )
        .await;
    let got = format!("{}|{}", error_code(&body), error_message(&body));
    let wanted = format!(
        "InvalidFleetStatusException|The target fleet must be in ACTIVE status; fleet \
         {new_fleet} is in NEW status."
    );
    assert_eq!(
        (status, got.as_str()),
        (400, wanted.as_str()),
        "a fleet that is not ACTIVE must be refused: expected {wanted:?}, got HTTP {status} \
         with {got:?}"
    );

    // "If successful, this operation returns the list of added locations with their status
    // set to NEW. Amazon GameLift Servers initiates the process of starting an instance in
    // each added location."
    let added = "eu-central-1";
    let created = gamelift
        .ok(
            "CreateFleetLocations",
            json!({"FleetId": &fleet_id, "Locations": [{"Location": added}]}),
        )
        .await;
    let got = location_states(&created["LocationStates"]);
    assert_eq!(
        got,
        vec![(
            added.to_string(),
            "NEW".to_string(),
            "DISABLED".to_string()
        )],
        "a location of a managed fleet is added NEW, got {got:?} ({created})"
    );

    // "During location creation, Amazon GameLift Servers updates each location's status as
    // instances are deployed there and prepared for game hosting": the change is owed by the
    // clock, so a later read observes it whether or not anybody called in between.
    let location_status = || async {
        let described = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &fleet_id, "Locations": [added]}),
            )
            .await;
        described["LocationAttributes"][0]["LocationState"]["Status"].clone()
    };
    poll_until(
        "the added location must become ACTIVE",
        location_status,
        |status| status == &json!("ACTIVE"),
    )
    .await;

    // "If successful, GameLift sets the location status to DELETING, and begins to shut down
    // existing server processes and terminate instances in each location being deleted."
    let deleted = gamelift
        .ok(
            "DeleteFleetLocations",
            json!({"FleetId": &fleet_id, "Locations": [added]}),
        )
        .await;
    let got = location_states(&deleted["LocationStates"]);
    assert_eq!(
        got,
        vec![(
            added.to_string(),
            "DELETING".to_string(),
            "DISABLED".to_string()
        )],
        "a deleted location of a managed fleet is reported DELETING, got {got:?} ({deleted})"
    );

    // And once the shutdown completes the location is no longer one of the fleet's, so the
    // read that names it is refused rather than answered with nothing.
    let filtered_refusal = || async {
        let (status, body) = gamelift
            .call(
                "DescribeFleetLocationAttributes",
                &json!({"FleetId": &fleet_id, "Locations": [added]}),
            )
            .await;
        json!({
            "Status": status,
            "Code": error_code(&body),
            "Message": error_message(&body),
        })
    };
    let refused = poll_until(
        "the deleted location must stop being a location of the fleet",
        filtered_refusal,
        |answered| answered["Status"] == json!(400),
    )
    .await;
    assert_eq!(
        refused,
        json!({
            "Status": 400,
            "Code": "NotFoundException",
            "Message": format!("Fleet {fleet_id} is not present in location {added}"),
        }),
        "the released location must be refused as one the fleet does not have, got {refused}"
    );
    // The fleet's home Region is untouched by the location it lost.
    let described = gamelift
        .ok(
            "DescribeFleetLocationAttributes",
            json!({"FleetId": &fleet_id}),
        )
        .await;
    let reported = reported_locations(&described);
    assert_eq!(
        reported,
        Vec::<String>::new(),
        "the fleet has no remote location left, got {reported:?} ({described})"
    );
    let home = gamelift
        .ok("DescribeFleetAttributes", json!({"FleetIds": [&fleet_id]}))
        .await;
    assert_eq!(
        home["FleetAttributes"][0]["Status"],
        json!("ACTIVE"),
        "the fleet itself must be untouched by the location it lost, got {home}"
    );
}

/// `PlayerGatewayStatus` is "the current status of player gateway in this location for this
/// fleet": every location of a fleet carries it, and whether player gateway is available
/// there follows from the `PlayerGatewayMode` the fleet was created with.
///
/// The rows are every value the mode declares (`smithy_query shape=PlayerGatewayMode`:
/// DISABLED | ENABLED | REQUIRED) plus a request that names none, and each is read back from
/// the fleet's home Region, from a remote location its create recorded, and from one added
/// afterwards — so the member is reported the same way wherever a location comes from.
#[tokio::test]
async fn every_fleet_location_reports_whether_player_gateway_is_available_there() {
    struct Case {
        label: &'static str,
        /// The `PlayerGatewayMode` the create names, or `None` for a create that names none.
        mode: Option<&'static str>,
        expected: &'static str,
    }
    let cases = [
        Case {
            label: "no mode named, so the default the service decides",
            mode: None,
            expected: "DISABLED",
        },
        Case {
            label: "the mode named DISABLED",
            mode: Some("DISABLED"),
            expected: "DISABLED",
        },
        Case {
            label: "the mode named ENABLED",
            mode: Some("ENABLED"),
            expected: "ENABLED",
        },
        Case {
            label: "the mode named REQUIRED",
            mode: Some("REQUIRED"),
            expected: "ENABLED",
        },
    ];

    for case in &cases {
        let label = case.label;
        let gamelift = GameLift::new();
        let created_with = "custom-gateway-held";
        let added_later = "custom-gateway-added";
        let mut request = anywhere_fleet("player-gateway", &[created_with]);
        if let Some(mode) = case.mode {
            request["PlayerGatewayMode"] = json!(mode);
        }
        let created = gamelift.ok("CreateFleet", request).await;
        let fleet_id = created["FleetAttributes"]["FleetId"]
            .as_str()
            .expect("CreateFleet must report a FleetId")
            .to_string();

        // The create's own `LocationStates` "includes an entry for the fleet's home Region",
        // so both of this fleet's locations carry the member.
        let got = location_states(&created["LocationStates"]);
        let expected: Vec<(String, String, String)> = [REGION, created_with]
            .iter()
            .map(|location| {
                (
                    (*location).to_string(),
                    "ACTIVE".to_string(),
                    case.expected.to_string(),
                )
            })
            .collect();
        assert_eq!(
            got, expected,
            "case {label:?}: expected {expected:?} from the create, got {got:?} ({created})"
        );

        // A location added afterwards carries the same reading, and so does every read of it.
        let added = gamelift
            .ok(
                "CreateFleetLocations",
                json!({"FleetId": &fleet_id, "Locations": [{"Location": added_later}]}),
            )
            .await;
        let got = location_states(&added["LocationStates"]);
        assert_eq!(
            got,
            vec![(
                added_later.to_string(),
                "ACTIVE".to_string(),
                case.expected.to_string()
            )],
            "case {label:?}: expected the added location to report {:?}, got {got:?} ({added})",
            case.expected
        );
        let described = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &fleet_id}),
            )
            .await;
        let reported: Vec<(String, String)> = described["LocationAttributes"]
            .as_array()
            .map(|attributes| {
                attributes
                    .iter()
                    .map(|entry| {
                        let state = &entry["LocationState"];
                        (
                            state["Location"].as_str().unwrap_or_default().to_string(),
                            state["PlayerGatewayStatus"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<(String, String)> = [created_with, added_later]
            .iter()
            .map(|location| ((*location).to_string(), case.expected.to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {label:?}: expected {expected:?} from the read, got {reported:?} ({described})"
        );
    }
}

/// Every location a fleet was GIVEN after its create is one the per-location read reports —
/// the whole set in ONE answer, each entry carrying that location's life-cycle status and its
/// player-gateway status, and no pagination token, since nothing was held back. Once the fleet
/// itself is deleted the same read reports the fleet as missing, in the sentence the
/// per-location plane answers a fleet it cannot find with.
///
/// The rows differ along how many locations one `CreateFleetLocations` call adds (one, two,
/// three), because the rule is about EVERY location the fleet deploys to and not about the
/// first of them, and each row reads the set twice: unfiltered, and through a `Locations`
/// filter naming them in an order of the caller's own, which "location data is returned in the
/// order that it is requested" is the documented reading of.
#[tokio::test]
async fn every_location_a_fleet_was_given_is_reported_until_the_fleet_is_deleted() {
    /// The remote location each fleet below is created with, before any is added to it.
    const CREATED_WITH: &str = "custom-given-created";

    struct Case {
        label: &'static str,
        /// What the one `CreateFleetLocations` call adds, in order.
        added: &'static [&'static str],
    }
    let cases = [
        Case {
            label: "one location added",
            added: &["custom-given-a"],
        },
        Case {
            label: "two locations added in one call",
            added: &["custom-given-a", "custom-given-b"],
        },
        Case {
            label: "three locations added in one call",
            added: &["custom-given-a", "custom-given-b", "custom-given-c"],
        },
    ];

    /// The `(Location, Status, PlayerGatewayStatus)` triples a per-location read reports, in
    /// the order it reports them — the `LocationState` of each entry, read by the same helper
    /// the `LocationStateList` projections use.
    fn read_states(answered: &Value) -> Vec<(String, String, String)> {
        let states: Vec<Value> = answered["LocationAttributes"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|entry| entry["LocationState"].clone())
                    .collect()
            })
            .unwrap_or_default();
        location_states(&Value::Array(states))
    }

    for case in &cases {
        let label = case.label;
        let gamelift = GameLift::new();
        // An Anywhere fleet is ACTIVE as soon as it is created and owns no instance to start
        // or shut down, so every location below is ready with the call that records it and no
        // row waits on a clock-owed change. It enables no player gateway, which is what each
        // location reporting DISABLED follows from.
        let fleet_id = create_fleet(
            &gamelift,
            anywhere_fleet("given-locations", &[CREATED_WITH]),
        )
        .await;
        let added = gamelift
            .ok(
                "CreateFleetLocations",
                json!({
                    "FleetId": &fleet_id,
                    "Locations": case.added
                        .iter()
                        .map(|location| json!({"Location": location}))
                        .collect::<Vec<_>>(),
                }),
            )
            .await;
        let got = location_states(&added["LocationStates"]);
        let expected_added: Vec<(String, String, String)> = case
            .added
            .iter()
            .map(|location| {
                (
                    (*location).to_string(),
                    "ACTIVE".to_string(),
                    "DISABLED".to_string(),
                )
            })
            .collect();
        assert_eq!(
            got, expected_added,
            "case {label:?}: the add must report every location it added, got {got:?} ({added})"
        );

        // The read projects the fleet's REMOTE locations: the one its create recorded, then
        // the ones the add gave it — the home Region is where the fleet lives rather than a
        // remote location of it, so it is no part of this answer.
        let mut held: Vec<&str> = vec![CREATED_WITH];
        held.extend(case.added.iter().copied());
        let expected: Vec<(String, String, String)> = held
            .iter()
            .map(|location| {
                (
                    (*location).to_string(),
                    "ACTIVE".to_string(),
                    "DISABLED".to_string(),
                )
            })
            .collect();
        let described = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &fleet_id}),
            )
            .await;
        let got = read_states(&described);
        assert_eq!(
            got, expected,
            "case {label:?}: expected {expected:?} from the unfiltered read, got {got:?} \
             ({described})"
        );
        assert!(
            described["NextToken"].is_null(),
            "case {label:?}: the whole set is answered, so no token is handed out, got \
             {described}"
        );

        // The same set through the filter, named in an order of the caller's own.
        let requested: Vec<&str> = held.iter().rev().copied().collect();
        let described = gamelift
            .ok(
                "DescribeFleetLocationAttributes",
                json!({"FleetId": &fleet_id, "Locations": &requested}),
            )
            .await;
        let got = read_states(&described);
        let expected: Vec<(String, String, String)> = expected.into_iter().rev().collect();
        assert_eq!(
            got, expected,
            "case {label:?}: expected {expected:?} from the filtered read, got {got:?} \
             ({described})"
        );

        // And once the fleet is gone, the read of its locations is refused as naming a fleet
        // the service does not hold — the same sentence whichever identifier is absent.
        gamelift.ok("DeleteFleet", json!({"FleetId": &fleet_id})).await;
        let (status, body) = gamelift
            .call(
                "DescribeFleetLocationAttributes",
                &json!({"FleetId": &fleet_id}),
            )
            .await;
        let got = format!("{}|{}", error_code(&body), error_message(&body));
        let wanted = format!("NotFoundException|Fleet {fleet_id} is not found");
        assert_eq!(
            (status, got.as_str()),
            (400, wanted.as_str()),
            "case {label:?}: the read of a deleted fleet must be refused: expected {wanted:?}, \
             got HTTP {status} with {got:?}"
        );
    }
}

/// How long a case waits for a change this service owes the clock to reach the event log.
///
/// Generous on purpose: a case looks for the ENTRY again until it is there, so a slow or
/// loaded host only takes longer rather than failing.
const EVENT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);

/// How long a poll waits before looking at the log again.
const EVENT_POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);

/// The entries `DescribeFleetEvents` reports for `request`, in the order it reports them.
async fn read_fleet_events(gamelift: &GameLift, request: Value) -> Vec<Value> {
    let answered = gamelift.ok("DescribeFleetEvents", request).await;
    answered["Events"].as_array().cloned().unwrap_or_else(|| {
        panic!("DescribeFleetEvents must report a list of events, got {answered}")
    })
}

/// Every entry of `fleet_id`'s event log.
async fn whole_event_log(gamelift: &GameLift, fleet_id: &str) -> Vec<Value> {
    read_fleet_events(gamelift, json!({"FleetId": fleet_id})).await
}

/// The `EventCode` of each entry, in order.
fn event_codes(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| entry["EventCode"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `(EventCode, Message)` of each entry, in order — what a failing case reports.
fn codes_and_messages(entries: &[Value]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|entry| {
            (
                entry["EventCode"].as_str().unwrap_or_default().to_string(),
                entry["Message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The `Message` of every entry carrying `code`, in order.
fn messages_with_code(entries: &[Value], code: &str) -> Vec<String> {
    entries
        .iter()
        .filter(|entry| entry["EventCode"] == json!(code))
        .map(|entry| entry["Message"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// How many entries carrying `code` NAME `named` in their message.
///
/// Matched on the whole word, so an entry about one location is not read as an entry about
/// another whose name it begins with.
fn entries_naming(entries: &[Value], code: &str, named: &str) -> usize {
    messages_with_code(entries, code)
        .iter()
        .filter(|message| {
            message
                .split_whitespace()
                .any(|word| word.trim_end_matches(['.', ',']) == named)
        })
        .count()
}

/// The `EventTime` of each entry, in order.
fn event_times(entries: &[Value]) -> Vec<f64> {
    entries
        .iter()
        .map(|entry| entry["EventTime"].as_f64().unwrap_or_default())
        .collect()
}

/// Every entry carries the members the model gives an `Event`, reports the fleet it is
/// about, counts the one occurrence it records and carries an id no other entry of the log
/// carries; and the log reads oldest first.
fn assert_event_log_shape(label: &str, fleet_id: &str, entries: &[Value]) {
    let mut ids: Vec<&str> = Vec::new();
    for entry in entries {
        let event_id = entry["EventId"].as_str().unwrap_or_default();
        assert!(
            !event_id.is_empty(),
            "case {label:?}: every entry carries an EventId, got {entry}"
        );
        assert!(
            !ids.contains(&event_id),
            "case {label:?}: EventId {event_id} is carried by two entries of one log, got {:?}",
            codes_and_messages(entries)
        );
        ids.push(event_id);
        assert_eq!(
            entry["ResourceId"],
            json!(fleet_id),
            "case {label:?}: an entry names the resource it is about, got {entry}"
        );
        assert_eq!(
            entry["Count"],
            json!(1),
            "case {label:?}: an entry records one occurrence, got {entry}"
        );
        assert!(
            entry["EventTime"].is_number(),
            "case {label:?}: EventTime is a modelled timestamp, got {entry}"
        );
        assert!(
            entry["Message"]
                .as_str()
                .is_some_and(|message| !message.is_empty()),
            "case {label:?}: an entry carries a Message, got {entry}"
        );
        assert!(
            entry["EventCode"]
                .as_str()
                .is_some_and(|code| !code.is_empty()),
            "case {label:?}: an entry carries an EventCode, got {entry}"
        );
    }
    let times = event_times(entries);
    let mut ordered = times.clone();
    ordered.sort_by(f64::total_cmp);
    assert_eq!(
        times, ordered,
        "case {label:?}: the log reads oldest first, got {:?}",
        codes_and_messages(entries)
    );
}

/// Look at `fleet_id`'s event log until it holds an entry carrying `code` whose message
/// names `named`, then answer the whole log.
///
/// The change the entry records may be one the clock owes, so a case waits for the ENTRY
/// rather than for a span: it looks again until the entry is there or [`EVENT_DEADLINE`]
/// passes.
async fn wait_for_event(
    gamelift: &GameLift,
    label: &str,
    fleet_id: &str,
    code: &str,
    named: &str,
) -> Vec<Value> {
    let deadline = std::time::Instant::now() + EVENT_DEADLINE;
    loop {
        let entries = whole_event_log(gamelift, fleet_id).await;
        if entries_naming(&entries, code, named) > 0 {
            return entries;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {label:?}: expected a {code} entry naming {named:?} in the log of fleet \
             {fleet_id}, got {:?}",
            codes_and_messages(&entries)
        );
        tokio::time::sleep(EVENT_POLL_INTERVAL).await;
    }
}

/// `CreateFleetLocations` naming `locations` on `fleet_id`.
fn add_locations_request(fleet_id: &str, locations: &[&str]) -> Value {
    json!({
        "FleetId": fleet_id,
        "Locations": locations
            .iter()
            .map(|location| json!({"Location": location}))
            .collect::<Vec<_>>(),
    })
}

/// Every location a fleet GAINS is recorded in that fleet's event log — one entry naming
/// that location, beside the entry the fleet's own creation wrote — and nothing is recorded
/// for a location the fleet already deploys to, since nothing changed. Reading the log
/// records nothing either, so two reads of one log agree.
///
/// The rows differ along what the rule generalises over: how many locations one
/// `CreateFleetLocations` call names, over how many calls, and whether a call re-names a
/// location the fleet already has (one it was created with, or one an earlier call added).
#[tokio::test]
async fn the_event_log_records_each_location_added_to_a_fleet() {
    /// The remote location every fleet below is created with, before any is added to it.
    const CREATED_WITH: &str = "custom-log-created";

    struct Case {
        label: &'static str,
        /// What each `CreateFleetLocations` call names, in order.
        calls: &'static [&'static [&'static str]],
        /// The locations those calls ADD, in the order the fleet gains them.
        gained: &'static [&'static str],
    }
    let cases = [
        Case {
            label: "one location in one call",
            calls: &[&["custom-log-a"]],
            gained: &["custom-log-a"],
        },
        Case {
            label: "three locations in one call",
            calls: &[&["custom-log-a", "custom-log-b", "custom-log-c"]],
            gained: &["custom-log-a", "custom-log-b", "custom-log-c"],
        },
        Case {
            label: "two calls, one location each",
            calls: &[&["custom-log-a"], &["custom-log-b"]],
            gained: &["custom-log-a", "custom-log-b"],
        },
        Case {
            label: "a later call re-names a location an earlier one added",
            calls: &[&["custom-log-a"], &["custom-log-a", "custom-log-b"]],
            gained: &["custom-log-a", "custom-log-b"],
        },
        Case {
            label: "a call names the location the fleet was created with",
            calls: &[&[CREATED_WITH, "custom-log-a"]],
            gained: &["custom-log-a"],
        },
    ];

    for case in &cases {
        let label = case.label;
        let gamelift = GameLift::new();
        // An Anywhere fleet owns no instance to start, so it and each of its locations are
        // ACTIVE with the call that records them: no row here waits on the clock.
        let fleet_id =
            create_fleet(&gamelift, anywhere_fleet("event-log", &[CREATED_WITH])).await;

        // "FLEET_CREATED -- A fleet resource was successfully created […] Event messaging
        // includes the fleet ID", and each location the create recorded — the fleet's home
        // Region and the one remote location it was given — carries its own entry, since each
        // is a location created for the fleet.
        let created = whole_event_log(&gamelift, &fleet_id).await;
        assert_event_log_shape(label, &fleet_id, &created);
        assert_eq!(
            event_codes(&created),
            vec![
                "FLEET_CREATED".to_string(),
                "LOCATION_CREATED".to_string(),
                "LOCATION_CREATED".to_string()
            ],
            "case {label:?}: the create opens the fleet's log, got {:?}",
            codes_and_messages(&created)
        );
        assert_eq!(
            entries_naming(&created, "FLEET_CREATED", &fleet_id),
            1,
            "case {label:?}: the FLEET_CREATED entry names the fleet, got {:?}",
            codes_and_messages(&created)
        );
        for location in [REGION, CREATED_WITH] {
            assert_eq!(
                entries_naming(&created, "LOCATION_CREATED", location),
                1,
                "case {label:?}: location {location} of the create carries its own entry, got \
                 {:?}",
                codes_and_messages(&created)
            );
        }

        for locations in case.calls {
            gamelift
                .ok(
                    "CreateFleetLocations",
                    add_locations_request(&fleet_id, locations),
                )
                .await;
        }

        let entries = whole_event_log(&gamelift, &fleet_id).await;
        assert_event_log_shape(label, &fleet_id, &entries);
        // One entry per location the fleet gained, and not one more: the log is the create's
        // entries followed by one for each added location.
        let mut expected = vec![
            "FLEET_CREATED".to_string(),
            "LOCATION_CREATED".to_string(),
            "LOCATION_CREATED".to_string(),
        ];
        expected.extend(case.gained.iter().map(|_| "LOCATION_CREATED".to_string()));
        assert_eq!(
            event_codes(&entries),
            expected,
            "case {label:?}: expected {expected:?}, got {:?}",
            codes_and_messages(&entries)
        );
        for location in case.gained {
            assert_eq!(
                entries_naming(&entries, "LOCATION_CREATED", location),
                1,
                "case {label:?}: location {location} must be recorded exactly once, got {:?}",
                codes_and_messages(&entries)
            );
        }

        // A read of the log leaves it exactly as it was, so the next caller reads the same.
        let again = whole_event_log(&gamelift, &fleet_id).await;
        assert_eq!(
            again, entries,
            "case {label:?}: a read must not change the log"
        );
    }
}

/// The same rule where the service owns the instances: a managed fleet's log records the
/// fleet becoming active, each location being created and then becoming active, and each
/// location being deleted and then gone — every change the clock completes reaching the log
/// whether or not anybody was waiting for it, and only for the locations it was made to.
#[tokio::test]
async fn the_event_log_records_the_life_cycle_of_a_managed_fleets_locations() {
    /// The locations added to the fleet below, which are Amazon Web Services Regions
    /// because a managed fleet deploys to instances the service provisions there.
    const ADDED: [&str; 2] = ["us-east-1", "eu-west-1"];

    let label = "a managed EC2 fleet";
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet("event-log-managed")).await;

    // A managed fleet is created NEW, so its log opens with the create and gains the fleet's
    // own entry when the creation workflow comes due.
    let created = whole_event_log(&gamelift, &fleet_id).await;
    assert_eq!(
        created.first().map(|entry| entry["EventCode"].clone()),
        Some(json!("FLEET_CREATED")),
        "case {label:?}: the create opens the fleet's log, got {:?}",
        codes_and_messages(&created)
    );
    let entries = wait_for_event(&gamelift, label, &fleet_id, "FLEET_STATE_ACTIVE", &fleet_id).await;
    assert_event_log_shape(label, &fleet_id, &entries);

    // Each location added to the live fleet is recorded as created for it, and then as
    // active once the instance being started there is ready for game hosting.
    gamelift
        .ok(
            "CreateFleetLocations",
            add_locations_request(&fleet_id, &ADDED),
        )
        .await;
    let entries = whole_event_log(&gamelift, &fleet_id).await;
    for location in ADDED {
        assert_eq!(
            entries_naming(&entries, "LOCATION_CREATED", location),
            1,
            "case {label:?}: location {location} must be recorded as created, got {:?}",
            codes_and_messages(&entries)
        );
    }
    for location in ADDED {
        wait_for_event(&gamelift, label, &fleet_id, "LOCATION_STATE_ACTIVE", location).await;
    }

    // Deleting one location is recorded as the shutdown it starts, then as the deletion the
    // clock completes — and the fleet's other location is recorded as neither.
    gamelift
        .ok(
            "DeleteFleetLocations",
            json!({"FleetId": &fleet_id, "Locations": [ADDED[0]]}),
        )
        .await;
    let entries = whole_event_log(&gamelift, &fleet_id).await;
    assert_eq!(
        entries_naming(&entries, "LOCATION_STATE_DELETING", ADDED[0]),
        1,
        "case {label:?}: the deleted location must be recorded as shutting down, got {:?}",
        codes_and_messages(&entries)
    );
    let entries = wait_for_event(
        &gamelift,
        label,
        &fleet_id,
        "LOCATION_STATE_DELETED",
        ADDED[0],
    )
    .await;
    assert_event_log_shape(label, &fleet_id, &entries);
    for code in ["LOCATION_STATE_DELETING", "LOCATION_STATE_DELETED"] {
        assert_eq!(
            entries_naming(&entries, code, ADDED[1]),
            0,
            "case {label:?}: the location that was kept must carry no {code} entry, got {:?}",
            codes_and_messages(&entries)
        );
    }
}

/// The log is reported the way the model bounds and pages it: `Limit` hands out at most that
/// many entries with a token for the rest, a token this operation issued resumes exactly
/// where the page before it ended, `StartTime` and `EndTime` bound the set on the instant
/// each event occurred, a token this operation did not issue is refused, and the log of one
/// fleet holds the changes made to THAT fleet only.
#[tokio::test]
async fn the_event_log_is_paged_and_bounded_by_the_requested_time_range() {
    /// The locations the fleet below is created with, then the ones added to it: the two
    /// calls are what put entries at two different instants in the log.
    const CREATED_WITH: [&str; 3] = ["custom-page-x", "custom-page-y", "custom-page-z"];
    /// See [`CREATED_WITH`].
    const ADDED: [&str; 2] = ["custom-page-a", "custom-page-b"];

    let label = "a fleet whose log holds the create's entries and one add's";
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, anywhere_fleet("event-log-paged", &CREATED_WITH)).await;
    // A second fleet, created first with a location of its own: its changes belong to its own
    // log, so nothing of it may show up in the log read below.
    let other_fleet_id = create_fleet(
        &gamelift,
        anywhere_fleet("event-log-other", &["custom-page-other"]),
    )
    .await;
    gamelift
        .ok(
            "CreateFleetLocations",
            add_locations_request(&fleet_id, &ADDED),
        )
        .await;

    let whole = whole_event_log(&gamelift, &fleet_id).await;
    assert_event_log_shape(label, &fleet_id, &whole);
    // The create's entry for the fleet, one per location it recorded (its home Region and
    // the three it was given), then one per location the add gave it.
    let created_entries = 1 + 1 + CREATED_WITH.len();
    let expected_count = created_entries + ADDED.len();
    assert_eq!(
        whole.len(),
        expected_count,
        "case {label:?}: expected {expected_count} entries, got {:?}",
        codes_and_messages(&whole)
    );
    assert_eq!(
        entries_naming(&whole, "FLEET_CREATED", &other_fleet_id),
        0,
        "case {label:?}: another fleet's changes belong to its own log, got {:?}",
        codes_and_messages(&whole)
    );
    let other_log = whole_event_log(&gamelift, &other_fleet_id).await;
    assert_eq!(
        other_log.len(),
        3,
        "case {label:?}: the other fleet's log holds its own create and its two locations, got \
         {:?}",
        codes_and_messages(&other_log)
    );

    // Walked a page at a time, the log reports each entry once and in the same order,
    // whatever page size the walk asks for — and the last page carries no token.
    for limit in [1_usize, 2, 3, expected_count, expected_count + 1] {
        let mut walked: Vec<Value> = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let mut request = json!({"FleetId": &fleet_id, "Limit": limit});
            if let Some(token) = &next_token {
                request["NextToken"] = json!(token);
            }
            let answered = gamelift.ok("DescribeFleetEvents", request).await;
            let page = answered["Events"].as_array().cloned().unwrap_or_default();
            assert!(
                page.len() <= limit,
                "case {label:?}: a page of at most {limit} entries, got {} ({answered})",
                page.len()
            );
            walked.extend(page);
            next_token = answered["NextToken"].as_str().map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        assert_eq!(
            walked, whole,
            "case {label:?}: a walk with Limit {limit} must report the whole log once, in order"
        );
    }

    // A token this operation did not issue names no boundary in this collection.
    let (status, body) = gamelift
        .call(
            "DescribeFleetEvents",
            &json!({"FleetId": &fleet_id, "NextToken": "not-a-token-this-service-issued"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidRequestException"),
        "case {label:?}: a foreign pagination token must be refused, got HTTP {status} with {body}"
    );

    // The time range bounds the set on the instant each event occurred. The bounds below are
    // taken from the entries' own instants with room either side, so no case turns on how a
    // timestamp rounds: the create's entries all share the instant it ran, and the add's
    // share the later instant IT ran.
    let times = event_times(&whole);
    let first = times.first().copied().unwrap_or_default();
    let last = times.last().copied().unwrap_or_default();
    assert!(
        last > first,
        "case {label:?}: the add ran after the create, so its entries are later: got {times:?}"
    );
    let midpoint = f64::midpoint(first, last);
    struct Bounds {
        label: &'static str,
        request: Value,
        expected: usize,
    }
    let rows = [
        Bounds {
            label: "a range around the whole log",
            request: json!({"StartTime": first - 60.0, "EndTime": last + 60.0}),
            expected: expected_count,
        },
        Bounds {
            label: "no start time, so entries up to the end time",
            request: json!({"EndTime": midpoint}),
            expected: created_entries,
        },
        Bounds {
            label: "no end time, so entries from the start time on",
            request: json!({"StartTime": midpoint}),
            expected: ADDED.len(),
        },
        Bounds {
            label: "a range that ends before the log begins",
            request: json!({"EndTime": first - 60.0}),
            expected: 0,
        },
        Bounds {
            label: "a range that begins after the log ends",
            request: json!({"StartTime": last + 60.0}),
            expected: 0,
        },
        Bounds {
            label: "a range that ends before it begins",
            request: json!({"StartTime": last + 60.0, "EndTime": first - 60.0}),
            expected: 0,
        },
    ];
    for row in &rows {
        let row_label = row.label;
        let mut request = row.request.clone();
        request["FleetId"] = json!(&fleet_id);
        let entries = read_fleet_events(&gamelift, request.clone()).await;
        assert_eq!(
            entries.len(),
            row.expected,
            "case {row_label:?}: expected {} entries for {request}, got {:?}",
            row.expected,
            codes_and_messages(&entries)
        );
        assert_event_log_shape(row_label, &fleet_id, &entries);
    }

    // A fleet this service does not hold has no log to read: the identifier the caller
    // supplied, in the sentence this service answers an absent fleet with.
    gamelift
        .ok("DeleteFleet", json!({"FleetId": &fleet_id}))
        .await;
    for absent in [
        fleet_id.clone(),
        "fleet-00000000-0000-0000-0000-000000000000".to_string(),
    ] {
        let (status, body) = gamelift
            .call("DescribeFleetEvents", &json!({"FleetId": &absent}))
            .await;
        let got = format!("{}|{}", error_code(&body), error_message(&body));
        let wanted = format!("NotFoundException|Cannot find fleet with ID {absent}");
        assert_eq!(
            (status, got.as_str()),
            (400, wanted.as_str()),
            "case {absent:?}: expected {wanted:?}, got HTTP {status} with {got:?}"
        );
    }
}

/// A change to a fleet SETTING the log records is recorded too, and only where the setting
/// actually changed: "FLEET_NEW_GAME_SESSION_PROTECTION_POLICY_UPDATED -- A change was made
/// to the fleet's game session protection policy setting. Event messaging includes both the
/// old and new policy setting."
///
/// The rows run over the modelled `ProtectionPolicy` values (`smithy_query
/// shape=ProtectionPolicy`), each created with one of them, re-stated — which changes
/// nothing — and then moved to the other.
#[tokio::test]
async fn the_event_log_records_a_changed_game_session_protection_policy_once() {
    /// Every value the modelled enum declares (`smithy_query shape=ProtectionPolicy`).
    const PROTECTION_POLICIES: [&str; 2] = ["NoProtection", "FullProtection"];
    /// The entry a change to that setting writes.
    const POLICY_UPDATED: &str = "FLEET_NEW_GAME_SESSION_PROTECTION_POLICY_UPDATED";

    for (index, created_with) in PROTECTION_POLICIES.iter().enumerate() {
        let updated_to = PROTECTION_POLICIES[(index + 1) % PROTECTION_POLICIES.len()];
        let label = format!("{created_with} updated to {updated_to}");
        let gamelift = GameLift::new();
        let mut request = anywhere_fleet("event-log-protection", &[CUSTOM_LOCATION]);
        request["NewGameSessionProtectionPolicy"] = json!(created_with);
        let fleet_id = create_fleet(&gamelift, request).await;

        // Re-stating the policy the fleet already holds changes nothing, so it records
        // nothing.
        gamelift
            .ok(
                "UpdateFleetAttributes",
                json!({
                    "FleetId": &fleet_id,
                    "NewGameSessionProtectionPolicy": created_with,
                }),
            )
            .await;
        let entries = whole_event_log(&gamelift, &fleet_id).await;
        assert!(
            messages_with_code(&entries, POLICY_UPDATED).is_empty(),
            "case {label:?}: re-stating the same policy changes nothing, so it records \
             nothing: got {:?}",
            codes_and_messages(&entries)
        );

        // The change is recorded once, naming both the old and the new setting.
        gamelift
            .ok(
                "UpdateFleetAttributes",
                json!({
                    "FleetId": &fleet_id,
                    "NewGameSessionProtectionPolicy": updated_to,
                }),
            )
            .await;
        let entries = whole_event_log(&gamelift, &fleet_id).await;
        assert_event_log_shape(&label, &fleet_id, &entries);
        let recorded = messages_with_code(&entries, POLICY_UPDATED);
        assert_eq!(
            recorded.len(),
            1,
            "case {label:?}: the change must be recorded once, got {:?}",
            codes_and_messages(&entries)
        );
        assert!(
            recorded[0].contains(created_with) && recorded[0].contains(updated_to),
            "case {label:?}: the entry must name both the old and the new policy, got \
             {:?}",
            recorded[0]
        );
    }
}
