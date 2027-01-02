// SPDX-License-Identifier: CC0-1.0

//! `SearchUsers` end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: RekognitionService.SearchUsers`), dispatched through the same router the
//! production emulator mounts.
//!
//! THE RULE UNDER TEST: `SearchUsers` searches the users of ONE collection for the identity
//! the request names — either a `FaceId` that collection holds or a `UserId` it holds a user
//! under, one of the two and not both — and reports every user whose measured match
//! confidence (the resemblance between the faces searched with and the faces that user holds)
//! reaches `UserMatchThreshold`, 80 by default, highest similarity first and capped by
//! `MaxUsers`, beside the collection's own face model version and the id the search was made
//! with in the member for the way it was named. A search by a user searches with every face
//! that user holds and does not report that user back. A request naming neither id or both is
//! refused with HTTP 400 `InvalidParameterException`; a collection the store does not hold
//! with `ResourceNotFoundException`; an id the named collection does not hold with
//! `InvalidParameterException`. The search itself writes nothing.
//!
//! Every face here was drawn by the test, indexed through `IndexFaces` and associated through
//! `CreateUser` plus `AssociateFaces`, so each assertion compares the service's answer against
//! the pictures the test drew and the users it enrolled. The tables span what the rule
//! generalises over: which of the two ids names the identity, how many faces a user holds, how
//! many users the collection holds, the threshold across its published range and at both of
//! its bounds, the cap across its range and at both of its bounds, and which collection holds
//! the id the request names.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The router harness, the dispatch helper and the reduced reply come from the
// collection-lifecycle suite, and the drawn portraits from the detection suite, rather than
// being built a second time here.
use crate::face_collections::{bytes_image, call, harness, Reply};
use crate::face_detection::{number, DrawnFace, Portrait};

/// The threshold `SearchUsers` applies when the request names none: "optional value that
/// specifies the minimum confidence in the matched UserID to return. Default value of 80"
/// (`smithy_query(query="doc",shape="SearchUsersRequest",member="UserMatchThreshold")`).
const DEFAULT_USER_MATCH_THRESHOLD: f64 = 80.0;

/// `UserMatchThreshold` is `Percent`, `range 0..100`, and `MaxUsers` is `MaxUserResults`,
/// `range 1..500` (`smithy_query(query="operation",operation="SearchUsers")`).
const PERCENT_MIN: f64 = 0.0;
const PERCENT_MAX: f64 = 100.0;
const MAX_USERS_MIN: i64 = 1;
const MAX_USERS_MAX: i64 = 500;

/// How near 100 the confidence of one face measured against itself must be: a user holding the
/// very face the search was made with was measured off the same pixels, so their correlation
/// is one but for the rounding of the arithmetic that computes it.
const SAME_PIXELS_CONFIDENCE: f64 = 99.5;

/// The face model version a collection created now is associated with, which every answer
/// about that collection reports.
const LATEST_FACE_MODEL_VERSION: &str = "7.0";

/// The `UserStatus` values a user holding a face carries
/// (`smithy_query(query="shape",shape="UserStatus")`: ACTIVE | UPDATING | CREATING | CREATED):
/// `UPDATING` while the association of its faces is still being applied, `ACTIVE` once it is
/// complete (`smithy_query(query="doc",shape="AssociateFaces")`).
const USER_STATUS_UPDATING: &str = "UPDATING";
const USER_STATUS_ACTIVE: &str = "ACTIVE";

/// A `FaceId`-shaped id this service never minted: it satisfies the member's pattern
/// (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`,
/// `smithy_query(query="operation",operation="SearchUsers")`) and names no stored face.
const UNMINTED_FACE_ID: &str = "ffffffff-ffff-ffff-ffff-ffffffffffff";

/// The `Message` a refusal of a request whose parameters do not identify what to search
/// carries: the fixed sentence this API words the `InvalidParameterException` class with.
const INVALID_PARAMETERS_MESSAGE: &str = "Request has invalid parameters";

/// The `Message` a `FaceId` the named collection does not hold is refused with.
const FACE_ID_NOT_IN_COLLECTION_MESSAGE: &str = "faceId was not found in the collection.";

/// The `Message` a search of a collection the store does not hold is refused with: the
/// request's own id between two pieces of fixed text.
fn collection_does_not_exist(collection_id: &str) -> String {
    format!("The collection id: {collection_id} does not exist")
}

/// The upright portrait most cases enrol and search with.
fn upright() -> Portrait {
    Portrait::one_face()
}

/// The same face, tilted: a picture that differs from [`upright`] in what the resemblance
/// measurement reads and in nothing else.
fn tilted() -> Portrait {
    Portrait::one_face().with_faces(vec![DrawnFace::new(160.0, 150.0, 56.0).rolled(12.0)])
}

/// A third face, smaller and tilted the other way: the least alike of the three.
fn other() -> Portrait {
    Portrait::one_face().with_faces(vec![DrawnFace::new(160.0, 150.0, 30.0).rolled(-9.0)])
}

async fn create_collection(router: &MultiServiceRouter, collection_id: &str) {
    let reply = call(
        router,
        "CreateCollection",
        json!({ "CollectionId": collection_id }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "the collection {collection_id} must be created, got {:?}",
        reply.body
    );
}

/// Index `image` into `collection_id` and answer the `FaceId` of every face stored from it.
async fn index(router: &MultiServiceRouter, collection_id: &str, image: &[u8]) -> Vec<String> {
    let reply = call(
        router,
        "IndexFaces",
        json!({ "CollectionId": collection_id, "Image": bytes_image(image) }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "indexing into {collection_id} must succeed, got {:?}",
        reply.body
    );
    reply
        .list("FaceRecords")
        .iter()
        .map(|record| {
            record
                .get("Face")
                .and_then(|face| face.get("FaceId"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Enrol `images` as the user `user_id` of `collection_id`: every face of every picture is
/// indexed and associated with that one user, and the `FaceId`s it ends up holding are
/// answered. The association floor is the bottom of the range, so a user may hold faces that
/// do not resemble each other.
async fn enrol(
    router: &MultiServiceRouter,
    collection_id: &str,
    user_id: &str,
    images: &[Vec<u8>],
) -> Vec<String> {
    let reply = call(
        router,
        "CreateUser",
        json!({ "CollectionId": collection_id, "UserId": user_id }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "the user {user_id} must be created in {collection_id}, got {:?}",
        reply.body
    );

    let mut held: Vec<String> = Vec::new();
    for image in images {
        let faces = index(router, collection_id, image).await;
        assert!(
            !faces.is_empty(),
            "a picture enrolled as {user_id} must carry a face"
        );
        let reply = call(
            router,
            "AssociateFaces",
            json!({
                "CollectionId": collection_id,
                "UserId": user_id,
                "FaceIds": faces,
                "UserMatchThreshold": PERCENT_MIN,
            }),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "associating {faces:?} with {user_id} must succeed, got {:?}",
            reply.body
        );
        assert_eq!(
            reply.list("AssociatedFaces").len(),
            faces.len(),
            "every face named must join {user_id}, got {:?}",
            reply.body
        );
        held.extend(faces);
    }
    held
}

/// One `SearchUsers` call: the collection and whatever members the case names.
async fn search(router: &MultiServiceRouter, collection_id: &str, extra: Value) -> Reply {
    let mut body = extra;
    body.as_object_mut()
        .expect("the extra members are an object")
        .insert("CollectionId".to_string(), json!(collection_id));
    call(router, "SearchUsers", body).await
}

/// The matched users of a served search, with what every answer must carry already checked.
fn served(case: &str, reply: &Reply) -> Vec<Value> {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the search must be served, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.string("FaceModelVersion").as_deref(),
        Some(LATEST_FACE_MODEL_VERSION),
        "case {case:?}: the answer carries the collection's own face model version, got {:?}",
        reply.body
    );
    let matches = reply.list("UserMatches");
    for (position, entry) in matches.iter().enumerate() {
        let similarity = number(entry, &["Similarity"]);
        assert!(
            (PERCENT_MIN..=PERCENT_MAX).contains(&similarity),
            "case {case:?}: match {position} reports a Percent similarity, got {similarity}"
        );
        let status = entry
            .get("User")
            .and_then(|user| user.get("UserStatus"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            [USER_STATUS_UPDATING, USER_STATUS_ACTIVE].contains(&status.as_str()),
            "case {case:?}: match {position} names a user holding a face, whose status is \
             UPDATING or ACTIVE, got {status:?} in {entry:?}"
        );
    }
    matches
}

/// The `(UserId, Similarity)` pairs of a served answer, in the order they were reported.
fn matched(matches: &[Value]) -> Vec<(String, f64)> {
    matches
        .iter()
        .map(|entry| {
            (
                entry
                    .get("User")
                    .and_then(|user| user.get("UserId"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                number(entry, &["Similarity"]),
            )
        })
        .collect()
}

/// The `FaceId` the answer reports as the face the search was made with.
fn searched_face_id(reply: &Reply) -> Option<String> {
    reply
        .field("SearchedFace")
        .and_then(|face| face.get("FaceId"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `UserId` the answer reports as the user the search was made with.
fn searched_user_id(reply: &Reply) -> Option<String> {
    reply
        .field("SearchedUser")
        .and_then(|user| user.get("UserId"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// A refusal, by status, wire code and message.
fn assert_refused(case: &str, reply: &Reply, status: u16, code: &str, message: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} with {:?}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        code,
        "case {case:?}: expected __type {code}, got {:?}",
        reply.body
    );
    assert_eq!(
        reply.string("Message").as_deref(),
        Some(message),
        "case {case:?}: expected Message {message:?}, got {:?}",
        reply.body
    );
}

/// One collection holding three users, one per drawn face, plus a fourth face no user holds:
/// the fixture every served case below searches.
async fn enrolled() -> (MultiServiceRouter, String) {
    let router = harness();
    create_collection(&router, "enrolled").await;
    for (user_id, picture) in [("alex", upright()), ("blake", tilted()), ("casey", other())] {
        enrol(&router, "enrolled", user_id, &[picture.png()]).await;
    }
    // A face of the upright portrait that belongs to no user: what a search BY a stored face
    // is made with when the face was never associated, which is the case the operation
    // documents itself for ("can be used to find the closest UserID … to associate a face").
    let loose = index(&router, "enrolled", &upright().png()).await;
    assert_eq!(loose.len(), 1, "the loose picture must carry one face");
    (router, loose[0].clone())
}

/// The identity a search is made with may be named either way the operation accepts, and the
/// answer reports it back in the member for the way it was named while the other stays absent:
/// "the request must be provided with either FaceId or UserId"
/// (`smithy_query(query="doc",shape="SearchUsers")`). Both ways reach the same users, since
/// both name the same face.
#[tokio::test]
async fn either_id_names_the_identity_the_search_is_made_with() {
    let (router, loose_face_id) = enrolled().await;

    let by_face = search(
        &router,
        "enrolled",
        json!({ "FaceId": loose_face_id, "UserMatchThreshold": PERCENT_MIN }),
    )
    .await;
    let by_face_matches = matched(&served("by a stored FaceId", &by_face));
    assert_eq!(
        searched_face_id(&by_face).as_deref(),
        Some(loose_face_id.as_str()),
        "a search by a face reports that face as the one it searched with, got {:?}",
        by_face.body
    );
    assert_eq!(
        searched_user_id(&by_face),
        None,
        "a search by a face searched by no user, so SearchedUser stays absent, got {:?}",
        by_face.body
    );

    let by_user = search(
        &router,
        "enrolled",
        json!({ "UserId": "alex", "UserMatchThreshold": PERCENT_MIN }),
    )
    .await;
    let by_user_matches = matched(&served("by a stored UserId", &by_user));
    assert_eq!(
        searched_user_id(&by_user).as_deref(),
        Some("alex"),
        "a search by a user reports that user as the one it searched with, got {:?}",
        by_user.body
    );
    assert_eq!(
        searched_face_id(&by_user),
        None,
        "a search by a user searched by no face, so SearchedFace stays absent, got {:?}",
        by_user.body
    );

    // The loose face and the face `alex` holds were drawn from the same portrait, so the two
    // searches measure the same identity; the user searched WITH is the one difference
    // between their answers.
    assert!(
        by_face_matches
            .iter()
            .any(|(user_id, confidence)| user_id == "alex"
                && *confidence >= SAME_PIXELS_CONFIDENCE),
        "the user holding the same face as the searched one must be matched at the top of \
         the scale, got {by_face_matches:?}"
    );
    assert!(
        !by_user_matches
            .iter()
            .any(|(user_id, _)| user_id == "alex"),
        "a search by a user does not report that user back, got {by_user_matches:?}"
    );
    let by_face_others: Vec<&(String, f64)> = by_face_matches
        .iter()
        .filter(|(user_id, _)| user_id != "alex")
        .collect();
    let by_user_others: Vec<&(String, f64)> = by_user_matches.iter().collect();
    assert_eq!(
        by_face_others.len(),
        by_user_others.len(),
        "both ways of naming the same identity reach the same other users, got \
         {by_face_matches:?} and {by_user_matches:?}"
    );
    for (left, right) in by_face_others.iter().zip(by_user_others.iter()) {
        assert_eq!(
            left.0, right.0,
            "both ways of naming the same identity rank the other users the same way, got \
             {by_face_matches:?} and {by_user_matches:?}"
        );
    }
}

/// "The operation returns an array of UserID that match the FaceId or UserId, ordered by
/// similarity score with the highest similarity first"
/// (`smithy_query(query="doc",shape="SearchUsers")`), and `MaxUsers` is the "maximum number of
/// identities to return" — so the cap keeps the strongest of that order, at every value of its
/// published range and at both of its bounds.
#[tokio::test]
async fn matched_users_are_ranked_and_capped() {
    let (router, loose_face_id) = enrolled().await;

    let case = "three enrolled users, searched by a face of the first one's own picture";
    let found = matched(&served(
        case,
        &search(
            &router,
            "enrolled",
            json!({ "FaceId": loose_face_id, "UserMatchThreshold": PERCENT_MIN }),
        )
        .await,
    ));
    assert_eq!(
        found.len(),
        3,
        "case {case:?}: every user holding a face is measured against the searched face, got \
         {found:?}"
    );
    assert_eq!(
        found[0].0, "alex",
        "case {case:?}: the user holding the searched face's own picture ranks first, got \
         {found:?}"
    );
    for pair in found.windows(2) {
        assert!(
            pair[0].1 >= pair[1].1,
            "case {case:?}: the matches are ordered highest similarity first, got {found:?}"
        );
    }

    // The cap across its range: every value from its floor up to one past the matches there
    // are, plus the top of the range, which caps nothing.
    let caps: Vec<i64> = (MAX_USERS_MIN..=(found.len() as i64 + 1))
        .chain([MAX_USERS_MAX])
        .collect();
    for cap in caps {
        let capped = matched(&served(
            "capped",
            &search(
                &router,
                "enrolled",
                json!({
                    "FaceId": loose_face_id,
                    "UserMatchThreshold": PERCENT_MIN,
                    "MaxUsers": cap,
                }),
            )
            .await,
        ));
        let wanted = found.len().min(cap as usize);
        assert_eq!(
            capped.len(),
            wanted,
            "case MaxUsers={cap}: expected {wanted} of the {} matches, got {capped:?}",
            found.len()
        );
        assert_eq!(
            capped,
            found[..wanted].to_vec(),
            "case MaxUsers={cap}: the cap keeps the strongest matches in order, got {capped:?}"
        );
    }
}

/// `UserMatchThreshold` is the floor a match has to reach, across its published range and at
/// both of its bounds: every match the search reports reaches it, no user it leaves out would
/// have, and the floor the request names is what applies — 80 when it names none.
#[tokio::test]
async fn the_threshold_is_the_floor_a_reported_match_reaches() {
    let (router, loose_face_id) = enrolled().await;

    let all = matched(&served(
        "every measured user",
        &search(
            &router,
            "enrolled",
            json!({ "FaceId": loose_face_id, "UserMatchThreshold": PERCENT_MIN }),
        )
        .await,
    ));
    assert_eq!(
        all.len(),
        3,
        "the floor of the range reports every measured user, got {all:?}"
    );

    let thresholds = [
        PERCENT_MIN,
        25.0,
        50.0,
        75.0,
        DEFAULT_USER_MATCH_THRESHOLD,
        99.0,
        PERCENT_MAX,
    ];
    for threshold in thresholds {
        let found = matched(&served(
            "thresholded",
            &search(
                &router,
                "enrolled",
                json!({ "FaceId": loose_face_id, "UserMatchThreshold": threshold }),
            )
            .await,
        ));
        let wanted: Vec<(String, f64)> = all
            .iter()
            .filter(|(_, confidence)| *confidence >= threshold)
            .cloned()
            .collect();
        assert_eq!(
            found, wanted,
            "case UserMatchThreshold={threshold}: the reported matches are exactly the \
             measured users reaching it, got {found:?}"
        );
    }

    // An omitted threshold is the documented default, which the request naming 80 itself gets.
    let omitted = matched(&served(
        "no threshold named",
        &search(&router, "enrolled", json!({ "FaceId": loose_face_id })).await,
    ));
    let named = matched(&served(
        "the default named",
        &search(
            &router,
            "enrolled",
            json!({
                "FaceId": loose_face_id,
                "UserMatchThreshold": DEFAULT_USER_MATCH_THRESHOLD,
            }),
        )
        .await,
    ));
    assert_eq!(
        omitted, named,
        "an omitted threshold is the default of {DEFAULT_USER_MATCH_THRESHOLD}, got \
         {omitted:?} against {named:?}"
    );
}

/// A user IS every face associated with it, so a search made with a user searches with all of
/// them and a user is matched as closely as its nearest face — the same rule on both sides of
/// the measurement.
#[tokio::test]
async fn a_user_is_every_face_it_holds_on_both_sides_of_the_search() {
    let router = harness();
    create_collection(&router, "two-faced").await;
    // One user holding two faces that do not resemble each other, and one user per face it
    // holds, so each side of the measurement can be read on its own.
    enrol(
        &router,
        "two-faced",
        "alex",
        &[upright().png(), other().png()],
    )
    .await;
    enrol(&router, "two-faced", "blake", &[upright().png()]).await;
    enrol(&router, "two-faced", "casey", &[other().png()]).await;
    enrol(&router, "two-faced", "dana", &[tilted().png()]).await;
    // A user holding nothing: there is no confidence to compare with the threshold, so
    // nothing matches it.
    enrol(&router, "two-faced", "erin", &[]).await;

    let by_user = matched(&served(
        "searched by the user holding both faces",
        &search(
            &router,
            "two-faced",
            json!({ "UserId": "alex", "UserMatchThreshold": PERCENT_MIN }),
        )
        .await,
    ));
    for user_id in ["blake", "casey"] {
        let confidence = by_user
            .iter()
            .find(|(matched_id, _)| matched_id == user_id)
            .map(|(_, confidence)| *confidence);
        assert!(
            confidence.is_some_and(|confidence| confidence >= SAME_PIXELS_CONFIDENCE),
            "the user holding one of the searched user's own faces must be matched at the \
             top of the scale, got {by_user:?}"
        );
    }
    assert!(
        !by_user.iter().any(|(user_id, _)| user_id == "erin"),
        "a user holding no face has nothing to measure, so it is matched by nothing, got \
         {by_user:?}"
    );
    assert!(
        !by_user.iter().any(|(user_id, _)| user_id == "alex"),
        "a search by a user does not report that user back, got {by_user:?}"
    );

    // The other side: the user holding two faces is matched by a search made with either of
    // them, at the confidence of the nearer one.
    for (case, user_id) in [
        ("a user holding the first of its faces", "blake"),
        ("a user holding the second of its faces", "casey"),
    ] {
        let found = matched(&served(
            case,
            &search(
                &router,
                "two-faced",
                json!({ "UserId": user_id, "UserMatchThreshold": PERCENT_MIN }),
            )
            .await,
        ));
        let alex = found
            .iter()
            .find(|(matched_id, _)| matched_id == "alex")
            .map(|(_, confidence)| *confidence);
        assert!(
            alex.is_some_and(|confidence| confidence >= SAME_PIXELS_CONFIDENCE),
            "case {case:?}: the user holding that very face must be matched at the top of \
             the scale, got {found:?}"
        );
        let dana = found
            .iter()
            .find(|(matched_id, _)| matched_id == "dana")
            .map(|(_, confidence)| *confidence);
        assert!(
            dana.is_some_and(|confidence| alex.is_some_and(|alex| confidence < alex)),
            "case {case:?}: the user holding another face must rank below, got {found:?}"
        );
    }
}

/// A search reaches the users and the faces of the collection the request NAMED and no other,
/// and an id the named collection does not hold is refused however well formed it is and
/// whichever other collection holds it.
#[tokio::test]
async fn a_search_reaches_one_collection_only() {
    let router = harness();
    create_collection(&router, "mine").await;
    create_collection(&router, "theirs").await;
    let mine = enrol(&router, "mine", "alex", &[upright().png()]).await;
    let theirs = enrol(&router, "theirs", "blake", &[upright().png()]).await;

    // The same drawn face is enrolled in both collections; each search sees only its own.
    for (case, collection_id, face_id, user_id) in [
        ("my own collection", "mine", &mine[0], "alex"),
        ("their collection", "theirs", &theirs[0], "blake"),
    ] {
        let found = matched(&served(
            case,
            &search(
                &router,
                collection_id,
                json!({ "FaceId": face_id, "UserMatchThreshold": PERCENT_MIN }),
            )
            .await,
        ));
        assert_eq!(
            found.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            vec![user_id],
            "case {case:?}: only the users of the collection named are reached, got {found:?}"
        );
    }

    // An id the OTHER collection holds is as absent here as one nothing holds.
    for (case, body, code, message) in [
        (
            "a FaceId the other collection holds",
            json!({ "FaceId": theirs[0].clone() }),
            "InvalidParameterException",
            FACE_ID_NOT_IN_COLLECTION_MESSAGE.to_string(),
        ),
        (
            "a UserId the other collection holds",
            json!({ "UserId": "blake" }),
            "InvalidParameterException",
            INVALID_PARAMETERS_MESSAGE.to_string(),
        ),
    ] {
        let reply = search(&router, "mine", body).await;
        assert_refused(case, &reply, 400, code, &message);
    }
}

/// What `SearchUsers` refuses, and with which class and wording: a request that names neither
/// id or both, a collection the store does not hold, and an id the named collection does not
/// hold.
#[tokio::test]
async fn search_users_refuses_what_it_cannot_search() {
    let (router, loose_face_id) = enrolled().await;

    let cases: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "neither FaceId nor UserId",
            "enrolled",
            json!({}),
            "InvalidParameterException",
            INVALID_PARAMETERS_MESSAGE.to_string(),
        ),
        (
            "both FaceId and UserId",
            "enrolled",
            json!({ "FaceId": loose_face_id.clone(), "UserId": "alex" }),
            "InvalidParameterException",
            INVALID_PARAMETERS_MESSAGE.to_string(),
        ),
        (
            "a collection the store does not hold",
            "absent",
            json!({ "UserId": "alex" }),
            "ResourceNotFoundException",
            collection_does_not_exist("absent"),
        ),
        (
            "a collection the store does not hold, searched by a face",
            "gone",
            json!({ "FaceId": loose_face_id.clone() }),
            "ResourceNotFoundException",
            collection_does_not_exist("gone"),
        ),
        (
            "a FaceId this service never minted",
            "enrolled",
            json!({ "FaceId": UNMINTED_FACE_ID }),
            "InvalidParameterException",
            FACE_ID_NOT_IN_COLLECTION_MESSAGE.to_string(),
        ),
        (
            "a UserId the collection holds no user under",
            "enrolled",
            json!({ "UserId": "never-created" }),
            "InvalidParameterException",
            INVALID_PARAMETERS_MESSAGE.to_string(),
        ),
    ];
    for (case, collection_id, body, code, message) in cases {
        let reply = search(&router, collection_id, body).await;
        assert_refused(case, &reply, 400, code, &message);
    }

    // A collection that is named by a request naming no identity either is refused for the
    // request's own shape: neither refusal depends on the other being satisfied.
    let reply = search(&router, "absent", json!({})).await;
    assert_refused(
        "neither identity, in a collection the store does not hold",
        &reply,
        400,
        "InvalidParameterException",
        INVALID_PARAMETERS_MESSAGE,
    );
}

/// A search REPORTS: it leaves the users, the faces and their association exactly as it found
/// them, so repeating it answers the same thing and every reader agrees with it afterwards.
#[tokio::test]
async fn a_search_changes_nothing_a_later_reader_sees() {
    let (router, loose_face_id) = enrolled().await;

    let before = call(&router, "ListUsers", json!({ "CollectionId": "enrolled" })).await;
    let faces_before = call(&router, "ListFaces", json!({ "CollectionId": "enrolled" })).await;

    let first = matched(&served(
        "the first search",
        &search(
            &router,
            "enrolled",
            json!({ "FaceId": loose_face_id.clone(), "UserMatchThreshold": PERCENT_MIN }),
        )
        .await,
    ));
    // Every way of naming an identity, and a refused request too: none of them may write.
    let _ = search(&router, "enrolled", json!({ "UserId": "alex" })).await;
    let _ = search(&router, "enrolled", json!({ "UserId": "never-created" })).await;
    let second = matched(&served(
        "the same search again",
        &search(
            &router,
            "enrolled",
            json!({ "FaceId": loose_face_id, "UserMatchThreshold": PERCENT_MIN }),
        )
        .await,
    ));
    assert_eq!(
        first, second,
        "searching twice over an unchanged collection answers the same matches, got {first:?} \
         then {second:?}"
    );

    let after = call(&router, "ListUsers", json!({ "CollectionId": "enrolled" })).await;
    let faces_after = call(&router, "ListFaces", json!({ "CollectionId": "enrolled" })).await;
    assert_eq!(
        user_ids(&before),
        user_ids(&after),
        "the users of the collection are what they were before the searches, got {:?} then \
         {:?}",
        before.body,
        after.body
    );
    assert_eq!(
        face_associations(&faces_before),
        face_associations(&faces_after),
        "the faces and their association are what they were before the searches, got {:?} \
         then {:?}",
        faces_before.body,
        faces_after.body
    );
}

/// The `UserId` of every user a `ListUsers` answer reports.
fn user_ids(reply: &Reply) -> Vec<String> {
    reply
        .list("Users")
        .iter()
        .map(|user| {
            user.get("UserId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The `(FaceId, UserId)` of every face a `ListFaces` answer reports: the association a search
/// may not touch.
fn face_associations(reply: &Reply) -> Vec<(String, Option<String>)> {
    reply
        .list("Faces")
        .iter()
        .map(|face| {
            (
                face.get("FaceId")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                face.get("UserId")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            )
        })
        .collect()
}
