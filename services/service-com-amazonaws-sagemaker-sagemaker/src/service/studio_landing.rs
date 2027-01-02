// SPDX-License-Identifier: CC0-1.0

//! Serves the STUDIO LANDING addresses a Studio domain publishes — its own `Url`, and the
//! `Url` of every space in it — at the addresses `CreateDomain` and `CreateSpace` minted for
//! them.
//!
//! A domain's `Url` is "the URL to the created domain" — an address whose whole point is
//! that the caller FOLLOWS it — so it has to lead to a name this emulator answers for: Studio
//! publishes one host per domain, in a zone of its own, and this service publishes that same
//! shape in the zone it may announce a name of its own in
//! ([`crate::state::studio_domain_host`]) rather than in the zone AWS serves Studio in, which
//! resolves at genuine Studio or at nothing at all for a client of this emulator. This module
//! serves the landing at that host, and a space's own address — that same address with the
//! space named in its query ([`crate::state::studio_space_url`]) — the same way.
//!
//! It also serves the landing at the PATH form of the same address
//! ([`crate::state::studio_domain_path`]), for a client that resolves no name and reaches this
//! emulator's front door instead — what a plane published under a host of its own carries in
//! its path when the host cannot be resolved. Both lead to one landing, read off one store.
//!
//! Studio is reached by SIGNING IN, so this plane serves nothing to a fetch that carries no
//! live presigned-URL grant of the domain it addresses — the grant
//! `CreatePresignedDomainUrl` recorded, which the hand-off that operation's address answers
//! brings here in the query ([`crate::service::presigned_session`]). Real Studio answers a
//! domain URL opened with no session with a sign-in challenge rather than with the domain's
//! configuration, and this route declares no auth scheme ([`ErasedOperation::auth_schemes`]
//! answers an empty list) because a browser following the URL signs nothing: the grant IS the
//! credential this surface verifies for itself.
//!
//! * a `GET` carrying no live grant of the domain it addresses is `403`, with a one-line
//!   sign-in reason and NOTHING about the domain, the space or the session in it — which is
//!   also what an address naming a domain this account does not hold is answered with, since
//!   no grant of it can exist;
//! * a `GET` carrying one reports where that domain lands the user it signs in — its id, its
//!   name, the status it is in, how its members authenticate, the default experience its
//!   resolved settings name, the profile the grant signs in as and when that session stops
//!   authenticating — and, for a space address, that space under its domain;
//! * a space the domain does not hold is `404`, a domain whose resolved settings do not admit
//!   Studio at all is `403` ("If this value is set to `DISABLED`, the user cannot access
//!   Studio"), and a resource the service has not finished provisioning is `503`, because
//!   Studio is not serving for it yet.
//!
//! The model binds no operation to that path — a landing page is not an API call, it is
//! what the API's URL points at — so it is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table.
//!
//! What it answers is read off the stored domain, so a landing fetch and a `DescribeDomain`
//! or `DescribeSpace` of the same resource cannot disagree. The one write is the transition
//! the clock already owed that resource, which was due at its stored instant whether or not
//! anybody fetched the address — and it is made only for a fetch the grant authenticated.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use super::published_address::{
    answer, decoded_segments, query_field, FETCH_METHOD, JSON_MEDIA_TYPE, PLAIN_MEDIA_TYPE,
};

/// The method a landing address is opened on: a browser following the domain's `Url`.
const LANDING_METHOD: &str = FETCH_METHOD;

/// The media type the landing report is served in.
const LANDING_MEDIA_TYPE: &str = JSON_MEDIA_TYPE;

/// What a fetch that has not signed in is answered with: the one-line sign-in reason, and
/// nothing about the domain, the space or the session — a fetch this surface did not
/// authenticate learns nothing from it, including whether the address names a domain at all.
/// The address is opened by a browser rather than by an AWS SDK, so the answer is the status
/// itself with that line and no API error envelope.
const NOT_SIGNED_IN: &str =
    "this address serves Studio only to a signed-in session: open the presigned domain URL \
     CreatePresignedDomainUrl mints\n";

/// What a fetch addressing a domain this account does not hold is answered with, once it HAS
/// signed in — a domain released between the mint and the fetch.
const NO_DOMAIN: &str = "no Studio domain is served at this address\n";

/// What a fetch addressing a space the domain does not hold is answered with.
const NO_SPACE: &str = "no Studio space is served at this address\n";

/// What a fetch of a domain whose resolved settings do not admit Studio is answered with.
const NO_STUDIO: &str = "this domain does not admit Studio\n";

/// The Smithy auth scheme an empty override is spelled with: see
/// [`ErasedOperation::auth_schemes`] below.
const ANONYMOUS: &[&str] = &[];

/// Serves the Studio landing addresses of this service.
///
/// Owns the shared engine, as an operation does, because what it serves is the domain the
/// create wrote: nothing is held beside those records, so a landing fetch and a describe
/// report the same domain.
pub struct StudioLandingRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> StudioLandingRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Whether this route serves `req`, which is what the service's `can_handle` and
    /// `override_operation` seams both ask. `host` is what the request STATED about the
    /// address it reached, because a landing published under a host of its own is addressed by
    /// that host.
    pub fn claims(&self, method: &str, uri: &str, host: Option<&str>) -> bool {
        addressed(method, uri, host).is_some()
    }

    /// Serve one fetch of a landing address.
    fn serve(&self, req: &RtRequest) -> RtResponse {
        let Some(addressed) = addressed(req.method(), req.uri(), stated_host(req)) else {
            return answer(404, PLAIN_MEDIA_TYPE, NO_DOMAIN);
        };
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return answer(500, PLAIN_MEDIA_TYPE, NOT_SIGNED_IN);
        };
        let now = std::time::SystemTime::now();
        let mut store = state.lock();
        // WHO the fetch is, settled BEFORE anything of the domain is read or written: Studio
        // is reached by signing in, and the grant `CreatePresignedDomainUrl` recorded is the
        // credential this surface verifies for itself — the token the hand-off brings here
        // names a user profile of the domain this address names, and only while both windows
        // that grant holds are still open. A fetch that carries none, carries one the clock
        // has closed, or carries one of ANOTHER domain is answered the sign-in reason and
        // nothing else: no status, no configuration, no session, and no transition
        // materialised on a resource it never authenticated for.
        let signed_in = query_field(req.uri(), crate::state::PRESIGNED_DOMAIN_TOKEN_FIELD)
            .and_then(|token| {
                let subject = store.domain_session_subject(addressed.domain_id(), &token)?;
                match store.presigned_session(
                    crate::state::USER_PROFILE_ARN_KIND,
                    &subject,
                    &token,
                    now,
                ) {
                    crate::state::PresignedSession::Open {
                        subject_arn,
                        session_expires_at,
                    } => Some((subject_arn, session_expires_at)),
                    _ => None,
                }
            });
        let Some(signed_in) = signed_in else {
            drop(store);
            return answer(403, PLAIN_MEDIA_TYPE, NOT_SIGNED_IN);
        };
        // Resolved through the crate's one domain lookup, so a domain whose removal the
        // clock already completed is gone here exactly as it is for `DescribeDomain`.
        let Some(domain) = store.domain_mut(addressed.domain_id(), now) else {
            drop(store);
            return answer(404, PLAIN_MEDIA_TYPE, NO_DOMAIN);
        };
        // The only write: the transition the clock already owed this domain, which a
        // reader would have materialised too, so what this address reports and what the
        // control plane reports cannot disagree.
        domain.settle_status(now);
        let reported = Landing {
            domain_id: domain.id.clone(),
            domain_name: domain.name.clone(),
            status: domain.status.clone(),
            auth_mode: domain.auth_mode.clone(),
            landing_uri: domain.default_user_settings.default_landing_uri.clone(),
            studio_web_portal: domain.default_user_settings.studio_web_portal.clone(),
        };
        // A space is reached THROUGH its domain, so its own status is what decides whether
        // the space is serving; it is settled and read the same way, through the crate's one
        // space lookup.
        let space = match &addressed {
            Addressed::Domain(_) => None,
            Addressed::Space {
                domain_id,
                space_name,
            } => match store.space_mut(domain_id, space_name, now) {
                Some(space) => {
                    space.settle_status(now);
                    Some((space.name.clone(), space.status.clone()))
                }
                None => {
                    drop(store);
                    return answer(404, PLAIN_MEDIA_TYPE, NO_SPACE);
                }
            },
        };
        drop(store);

        // A domain whose resolved settings do not admit Studio serves no Studio to land
        // on, whatever the default experience of the domain is — and neither does anything
        // in it.
        if reported
            .studio_web_portal
            .as_deref()
            .is_some_and(|portal| portal != crate::state::DEFAULT_STUDIO_WEB_PORTAL)
        {
            return answer(403, PLAIN_MEDIA_TYPE, NO_STUDIO);
        }
        // Studio is reached once the service has finished provisioning the resource the
        // address names: before that — and for one whose provisioning failed or that is
        // being torn down — there is nothing serving at this address yet, and the status
        // says which.
        let (subject, status) = match &space {
            Some((_, space_status)) => ("space", space_status.clone()),
            None => ("domain", reported.status.clone()),
        };
        let serving = match &space {
            Some((_, space_status)) => space_status == crate::state::SPACE_STATUS_IN_SERVICE,
            None => reported.status == crate::state::DOMAIN_STATUS_IN_SERVICE,
        };
        if !serving {
            return answer(
                503,
                PLAIN_MEDIA_TYPE,
                &format!("this {subject} serves no Studio while it is in {status} status\n"),
            );
        }
        answer(
            200,
            LANDING_MEDIA_TYPE,
            &reported.rendered(space.as_ref(), &signed_in),
        )
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for StudioLandingRoute<Eng> {
    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let answer = self.serve(req);
        Box::pin(async move { answer })
    }

    /// Who may reach this address: whoever holds a live presigned-URL grant of the domain it
    /// names. A domain's `Url` is opened by a browser, which presents no SigV4 credential, so
    /// the framework evaluates none — this route verifies the grant itself and serves nothing
    /// but the sign-in reason without one (see [`Self::serve`]).
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        Some(ANONYMOUS)
    }
}

/// Where one domain lands a user, as the stored domain holds it.
struct Landing {
    domain_id: String,
    domain_name: String,
    status: String,
    auth_mode: String,
    /// The default experience the domain's resolved settings name, as
    /// `DefaultUserSettings.DefaultLandingUri` holds it.
    landing_uri: Option<String>,
    /// Whether those settings admit Studio, as `DefaultUserSettings.StudioWebPortal`
    /// holds it.
    studio_web_portal: Option<String>,
}

impl Landing {
    /// The landing report, every member read off the stored domain — off the stored space
    /// where the address named one, and off the GRANT the fetch signed in with.
    fn rendered(
        &self,
        space: Option<&(String, String)>,
        signed_in: &(String, std::time::SystemTime),
    ) -> String {
        let mut reported = ::serde_json::json!({
            "DomainId": self.domain_id,
            "DomainName": self.domain_name,
            "Status": self.status,
            "AuthMode": self.auth_mode,
            "DefaultLandingUri": self.landing_uri,
            "StudioWebPortal": self.studio_web_portal,
        });
        if let Some((space_name, space_status)) = space {
            reported["SpaceName"] = ::serde_json::Value::from(space_name.as_str());
            reported["SpaceStatus"] = ::serde_json::Value::from(space_status.as_str());
        }
        // The session the holder signed in with: the profile the grant signs in as and the
        // instant that session stops authenticating, both read off the grant.
        let (subject_arn, session_expires_at) = signed_in;
        let expires_at = session_expires_at
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .map(|since_epoch| since_epoch.as_secs_f64())
            .unwrap_or_default();
        reported["ResourceArn"] = ::serde_json::Value::from(subject_arn.as_str());
        reported["SessionExpiresAt"] = ::serde_json::Value::from(expires_at);
        reported.to_string()
    }
}

/// One landing address, as it names what it addresses: a domain's own, or a space's under
/// it.
#[derive(Debug, PartialEq, Eq)]
enum Addressed {
    /// The domain's own landing address: the root of the host that domain's Studio is
    /// published on, and the path form of the same address.
    Domain(String),
    /// A space's address under it: that same address with the space's name in its query
    /// (`…?spaceName=<SpaceName>`), as [`crate::state::studio_space_url`] publishes it
    /// and as the hand-off of a presigned domain URL naming a space carries it.
    Space {
        domain_id: String,
        space_name: String,
    },
}

impl Addressed {
    /// The `DomainId` the address names, which both forms carry: a space is reached through
    /// its domain.
    fn domain_id(&self) -> &str {
        match self {
            Self::Domain(domain_id) => domain_id,
            Self::Space { domain_id, .. } => domain_id,
        }
    }
}

/// The host one fetch of a published address STATED it reached, as the client wrote it.
///
/// A landing is published under a host of the domain's own, so the host is half of the address
/// a fetch names; it is read off the request the way every other reader of a stated host reads
/// it (`service_common::data_plane_addressing::addressed_authority`).
fn stated_host(req: &RtRequest) -> Option<&str> {
    req.headers().get(::http::header::HOST.as_str())
}

/// The landing address `uri` names on a `GET`, or `None` when the request is not one this
/// route serves.
///
/// TWO addresses lead to one landing, for the reason the module docs give:
///
/// * the HOST form this service publishes — a host of the domain's own Studio zone
///   ([`crate::state::studio_host_domain`], the reading that takes the domain's id back out of
///   it) over the root path, which is where a browser that resolved the published name arrives;
/// * the PATH form the same landing is served at for a client that resolves no name
///   ([`crate::state::studio_domain_path`]), whose segments are read the way the mint wrote
///   them — percent-decoded — so the identifiers resolved here are the ones the records are
///   held under.
///
/// The SPACE is read out of the query field its address names it in
/// ([`crate::state::PRESIGNED_SESSION_SPACE_FIELD`]) either way, which is where the mint put it
/// ([`crate::state::studio_space_url`]) and where the hand-off of a presigned domain URL
/// naming a space carries it.
fn addressed(method: &str, uri: &str, host: Option<&str>) -> Option<Addressed> {
    if method != LANDING_METHOD {
        return None;
    }
    let domain_id = addressed_domain(uri, host)?;
    match query_field(uri, crate::state::PRESIGNED_SESSION_SPACE_FIELD)
        .filter(|space_name| !space_name.is_empty())
    {
        Some(space_name) => Some(Addressed::Space {
            domain_id,
            space_name,
        }),
        None => Some(Addressed::Domain(domain_id)),
    }
}

/// The `DomainId` a fetch of `uri` stating the host `host` addresses, by either of the two
/// forms [`addressed`] describes.
fn addressed_domain(uri: &str, host: Option<&str>) -> Option<String> {
    // The host form: the published name, over the root path this service publishes it with —
    // a path of this emulator's own under such a host is not a landing address.
    if let Some(domain_id) = host.and_then(crate::state::studio_host_domain) {
        if ::service_common::request_path(uri) == "/" {
            return Some(domain_id);
        }
    }
    let segments = decoded_segments(uri);
    let [namespace, plane, kind, domain_id, landing] = segments.as_slice() else {
        return None;
    };
    if namespace != ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
        || plane != crate::state::PRESIGNED_SESSION_PLANE
        || kind != crate::state::DOMAIN_ARN_KIND
        || landing != crate::state::STUDIO_LANDING_SEGMENT
    {
        return None;
    }
    Some(domain_id.clone())
}
