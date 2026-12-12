// SPDX-License-Identifier: CC0-1.0

//! What a session identifier given as a NAME resolves to, driven end to end over HTTP.
//!
//! The rule under test is about identifier resolution at every level of the hierarchy,
//! not about one application or one rename: a session identifier spelled as a NAME is
//! bound, the first time the data plane resolves it, to the id of the record it resolved
//! to, and that binding is what answers the name afterwards. So a control-plane rename
//! neither breaks the freed name (it keeps serving the record that held it, for a new
//! session and for one already polling) nor hands it to the record that claims it next
//! (which stays reachable only by its id). An identifier spelled as an ID is unaffected:
//! an id addresses one record for as long as that record exists.
//!
//! Every case drives real requests through the router harness the polling suite sets up
//! ([`super::configuration_session_poll::Emulator`]), which mounts AppConfigData and the
//! AppConfig control plane over one shared engine: the hierarchy is created, deployed,
//! renamed and re-created through AppConfig's own operations, exactly as an operator
//! would, so every name a session resolves comes from the emulator's own state.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use bytes::Bytes;
use service_com_amazonaws_appconfigdata_appconfigdata::state::{
    LearnedName, RESOURCE_TYPE_APPLICATION, RESOURCE_TYPE_CONFIGURATION_PROFILE,
    RESOURCE_TYPE_ENVIRONMENT,
};

use super::configuration_session_poll::{Emulator, Hierarchy};
use super::deletion_does_not_break_a_bound_session::{
    wait_for, OVERLAP_LOOK_AGAIN, OVERLAP_SETTLING,
};

/// One level of the AppConfig hierarchy, as a case names the levels it renames and the
/// level whose freed name another record then claims.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Application,
    Environment,
    ConfigurationProfile,
}

/// A rename to the shortest name AppConfig accepts: `Name` and `LongName` are both
/// `@length min 1` (`smithy_query(query="shape",shape="Name,LongName")` on the AppConfig
/// model).
const SHORTEST_NAME: &str = "A";

/// A rename to the longest name an application or an environment accepts: `Name` is
/// `@length 1..64` (same source as [`SHORTEST_NAME`]).
const LONGEST_NAME: &str =
    "0123456789012345678901234567890123456789012345678901234567890123";

/// A rename to the longest name a configuration profile accepts: its `Name` targets
/// `LongName`, `@length 1..128` (same source as [`SHORTEST_NAME`]).
const LONGEST_PROFILE_NAME: &str = "0123456789012345678901234567890123456789012345678901234567890123\
     4567890123456789012345678901234567890123456789012345678901234567";

// The two rename targets above are the modelled maxima, so a row that drifted off the
// bound would silently stop testing it.
const _: () = assert!(LONGEST_NAME.len() == 64);
const _: () = assert!(LONGEST_PROFILE_NAME.len() == 128);

/// What a session over a triple answered: the configuration its first poll served, or
/// the refusal the session was denied with.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Served {
    /// The bytes `GetLatestConfiguration` served the session's first poll.
    Configuration(Vec<u8>),
    /// `StartConfigurationSession` was refused: the HTTP status, the modelled error code
    /// and the whole `Message`.
    Refused {
        status: u16,
        code: String,
        message: String,
    },
}

/// One rename, and what happens to the name it frees. The rows differ along what the
/// rule generalises over: WHICH level is renamed (and how many at once), whether another
/// record then claims the freed name, the shape of the new name (including both ends of
/// the modelled length range), and the form and content type of the configuration
/// served.
struct Case {
    name: &'static str,
    /// The levels the control plane renames.
    renamed: &'static [Level],
    /// The name each renamed level is given.
    rename_to: &'static str,
    /// The level whose freed name a NEW record then claims, with its own deployed
    /// configuration; it is always one of `renamed`.
    reclaimed_by: Option<Level>,
    /// The configuration deployed for the original triple.
    content: &'static [u8],
    content_type: &'static str,
}

const CASES: &[Case] = &[
    Case {
        name: "the application is renamed, its old name left free",
        renamed: &[Level::Application],
        rename_to: "RenamedApplication",
        reclaimed_by: None,
        content: br#"{"restored":true}"#,
        content_type: "application/json",
    },
    Case {
        name: "the application is renamed to the shortest name and a second application \
               claims the freed one",
        renamed: &[Level::Application],
        rename_to: SHORTEST_NAME,
        reclaimed_by: Some(Level::Application),
        content: b"on",
        content_type: "text/plain",
    },
    Case {
        name: "the environment is renamed to the longest name and a new environment claims \
               the freed one",
        renamed: &[Level::Environment],
        rename_to: LONGEST_NAME,
        reclaimed_by: Some(Level::Environment),
        content: b"feature: on\nextra: 2\n",
        content_type: "application/x-yaml",
    },
    Case {
        name: "the configuration profile is renamed to the longest name and a new profile \
               claims the freed one",
        renamed: &[Level::ConfigurationProfile],
        rename_to: LONGEST_PROFILE_NAME,
        reclaimed_by: Some(Level::ConfigurationProfile),
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
    },
    Case {
        name: "all three levels are renamed at once, to one name each level now carries",
        renamed: &[
            Level::Application,
            Level::Environment,
            Level::ConfigurationProfile,
        ],
        rename_to: "Shifted",
        reclaimed_by: None,
        content: br#"{"tier":"one"}"#,
        content_type: "application/json",
    },
];

/// The configuration the record that claims a freed name deploys for itself — different
/// bytes from [`Case::content`], so serving the wrong record is visible.
const RECLAIMED_CONTENT: &[u8] = br#"{"owner":"the record that claimed the name"}"#;

/// The modelled `Message` a refused session carries: fixed text of the form
/// "<ResourceType> not found", interpolating nothing from the request.
const CONFIGURATION_PROFILE_NOT_FOUND: &str = "ConfigurationProfile not found";

/// A renamed record keeps serving the name it used to carry — for a session started
/// afterwards, for the session already polling it, and whichever level was renamed —
/// while the record that claims that freed name does not inherit it.
#[tokio::test]
async fn a_name_keeps_resolving_to_the_record_it_first_resolved_to() {
    for case in CASES {
        let name = case.name;
        let emulator = Emulator::new();
        let original = emulator
            .create_hierarchy("MyApp", "Prod", "MyProfile")
            .await;
        emulator
            .deploy(
                &original,
                &original.profile_id,
                case.content,
                case.content_type,
                None,
            )
            .await;
        let deployed = Served::Configuration(case.content.to_vec());

        // Positive control, and what binds the three names: the triple serves its
        // deployed configuration while the control plane still carries those names.
        let served = serve(
            &emulator,
            &original.application_name,
            &original.environment_name,
            &original.profile_name,
        )
        .await;
        assert_eq!(
            served, deployed,
            "case {name}: before any rename the names must serve the deployed \
             configuration, got {served:?}"
        );

        // A session that is already polling when the rename happens, so the rule is
        // asserted for an in-flight consumer too, not only for a fresh session.
        let active = emulator
            .session_token(
                &original.application_name,
                &original.environment_name,
                &original.profile_name,
            )
            .await;
        let first_poll = emulator.get_latest_configuration(&active).await;
        assert_eq!(
            first_poll.status,
            200,
            "case {name}: the active session's first poll expected 200, got {} body {}",
            first_poll.status,
            first_poll.text()
        );
        let next_token = first_poll.next_token();

        // The control plane renames each level the case names, and reports the new name
        // back, so what follows is asserted against a rename the control plane really
        // performed.
        let renamed = rename_levels(&emulator, &original, case).await;

        // The new names resolve (they are resolved against the control plane for the
        // first time here) ...
        let served = serve(
            &emulator,
            &renamed.application_name,
            &renamed.environment_name,
            &renamed.profile_name,
        )
        .await;
        assert_eq!(
            served, deployed,
            "case {name}: the new names must serve the deployed configuration, \
             got {served:?}"
        );

        // ... the ids resolve, because an id addresses one record for as long as it
        // exists ...
        let served = serve(
            &emulator,
            &original.application_id,
            &original.environment_id,
            &original.profile_id,
        )
        .await;
        assert_eq!(
            served, deployed,
            "case {name}: the id triple must serve the deployed configuration, \
             got {served:?}"
        );

        // ... and so do the names the records no longer carry.
        let served = serve(
            &emulator,
            &original.application_name,
            &original.environment_name,
            &original.profile_name,
        )
        .await;
        assert_eq!(
            served, deployed,
            "case {name}: the freed names must still serve the configuration of the \
             records that held them, got {served:?}"
        );

        // Exactly the names that were resolved are bound: the original three, plus the
        // new name of each renamed level. The id triple bound nothing — an id needs no
        // binding — and re-resolving a name that is already bound bound nothing again.
        let bound = emulator.state().lock().name_bindings().len();
        let expected_bound = 3 + case.renamed.len();
        assert_eq!(
            bound, expected_bound,
            "case {name}: expected {expected_bound} bound names, got {bound}"
        );
        // The session already polling is undisturbed: its next poll is served, and
        // carries no content because the version it last received is still the one in
        // force.
        let poll = emulator.get_latest_configuration(&next_token).await;
        assert_eq!(
            poll.status,
            200,
            "case {name}: a rename must not break an active session's poll, got {} body {}",
            poll.status,
            poll.text()
        );
        assert!(
            poll.body.is_empty(),
            "case {name}: the version is unchanged, so the poll must serve no content, \
             got {:?}",
            poll.body.as_ref()
        );

        let Some(level) = case.reclaimed_by else {
            continue;
        };
        // A NEW record claims the freed name and deploys a configuration of its own. The
        // freed name still answers for the record that held it — never for the claimant,
        // which is reachable by its own id and names only.
        let claimant = reclaim(&emulator, &original, level).await;
        let bound_before = emulator.state().lock().name_bindings().len();
        let served = serve(
            &emulator,
            &original.application_name,
            &original.environment_name,
            &original.profile_name,
        )
        .await;
        assert_eq!(
            served, deployed,
            "case {name}: a reclaimed name must keep serving the record that held it, \
             got {served:?}"
        );
        let served = serve(
            &emulator,
            &claimant.application_name,
            &claimant.environment_name,
            &claimant.profile_name,
        )
        .await;
        let expected = match level {
            // The claimant is a second application, so the freed application name scopes
            // the request to the application that held it, under which the claimant's own
            // environment and configuration profile names resolve to nothing: the
            // configuration profile is the level reported.
            Level::Application => Served::Refused {
                status: 404,
                code: "ResourceNotFoundException".to_string(),
                message: CONFIGURATION_PROFILE_NOT_FOUND.to_string(),
            },
            // The claimant is a sibling under the same application, so the request
            // resolves — to the record that held the name, whose configuration it serves
            // rather than the claimant's.
            Level::Environment | Level::ConfigurationProfile => deployed.clone(),
        };
        assert_eq!(
            served, expected,
            "case {name}: the record claiming the freed name must not inherit it, \
             expected {expected:?}, got {served:?}"
        );
        // Nothing the claimant's own names reached bound anything new: every name in
        // those requests was already bound, and a refused session persists nothing.
        let bound_after = emulator.state().lock().name_bindings().len();
        assert_eq!(
            bound_after, bound_before,
            "case {name}: expected {bound_before} bound names still, got {bound_after}"
        );
    }
}

/// Start a session over a triple and report what it answered: the bytes its first poll
/// served, or the refusal the session was denied with.
async fn serve(emulator: &Emulator, application: &str, environment: &str, profile: &str) -> Served {
    let reply = emulator
        .post_json(
            "/configurationsessions",
            &format!(
                r#"{{"ApplicationIdentifier":"{application}",
                      "EnvironmentIdentifier":"{environment}",
                      "ConfigurationProfileIdentifier":"{profile}"}}"#
            ),
        )
        .await;
    if reply.status != 201 {
        return Served::Refused {
            status: reply.status,
            code: reply.error_code(),
            message: reply.string("Message"),
        };
    }
    let token = reply.string("InitialConfigurationToken");
    let poll = emulator.get_latest_configuration(&token).await;
    assert_eq!(
        poll.status,
        200,
        "the poll of a minted session expected 200, got {} body {}",
        poll.status,
        poll.text()
    );
    Served::Configuration(poll.body.to_vec())
}

/// Rename every level the case names through AppConfig's own update operations, and
/// answer the hierarchy as the control plane now reports it.
async fn rename_levels(emulator: &Emulator, original: &Hierarchy, case: &Case) -> Hierarchy {
    let application_id = &original.application_id;
    let environment_id = &original.environment_id;
    let profile_id = &original.profile_id;
    let mut renamed = original.clone();
    for level in case.renamed {
        let path = match level {
            Level::Application => format!("/applications/{application_id}"),
            Level::Environment => {
                format!("/applications/{application_id}/environments/{environment_id}")
            }
            Level::ConfigurationProfile => {
                format!("/applications/{application_id}/configurationprofiles/{profile_id}")
            }
        };
        let updated = emulator
            .send(
                "PATCH",
                &path,
                "application/json",
                &[],
                Bytes::copy_from_slice(format!(r#"{{"Name":"{}"}}"#, case.rename_to).as_bytes()),
            )
            .await;
        assert_eq!(
            updated.status,
            200,
            "rename of {level:?} to {}: expected 200, got {} body {}",
            case.rename_to,
            updated.status,
            updated.text()
        );
        // Read the name back through the control plane's own reader: the rename under
        // test is the one AppConfig reports, not the one the request asked for.
        let read_back = emulator
            .send("GET", &path, "application/json", &[], Bytes::new())
            .await;
        assert_eq!(
            read_back.string("Name"),
            case.rename_to,
            "rename of {level:?}: the control plane must report the new name, got {}",
            read_back.text()
        );
        match level {
            Level::Application => renamed.application_name = case.rename_to.to_string(),
            Level::Environment => renamed.environment_name = case.rename_to.to_string(),
            Level::ConfigurationProfile => renamed.profile_name = case.rename_to.to_string(),
        }
    }
    renamed
}

/// Create a new record that claims the name `level` freed, with a deployed configuration
/// of its own ([`RECLAIMED_CONTENT`]), and answer the triple that addresses it by name.
///
/// For the application level the claimant is a whole second hierarchy; for a child level
/// it is a sibling under the same application, so the other two names of the triple are
/// the ones the original hierarchy still answers to.
async fn reclaim(emulator: &Emulator, original: &Hierarchy, level: Level) -> Hierarchy {
    match level {
        Level::Application => {
            let claimant = emulator
                .create_hierarchy(
                    &original.application_name,
                    "ClaimantEnvironment",
                    "ClaimantProfile",
                )
                .await;
            emulator
                .deploy(
                    &claimant,
                    &claimant.profile_id,
                    RECLAIMED_CONTENT,
                    "application/json",
                    None,
                )
                .await;
            claimant
        }
        Level::Environment => {
            let environment_id = emulator
                .create_environment(&original.application_id, &original.environment_name)
                .await;
            let claimant = Hierarchy {
                environment_id,
                ..original.clone()
            };
            emulator
                .deploy(
                    &claimant,
                    &claimant.profile_id,
                    RECLAIMED_CONTENT,
                    "application/json",
                    None,
                )
                .await;
            claimant
        }
        Level::ConfigurationProfile => {
            let profile_id = emulator
                .create_profile(&original.application_id, &original.profile_name)
                .await;
            let claimant = Hierarchy {
                profile_id,
                ..original.clone()
            };
            emulator
                .deploy(
                    &claimant,
                    &claimant.profile_id,
                    RECLAIMED_CONTENT,
                    "application/json",
                    None,
                )
                .await;
            claimant
        }
    }
}

// =============================================================================
// Two starts that OVERLAP on the name they resolve
// =============================================================================

/// The configuration deployed for the record whose name the overlapping call re-points:
/// the record a resolution made from a bindings copy read before the control plane was
/// consulted would answer with.
const ORIGINAL_CONTENT: &[u8] = br#"{"record":"the one the control plane carries the name"}"#;
/// See [`ORIGINAL_CONTENT`].
const ORIGINAL_CONTENT_TYPE: &str = "application/json";

/// The names the records the overlapping call's binding points at are created with — none
/// of them a name any request in these rows spells, so they are reached only through that
/// binding or by their own id.
const OTHER_APPLICATION: &str = "OtherApplication";
/// See [`OTHER_APPLICATION`].
const SIBLING_ENVIRONMENT: &str = "BackupEnvironment";
/// See [`OTHER_APPLICATION`].
const SIBLING_PROFILE: &str = "BackupProfile";

/// One pair of overlapping `StartConfigurationSession` calls, named by the level whose
/// name the other call bound while this one was reading the control plane.
///
/// The rows differ along what the rule generalises over: WHICH level of the hierarchy the
/// contended name names (and therefore whether that name is scoped to the account or to
/// the parent application), how the triple's other two identifiers are spelled, and the
/// form and content type of the configuration the record the binding names has deployed.
struct OverlapCase {
    name: &'static str,
    /// The level whose name the overlapping call bound to a record of its own.
    level: Level,
    /// That record's own deployed configuration — different bytes and a different media
    /// type per row, so WHICH record the parked call resolved to is visible in what its
    /// session serves.
    content: &'static [u8],
    content_type: &'static str,
    /// How many names are bound once the parked call has committed: the one the
    /// overlapping call bound, plus every name the parked call resolved for the first time
    /// in the scope that binding pointed it at.
    bound_names: usize,
}

const OVERLAP_CASES: &[OverlapCase] = &[
    OverlapCase {
        name: "the overlapping call bound the application name, scoped to the account",
        level: Level::Application,
        content: br#"{"claimed":"by another application"}"#,
        content_type: "application/json",
        // The application name, plus the environment and the configuration profile names
        // the parked call then resolved under the application that binding named.
        bound_names: 3,
    },
    OverlapCase {
        name: "the overlapping call bound the environment name, scoped to its application",
        level: Level::Environment,
        content: b"claimed: by another environment\n",
        content_type: "application/x-yaml",
        // Only the environment name: the other two identifiers are spelled as ids, and an
        // id is bound to nothing.
        bound_names: 1,
    },
    OverlapCase {
        name: "the overlapping call bound the configuration profile name, scoped to its \
               application",
        level: Level::ConfigurationProfile,
        content: &[0x00, 0x9f, 0x92, 0x96, 0xff],
        content_type: "application/octet-stream",
        bound_names: 1,
    },
];

/// RULE: which record a session identifier spelled as a NAME resolves to, and which
/// binding is recorded for that name, are both decided from the bindings this service's
/// store holds when the session is written — never from a copy read before the store was
/// released to go and read the control plane. So a name another `StartConfigurationSession`
/// bound while this one was resolving answers for the record THAT binding names, and the
/// binding it recorded is left standing: two starts naming one name that overlap settle on
/// the same record as two that follow one another.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_overlapping_start_cannot_re_point_a_bound_name() {
    for case in OVERLAP_CASES {
        let name = case.name;
        let emulator = Arc::new(Emulator::new());
        let original = emulator
            .create_hierarchy("MyApp", "Prod", "MyProfile")
            .await;
        emulator
            .deploy(
                &original,
                &original.profile_id,
                ORIGINAL_CONTENT,
                ORIGINAL_CONTENT_TYPE,
                None,
            )
            .await;
        // The record the overlapping call's binding points at, with a deployed
        // configuration of its own, and the triple as the parked call spells it: the
        // contended level by NAME, the other two levels by id for a row whose name is
        // scoped to the application.
        let (triple, claimant_id) = set_up_claimant(&emulator, &original, case).await;

        // Park a start exactly where the overlap this rule is about happens: the
        // control-plane read, which takes THAT store's lock and which a start makes with no
        // guard of the session store held. The guard is taken before the start is
        // dispatched, so the call has read the bindings it resolves with and cannot get as
        // far as recording anything until this row lets go of it.
        let control_plane = emulator.control_plane();
        let parked = control_plane.lock();
        let dispatched = Arc::new(AtomicBool::new(false));
        let starting = std::thread::spawn({
            let emulator = Arc::clone(&emulator);
            let dispatched = Arc::clone(&dispatched);
            let triple = triple.clone();
            move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("the parked start's own runtime is built");
                runtime.block_on(async move {
                    dispatched.store(true, Ordering::SeqCst);
                    emulator
                        .post_json("/configurationsessions", &triple.body())
                        .await
                })
            }
        });
        wait_for(name, "the start was dispatched", || {
            dispatched.load(Ordering::SeqCst)
        });
        // Give the start its turn on its own thread, looking again rather than waiting a
        // fixed time: it cannot finish while this row holds the control-plane store, so this
        // loop ends at its deadline and the call is then parked on that read.
        let settled = Instant::now() + OVERLAP_SETTLING;
        while !starting.is_finished() && Instant::now() < settled {
            std::thread::sleep(OVERLAP_LOOK_AGAIN);
        }
        assert!(
            !starting.is_finished(),
            "case {name}: the start must still be in flight, parked on the control-plane read \
             whose store this row is holding"
        );

        // The overlap itself: the write ANOTHER StartConfigurationSession makes once it has
        // resolved the same name — the contended name bound, in the scope that level's names
        // are addressed in, to the record that call resolved it to.
        {
            let state = emulator.state();
            let mut store = state.lock();
            store.bind_names(
                vec![LearnedName::new(
                    resource_type(case.level),
                    binding_scope(case.level, &original),
                    &contended_name(case.level, &original),
                    &claimant_id,
                )],
                SystemTime::now(),
            );
        }

        // Let the parked start run on into the binding and the session it writes under the
        // session store's own guard.
        drop(parked);
        let reply = starting.join().expect("the parked start ran to completion");
        assert_eq!(
            reply.status,
            201,
            "case {name}: the parked start expected 201, got {} body {}",
            reply.status,
            reply.text()
        );
        let token = reply.string("InitialConfigurationToken");

        // THE RULE, in the session the parked call minted: the contended name resolved to
        // the record the store's own binding names, not to the record its stale copy sent it
        // to look up live.
        let resolved = {
            let state = emulator.state();
            let store = state.lock();
            store
                .session(&token)
                .unwrap_or_else(|| panic!("case {name}: the minted session is stored"))
                .resolved
                .clone()
        };
        let resolved_id = match case.level {
            Level::Application => resolved.application_id,
            Level::Environment => resolved.environment_id,
            Level::ConfigurationProfile => resolved.configuration_profile_id,
        };
        assert_eq!(
            resolved_id, claimant_id,
            "case {name}: the session's {:?} expected the record the binding names \
             ({claimant_id}), got {resolved_id}",
            case.level
        );

        // ... and in what that session is served, end to end.
        let poll = emulator.get_latest_configuration(&token).await;
        assert_eq!(
            poll.status,
            200,
            "case {name}: the minted session's first poll expected 200, got {} body {}",
            poll.status,
            poll.text()
        );
        assert_eq!(
            poll.body.as_ref(),
            case.content,
            "case {name}: expected the configuration of the record the binding names \
             ({:?}), got {:?}",
            case.content,
            poll.body.as_ref()
        );
        assert_eq!(
            poll.header("content-type"),
            Some(case.content_type),
            "case {name}: expected the content type {}, got {:?}",
            case.content_type,
            poll.header("content-type")
        );

        // THE OTHER HALF: the binding the overlapping call recorded is still the binding,
        // so a start that FOLLOWS resolves the same name to the same record — the parked
        // call wrote nothing over it.
        let served = serve(&emulator, &triple.application, &triple.environment, &triple.profile).await;
        assert_eq!(
            served,
            Served::Configuration(case.content.to_vec()),
            "case {name}: a start following the overlap must resolve the name through the \
             binding that stands, got {served:?}"
        );

        // Exactly the contended name and the names the parked call resolved for the first
        // time under it are bound: re-resolving a name already bound binds nothing again.
        let bound = emulator.state().lock().name_bindings().len();
        assert_eq!(
            bound, case.bound_names,
            "case {name}: expected {} bound names, got {bound}",
            case.bound_names
        );
    }
}

/// A triple as a request spells it.
#[derive(Debug, Clone)]
struct Triple {
    application: String,
    environment: String,
    profile: String,
}

impl Triple {
    /// The `StartConfigurationSession` request body for it.
    fn body(&self) -> String {
        let Self {
            application,
            environment,
            profile,
        } = self;
        format!(
            r#"{{"ApplicationIdentifier":"{application}",
                  "EnvironmentIdentifier":"{environment}",
                  "ConfigurationProfileIdentifier":"{profile}"}}"#
        )
    }
}

/// Create the record the overlapping call's binding points at, with a deployed
/// configuration of its own, and answer the triple the parked call is dispatched with
/// alongside that record's id.
///
/// The contended level is always spelled by NAME (it is the identifier the binding
/// answers); the other two are spelled by id where the contended name is scoped to the
/// application, so exactly one name is contended per row.
async fn set_up_claimant(
    emulator: &Emulator,
    original: &Hierarchy,
    case: &OverlapCase,
) -> (Triple, String) {
    match case.level {
        // A second application, holding an environment and a configuration profile of the
        // same names as the original's, so the whole triple is spelled by name.
        Level::Application => {
            let other = emulator
                .create_hierarchy(
                    OTHER_APPLICATION,
                    &original.environment_name,
                    &original.profile_name,
                )
                .await;
            emulator
                .deploy(
                    &other,
                    &other.profile_id,
                    case.content,
                    case.content_type,
                    None,
                )
                .await;
            (
                Triple {
                    application: original.application_name.clone(),
                    environment: original.environment_name.clone(),
                    profile: original.profile_name.clone(),
                },
                other.application_id,
            )
        }
        // A sibling environment of the same application, with the original's configuration
        // profile deployed into it.
        Level::Environment => {
            let environment_id = emulator
                .create_environment(&original.application_id, SIBLING_ENVIRONMENT)
                .await;
            let sibling = Hierarchy {
                environment_id: environment_id.clone(),
                ..original.clone()
            };
            emulator
                .deploy(
                    &sibling,
                    &sibling.profile_id,
                    case.content,
                    case.content_type,
                    None,
                )
                .await;
            (
                Triple {
                    application: original.application_id.clone(),
                    environment: original.environment_name.clone(),
                    profile: original.profile_id.clone(),
                },
                environment_id,
            )
        }
        // A sibling configuration profile of the same application, deployed into the
        // original's environment.
        Level::ConfigurationProfile => {
            let profile_id = emulator
                .create_profile(&original.application_id, SIBLING_PROFILE)
                .await;
            emulator
                .deploy(original, &profile_id, case.content, case.content_type, None)
                .await;
            (
                Triple {
                    application: original.application_id.clone(),
                    environment: original.environment_id.clone(),
                    profile: original.profile_name.clone(),
                },
                profile_id,
            )
        }
    }
}

/// The modelled `ResourceType` value a bound name of `level` is keyed by, as the service's
/// own `RESOURCE_TYPE_*` constants name them.
fn resource_type(level: Level) -> &'static str {
    match level {
        Level::Application => RESOURCE_TYPE_APPLICATION,
        Level::Environment => RESOURCE_TYPE_ENVIRONMENT,
        Level::ConfigurationProfile => RESOURCE_TYPE_CONFIGURATION_PROFILE,
    }
}

/// The record a name of `level` is addressed within: the parent application for a child
/// level, and `None` for an application, whose name is unique within the account.
fn binding_scope(level: Level, original: &Hierarchy) -> Option<&str> {
    match level {
        Level::Application => None,
        Level::Environment | Level::ConfigurationProfile => Some(&original.application_id),
    }
}

/// The name both overlapping calls resolve, at `level`.
fn contended_name(level: Level, original: &Hierarchy) -> String {
    match level {
        Level::Application => original.application_name.clone(),
        Level::Environment => original.environment_name.clone(),
        Level::ConfigurationProfile => original.profile_name.clone(),
    }
}
