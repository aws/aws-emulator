Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.agentregistrycontrol#AgentRegistryControl
Issue-Commit: e534124a4e04c7173185c1349e0805a0e1ef9c2e

# AssociatePublisher mints publicIdentifier with ':' between categories and ';' before the kind, contradicting the documented form and examples

_Filed: 2026-12-26T16:09:40Z_
_Operation: AssociatePublisher | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `e534124a4e04c7173185c1349e0805a0e1ef9c2e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The public identifier assigned to a record is documented as `urn:air:authority:[category/...]name[:kind]`: the categories are each followed by `/`, the kind is appended after `:`, and the authority (domain plus optional subdomain) is lowercase. The crate's single builder instead joins every category with `:`, introduces the kind with `;`, and passes the domain through exactly as `CreatePublisher` stored it, so a mixed-case domain is reported mixed-case. For the model's own example inputs the handler answers `urn:air:example.com:weather;mcp` where the documentation states `urn:air:example.com:weather:mcp`, and `urn:air:agents.example.com:financial:money:finance-agent;agent` where it states `urn:air:agents.example.com:financial/money/finance-agent`. The value is a required output member of AssociatePublisher, the uniqueness key the handler refuses a second association on, and what every later record read reports as `publisherAssociation.publicIdentifier`, so the wrong separators propagate to GetRegistryRecord, ListRegistryRecords and ListPublisherAssociations. The crate's builder doc claims to state "the layout the model states for it", but the layout it repeats comes from a stale scaffold header (associate_publisher.rs:82-87, which still carries the older internal wording and a different `PublicIdentifier` pattern than the model on disk).

## Evidence

Model, `smithy_query(query="doc", shape="AssociatePublisherResponse", member="publicIdentifier")`: "It has the form `urn:air:authority:[category/...]name[:kind]`: ... `category` - The categories that you specified, in order, each followed by `/`. Absent if you specified none. ... `kind` - A suffix derived from the record type: `mcp` for `MCP`, `agent` for `AGENT` and `CUSTOM`, `skill` for `SKILL`, and `webbot` for `WEB_BOT`. ... `authority` - The publisher's domain, prefixed by the subdomain if you specified one, in lowercase. For example, `urn:air:example.com:finance-agent`, `urn:air:agents.example.com:financial/money/finance-agent`, and `urn:air:example.com:weather:mcp`."

What the crate builds, services/.../src/state/publishers.rs:287-303:
```
let mut identifier = format!("urn:air:{authority}");
for category in categories {
    identifier.push(':');
    identifier.push_str(category);
}
identifier.push(':');
identifier.push_str(record_name);
if let Some(kind) = record_kind(record_type) {
    identifier.push(';');
    identifier.push_str(kind);
}
```
and the authority at :287-290 is built from `domain` as stored (`public_identifier(&publisher.domain, ...)` at services/.../src/ops/associate_publisher.rs:365-371), with no lowercasing — publishers.rs:184-185 says "The `value` member a read reports still carries the domain exactly as the create supplied it."

Where the stale form came from, services/.../src/ops/associate_publisher.rs:82-87: "//!   `urn:air:[.]::[;]` ... — the association's category values concatenated with `:` ... — the artifact kind from the Record's `recordType` (ai-catalog issue 59)", a header whose quoted `PublicIdentifier` pattern (line 78) is not the pattern the model on disk carries.

Test coverage: the `;`/`:` form is pinned by tests/all/publisher_surface.rs:736-787 and tests/all/registry_lifecycle.rs:3077-3128, both stating their reason as "the layout the model states for it" — the layout the model now states is the one above.

## Steps to Reproduce

1. CreatePublisher for domain "example.com" and wait for ACTIVE.
2. CreateRegistry, create an MCP record named "weather" in it, submit it and drive it to APPROVED.
3. POST /associations with {"recordArn":"<recordArn>","publisherArn":"<publisherArn>"} — observe publicIdentifier `urn:air:example.com:weather;mcp`; the documented example for these inputs is `urn:air:example.com:weather:mcp`.
4. Repeat with an AGENT record named "finance-agent", subdomain "agents" and categories ["financial","money"] — observe `urn:air:agents.example.com:financial:money:finance-agent;agent`; the documented example is `urn:air:agents.example.com:financial/money/finance-agent`.
5. CreatePublisher for domain "Example.NET" and associate a record — observe the authority reported in mixed case, where the member documents it "in lowercase".
