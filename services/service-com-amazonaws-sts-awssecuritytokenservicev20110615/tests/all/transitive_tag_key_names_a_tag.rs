// SPDX-License-Identifier: CC0-1.0

//! A transitive session tag key has to NAME a tag the session being minted holds.
//!
//! RULE: `AssumeRole`'s `TransitiveTagKeys` marks keys whose "corresponding key and value passes
//! to subsequent sessions in a role chain" (`AssumeRoleRequest$TransitiveTagKeys`, this
//! service's model), so every key it names has to be the key of a tag that session really holds:
//! one the SAME request passes in `Tags`, or one it inherits from the calling session, which
//! "inherits any transitive session tags from the calling session" (`AssumeRoleRequest$Tags`).
//! A key that names neither marks nothing, and the request is refused with HTTP 400
//! `InvalidParameterValue` and the fixed sentence AWS words for the class — nothing minted, no
//! session recorded. Tag keys "are not case sensitive, but case is preserved"
//! (`AssumeRoleRequest$Tags`), so a key spelled in another case names the same tag and is
//! served.
//!
//! The rows differ along what the rule generalises over: how many keys and tags the request
//! carries, WHICH of several keys names no tag (the only one, the first, the last), whether the
//! unmatched key is spelled like a tag the request carries or like nothing in it, the letter
//! case each is spelled in, a request that passes tags but marks none transitive, and a CHAINED
//! mint whose marked key names the tag it inherits rather than one of its own, and one whose
//! marked key names a tag the ROLE carries. The refusal is checked for what it does NOT do as
//! well: no session is recorded and nothing is vended.

use super::sts_sessions::{call, element, emulator, member, seed_demo_role, LONG_TERM_KEY};

/// The code and status AWS refuses this class with, and the whole sentence it states.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const CLIENT_ERROR_STATUS: u16 = 400;
const MUST_BE_IN_THE_REQUESTED_TAGS: &str =
    "The specified transitive tag key must be included in the requested tags.";

/// The form fields a request carries `tags` and `transitive` in.
fn tag_fields(tags: &[(&str, &str)], transitive: &[&str]) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for (position, (key, value)) in tags.iter().enumerate() {
        let at = position + 1;
        fields.push((format!("Tags.member.{at}.Key"), (*key).to_string()));
        fields.push((format!("Tags.member.{at}.Value"), (*value).to_string()));
    }
    for (position, key) in transitive.iter().enumerate() {
        let at = position + 1;
        fields.push((
            format!("TransitiveTagKeys.member.{at}"),
            (*key).to_string(),
        ));
    }
    fields
}

/// `fields` as the wire helper takes them.
fn borrowed(fields: &[(String, String)]) -> Vec<(&str, String)> {
    fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.clone()))
        .collect()
}

/// RULE: a key marking the transitive tag the CALLING session carries forward marks a tag the
/// session being minted really holds — the new session "inherits any transitive session tags
/// from the calling session" (`AssumeRoleRequest$Tags`, this service's model) — so a chained
/// mint naming it is served, and naming it is the only way to, the same request being refused
/// for passing that tag again.
///
/// The rows differ along what the chained mint marks: the inherited key alone, that key spelled
/// in another letter case (tag keys "are not case sensitive, but case is preserved"), the
/// inherited key beside a key of the chained request's own tags, and a key that names neither,
/// which is refused exactly as it is on a mint that inherits nothing.
#[tokio::test]
async fn a_transitive_tag_key_may_name_the_tag_a_chained_session_inherits() {
    // (case, the tags the chained mint passes, the keys it marks transitive, whether it is
    // served)
    type Row = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static [&'static str],
        bool,
    );
    let rows: Vec<Row> = vec![
        (
            "the inherited key alone",
            &[],
            &["transitive"],
            true,
        ),
        (
            "the inherited key in another letter case",
            &[],
            &["TrAnSiTiVe"],
            true,
        ),
        (
            "the inherited key beside a tag of the chained request's own",
            &[("tier", "gold")],
            &["transitive", "tier"],
            true,
        ),
        (
            "a key naming neither an inherited tag nor one of its own",
            &[("tier", "gold")],
            &["project"],
            false,
        ),
    ];

    for (case, tags, transitive, served) in rows {
        let (router, engine) = emulator();
        let (role_arn, _role_id) = seed_demo_role(&engine);

        // The session the chain starts from: it passes one tag and marks it transitive, so the
        // tag travels to every session chained from it.
        let first = tag_fields(&[("transitive", "yes")], &["transitive"]);
        let mut params = borrowed(&first);
        params.push(("RoleArn", role_arn.clone()));
        params.push(("RoleSessionName", "chain-root".to_string()));
        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the session the chain starts from must be minted, got {status} {body}"
        );
        let calling_key = member(case, &body, "AccessKeyId");

        let fields = tag_fields(tags, transitive);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn));
        params.push(("RoleSessionName", "chained".to_string()));
        let (status, body) = call(&router, &calling_key, "AssumeRole", &params).await;
        if !served {
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some(INVALID_PARAMETER_VALUE),
                "case {case:?}: expected the {INVALID_PARAMETER_VALUE} code, got {body}"
            );
            assert_eq!(
                member(case, &body, "Message"),
                MUST_BE_IN_THE_REQUESTED_TAGS,
                "case {case:?}: expected exactly {MUST_BE_IN_THE_REQUESTED_TAGS:?}, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the chained mint to be served, got {status} {body}"
        );
        // The chained session carries the inherited tag, and carries it forward in turn.
        let chained_key = member(case, &body, "AccessKeyId");
        let session = engine
            .state::<service_com_amazonaws_sts_awssecuritytokenservicev20110615::ComAmazonawsStsAwssecuritytokenservicev20110615State>()
            .lock()
            .session(&chained_key)
            .map(|session| (session.tags.clone(), session.transitive_tag_keys.clone()));
        let (held, carried) = session
            .unwrap_or_else(|| panic!("case {case:?}: the registry holds the chained session"));
        assert!(
            held.iter()
                .any(|(key, value)| key == "transitive" && value == "yes"),
            "case {case:?}: expected the chained session to hold the inherited tag, got {held:?}"
        );
        assert!(
            carried
                .iter()
                .any(|key| key.eq_ignore_ascii_case("transitive")),
            "case {case:?}: expected the chained session to carry that key forward, got \
             {carried:?}"
        );
    }
}

#[tokio::test]
async fn a_transitive_tag_key_that_names_no_requested_tag_is_refused() {
    // (case, the tags the request passes, the keys it marks transitive, whether it is served)
    type Row = (&'static str, &'static [(&'static str, &'static str)], &'static [&'static str], bool);
    let rows: Vec<Row> = vec![
        (
            "a key naming the one tag the request passes",
            &[("project", "atlas")],
            &["project"],
            true,
        ),
        (
            "every key naming a tag the request passes",
            &[("project", "atlas"), ("tier", "gold")],
            &["project", "tier"],
            true,
        ),
        (
            "a key naming a tag passed under another letter case",
            &[("Project", "atlas")],
            &["pRoJeCt"],
            true,
        ),
        (
            "tags passed with no key marked transitive at all",
            &[("project", "atlas")],
            &[],
            true,
        ),
        (
            "neither tags nor transitive keys",
            &[],
            &[],
            true,
        ),
        (
            "a key marked transitive with no tag passed at all",
            &[],
            &["project"],
            false,
        ),
        (
            "a key naming none of the tags the request passes",
            &[("project", "atlas")],
            &["tier"],
            false,
        ),
        (
            "the FIRST of two keys naming no tag",
            &[("project", "atlas")],
            &["tier", "project"],
            false,
        ),
        (
            "the LAST of two keys naming no tag",
            &[("project", "atlas")],
            &["project", "tier"],
            false,
        ),
        (
            "a key that is a prefix of a tag the request passes",
            &[("project-code", "atlas")],
            &["project"],
            false,
        ),
        (
            "more keys marked than tags passed",
            &[("project", "atlas")],
            &["project", "project-code", "tier"],
            false,
        ),
    ];

    for (case, tags, transitive, served) in rows {
        let (router, engine) = emulator();
        let (role_arn, _role_id) = seed_demo_role(&engine);
        let fields = tag_fields(tags, transitive);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn));
        params.push(("RoleSessionName", "transitive".to_string()));

        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the mint to be served, got {status} {body}"
            );
            // What was served really is a session of the keys it was minted with.
            let recorded = engine
                .state::<service_com_amazonaws_sts_awssecuritytokenservicev20110615::ComAmazonawsStsAwssecuritytokenservicev20110615State>()
                .lock()
                .session(&member(case, &body, "AccessKeyId"))
                .map(|session| session.transitive_tag_keys.clone());
            let expected: Vec<String> = transitive.iter().map(|key| (*key).to_string()).collect();
            assert_eq!(
                recorded.as_deref(),
                Some(expected.as_slice()),
                "case {case:?}: expected the session to carry {expected:?}, got {recorded:?}"
            );
            continue;
        }
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
        );
        assert_eq!(
            element(&body, "Code").as_deref(),
            Some(INVALID_PARAMETER_VALUE),
            "case {case:?}: expected the {INVALID_PARAMETER_VALUE} code, got {body}"
        );
        let stated = member(case, &body, "Message");
        assert_eq!(
            stated, MUST_BE_IN_THE_REQUESTED_TAGS,
            "case {case:?}: expected exactly {MUST_BE_IN_THE_REQUESTED_TAGS:?}, got {stated:?}"
        );
        // The refusal states the rule and nothing of the request.
        for key in transitive {
            assert!(
                !stated.contains(key),
                "case {case:?}: the sentence must name no key of the request, got {stated:?}"
            );
        }
        assert!(
            element(&body, "Credentials").is_none(),
            "case {case:?}: a refused mint must vend no credential, got {body}"
        );
    }
}

/// The tag key the ROLE carries in the rows below, and the value it holds.
const ROLE_TAG_KEY: &str = "transitive";
const ROLE_TAG_VALUE: &str = "on-the-role";

/// RULE: a key marking a tag the ROLE being assumed carries names a tag that exists, so the
/// mint is served — and a role's own tag is not a session tag, so nothing of it is set on the
/// session that mint creates and nothing of it reaches a session chained from it.
///
/// The rows differ along what the mint marks transitive: the role's tag key, that key spelled
/// in another letter case (tag keys "are not case sensitive, but case is preserved",
/// `AssumeRoleRequest$Tags`), the role's tag key beside a session tag the request passes
/// itself, and a key naming neither the role's tag nor a tag of its own, which is refused as
/// a mark on nothing.
#[tokio::test]
async fn a_transitive_tag_key_may_name_a_tag_the_role_carries_and_carries_none_of_it() {
    // (case, the tags the mint passes, the keys it marks transitive, whether it is served)
    type Row = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static [&'static str],
        bool,
    );
    let rows: Vec<Row> = vec![
        ("the role's own tag key", &[], &[ROLE_TAG_KEY], true),
        (
            "the role's tag key in another letter case",
            &[],
            &["TrAnSiTiVe"],
            true,
        ),
        (
            "the role's tag key beside a session tag of the request's own",
            &[("tier", "gold")],
            &[ROLE_TAG_KEY, "tier"],
            true,
        ),
        (
            "a key naming neither the role's tag nor one of its own",
            &[("tier", "gold")],
            &["project"],
            false,
        ),
    ];

    for (case, tags, transitive, served) in rows {
        let (router, engine) = emulator();
        let (role_arn, _role_id) = seed_demo_role(&engine);
        // The role carries a tag of its own, as `iam:TagRole` records one. It is a tag of the
        // ROLE and not of any session.
        engine
            .state::<service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State>()
            .lock()
            .roles
            .values_mut()
            .for_each(|role| {
                role.tags = Some(vec![
                    service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Tag {
                        key: ROLE_TAG_KEY.to_string(),
                        value: ROLE_TAG_VALUE.to_string(),
                    },
                ]);
            });

        let fields = tag_fields(tags, transitive);
        let mut params = borrowed(&fields);
        params.push(("RoleArn", role_arn.clone()));
        params.push(("RoleSessionName", "role-tagged".to_string()));
        let (status, body) = call(&router, LONG_TERM_KEY, "AssumeRole", &params).await;
        if !served {
            assert_eq!(
                status, CLIENT_ERROR_STATUS,
                "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some(INVALID_PARAMETER_VALUE),
                "case {case:?}: expected the {INVALID_PARAMETER_VALUE} code, got {body}"
            );
            assert_eq!(
                member(case, &body, "Message"),
                MUST_BE_IN_THE_REQUESTED_TAGS,
                "case {case:?}: expected exactly {MUST_BE_IN_THE_REQUESTED_TAGS:?}, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: expected the mint to be served, got {status} {body}"
        );

        // What the session HOLDS: the tags the request passed, and nothing of the role's own.
        let first_key = member(case, &body, "AccessKeyId");
        let held = session_tags(&engine, case, &first_key);
        assert!(
            !held.iter().any(|(key, _)| key == ROLE_TAG_KEY),
            "case {case:?}: a role's tag is no session tag, so the session holds none of it, \
             got {held:?}"
        );
        for (key, value) in tags {
            assert!(
                held.iter()
                    .any(|(held_key, held_value)| held_key == key && held_value == value),
                "case {case:?}: expected the session to hold the tag {key:?} the request \
                 passed, got {held:?}"
            );
        }

        // And nothing of it reaches a session CHAINED from that one either: what travels the
        // chain is a session tag the mint marked, and the role's tag is not one.
        let no_fields = tag_fields(&[], &[]);
        let mut chained = borrowed(&no_fields);
        chained.push(("RoleArn", role_arn));
        chained.push(("RoleSessionName", "chained".to_string()));
        let (status, body) = call(&router, &first_key, "AssumeRole", &chained).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the chained mint to be served, got {status} {body}"
        );
        let chained_key = member(case, &body, "AccessKeyId");
        let carried = session_tags(&engine, case, &chained_key);
        assert!(
            !carried.iter().any(|(key, _)| key == ROLE_TAG_KEY),
            "case {case:?}: expected the chained session to carry none of the role's tag, got \
             {carried:?}"
        );
    }
}

/// The session tags the registry holds for the credential `access_key_id` names.
fn session_tags(
    engine: &engine::InMemoryEngine,
    case: &str,
    access_key_id: &str,
) -> Vec<(String, String)> {
    engine
        .state::<service_com_amazonaws_sts_awssecuritytokenservicev20110615::ComAmazonawsStsAwssecuritytokenservicev20110615State>()
        .lock()
        .session(access_key_id)
        .map(|session| session.tags.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the registry holds the session it minted"))
}
