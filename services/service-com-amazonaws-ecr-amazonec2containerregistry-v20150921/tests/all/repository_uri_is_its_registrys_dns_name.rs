// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that `Repository$repositoryUri` carries the
//! repository's registry's documented labels INSIDE the value, as the first segment of its path —
//! is not this service's rule. The member carries the layout AWS publishes it in, an authority,
//! one `/` and then exactly the repository's own name, with an ADDRESS this emulator answers that
//! registry at in place of AWS's own DNS name: a client that splits the value on the first `/`
//! dials that address and asks it for exactly the path that follows, so nothing may be written
//! between the two, and WHICH registry holds the repository is the one that address serves.
//!
//! Where this suite's cases live now:
//! `crate::published_repository_uri_is_an_address_and_a_name` drives the whole rule — the two
//! parts of the value, the registry recovered from the address, the identity members beside it
//! and a pull at the value — over several Regions, partitions and repository-name forms, and off
//! every `Repository`-shaped response; `crate::repository_uri_is_dialable_out_of_this_process`
//! keeps the host form; `crate::repository_uri_on_every_repository_shaped_response` keeps the
//! member read off every response shape; and `crate::published_repository_address_is_dialable`
//! keeps the connection opened to it.
