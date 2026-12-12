// SPDX-License-Identifier: CC0-1.0

//! What a control-plane deletion does to a configuration session that is already
//! polling, driven end to end over HTTP.
//!
//! The rule under test is about every level of the AppConfig hierarchy and every poll of
//! a session, not about one deletion: a session's (application, environment,
//! configuration profile) triple is resolved when the session is STARTED, and a poll
//! re-resolves it to pick up a newer version in force — not to re-authorise the session.
//! So a record the control plane stops holding does not refuse the poll that follows the
//! removal, however long the client waited between polls: that poll is answered from the
//! resolution the session carries, which names the version the client already has, so it is
//! the modelled no-change 200 (empty `Configuration`, the configuration's content type, a
//! rotated `Next-Poll-Configuration-Token` and a poll interval). That first withdrawn poll
//! is what makes the refusal DUE, one withdrawal span later — a transition the CLOCK makes,
//! so it arrives whether or not anybody polls again — and from then on every poll of that
//! chain is refused with the modelled `ResourceNotFoundException` (404) naming the resource
//! that is gone. A session bound to no configuration at all has nothing to serve either way
//! and is refused at once, and `StartConfigurationSession` keeps resolving the triple live,
//! so a session started over a removed record is still refused.
//!
//! A poll served from a withdrawn binding carries the deadline it found rather than
//! recording a later one, which is what makes the refusal arrive however often the client
//! polls; a poll whose own resolution held owes no refusal at all.
//!
//! That deadline is the POLL CHAIN's: a token is bounded by time and by nothing else, so
//! every token the chain has minted and not outlived is one the client may present again,
//! and all of them carry the one deadline the first withdrawn poll recorded (and are
//! cleared together by a poll that resolves the triple live). The two tests at the end of
//! this suite are about that half of the rule — re-presenting an older token of the chain
//! can neither renew the refusal nor escape it — and the last one is about the same
//! deadline under polls that OVERLAP: a poll reads the control plane with no guard of the
//! session store held, so it decides what to record from the store under the guard it
//! records it under, and two polls of one chain in flight at once converge on the refusal
//! exactly like two that follow one another.
//!
//! The rows differ along what the rule generalises over: WHICH level the control plane
//! removes (and how many at once), whether the session had already polled when the
//! removal happened, whether the session spelled its triple by name or by id, and the
//! form, content type and version label of the configuration it was serving. Each row
//! also checks the two halves that must NOT change: a session started after the removal is
//! judged against the control plane as it stands, and an untouched hierarchy's session
//! keeps polling throughout, so nothing here is an outage of the endpoint.
//!
//! Every request goes through the router harness the polling suite sets up
//! ([`super::configuration_session_poll::Emulator`]), which mounts AppConfigData and the
//! AppConfig control plane over one shared engine: the hierarchy is created, deployed and
//! deleted through AppConfig's own operations, exactly as an operator would. The one thing
//! no operation exposes is the clock, so the instants a row needs — how long the client has
//! been idle, and the refusal having fallen due — are moved in the store
//! (`backdate_token_mint`, `expire_withdrawal_deadline`) instead of being waited out.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use service_com_amazonaws_appconfigdata_appconfigdata::state::{
    DEFAULT_POLL_INTERVAL_IN_SECONDS, WITHDRAWAL_SPAN,
};

use super::configuration_session_poll::{Emulator, Hierarchy};

/// How long each row's session has been idle when it polls after the removal: twice the
/// interval the service itself tells a client to poll at
/// (`state::DEFAULT_POLL_INTERVAL_IN_SECONDS`), so the answer below cannot depend on the
/// client having polled in the same instant as the removal. The wait is driven by
/// backdating the stored instant, never by sleeping.
const IDLE_FOR: Duration =
    Duration::from_secs(2 * DEFAULT_POLL_INTERVAL_IN_SECONDS.unsigned_abs() as u64);

/// One level of the hierarchy the control plane removes. AppConfig does not cascade the
/// resources a container owns, so a row that reaches a container lists the children it
/// has to remove first, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Removal {
    /// Every hosted configuration version the configuration profile holds.
    HostedVersions,
    ConfigurationProfile,
    Environment,
    Application,
}

/// What a poll of the removed triple must answer ONCE the withdrawal has fallen due: the
/// modelled `ResourceType` for the resource the control plane no longer holds, and the
/// input member `ReferencedBy` is keyed by where the refusal is about a resource a request
/// parameter named.
///
/// The `ResourceType` values are the five the model's `ResourceType` enum declares
/// (Application, ConfigurationProfile, Deployment, Environment, Configuration), listed in
/// `src/ops/types/shared_types.rs` as `RESOURCE_TYPE_VALUES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Withdrawn {
    resource_type: &'static str,
    /// `None` where the missing resource is the CONFIGURATION itself, which no
    /// identifier of the session names.
    referenced_by: Option<&'static str>,
}

/// What a session STARTED after the removal must answer — the half of the rule that shows
/// `StartConfigurationSession` still resolves the triple against the control plane as it
/// stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AfterRemoval {
    /// `StartConfigurationSession` is refused with the modelled
    /// `ResourceNotFoundException` naming this `ResourceType`, and the `Message` is that
    /// level's fixed "<ResourceType> not found" sentence.
    SessionRefused { resource_type: &'static str },
    /// The triple still resolves, so the session is minted — and because it is bound to no
    /// configuration at all, its first poll is refused with this `ResourceType` straight
    /// away.
    PollRefused { resource_type: &'static str },
}

/// One removal, and the configuration the victim session was being served when it
/// happened.
struct Case {
    name: &'static str,
    /// What the control plane removes, in the order it has to.
    removed: &'static [Removal],
    /// Whether the session had already polled once (so it holds the latest version) when
    /// the removal happened.
    polled_before: bool,
    /// Whether the session spelled its triple by id rather than by name — each
    /// identifier is "the ID or the name" of its level, and `ReferencedBy` echoes the
    /// spelling the session used.
    by_id: bool,
    content: &'static [u8],
    content_type: &'static str,
    version_label: Option<&'static str>,
    withdrawn: Withdrawn,
    after: AfterRemoval,
}

const CASES: &[Case] = &[
    Case {
        name: "the hosted configuration version is deleted before the session's first poll",
        removed: &[Removal::HostedVersions],
        polled_before: false,
        by_id: false,
        content: br#"{"feature":"on"}"#,
        content_type: "application/json",
        version_label: Some("v-one"),
        withdrawn: Withdrawn {
            resource_type: "Configuration",
            referenced_by: None,
        },
        after: AfterRemoval::PollRefused {
            resource_type: "Configuration",
        },
    },
    Case {
        name: "the hosted configuration version is deleted after a poll",
        removed: &[Removal::HostedVersions],
        polled_before: true,
        by_id: false,
        content: b"feature: on\n",
        content_type: "application/x-yaml",
        version_label: None,
        withdrawn: Withdrawn {
            resource_type: "Configuration",
            referenced_by: None,
        },
        after: AfterRemoval::PollRefused {
            resource_type: "Configuration",
        },
    },
    Case {
        name: "the configuration profile is deleted after a poll",
        removed: &[Removal::HostedVersions, Removal::ConfigurationProfile],
        polled_before: true,
        by_id: false,
        content: br#"{"victim":true}"#,
        content_type: "application/json",
        version_label: Some("release-1"),
        withdrawn: Withdrawn {
            resource_type: "ConfigurationProfile",
            referenced_by: Some("ConfigurationProfileIdentifier"),
        },
        after: AfterRemoval::SessionRefused {
            resource_type: "ConfigurationProfile",
        },
    },
    Case {
        name: "the configuration profile is deleted before the session's first poll",
        removed: &[Removal::HostedVersions, Removal::ConfigurationProfile],
        polled_before: false,
        by_id: true,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
        version_label: None,
        withdrawn: Withdrawn {
            resource_type: "ConfigurationProfile",
            referenced_by: Some("ConfigurationProfileIdentifier"),
        },
        after: AfterRemoval::SessionRefused {
            resource_type: "ConfigurationProfile",
        },
    },
    Case {
        name: "the environment is deleted after a poll",
        removed: &[Removal::Environment],
        polled_before: true,
        by_id: false,
        content: b"on",
        content_type: "text/plain",
        version_label: Some("flag-2"),
        withdrawn: Withdrawn {
            resource_type: "Environment",
            referenced_by: Some("EnvironmentIdentifier"),
        },
        after: AfterRemoval::SessionRefused {
            resource_type: "Environment",
        },
    },
    Case {
        name: "the environment is deleted before the session's first poll, named by id",
        removed: &[Removal::Environment],
        polled_before: false,
        by_id: true,
        content: b"feature: off\nextra: 2\n",
        content_type: "application/x-yaml",
        version_label: None,
        withdrawn: Withdrawn {
            resource_type: "Environment",
            referenced_by: Some("EnvironmentIdentifier"),
        },
        after: AfterRemoval::SessionRefused {
            resource_type: "Environment",
        },
    },
    Case {
        name: "the whole hierarchy is deleted after a poll",
        removed: &[
            Removal::HostedVersions,
            Removal::ConfigurationProfile,
            Removal::Environment,
            Removal::Application,
        ],
        polled_before: true,
        by_id: false,
        content: &[0x01, 0x02, 0x03, 0x04, 0x05, 0x06],
        content_type: "application/octet-stream",
        version_label: Some("binary-2"),
        withdrawn: Withdrawn {
            // Resolved outermost first, so the application is the level reported.
            resource_type: "Application",
            referenced_by: Some("ApplicationIdentifier"),
        },
        after: AfterRemoval::SessionRefused {
            resource_type: "Application",
        },
    },
];

/// The configuration of the hierarchy no row touches, whose session is the positive
/// control: different bytes from every victim row, so serving the wrong session's
/// configuration is visible.
const CONTROL_CONTENT: &[u8] = br#"{"control":true}"#;

/// A session already bound to a configuration KEEPS POLLING across a control-plane
/// removal: the live, unexpired token it holds is served from the resolution the session
/// carries — the no-change 200 for a client that already has that version — whichever
/// level is removed, however the session spelled its triple, whether or not it had already
/// polled and however long it has been idle. That poll is what makes the refusal due; once
/// it has fallen due, every poll of that chain is refused with the modelled
/// `ResourceNotFoundException` naming the resource that is gone, while
/// `StartConfigurationSession` is judged against the live control plane throughout and an
/// untouched hierarchy's session is undisturbed.
#[tokio::test]
async fn a_removal_leaves_a_bound_session_polling_until_the_refusal_falls_due() {
    for case in CASES {
        let name = case.name;
        let emulator = Emulator::new();

        // The positive control: a second hierarchy, polling throughout, that no removal
        // in this row touches.
        let control = emulator
            .create_hierarchy("ControlApp", "ControlEnvironment", "ControlProfile")
            .await;
        emulator
            .deploy(
                &control,
                &control.profile_id,
                CONTROL_CONTENT,
                "application/json",
                None,
            )
            .await;
        let control_token = emulator
            .session_token(
                &control.application_name,
                &control.environment_name,
                &control.profile_name,
            )
            .await;
        let control_poll = emulator.get_latest_configuration(&control_token).await;
        assert_eq!(
            control_poll.status,
            200,
            "case {name}: the control session's first poll expected 200, got {} body {}",
            control_poll.status,
            control_poll.text()
        );
        assert_eq!(
            control_poll.body.as_ref(),
            CONTROL_CONTENT,
            "case {name}: the control session must be served its own configuration, got {:?}",
            control_poll.body.as_ref()
        );
        let control_token = control_poll.next_token();

        // The victim: deployed, then a session started over it with the spelling the row
        // asks for, so the removal below takes away the records that spelling resolves
        // through.
        let victim = emulator
            .create_hierarchy("VictimApp", "VictimEnvironment", "VictimProfile")
            .await;
        emulator
            .deploy(
                &victim,
                &victim.profile_id,
                case.content,
                case.content_type,
                case.version_label,
            )
            .await;
        let (application, environment, profile) = spelled(&victim, case.by_id);
        let token = emulator
            .session_token(application, environment, profile)
            .await;

        // A row that polls first is served the deployed content and holds the latest
        // version when the removal happens; a row that does not has been served nothing
        // yet, so the poll after the removal is its first and carries the content.
        let token = if case.polled_before {
            let poll = emulator.get_latest_configuration(&token).await;
            assert_eq!(
                poll.status,
                200,
                "case {name}: the poll before the removal expected 200, got {} body {}",
                poll.status,
                poll.text()
            );
            assert_eq!(
                poll.body.as_ref(),
                case.content,
                "case {name}: the poll before the removal must serve the deployed \
                 content, got {:?}",
                poll.body.as_ref()
            );
            poll.next_token()
        } else {
            token
        };

        remove(&emulator, &victim, case.removed).await;

        // The row's session has been idle for twice the interval the service tells a client
        // to poll at, so what follows is the poll of a client honouring that cadence rather
        // than one that happened to poll in the same instant as the removal.
        emulator.backdate_token_mint(&token, IDLE_FOR);
        assert_eq!(
            emulator.withdrawal_deadline(&token),
            None,
            "case {name}: no poll has found the triple withdrawn yet, so the session can owe \
             no refusal"
        );

        // THE RULE, first half: the poll that follows the removal is SERVED from what the
        // session is bound to — the content it has not been given yet, or nothing at all
        // for a client that already has that version — and it rotates a successor token
        // the chain can go on with.
        let token = assert_served_from_its_binding(
            &emulator,
            &token,
            name,
            "the poll after the removal",
            case,
            !case.polled_before,
        )
        .await;

        // That poll is what made the refusal DUE: the successor carries the deadline...
        let deadline = emulator.withdrawal_deadline(&token).unwrap_or_else(|| {
            panic!(
                "case {name}: the poll that found the triple withdrawn must record when the \
                 refusal falls due"
            )
        });

        // ...and the chain keeps polling until it, carrying the SAME deadline rather than a
        // fresh one, so polling faster cannot postpone the refusal. The client now holds
        // that version, so this poll is the no-change answer whatever the row served above.
        emulator.postpone_withdrawal_deadline(&token);
        let postponed = emulator.withdrawal_deadline(&token);
        let token = assert_served_from_its_binding(
            &emulator,
            &token,
            name,
            "the next poll of the chain",
            case,
            false,
        )
        .await;
        assert_eq!(
            emulator.withdrawal_deadline(&token),
            postponed,
            "case {name}: a poll served from the binding must carry the deadline it found, \
             not record a later one (the deadline the removal set was {deadline:?})"
        );

        // THE RULE, second half: once the withdrawal has fallen due, the poll is refused,
        // naming the resource the control plane no longer holds...
        emulator.expire_withdrawal_deadline(&token);
        let withdrawn = Withdrawal::read(&emulator, &token).await;
        withdrawn.assert_is(
            name,
            "the poll once the withdrawal had fallen due",
            case.withdrawn,
            application,
            environment,
            profile,
        );

        // ...and that refusal is the STABLE answer, not a one-off: the same token
        // presented again is refused the same way, which is what lets a client's poll loop
        // converge on it.
        let again = Withdrawal::read(&emulator, &token).await;
        again.assert_is(
            name,
            "the next poll of the chain",
            case.withdrawn,
            application,
            environment,
            profile,
        );

        // The untouched hierarchy's session is undisturbed, which is what scopes the
        // refusal above to the removed records rather than to the endpoint — and it owes no
        // refusal, because its own resolution held.
        let control_poll = emulator.get_latest_configuration(&control_token).await;
        assert_eq!(
            control_poll.status,
            200,
            "case {name}: the control session's poll expected 200, got {} body {}",
            control_poll.status,
            control_poll.text()
        );
        assert!(
            control_poll.body.is_empty(),
            "case {name}: the control session holds the latest version, so its poll must \
             serve no content, got {:?}",
            control_poll.body.as_ref()
        );
        let control_deadline = emulator.withdrawal_deadline(&control_poll.next_token());
        assert_eq!(
            control_deadline, None,
            "case {name}: a poll whose own resolution held owes no refusal, got a deadline of \
             {control_deadline:?}"
        );

        // And a session started AFTER the removal is judged against the control plane as
        // it stands, which is where resolving the triple belongs.
        assert_after_removal(&emulator, &victim, case).await;
    }
}

/// The victim's triple as the row's session spells it: every identifier is "the ID or the
/// name" of its level.
fn spelled(victim: &Hierarchy, by_id: bool) -> (&str, &str, &str) {
    if by_id {
        (
            &victim.application_id,
            &victim.environment_id,
            &victim.profile_id,
        )
    } else {
        (
            &victim.application_name,
            &victim.environment_name,
            &victim.profile_name,
        )
    }
}

/// Poll with `token` after the removal and assert the whole no-change answer the session's
/// binding owes, answering the successor token the poll rotated.
///
/// The payload is the only part that depends on the row: a session that has already been
/// served this version is given no content and no version label ("if the client already
/// has the latest version of the configuration data, this value is empty"), and one that
/// has not is given the deployed bytes and whatever label the version carries. The content
/// type describes the session's configuration either way, so it is always reported.
async fn assert_served_from_its_binding(
    emulator: &Emulator,
    token: &str,
    case_name: &str,
    poll_name: &str,
    case: &Case,
    expect_content: bool,
) -> String {
    let poll = emulator.get_latest_configuration(token).await;
    let text = poll.text();
    assert_eq!(
        poll.status, 200,
        "case {case_name}: {poll_name} expected 200, got {} body {text}",
        poll.status
    );
    let (expected_content, expected_label): (&[u8], Option<&str>) = if expect_content {
        (case.content, case.version_label)
    } else {
        (b"", None)
    };
    assert_eq!(
        poll.body.as_ref(),
        expected_content,
        "case {case_name}: {poll_name} expected the payload {:?}, got {:?}",
        String::from_utf8_lossy(expected_content),
        poll.body.as_ref()
    );
    assert_eq!(
        poll.header("content-type"),
        Some(case.content_type),
        "case {case_name}: {poll_name} expected content type {}, got {:?}",
        case.content_type,
        poll.header("content-type")
    );
    assert_eq!(
        poll.header("version-label"),
        expected_label,
        "case {case_name}: {poll_name} expected version label {expected_label:?}, got {:?}",
        poll.header("version-label")
    );
    let interval = poll.header("next-poll-interval-in-seconds");
    assert!(
        interval.is_some_and(|seconds| seconds.parse::<i64>().is_ok_and(|seconds| seconds > 0)),
        "case {case_name}: {poll_name} expected a positive poll interval, got {interval:?}"
    );
    assert!(
        poll.header("next-poll-configuration-token").is_some(),
        "case {case_name}: {poll_name} must rotate a successor token, got {text}"
    );
    poll.next_token()
}

/// One refusal a withdrawn poll answered with, reduced to what the rule is about.
struct Withdrawal {
    status: u16,
    error_type_header: Option<String>,
    rotated: bool,
    body: serde_json::Value,
    text: String,
}

impl Withdrawal {
    async fn read(emulator: &Emulator, token: &str) -> Self {
        let reply = emulator.get_latest_configuration(token).await;
        Self {
            status: reply.status,
            error_type_header: reply.header("x-amzn-errortype").map(str::to_string),
            rotated: reply.header("next-poll-configuration-token").is_some(),
            body: reply.json(),
            text: reply.text(),
        }
    }

    /// The whole refusal: 404 `ResourceNotFoundException` naming the resource that is
    /// gone, with no configuration served and no successor token minted.
    fn assert_is(
        &self,
        case: &str,
        poll: &str,
        expected: Withdrawn,
        application: &str,
        environment: &str,
        profile: &str,
    ) {
        assert_eq!(
            self.status, 404,
            "case {case}: {poll} expected 404, got {} body {}",
            self.status, self.text
        );
        assert_eq!(
            self.error_type_header.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case}: {poll} expected the error type header, got {:?}",
            self.error_type_header
        );
        assert_eq!(
            self.body["ResourceType"].as_str(),
            Some(expected.resource_type),
            "case {case}: {poll} expected ResourceType {}, got {}",
            expected.resource_type,
            self.text
        );
        assert!(
            !self.rotated,
            "case {case}: {poll} serves nothing, so it must rotate no token, got {}",
            self.text
        );
        match expected.referenced_by {
            // A missing level of the hierarchy is named by the identifier the session
            // referenced it with, in the spelling the session used.
            Some(member) => {
                let identifier = match member {
                    "ApplicationIdentifier" => application,
                    "EnvironmentIdentifier" => environment,
                    _ => profile,
                };
                assert_eq!(
                    self.body["ReferencedBy"][member].as_str(),
                    Some(identifier),
                    "case {case}: {poll} expected ReferencedBy[{member}] to name {identifier}, \
                     got {}",
                    self.text
                );
                assert_eq!(
                    self.body["Message"].as_str(),
                    Some(format!("{} not found", expected.resource_type).as_str()),
                    "case {case}: {poll} expected the level's fixed not-found sentence, got {}",
                    self.text
                );
            }
            // The CONFIGURATION itself is what is missing, and no identifier of the
            // session names it: the message says which configuration profile has
            // nothing to serve.
            None => {
                assert!(
                    self.body["ReferencedBy"].is_null(),
                    "case {case}: {poll} names no resource parameter, so ReferencedBy must \
                     be absent, got {}",
                    self.text
                );
                assert!(
                    self.body["Message"]
                        .as_str()
                        .is_some_and(|message| message.contains(profile)),
                    "case {case}: {poll} expected a Message naming {profile}, got {}",
                    self.text
                );
            }
        }
    }
}

/// Remove each level the row names, through AppConfig's own delete operations, and read
/// the removal back so what follows is asserted against a deletion the control plane
/// really performed.
async fn remove(emulator: &Emulator, victim: &Hierarchy, removed: &[Removal]) {
    let application_id = &victim.application_id;
    let environment_id = &victim.environment_id;
    let profile_id = &victim.profile_id;
    for removal in removed {
        let paths = match removal {
            // A profile OWNS its hosted configuration versions and AppConfig does not
            // cascade them away, so each version the control plane reports is deleted by
            // the number IT reports.
            Removal::HostedVersions => hosted_version_numbers(emulator, victim)
                .await
                .into_iter()
                .map(|number| {
                    format!(
                        "/applications/{application_id}/configurationprofiles/{profile_id}\
                         /hostedconfigurationversions/{number}"
                    )
                })
                .collect(),
            Removal::ConfigurationProfile => vec![format!(
                "/applications/{application_id}/configurationprofiles/{profile_id}"
            )],
            Removal::Environment => vec![format!(
                "/applications/{application_id}/environments/{environment_id}"
            )],
            Removal::Application => vec![format!("/applications/{application_id}")],
        };
        for path in paths {
            let deleted = emulator
                .send("DELETE", &path, "application/json", &[], Bytes::new())
                .await;
            assert_eq!(
                deleted.status,
                204,
                "DELETE {path}: expected 204, got {} body {}",
                deleted.status,
                deleted.text()
            );
            let read_back = emulator
                .send("GET", &path, "application/json", &[], Bytes::new())
                .await;
            assert_eq!(
                read_back.status,
                404,
                "GET {path} after its delete: expected 404, got {} body {}",
                read_back.status,
                read_back.text()
            );
        }
    }
}

/// The hosted configuration version numbers the control plane reports for the victim's
/// configuration profile.
async fn hosted_version_numbers(emulator: &Emulator, victim: &Hierarchy) -> Vec<i64> {
    let application_id = &victim.application_id;
    let profile_id = &victim.profile_id;
    let listed = emulator
        .send(
            "GET",
            &format!(
                "/applications/{application_id}/configurationprofiles/{profile_id}\
                 /hostedconfigurationversions"
            ),
            "application/json",
            &[],
            Bytes::new(),
        )
        .await;
    assert_eq!(
        listed.status,
        200,
        "ListHostedConfigurationVersions: expected 200, got {} body {}",
        listed.status,
        listed.text()
    );
    listed.json()["Items"]
        .as_array()
        .unwrap_or_else(|| panic!("no Items in {}", listed.text()))
        .iter()
        .map(|item| {
            item["VersionNumber"]
                .as_i64()
                .unwrap_or_else(|| panic!("no VersionNumber in {item}"))
        })
        .collect()
}

/// Start a fresh session over the victim's triple after the removal and assert the row's
/// [`AfterRemoval`]: an unresolvable level is refused by `StartConfigurationSession`, and a
/// session the triple still resolves for is minted bound to no configuration, which leaves
/// its first poll nothing to serve at once.
async fn assert_after_removal(emulator: &Emulator, victim: &Hierarchy, case: &Case) {
    let name = case.name;
    let (application, environment, profile) = spelled(victim, case.by_id);
    let started = emulator
        .post_json(
            "/configurationsessions",
            &format!(
                r#"{{"ApplicationIdentifier":"{application}",
                      "EnvironmentIdentifier":"{environment}",
                      "ConfigurationProfileIdentifier":"{profile}"}}"#
            ),
        )
        .await;
    match case.after {
        AfterRemoval::SessionRefused { resource_type } => {
            assert_eq!(
                started.status,
                404,
                "case {name}: a session over the removed triple expected 404, got {} body {}",
                started.status,
                started.text()
            );
            assert_eq!(
                started.error_code(),
                "ResourceNotFoundException",
                "case {name}: expected ResourceNotFoundException, got {}",
                started.text()
            );
            assert_eq!(
                started.json()["ResourceType"].as_str(),
                Some(resource_type),
                "case {name}: expected ResourceType {resource_type}, got {}",
                started.text()
            );
            assert_eq!(
                started.json()["Message"].as_str(),
                Some(format!("{resource_type} not found").as_str()),
                "case {name}: expected the level's fixed not-found sentence, got {}",
                started.text()
            );
        }
        AfterRemoval::PollRefused { resource_type } => {
            assert_eq!(
                started.status,
                201,
                "case {name}: the triple still resolves, so the session expected 201, got {} \
                 body {}",
                started.status,
                started.text()
            );
            let token = started.string("InitialConfigurationToken");
            let poll = emulator.get_latest_configuration(&token).await;
            assert_eq!(
                poll.status,
                404,
                "case {name}: a session with nothing to serve expected 404, got {} body {}",
                poll.status,
                poll.text()
            );
            assert_eq!(
                poll.error_code(),
                "ResourceNotFoundException",
                "case {name}: expected ResourceNotFoundException, got {}",
                poll.text()
            );
            assert_eq!(
                poll.json()["ResourceType"].as_str(),
                Some(resource_type),
                "case {name}: expected ResourceType {resource_type}, got {}",
                poll.text()
            );
        }
    }
}

// =============================================================================
// The withdrawal is the POLL CHAIN's, not one token's
// =============================================================================

/// One chain whose triple is withdrawn, and which of the tokens the chain minted the
/// client re-presents afterwards.
///
/// A token is bounded by TIME and by nothing else ("to support long poll use cases, the
/// tokens are valid for up to 24 hours"), so every token a chain has minted and not yet
/// outlived is one the client may present again — the documented recovery after a poll
/// whose response it failed to persist. The rows differ along what the rule generalises
/// over: which level the control plane removes, how many tokens the chain had minted
/// before the removal, WHICH of them is re-presented, how the session spelled its triple
/// and the form and content type of the configuration it was serving.
struct ChainCase {
    name: &'static str,
    /// What the control plane removes, in the order it has to.
    removed: &'static [Removal],
    /// How many polls the chain makes before the removal, so it holds this many tokens
    /// beyond the one `StartConfigurationSession` minted.
    polls_before: usize,
    /// Which of the chain's tokens the client re-presents after the removal, counted from
    /// the one the session was started with.
    re_presented: usize,
    by_id: bool,
    content: &'static [u8],
    content_type: &'static str,
    withdrawn: Withdrawn,
}

const CHAIN_CASES: &[ChainCase] = &[
    ChainCase {
        name: "the environment is deleted and the session's own initial token is re-presented",
        removed: &[Removal::Environment],
        polls_before: 0,
        re_presented: 0,
        by_id: true,
        content: br#"{"flag":"on"}"#,
        content_type: "application/json",
        withdrawn: Withdrawn {
            resource_type: "Environment",
            referenced_by: Some("EnvironmentIdentifier"),
        },
    },
    ChainCase {
        name: "the environment is deleted after one poll and the token that poll used is \
               re-presented",
        removed: &[Removal::Environment],
        polls_before: 1,
        re_presented: 0,
        by_id: false,
        content: b"flag: on\n",
        content_type: "application/x-yaml",
        withdrawn: Withdrawn {
            resource_type: "Environment",
            referenced_by: Some("EnvironmentIdentifier"),
        },
    },
    ChainCase {
        name: "the configuration profile is deleted after three polls and the chain's first \
               token is re-presented",
        removed: &[Removal::HostedVersions, Removal::ConfigurationProfile],
        polls_before: 3,
        re_presented: 0,
        by_id: false,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
        withdrawn: Withdrawn {
            resource_type: "ConfigurationProfile",
            referenced_by: Some("ConfigurationProfileIdentifier"),
        },
    },
    ChainCase {
        name: "the whole hierarchy is deleted after three polls and a middle token of the \
               chain is re-presented",
        removed: &[
            Removal::HostedVersions,
            Removal::ConfigurationProfile,
            Removal::Environment,
            Removal::Application,
        ],
        polls_before: 3,
        re_presented: 2,
        by_id: true,
        content: b"on",
        content_type: "text/plain",
        withdrawn: Withdrawn {
            // Resolved outermost first, so the application is the level reported.
            resource_type: "Application",
            referenced_by: Some("ApplicationIdentifier"),
        },
    },
    ChainCase {
        name: "the hosted configuration versions are deleted after two polls and the token \
               the first poll used is re-presented",
        removed: &[Removal::HostedVersions],
        polls_before: 2,
        re_presented: 1,
        by_id: false,
        content: br#"{"feature":"off"}"#,
        content_type: "application/json",
        withdrawn: Withdrawn {
            resource_type: "Configuration",
            referenced_by: None,
        },
    },
];

/// RULE: what a control-plane removal withdraws is the session's TRIPLE, so the refusal it
/// owes is owed by the whole poll chain — every token of the chain carries the one deadline
/// the first poll to find the triple withdrawn recorded, so whichever still-live token the
/// client presents is served from the binding until that instant and refused with the
/// modelled `ResourceNotFoundException` from it on. Re-presenting a token the client
/// already holds is a supported client behaviour, not a way to keep a withdrawn
/// configuration alive: it can neither renew the deadline nor escape it.
#[tokio::test]
async fn the_withdrawal_is_owed_by_every_token_of_the_poll_chain() {
    for case in CHAIN_CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let victim = emulator
            .create_hierarchy("ChainApp", "ChainEnvironment", "ChainProfile")
            .await;
        emulator
            .deploy(
                &victim,
                &victim.profile_id,
                case.content,
                case.content_type,
                None,
            )
            .await;
        let (application, environment, profile) = spelled(&victim, case.by_id);

        // The chain as the client holds it: the token the session was started with, plus
        // one for each poll it has made. The client keeps them all, which the token
        // lifetime invites it to do.
        let mut chain = vec![emulator.session_token(application, environment, profile).await];
        for poll in 0..case.polls_before {
            let holding = chain
                .last()
                .expect("the chain always holds the token it was started with")
                .clone();
            let served = emulator.get_latest_configuration(&holding).await;
            assert_eq!(
                served.status,
                200,
                "case {name}: poll {poll} before the removal expected 200, got {} body {}",
                served.status,
                served.text()
            );
            chain.push(served.next_token());
        }

        remove(&emulator, &victim, case.removed).await;

        // No poll has found the triple withdrawn yet, so no token of the chain owes a
        // refusal.
        for (index, token) in chain.iter().enumerate() {
            let deadline = emulator.withdrawal_deadline(token);
            assert_eq!(
                deadline, None,
                "case {name}: token {index} of the chain expected no deadline before any poll \
                 found the triple withdrawn, got {deadline:?}"
            );
        }

        // The client re-presents the token the row names — one minted BEFORE the removal —
        // after being idle for twice the cadence the service told it to poll at.
        let presented = chain[case.re_presented].clone();
        emulator.backdate_token_mint(&presented, IDLE_FOR);
        let served = emulator.get_latest_configuration(&presented).await;
        assert_eq!(
            served.status,
            200,
            "case {name}: the re-presented token expected the no-change 200 of its binding, \
             got {} body {}",
            served.status,
            served.text()
        );
        chain.push(served.next_token());

        // THE RULE: that poll made the refusal due for the CHAIN — the entry the presented
        // token resolves to carries the deadline, and so does every other token the chain
        // has minted.
        let due = emulator
            .withdrawal_deadline(&presented)
            .unwrap_or_else(|| {
                panic!(
                    "case {name}: the poll that found the triple withdrawn must record when the \
                     refusal falls due on the token it answered"
                )
            });
        for (index, token) in chain.iter().enumerate() {
            let deadline = emulator.withdrawal_deadline(token);
            assert_eq!(
                deadline,
                Some(due),
                "case {name}: token {index} of the chain expected the chain's deadline \
                 {due:?}, got {deadline:?}"
            );
        }

        // Re-presenting the same token again cannot renew that deadline: the poll carries
        // the instant it found. The window is pushed well out first, so the verdict never
        // turns on how fast the host ran the poll before it.
        emulator.postpone_withdrawal_deadline(&presented);
        let postponed = emulator.withdrawal_deadline(&presented);
        let served = emulator.get_latest_configuration(&presented).await;
        assert_eq!(
            served.status,
            200,
            "case {name}: the same token presented again inside the span expected 200, got {} \
             body {}",
            served.status,
            served.text()
        );
        chain.push(served.next_token());
        for (index, token) in chain.iter().enumerate() {
            let deadline = emulator.withdrawal_deadline(token);
            assert_eq!(
                deadline, postponed,
                "case {name}: token {index} of the chain expected the deadline the poll found \
                 ({postponed:?}), not a later one, got {deadline:?}"
            );
        }

        // THE RULE, second half: once the withdrawal has fallen due, EVERY token of the
        // chain is refused — an older token is no way back to the withdrawn configuration.
        for token in &chain {
            emulator.expire_withdrawal_deadline(token);
        }
        for (index, token) in chain.iter().enumerate() {
            let withdrawn = Withdrawal::read(&emulator, token).await;
            withdrawn.assert_is(
                name,
                &format!("the poll presenting token {index} once the withdrawal had fallen due"),
                case.withdrawn,
                application,
                environment,
                profile,
            );
        }
    }
}

/// RULE, the other way round: the deadline a withdrawn poll recorded is the chain's, so a
/// poll whose OWN resolution of the triple holds clears it from every token of the chain —
/// a configuration the control plane has in force again is withdrawn from nobody, whichever
/// of its tokens the client goes on with.
#[tokio::test]
async fn a_poll_whose_resolution_holds_clears_the_withdrawal_from_every_token_of_the_chain() {
    const WITHDRAWN: &[u8] = br#"{"release":"first"}"#;
    const RESTORED: &[u8] = br#"{"release":"second"}"#;

    let emulator = Emulator::new();
    let hierarchy = emulator
        .create_hierarchy("RestoredApp", "RestoredEnvironment", "RestoredProfile")
        .await;
    let deployment = emulator
        .deploy_numbered(
            &hierarchy,
            &hierarchy.profile_id,
            WITHDRAWN,
            "application/json",
            None,
        )
        .await;
    let mut chain = vec![
        emulator
            .session_token(
                &hierarchy.application_id,
                &hierarchy.environment_id,
                &hierarchy.profile_id,
            )
            .await,
    ];
    let served = emulator.get_latest_configuration(&chain[0]).await;
    assert_eq!(
        served.status,
        200,
        "the first poll expected 200, got {} body {}",
        served.status,
        served.text()
    );
    chain.push(served.next_token());

    // Undoing the deployment leaves the profile with nothing in force in that environment,
    // which is a triple the poll can no longer re-resolve.
    emulator.stop_deployment(&hierarchy, deployment).await;
    let served = emulator
        .get_latest_configuration(chain.last().expect("the chain holds a token"))
        .await;
    assert_eq!(
        served.status,
        200,
        "the poll after the deployment was undone expected the no-change 200 of its \
         binding, got {} body {}",
        served.status,
        served.text()
    );
    chain.push(served.next_token());
    for (index, token) in chain.iter().enumerate() {
        assert!(
            emulator.withdrawal_deadline(token).is_some(),
            "token {index} of the chain expected the chain's withdrawal deadline once a poll \
             found the triple withdrawn, got None"
        );
    }

    // A fresh deployment puts a configuration in force again, so the next poll's own
    // resolution holds — and it holds for the chain, not for the token that happened to
    // make it: the poll presents the chain's FIRST token, and every token is cleared.
    emulator
        .deploy(
            &hierarchy,
            &hierarchy.profile_id,
            RESTORED,
            "application/json",
            None,
        )
        .await;
    let served = emulator.get_latest_configuration(&chain[0]).await;
    assert_eq!(
        served.status,
        200,
        "the poll after the configuration was deployed again expected 200, got {} body {}",
        served.status,
        served.text()
    );
    assert_eq!(
        served.body.as_ref(),
        RESTORED,
        "the poll whose resolution held must serve the configuration now in force, got {:?}",
        String::from_utf8_lossy(&served.body)
    );
    chain.push(served.next_token());
    for (index, token) in chain.iter().enumerate() {
        let deadline = emulator.withdrawal_deadline(token);
        assert_eq!(
            deadline, None,
            "token {index} of the chain expected no deadline once a poll resolved the triple \
             live, got {deadline:?}"
        );
    }

    // So the tokens an earlier withdrawn poll put a deadline on keep polling: the chain owes
    // no refusal at all.
    for (index, token) in chain.clone().iter().enumerate() {
        let served = emulator.get_latest_configuration(token).await;
        assert_eq!(
            served.status,
            200,
            "token {index} of a restored chain expected 200, got {} body {}",
            served.status,
            served.text()
        );
    }
}

// =============================================================================
// Polls of one chain that OVERLAP cannot postpone the refusal
// =============================================================================

/// One poll of a withdrawn chain parked mid-flight, and where the chain's deadline stood
/// when that poll got to record its own.
///
/// A poll reads the AppConfig control plane with NO guard of the session store held, so two
/// polls of one chain can be inside that window at the same time — every token a chain has
/// minted stays usable for its whole lifetime, which is what invites a client to keep more
/// than one poll in flight. The rows differ along what the rule generalises over: WHICH
/// token of the chain the parked poll presents, and whether the deadline the other poll
/// recorded while it was parked has already fallen due when it resumes.
#[derive(Debug, Clone, Copy)]
struct OverlapCase {
    name: &'static str,
    /// Which token of the chain the parked poll presents, counted from the one the session
    /// was started with; the other live token of the chain is the one the overlapping poll
    /// answers.
    presented: usize,
    /// Whether the deadline recorded while the poll was parked has already fallen due by
    /// the time it resumes.
    already_due: bool,
}

const OVERLAP_CASES: &[OverlapCase] = &[
    OverlapCase {
        name: "the parked poll presents the token the session was started with, and the \
               deadline recorded while it was parked has not fallen due",
        presented: 0,
        already_due: false,
    },
    OverlapCase {
        name: "the parked poll presents the successor its first poll minted, and the \
               deadline recorded while it was parked has not fallen due",
        presented: 1,
        already_due: false,
    },
    OverlapCase {
        name: "the parked poll presents the token the session was started with, and the \
               deadline recorded while it was parked has fallen due",
        presented: 0,
        already_due: true,
    },
    OverlapCase {
        name: "the parked poll presents the successor its first poll minted, and the \
               deadline recorded while it was parked has fallen due",
        presented: 1,
        already_due: true,
    },
];

/// The configuration the overlapping rows deploy, and the content type it is served with.
const OVERLAP_CONTENT: &[u8] = br#"{"overlapping":"polls"}"#;
/// See [`OVERLAP_CONTENT`].
const OVERLAP_CONTENT_TYPE: &str = "application/json";

/// How far clear of the withdrawal span a row puts the deadline the overlapping poll
/// recorded: well past it for a row whose refusal has fallen due, well short of it for one
/// whose has not. So which side of the span a row is about never turns on how fast the host
/// ran the calls before it.
const WELL_CLEAR: Duration = Duration::from_secs(60);

/// How long a row waits for a condition the parked poll's own thread has to reach.
/// Generous, because it bounds a wait rather than measuring one: the condition holds within
/// microseconds of that thread being scheduled.
const OVERLAP_PATIENCE: Duration = Duration::from_secs(60);

/// How long a row gives a parked call to reach the control-plane read it parks on.
///
/// The call CANNOT finish while the row holds that store, so this bound is not what the
/// assertions rest on — it is what gives the call its turn on a thread of its own. Shared
/// with every suite that parks a call on that read.
pub(crate) const OVERLAP_SETTLING: Duration = Duration::from_secs(3);

/// How long a row waits between two looks at a condition.
pub(crate) const OVERLAP_LOOK_AGAIN: Duration = Duration::from_millis(20);

/// RULE: the instant a withdrawn chain's refusal falls due is recorded ONCE — by the first
/// poll of the chain to find the triple withdrawn — and every later poll of that chain
/// carries the instant the chain already holds, so no number of polls can move it. A poll
/// decides that from the session store under the guard it records its rotation under, never
/// from what it read before releasing that store to go and read the control plane, so polls
/// of one chain that overlap converge on the modelled `ResourceNotFoundException` exactly
/// like polls that follow one another.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn overlapping_polls_of_one_chain_cannot_postpone_the_refusal() {
    const WITHDRAWN: Withdrawn = Withdrawn {
        resource_type: "Environment",
        referenced_by: Some("EnvironmentIdentifier"),
    };

    for case in OVERLAP_CASES.iter().copied() {
        let name = case.name;
        let emulator = Arc::new(Emulator::new());
        let victim = emulator
            .create_hierarchy("OverlapApp", "OverlapEnvironment", "OverlapProfile")
            .await;
        emulator
            .deploy(
                &victim,
                &victim.profile_id,
                OVERLAP_CONTENT,
                OVERLAP_CONTENT_TYPE,
                None,
            )
            .await;

        // The chain as the client holds it: the token the session was started with and the
        // successor its first poll minted, both still live, so either can be presented and
        // the other is the one an overlapping poll answers.
        let initial = emulator
            .session_token(
                &victim.application_id,
                &victim.environment_id,
                &victim.profile_id,
            )
            .await;
        let served = emulator.get_latest_configuration(&initial).await;
        assert_eq!(
            served.status,
            200,
            "case {name}: the poll before the removal expected 200, got {} body {}",
            served.status,
            served.text()
        );
        let mut chain = vec![initial, served.next_token()];

        remove(&emulator, &victim, &[Removal::Environment]).await;

        // Park one poll of the chain exactly where the overlap this rule is about happens:
        // the control-plane read, which takes THAT store's lock and which a poll makes with
        // no guard of the session store held. The guard is taken before the poll is
        // dispatched, so the poll has read the session it answers — finding the chain owing
        // no refusal yet — and cannot get as far as recording its rotation until this row
        // lets go of it.
        let presented = chain[case.presented].clone();
        let control_plane = emulator.control_plane();
        let parked = control_plane.lock();
        let dispatched = Arc::new(AtomicBool::new(false));
        let polling = std::thread::spawn({
            let emulator = Arc::clone(&emulator);
            let dispatched = Arc::clone(&dispatched);
            let presented = presented.clone();
            move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("the parked poll's own runtime is built");
                runtime.block_on(async move {
                    dispatched.store(true, Ordering::SeqCst);
                    emulator.get_latest_configuration(&presented).await
                })
            }
        });
        wait_for(name, "the poll was dispatched", || {
            dispatched.load(Ordering::SeqCst)
        });
        // Give the poll its turn on its own thread, looking again rather than waiting a
        // fixed time: it cannot finish while this row holds the control-plane store, so this
        // loop ends at its deadline and the poll is then parked on that read.
        let settled = Instant::now() + OVERLAP_SETTLING;
        while !polling.is_finished() && Instant::now() < settled {
            std::thread::sleep(OVERLAP_LOOK_AGAIN);
        }
        assert!(
            !polling.is_finished(),
            "case {name}: the poll must still be in flight, parked on the control-plane read \
             whose store this row is holding"
        );

        // The overlap itself: ANOTHER poll of the same chain, which found the triple
        // withdrawn while this one was parked, records when the refusal falls due. It is the
        // store's own call for it, made on another live token of the chain, exactly as that
        // poll's own rotation makes it — from an instant a whole span in the past for a row
        // whose refusal has already fallen due, and one well short of the span for a row
        // whose has not.
        let other = chain[1 - case.presented].clone();
        let recorded = {
            let state = emulator.state();
            let mut store = state.lock();
            let found_withdrawn_at = if case.already_due {
                SystemTime::now() - (WITHDRAWAL_SPAN + WELL_CLEAR)
            } else {
                SystemTime::now() + WELL_CLEAR
            };
            store.withdraw_chain(&other, found_withdrawn_at)
        };

        // Let the parked poll run on into the lookup and the rotation it makes under the
        // session store's own guard.
        drop(parked);
        let answered = polling.join().expect("the parked poll ran to completion");
        assert_eq!(
            answered.status,
            200,
            "case {name}: the parked poll had already resolved what it serves, so it expected \
             200, got {} body {}",
            answered.status,
            answered.text()
        );
        // The token the session was STARTED with has been served nothing yet, so its poll
        // carries the content; the successor already holds that version, so its poll is the
        // no-change answer.
        let expected_payload: &[u8] = if case.presented == 0 {
            OVERLAP_CONTENT
        } else {
            b""
        };
        assert_eq!(
            answered.body.as_ref(),
            expected_payload,
            "case {name}: the parked poll expected the payload {:?}, got {:?}",
            String::from_utf8_lossy(expected_payload),
            answered.body.as_ref()
        );
        chain.push(answered.next_token());

        // THE RULE: the deadline the overlapping poll recorded STANDS. The poll that was in
        // flight while it was recorded carries that instant — onto the successor it minted
        // and onto every other token of the chain — instead of minting a fresh one from the
        // session it had read before it released the store.
        for (index, token) in chain.iter().enumerate() {
            let deadline = emulator.withdrawal_deadline(token);
            assert_eq!(
                deadline,
                Some(recorded),
                "case {name}: token {index} of the chain expected the deadline the chain \
                 already carried ({recorded:?}), not a later one, got {deadline:?}"
            );
        }

        // And what the deadline is FOR: once it has fallen due every token of the chain is
        // refused with the modelled `ResourceNotFoundException` naming the resource that is
        // gone, and until then every token is still served from the binding — on the instant
        // the first withdrawn poll recorded, never on one the overlap pushed out.
        for (index, token) in chain.clone().iter().enumerate() {
            if case.already_due {
                let withdrawn = Withdrawal::read(&emulator, token).await;
                withdrawn.assert_is(
                    name,
                    &format!("the poll presenting token {index} after the overlap"),
                    WITHDRAWN,
                    &victim.application_id,
                    &victim.environment_id,
                    &victim.profile_id,
                );
            } else {
                let still_served = emulator.get_latest_configuration(token).await;
                assert_eq!(
                    still_served.status,
                    200,
                    "case {name}: token {index} expected 200 while the chain's deadline has \
                     not fallen due, got {} body {}",
                    still_served.status,
                    still_served.text()
                );
                let rotated = still_served.next_token();
                let deadline = emulator.withdrawal_deadline(&rotated);
                assert_eq!(
                    deadline,
                    Some(recorded),
                    "case {name}: the successor rotated by the poll of token {index} expected \
                     the chain's deadline {recorded:?}, got {deadline:?}"
                );
            }
        }
    }
}

/// Look again until `condition` holds, or [`OVERLAP_PATIENCE`] has passed without it
/// holding.
///
/// What is waited for is another thread's progress, so the row waits for the CONDITION and
/// never for a fixed time; it pauses between looks rather than spinning. Shared with every
/// suite that parks a call on the control-plane read.
pub(crate) fn wait_for(case: &str, what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + OVERLAP_PATIENCE;
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "case {case}: {what} never happened"
        );
        std::thread::sleep(OVERLAP_LOOK_AGAIN);
    }
}
