// SPDX-License-Identifier: CC0-1.0

//! The wire harness every suite in this crate drives the emulator through: one
//! shared engine behind the same `MultiServiceRouter` the production binary
//! mounts, plus the request/response plumbing an AWS SDK would do.
//!
//! It lives here rather than in each suite so there is ONE copy of it: a second
//! copy is a second place where "what a client sees" can drift.

use std::sync::Arc;

use service_com_amazonaws_eks_awswesleyfrontend::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// One answer from the emulator, reduced to what a client branches on.
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    /// The restJson1 error envelope's `__type`, absent on success.
    pub error_type: Option<String>,
    pub body: serde_json::Value,
    /// The id the response names the request it answered by — what an SDK reports as
    /// `ResponseMetadata.RequestId`, read off the one header AWS carries it in
    /// ([`REQUEST_ID_HEADER`]). `None` is a response that named no request at all.
    pub request_id: Option<String>,
}

impl Answer {
    /// The error `message` an answer carries, whichever casing the envelope spells it
    /// with. Empty on a success answer, which carries none.
    ///
    /// Here rather than in a suite, beside [`error_code`], so the suites that assert
    /// refusal WORDING all read the member the same way.
    pub fn message(&self) -> String {
        self.body["message"]
            .as_str()
            .or_else(|| self.body["Message"].as_str())
            .unwrap_or_default()
            .to_string()
    }

    pub fn cluster(&self) -> &serde_json::Value {
        &self.body["cluster"]
    }

    pub fn association(&self) -> &serde_json::Value {
        &self.body["association"]
    }

    pub fn addon(&self) -> &serde_json::Value {
        &self.body["addon"]
    }
}

/// The emulator under test: one shared engine, one service, authentication off so a
/// test signs nothing (the credential scope below is still parsed for its region).
pub fn emulator() -> MultiServiceRouter {
    emulator_with_engine().0
}

/// The same emulator, with a handle on the engine behind it — what a suite needs when
/// it has to read or write the store directly (to stand up a precondition only an
/// operation that is still a 501 scaffold could otherwise write).
pub fn emulator_with_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Percent-encode a value that travels in ONE path segment, the way an AWS SDK
/// encodes an `@httpLabel`: `/` must not look like a segment separator.
///
/// Written out rather than pulled from `percent-encoding`, because a new
/// dependency means a new `Cargo.lock` entry and these tests deliberately leave
/// that file — the one every concurrent fix also edits — untouched. The rule is
/// the one an SDK applies to a non-greedy label: keep the unreserved set
/// (`A-Za-z0-9`, which is a subset of RFC 3986's, so this is a superset of what
/// must be escaped) and percent-encode every other byte; the server
/// percent-decodes the segment either way.
pub fn encode_label(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// Whether `value` has the hyphenated `8-4-4-4-12` lowercase-hex form every
/// identifier this service MINTS for a resource carries — the last segment of a
/// node group's, an add-on's, a Fargate profile's and a capability's ARN.
///
/// Here rather than in each suite for the same reason the rest of this module is:
/// a second copy is a second place the form can drift from what the service mints.
pub fn is_uuid_shaped(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|digit| digit.is_ascii_hexdigit()))
}

/// The error code a client matches on, with the `shape#` prefix a restJson1
/// envelope may carry stripped. Empty on a success answer, which carries no
/// error type at all.
pub fn error_code(answer: &Answer) -> String {
    answer
        .error_type
        .as_deref()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The response header AWS names the request a response answered in, which is where an SDK
/// reads `ResponseMetadata.RequestId` from.
///
/// Here rather than in a suite so every suite that asserts a response names its request reads
/// ONE header name.
pub const REQUEST_ID_HEADER: &str = "x-amzn-requestid";

/// The id `response` names the request it answered by, or `None` for a response that named
/// none — read off [`REQUEST_ID_HEADER`], the one place this crate's tests read it.
///
/// Here rather than in each suite that builds an [`Answer`] itself, for the reason the rest of
/// this module is here: a second reading is a second place the header name can drift.
pub fn named_request(response: &http::Response<bytes::Bytes>) -> Option<String> {
    response
        .headers()
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// The access key id [`call`] signs with: a key neither STS nor IAM holds a record for,
/// which is the account's own published credential.
pub const DEFAULT_ACCESS_KEY_ID: &str = "AKIDEXAMPLE";

/// The status a tag MUTATION of this service answers.
///
/// `TagResource` and `UntagResource` both have an EMPTY output shape and answer 204 No
/// Content — the status the service this emulates answers a tag write with, which is
/// what a client branching on "no content" for such a write reads. A read of the tags
/// (`ListTagsForResource`) carries a body and answers 200.
///
/// It lives here, beside the harness every suite drives, so the suites that assert a
/// tag write's status all name ONE value.
pub const TAG_MUTATION_STATUS: u16 = 204;

/// The emulator under test beside the two services a decision about WHO is calling reads
/// from: IAM (the user, the role and their identity policies) and STS (the session a role
/// is assumed into), all over the SAME shared engine.
///
/// Here rather than in a suite for the same reason the rest of this module is: a second
/// copy is a second place where "what a client sees" can drift.
pub fn emulator_with_identity() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// The text of the first `<name>…</name>` element of a response body — what reads one
/// value out of the awsQuery answer an IAM or STS setup call gives.
pub fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// One awsQuery call to a peer service of this emulator — IAM or STS — as the account's
/// own credential, answering its HTTP status and body text.
///
/// Here rather than in a suite because more than one suite needs a peer record to exist
/// before this service will serve a request that names it (an IAM role, an assumed
/// session), and a second copy is a second place where those setup calls can drift.
pub async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&encode_label(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={DEFAULT_ACCESS_KEY_ID}/20260101/us-west-2/\
                 {signing_name}/aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

pub async fn call(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &str,
) -> Answer {
    call_as(router, DEFAULT_ACCESS_KEY_ID, region, method, uri, body).await
}

/// How long a clock-owed move is given before a suite calls it a failure. Generous
/// on purpose: what a suite asserts is the state a call reaches, never how fast the
/// host gets there.
pub const POLL_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// How often [`read_until`] looks again. See [`POLL_DEADLINE`].
pub const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(25);

/// Call `read` until `holds` is true of what it answers, or [`POLL_DEADLINE`]
/// passes.
///
/// The ONE place a suite waits for a clock-owed move: the condition is waited for by
/// LOOKING AGAIN, never by waiting out a span, so a suite asserts the state a call
/// reaches rather than how fast the host gets there. `case` names the row and `what`
/// names the condition, so the failure says which wait gave up on what.
///
/// Here rather than in each suite for the same reason the rest of this module is: a
/// second copy is a second place where the waiting can drift.
pub async fn read_until<Read, Fut, Holds>(
    case: &str,
    what: &str,
    mut read: Read,
    holds: Holds,
) -> Answer
where
    Read: FnMut() -> Fut,
    Fut: std::future::Future<Output = Answer>,
    Holds: Fn(&Answer) -> bool,
{
    let deadline = std::time::Instant::now() + POLL_DEADLINE;
    loop {
        let answer = read().await;
        if holds(&answer) {
            return answer;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: {what} never held, last read {answer:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Move the instant one of a cluster's asynchronous updates is owed its
/// `Successful` status at — and with it the status the cluster is handed back to
/// when that update completes.
///
/// Every move this service's clock owes a record falls due inside one window
/// ([`service_com_amazonaws_eks_awswesleyfrontend::state::OWED_MOVE_SETTLEMENT_WINDOW`]),
/// and no call brings one forward or waits one out. A suite that has to observe a
/// cluster WHILE its update runs therefore holds that instant PAST the window, and
/// moves it into the past to let the next call complete it — it drives the clock rather
/// than racing it.
///
/// Here rather than in each suite for the same reason the rest of this module is: a
/// second copy is a second place where the driving can drift.
pub fn hold_cluster_update(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    update_id: &str,
    completes_at: std::time::SystemTime,
) {
    let store = engine
        .state::<service_com_amazonaws_eks_awswesleyfrontend::state::ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(&(region.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be in the store"));
    let update = record
        .updates
        .get_mut(update_id)
        .unwrap_or_else(|| panic!("the update {update_id:?} must be on the cluster {cluster:?}"));
    update.succeeds_at = Some(completes_at);
}

/// Move the instant the on-demand insights refresh of one cluster is owed its
/// completion at.
///
/// Same purpose as [`hold_cluster_update`], for the other asynchronous span a
/// cluster can be running: held PAST that window the refresh is one every
/// call finds still running, and moved into the past it is one the clock has already
/// ended.
pub fn hold_insights_refresh(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    completes_at: std::time::SystemTime,
) {
    let store = engine
        .state::<service_com_amazonaws_eks_awswesleyfrontend::state::ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(&(region.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be in the store"));
    let refresh = record
        .insights_refresh
        .as_mut()
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be running a refresh"));
    refresh.completes_at = Some(completes_at);
}

/// Move the instant the clock owes ONE cluster its `ACTIVE` status at, and answer the
/// instant it was moved to.
///
/// Same purpose as [`hold_cluster_update`], for the span a cluster's own creation runs in:
/// the instant the clock owes that move at is stored on the record, and a suite
/// that has to observe a cluster WHILE its control plane is still being created — the
/// `CREATING` status, the connection surface a provisioned control plane has and the state
/// refusals that stand for it — holds that instant PAST
/// the window every owed move falls due inside rather than racing the span. Moved into the
/// past it is a cluster the clock has already settled.
pub fn hold_cluster_activation(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    active_at: std::time::SystemTime,
) -> std::time::SystemTime {
    let store = engine
        .state::<service_com_amazonaws_eks_awswesleyfrontend::state::ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(&(region.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be in the store"));
    record.status =
        service_com_amazonaws_eks_awswesleyfrontend::state::STATUS_CREATING.to_string();
    record.active_at = Some(active_at);
    active_at
}

/// An instant NO move of this service is owed at yet: past the window every one of them
/// falls due inside
/// ([`service_com_amazonaws_eks_awswesleyfrontend::state::OWED_MOVE_SETTLEMENT_WINDOW`]),
/// so a record whose due instant is held here is one the clock has not reached and will
/// not reach while the case runs.
///
/// What a suite hands [`hold_cluster_activation`] and [`hold_cluster_update`] to observe a
/// record mid-move. Nothing waits for it: it is the clock being DRIVEN, not raced.
#[must_use]
pub fn not_yet_due() -> std::time::SystemTime {
    std::time::SystemTime::now()
        + 2 * service_com_amazonaws_eks_awswesleyfrontend::state::OWED_MOVE_SETTLEMENT_WINDOW
}

/// Hold the cluster `cluster` in the `CREATING` status for the whole of the case
/// ([`hold_cluster_activation`] at [`not_yet_due`]), which is what a suite that reads the
/// refusals a cluster that is not running yet answers with needs.
pub fn hold_cluster_creating(engine: &Arc<engine::InMemoryEngine>, region: &str, cluster: &str) {
    hold_cluster_activation(engine, region, cluster, not_yet_due());
}

/// Move the instant the clock owes ONE node group its `ACTIVE` status at — the node-group
/// counterpart of [`hold_cluster_activation`], and the same contract.
pub fn hold_nodegroup_activation(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    nodegroup: &str,
    active_at: std::time::SystemTime,
) {
    let store = engine
        .state::<service_com_amazonaws_eks_awswesleyfrontend::state::ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .nodegroups
        .get_mut(&(
            region.to_string(),
            cluster.to_string(),
            nodegroup.to_string(),
        ))
        .unwrap_or_else(|| panic!("the node group {nodegroup:?} must be in the store"));
    record.status =
        service_com_amazonaws_eks_awswesleyfrontend::state::STATUS_CREATING.to_string();
    record.active_at = Some(active_at);
}

/// Move the instant the clock owes ONE cluster the REMOVAL its accepted delete started.
///
/// Same purpose as [`hold_cluster_activation`], for the span a teardown runs in: held past
/// the window every owed move of this service falls due inside
/// ([`not_yet_due`]) the cluster is one every call finds being deleted, and moved into the
/// past it is one the clock has already taken away.
pub fn hold_cluster_deletion(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    removed_at: std::time::SystemTime,
) {
    let store = engine
        .state::<service_com_amazonaws_eks_awswesleyfrontend::state::ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let key = (region.to_string(), cluster.to_string());
    assert!(
        guard.cluster_deletions.contains_key(&key),
        "the deletion of the cluster {cluster:?} must have been accepted"
    );
    guard.cluster_deletions.insert(key, removed_at);
}

/// An instant every move of this service is ALREADY owed at: the clock reached it before
/// the call that reads next, so that call materialises every move the records are owed.
/// The companion of [`not_yet_due`].
#[must_use]
pub fn already_due() -> std::time::SystemTime {
    std::time::SystemTime::now()
        - service_com_amazonaws_eks_awswesleyfrontend::state::OWED_MOVE_SETTLEMENT_WINDOW
}

/// Hold EVERY move this service's clock owes the records of the Region `region` at
/// `when` — the instant each of them is owed its next status at.
///
/// Every owed move of this service falls due inside one window
/// ([`service_com_amazonaws_eks_awswesleyfrontend::state::PROMPT_MOVE_SPAN`]), so a suite
/// that has to observe a record MID-MOVE for longer than that window DRIVES the
/// clock rather than racing it. Held at [`not_yet_due`] every record of the store stays
/// where the call that accepted its move left it, and held in the past the next call
/// materialises all of
/// them — which is the whole of what a suite needs either side of the assertion it is
/// about, without knowing which record kind carries the instant.
///
/// Here rather than in each suite for the same reason the rest of this module is: a second
/// copy is a second place where the driving can drift.
pub fn hold_every_owed_move(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    when: std::time::SystemTime,
) {
    let store = engine
        .state::<service_com_amazonaws_eks_awswesleyfrontend::state::ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let held: Vec<(String, String)> = guard
        .cluster_deletions
        .keys()
        .filter(|(held_region, _)| held_region == region)
        .cloned()
        .collect();
    for key in held {
        guard.cluster_deletions.insert(key, when);
    }
    for ((held_region, _), cluster) in guard.clusters.iter_mut() {
        if held_region != region {
            continue;
        }
        if cluster.active_at.is_some() {
            cluster.active_at = Some(when);
        }
        for update in cluster.updates.values_mut() {
            if update.succeeds_at.is_some() {
                update.succeeds_at = Some(when);
            }
        }
        if let Some(refresh) = cluster.insights_refresh.as_mut() {
            if refresh.completes_at.is_some() {
                refresh.completes_at = Some(when);
            }
        }
        for authority in cluster.certificate_authorities.values_mut() {
            if authority.distribution_complete_at.is_some() {
                authority.distribution_complete_at = Some(when);
            }
        }
    }
    for ((held_region, _, _), nodegroup) in guard.nodegroups.iter_mut() {
        if held_region != region {
            continue;
        }
        if nodegroup.active_at.is_some() {
            nodegroup.active_at = Some(when);
        }
        if nodegroup.removed_at.is_some() {
            nodegroup.removed_at = Some(when);
        }
    }
    for ((held_region, _, _), addon) in guard.addons.iter_mut() {
        if held_region != region {
            continue;
        }
        if addon.active_at.is_some() {
            addon.active_at = Some(when);
        }
        if addon.removed_at.is_some() {
            addon.removed_at = Some(when);
        }
    }
    for ((held_region, _, _), profile) in guard.fargate_profiles.iter_mut() {
        if held_region != region {
            continue;
        }
        if profile.active_at.is_some() {
            profile.active_at = Some(when);
        }
        if profile.removed_at.is_some() {
            profile.removed_at = Some(when);
        }
    }
    for ((held_region, _, _), capability) in guard.capabilities.iter_mut() {
        if held_region != region {
            continue;
        }
        if capability.active_at.is_some() {
            capability.active_at = Some(when);
        }
    }
}

/// Move the instant one of a cluster's ACCESS ENTRIES was last modified at.
///
/// Same purpose as [`hold_cluster_update`], for the one instant an entry carries that a later
/// call rewrites: `UpdateAccessEntry` restamps `modifiedAt` to the instant of the call that
/// made it, and a reported instant carries milliseconds, so two calls landing inside one of
/// them would leave the move unreadable. A suite that has to READ that move therefore holds
/// the stored instant back and asserts the next call moved past it — it drives the clock
/// rather than racing its resolution.
///
/// Here rather than in a suite for the same reason the rest of this module is: a second copy
/// is a second place where the driving can drift.
pub fn hold_access_entry_modified_at(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    principal: &str,
    modified_at: std::time::SystemTime,
) {
    let store = engine
        .state::<service_com_amazonaws_eks_awswesleyfrontend::state::ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(&(region.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be in the store"));
    let entry = record
        .access_entries
        .get_mut(principal)
        .unwrap_or_else(|| {
            panic!("the access entry for {principal:?} must be on the cluster {cluster:?}")
        });
    entry.modified_at = modified_at;
}

/// [`call`] addressed AT `host`: the request target carries that `host[:port]` and so does
/// the `host` header, which is what names the endpoint of this emulator the request reached.
///
/// WHICH endpoint a request arrived on decides the address a cluster publishes for itself —
/// its OIDC issuer among them — so more than one suite has to drive a call at a stated host.
/// Here rather than in each of them, beside [`call_as`], so both send the same shaped
/// request.
pub async fn call_at_host(
    router: &MultiServiceRouter,
    host: &str,
    region: &str,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={DEFAULT_ACCESS_KEY_ID}/20260101/{region}/eks/\
                 aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(body.to_owned()))
        .expect("a well-formed test request");
    answered(router.dispatch(request).await)
}

/// [`call`], signed with `access_key_id` in the SigV4 credential scope — which is where
/// this emulator reads WHICH principal a request speaks for. One request builder for both,
/// so a suite that drives a particular caller cannot send a differently shaped request
/// from every other suite.
pub async fn call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    region: &str,
    method: &str,
    uri: &str,
    body: &str,
) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{region}/eks/aws4_request, \
                 SignedHeaders=host, Signature=deadbeef"
            ),
        )
        .body(bytes::Bytes::from(body.to_owned()))
        .expect("a well-formed test request");

    let response = router.dispatch(request).await;
    answered(response)
}

/// One dispatched response, as the [`Answer`] every suite branches on: the status, the
/// restJson1 `__type` wherever the envelope carries it, and the parsed body.
///
/// The ONE reading of a response in this crate's tests, shared by [`call_as`] and
/// [`call_at_host`] so the two cannot read one differently.
fn answered(response: http::Response<bytes::Bytes>) -> Answer {
    let status = response.status().as_u16();
    let request_id = named_request(&response);
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = response.body();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(bytes).unwrap_or(serde_json::Value::Null)
    };
    let error_type = error_type.or_else(|| {
        body.get("__type")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    });
    Answer {
        status,
        error_type,
        body,
        request_id,
    }
}
