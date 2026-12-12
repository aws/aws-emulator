// SPDX-License-Identifier: CC0-1.0

//! The `ActionTypeSettings` TEXT the action-type catalog the service publishes reports,
//! over the wire the service actually speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListActionTypes`).
//!
//! The rule under test: a listing of the action types the service publishes serves each
//! `ActionTypeSettings` member with the two substitution points every reader needs and no
//! reader can work out already RESOLVED for the Region the listing is read for — the
//! console a deep link opens in, resolved to the AWS console base of that Region's
//! partition, and the Region that console is read in — and the per-action substitution
//! points left as they stand: `{Config:<property>}`, which only the reader of one action's
//! configuration can fill in (`CreateCustomActionTypeInput$configurationProperties`
//! documents that reference), `{RevisionId}` and `{ExternalExecutionId}`, which only a run
//! of the action names. A member whose provider publishes an absolute page of its own keeps
//! that page, host and all.
//!
//! So a client reading the catalog can follow a published link once it has filled in its own
//! action's values, and `ActionState$entityUrl` — the same template read at the other end —
//! resolves to the same console page.
//!
//! The rows span what the rule generalises over: the category, the owner, how many
//! `settings` members the provider publishes and which, whether the member names a console
//! at all, whether it names the Region in a query or in a fragment, how many per-action
//! references it carries and which (`{Config:*}`, `{RevisionId}`,
//! `{ExternalExecutionId}`) — and every row is read in five Regions across the three
//! partitions that have consoles of their own. Every assertion goes through the router.

use serde_json::{json, Value};

use service_com_amazonaws_codepipeline_codepipeline_20150709::state::{
    BUILT_IN_ACTION_TYPES, CATALOG_CONSOLE_PLACEHOLDER, CATALOG_REGION_PLACEHOLDER,
};

use crate::pipeline_lifecycle::{build_stage, source_stage, Emulator, ROLE_ARN};
use crate::reported_action_links::console_base;

/// The Regions the catalog is read for below: two of the commercial partition, one more of
/// it with a longer label, and one of each partition administered through a console host of
/// its own.
const READ_FOR: [&str; 5] = [
    "us-east-1",
    "us-west-2",
    "ap-southeast-2",
    "cn-north-1",
    "us-gov-west-1",
];

/// The per-action substitution points a published member keeps, whatever Region it is read
/// for: the reference to the action's own configuration, the revision an action consumed and
/// the external system's run of it.
///
/// Source: `ActionTypeSettings`'s members and
/// `CreateCustomActionTypeInput$configurationProperties`, which documents `{Config:name}`
/// (`smithy_query query="shape" shape="ActionTypeSettings"`).
const PER_ACTION_POINTS: [&str; 3] = ["{Config:", "{RevisionId}", "{ExternalExecutionId}"];

/// An `ActionTypeId` as a row writes it.
type Id = (&'static str, &'static str, &'static str, &'static str);

/// Every action type the listing reports for `body`, read signed for `region`.
async fn listed(emulator: &Emulator, region: &str, body: &Value) -> Vec<Value> {
    let answer = emulator
        .ok_addressed(region, None, "ListActionTypes", body)
        .await;
    assert_eq!(
        answer.get("nextToken"),
        None,
        "the published catalog fits one page, got {answer}"
    );
    answer["actionTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("actionTypes is a list, got {answer}"))
        .clone()
}

/// The one entry the listing reports for `id`, read signed for `region`.
async fn entry(emulator: &Emulator, region: &str, body: &Value, id: Id) -> Value {
    let all = listed(emulator, region, body).await;
    let found: Vec<&Value> = all
        .iter()
        .filter(|entry| {
            entry["id"]["category"] == json!(id.0)
                && entry["id"]["owner"] == json!(id.1)
                && entry["id"]["provider"] == json!(id.2)
                && entry["id"]["version"] == json!(id.3)
        })
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {id:?}: the catalog reports this action type exactly once, got {all:?}"
    );
    found[0].clone()
}

/// One row of [`published_templates`]: a published action type and the whole `settings`
/// structure the catalog must report for it, with `{console}` standing for the console base
/// of the Region the catalog is read for and `{region}` for that Region.
struct Row {
    case: &'static str,
    id: Id,
    settings: Value,
}

/// The `settings` of a SET of published action types, as the catalog must report them.
///
/// Source: the catalog table in `state::built_in_catalog`, which records for each entry
/// where its text comes from — the entries whose detail the service's own catalog is
/// observed to publish carry that text verbatim.
fn published_templates() -> Vec<Row> {
    vec![
        Row {
            case: "a console page named by no configuration value, with the Region in a \
                   query and an empty fragment",
            id: ("Source", "AWS", "S3", "1"),
            settings: json!({"entityUrlTemplate": "{console}/s3/home?region={region}#"}),
        },
        Row {
            case: "two different console pages, each naming one configuration value, one \
                   of them inside a fragment",
            id: ("Invoke", "AWS", "Lambda", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "{console}/lambda/home?region={region}#/functions/{Config:FunctionName}",
                "executionUrlTemplate":
                    "{console}/cloudwatch/home?region={region}\
                     #logStream:group=%252Faws%252Flambda%252F{Config:FunctionName}",
            }),
        },
        Row {
            case: "one console page published as both the resource page and the run page",
            id: ("Deploy", "AWS", "Lambda", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "{console}/lambda/home?region={region}#/functions/{Config:FunctionName}",
                "executionUrlTemplate":
                    "{console}/lambda/home?region={region}#/functions/{Config:FunctionName}",
            }),
        },
        Row {
            case: "a console page naming two configuration values in its path",
            id: ("Deploy", "AWS", "CodeDeploy", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "{console}/codesuite/codedeploy/applications/{Config:ApplicationName}\
                     /deployment-groups/{Config:DeploymentGroupName}?region={region}",
            }),
        },
        Row {
            case: "a partner's own pages, which name no console and no Region, one of them \
                   naming the external system's run, and its sign-up page",
            id: ("Test", "ThirdParty", "GhostInspector", "1"),
            settings: json!({
                "entityUrlTemplate": "https://app.ghostinspector.com/tests/{Config:TestId}",
                "executionUrlTemplate":
                    "https://app.ghostinspector.com/results/{ExternalExecutionId}",
                "thirdPartyConfigurationUrl": "https://app.ghostinspector.com/code-pipeline",
            }),
        },
        Row {
            case: "a partner source integration, whose revision page names the revision \
                   the action consumed and which publishes no sign-up page",
            id: ("Source", "ThirdParty", "GitHub", "1"),
            settings: json!({
                "entityUrlTemplate":
                    "https://github.com/{Config:Owner}/{Config:Repo}/tree/{Config:Branch}",
                "revisionUrlTemplate":
                    "https://github.com/{Config:Owner}/{Config:Repo}/commit/{RevisionId}",
            }),
        },
        Row {
            case: "an action type whose provider publishes no page at all",
            id: ("Approval", "AWS", "Manual", "1"),
            settings: json!({}),
        },
    ]
}

/// `settings` with the row's `{console}` and `{region}` markers filled in for a read served
/// for `region`, written out here rather than read off the implementation.
fn served_for(settings: &Value, region: &str) -> Value {
    let filled: serde_json::Map<String, Value> = settings
        .as_object()
        .unwrap_or_else(|| panic!("a row's settings are a structure, got {settings}"))
        .iter()
        .map(|(member, url)| {
            let url = url
                .as_str()
                .unwrap_or_else(|| panic!("a row's {member} is a string, got {settings}"));
            (
                member.clone(),
                json!(url
                    .replace("{console}", &console_base(region))
                    .replace("{region}", region)),
            )
        })
        .collect();
    Value::Object(filled)
}

/// RULE: each published action type reports exactly the `settings` members its provider
/// publishes, each with the console and the Region resolved for the Region the catalog is
/// read for and every per-action reference still in the text.
#[tokio::test]
async fn each_published_action_type_reports_its_pages_resolved_for_the_region_read_for() {
    let emulator = Emulator::new();
    for region in READ_FOR {
        for Row { case, id, settings } in published_templates() {
            let expected = served_for(&settings, region);
            let reported = entry(&emulator, region, &json!({}), id).await;
            assert_eq!(
                reported["settings"], expected,
                "case {case:?} ({id:?}) read for {region}: expected {expected}, got {}",
                reported["settings"]
            );
        }
    }
}

/// RULE, read as the invariant over the WHOLE published catalog it exists for, so an entry
/// added later cannot break it: every reported member is an absolute `https` URL — the
/// Region's own console base for an entry that deep-links into a console, the provider's own
/// host otherwise — neither substitution point the read resolves is left in the text, and
/// every per-action reference the catalog holds for that member still is.
#[tokio::test]
async fn no_published_member_leaves_the_console_or_the_region_unresolved() {
    let emulator = Emulator::new();
    for region in READ_FOR {
        let page = listed(&emulator, region, &json!({})).await;
        assert_eq!(
            page.len(),
            BUILT_IN_ACTION_TYPES.len(),
            "the listing reports every published action type, got {page:?}"
        );

        let base = console_base(region);
        let mut consoles = 0_usize;
        let mut kept = 0_usize;
        for reported in &page {
            let id = &reported["id"];
            let case = format!(
                "{}/{}/{}/{} read for {region}",
                id["category"], id["owner"], id["provider"], id["version"]
            );
            // What the catalog HOLDS for this entry, which is what the reported text must be
            // the resolution of.
            let held = BUILT_IN_ACTION_TYPES
                .iter()
                .find(|entry| {
                    [entry.category, entry.owner, entry.provider, entry.version]
                        .map(|member| json!(member))
                        == ["category", "owner", "provider", "version"]
                            .map(|member| id[member].clone())
                })
                .unwrap_or_else(|| panic!("case {case}: the listing reports a published entry"));
            let stored = |member: &str| match member {
                "entityUrlTemplate" => held.entity_url_template,
                "executionUrlTemplate" => held.execution_url_template,
                "revisionUrlTemplate" => held.revision_url_template,
                _ => held.third_party_configuration_url,
            };

            let settings = reported["settings"]
                .as_object()
                .unwrap_or_else(|| panic!("case {case}: settings are a structure, got {reported}"));
            for (member, url) in settings {
                let url = url
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case}: {member} is a string, got {reported}"));
                for placeholder in [CATALOG_CONSOLE_PLACEHOLDER, CATALOG_REGION_PLACEHOLDER] {
                    assert!(
                        !url.contains(placeholder),
                        "case {case}: {member} resolves {placeholder} for the Region it is \
                         read for, got {url}"
                    );
                }
                assert!(
                    url.starts_with("https://"),
                    "case {case}: {member} is an absolute https page, got {url}"
                );
                let text = stored(member)
                    .unwrap_or_else(|| panic!("case {case}: the catalog holds {member}"));
                if text.starts_with(CATALOG_CONSOLE_PLACEHOLDER) {
                    consoles += 1;
                    assert!(
                        url.starts_with(&base) && url.contains(region),
                        "case {case}: {member} opens on the console of this Region's \
                         partition ({base}) and names the Region, got {url}"
                    );
                }
                for point in PER_ACTION_POINTS {
                    assert_eq!(
                        url.contains(point),
                        text.contains(point),
                        "case {case}: {member} keeps {point} exactly as the catalog holds \
                         it ({text}), got {url}"
                    );
                }
                if text.contains("{Config:") || text.contains("{RevisionId}") {
                    kept += 1;
                }
            }
        }
        assert!(
            consoles > 0 && kept > 0,
            "the catalog publishes console deep links and per-action references, so both \
             branches above are exercised, got {page:?}"
        );
    }
}

/// RULE in the other direction: the two points the read resolves are facts about the READ,
/// so one entry read for two Regions reports two different console pages — while a partner's
/// own page, which names neither, is the same text for every reader.
#[tokio::test]
async fn a_console_page_follows_the_region_read_for_and_a_partners_page_does_not() {
    let emulator = Emulator::new();
    let console: Id = ("Source", "AWS", "S3", "1");
    let partner: Id = ("Source", "ThirdParty", "GitHub", "1");

    let mut pages: Vec<String> = Vec::new();
    let mut partner_pages: Vec<String> = Vec::new();
    for region in READ_FOR {
        let link = |settings: &Value| -> String {
            settings["entityUrlTemplate"]
                .as_str()
                .unwrap_or_else(|| panic!("case {region}: this entry publishes a deep link"))
                .to_string()
        };
        pages.push(link(&entry(&emulator, region, &json!({}), console).await["settings"]));
        partner_pages.push(link(&entry(&emulator, region, &json!({}), partner).await["settings"]));
    }
    for (index, region) in READ_FOR.iter().enumerate() {
        assert!(
            pages[index].starts_with(&console_base(region)) && pages[index].contains(*region),
            "case {region}: the console page is this Region's own, got {}",
            pages[index]
        );
        assert_eq!(
            partner_pages[index], partner_pages[0],
            "case {region}: a partner's own page names no console and no Region, so it is \
             the same text for every reader, got {}",
            partner_pages[index]
        );
    }
    let mut distinct = pages.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        READ_FOR.len(),
        "each Region's console page is its own, got {pages:?}"
    );
}

/// RULE over the reader's OWN view: `regionFilter` narrows which action types a page
/// reports, not which console a published page names — the Region the catalog is served for
/// is the one the read was signed for.
#[tokio::test]
async fn a_region_filter_does_not_choose_the_console_a_published_page_names() {
    let emulator = Emulator::new();
    let signed_in = "eu-central-1";
    // The filters differ in whether they name the caller's own Region, another Region of the
    // same partition, and a Region of a partition with its own console host.
    for filter in [signed_in, "us-west-2", "cn-north-1"] {
        let reported = entry(
            &emulator,
            signed_in,
            &json!({"regionFilter": filter}),
            ("Source", "AWS", "S3", "1"),
        )
        .await;
        let expected = json!({
            "entityUrlTemplate":
                format!("{}/s3/home?region={signed_in}#", console_base(signed_in)),
        });
        assert_eq!(
            reported["settings"], expected,
            "case {filter:?}: expected the page of the Region the read was served for \
             ({expected}), got {}",
            reported["settings"]
        );
    }
}

/// One row of [`an_action_states_link_resolves_the_page_the_catalog_publishes`].
struct LinkRow {
    case: &'static str,
    /// The endpoint the reading request addressed, which the console page the link names is
    /// reported on.
    host: &'static str,
    /// The Region every call of the row is signed for.
    region: &'static str,
    id: Id,
    /// The action's own configuration — what the published page's references resolve to.
    configuration: Value,
}

/// The declaration the row's action is read out of, and the stage the state reports it
/// under: a source action is the pipeline's own source stage, and any other action acts on
/// what a source stage before it fetched.
fn declaration_of(row: &LinkRow, name: &str) -> (Value, usize) {
    let mut action = json!({
        "name": "Subject",
        "actionTypeId": {
            "category": row.id.0,
            "owner": row.id.1,
            "provider": row.id.2,
            "version": row.id.3,
        },
        "configuration": row.configuration.clone(),
    });
    let (stages, stage_index) = if row.id.0 == "Source" {
        action["outputArtifacts"] = json!([{"name": "SourceOut"}]);
        (
            vec![
                json!({"name": "Source", "actions": [action]}),
                build_stage("Build", 1),
            ],
            0,
        )
    } else {
        (
            vec![
                source_stage("Source"),
                json!({"name": "Subject", "actions": [action]}),
            ],
            1,
        )
    };
    (
        json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "artifactStore": {"type": "S3", "location": "my-bucket"},
            "stages": stages,
        }),
        stage_index,
    )
}

/// RULE at the other end of the same text: the link an action's state reports is the page the
/// catalog publishes for its action type with the per-action references resolved and the
/// console base replaced by the endpoint the read is answered on — the Region is already the
/// one the read is served for, so the two ends carry one text.
///
/// The page is read back out of `ListActionTypes` rather than written out here, so what is
/// asserted is that one text is published and the other resolved from it.
#[tokio::test]
async fn an_action_states_link_resolves_the_page_the_catalog_publishes() {
    // The rows differ in the action type (an invoke, a deploy, and a partner source action
    // whose page names no console), the endpoint the read arrives at and the Region it is
    // signed for.
    let rows = [
        LinkRow {
            case: "an invoke action read on the data port",
            host: "127.0.0.1:37915",
            region: "us-west-2",
            id: ("Invoke", "AWS", "Lambda", "1"),
            configuration: json!({"FunctionName": "transform"}),
        },
        LinkRow {
            case: "a deploy action read through a loopback name",
            host: "localhost:9297",
            region: "eu-central-1",
            id: ("Deploy", "AWS", "Lambda", "1"),
            configuration: json!({"FunctionName": "release", "FunctionAlias": "live"}),
        },
        LinkRow {
            case: "a partner source action, whose page names the partner's own host",
            host: "[::1]:9297",
            region: "us-east-2",
            id: ("Source", "ThirdParty", "GitHub", "1"),
            configuration: json!({
                "Owner": "an-org",
                "Repo": "etl",
                "Branch": "release",
                "OAuthToken": "token",
            }),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("resolved-{index}");
        let (declaration, stage_index) = declaration_of(row, &pipeline);
        emulator
            .ok_addressed(
                row.region,
                Some(row.host),
                "CreatePipeline",
                &json!({"pipeline": declaration}),
            )
            .await;

        let published = entry(&emulator, row.region, &json!({}), row.id).await;
        let page = published["settings"]["entityUrlTemplate"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: this action type publishes a deep link, got {published}",
                    row.case
                )
            })
            .to_string();

        // The link the published page resolves to for this action: the console base the
        // listing publishes it on becomes the endpoint this read arrives at, and only the
        // action's own configuration is left to fill in.
        let announced = crate::reported_action_links::announced_link_base(None, Some(row.host));
        let mut expected = page.replace(
            &crate::reported_action_links::console_base(row.region),
            &announced,
        );
        for (property, value) in row.configuration.as_object().into_iter().flatten() {
            let value = value.as_str().unwrap_or_default();
            expected = expected.replace(&format!("{{Config:{property}}}"), value);
        }
        assert!(
            !expected.contains('{') && !expected.contains('}'),
            "case {:?}: the published page's remaining references are the action's own, \
             got {expected:?}",
            row.case
        );
        assert!(
            !page.starts_with(&crate::reported_action_links::console_base(row.region))
                || expected.starts_with(&announced),
            "case {:?}: a page named on the console is reported on the endpoint the read \
             arrived at, got {expected:?}",
            row.case
        );

        let state = emulator
            .ok_addressed(
                row.region,
                Some(row.host),
                "GetPipelineState",
                &json!({"name": pipeline}),
            )
            .await;
        let reported = state["stageStates"][stage_index]["actionStates"][0]
            .get("entityUrl")
            .and_then(Value::as_str);
        assert_eq!(
            reported,
            Some(expected.as_str()),
            "case {:?}: expected the published page resolved for this action \
             ({expected:?}), got {reported:?} in {state}",
            row.case
        );
    }
}
