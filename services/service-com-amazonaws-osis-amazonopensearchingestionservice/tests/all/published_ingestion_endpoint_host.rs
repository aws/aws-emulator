// SPDX-License-Identifier: CC0-1.0

//! Cover for the FORM of the ingestion endpoint a pipeline publishes, and for the pipeline that
//! endpoint resolves back to.
//!
//! The rule, one level above the recorded case (a client reading `IngestEndpointUrls` back and
//! posting records to it):
//!
//! > `Pipeline$IngestEndpointUrls` carries ONE ingestion endpoint, and it is the ADDRESS this
//! > emulator serves that pipeline's ingestion endpoint at — the `host:port` of the socket opened
//! > for the pipeline, with no scheme and no path — because a client READS that value and opens a
//! > connection to it. The PORT is what tells one pipeline's endpoint from another's. The NAME
//! > this service's own form gives the pipeline — its name and a minted id label, then the Region
//! > the pipeline lives in, then this service's own label, then the zone the endpoint is served in
//! > — is kept BESIDE that address and served at it, so a client carrying either value reaches the
//! > very pipeline that published it and no other.
//!
//! The rows differ along what the rule generalises over: the pipeline's own name (the shortest a
//! `PipelineName` may be, the longest, and a hyphenated one), the Region the call is signed for,
//! and the endpoint the call reached this emulator at (a loopback address, a loopback name, and a
//! host of AWS's own that no listener of this process answers).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// This service's own label in an ingestion-endpoint host — its signing name, read from the
/// service crate rather than spelled again here.
const SERVICE_LABEL: &str =
    service_com_amazonaws_osis_amazonopensearchingestionservice::state::ARN_SERVICE;

/// The path the one `http` source of every configuration below declares. A second pipeline of
/// the same emulator declares [`OTHER_SOURCE_PATH`] instead, so which pipeline a published value
/// resolves to is visible in the answer.
const SOURCE_PATH: &str = "/alpha";

/// The source path the other pipeline of the same emulator declares.
const OTHER_SOURCE_PATH: &str = "/beta";

/// What one call answered: its status and the bytes of its body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn summary(&self) -> String {
        format!("HTTP {} {}", self.status, self.text())
    }
}

/// This emulator with only OpenSearch Ingestion mounted: these cases are about the value the
/// control plane publishes and the pipeline a request carrying it reaches, neither of which asks
/// anything of another service.
struct Osis {
    router: MultiServiceRouter,
    /// The one engine the service is mounted on, read for the records kept BESIDE the published
    /// value — the socket opened for a pipeline and the name this service's own form gives it.
    engine: Arc<engine::InMemoryEngine>,
}

impl Osis {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_osis_amazonopensearchingestionservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router, engine }
    }

    /// The `host:port` of the SOCKET this emulator opened for `pipeline`, read off the
    /// pipeline's own record — the address it publishes.
    fn socket_authority(&self, pipeline: &str) -> Option<String> {
        let state = service_com_amazonaws_osis_amazonopensearchingestionservice::state::service_state(
            &*self.engine,
        )?;
        let store = state.lock();
        store
            .ingest_sockets
            .get(pipeline)
            .map(|socket| socket.authority().to_string())
    }

    /// The NAME this service's own form keeps beside that address, read off the same record.
    fn named_host(&self, pipeline: &str) -> Option<String> {
        let state = service_com_amazonaws_osis_amazonopensearchingestionservice::state::service_state(
            &*self.engine,
        )?;
        let store = state.lock();
        store
            .pipelines
            .get(pipeline)
            .map(|held| held.ingest_endpoint_host.clone())
    }

    /// One request, addressed at `host` and signed for `region` — the credential scope is how a
    /// handler learns the Region its ARNs and its endpoint host name.
    async fn send(
        &self,
        method: &str,
        region: &str,
        host: &str,
        path: &str,
        body: Vec<u8>,
    ) -> Answer {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header(http::header::HOST, host)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{region}/osis/aws4_request, \
                     SignedHeaders=host, Signature=abc"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(body))
            .expect("the request is well formed");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: response.into_body().to_vec(),
        }
    }

    /// Create a pipeline whose one `http` source declares `source_path`, and answer the call.
    async fn create(
        &self,
        region: &str,
        host: &str,
        name: &str,
        source_path: &str,
    ) -> Answer {
        let body = format!(
            "version: \"2\"\northe-pipeline:\n  source:\n    http:\n      path: \
             \"{source_path}\"\n  sink:\n    - s3:\n        bucket: \"sink-bucket\"\n"
        );
        self.send(
            "POST",
            region,
            host,
            "/2022-01-01/osis/createPipeline",
            serde_json::to_vec(&json!({
                "PipelineName": name,
                "MinUnits": 1,
                "MaxUnits": 1,
                "PipelineConfigurationBody": body,
            }))
            .expect("the request body serializes"),
        )
        .await
    }

    /// Read a pipeline back.
    async fn get(&self, region: &str, host: &str, name: &str) -> Answer {
        self.send(
            "GET",
            region,
            host,
            &format!("/2022-01-01/osis/getPipeline/{name}"),
            Vec::new(),
        )
        .await
    }
}

/// The one `IngestEndpointUrls` entry a reporter answered.
fn published(case: &str, reporter: &str, answer: &Answer) -> String {
    let urls = answer.json()["Pipeline"]["IngestEndpointUrls"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: {reporter} must answer IngestEndpointUrls, got {}",
                answer.summary()
            )
        });
    assert_eq!(
        urls.len(),
        1,
        "case {case:?}: {reporter} must publish exactly one ingestion endpoint, got {urls:?}"
    );
    urls[0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {reporter} published {:?}", urls[0]))
        .to_string()
}

/// The port an authority carries, which is the port the endpoint is dialled on.
fn port_of(case: &str, published: &str) -> u16 {
    published
        .rsplit_once(':')
        .and_then(|(_host, port)| port.parse().ok())
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the published endpoint must carry the port it is dialled on, got \
                 {published:?}"
            )
        })
}

/// RULE: a pipeline publishes the ADDRESS this emulator serves its ingestion endpoint at — the
/// `host:port` of the socket opened for it, which a client opens a connection to — and the NAME
/// this service's own form gives the pipeline (`<pipeline-name>-<id>`, the Region, this service's
/// label, then the zone the endpoint is served in) is kept beside it. Every reporter of that
/// pipeline answers the one value.
#[tokio::test]
async fn a_published_ingestion_endpoint_is_an_address_this_emulator_answers_the_pipeline_at() {
    /// One case: the pipeline's name, the Region the call is signed for, and the endpoint it
    /// reached this emulator at.
    struct Row {
        case: &'static str,
        name: &'static str,
        region: &'static str,
        host: &'static str,
    }
    let rows: &[Row] = &[
        Row {
            case: "the recorded case: a client on this emulator's loopback endpoint",
            name: "sim-ingestion",
            region: "us-west-2",
            host: "127.0.0.1:9297",
        },
        Row {
            // `PipelineName` is `@length(3, 28)` (smithy_query: shape PipelineName).
            case: "the shortest name a pipeline may carry",
            name: "abc",
            region: "eu-west-2",
            host: "localhost:9297",
        },
        Row {
            case: "the longest name a pipeline may carry",
            name: "a-pipeline-with-28-chars-abc",
            region: "ap-southeast-2",
            host: "127.0.0.1:9297",
        },
        Row {
            case: "a caller that resolves AWS's own hosts",
            name: "orders-ingest",
            region: "us-east-1",
            host: "osis.us-east-1.amazonaws.com",
        },
    ];
    for row in rows {
        let Row {
            case,
            name,
            region,
            host,
        } = row;
        let osis = Osis::new();
        let created = osis.create(region, host, name, SOURCE_PATH).await;
        assert_eq!(
            created.status,
            200,
            "case {case:?}: CreatePipeline must answer 200, got {}",
            created.summary()
        );
        let entry = published(case, "CreatePipeline", &created);
        // An ADDRESS and nothing else: a client appends its own source path to the entry and
        // dials it, so a scheme or a path in the entry composes no address at all.
        assert!(
            !entry.contains("://") && !entry.contains('/'),
            "case {case:?}: expected a bare ingestion-endpoint address, got {entry:?}"
        );
        // It is the address of the socket this emulator opened for THIS pipeline: the interface
        // the core bound, carrying the port it assigned.
        let socket = osis
            .socket_authority(name)
            .unwrap_or_else(|| panic!("case {case:?}: the create must open a socket for {name}"));
        assert_eq!(
            entry, socket,
            "case {case:?}: expected the address this emulator answers {name} at, got {entry:?}"
        );
        assert!(
            ::service_common::data_plane_addressing::authority_names_a_bound_socket(&entry),
            "case {case:?}: expected an address of this machine, got {entry:?}"
        );
        // Never an endpoint of AWS's own, which resolves to genuine AWS infrastructure.
        assert!(
            !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&entry),
            "case {case:?}: a host AWS serves is never published, got {entry:?}"
        );
        // The port it carries is one this emulator really answers on: a client opens a
        // connection to it on the interface the core binds.
        let port = port_of(case, &entry);
        assert!(
            ::tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .is_ok(),
            "case {case:?}: the published port {port} must accept a connection, got {entry:?}"
        );

        // And the NAME kept beside it names the pipeline, the Region it lives in and this
        // service — what a client reads off an ingestion endpoint — over a zone that resolves to
        // the interface this emulator's listeners are bound on and never one AWS serves.
        let named = osis
            .named_host(name)
            .unwrap_or_else(|| panic!("case {case:?}: the create must name {name}'s endpoint"));
        let labels: Vec<&str> = named.split('.').collect();
        assert!(
            labels.len() > 3,
            "case {case:?}: expected the pipeline, Region and service labels over a zone, got \
             {named:?}"
        );
        // The pipeline's own name leads, followed by the id this service minted for the
        // endpoint, in the alphabet AWS writes that id in.
        let minted = labels[0]
            .strip_prefix(&format!("{name}-"))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the pipeline's name to lead, got {named:?}")
            });
        assert!(
            !minted.is_empty()
                && minted
                    .chars()
                    .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
            "case {case:?}: expected a minted id label after the pipeline's name, got {named:?}"
        );
        assert_eq!(
            labels[1], *region,
            "case {case:?}: expected the pipeline's Region as the second label, got {named:?}"
        );
        assert_eq!(
            labels[2], SERVICE_LABEL,
            "case {case:?}: expected this service's own label as the third, got {named:?}"
        );
        assert!(
            ::service_common::data_plane_addressing::names_the_loopback_interface(&named),
            "case {case:?}: expected a name in the zone this emulator is reached in, got {named:?}"
        );
        assert!(
            !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&named),
            "case {case:?}: a zone AWS serves is never announced, got {named:?}"
        );
        // Every reporter of the pipeline answers the one value the create resolved, so a client
        // that reads the endpoint back twice is handed the same address.
        let fetched = osis.get(region, host, name).await;
        assert_eq!(
            fetched.status,
            200,
            "case {case:?}: GetPipeline must answer 200, got {}",
            fetched.summary()
        );
        assert_eq!(
            published(case, "GetPipeline", &fetched),
            entry,
            "case {case:?}: GetPipeline must report the published endpoint, got {}",
            fetched.summary()
        );
    }
}

/// RULE: a request carrying a published ingestion endpoint reaches the very pipeline that
/// published it — the PORT is what names the pipeline on the address it publishes, and the
/// pipeline-named host kept beside that address reaches it too — and an ingestion-endpoint host
/// naming no pipeline this service holds is answered that nothing is served there.
#[tokio::test]
async fn a_published_ingestion_endpoint_resolves_to_the_pipeline_that_published_it() {
    const REGION: &str = "eu-west-2";
    const REACHED: &str = "127.0.0.1:9297";
    let osis = Osis::new();
    // Two pipelines of ONE emulator, each declaring a source path of its own, so which pipeline
    // a request carrying a published endpoint reached is visible in the answer.
    let alpha = osis.create(REGION, REACHED, "alpha-ingest", SOURCE_PATH).await;
    let beta = osis
        .create(REGION, REACHED, "beta-ingest", OTHER_SOURCE_PATH)
        .await;
    for (case, answer) in [("alpha", &alpha), ("beta", &beta)] {
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: CreatePipeline must answer 200, got {}",
            answer.summary()
        );
    }
    let alpha_endpoint = published("alpha", "CreatePipeline", &alpha);
    let beta_endpoint = published("beta", "CreatePipeline", &beta);
    // No two pipelines of one emulator are handed one endpoint: each answers on a socket, and a
    // port, of its own.
    assert_ne!(
        alpha_endpoint, beta_endpoint,
        "case \"two pipelines of one emulator\": expected two endpoints, got \
         {alpha_endpoint:?} twice"
    );
    assert_ne!(
        port_of("two pipelines of one emulator", &alpha_endpoint),
        port_of("two pipelines of one emulator", &beta_endpoint),
        "case \"two pipelines of one emulator\": each pipeline is answered on a port of its own"
    );

    // One case: the endpoint a request carried, the source path it posted to, and what the
    // plane answers — which says which pipeline the endpoint resolved to.
    //
    // The body is deliberately not a batch of records: the plane resolves the pipeline, then the
    // source path, before it reads the body, so a 400 about the body says BOTH resolved and a
    // 404 says which of the two did not.
    struct Posted {
        case: &'static str,
        endpoint: String,
        path: &'static str,
        status: u16,
        reason: &'static str,
    }
    let posts: &[Posted] = &[
        Posted {
            case: "the endpoint alpha published, at alpha's own source path",
            endpoint: alpha_endpoint.clone(),
            path: SOURCE_PATH,
            status: 400,
            reason: "The request body must be a JSON array of records.",
        },
        Posted {
            case: "the endpoint beta published, at beta's own source path",
            endpoint: beta_endpoint.clone(),
            path: OTHER_SOURCE_PATH,
            status: 400,
            reason: "The request body must be a JSON array of records.",
        },
        Posted {
            case: "the endpoint beta published, at the path only alpha declares",
            endpoint: beta_endpoint.clone(),
            path: SOURCE_PATH,
            status: 404,
            reason: "The pipeline's configuration declares no http source at this path.",
        },
        Posted {
            case: "the endpoint alpha published, at the path only beta declares",
            endpoint: alpha_endpoint.clone(),
            path: OTHER_SOURCE_PATH,
            status: 404,
            reason: "The pipeline's configuration declares no http source at this path.",
        },
        Posted {
            case: "the pipeline-named host kept beside the address alpha published",
            endpoint: format!(
                "{}:{}",
                osis.named_host("alpha-ingest")
                    .expect("the create names alpha's endpoint"),
                port_of("alpha", &alpha_endpoint)
            ),
            path: SOURCE_PATH,
            status: 400,
            reason: "The request body must be a JSON array of records.",
        },
        Posted {
            case: "an ingestion-endpoint host naming no pipeline this service holds",
            endpoint: format!(
                "absent-ingest-0a1b2c3d4e.{REGION}.{SERVICE_LABEL}.localhost:{}",
                port_of("alpha", &alpha_endpoint)
            ),
            path: SOURCE_PATH,
            status: 404,
            reason: "No pipeline is served at this address.",
        },
    ];
    for Posted {
        case,
        endpoint,
        path,
        status,
        reason,
    } in posts
    {
        let answer = osis
            .send("POST", REGION, endpoint, path, b"not-a-batch".to_vec())
            .await;
        assert_eq!(
            answer.status, *status,
            "case {case:?}: expected HTTP {status} from {endpoint}{path}, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.text(),
            *reason,
            "case {case:?}: expected {reason:?}, got {}",
            answer.summary()
        );
    }
}
