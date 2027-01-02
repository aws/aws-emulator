// SPDX-License-Identifier: CC0-1.0

//! The PUSH a client makes at the registry URL `GetAuthorizationToken` published — taking
//! `proxyEndpoint` VERBATIM as the base, exactly as `docker login` and every client that
//! derives its push target from it does.
//!
//! RULE under test: **a registry address this service publishes for a caller to dial
//! (`AuthorizationData$proxyEndpoint`, "The registry URL to use for this authorization token in
//! a `docker login` command. The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") is `https://` followed by an address
//! this emulator ANSWERS the Docker Registry v2 API at — the authority it publishes that
//! registry's repositories at, which a client OPENS A CONNECTION to as it stands — so the whole
//! `docker push` sequence is served at that base: `POST <base>/v2/<name>/blobs/uploads/` opens
//! a session and is answered `202` with a `Location` under that same base, the `PUT` of that
//! location carrying `?digest=<digest>` is answered `201`, and the manifest `PUT` is answered
//! `201`, after which a `GET` at the base serves the image that was pushed.**
//!
//! A published value is DIALLED: its holder resolves the host through its OWN resolver, which
//! answers the names a zone reserves and not labels somebody prefixed to them. So a name
//! composed by writing the registry's documented labels over a zone — and a name in a zone AWS
//! serves its own registries in, which resolves at genuine Amazon ECR — is an address no client
//! off this process reaches: authentication appears to succeed and then every blob upload and
//! manifest `PUT` fails at connection time, so no image can be placed in the registry and
//! nothing downstream that needs a pullable image can be driven at all. That registry's own
//! documented name is SERVED BESIDE the published address, for a client pointed at it by hand,
//! which `crate::published_registry_name_identifies_and_answers` covers.
//!
//! What this suite adds to its siblings is the PUSH at the published base, over a connection
//! OPENED to it rather than through the router's front door: `crate::authorization_token` and
//! `crate::published_registry_address` assert which address the member carries and read the
//! registry API's root at it, and `crate::registry_v2_blob_push` drives the push legs at one
//! fixed host. The rows here join the two — what was published, and the push that has to work
//! there.
//!
//! The rows differ along what the rule generalises over: the address this emulator is SERVED at
//! (a loopback socket, another port on it, an IPv6 socket, a host an operator serves it under)
//! crossed with the endpoint the caller ARRIVED on (that socket, a loopback name, the registry
//! host AWS publishes, those same registry labels written over the loopback zone, this
//! service's own endpoint host), the Region the call was signed for, and the repository-name
//! form. None of them is a recorded request.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;

use crate::wire::{
    assert_login_registry_url, at, emulator_served_at_with_engine, layer_digest, ok_addressed_to,
    published_registry_authority,
};

/// The media type a Docker v2 manifest is pushed and served under.
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the configuration blob a Docker v2 manifest references.
const DOCKER_CONFIG_MEDIA_TYPE: &str = "application/vnd.docker.container.image.v1+json";

/// The header a registry states the content digest of what it holds in.
const CONTENT_DIGEST_HEADER: &str = "docker-content-digest";

/// The tag every row pushes its image under.
const TAG: &str = "latest";

/// One pairing of the two endpoints a published value is read against: where this emulator is
/// SERVED, and the `Host` the caller ARRIVED on. Neither may decide whether the published base
/// can be pushed to.
struct Arrival {
    case: &'static str,
    served_base: &'static str,
    reached: &'static str,
    /// The Region the call is signed for, which is the registry the token is issued for.
    region: &'static str,
    /// The repository the push addresses, spanning the name forms `RepositoryName`'s pattern
    /// admits.
    repository: &'static str,
}

/// The pairings the rows drive.
const ARRIVALS: &[Arrival] = &[
    Arrival {
        case: "a client talking to the socket this emulator is served on",
        served_base: "https://127.0.0.1:9297",
        reached: "127.0.0.1:9297",
        region: "us-west-2",
        repository: "pushed-at-the-login-url",
    },
    Arrival {
        case: "a caller on the registry host AWS publishes for this account",
        served_base: "https://127.0.0.1:9297",
        reached: "000000000000.dkr.ecr.us-west-2.amazonaws.com",
        region: "us-west-2",
        repository: "team/platform/pushed-nested",
    },
    Arrival {
        case: "a caller on the registry labels written over the loopback zone",
        served_base: "https://127.0.0.1:36619",
        reached: "000000000000.dkr.ecr.eu-west-1.localhost:36619",
        region: "eu-west-1",
        repository: "a.b_c--d",
    },
    Arrival {
        case: "a caller on this service's own endpoint host, served under an operator's name",
        served_base: "https://registry.emulator.test:8443",
        reached: "api.ecr.cn-north-1.amazonaws.com",
        region: "cn-north-1",
        repository: "pushed-in-another-partition",
    },
    Arrival {
        case: "a caller on the loopback name, served on an IPv6 socket",
        served_base: "https://[::1]:9443",
        reached: "localhost:9443",
        region: "ap-southeast-2",
        repository: "ab",
    },
];

/// What the registry answered one request made on a connection opened to the published base:
/// the status, its headers, and the bytes it served.
struct Answered {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

impl Answered {
    /// The value of one header, or the empty string when the answer carries none.
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}

/// A client pushing at the base a `docker login` was pointed at: the engine whose register
/// resolves that address, the credential the same call issued, and the case every assertion
/// names.
struct Client<'a> {
    engine: &'a Arc<engine::InMemoryEngine>,
    case: &'a str,
    /// The authority of the published registry URL, dialled as it stands.
    base: &'a str,
    credential: &'a str,
}

impl Client<'_> {
    /// One registry request spoken on a connection this client OPENS to the published base —
    /// the way a `docker push` reaches the address it was handed: the authority is resolved
    /// through the register the owning service recorded the plane answering there in
    /// (`service_common::dialable_data_planes`), so nothing but the published value decides
    /// where the request goes and nothing leaves this process.
    ///
    /// The crate's shared `wire::registry_connect_and_send` reports the status and the body
    /// only, and the subject here is the `Location` a push is handed and the body it sends, so
    /// the request is written here. `Connection: close` makes the answer readable to end of
    /// stream rather than framed here.
    async fn send(
        &self,
        method: &str,
        path: &str,
        content_type: Option<&str>,
        body: &[u8],
    ) -> Answered {
        use ::tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

        let (case, authority) = (self.case, self.base);
        let host = service_common::data_plane_addressing::host_only(authority);
        let port = service_common::data_plane_addressing::addressed_port(Some(authority))
            .and_then(|port| u16::try_from(port).ok())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a published registry URL carrying the port of the \
                     socket serving it, got {authority:?}"
                )
            });
        let planes = service_common::dialable_data_planes::DialablePlanes::of(&**self.engine)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the engine vends the dialable-plane records")
            });
        let dialled = planes.dialable(host, port).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected this emulator to answer at the published \
                 {authority:?}, which nothing is recorded at"
            )
        });
        let mut stream = dialled.plane.dial(None).await.unwrap_or_else(|error| {
            panic!(
                "case {case:?}: no connection to the published {authority:?} was opened: {error}"
            )
        });
        let declared = content_type
            .map(|media_type| format!("Content-Type: {media_type}\r\n"))
            .unwrap_or_default();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Basic {}\r\n\
             Content-Length: {}\r\n{declared}Connection: close\r\n\r\n",
            self.credential,
            body.len()
        );
        let mut request = head.into_bytes();
        request.extend_from_slice(body);
        stream.write_all(&request).await.unwrap_or_else(|error| {
            panic!("case {case:?}: cannot write to {authority:?}: {error}")
        });
        let mut answered = Vec::new();
        stream.read_to_end(&mut answered).await.unwrap_or_else(|error| {
            panic!("case {case:?}: cannot read from {authority:?}: {error}")
        });
        let answered = String::from_utf8_lossy(&answered).into_owned();
        let (head, body) = answered
            .split_once("\r\n\r\n")
            .unwrap_or((answered.as_str(), ""));
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse::<u16>().ok())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: no status line in the answer from {authority:?}: {answered:?}"
                )
            });
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
            .collect();
        Answered {
            status,
            headers,
            body: body.to_string(),
        }
    }
}

/// A Docker v2 image manifest whose configuration is the blob `(digest, size)`.
fn manifest_document(digest: &str, size: usize) -> String {
    json!({
        "schemaVersion": 2,
        "mediaType": DOCKER_V2_MANIFEST,
        "config": {
            "mediaType": DOCKER_CONFIG_MEDIA_TYPE,
            "digest": digest,
            "size": size,
        },
        "layers": [],
    })
    .to_string()
}

// ---------------------------------------------------------------------------
// RULE: the published login URL is an address this emulator answers at, and the whole push
// sequence a container client makes at that base is served there.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_published_login_url_serves_the_push_a_client_makes_at_it() {
    for arrival in ARRIVALS {
        let case = format!("{}, signed for {}", arrival.case, arrival.region);
        let (router, engine) = emulator_served_at_with_engine(arrival.served_base);
        let repository = arrival.repository;

        // The repository a push addresses, and the credential a `docker login` of this caller
        // is issued — both taken exactly as a client takes them, at the endpoint it arrived on.
        let created = ok_addressed_to(
            &router,
            &case,
            arrival.reached,
            arrival.region,
            "CreateRepository",
            &json!({"repositoryName": repository}),
        )
        .await;
        let repository_uri = at(&created, "/repository/repositoryUri")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a repositoryUri in {created}"))
            .to_string();
        let issued = ok_addressed_to(
            &router,
            &case,
            arrival.reached,
            arrival.region,
            "GetAuthorizationToken",
            &json!({}),
        )
        .await;
        let proxy_endpoint = at(&issued, "/authorizationData/0/proxyEndpoint")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a proxyEndpoint in {issued}"))
            .to_string();
        let credential = at(&issued, "/authorizationData/0/authorizationToken")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a token in {issued}"))
            .to_string();

        // What was published: an address this emulator answers the registry API at, and the
        // very authority the repository's own URI carries — so a client that logs in here and
        // pushes what the create reported is talking to one registry.
        let base = assert_login_registry_url(&case, &proxy_endpoint);
        assert_eq!(
            base,
            published_registry_authority(&engine, arrival.region),
            "case {case:?}: expected the login URL to be the address this emulator publishes \
             the registry it issued the token for at, got {proxy_endpoint:?}"
        );
        assert!(
            repository_uri.starts_with(&format!("{base}/")),
            "case {case:?}: expected the repository {repository_uri:?} to be published under \
             the very base a `docker login` is pointed at ({proxy_endpoint:?})"
        );

        // LEG 1: the blob upload session, opened at the published base.
        let client = Client {
            engine: &engine,
            case: &case,
            base: &base,
            credential: &credential,
        };
        let opened = client
            .send("POST", &format!("/v2/{repository}/blobs/uploads/"), None, &[])
            .await;
        assert_eq!(
            opened.status, 202,
            "case {case:?}: opening a blob upload session at the published {proxy_endpoint:?} \
             must be accepted, got HTTP {} with {:?}",
            opened.status, opened.body
        );
        let location = opened.header("location").to_string();
        assert!(
            location.starts_with(&format!("{proxy_endpoint}/v2/{repository}/blobs/uploads/")),
            "case {case:?}: expected the session to be published under the base the client is \
             pushing at ({proxy_endpoint:?}), got {location:?}"
        );
        let session_path = location
            .strip_prefix(&proxy_endpoint)
            .unwrap_or_else(|| panic!("case {case:?}: {location:?} is not under the push base"))
            .to_string();

        // LEG 2: the closing PUT, carrying the blob and the digest of it.
        let blob = format!("{{\"case\":\"{repository}\"}}").into_bytes();
        let blob_digest = layer_digest(&blob);
        let closed = client
            .send(
                "PUT",
                &format!("{session_path}?digest={blob_digest}"),
                None,
                &blob,
            )
            .await;
        assert_eq!(
            closed.status, 201,
            "case {case:?}: closing the session at {location:?} must create the blob, got HTTP \
             {} with {:?}",
            closed.status, closed.body
        );
        assert_eq!(
            closed.header(CONTENT_DIGEST_HEADER),
            blob_digest,
            "case {case:?}: the close must state the digest the registry computed, got {:?}",
            closed.header(CONTENT_DIGEST_HEADER)
        );

        // LEG 3: the manifest, which is what makes the image pullable.
        let manifest = manifest_document(&blob_digest, blob.len());
        let manifest_digest = layer_digest(manifest.as_bytes());
        let put = client
            .send(
                "PUT",
                &format!("/v2/{repository}/manifests/{TAG}"),
                Some(DOCKER_V2_MANIFEST),
                manifest.as_bytes(),
            )
            .await;
        assert_eq!(
            put.status, 201,
            "case {case:?}: the manifest push at the published {proxy_endpoint:?} must create \
             the image, got HTTP {} with {:?}",
            put.status, put.body
        );
        assert_eq!(
            put.header(CONTENT_DIGEST_HEADER),
            manifest_digest,
            "case {case:?}: the manifest push must state the digest of the document it was \
             sent, got {:?}",
            put.header(CONTENT_DIGEST_HEADER)
        );

        // THE ROUND TRIP: what the push landed is pullable at the very base it was pushed at,
        // and the control plane's own reader reports it as an image of that repository.
        let pulled = client
            .send(
                "GET",
                &format!("/v2/{repository}/manifests/{TAG}"),
                None,
                &[],
            )
            .await;
        assert_eq!(
            (pulled.status, pulled.body.as_str()),
            (200, manifest.as_str()),
            "case {case:?}: a pull at the published {proxy_endpoint:?} must serve the pushed \
             manifest, got HTTP {} with {:?}",
            pulled.status,
            pulled.body
        );
        let described = ok_addressed_to(
            &router,
            &case,
            arrival.reached,
            arrival.region,
            "DescribeImages",
            &json!({"repositoryName": repository}),
        )
        .await;
        let details = at(&described, "/imageDetails/0");
        assert_eq!(
            details["imageDigest"].as_str(),
            Some(manifest_digest.as_str()),
            "case {case:?}: the control plane must report the image the push at \
             {proxy_endpoint:?} landed, got {described}"
        );
        assert_eq!(
            details["imageTags"],
            json!([TAG]),
            "case {case:?}: the reported image must carry the tag it was pushed under, got \
             {described}"
        );
    }
}

#[tokio::test]
async fn a_push_at_the_published_base_is_refused_without_the_credential_it_published() {
    // What makes the statuses above a served push rather than a blanket acceptance: the only
    // thing the published base accepts a session from is the credential this registry minted
    // for the caller, so a token nothing recorded opens none.
    let arrival = &ARRIVALS[0];
    let (router, engine) = emulator_served_at_with_engine(arrival.served_base);
    let case = format!("{}, unminted credential", arrival.case);
    let repository = "push-refused-without-a-credential";
    ok_addressed_to(
        &router,
        &case,
        arrival.reached,
        arrival.region,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let issued = ok_addressed_to(
        &router,
        &case,
        arrival.reached,
        arrival.region,
        "GetAuthorizationToken",
        &json!({}),
    )
    .await;
    let proxy_endpoint = at(&issued, "/authorizationData/0/proxyEndpoint")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a proxyEndpoint in {issued}"))
        .to_string();
    let base = assert_login_registry_url(&case, &proxy_endpoint);
    let unminted = ::aws_smithy_types::base64::encode("AWS:nothing-this-registry-ever-minted");

    let refused = Client {
        engine: &engine,
        case: &case,
        base: &base,
        credential: &unminted,
    }
    .send("POST", &format!("/v2/{repository}/blobs/uploads/"), None, &[])
    .await;
    assert_ne!(
        refused.status, 202,
        "case {case:?}: a session must not be opened for a credential this registry never \
         minted, got HTTP {} with {:?}",
        refused.status, refused.body
    );
    assert!(
        (400..500).contains(&refused.status),
        "case {case:?}: expected the registry's own refusal of the credential, got HTTP {} \
         with {:?}",
        refused.status,
        refused.body
    );
}
