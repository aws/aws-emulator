// SPDX-License-Identifier: CC0-1.0

//! The POLL-AND-WALK contract of a stored-video face analysis, end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: RekognitionService.StartFaceDetection` /
//! `.GetFaceDetection`), dispatched through the same [`MultiServiceRouter`] the production
//! emulator mounts, with this service and the emulator's own Amazon S3 on ONE engine.
//!
//! THE RULE UNDER TEST: `StartFaceDetection` "starts asynchronous detection of faces in a stored
//! video" and answers with a `JobId`; a caller that then polls `GetFaceDetection` observes the
//! job LEAVE `IN_PROGRESS` and reach `SUCCEEDED`, and from then on every page of that job carries
//! `VideoMetadata` — "returned in every page of paginated responses" — and serves the detections
//! the analysis measured "sorted by the time the faces were detected". The page a caller that
//! names no `MaxResults` gets is the default one ("the largest value you can specify is 1000 …
//! the default value is 1000"), and a `NextToken` is carried only "if there are more results than
//! specified in MaxResults" — so a result set inside that page is served whole, with no cursor
//! after it, and a caller that asks for a smaller page and follows each cursor is served exactly
//! the same detections, once each, in the same order
//! (`smithy_query(query="operation",operation="GetFaceDetection")`).
//!
//! The rows span what the rule generalises over: the MEDIA the job runs on (clips differing in
//! geometry, in how many pictures they carry and in the rate those pictures run at) and the PAGE
//! SIZE the walk asks for (one detection at a time, a size between one and the whole set, exactly
//! the whole set, a size past it, the published default of 1000 named explicitly, and a size past
//! the published maximum, which is held at it). The clips are encoded here from the same drawn
//! portrait the still-image suites submit, so every detection the walk serves is a face the test
//! drew.
//!
//! WHY IT IS ITS OWN SUITE beside [`crate::video_measured_face_detection`], which reads what one
//! clip's frames carry: this one is about what a POLLING CLIENT of the operation sees — that the
//! job becomes readable at all, and that the result set behind it is reachable page by page
//! whatever page size the client picks, over media of more than one shape. The span the clock owes
//! a job is waited for as a CONDITION, under a deadline generous enough that a loaded host still
//! reaches it, and nothing here asserts on elapsed time.

use serde_json::{json, Value};
use service_com_amazonaws_rekognition_rekognitionservice::state::video_report::MAX_RESULTS_PAGE_SIZE;
use smithy_server_runtime::MultiServiceRouter;

// The router harness with the object store mounted, the staging helper and the drawn portrait
// come from the suites that already own them, as does the clip encoder and the poll-until helper
// of the face-analysis suite.
use crate::face_detection::{harness_with_object_store, s3, DrawnFace, Portrait};
use crate::video_measured_face_detection::{
    encoded_clip, finished, get_faces, start_faces, BUCKET,
};

/// One fixture clip this suite starts a face analysis on: where it is staged, the pictures it
/// carries, the rate they run at and where the drawn face sits on them.
#[derive(Debug, Clone)]
struct Clip {
    /// What the row is, named in every assertion of it.
    case: &'static str,
    key: &'static str,
    width: u32,
    height: u32,
    frames: u32,
    rate: u32,
    /// The centre of the drawn face and how far apart its eyes are.
    face: (f32, f32, f32),
}

impl Clip {
    /// The span the clip covers, in milliseconds: its pictures over the rate they run at.
    fn duration_millis(&self) -> i64 {
        i64::from(self.frames) * 1000 / i64::from(self.rate)
    }

    /// The picture every frame of this clip shows: the drawn portrait the still-image suites
    /// submit, on this clip's own canvas.
    fn portrait(&self) -> Portrait {
        let (x, y, span) = self.face;
        Portrait::one_face()
            .with_size(self.width, self.height)
            .with_faces(vec![DrawnFace::new(x, y, span)])
    }

    /// The clip as an MP4 file — a real H.264 video, encoded by the one clip encoder of these
    /// suites.
    fn encoded(&self) -> Vec<u8> {
        encoded_clip(&self.portrait(), self.frames, self.rate)
    }
}

/// The clips of this suite: media differing in geometry, in how many pictures it carries and in
/// the rate those pictures run at, so the rule is read off more than one shape of media.
fn clips() -> Vec<Clip> {
    vec![
        Clip {
            case: "a wide clip of nine pictures at three a second",
            key: "walk/wide.mp4",
            width: 320,
            height: 176,
            frames: 9,
            rate: 3,
            face: (160.0, 86.0, 48.0),
        },
        Clip {
            case: "a small square clip of four pictures at two a second",
            key: "walk/small.mp4",
            width: 192,
            height: 192,
            frames: 4,
            rate: 2,
            face: (96.0, 90.0, 36.0),
        },
        Clip {
            case: "a taller clip of six pictures at six a second",
            key: "walk/tall.mp4",
            width: 240,
            height: 320,
            frames: 6,
            rate: 6,
            face: (120.0, 140.0, 44.0),
        },
    ]
}

/// The emulator with every clip of [`clips`] staged in the face-analysis suites' video bucket.
async fn seeded() -> MultiServiceRouter {
    let router = harness_with_object_store();
    assert_eq!(
        s3(&router, &format!("/{BUCKET}"), &[]).await,
        200,
        "the video bucket must be created first"
    );
    for clip in clips() {
        assert_eq!(
            s3(&router, &format!("/{BUCKET}/{}", clip.key), &clip.encoded()).await,
            200,
            "case {:?}: the fixture clip must be stored",
            clip.case
        );
    }
    router
}

/// The `Timestamp` of one reported detection, in milliseconds from the start of the video.
fn moment(case: &str, detection: &Value) -> i64 {
    detection
        .get("Timestamp")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: a detection carries its moment, got {detection:?}"))
}

/// Every detection a caller served pages of `size` sees, following each `NextToken` the operation
/// mints, with `size` of `None` asking for no particular page size.
///
/// `whole` is how many detections one unpaged read served, which bounds the walk: a cursor that
/// did not advance would otherwise be followed for ever.
async fn walked(
    router: &MultiServiceRouter,
    case: &str,
    job_id: &str,
    size: Option<i64>,
    whole: usize,
) -> Vec<Value> {
    // The largest page the operation serves, whatever a caller asks for: "if you specify a value
    // greater than 1000, a maximum of 1000 results is returned".
    let largest = i64::try_from(MAX_RESULTS_PAGE_SIZE).unwrap_or(i64::MAX);
    let served_at_most = size.map_or(largest, |size| size.min(largest));
    let mut served: Vec<Value> = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let mut extra = json!({});
        let members = extra.as_object_mut().expect("the members are an object");
        if let Some(size) = size {
            members.insert("MaxResults".to_string(), json!(size));
        }
        if let Some(token) = next.as_deref() {
            members.insert("NextToken".to_string(), json!(token));
        }
        let reply = get_faces(router, job_id, extra).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: reading a finished job must answer, got {} with {:?}",
            reply.status, reply.body
        );
        // "Videometadata is returned in every page of paginated responses from a Amazon
        // Rekognition video operation."
        assert!(
            reply.field("VideoMetadata").is_some(),
            "case {case:?}: every page of a finished job carries VideoMetadata, got {:?}",
            reply.body
        );
        let page = reply.list("Faces");
        assert!(
            i64::try_from(page.len()).unwrap_or(i64::MAX) <= served_at_most,
            "case {case:?}: a page serves at most {served_at_most} detections, got {}",
            page.len()
        );
        served.extend(page);
        next = reply.string("NextToken");
        if next.is_none() {
            break;
        }
        assert!(
            served.len() <= whole,
            "case {case:?}: following the cursors serves each detection once, got {} of {whole}",
            served.len()
        );
    }
    served
}

/// RULE: a job a poller of `GetFaceDetection` watches reaches `SUCCEEDED` and then serves, on the
/// page a caller that names no `MaxResults` gets, every detection its analysis measured — ascending
/// by `Timestamp`, beside the measured properties of its own media, and with no cursor after a
/// result set that fits the page.
#[tokio::test]
async fn a_polled_job_serves_its_whole_result_set_on_the_default_page() {
    let router = seeded().await;

    // Every job is started first and polled afterwards, so the span the clock owes each of them
    // runs alongside the others rather than one after another.
    let mut started: Vec<(Clip, String)> = Vec::new();
    for clip in clips() {
        let job_id = start_faces(&router, clip.case, clip.key, None).await;
        started.push((clip, job_id));
    }

    for (clip, job_id) in &started {
        let reply = finished(&router, clip.case, job_id, json!({})).await;
        let detections = reply.list("Faces");
        assert!(
            !detections.is_empty(),
            "case {:?}: the clip's frames carry the drawn face, got {:?}",
            clip.case,
            reply.body
        );
        assert!(
            detections.len() <= MAX_RESULTS_PAGE_SIZE,
            "case {:?}: the default page serves at most {MAX_RESULTS_PAGE_SIZE} detections, got {}",
            clip.case,
            detections.len()
        );
        // "If there are more results than specified in MaxResults, the value of NextToken …
        // contains a pagination token": a result set that fits the page it was asked on has no
        // page after it.
        assert!(
            reply.field("NextToken").is_none(),
            "case {:?}: a result set inside the default page carries no cursor, got {:?}",
            clip.case,
            reply.field("NextToken")
        );
        // "An array of detected faces (Faces) sorted by the time the faces were detected."
        let mut last = -1i64;
        for detection in &detections {
            let at = moment(clip.case, detection);
            assert!(
                (0..clip.duration_millis()).contains(&at),
                "case {:?}: a detection's moment is inside the clip's own span of {} ms, got {at}",
                clip.case,
                clip.duration_millis()
            );
            assert!(
                at >= last,
                "case {:?}: the detections run by the time they were detected, got {at} after \
                 {last}",
                clip.case
            );
            last = at;
            assert!(
                detection.get("Face").is_some(),
                "case {:?}: a detection carries the face measured at its moment, got {detection:?}",
                clip.case
            );
        }
        // The media the job ran on, measured: the geometry this fixture encoded and the span its
        // pictures cover.
        let metadata = reply.field("VideoMetadata").cloned().unwrap_or(Value::Null);
        for (member, expected) in [
            ("FrameWidth", i64::from(clip.width)),
            ("FrameHeight", i64::from(clip.height)),
            ("DurationMillis", clip.duration_millis()),
        ] {
            let actual = metadata.get(member).and_then(Value::as_i64);
            assert_eq!(
                actual,
                Some(expected),
                "case {:?}: the {member} the clip's own track declares is {expected}, got \
                 {actual:?}",
                clip.case
            );
        }
    }
}

/// RULE, the other half: the same job read a page at a time — at any page size a caller may ask
/// for, including the published default and a size past the published maximum — serves exactly the
/// detections one unpaged read serves, once each and in the same order.
#[tokio::test]
async fn following_the_cursors_serves_exactly_what_one_read_serves() {
    let router = seeded().await;

    let mut started: Vec<(Clip, String)> = Vec::new();
    for clip in clips() {
        let job_id = start_faces(&router, clip.case, clip.key, None).await;
        started.push((clip, job_id));
    }

    for (clip, job_id) in &started {
        let whole = finished(&router, clip.case, job_id, json!({}))
            .await
            .list("Faces");
        assert!(
            !whole.is_empty(),
            "case {:?}: the clip's frames carry the drawn face",
            clip.case
        );
        let count = i64::try_from(whole.len()).expect("a page of detections");

        // The page sizes a caller may ask for, against the set the job measured: one at a time, a
        // size between one and the whole set, exactly the whole set, one past it, the published
        // default named explicitly, and a size past the published maximum — which is held at it.
        let published_maximum = i64::try_from(MAX_RESULTS_PAGE_SIZE).expect("the published page");
        let sizes: Vec<Option<i64>> = vec![
            None,
            Some(1),
            Some((count / 2).max(1)),
            Some(count),
            Some(count + 1),
            Some(published_maximum),
            Some(published_maximum * 2),
        ];
        for size in sizes {
            let case = format!("{:?} walked at {size:?} a page", clip.case);
            let served = walked(&router, &case, job_id, size, whole.len()).await;
            assert_eq!(
                served, whole,
                "case {case:?}: pages of {size:?} serve exactly what one read serves, got {} of {}",
                served.len(),
                whole.len()
            );
        }
    }
}
