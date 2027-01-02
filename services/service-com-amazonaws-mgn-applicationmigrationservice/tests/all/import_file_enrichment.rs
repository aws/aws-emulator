// SPDX-License-Identifier: CC0-1.0

//! The mgn IMPORT FILE ENRICHMENT flow, end to end over HTTP: `StartImportFileEnrichment` and
//! `ListImportFileEnrichments`, over a network import file staged in the emulator's own Amazon
//! S3, with Amazon EC2 mounted beside them.
//!
//! RULE under test. An enrichment READS one comma-separated network import file out of Amazon
//! S3 and WRITES the enriched copy of it back into the target object the request names: per
//! server row, the enriched file carries the server, the private address the row asks for, the
//! subnet of the ACCOUNT that address falls inside — Amazon EC2's answer, since subnets are
//! EC2's resources — and, for an address no subnet covers, the remark that says so and points
//! at the subnet-sizing rules. The job the call answers (HTTP 201) settles from `STARTED` to
//! `SUCCEEDED` (or `FAILED` when no enriched file was stored at all) and reports the target it
//! wrote and the checksum of what it stored. `clientToken` is modelled `@idempotencyToken`, so
//! a repeat carrying the
//! same arguments answers the FIRST job and starts nothing, while a repeat carrying different
//! arguments is refused `ConflictException`.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the object store and Amazon EC2
//! are MOUNTED beside this service on one engine — what the assembled emulator does — so the
//! enriched file is grounded in the object Amazon S3 served and in the subnets Amazon EC2
//! reported rather than in anything this suite seeded.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request signs for.
const REGION: &str = "us-west-2";

/// The bucket the import files are staged in and the enriched files are written to.
const BUCKET: &str = "migration-network-files";

/// The key the source network import file is staged under.
const SOURCE_KEY: &str = "network/servers.csv";

/// The key the enriched file is written to.
const TARGET_KEY: &str = "network/static.csv";

/// The account every bucket of this emulator belongs to, which a request names as the owner
/// of the objects it points the enrichment at.
const ACCOUNT: &str = "000000000000";

/// How long a settlement may take before these cases give up: generously more than the span
/// the emulator settles a job after, so a loaded host still passes.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a job's status.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The `ImportFileEnrichmentStatus` values of a job that has not settled yet, from the model's
/// own list (`PENDING`, `STARTED`, `FAILED`, `SUCCEEDED`, `SUCCEEDED_WITH_WARNINGS`).
const RUNNING_STATUSES: &[&str] = &["PENDING", "STARTED"];

/// The modelled URI of each operation this suite drives
/// (`smithy_query(query="operation",operation="StartImportFileEnrichment,ListImportFileEnrichments")`).
const START_PATH: &str = "/network-migration/StartImportFileEnrichment";
const LIST_PATH: &str = "/network-migration/ListImportFileEnrichments";

/// The header row the enriched file carries, as the service writes it.
const ENRICHED_HEADER: &str = "\"mgn:server:user-provided-id\",\
     \"mgn:launch:nic:0:private-ip:0\",\"launch:nic:0:remarks\",\
     \"mgn:launch:nic:0:subnet-id\"";

/// The heading the network import template publishes for the private address of a server's
/// first launch network interface: the per-address spelling, indexed by the interface AND by
/// the address.
const SOURCE_PRIVATE_IP_HEADING: &str = "mgn:launch:nic:0:private-ip:0";

/// The header row of a network import file naming a server and that address.
const SOURCE_HEADER: &str = "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip:0";

/// One emulator with this service, the object store and Amazon EC2 on ONE shared engine — the
/// services an import file enrichment reaches.
struct Enrichment {
    router: MultiServiceRouter,
}

impl Enrichment {
    /// An emulator whose object store holds [`BUCKET`].
    async fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        let emulator = Self { router };
        let configuration = format!(
            "<CreateBucketConfiguration><LocationConstraint>{REGION}</LocationConstraint>\
             </CreateBucketConfiguration>"
        );
        let (status, _, _) = emulator
            .s3("PUT", &format!("/{BUCKET}"), &[], configuration.as_bytes())
            .await;
        assert_eq!(status, 200, "setup: CreateBucket expected 200, got {status}");
        emulator
    }

    /// `POST /<path>` against this service, answering the status and the parsed body.
    ///
    /// The path is the operation's own modelled URI
    /// (`smithy_query(query="operation",operation="StartImportFileEnrichment")`:
    /// `/network-migration/StartImportFileEnrichment`), so these calls go through the same
    /// route a client's do.
    async fn call(&self, path: &str, body: &Value) -> (u16, Value) {
        let host = format!("mgn.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLEEXAMPLE/20260101/{REGION}/mgn/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or_else(|error| {
                panic!("{path} answered a body that is not JSON: {error}")
            })
        };
        (status, parsed)
    }

    /// One request to the object store's own front door, path-style: the status, the response
    /// headers and the bytes it served.
    async fn s3(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> (u16, Vec<(String, String)>, String) {
        let host = format!("s3.{REGION}.amazonaws.com");
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLEEXAMPLE/20260101/{REGION}/s3/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            );
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed S3 request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let reported: Vec<(String, String)> = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_ascii_lowercase(),
                    String::from_utf8_lossy(value.as_bytes()).to_string(),
                )
            })
            .collect();
        let served = response.into_body();
        (
            status,
            reported,
            String::from_utf8_lossy(&served).to_string(),
        )
    }

    /// `PutObject` of a network import file, through the object store's own front door.
    async fn stage(&self, key: &str, file: &str) {
        let (status, _, body) = self
            .s3("PUT", &format!("/{BUCKET}/{key}"), &[], file.as_bytes())
            .await;
        assert_eq!(
            status, 200,
            "staging s3://{BUCKET}/{key}: expected PutObject 200, got {status} with {body}"
        );
    }

    /// `GetObject` of `key`, asking for the stored checksum: the status, the headers and the
    /// bytes.
    async fn object(&self, key: &str) -> (u16, Vec<(String, String)>, String) {
        self.s3(
            "GET",
            &format!("/{BUCKET}/{key}"),
            &[("x-amz-checksum-mode", "ENABLED")],
            &[],
        )
        .await
    }

    /// One request to Amazon EC2's own front door, as a query-protocol form post.
    async fn ec2(&self, action: &str) -> String {
        let host = format!("ec2.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", host)
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIAEXAMPLEEXAMPLE/20260101/{REGION}/ec2/\
                     aws4_request, SignedHeaders=host, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(action.to_string()))
            .expect("a well-formed EC2 request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let served = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(status, 200, "EC2 {action}: expected 200, got {status} with {served}");
        served
    }

    /// `StartImportFileEnrichment` over the object at `source_key`, with `extra` merged into
    /// the request.
    async fn start(&self, source_key: &str, extra: Value) -> (u16, Value) {
        let mut body = json!({
            "s3BucketSource": {
                "s3Bucket": BUCKET,
                "s3BucketOwner": ACCOUNT,
                "s3Key": source_key,
            },
            "s3BucketTarget": {
                "s3Bucket": BUCKET,
                "s3BucketOwner": ACCOUNT,
                "s3Key": TARGET_KEY,
            },
            "ipAssignmentStrategy": "STATIC",
        });
        if let Some(members) = extra.as_object() {
            for (name, value) in members {
                body[name] = value.clone();
            }
        }
        self.call(START_PATH, &body).await
    }

    /// `StartImportFileEnrichment`, asserting the modelled success status and answering the
    /// `jobID`.
    async fn started(&self, case: &str, source_key: &str, extra: Value) -> String {
        let (status, body) = self.start(source_key, extra).await;
        assert_eq!(
            status, 201,
            "case {case:?}: StartImportFileEnrichment expected 201, got {status} with {body:?}"
        );
        body["jobID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the answer carries no jobID: {body:?}"))
            .to_string()
    }

    /// The job `job_id` names, as `ListImportFileEnrichments` reports it right now.
    async fn job(&self, job_id: &str) -> Value {
        let (status, body) = self
            .call(
                LIST_PATH,
                &json!({"filters": {"jobIDs": [job_id]}}),
            )
            .await;
        assert_eq!(
            status, 200,
            "ListImportFileEnrichments expected 200, got {status} with {body:?}"
        );
        let items = body["items"]
            .as_array()
            .unwrap_or_else(|| panic!("ListImportFileEnrichments answered no items: {body:?}"));
        assert_eq!(
            items.len(),
            1,
            "filtered to {job_id}, the listing must report exactly that job, got {items:?}"
        );
        items[0].clone()
    }

    /// The job `job_id` names once it has SETTLED: looked at again until its status is no
    /// longer a running one, or a generous deadline passes.
    async fn settled(&self, case: &str, job_id: &str) -> Value {
        let deadline = Instant::now() + SETTLE_DEADLINE;
        loop {
            let job = self.job(job_id).await;
            let status = job["status"].as_str().unwrap_or_default().to_string();
            if !RUNNING_STATUSES.contains(&status.as_str()) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the job never settled, last seen {job:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// The account's own default subnets, read from Amazon EC2 rather than invented: the
    /// `subnetId` and the `cidrBlock` of each, in the order EC2 reported them.
    async fn default_subnets(&self) -> Vec<(String, String)> {
        let answer = self
            .ec2("Action=DescribeSubnets&Version=2016-11-15&Filter.1.Name=default-for-az\
                  &Filter.1.Value.1=true")
            .await;
        let ids = elements(&answer, "subnetId");
        let blocks = elements(&answer, "cidrBlock");
        assert!(
            !ids.is_empty() && ids.len() == blocks.len(),
            "setup: the account must have default subnets EC2 reports a block for, got \
             {ids:?} and {blocks:?}"
        );
        ids.into_iter().zip(blocks).collect()
    }
}

/// The text of every `<name>…</name>` element of an XML answer, in document order.
fn elements(xml: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        found.push(after[..end].to_string());
        rest = &after[end + close.len()..];
    }
    found
}

/// One address inside `cidr`: its network address with the last octet moved to 7, which every
/// block of at most 24 bits covers.
fn address_inside(cidr: &str) -> String {
    let (network, prefix) = cidr.split_once('/').expect("EC2 reports a block as an address and a prefix length");
    let prefix: u32 = prefix.parse().expect("the prefix length is a number");
    assert!(
        prefix <= 24,
        "the account's default blocks are wider than one octet, got /{prefix}"
    );
    let mut octets: Vec<String> = network.split('.').map(str::to_string).collect();
    assert_eq!(octets.len(), 4, "a dotted-quad address, got {network:?}");
    octets[3] = "7".to_string();
    octets.join(".")
}

/// The value of `header` in a response, or `None`.
fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(reported, _)| reported == name)
        .map(|(_, value)| value.as_str())
}

/// RULE: the enriched file carries one row per server row of the import file, each naming the
/// subnet of the account whose block covers the private address that row asks for — and, for
/// an address no subnet of the account covers, the remark that says so, naming that address,
/// with no subnet.
///
/// The rows span what the placement generalises over: an address inside a subnet the account
/// really has (read back from Amazon EC2), addresses in two ranges it has none in, and a row
/// that asks for no address at all.
#[tokio::test]
async fn every_server_row_carries_the_subnet_that_covers_its_private_address() {
    let emulator = Enrichment::new().await;
    let subnets = emulator.default_subnets().await;
    let (covering_subnet, covering_block) = subnets[0].clone();
    let covered = address_inside(&covering_block);

    // (the server, the address it asks for, the subnet expected beside it)
    let cases: Vec<(&str, String, String)> = vec![
        (
            "an address inside a subnet of the account",
            covered.clone(),
            covering_subnet.clone(),
        ),
        (
            "an address in a range the account has no subnet in",
            "10.0.1.23".to_string(),
            String::new(),
        ),
        (
            "an address in another such range",
            "192.168.4.9".to_string(),
            String::new(),
        ),
        ("a row asking for no address", String::new(), String::new()),
    ];
    let mut file = format!("{SOURCE_HEADER}\n");
    for (index, (_, address, _)) in cases.iter().enumerate() {
        file.push_str(&format!("server-{index},{address}\n"));
    }
    emulator.stage(SOURCE_KEY, &file).await;

    let job_id = emulator.started("the enrichment", SOURCE_KEY, json!({})).await;
    let job = emulator.settled("the enrichment", &job_id).await;
    assert_eq!(
        job["status"].as_str(),
        Some("SUCCEEDED"),
        "a job that stored its enriched file succeeded, whatever its rows report, got {job:?}"
    );

    let (status, headers, enriched) = emulator.object(TARGET_KEY).await;
    assert_eq!(
        status, 200,
        "GetObject of the enriched file expected 200, got {status} with {enriched:?}"
    );
    let mut lines = enriched.split_inclusive('\n');
    assert_eq!(
        lines.next().map(str::trim_end),
        Some(ENRICHED_HEADER),
        "the enriched file opens with the four-column header row, got {enriched:?}"
    );
    // The remarks column carries line breaks, so the file is read back as the quoted records
    // it is rather than split on lines.
    let rows = fields_of_rows(&enriched);
    assert_eq!(
        rows.len(),
        cases.len(),
        "one row per server row of the import file, got {rows:?}"
    );
    for (index, ((case, address, expected_subnet), row)) in cases.iter().zip(&rows).enumerate() {
        assert_eq!(
            row.len(),
            4,
            "case {case:?}: every row carries the four columns, got {row:?}"
        );
        assert_eq!(
            row[0],
            format!("server-{index}"),
            "case {case:?}: expected the server the row is about, got {row:?}"
        );
        assert_eq!(
            &row[1], address,
            "case {case:?}: expected the address the row asked for, got {row:?}"
        );
        assert_eq!(
            &row[3], expected_subnet,
            "case {case:?}: expected subnet {expected_subnet:?}, got {row:?}"
        );
        let expected_remark = if expected_subnet.is_empty() && !address.is_empty() {
            format!(
                "Unable to find a subnet that matches the private IP {address}.\n\
                 Check your subnet CIDR reservations.\n\
                 For more information, see https://docs.aws.amazon.com/vpc/latest/userguide/\
                 subnet-sizing.html#subnet-sizing-ipv4.\n"
            )
        } else {
            String::new()
        };
        assert_eq!(
            row[2], expected_remark,
            "case {case:?}: expected the remark {expected_remark:?}, got {row:?}"
        );
    }
    assert_eq!(
        header(&headers, "x-amz-checksum-type"),
        Some("FULL_OBJECT"),
        "the enriched file is stored under a whole-object checksum, got {headers:?}"
    );
    assert!(
        header(&headers, "x-amz-checksum-sha256").is_some_and(|value| !value.is_empty()),
        "the object store holds a SHA-256 checksum of the enriched file, got {headers:?}"
    );
    assert_eq!(
        header(&headers, "x-amz-server-side-encryption"),
        Some("AES256"),
        "the object is stored under the bucket's default encryption, got {headers:?}"
    );
    assert_eq!(
        header(&headers, "accept-ranges"),
        Some("bytes"),
        "the object is served as a byte range, got {headers:?}"
    );
    assert_eq!(
        header(&headers, "content-type"),
        Some("binary/octet-stream"),
        "the enriched file is stored as opaque bytes, got {headers:?}"
    );
    for name in ["etag", "last-modified"] {
        assert!(
            header(&headers, name).is_some_and(|value| !value.is_empty()),
            "the read reports {name}, got {headers:?}"
        );
    }
}

/// The fields of every row of `enriched` after its header row.
fn fields_of_rows(enriched: &str) -> Vec<Vec<String>> {
    let mut reader = ::csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(enriched.as_bytes());
    reader
        .records()
        .map(|record| {
            record
                .expect("every row of the enriched file is a record")
                .iter()
                .map(str::to_string)
                .collect()
        })
        .collect()
}

/// RULE: the enriched file names the private address of a server's first launch network
/// interface by the template's per-address heading (indexed by the interface AND by the
/// address), carries through to each row the address that row's source column named — with
/// the subnet-resolution finding for an address no subnet of the account covers — and
/// terminates every record with a line feed, the finding's own line breaks staying inside its
/// quoted field.
///
/// The rows span the spellings a source file names that column in — the template's own, the
/// same without the namespace label, upper case, and the address index left off — each with
/// an address of its own in a range the account has no subnet in.
#[tokio::test]
async fn the_enriched_file_names_the_per_address_column_and_ends_its_records_with_a_line_feed() {
    // (the case, the heading the source file names the address column with, the address)
    let cases: &[(&str, &str, &str)] = &[
        (
            "the template's own per-address spelling",
            SOURCE_PRIVATE_IP_HEADING,
            "192.0.2.30",
        ),
        (
            "without the namespace label",
            "launch:nic:0:private-ip:0",
            "198.51.100.40",
        ),
        (
            "upper case",
            "MGN:LAUNCH:NIC:0:PRIVATE-IP:0",
            "203.0.113.50",
        ),
        (
            "the address index left off, which names the interface's first address",
            "mgn:launch:nic:0:private-ip",
            "192.0.2.77",
        ),
    ];
    for (case, heading, address) in cases {
        let emulator = Enrichment::new().await;
        let server = format!("server-for-{address}");
        emulator
            .stage(
                SOURCE_KEY,
                &format!("mgn:server:user-provided-id,{heading}\n{server},{address}\n"),
            )
            .await;
        let job_id = emulator.started(case, SOURCE_KEY, json!({})).await;

        let (status, headers, served) = emulator.object(TARGET_KEY).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetObject of the enriched file expected 200, got {status} with \
             {served:?}"
        );
        // The whole file, byte for byte: the per-address header row, the row carrying the
        // address the source named and the finding for it, every record ended by a line feed.
        let expected = format!(
            "{ENRICHED_HEADER}\n\"{server}\",\"{address}\",\
             \"Unable to find a subnet that matches the private IP {address}.\n\
             Check your subnet CIDR reservations.\n\
             For more information, see https://docs.aws.amazon.com/vpc/latest/userguide/\
             subnet-sizing.html#subnet-sizing-ipv4.\n\",\"\"\n"
        );
        assert_eq!(
            served, expected,
            "case {case:?}: expected {expected:?}, got {served:?}"
        );
        assert!(
            !served.contains('\r'),
            "case {case:?}: records end with a line feed alone, got {served:?}"
        );

        // The checksum the store serves follows those bytes, so a client that hashes what it
        // downloaded compares two equal strings.
        let digest = {
            use ::sha2::Digest as _;
            ::aws_smithy_types::base64::encode(::sha2::Sha256::digest(served.as_bytes()).as_slice())
        };
        assert_eq!(
            header(&headers, "x-amz-checksum-sha256"),
            Some(digest.as_str()),
            "case {case:?}: expected the SHA-256 of the served bytes, got {headers:?}"
        );

        let settled = emulator.settled(case, &job_id).await;
        assert_eq!(
            settled["checksum"]["hash"].as_str(),
            Some(digest.as_str()),
            "case {case:?}: the job reports the hash of what it stored, got {settled:?}"
        );
        assert_eq!(
            settled["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: a job that stored its enriched file succeeded, got {settled:?}"
        );
    }
}

/// RULE: the job reports the target it wrote the enriched file to and the checksum of the
/// bytes the object store took, and it is running until the clock owes its settlement.
#[tokio::test]
async fn the_job_reports_the_object_it_wrote_and_what_it_hashed() {
    let emulator = Enrichment::new().await;
    emulator
        .stage(
            SOURCE_KEY,
            &format!("{SOURCE_HEADER}\nweb-1,10.0.1.23\n"),
        )
        .await;
    let job_id = emulator.started("one server", SOURCE_KEY, json!({})).await;
    assert_eq!(
        job_id.len(),
        36,
        "the jobID is a uuid-shaped id, got {job_id:?}"
    );

    let running = emulator.job(&job_id).await;
    assert_eq!(
        running["status"].as_str(),
        Some("STARTED"),
        "a job read straight after it started is still running, got {running:?}"
    );
    assert!(
        running["endedAt"].is_null() && running["checksum"].is_null(),
        "a running job has not ended and reports no checksum, got {running:?}"
    );
    assert_eq!(
        running["s3BucketTarget"]["s3Key"].as_str(),
        Some(TARGET_KEY),
        "the job echoes the target it was pointed at, got {running:?}"
    );

    // The enriched file is written as the job starts, so it is readable before the job has
    // settled.
    let (status, _, enriched) = emulator.object(TARGET_KEY).await;
    assert_eq!(
        status, 200,
        "the enriched file exists from the moment the job started, got {status}"
    );

    let settled = emulator.settled("one server", &job_id).await;
    assert_eq!(
        settled["checksum"]["encryptionAlgorithm"].as_str(),
        Some("SHA256"),
        "the checksum names the algorithm the model declares, got {settled:?}"
    );
    let hash = settled["checksum"]["hash"].as_str().unwrap_or_default();
    assert_eq!(
        hash,
        {
            use ::sha2::Digest as _;
            ::aws_smithy_types::base64::encode(
                ::sha2::Sha256::digest(enriched.as_bytes()).as_slice(),
            )
        },
        "the hash is the base64 of the whole SHA-256 digest of the bytes the store took, so a \
         client that hashes what it downloaded compares two equal strings, got {settled:?}"
    );
    assert_eq!(
        settled["statusDetails"].as_str(),
        Some("[]"),
        "a terminal job reports its findings serialized, and a job that wrote its enriched file \
         found nothing about itself, so it reports the empty list, got {settled:?}"
    );
    assert!(
        enriched.contains("web-1"),
        "the enriched file carries the server it was written for, got {enriched:?}"
    );
}

/// RULE: `clientToken` is an idempotency token — a repeat carrying the same arguments answers
/// the job the first call started and writes nothing further, and a repeat carrying different
/// arguments is refused `ConflictException`.
#[tokio::test]
async fn a_repeat_under_one_token_is_about_the_job_it_started() {
    let emulator = Enrichment::new().await;
    emulator
        .stage(
            SOURCE_KEY,
            &format!("{SOURCE_HEADER}\nweb-1,10.0.1.23\n"),
        )
        .await;
    let token = json!({"clientToken": "0a0b0c0d-0e0f-4a4b-8c8d-9e9f0a0b0c0d"});
    let first = emulator.started("the first call", SOURCE_KEY, token.clone()).await;
    let repeated = emulator.started("the same arguments", SOURCE_KEY, token.clone()).await;
    assert_eq!(
        repeated, first,
        "case \"the same arguments\": expected the first job, got {repeated}"
    );

    let mut other = token.as_object().expect("an object").clone();
    other.insert("ipAssignmentStrategy".to_string(), json!("DYNAMIC"));
    let (status, body) = emulator.start(SOURCE_KEY, Value::Object(other)).await;
    assert_eq!(
        status, 409,
        "case \"different arguments under one token\": expected 409, got {status} with {body:?}"
    );
}

/// RULE: a job that stored no enriched file settles `FAILED`, saying which object it could not
/// read, and the target it was pointed at holds nothing — a failure reports no artifact.
#[tokio::test]
async fn a_source_the_store_does_not_hold_stores_no_enriched_file() {
    let emulator = Enrichment::new().await;
    let job_id = emulator
        .started("a source nothing holds", "network/absent.csv", json!({}))
        .await;
    let settled = emulator.settled("a source nothing holds", &job_id).await;
    assert_eq!(
        settled["status"].as_str(),
        Some("FAILED"),
        "a job that stored nothing settles FAILED, got {settled:?}"
    );
    let findings: Vec<String> = settled["statusDetails"]
        .as_str()
        .and_then(|details| serde_json::from_str(details).ok())
        .unwrap_or_else(|| {
            panic!("the job reports its findings as a serialized list, got {settled:?}")
        });
    assert!(
        findings.len() == 1 && findings[0].contains("network/absent.csv"),
        "the one finding says which object it could not read, got {findings:?}"
    );
    assert!(
        settled["checksum"].is_null(),
        "a job that stored nothing hashes nothing, got {settled:?}"
    );
    let (status, _, served) = emulator.object(TARGET_KEY).await;
    assert_eq!(
        status, 404,
        "no enriched file was stored, so the target holds nothing, got {status} with {served:?}"
    );
}

/// RULE: a request naming an account other than the one it is signed for as the owner of a
/// bucket it points the enrichment at is refused `AccessDeniedException` (403), with nothing
/// read, nothing written and no job recorded — for either of the two configurations.
#[tokio::test]
async fn a_bucket_owned_by_another_account_is_refused_before_anything_is_read() {
    let emulator = Enrichment::new().await;
    emulator
        .stage(
            SOURCE_KEY,
            &format!("{SOURCE_HEADER}\nweb-1,10.0.1.23\n"),
        )
        .await;
    // (the case, the member the foreign owner is named in, the account it names)
    let cases: &[(&str, &str, &str)] = &[
        ("the source bucket's owner", "s3BucketSource", "123456789012"),
        ("the target bucket's owner", "s3BucketTarget", "210987654321"),
    ];
    for (case, member, owner) in cases {
        let (status, body) = emulator
            .start(
                SOURCE_KEY,
                json!({*member: {"s3Bucket": BUCKET, "s3BucketOwner": owner, "s3Key": SOURCE_KEY}}),
            )
            .await;
        assert_eq!(
            status, 403,
            "case {case:?}: expected 403, got {status} with {body:?}"
        );
        assert!(
            body["message"].as_str().is_some_and(|message| message.contains(owner)),
            "case {case:?}: the refusal names the account the request named, got {body:?}"
        );
        let (served, _, _) = emulator.object(TARGET_KEY).await;
        assert_eq!(
            served, 404,
            "case {case:?}: a refused request writes nothing, got {served}"
        );
        let (listed, items) = emulator
            .call(LIST_PATH, &json!({}))
            .await;
        assert_eq!(listed, 200, "ListImportFileEnrichments expected 200, got {items:?}");
        assert_eq!(
            items["items"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a refused request records no job, got {items:?}"
        );
    }
}

/// RULE: what the enriched file PINS in a row's private-address column follows the
/// `IpAssignmentStrategy` the job was started under — the address the row asked for while the
/// job assigns fixed addresses, and the import template's reset token while it allows dynamic
/// allocation — and the job reports, as `checksum.hash`, the whole base64 SHA-256 of whichever
/// bytes the object store took, the same value that store serves for them.
///
/// The rows span what the rule generalises over: an address inside a subnet the account really
/// has, an address in a range it has no subnet in, and a row that asks for no address at all;
/// each strategy writes its own object, so the two files are compared side by side.
#[tokio::test]
async fn the_address_column_and_the_hash_follow_the_assignment_strategy() {
    let emulator = Enrichment::new().await;
    let subnets = emulator.default_subnets().await;
    let (covering_subnet, covering_block) = subnets[0].clone();
    let covered = address_inside(&covering_block);

    // (the server, the address its row asks for, the subnet expected beside it)
    let rows: Vec<(String, String, String)> = vec![
        (
            "app-01".to_string(),
            covered.clone(),
            covering_subnet.clone(),
        ),
        ("app-02".to_string(), "192.0.2.30".to_string(), String::new()),
        ("app-03".to_string(), String::new(), String::new()),
    ];
    let mut file = format!("{SOURCE_HEADER}\n");
    for (server, address, _) in &rows {
        file.push_str(&format!("{server},{address}\n"));
    }
    emulator.stage(SOURCE_KEY, &file).await;

    // (the case, the strategy the job is started with, the object it writes)
    let cases: &[(&str, &str, &str)] = &[
        ("fixed addresses", "STATIC", "network/static.csv"),
        ("dynamic allocation", "DYNAMIC", "network/dynamic.csv"),
    ];
    for (case, strategy, target_key) in cases {
        let job_id = emulator
            .started(
                case,
                SOURCE_KEY,
                json!({
                    "ipAssignmentStrategy": strategy,
                    "s3BucketTarget": {
                        "s3Bucket": BUCKET,
                        "s3BucketOwner": ACCOUNT,
                        "s3Key": target_key,
                    },
                }),
            )
            .await;
        let (status, headers, enriched) = emulator.object(target_key).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetObject of the enriched file expected 200, got {status} with \
             {enriched:?}"
        );
        let written = fields_of_rows(&enriched);
        assert_eq!(
            written.len(),
            rows.len(),
            "case {case:?}: one row per server row of the import file, got {written:?}"
        );
        for ((server, address, expected_subnet), row) in rows.iter().zip(&written) {
            let expected_address = if address.is_empty() {
                // A row that asked for no address has none to pin and none to clear.
                String::new()
            } else if *strategy == "DYNAMIC" {
                "[RESET_VALUE]".to_string()
            } else {
                address.clone()
            };
            assert_eq!(
                &row[1], &expected_address,
                "case {case:?}: for {server} expected {expected_address:?} in the address \
                 column, got {row:?}"
            );
            // The placement and the finding are resolved from the address the row ASKED for,
            // whichever address the file goes on to pin.
            assert_eq!(
                &row[3], expected_subnet,
                "case {case:?}: for {server} expected subnet {expected_subnet:?}, got {row:?}"
            );
            let expects_remark = expected_subnet.is_empty() && !address.is_empty();
            assert_eq!(
                row[2].contains(address.as_str()) && !row[2].is_empty(),
                expects_remark,
                "case {case:?}: for {server} expected the finding to name {address:?} exactly \
                 when no subnet covers it, got {row:?}"
            );
        }

        let digest = {
            use ::sha2::Digest as _;
            ::aws_smithy_types::base64::encode(::sha2::Sha256::digest(enriched.as_bytes()).as_slice())
        };
        assert_eq!(
            header(&headers, "x-amz-checksum-sha256"),
            Some(digest.as_str()),
            "case {case:?}: the store serves the digest of the bytes it took, got {headers:?}"
        );
        let settled = emulator.settled(case, &job_id).await;
        assert_eq!(
            settled["checksum"]["hash"].as_str(),
            Some(digest.as_str()),
            "case {case:?}: the job reports the whole digest of the object it wrote, which is \
             the value the store serves for it, got {settled:?}"
        );
        assert_eq!(
            settled["statusDetails"].as_str(),
            Some("[]"),
            "case {case:?}: a terminal job that found nothing about itself reports the \
             serialized empty list, got {settled:?}"
        );
    }
}

/// RULE: a file whose header names no column of the network import template is no import file,
/// so the job stores nothing and says what is wrong with the file's shape.
#[tokio::test]
async fn a_file_that_is_no_import_file_stores_no_enriched_file() {
    let emulator = Enrichment::new().await;
    emulator
        .stage(SOURCE_KEY, "hostname,address\nweb-1,10.0.1.23\n")
        .await;
    let job_id = emulator.started("no known column", SOURCE_KEY, json!({})).await;
    let settled = emulator.settled("no known column", &job_id).await;
    assert_eq!(
        settled["status"].as_str(),
        Some("FAILED"),
        "a file that is no import file is enriched into nothing, got {settled:?}"
    );
    let (status, _, served) = emulator.object(TARGET_KEY).await;
    assert_eq!(
        status, 404,
        "no enriched file was stored, got {status} with {served:?}"
    );
}
