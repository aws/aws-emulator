Issue-Severity: LOW
Issue-Gap-Class: maintainability

# The "is this a loopback socket this emulator answers on" reading is hand-rolled in a router suite beside the shared one the services use

_Filed: 2026-12-08_
_Operation: CreateRepository | Class: maintainability_

## Description

One rule — whether an authority a service PUBLISHED is a `host:port` of the loopback interface
the core binds its listeners on, which is what makes a published address dialable here — is read
in two places with two separate implementations:

1. `services/common`'s `data_plane_addressing::host_names_the_bound_interface`, the tree's shared
   reading, which the owning crate and its suites use
   (`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/state/registry_socket.rs`,
   `tests/all/wire.rs`'s `assert_published_registry_authority`).
2. `is_a_loopback_socket` in `core/router/tests/all/stack_declared_image_keeps_the_registry_it_names.rs`,
   which re-derives it: split at the last `:`, digits for a port, then `localhost`, `::1` or an
   IPv4 address in `127.0.0.0/8`.

The copies can drift: a spelling the core starts binding (or stops binding) has to be taught to
both, and a cross-service suite that accepts an address the services would refuse — or refuses
one they publish — reports a defect that is not there, or hides one that is. The router's test
target cannot reach `services/common` today (`core/router/Cargo.toml` declares no such
dev-dependency and is not a path a fix may edit), so holding the rule once needs that dependency
declared, or the reading re-exported from a crate the suite already depends on.

## Evidence

`core/router/tests/all/stack_declared_image_keeps_the_registry_it_names.rs` defines
`is_a_loopback_socket` and uses it from `not_an_address_of_its_registry` to accept the loopback
socket form of a published registry authority; `services/common`'s
`data_plane_addressing::host_names_the_bound_interface` answers the same question for the
services themselves, and ECR's own suites assert published authorities with it.

## Steps to Reproduce

1. Read `is_a_loopback_socket` in the router suite above.
2. Read `host_names_the_bound_interface` in `services/common`'s `data_plane_addressing`.
3. Observe that both decide the same question for the same values, with no shared code.
