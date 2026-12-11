// SPDX-License-Identifier: CC0-1.0

//! Which registry the container image of a CloudFormation-deployed Amazon ECS task definition
//! names once the stack has deployed.
//!
//! The rule under test: **the image a stack declares for a container reaches Amazon ECS as the
//! value its declaration resolves to and is read back exactly that way; the only authority a
//! deployment writes into such a value is the one the owning service published for a repository
//! the same declaration REFERS to, and that authority is an address this emulator ANSWERS that
//! registry at — the registry's own name by the labels AWS documents (the owning account's
//! 12-digit id, the two fixed labels `dkr` and `ecr`, the registry's Region, and then at least
//! one further label of the zone it is served in), or the loopback socket the owning service
//! opened for it.** `Repository$repositoryUri` is "The URI for the repository. You can use this
//! URI for container image `push` and `pull` operations", so the published value is an ADDRESS a
//! client dials: where Amazon ECR serves a registry on a socket of its own, what it publishes is
//! that socket's `host:port` — a DNS-shaped name in a zone no resolver outside this process
//! answers would publish no address at all — and WHICH registry holds the image is reported
//! beside the address by the members modelled for it (`Repository$registryId`, and
//! `Repository$repositoryArn`, which names the Region), read back here off the registry's own
//! `DescribeRepositories` beside the address the deployment wrote into the image. What a
//! deployment may never write is an authority of neither form: a host this emulator answers
//! nothing for leaves a revision whose image cannot be pulled, and a value the declaration stated
//! for a registry of its own that came back rewritten is a revision registered with an image
//! nobody asked for.
//!
//! `ContainerDefinition$image` is "The image used to start a container... Images in Amazon ECR
//! repositories can be specified by either using the full `registry/repository:tag` or
//! `registry/repository@digest`... Images in official repositories on Docker Hub use a single
//! name... Images in other repositories on Docker Hub are qualified with an organization
//! name... Images in other online repositories are qualified further by a domain name"
//! (`smithy_query(query="doc", shape="ContainerDefinition", member="image")`) — the catalogue of
//! reference forms the rows below are drawn from — and the registry authority an Amazon ECR
//! image carries is the registry URL format `AuthorizationData$proxyEndpoint` documents
//! (`aws_account_id.dkr.ecr.region.amazonaws.com`), written over the zone and port of the socket
//! this emulator serves that registry at, or that socket's own `host:port` where the owning
//! service publishes the address it answers the registry on.
//!
//! Three crates have to agree for one of these templates to deploy — CloudFormation resolves
//! the declaration and registers the revision, Amazon ECR publishes the address of the
//! repository the stack created, Amazon ECS stores and reports what the registration carried —
//! so the suite lives here; the router, the deploy-and-poll and the wire call are the sibling
//! [`super::cloudformation_registry_backed_task_definition`]'s, which reads the re-pointing
//! half of this rule, and the Region (and so the partition) the rule is read over is varied by
//! [`super::stack_task_definition_image_names_its_ecr_registry`].
//!
//! "REFERS to" is the deployment's own reference relation — the `Ref`, the `Fn::GetAtt` and the
//! `Fn::Sub` variable a declaration reads the resource through, and the `DependsOn` that only
//! waits for it — which is also the relation the deployment is ordered by. A declaration that
//! names the repository in NONE of those ways reads nothing of it, so every value it carries is
//! its own however it is spelled: that is the last row, which writes the registry host AWS
//! publishes for this account, this Region and that repository's name out of the pseudo
//! parameters and gets it back exactly as written.
//!
//! The rows differ along what the rule generalises over: the registry the declared reference
//! names (the repository of this stack, another account's registry, the public gallery, Docker
//! Hub through a name carrying no registry at all), how the declaration composes it (the
//! repository's own `RepositoryUri` attribute, the registry host spelled out of the pseudo
//! parameters and a `Ref` to the repository, a literal), what selects the image inside the
//! repository (a tag, a digest), and whether the declaration refers to the repository resource
//! at all.

use serde_json::json;

use super::cloudformation_registry_backed_task_definition::{
    aws_registry_uri, build_router, deploy, ecr, ecs,
};
use super::query_wire::outputs_of;

/// The account every identity of this emulator is minted for, which is the account whose
/// registry a repository of this stack belongs to — the `Repository$registryId` Amazon ECR
/// reports beside the address, and the account the repository's ARN names.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The Region every request of this suite is signed for — the harness above signs them — and so
/// the Region of every stack, repository and registry below.
const REGION: &str = "us-east-1";

/// The two fixed labels an Amazon ECR registry authority carries between the owning account's
/// id and the registry's Region, as the registry URL format `AuthorizationData$proxyEndpoint`
/// documents (`https://aws_account_id.dkr.ecr.region.amazonaws.com`). Spelled out here rather
/// than imported, so an authority that drops or reorders them fails these rows.
const REGISTRY_LABELS: [&str; 2] = ["dkr", "ecr"];

/// What the revision's image must be once the stack has deployed.
enum Expected {
    /// The image addresses the registry holding the repository THIS stack declared: its
    /// authority is the one Amazon ECR published for that repository — which the stack's own
    /// `RepositoryUri` output carries — and its path is that repository's name followed by the
    /// selector the declaration asked for.
    ItsStacksRegistry {
        /// The repository name the template states, which is the path of the published URI.
        repository: &'static str,
        /// What selects the image inside the repository: a `:tag` or an `@sha256:` digest.
        selector: &'static str,
    },
    /// The image names a registry the declaration states for itself, so it is stored and
    /// reported exactly as the declaration resolved it. `{account}` and `{region}` stand for
    /// the pseudo parameters a template writes such a value out of.
    AsDeclared(&'static str),
}

/// One deployment: the template, the family the revision belongs to, and what its image must be.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The family the declared revision belongs to, which is how it is read back.
    family: &'static str,
    expected: Expected,
}

const ROWS: &[Row] = &[
    Row {
        case: "an image spelled on the registry host AWS publishes, over the pseudo parameters \
               and a Ref to the repository the stack declares, selected by a tag",
        stack: "xsvc-pull-check",
        template: r#"{
          "Resources": {
            "Repository": {
              "Type": "AWS::ECR::Repository",
              "Properties": {
                "RepositoryName": "xsvc-pull-check",
                "RepositoryPolicyText": {
                  "Version": "2012-10-17",
                  "Statement": [{
                    "Sid": "OnlyThisAccountPulls",
                    "Effect": "Deny",
                    "Principal": "*",
                    "Action": ["ecr:BatchGetImage", "ecr:GetDownloadUrlForLayer"],
                    "Condition": {
                      "StringNotEquals": {
                        "aws:PrincipalAccount": { "Ref": "AWS::AccountId" }
                      }
                    }
                  }]
                }
              }
            },
            "TaskDefinition": {
              "Type": "AWS::ECS::TaskDefinition",
              "DependsOn": "Repository",
              "Properties": {
                "Family": "xsvc-pull-check",
                "NetworkMode": "bridge",
                "ContainerDefinitions": [{
                  "Name": "app",
                  "Memory": 128,
                  "Image": {
                    "Fn::Sub": "${AWS::AccountId}.dkr.ecr.${AWS::Region}.amazonaws.com/${Repository}:latest"
                  }
                }]
              }
            }
          },
          "Outputs": {
            "RepositoryUri": { "Value": { "Fn::GetAtt": ["Repository", "RepositoryUri"] } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } }
          }
        }"#,
        family: "xsvc-pull-check",
        expected: Expected::ItsStacksRegistry {
            repository: "xsvc-pull-check",
            selector: ":latest",
        },
    },
    Row {
        case: "the same registry host over the pseudo parameters and the repository's name \
               written out, reached only through DependsOn, with the image pinned by a digest",
        stack: "xsvc-pinned-digest",
        // The declaration names the repository through `DependsOn` alone, which is inside the
        // deployment's reference relation, and the repository's own name carries a path
        // segment.
        template: r#"{
          "Resources": {
            "Repository": {
              "Type": "AWS::ECR::Repository",
              "Properties": { "RepositoryName": "xsvc/pinned-digest" }
            },
            "TaskDefinition": {
              "Type": "AWS::ECS::TaskDefinition",
              "DependsOn": "Repository",
              "Properties": {
                "Family": "xsvc-pinned-digest",
                "NetworkMode": "bridge",
                "ContainerDefinitions": [{
                  "Name": "app",
                  "Memory": 128,
                  "Image": {
                    "Fn::Sub": "${AWS::AccountId}.dkr.ecr.${AWS::Region}.amazonaws.com/xsvc/pinned-digest@sha256:cbbf2f9a99b47fc460d422812b6a5adff7dfee951d8fa2e4a98caa0382cfbdbf"
                  }
                }]
              }
            }
          },
          "Outputs": {
            "RepositoryUri": { "Value": { "Fn::GetAtt": ["Repository", "RepositoryUri"] } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } }
          }
        }"#,
        family: "xsvc-pinned-digest",
        expected: Expected::ItsStacksRegistry {
            repository: "xsvc/pinned-digest",
            selector: "@sha256:cbbf2f9a99b47fc460d422812b6a5adff7dfee951d8fa2e4a98caa0382cfbdbf",
        },
    },
    Row {
        case: "an image composed from the repository's own published address through Fn::Sub, \
               in YAML",
        stack: "xsvc-published-address",
        template: concat!(
            "Resources:\n",
            "  Repository:\n",
            "    Type: AWS::ECR::Repository\n",
            "    Properties:\n",
            "      RepositoryName: xsvc-published-address\n",
            "  TaskDefinition:\n",
            "    Type: AWS::ECS::TaskDefinition\n",
            "    Properties:\n",
            "      Family: xsvc-published-address\n",
            "      NetworkMode: bridge\n",
            "      ContainerDefinitions:\n",
            "        - Name: app\n",
            "          Memory: 128\n",
            "          Image: !Sub \"${Repository.RepositoryUri}:2026-01\"\n",
            "Outputs:\n",
            "  RepositoryUri:\n",
            "    Value: !GetAtt Repository.RepositoryUri\n",
            "  TaskDefinitionArn:\n",
            "    Value: !Ref TaskDefinition\n",
        ),
        family: "xsvc-published-address",
        expected: Expected::ItsStacksRegistry {
            repository: "xsvc-published-address",
            selector: ":2026-01",
        },
    },
    Row {
        case: "an image on ANOTHER account's registry host, carrying the very repository name \
               the stack declares",
        stack: "xsvc-foreign-registry",
        // The declaration states the registry of an account this emulator mints nothing for,
        // so nothing of this stack's own repository is in the value.
        template: r#"{
          "Resources": {
            "Repository": {
              "Type": "AWS::ECR::Repository",
              "Properties": { "RepositoryName": "xsvc-foreign-registry" }
            },
            "TaskDefinition": {
              "Type": "AWS::ECS::TaskDefinition",
              "DependsOn": "Repository",
              "Properties": {
                "Family": "xsvc-foreign-registry",
                "NetworkMode": "bridge",
                "ContainerDefinitions": [{
                  "Name": "app",
                  "Memory": 128,
                  "Image": {
                    "Fn::Sub": "111122223333.dkr.ecr.${AWS::Region}.amazonaws.com/xsvc-foreign-registry:latest"
                  }
                }]
              }
            }
          },
          "Outputs": {
            "RepositoryUri": { "Value": { "Fn::GetAtt": ["Repository", "RepositoryUri"] } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } }
          }
        }"#,
        family: "xsvc-foreign-registry",
        expected: Expected::AsDeclared("111122223333.dkr.ecr.{region}.amazonaws.com/xsvc-foreign-registry:latest"),
    },
    Row {
        case: "an image of the public gallery, declared beside a repository the stack creates",
        stack: "xsvc-public-gallery",
        template: r#"{
          "Resources": {
            "Repository": {
              "Type": "AWS::ECR::Repository",
              "Properties": { "RepositoryName": "xsvc-public-gallery" }
            },
            "TaskDefinition": {
              "Type": "AWS::ECS::TaskDefinition",
              "DependsOn": "Repository",
              "Properties": {
                "Family": "xsvc-public-gallery",
                "NetworkMode": "bridge",
                "ContainerDefinitions": [{
                  "Name": "app",
                  "Memory": 128,
                  "Image": "public.ecr.aws/simparity/aws-cli:1"
                }]
              }
            }
          },
          "Outputs": {
            "RepositoryUri": { "Value": { "Fn::GetAtt": ["Repository", "RepositoryUri"] } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } }
          }
        }"#,
        family: "xsvc-public-gallery",
        expected: Expected::AsDeclared("public.ecr.aws/simparity/aws-cli:1"),
    },
    Row {
        case: "an image written with no registry at all, the single name an official Docker Hub \
               repository is addressed by",
        stack: "xsvc-docker-hub",
        template: r#"{
          "Resources": {
            "Repository": {
              "Type": "AWS::ECR::Repository",
              "Properties": { "RepositoryName": "xsvc-docker-hub" }
            },
            "TaskDefinition": {
              "Type": "AWS::ECS::TaskDefinition",
              "DependsOn": "Repository",
              "Properties": {
                "Family": "xsvc-docker-hub",
                "NetworkMode": "bridge",
                "ContainerDefinitions": [{
                  "Name": "app",
                  "Memory": 128,
                  "Image": "nginx:1.27"
                }]
              }
            }
          },
          "Outputs": {
            "RepositoryUri": { "Value": { "Fn::GetAtt": ["Repository", "RepositoryUri"] } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } }
          }
        }"#,
        family: "xsvc-docker-hub",
        expected: Expected::AsDeclared("nginx:1.27"),
    },
    Row {
        case: "an image spelled on the registry host AWS publishes for a repository of the \
               same stack, by a declaration that refers to that resource nowhere",
        stack: "xsvc-unreferenced",
        template: r#"{
          "Resources": {
            "Repository": {
              "Type": "AWS::ECR::Repository",
              "Properties": { "RepositoryName": "xsvc-unreferenced" }
            },
            "TaskDefinition": {
              "Type": "AWS::ECS::TaskDefinition",
              "Properties": {
                "Family": "xsvc-unreferenced",
                "NetworkMode": "bridge",
                "ContainerDefinitions": [{
                  "Name": "app",
                  "Memory": 128,
                  "Image": {
                    "Fn::Sub": "${AWS::AccountId}.dkr.ecr.${AWS::Region}.amazonaws.com/xsvc-unreferenced:latest"
                  }
                }]
              }
            }
          },
          "Outputs": {
            "RepositoryUri": { "Value": { "Fn::GetAtt": ["Repository", "RepositoryUri"] } },
            "TaskDefinitionArn": { "Value": { "Ref": "TaskDefinition" } }
          }
        }"#,
        family: "xsvc-unreferenced",
        expected: Expected::AsDeclared("{account}.dkr.ecr.{region}.amazonaws.com/xsvc-unreferenced:latest"),
    },
];

/// The authority and the path of a container image reference: a client splits the value at the
/// first `/`, dials what stands ahead of it as the registry and asks it for what the path names.
/// `None` is a reference carrying no `/` at all, which names no registry — the single name an
/// official Docker Hub repository is addressed by.
fn authority_and_path(image: &str) -> Option<(&str, &str)> {
    image.split_once('/')
}

/// Why `authority` does NOT name an Amazon ECR registry the way AWS publishes one, or `None`
/// when it does: the owning account's 12-digit id, the two fixed labels ([`REGISTRY_LABELS`]),
/// the registry's Region, and then at least one further non-empty label of the zone it is served
/// in.
///
/// This is what a client READS off an image to learn which account's and which Region's registry
/// holds it, so the labels are checked in order and the zone is only required to be there.
///
/// It is ONE of the two forms a published authority takes ([`not_an_address_of_its_registry`]):
/// where the owning service serves a registry on a socket of its own, what it publishes is that
/// socket's address instead, and which registry holds the image is reported beside it.
fn not_a_registry_authority(authority: &str, account: &str, region: &str) -> Option<String> {
    let labels: Vec<&str> = authority.split('.').collect();
    let [dkr, ecr] = REGISTRY_LABELS;
    let expected = [account, dkr, ecr, region];
    if labels.len() <= expected.len() {
        return Some(format!(
            "expected more than {} dot-separated labels, got {} in {authority:?}",
            expected.len(),
            labels.len()
        ));
    }
    if labels[..expected.len()] != expected {
        return Some(format!(
            "expected the leading labels {expected:?}, got {:?} in {authority:?}",
            &labels[..expected.len()]
        ));
    }
    if labels[expected.len()..].iter().any(|label| label.is_empty()) {
        return Some(format!(
            "expected every label of the zone to be non-empty, got {:?} in {authority:?}",
            &labels[expected.len()..]
        ));
    }
    None
}

/// Why `authority` is NOT an address this emulator answers the registry of `account` in `region`
/// at, or `None` when it is one: either the registry's own name in the layout AWS publishes
/// ([`not_a_registry_authority`]), or the `host:port` of a socket on the loopback interface the
/// core binds its listeners on ([`is_a_loopback_socket`]), which is what the owning service
/// publishes for a registry it serves on a socket of its own.
///
/// Both are addresses a container client can open a connection to here; neither is a host this
/// process answers nothing for. The complaint names both readings, so a failure says which forms
/// were looked for.
fn not_an_address_of_its_registry(
    authority: &str,
    account: &str,
    region: &str,
) -> Option<String> {
    if is_a_loopback_socket(authority) {
        return None;
    }
    not_a_registry_authority(authority, account, region).map(|complaint| {
        format!(
            "{complaint} — and it is no `host:port` of the loopback interface this emulator's \
             listeners are bound on either"
        )
    })
}

/// Whether `authority` is the `host:port` of a socket on the loopback interface: a port after the
/// last `:`, over the literal `localhost`, an IPv4 address of the `127.0.0.0/8` block or the IPv6
/// loopback — the interface the core binds every listener it vends on, and so the only address a
/// client out of this process reaches one at.
///
/// Source: RFC 6761 reserves `localhost` for the loopback interface, and `127.0.0.0/8` and `::1`
/// are the loopback addresses of the two address families.
fn is_a_loopback_socket(authority: &str) -> bool {
    let Some((host, port)) = authority.rsplit_once(':') else {
        return false;
    };
    if port.is_empty() || !port.bytes().all(|digit| digit.is_ascii_digit()) {
        return false;
    }
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host == "::1"
        || host
            .parse::<std::net::Ipv4Addr>()
            .is_ok_and(|address| address.is_loopback())
}

/// Every row's revision is read back with the image its declaration asked for: one derived from
/// the repository the stack declares names that repository at the authority Amazon ECR
/// published for it, and one the declaration states for a registry of its own stands exactly as
/// written.
#[tokio::test]
async fn a_deployed_revisions_image_names_the_registry_its_declaration_asked_for() {
    assert!(
        ACCOUNT.len() == 12 && ACCOUNT.chars().all(|digit| digit.is_ascii_digit()),
        "the account every registry id is read as must be 12 digits, got {ACCOUNT:?}"
    );
    let router = build_router();
    for row in ROWS {
        let described = deploy(&router, row.case, row.stack, row.template).await;
        let outputs = outputs_of(&described);
        let published_uri = outputs.get("RepositoryUri").cloned().unwrap_or_else(|| {
            panic!(
                "case {:?}: no RepositoryUri output with a value, got {outputs:?}",
                row.case
            )
        });
        let published_arn = outputs
            .get("TaskDefinitionArn")
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: no TaskDefinitionArn output with a value, got {outputs:?}",
                    row.case
                )
            });

        // What the image has to be, stated from the row's expectation: for one derived from the
        // repository of this stack, the authority its OWNING service published with the
        // declared selector after the repository's own path — never a host written here.
        let expected_image = match &row.expected {
            Expected::ItsStacksRegistry {
                repository,
                selector,
            } => {
                let (authority, path) = authority_and_path(&published_uri).unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected the published URI to carry a registry authority and \
                         the repository as its path, got {published_uri:?}",
                        row.case
                    )
                });
                assert_eq!(
                    path, *repository,
                    "case {:?}: expected the published URI to carry the declared repository as \
                     its whole path, got {published_uri:?}",
                    row.case
                );
                // An address a client can open a connection to as it stands: that is what the
                // value is for, so a published authority leading nowhere is no address at all.
                let complaint = not_an_address_of_its_registry(authority, ACCOUNT, REGION);
                assert!(
                    complaint.is_none(),
                    "case {:?}: the address published for {repository:?}: {}",
                    row.case,
                    complaint.unwrap_or_default()
                );
                // The address the owning service assigned has to differ from the registry host
                // AWS publishes — which is the stand-in a declaration reads until that create
                // has answered ([`aws_registry_uri`], the sibling's one spelling of it, and the
                // very string the rows below spell for themselves) — or this row would pass on a
                // deployment that re-pointed nothing.
                assert_ne!(
                    published_uri,
                    aws_registry_uri(repository),
                    "case {:?}: the address Amazon ECR assigned must differ from the stand-in, \
                     or this row proves nothing about what the deployment wrote",
                    row.case
                );
                // WHICH registry holds the image, where Amazon ECR models it: the owning account
                // and the Region its ARN names, read off that registry's own record beside the
                // very address the deployment wrote into the image.
                let (status, reported) = ecr(
                    &router,
                    "DescribeRepositories",
                    &json!({ "repositoryNames": [repository] }),
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: expected ecr DescribeRepositories on {repository:?} to answer \
                     200, got {status} with body {reported}",
                    row.case
                );
                let held = &reported["repositories"][0];
                assert_eq!(
                    (held["repositoryUri"].as_str(), held["registryId"].as_str()),
                    (Some(published_uri.as_str()), Some(ACCOUNT)),
                    "case {:?}: expected Amazon ECR to report the address the stack published \
                     and the account owning the registry holding it, got {reported}",
                    row.case
                );
                let arn = held["repositoryArn"].as_str().unwrap_or_default();
                let names_the_registry = format!(":ecr:{REGION}:{ACCOUNT}:repository/{repository}");
                assert!(
                    arn.starts_with("arn:") && arn.ends_with(&names_the_registry),
                    "case {:?}: expected the repository's ARN to name the Region holding it, \
                     ending in {names_the_registry:?}, got {arn:?}",
                    row.case
                );
                format!("{published_uri}{selector}")
            }
            Expected::AsDeclared(declared) => declared
                .replace("{account}", ACCOUNT)
                .replace("{region}", REGION),
        };

        // Addressed by the family alone — "the latest ACTIVE revision in that family" — and by
        // the ARN the stack published: one stored value, so both reads answer it.
        for (addressed, handle) in [
            ("the family", row.family.to_string()),
            ("the ARN the stack published", published_arn.clone()),
        ] {
            let (status, reported) = ecs(
                &router,
                "DescribeTaskDefinition",
                &json!({ "taskDefinition": handle }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {:?} addressed by {addressed}: expected ecs DescribeTaskDefinition on \
                 {handle:?} to answer 200, got {status} with body {reported}",
                row.case
            );
            let image = reported["taskDefinition"]["containerDefinitions"][0]["image"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                image, expected_image,
                "case {:?} addressed by {addressed}: expected the image the declaration \
                 resolved to, got {image:?}",
                row.case
            );
            // And, for an image addressing the registry of THIS stack's repository, the
            // authority a client splits off is an address this emulator answers that registry
            // at: the registry's own name by the labels AWS publishes one under, or the
            // `host:port` of the socket the owning service opened for it. A host this process
            // answers nothing for is neither.
            if let Expected::ItsStacksRegistry { .. } = &row.expected {
                let (authority, _) = authority_and_path(&image).unwrap_or_else(|| {
                    panic!(
                        "case {:?} addressed by {addressed}: expected an image carrying a \
                         registry authority, got {image:?}",
                        row.case
                    )
                });
                let complaint = not_an_address_of_its_registry(authority, ACCOUNT, REGION);
                assert!(
                    complaint.is_none(),
                    "case {:?} addressed by {addressed}: {}",
                    row.case,
                    complaint.unwrap_or_default()
                );
            }
        }
    }
}
