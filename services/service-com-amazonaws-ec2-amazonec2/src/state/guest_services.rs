// SPDX-License-Identifier: CC0-1.0

//! The SERVICES one instance's guest runs — the web server its own program installed and
//! started — and what such a server answers for a request made to the port it listens on.
//!
//! A unit that listens on NO port is one of these too: an agent the machine installed
//! ([`super::guest_agents`]) is a unit of the init system like any other, so what makes it
//! active is that something started it ([`GuestRuntime::running`]) rather than a port it
//! answers on.
//!
//! # Why a guest needs them
//!
//! A machine's whole purpose is to SERVE something: "a script that installs and starts a web
//! server" is what the EC2 user guide's own tutorials put in an instance's user data, and
//! what a client then does with that instance is send it traffic — directly, or through an
//! Elastic Load Balancing target group that registers it. So an instance whose program
//! installed a server and started it has to answer on the port that server listens on;
//! otherwise every reader of the instance is told it is running while nothing it runs can be
//! reached, and the load balancer in front of it has nothing to forward a request to.
//!
//! # What is real here
//!
//! The program is PERFORMED, in the one bounded, in-process shell session this workspace
//! performs caller-supplied shell text with ([`super::guest_console`], which states why that
//! session and not a host process). This module is what the machine has INSTALLED in it
//! beside the metadata client ([`super::guest_metadata`]): the package manager that installs
//! a server, the init system's control program that starts and enables its unit, and the
//! servers themselves — each a program of the guest, performed over that session's own tree.
//! Nothing here starts a process, opens a socket or reaches a host path.
//!
//! What such a server then answers is computed from the guest's OWN STORAGE: the document
//! root the installed package serves is a directory of the machine's tree, and the response
//! is the file the request's path names under it — the bytes the guest's own program wrote
//! there — or the status a static server answers when the root holds no such file. No body
//! is invented for a server nothing started, and a port no server of the guest listens on is
//! a port nothing answers at.
//!
//! # Bounds
//!
//! How many ports one guest may listen on is bounded ([`MAX_GUEST_SERVERS`]), and everything
//! a server answers with comes out of the guest's own tree, which is bounded where that tree
//! is built ([`super::guest_console::MAX_GUEST_FILES`],
//! [`super::guest_console::MAX_GUEST_FILE_BYTES`]).

use ::std::collections::{BTreeMap, BTreeSet};
use ::std::sync::atomic::{AtomicUsize, Ordering};
use ::std::sync::{Arc, Mutex, PoisonError};

use ::service_common::posix_shell_session::{
    EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome, ProgramStreams,
};
// The ONE reading this workspace has of which web server an invocation names, what its shipped
// configuration serves, and what an interpreter's own HTTP server module was invoked for —
// shared with every other service that runs a caller-supplied program and then has to answer an
// HTTP request at its machine's address.
use ::service_common::static_web_servers::{
    served_module as module_invocation, HTTP_SERVER_MODULE, UNIT_SUFFIX,
};
pub use ::service_common::static_web_servers::{
    package_named, WebServerPackage, INDEX_DOCUMENT, WEB_SERVER_PACKAGES,
};

use super::guest_console::GuestMachine;
use super::{ComAmazonawsEc2Amazonec2State, InstanceRecord, InstanceStateName};

/// How many ports ONE guest may listen on at once.
///
/// The emulator's own bound: a boot program is caller-supplied text, so what it can make this
/// process hold is bounded here. Far above the one or two ports a workload serves.
pub const MAX_GUEST_SERVERS: usize = 8;

/// The package managers a guest of this emulator has installed: the two of the Amazon Linux
/// family, the two of the Debian family, and the Amazon Linux 2 topic installer.
const PACKAGE_MANAGERS: &[&str] = &["yum", "dnf", "apt-get", "apt", "amazon-linux-extras"];

/// The init system's own control program, which starts, stops and enables a unit.
const INIT_CONTROL: &str = "systemctl";

/// The System V wrapper for the same, whose operand order is the other way round
/// (`service <unit> <verb>`).
const SERVICE_CONTROL: &str = "service";

/// Apache's own control program, which controls the one server it belongs to.
const APACHE_CONTROL: &str = "apachectl";

/// The unit [`APACHE_CONTROL`] controls.
const APACHE_UNIT: &str = "httpd";

/// The directory the interpreter's own HTTP server module serves when no `--directory` names
/// one and the caller of this module's programs states none: the ROOT of the machine's tree,
/// which is the directory a session nothing has changed with `cd` is in.
const SESSION_WORKING_DIRECTORY: &str = "/";

/// The status a program of this guest exits with when it did what it was asked.
const SUCCESS: i32 = 0;

/// The status a package manager exits with when it was asked for a package this guest has
/// none of.
const NO_SUCH_PACKAGE: i32 = 1;

/// What a package manager of the Amazon Linux family writes on standard ERROR for an argument
/// it could not resolve to a package, before the name it could not resolve: "Error: Unable to
/// find a match: <spec>", the diagnostic that says the install did not happen.
const NO_MATCH_DIAGNOSTIC: &str = "Error: Unable to find a match: ";

/// What it writes there for an install that named no package at all.
const NO_PACKAGES_NAMED_DIAGNOSTIC: &str = "Error: Need to pass a list of pkgs to install";

/// The status the init system's control program exits with for a unit this machine does not
/// have.
const NO_SUCH_UNIT: i32 = 5;

/// The status it exits with when the unit it started did not come up: the program the unit runs
/// exited, which for an agent is one that has nothing to run with.
const UNIT_START_FAILED: i32 = 1;

/// The names the program that SENDS a datagram is invoked under, which is how every documented
/// "send a StatsD value from inside the instance" line is written.
const DATAGRAM_PROGRAMS: &[&str] = &["nc", "ncat", "netcat"];

/// The options of that program whose VALUE is the next word, so the address it was given is
/// read off the operands alone: how long it waits, how long it waits after the stream ends,
/// which local port and address it sends from, how long it waits between lines, and the proxy
/// options.
const DATAGRAM_VALUE_OPTIONS: &[&str] = &["-w", "-q", "-p", "-s", "-i", "-X", "-x"];

/// Whether `word` is the option that makes that program send a DATAGRAM rather than open a
/// connection — the only form of it this guest performs.
fn is_datagram_option(word: &str) -> bool {
    word == "-u" || word == "--udp" || (word.starts_with('-') && !word.starts_with("--") && word.contains('u'))
}

/// Whether `host` is one of the machine's OWN loopback addresses, which is what makes a
/// datagram sent to it one the machine sends to itself.
fn is_loopback(host: &str) -> bool {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    host == "localhost"
        || host == "::1"
        || host == ALL_ADDRESSES
        || host.starts_with("127.")
}

/// The address every port of the machine is reachable at from inside it, which a program
/// addresses its own machine by as well.
const ALL_ADDRESSES: &str = "0.0.0.0";

/// The status it answers a question about a unit that is not running with.
const UNIT_INACTIVE: i32 = 3;

/// The status it answers a question about a unit that is not enabled with.
const UNIT_NOT_ENABLED: i32 = 1;

/// The verbs of that program that name NO unit at all: they are asked of the init system
/// itself, which re-reads the unit files the machine holds.
const DAEMON_RELOAD_VERB: &str = "daemon-reload";
const DAEMON_REEXEC_VERB: &str = "daemon-reexec";

/// How deep the program of one unit may go in starting FURTHER units of the same machine.
///
/// THE EMULATOR'S OWN BOUND: a unit file is caller-supplied text, so a unit whose command
/// line starts another unit could be written to start itself — this is what keeps the work
/// one invocation can make this process do independent of what the caller wrote. Far above
/// the one level a deployment's own unit needs.
const MAX_UNIT_START_DEPTH: usize = 4;

/// One server one guest is listening with: which program serves it, on which port, out of
/// which directory of the machine's own tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestServer {
    /// The unit or program serving it.
    pub program: String,
    /// The port it listens on.
    pub port: i32,
    /// The directory of the machine's tree it serves.
    pub document_root: String,
    /// Whether it answers a DIRECTORY that holds no index document with a listing of what
    /// that directory holds: the interpreter's own HTTP server module does
    /// (`SimpleHTTPRequestHandler` lists the directory when it finds no `index.html`), and a
    /// web server package of this guest does not — both ship with that setting as it is here.
    pub lists_directories: bool,
    /// The file of this machine's own storage it writes ONE LINE PER REQUEST it answers into,
    /// and `None` for a server whose lines land nowhere the machine keeps.
    ///
    /// A server logs the requests it answers for as long as it runs, so where those lines go is
    /// decided when it STARTS and read whenever it answers ([`request_logged`]): the
    /// interpreter's module writes them on the stream of the program that started it — so this
    /// is the file the command that started it redirected that stream to, and `None` where it
    /// redirected it nowhere. A server the INIT SYSTEM started has the streams its unit file
    /// names, which this emulator holds no reading of, so it carries none either.
    pub request_log: Option<String>,
}

/// What one guest's init system holds: which packages are installed, which units are enabled
/// to come up on every boot, and what is listening right now.
///
/// Stored on the instance ([`InstanceRecord::guest_runtime`]), so what one boot's program
/// installed and started is what the next command sent to that guest finds, and what a client
/// sending the instance traffic reaches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuestRuntime {
    /// The packages the guest's own program installed.
    pub installed: BTreeSet<String>,
    /// The units it ENABLED, which the init system starts on every boot.
    pub enabled: BTreeSet<String>,
    /// What is listening, by the port each server listens on.
    pub listening: BTreeMap<i32, GuestServer>,
    /// The units that are RUNNING and listen on no port: an AGENT is a unit of the machine
    /// rather than a server on a port ([`super::guest_agents`]), so what makes it active is
    /// that something STARTED it — the init system's control program, or the agent's own
    /// installer — and nothing about it can be read off [`Self::listening`].
    pub running: BTreeSet<String>,
    /// The CloudWatch agent as this guest holds it: the configuration it was handed, whether
    /// it is running, the datagrams its StatsD listener received and the collections it has
    /// published ([`super::guest_cloudwatch_agent`]).
    ///
    /// It is not among [`Self::running`]: that set is what the init system has started, and
    /// what the agent PUBLISHES depends on the configuration it was handed as well, which is
    /// the agent's own state rather than the init system's.
    pub cloudwatch_agent: super::guest_cloudwatch_agent::AgentRuntime,
    /// The space the guest's own programs RESERVED on its root filesystem, by the path each
    /// reservation was taken for ([`super::guest_filesystem`]): a count of bytes the
    /// filesystem holds against that file, which is what `fallocate` takes and what the
    /// filesystem reports in use from then on.
    pub reserved: BTreeMap<String, i64>,
    /// The units the machine's IMAGE ships enabled ([`super::guest_sockets::SSH_DAEMON`], and
    /// [`super::guest_time_sync::NTP_DAEMON`]) that a
    /// program of this guest has STOPPED.
    ///
    /// Such a unit is running from the moment the init system of the machine comes up, so what
    /// a reader of the machine has to be told is which of them something has since stopped,
    /// rather than which of them are running.
    ///
    /// A fact of the BOOT, so it does not survive one ([`Self::restarted`]): the init system
    /// starts the units the image enables again on every boot.
    pub stopped: BTreeSet<String>,
    /// Whether this boot's own program asked for a command this emulator performs NOTHING of
    /// — a program name nothing of the guest resolved
    /// (`::service_common::posix_shell_session::ShellSession::unresolved_commands`).
    ///
    /// What it decides is how much [`Self::listening`] is worth as a statement about the
    /// machine: a guest whose program was performed in full is listening on exactly the ports
    /// of the servers recorded there, while one that asked for a program this emulator does
    /// not have may have been asking that program to serve — so what such a guest listens on
    /// is NOT known, which every reader of its ports has to tell apart from a guest known to
    /// listen on none
    /// ([`ComAmazonawsEc2Amazonec2State::instance_guest_listening_is_known`]).
    ///
    /// A fact of the BOOT, so it does not survive one ([`Self::restarted`]): what a program of
    /// an earlier boot started is gone with that boot, and the units the init system brings up
    /// again are ones this emulator holds.
    pub unperformed_program: bool,
    /// What a program of this guest asked the MACHINE ITSELF to do — power off, or restart —
    /// and `None` for a machine nothing asked to go anywhere
    /// ([`super::guest_power`], which is where the programs that ask for it live).
    ///
    /// It is a REQUEST rather than a state: the init system has taken it, and the instance's
    /// own lifecycle is what carries it out
    /// ([`ComAmazonawsEc2Amazonec2State::apply_guest_power_request`], which TAKES it as it
    /// applies it, so one request moves one instance once).
    ///
    /// A fact of the BOOT for the same reason the flag above is: what a program of an earlier
    /// boot asked for was carried out then, and a machine that has come up again was asked for
    /// nothing.
    pub power_request: Option<super::guest_power::GuestPowerRequest>,
}

impl GuestRuntime {
    /// The same machine the moment its operating system has come up again: what it has
    /// installed and what it has enabled survive a boot, because they are on its storage,
    /// and what was LISTENING does not — a server runs until the machine restarts, and the
    /// init system then starts the units that are enabled.
    #[must_use]
    pub fn restarted(&self) -> Self {
        let mut started = Self {
            installed: self.installed.clone(),
            enabled: self.enabled.clone(),
            listening: BTreeMap::new(),
            running: BTreeSet::new(),
            // What the CloudWatch agent was CONFIGURED with is on the machine's storage, so it
            // survives a boot; it is not running until something starts it, exactly as a unit
            // is not.
            cloudwatch_agent: super::guest_cloudwatch_agent::AgentRuntime {
                config: self.cloudwatch_agent.config.clone(),
                ..super::guest_cloudwatch_agent::AgentRuntime::default()
            },
            // The space a file holds on the filesystem is on the machine's storage, so it
            // survives a boot exactly as the file it was reserved for does.
            reserved: self.reserved.clone(),
            // ... and a unit of the IMAGE that a program of the earlier boot stopped is running
            // again: the init system starts the units the image enables on every boot.
            stopped: BTreeSet::new(),
            // What a program of the EARLIER boot asked for is not what this machine runs now:
            // the servers it has are the ones the init system started again, which this
            // emulator holds — so what it listens on is known again until this boot's own
            // program asks for something this emulator does not have.
            unperformed_program: false,
            // ... and the machine this boot is of was asked to go nowhere: the power request an
            // earlier boot's program left was carried out by that boot
            // ([`super::guest_power`]).
            power_request: None,
        };
        for unit in &self.enabled {
            if let Some(package) = package_named(unit) {
                started.listen(
                    unit,
                    package.port,
                    package.document_root,
                    false,
                    // A server the INIT SYSTEM started writes its lines where its unit file
                    // sends them, which this emulator holds nothing of
                    // ([`GuestServer::request_log`]).
                    None,
                );
                continue;
            }
            // An enabled unit that listens on nothing is RUNNING again after the boot, the
            // same way an enabled server is listening again.
            if super::guest_agents::agent_unit_named(unit).is_some() {
                started.running.insert(unit.clone());
                // ... and an agent that is running again is COLLECTING again, from the boot
                // it came up in: the CloudWatch agent's unit is what starts it, and the
                // configuration it kept is what it runs with.
                if unit == super::guest_cloudwatch_agent::AGENT_PACKAGE
                    && started.cloudwatch_agent.config.is_some()
                {
                    started.cloudwatch_agent.started_at = Some(::std::time::SystemTime::now());
                }
            }
        }
        started
    }

    /// Record that `program` is listening on `port`, serving `document_root` — answering
    /// whether it is. A port something else already listens on is not taken from it, which
    /// is what a second server bound to one port finds, and a guest already listening on
    /// [`MAX_GUEST_SERVERS`] ports takes no further one.
    fn listen(
        &mut self,
        program: &str,
        port: i32,
        document_root: &str,
        lists_directories: bool,
        request_log: Option<&str>,
    ) -> bool {
        if let Some(held) = self.listening.get(&port) {
            return held.program == program;
        }
        if self.listening.len() >= MAX_GUEST_SERVERS {
            return false;
        }
        self.listening.insert(
            port,
            GuestServer {
                program: program.to_string(),
                port,
                document_root: document_root.to_string(),
                lists_directories,
                request_log: request_log.map(str::to_string),
            },
        );
        true
    }

    /// Stop whatever `program` is listening with, answering whether it was.
    fn stop(&mut self, program: &str) -> bool {
        let ports: Vec<i32> = self
            .listening
            .iter()
            .filter(|(_, server)| server.program == program)
            .map(|(port, _)| *port)
            .collect();
        for port in &ports {
            self.listening.remove(port);
        }
        !ports.is_empty()
    }

    /// Whether `program` is listening on any port.
    fn is_listening(&self, program: &str) -> bool {
        self.listening
            .values()
            .any(|server| server.program == program)
    }
}

/// The services of one guest, as the programs of that guest change them while a session runs.
///
/// Shared with the session's own [`EnvironmentPrograms`] ([`installed_programs`]), which is
/// handed to the session by value: the caller keeps this handle and reads the runtime back out
/// of it once the program has run ([`Self::taken`]).
#[derive(Debug, Clone, Default)]
pub struct GuestServices(Arc<Mutex<GuestRuntime>>);

impl GuestServices {
    /// The services of a guest that is in `runtime` now.
    #[must_use]
    pub fn starting_from(runtime: &GuestRuntime) -> Self {
        Self(Arc::new(Mutex::new(runtime.clone())))
    }

    /// The runtime as the programs of the session have left it.
    #[must_use]
    pub fn taken(&self) -> GuestRuntime {
        self.held().clone()
    }

    /// Record that the program performed over these services asked for `commands` commands
    /// nothing of this guest resolved ([`GuestRuntime::unperformed_program`]).
    pub fn note_unresolved_commands(&self, commands: usize) {
        if commands > 0 {
            self.held().unperformed_program = true;
        }
    }

    /// Record that a program of this guest asked the MACHINE to `requested`
    /// ([`GuestRuntime::power_request`]).
    ///
    /// The FIRST request stands: a machine already going down does not change where it is
    /// going because a later command asked for something else, exactly as an init system that
    /// has begun a shutdown does not take a second one.
    pub fn request_power(&self, requested: super::guest_power::GuestPowerRequest) {
        let mut held = self.held();
        if held.power_request.is_none() {
            held.power_request = Some(requested);
        }
    }

    /// The shared runtime. A guard another thread panicked while holding still holds this
    /// guest's services, so it is taken back rather than propagated: the records are a plain
    /// map, and nothing of them is left half written by a panic in a program.
    pub(super) fn held(&self) -> ::std::sync::MutexGuard<'_, GuestRuntime> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How much space this machine's filesystem holds for `path`, or `None` when it holds none
    /// for it ([`super::guest_filesystem`]).
    #[must_use]
    pub fn reserved_at(&self, path: &str) -> Option<i64> {
        self.held().reserved.get(path).copied()
    }

    /// Hold `bytes` of this machine's filesystem for `path`, answering whether the filesystem
    /// now holds them: a reservation this machine already has for that path is REPLACED, and a
    /// machine already holding `most_paths` reservations for other paths takes no further one.
    ///
    /// Whether there is ROOM for it is the filesystem's own question, asked by the program that
    /// takes the reservation ([`super::guest_filesystem`]); what this answers is whether the
    /// machine has a record left to keep it in.
    pub fn reserve(&self, path: &str, bytes: i64, most_paths: usize) -> bool {
        let mut held = self.held();
        if !held.reserved.contains_key(path) && held.reserved.len() >= most_paths {
            return false;
        }
        held.reserved.insert(path.to_string(), bytes);
        true
    }

    /// Install the packages `arguments` names, as a package manager invocation.
    ///
    /// What it could not do is reported on standard ERROR and what it did on standard output:
    /// "the standard error … shall be used only for diagnostic messages" (POSIX.1 Shell &
    /// Utilities, STDERR), so a package manager asked for a package it cannot resolve says so
    /// on the stream a script's `>/dev/null` does not take with it — which is the whole of
    /// what a client reading a failed invocation has to go on.
    fn install(&self, packages: &[&str], files: &mut dyn ProgramFiles) -> ProgramStreams {
        let mut output: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut status = SUCCESS;
        for name in packages {
            let Some(package) = package_named(name) else {
                // An AGENT, or one of the packages an agent's own installation procedure
                // names: installing it records it on the machine and puts the files that
                // package ships on its storage, and starts nothing, because installing a
                // package does not start its unit ([`super::guest_agents`]).
                if let Some(agent) = super::guest_agents::agent_named(name) {
                    self.held().installed.insert(agent.name.to_string());
                    for directory in agent.directories {
                        files.make_directories(directory);
                    }
                    for (path, contents) in agent.shipped {
                        if let Some(directory) = ::service_common::posix_shell_volume::parent_path(
                            path,
                        ) {
                            files.make_directories(&directory);
                        }
                        files.write(path, contents);
                    }
                    output.push(format!("Installed: {}", agent.name));
                    continue;
                }
                // A package this guest has none of installs nothing, and the manager reports
                // it the way one reports a name it cannot resolve: the line it writes about
                // the argument, and the DIAGNOSTIC that says the invocation failed.
                output.push(format!("No package {name} available."));
                errors.push(format!("{NO_MATCH_DIAGNOSTIC}{name}"));
                status = NO_SUCH_PACKAGE;
                continue;
            };
            self.held().installed.insert(package.name.to_string());
            // What installing a web server leaves on the machine: the directory its shipped
            // configuration serves, so the commands around it can write the page it serves —
            // and the page the distribution SHIPS inside that directory, which is what a
            // server that was installed and started, and nothing else, answers its root with.
            // A page the machine already holds there is left alone: what a program wrote is
            // the page that machine serves.
            files.make_directories(package.document_root);
            let index = format!("{}/{INDEX_DOCUMENT}", package.document_root);
            if files.read(&index).is_none() {
                files.write(&index, package.default_document);
            }
            output.push(format!("Installed: {}", package.name));
        }
        if packages.is_empty() {
            errors.push(NO_PACKAGES_NAMED_DIAGNOSTIC.to_string());
            status = NO_SUCH_PACKAGE;
        }
        ProgramStreams {
            status,
            output,
            errors,
        }
    }

    /// Remove the packages `packages` names: what they had listening stops with them.
    fn remove(&self, packages: &[&str]) -> ProgramOutcome {
        let mut output: Vec<String> = Vec::new();
        for name in packages {
            if let Some(agent) = super::guest_agents::agent_named(name) {
                let mut held = self.held();
                held.installed.remove(agent.name);
                held.enabled.remove(agent.name);
                held.running.remove(agent.name);
                if agent.name == super::guest_cloudwatch_agent::AGENT_PACKAGE {
                    // A package that is no longer installed has no agent state left either:
                    // what it was configured with went with it.
                    held.cloudwatch_agent =
                        super::guest_cloudwatch_agent::AgentRuntime::default();
                }
                drop(held);
                output.push(format!("Removed: {}", agent.name));
                continue;
            }
            let Some(package) = package_named(name) else {
                continue;
            };
            let mut held = self.held();
            held.installed.remove(package.name);
            held.enabled.remove(package.name);
            held.stop(package.name);
            drop(held);
            output.push(format!("Removed: {}", package.name));
        }
        ProgramOutcome {
            status: SUCCESS,
            output,
        }
    }

    /// Perform one verb of the init system's control program on `unit`.
    ///
    /// `now` is the `--now` an `enable` or a `disable` may carry, which starts or stops the
    /// unit beside enabling it. `host` is the machine the unit's own program runs on, which is
    /// what an agent resolves its configuration against, and `files` is the machine's own
    /// storage — where that configuration is, and what starting or stopping a unit that LISTENS
    /// changes what the kernel publishes about
    /// ([`super::guest_cloudwatch_agent::udp_socket_table`]).
    fn control(
        &self,
        verb: &str,
        unit: &str,
        now: bool,
        host: &super::guest_cloudwatch_agent::AgentHost,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let unit = unit.trim().trim_end_matches(UNIT_SUFFIX);
        if let Some(agent) = super::guest_agents::agent_unit_named(unit) {
            return self.control_agent(verb, agent, unit, now, host, files);
        }
        // The units the machine's IMAGE ships enabled, which the init system of this machine has
        // started before anything of the guest's own ran ([`super::guest_sockets`] for the one it
        // is reached over, [`super::guest_time_sync`] for the one that holds its clock on the
        // link-local time source).
        if unit == super::guest_sockets::SSH_DAEMON || unit == super::guest_time_sync::NTP_DAEMON {
            return self.control_image_unit(verb, unit);
        }
        let known = package_named(unit);
        let answered = |status: i32, line: String| {
            Some(ProgramOutcome {
                status,
                output: vec![line],
            })
        };
        match verb {
            "start" | "restart" | "reload-or-restart" | "try-restart" => {
                let Some(package) = known.filter(|package| self.has(package.name)) else {
                    return answered(
                        NO_SUCH_UNIT,
                        format!("Failed to {verb} {unit}{UNIT_SUFFIX}: Unit {unit}{UNIT_SUFFIX} not found."),
                    );
                };
                self.held().listen(
                    package.name,
                    package.port,
                    package.document_root,
                    false,
                    // The streams of a unit the init system started are the unit file's, which
                    // this emulator holds nothing of ([`GuestServer::request_log`]).
                    None,
                );
                Some(ProgramOutcome {
                    status: SUCCESS,
                    output: Vec::new(),
                })
            }
            "stop" => {
                let Some(package) = known else {
                    return answered(
                        NO_SUCH_UNIT,
                        format!("Failed to stop {unit}{UNIT_SUFFIX}: Unit {unit}{UNIT_SUFFIX} not found."),
                    );
                };
                self.held().stop(package.name);
                Some(ProgramOutcome {
                    status: SUCCESS,
                    output: Vec::new(),
                })
            }
            "enable" | "disable" => {
                let Some(package) = known.filter(|package| self.has(package.name)) else {
                    return answered(
                        NO_SUCH_UNIT,
                        format!("Failed to {verb} unit: Unit file {unit}{UNIT_SUFFIX} does not exist."),
                    );
                };
                let mut held = self.held();
                if verb == "enable" {
                    held.enabled.insert(package.name.to_string());
                    if now {
                        held.listen(
                            package.name,
                            package.port,
                            package.document_root,
                            false,
                            None,
                        );
                    }
                } else {
                    held.enabled.remove(package.name);
                    if now {
                        held.stop(package.name);
                    }
                }
                drop(held);
                Some(ProgramOutcome {
                    status: SUCCESS,
                    output: Vec::new(),
                })
            }
            "is-active" | "status" => {
                let running = known.is_some_and(|package| self.held().is_listening(package.name));
                answered(
                    if running { SUCCESS } else { UNIT_INACTIVE },
                    if running { "active" } else { "inactive" }.to_string(),
                )
            }
            "is-enabled" => {
                let enabled =
                    known.is_some_and(|package| self.held().enabled.contains(package.name));
                answered(
                    if enabled { SUCCESS } else { UNIT_NOT_ENABLED },
                    if enabled { "enabled" } else { "disabled" }.to_string(),
                )
            }
            // Reloading the init system's own configuration changes no service of this guest.
            DAEMON_RELOAD_VERB | DAEMON_REEXEC_VERB => Some(ProgramOutcome {
                status: SUCCESS,
                output: Vec::new(),
            }),
            // Every other verb is one this guest's control program performs nothing of.
            _ => None,
        }
    }

    /// Perform one verb of the init system's control program on a unit the machine's IMAGE ships
    /// ENABLED ([`super::guest_sockets::SSH_DAEMON`]).
    ///
    /// Such a unit is active from the moment the init system of the machine came up, so it is
    /// ACTIVE unless a program of this guest stopped it ([`GuestRuntime::stopped`]) — which is
    /// also what decides whether the socket it listens on is one the machine reports
    /// ([`super::guest_sockets::listening_sockets`]) — and it is ENABLED, because the image
    /// ships it so.
    ///
    /// Disabling it changes which units the init system starts at the NEXT boot, which a machine
    /// of this emulator takes from its image: it changes nothing of this boot, and the unit keeps
    /// running, exactly as a disable of a running unit does on a machine.
    fn control_image_unit(&self, verb: &str, unit: &str) -> Option<ProgramOutcome> {
        let changed = Some(ProgramOutcome {
            status: SUCCESS,
            output: Vec::new(),
        });
        let answered = |status: i32, line: &str| {
            Some(ProgramOutcome {
                status,
                output: vec![line.to_string()],
            })
        };
        match verb {
            "start" | "restart" | "reload-or-restart" | "try-restart" | "reload" => {
                self.held().stopped.remove(unit);
                changed
            }
            "stop" => {
                self.held().stopped.insert(unit.to_string());
                changed
            }
            "enable" | "disable" => changed,
            "is-active" | "status" => {
                if self.held().stopped.contains(unit) {
                    answered(UNIT_INACTIVE, "inactive")
                } else {
                    answered(SUCCESS, "active")
                }
            }
            "is-enabled" => answered(SUCCESS, "enabled"),
            // Every other verb is one this guest's control program performs nothing of.
            _ => None,
        }
    }

    /// Perform one verb of the init system's control program on the AGENT unit `agent` names.
    ///
    /// An agent listens on nothing, so what makes its unit active is that something started
    /// it: a `start` of a unit this machine has records it running
    /// ([`GuestRuntime::running`]), an `enable --now` does the same beside enabling it, and
    /// a unit this machine never installed is one the init system has no unit file for —
    /// which is what it reports rather than starting anything.
    ///
    /// One of these agents does more than be running: starting the CloudWatch agent's unit
    /// starts the AGENT, with the configuration the machine handed it
    /// ([`super::guest_cloudwatch_agent`]) — so its unit comes up only once it has one, which
    /// is what the init system reports for a unit whose program exits, and stopping it closes
    /// what it had open.
    fn control_agent(
        &self,
        verb: &str,
        agent: &'static super::guest_agents::GuestAgent,
        unit: &str,
        now: bool,
        host: &super::guest_cloudwatch_agent::AgentHost,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let installed = self.has(agent.name);
        let answered = |status: i32, line: String| {
            Some(ProgramOutcome {
                status,
                output: vec![line],
            })
        };
        let changed = Some(ProgramOutcome {
            status: SUCCESS,
            output: Vec::new(),
        });
        match verb {
            "start" | "restart" | "reload-or-restart" | "try-restart" => {
                if !installed {
                    return answered(
                        NO_SUCH_UNIT,
                        format!(
                            "Failed to {verb} {unit}{UNIT_SUFFIX}: Unit {unit}{UNIT_SUFFIX} not found."
                        ),
                    );
                }
                if !self.agent_unit_started(agent, host, files) {
                    return answered(
                        UNIT_START_FAILED,
                        format!(
                            "Job for {unit}{UNIT_SUFFIX} failed because the control process \
                             exited with error code."
                        ),
                    );
                }
                self.held().running.insert(agent.name.to_string());
                changed
            }
            "stop" => {
                self.held().running.remove(agent.name);
                self.agent_unit_stopped(agent, files);
                changed
            }
            "enable" | "disable" => {
                if !installed {
                    return answered(
                        NO_SUCH_UNIT,
                        format!("Failed to {verb} unit: Unit file {unit}{UNIT_SUFFIX} does not exist."),
                    );
                }
                if verb == "enable" {
                    self.held().enabled.insert(agent.name.to_string());
                    if now {
                        return self.control_agent("start", agent, unit, false, host, files);
                    }
                } else {
                    self.held().enabled.remove(agent.name);
                    if now {
                        return self.control_agent("stop", agent, unit, false, host, files);
                    }
                }
                changed
            }
            "is-active" | "status" => {
                let running = self.held().running.contains(agent.name);
                answered(
                    if running { SUCCESS } else { UNIT_INACTIVE },
                    if running { "active" } else { "inactive" }.to_string(),
                )
            }
            "is-enabled" => {
                let enabled = self.held().enabled.contains(agent.name);
                answered(
                    if enabled { SUCCESS } else { UNIT_NOT_ENABLED },
                    if enabled { "enabled" } else { "disabled" }.to_string(),
                )
            }
            "daemon-reload" | "daemon-reexec" => changed,
            _ => None,
        }
    }

    /// Start whatever the agent `agent` names IS, beside its unit being up — answering whether
    /// the unit came up at all.
    ///
    /// The CloudWatch agent is the one that is more than a unit: starting it starts the agent
    /// with the configuration the MACHINE holds
    /// ([`super::guest_cloudwatch_agent::started`]), and a unit whose agent has no
    /// configuration anywhere does not come up. Every other agent here is up as soon as
    /// something started its unit.
    fn agent_unit_started(
        &self,
        agent: &'static super::guest_agents::GuestAgent,
        host: &super::guest_cloudwatch_agent::AgentHost,
        files: &mut dyn ProgramFiles,
    ) -> bool {
        if agent.name != super::guest_cloudwatch_agent::AGENT_PACKAGE {
            return true;
        }
        let mut held = self.held();
        super::guest_cloudwatch_agent::started(
            &mut held.cloudwatch_agent,
            host,
            files,
            ::std::time::SystemTime::now(),
        )
    }

    /// Stop whatever that agent IS, beside its unit being down: the CloudWatch agent stops
    /// collecting and closes its listener, which is what the kernel then publishes about the
    /// machine's sockets.
    fn agent_unit_stopped(
        &self,
        agent: &'static super::guest_agents::GuestAgent,
        files: &mut dyn ProgramFiles,
    ) {
        if agent.name != super::guest_cloudwatch_agent::AGENT_PACKAGE {
            return;
        }
        let mut held = self.held();
        held.cloudwatch_agent.stop();
        let table = super::guest_cloudwatch_agent::udp_socket_table(&held.cloudwatch_agent);
        drop(held);
        super::guest_cloudwatch_agent::publish_socket_tables(&table, files);
    }

    /// What one invocation of the CloudWatch agent's own control program answers.
    ///
    /// `None` when this machine has not installed the agent — the control program is a file
    /// that package ships, so a machine without it has no such program at all — or when the
    /// invocation is written in a form that program performs nothing of
    /// ([`super::guest_cloudwatch_agent::ControlInvocation`]).
    ///
    /// The agent's UNIT is active exactly while the agent is running, because the unit is what
    /// runs it: a `fetch-config … -s` through this program is what the documented procedure
    /// starts the agent with, and `systemctl is-active` has to report it.
    fn cloudwatch_agent_control(
        &self,
        host: &super::guest_cloudwatch_agent::AgentHost,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        if !self.has(super::guest_cloudwatch_agent::AGENT_PACKAGE) {
            return None;
        }
        let invocation = super::guest_cloudwatch_agent::ControlInvocation::read(arguments)?;
        let mut held = self.held();
        let GuestRuntime {
            running,
            cloudwatch_agent,
            ..
        } = &mut *held;
        let streams = super::guest_cloudwatch_agent::controlled(
            &invocation,
            cloudwatch_agent,
            host,
            files,
            ::std::time::SystemTime::now(),
        );
        if cloudwatch_agent.is_running() {
            running.insert(super::guest_cloudwatch_agent::AGENT_PACKAGE.to_string());
        } else {
            running.remove(super::guest_cloudwatch_agent::AGENT_PACKAGE);
        }
        Some(streams)
    }

    /// Hand the datagram `payload` addressed to `port` at `host` to this machine's own network
    /// stack, answering whether the SEND happened.
    ///
    /// A datagram addressed to one of the machine's own LOOPBACK addresses is one it sends to
    /// itself, so whatever of its own programs is listening on that port receives it — which
    /// for a guest of this emulator is the CloudWatch agent's StatsD listener. An address of
    /// any other host is one this emulator carries no datagram to: the send happened, as a
    /// send of a datagram always does, and nothing received it.
    pub fn send_datagram(&self, host: &str, port: u16, payload: &str) -> bool {
        if !is_loopback(host) {
            return true;
        }
        self.held().cloudwatch_agent.received_datagram(
            port,
            payload,
            ::std::time::SystemTime::now(),
        );
        true
    }

    /// Install `agent` and start its unit, which is what running the agent's OWN installer
    /// does: "run the installer" leaves the agent on the machine, enabled and running
    /// ([`super::guest_agents::installer_outcome`]).
    fn install_agent_and_start(&self, agent: &'static super::guest_agents::GuestAgent) {
        let mut held = self.held();
        held.installed.insert(agent.name.to_string());
        if agent.unit {
            held.enabled.insert(agent.name.to_string());
            held.running.insert(agent.name.to_string());
        }
    }

    /// Whether the package `name` names is installed in this guest.
    fn has(&self, name: &str) -> bool {
        self.held().installed.contains(name)
    }

    /// Start the server `package` names in the FOREGROUND form a program invokes it by —
    /// `httpd` and `nginx` both put themselves in the background as shipped, so such an
    /// invocation returns once the server is listening.
    fn start_daemon(&self, package: &WebServerPackage) -> Option<ProgramOutcome> {
        if !self.has(package.name) {
            // A server this guest has not installed is a program it does not have.
            return None;
        }
        self.held().listen(
            package.name,
            package.port,
            package.document_root,
            false,
            // Both of these servers put themselves in the BACKGROUND, so the stream of the
            // command that started one is not the stream its own log goes to: where that is
            // is its configuration's, which this emulator holds nothing of
            // ([`GuestServer::request_log`]).
            None,
        );
        Some(ProgramOutcome {
            status: SUCCESS,
            output: Vec::new(),
        })
    }

    /// Serve a directory with the interpreter's own HTTP server module, read through the ONE
    /// reading of that invocation this workspace has
    /// ([`::service_common::static_web_servers::served_module`]): the port it was given and the
    /// directory `--directory` names, else `working_directory` — the directory the session that
    /// invoked it is IN, which is what the module's own default ("the current directory") is.
    ///
    /// `None` for every other invocation of the interpreter: this guest performs the module
    /// below and nothing else of it.
    ///
    /// `request_log` is the file the command that started it redirected the module's standard
    /// ERROR to ([`::service_common::posix_shell_session::ProgramInvocation::error_stream_file`]),
    /// which is where the line it writes for every request it answers lands — the module logs
    /// each one on that stream, so a program that sent the stream to a file of the machine has
    /// that file as the server's request log ([`GuestServer::request_log`]).
    fn serve_module(
        &self,
        arguments: &[String],
        working_directory: &str,
        request_log: Option<&str>,
    ) -> Option<ProgramOutcome> {
        let served = module_invocation(arguments, working_directory)?;
        // The module LISTS a directory that holds no index document, which is what
        // `SimpleHTTPRequestHandler` answers such a request with.
        self.held().listen(
            HTTP_SERVER_MODULE,
            served.port,
            &served.document_root,
            true,
            request_log,
        );
        Some(ProgramOutcome {
            status: SUCCESS,
            output: Vec::new(),
        })
    }
}

/// What one guest's own NETWORK STACK does with a datagram a program of it sends: a write to
/// one of the machine's datagram addresses
/// ([`::service_common::posix_shell_volume::DATAGRAM_PATH_PREFIX`]) is handed here, so a shell
/// redirection and the sender program reach the machine's listeners the one way
/// ([`GuestServices::send_datagram`]).
impl ::service_common::posix_shell_volume::DatagramSink for GuestServices {
    fn send(&self, host: &str, port: u16, payload: &str) -> bool {
        self.send_datagram(host, port, payload)
    }
}

/// The programs the GUEST of `machine` has installed in it: the metadata client
/// ([`super::guest_metadata`]), the programs that install, start and run its services, which
/// change `services`, the ones that report its CPU layout ([`super::guest_cpu`]), the one
/// that lists its block devices ([`super::guest_block_devices`]), the ones that perform I/O
/// THROUGH one ([`super::guest_disk_io`], which change `disks`), the one that reads the clock
/// ([`super::guest_clock`]), the one that reports its SYNCHRONISATION to the link-local time
/// source ([`super::guest_time_sync`]), the ones that report its own root FILESYSTEM
/// ([`super::guest_filesystem`]), the ones that report what is MOUNTED into it
/// ([`super::guest_mounts`]), the one that reports the SOCKETS it is listening on
/// ([`super::guest_sockets`]) and the one that reports the INITIALISATION of the boot `stage`
/// is of ([`super::guest_cloud_init`]).
///
/// `network` is what this machine can reach over the account's own network, which is what its
/// HTTP client answers a request to ANOTHER machine's address through
/// ([`super::guest_http_client`]).
///
/// The ONE construction of them, so the boot's own user-data program and a command something
/// later sends the guest have the same programs over the same machine.
#[must_use]
pub fn installed_programs(
    machine: &GuestMachine,
    services: &GuestServices,
    disks: &super::guest_disk_io::GuestDisks,
    stage: super::guest_cloud_init::BootStage,
    network: &super::guest_network_paths::GuestNetworkView,
) -> Box<dyn EnvironmentPrograms> {
    let own: Box<dyn EnvironmentPrograms> = Box::new(GuestEnvironment {
        metadata: super::guest_metadata::guest_programs(machine),
        services: services.clone(),
        agent_host: super::guest_cloudwatch_agent::AgentHost {
            instance_id: machine.instance_id.clone(),
            image_id: machine.image_id.clone(),
            instance_type: machine.instance_type.clone(),
        },
        network: network.clone(),
    });
    // The programs a guest reads its own MEMORY with ([`super::guest_memory`]), for a machine
    // whose memory size this emulator holds: asked AFTER the programs above, so nothing here
    // can shadow one of them.
    let own = match super::guest_memory::memory_programs(super::guest_memory::guest_memory(
        machine.processor.map(|(_, memory_mib)| memory_mib),
    )) {
        Some(memory) => ::service_common::posix_shell_session::layered(own, memory),
        None => own,
    };
    // The programs that report the machine's own CPU layout ([`super::guest_cpu`]), for a
    // machine whose layout this emulator knows: asked AFTER the programs above, so nothing
    // here can shadow one of them.
    let own = match super::guest_cpu::cpu_programs(machine) {
        Some(cpu) => ::service_common::posix_shell_session::layered(own, cpu),
        None => own,
    };
    // ... and the one that lists its block devices ([`super::guest_block_devices`]), for a
    // machine with any attached, asked after both for the same reason.
    let own = match super::guest_block_devices::block_device_programs(machine) {
        Some(devices) => ::service_common::posix_shell_session::layered(own, devices),
        None => own,
    };
    // ... and the one it queries its own PACKAGE DATABASE with
    // ([`super::guest_cloudwatch_agent::package_query_programs`]), which answers out of what
    // this machine has installed at the instant the query runs, asked after the programs above
    // for the same reason.
    let own = ::service_common::posix_shell_session::layered(
        own,
        super::guest_cloudwatch_agent::package_query_programs(services, &machine.architecture),
    );
    // ... and the ones that perform I/O THROUGH one of those devices and resolve the links the
    // kernel publishes for it ([`super::guest_disk_io`]), asked after them for the same reason.
    let own = ::service_common::posix_shell_session::layered(
        own,
        super::guest_disk_io::disk_programs(disks),
    );
    // ... and the one that reads the machine's CLOCK ([`super::guest_clock`]), which every machine
    // has, asked after the programs above for the same reason.
    let own =
        ::service_common::posix_shell_session::layered(own, super::guest_clock::clock_programs());
    // ... and the one it reports the SYNCHRONISATION of that clock with
    // ([`super::guest_time_sync`]): every machine of this emulator runs the NTP client its image
    // ships, locked onto the link-local time source, asked after the programs above for the same
    // reason.
    let own = ::service_common::posix_shell_session::layered(
        own,
        super::guest_time_sync::time_sync_programs(services),
    );
    // ... and the ones that report its own ROOT FILESYSTEM and RESERVE space on it
    // ([`super::guest_filesystem`]), for a machine whose root volume size this store holds,
    // asked after the programs above for the same reason.
    let own = match super::guest_filesystem::filesystem_programs(machine, services) {
        Some(filesystem) => ::service_common::posix_shell_session::layered(own, filesystem),
        None => own,
    };
    // ... and the ones that report the filesystems mounted into it, which every machine has
    // (what they answer is what the session's own mount table holds), asked after the programs
    // above for the same reason — which is also what lets the FILESYSTEM form of `stat` reach
    // that module once the file form above has performed nothing of it.
    let own =
        ::service_common::posix_shell_session::layered(own, super::guest_mounts::mount_programs());
    // ... and the one that reports the SOCKETS this machine is listening on
    // ([`super::guest_sockets`]), which answers out of the services it is running at the instant
    // the program runs, asked after the programs above for the same reason.
    let own = ::service_common::posix_shell_session::layered(
        own,
        super::guest_sockets::socket_programs(machine, services),
    );
    // ... and the one that reports the INITIALISATION of this boot
    // ([`super::guest_cloud_init`]), which every machine of this emulator is brought up by,
    // asked last for the same reason.
    let own = ::service_common::posix_shell_session::layered(
        own,
        super::guest_cloud_init::cloud_init_programs(stage),
    );
    // ... and the ones that take the MACHINE ITSELF down or restart it
    // ([`super::guest_power`]), which every machine has, asked after the programs above for
    // the same reason — and after the init control program in particular, whose UNIT verbs are
    // answered above and whose POWER verbs are answered here.
    ::service_common::posix_shell_session::layered(own, super::guest_power::power_programs(services))
}

/// The INIT SYSTEM of this machine over the WHOLE environment a program of its guest runs in:
/// the units the machine's own UNIT FILES declare ([`super::guest_unit_files`]), each running
/// the command line its file declares.
///
/// It is the OUTERMOST layer of that environment, and that is the whole point of it: the
/// command a unit declares is run by whatever program the session has for it — the machine's
/// own ([`installed_programs`]) and the ones the caller that reached into this guest installed
/// beside them (an agent's interpreter, its AWS CLI, its resolver client) — so a unit is not
/// held to the catalog of one layer. A verb naming a unit no unit file of the machine declares
/// is left to the layer below, which is where the units this emulator SHIPS are answered: the
/// packaged servers, the agents and the unit the image ships enabled
/// ([`GuestServices::control`]).
#[must_use]
pub fn with_unit_files(
    environment: Box<dyn EnvironmentPrograms>,
    services: &GuestServices,
) -> Box<dyn EnvironmentPrograms> {
    Box::new(UnitFilePrograms {
        inner: environment,
        services: services.clone(),
        unit_starts: AtomicUsize::new(0),
    })
}

/// The init system [`with_unit_files`] puts in front of an environment.
#[derive(Debug)]
struct UnitFilePrograms {
    /// The environment the unit's own command line is performed by, and every program this
    /// one does not answer for is left to.
    inner: Box<dyn EnvironmentPrograms>,
    /// The services of this guest: what a unit this layer starts leaves running.
    services: GuestServices,
    /// How many unit STARTS are in flight on this machine right now, which is what bounds a
    /// unit whose own command line starts further units ([`MAX_UNIT_START_DEPTH`]).
    unit_starts: AtomicUsize,
}

impl EnvironmentPrograms for UnitFilePrograms {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        if let Some(outcome) = self.controlled(
            name,
            arguments,
            SESSION_WORKING_DIRECTORY,
            &BTreeMap::new(),
            files,
        ) {
            return Some(outcome);
        }
        self.inner.run(name, arguments, files)
    }

    fn run_with_input(
        &self,
        name: &str,
        arguments: &[String],
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        if let Some(outcome) = self.controlled(
            name,
            arguments,
            SESSION_WORKING_DIRECTORY,
            &BTreeMap::new(),
            files,
        ) {
            return Some(outcome);
        }
        self.inner
            .run_with_input(name, arguments, standard_input, files)
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        if let Some(outcome) = self.controlled(
            invocation.name,
            invocation.arguments,
            invocation.working_directory,
            invocation.environment,
            files,
        ) {
            return Some(written(outcome));
        }
        self.inner.run_invocation(invocation, files)
    }

    /// The init system's control program returns once the job it was asked for is done, so
    /// nothing of this layer runs on; every other program is the layer below's own answer.
    fn runs_on(&self, name: &str, arguments: &[String]) -> bool {
        self.inner.runs_on(name, arguments)
    }

    /// The same: the control program writes LINES, so only the layer below has a program whose
    /// output is bytes.
    fn writes_trailing_newline(&self, name: &str, arguments: &[String]) -> bool {
        self.inner.writes_trailing_newline(name, arguments)
    }
}

impl UnitFilePrograms {
    /// What the init system's control program answers for an invocation naming a unit one of
    /// this machine's own UNIT FILES declares — `None` for every other invocation, including
    /// a verb on a unit no such file declares, which the layer below answers.
    ///
    /// What the machine holds for such a unit is the same record a packaged unit leaves: the
    /// ports it is listening with ([`GuestRuntime::listening`]), the units that are running
    /// without one ([`GuestRuntime::running`]) and the units the init system starts on every
    /// boot ([`GuestRuntime::enabled`]).
    fn controlled(
        &self,
        name: &str,
        arguments: &[String],
        working_directory: &str,
        environment: &BTreeMap<String, String>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        // A program named by its absolute path is the same program, as a shell resolving a
        // name on `PATH` finds.
        let program = name.rsplit('/').next().unwrap_or(name);
        let (verb, unit, now) = if program == INIT_CONTROL {
            let (verb, operands, now) = invocation(arguments);
            (verb?, operands.first().copied()?, now)
        } else if program == SERVICE_CONTROL {
            // `service <unit> <verb>`: the operands are the other way round.
            let (unit, operands, now) = invocation(arguments);
            (operands.first().copied()?, unit?, now)
        } else {
            return None;
        };
        let declared = super::guest_unit_files::declared_unit(unit, &*files)?;
        let changed = || ProgramOutcome {
            status: SUCCESS,
            output: Vec::new(),
        };
        let answered = |status: i32, line: &str| ProgramOutcome {
            status,
            output: vec![line.to_string()],
        };
        let start = |files: &mut dyn ProgramFiles| {
            self.started_unit(&declared, working_directory, environment, files)
        };
        match verb {
            "start" => Some(start(files)),
            // A restart ends what the unit was running before it starts it again.
            "restart" | "reload-or-restart" | "try-restart" => {
                self.stopped_unit(&declared.name);
                Some(start(files))
            }
            "stop" => {
                self.stopped_unit(&declared.name);
                Some(changed())
            }
            "enable" => {
                self.held().enabled.insert(declared.name.clone());
                if now {
                    return Some(start(files));
                }
                Some(changed())
            }
            "disable" => {
                self.held().enabled.remove(&declared.name);
                if now {
                    self.stopped_unit(&declared.name);
                }
                Some(changed())
            }
            "is-active" | "status" => {
                let held = self.held();
                let active =
                    held.running.contains(&declared.name) || held.is_listening(&declared.name);
                drop(held);
                Some(if active {
                    answered(SUCCESS, "active")
                } else {
                    answered(UNIT_INACTIVE, "inactive")
                })
            }
            "is-enabled" => {
                let enabled = self.held().enabled.contains(&declared.name);
                Some(if enabled {
                    answered(SUCCESS, "enabled")
                } else {
                    answered(UNIT_NOT_ENABLED, "disabled")
                })
            }
            DAEMON_RELOAD_VERB | DAEMON_REEXEC_VERB => Some(changed()),
            // Every other verb is one this guest's control program performs nothing of.
            _ => None,
        }
    }

    /// The services of this guest, which the verbs above change.
    fn held(&self) -> ::std::sync::MutexGuard<'_, GuestRuntime> {
        self.services.held()
    }

    /// End whatever the unit `name` was running: the servers it left listening stop with it,
    /// and it is no longer a unit of this machine that is running.
    fn stopped_unit(&self, name: &str) {
        let mut held = self.held();
        held.running.remove(name);
        held.stop(name);
    }

    /// Start what `declared` declares, and answer what the control program reports for the
    /// job.
    ///
    /// The command line is performed by the programs of the environment under this layer, over
    /// the session's own tree, in the directory the unit names (else the one the session is
    /// in) and with the variables the session holds — so a unit whose command is a server
    /// leaves that server listening, recorded under the UNIT's name, which is what stops with
    /// the unit and what the machine reports as listening on that port. A command nothing of
    /// this guest has a program for, one that ended on a failure, and a unit whose file
    /// declares no command at all are jobs that did not come up, which is what the control
    /// program reports rather than a unit that is running.
    ///
    /// A unit whose service has FINISHED by the time its command returns is not running
    /// afterwards ([`super::guest_unit_files::DeclaredUnit::remains_active`]); what its
    /// command DID to the machine stands either way.
    fn started_unit(
        &self,
        declared: &super::guest_unit_files::DeclaredUnit,
        working_directory: &str,
        environment: &BTreeMap<String, String>,
        files: &mut dyn ProgramFiles,
    ) -> ProgramOutcome {
        let failed = ProgramOutcome {
            status: UNIT_START_FAILED,
            output: vec![format!(
                "Job for {}{UNIT_SUFFIX} failed because the control process exited with \
                 error code.",
                declared.name
            )],
        };
        let Some((program, arguments)) = declared.exec_start.split_first() else {
            return failed;
        };
        if self.unit_starts.fetch_add(1, Ordering::Relaxed) >= MAX_UNIT_START_DEPTH {
            self.unit_starts.fetch_sub(1, Ordering::Relaxed);
            return failed;
        }
        let listening_before: Vec<i32> = self.held().listening.keys().copied().collect();
        let ran = self.inner.run_invocation(
            &ProgramInvocation {
                name: program,
                arguments,
                standard_input: None,
                working_directory: declared
                    .working_directory
                    .as_deref()
                    .unwrap_or(working_directory),
                environment,
                // A unit's own streams go where its unit file says, which this reading of a
                // unit file does not hold: nothing of the command that started the init system
                // is this unit's stream.
                error_stream_file: None,
            },
            files,
        );
        self.unit_starts.fetch_sub(1, Ordering::Relaxed);
        let Some(streams) = ran else {
            // The machine's init system WOULD have run this command, and nothing of this guest
            // has a program for it: a unit a machine runs is there to do something, and what it
            // would have left listening is therefore not known
            // ([`GuestRuntime::unperformed_program`]) — which is what every reader of this
            // guest's ports has to tell apart from a machine known to listen on none
            // ([`ComAmazonawsEc2Amazonec2State::instance_guest_listening_is_known`]).
            self.services.note_unresolved_commands(1);
            return failed;
        };
        if streams.status != SUCCESS {
            return failed;
        }
        let mut held = self.held();
        let opened: Vec<i32> = held
            .listening
            .keys()
            .copied()
            .filter(|port| !listening_before.contains(port))
            .collect();
        for port in opened {
            if let Some(server) = held.listening.get_mut(&port) {
                server.program = declared.name.clone();
            }
        }
        if declared.remains_active {
            held.running.insert(declared.name.clone());
        }
        drop(held);
        // What the unit's own program wrote is the SERVICE's output, which the init system
        // keeps in its journal rather than writing on the output of the program that started
        // it: `systemctl start` writes nothing for a job that came up.
        ProgramOutcome {
            status: SUCCESS,
            output: Vec::new(),
        }
    }
}

/// Everything one guest has installed, as one environment.
#[derive(Debug)]
struct GuestEnvironment {
    /// The metadata client, which is asked first because it is the program with a name of its
    /// own ([`super::guest_metadata::METADATA_CLIENT`]).
    metadata: Box<dyn EnvironmentPrograms>,
    /// The services of this guest, which the programs below change.
    services: GuestServices,
    /// The facts of this machine the CloudWatch agent's configuration resolves its own
    /// `${aws:…}` references against ([`super::guest_cloudwatch_agent::AgentHost`]).
    agent_host: super::guest_cloudwatch_agent::AgentHost,
    /// What this machine can REACH over the account's own network, which is what a request its
    /// HTTP client makes to another machine's address is answered through
    /// ([`super::guest_network_paths::GuestNetworkView`]).
    network: super::guest_network_paths::GuestNetworkView,
}

impl EnvironmentPrograms for GuestEnvironment {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        if let Some(outcome) = self.metadata.run(name, arguments, files) {
            return Some(outcome);
        }
        // What this form of the seam reports is the program's standard OUTPUT alone, which is
        // what a caller asking it reads; the form the session asks carries both streams.
        self.service_program(name, arguments, SESSION_WORKING_DIRECTORY, None, None, files)
            .map(|streams| ProgramOutcome {
                status: streams.status,
                output: streams.output,
            })
    }

    fn run_with_input(
        &self,
        name: &str,
        arguments: &[String],
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        if let Some(outcome) = self
            .metadata
            .run_with_input(name, arguments, standard_input, files)
        {
            return Some(outcome);
        }
        self.service_program(
            name,
            arguments,
            SESSION_WORKING_DIRECTORY,
            standard_input,
            None,
            files,
        )
        .map(|streams| ProgramOutcome {
            status: streams.status,
            output: streams.output,
        })
    }

    /// The form the session asks, which is answered on BOTH streams: what one of these
    /// programs REPORTED IT COULD NOT DO is a diagnostic, and a diagnostic is not part of what
    /// the program wrote to standard output.
    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        if let Some(outcome) = self.metadata.run_invocation(invocation, files) {
            return Some(outcome);
        }
        self.service_program(
            invocation.name,
            invocation.arguments,
            invocation.working_directory,
            invocation.standard_input,
            invocation.error_stream_file,
            files,
        )
    }
}

impl GuestEnvironment {
    /// What one of this guest's service programs answers for `name`, or `None` when this
    /// guest has no program of that name — or performs nothing of that invocation of it.
    ///
    /// `working_directory` is the directory the session is in, which is what a program whose
    /// own default is the directory it was started in serves out of
    /// ([`GuestServices::serve_module`]), `standard_input` is what the stage before this
    /// command wrote — which is what a program that SENDS what it reads sends — and
    /// `error_stream_file` is the file the command sent that program's standard ERROR to, which
    /// is where a server it starts writes the line for every request it answers
    /// ([`GuestServer::request_log`]).
    fn service_program(
        &self,
        name: &str,
        arguments: &[String],
        working_directory: &str,
        standard_input: Option<&str>,
        error_stream_file: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        // A path of this machine's OWN storage holding an agent's installer is a program of
        // this guest: running it installs that agent ([`super::guest_agents`]). Asked before
        // the name is read as a program name, because what makes it one is the file at the
        // path as the command wrote it.
        if let Some(outcome) = super::guest_agents::installer_outcome(name, &*files, |agent| {
            self.services.install_agent_and_start(agent);
        }) {
            return Some(written(outcome));
        }
        // A program named by its absolute path is the same program: `/usr/sbin/httpd` and
        // `httpd` are one, as a shell resolving a name on `PATH` finds.
        let name = name.rsplit('/').next().unwrap_or(name);
        if PACKAGE_MANAGERS.contains(&name) {
            return Some(self.package_manager(arguments, files));
        }
        // The programs an agent's documented installation procedure invokes: the downloader
        // that fetches its installer, and the one that makes what it fetched executable.
        if name == super::guest_agents::DOWNLOAD_PROGRAM
            || name == super::guest_agents::TRANSFER_PROGRAM
        {
            // A request to an address of this machine's OWN loopback interface is answered by
            // the server of THIS guest listening there, and one to an address of ANOTHER
            // machine of the account by that machine's own server, over the network between the
            // two ([`super::guest_http_client`]).
            let listening = self.held().listening.clone();
            if let Some(streams) = super::guest_http_client::fetched(
                name,
                arguments,
                files,
                &listening,
                &self.network,
            ) {
                return Some(streams);
            }
            return super::guest_agents::downloaded(name, arguments, files).map(written);
        }
        if name == super::guest_agents::MODE_PROGRAM {
            return super::guest_agents::mode_changed(arguments, files);
        }
        if name == INIT_CONTROL {
            let (verb, operands, now) = invocation(arguments);
            let verb = verb?;
            let Some(unit) = operands.first().copied() else {
                // The verbs that name NO unit: they are asked of the init system itself,
                // which re-reads the unit files the machine holds — the files every verb on a
                // unit of its own is answered out of ([`UnitFilePrograms`]), so the reload
                // changes nothing here and succeeds. Every other verb needs a unit to be
                // performed on at all.
                return matches!(verb, DAEMON_RELOAD_VERB | DAEMON_REEXEC_VERB).then(|| {
                    written(ProgramOutcome {
                        status: SUCCESS,
                        output: Vec::new(),
                    })
                });
            };
            return self
                .services
                .control(verb, unit, now, &self.agent_host, files)
                .map(written);
        }
        if name == SERVICE_CONTROL {
            // `service <unit> <verb>`: the operands are the other way round.
            let (unit, operands, now) = invocation(arguments);
            return self
                .services
                .control(
                    operands.first().copied()?,
                    unit?,
                    now,
                    &self.agent_host,
                    files,
                )
                .map(written);
        }
        if name == APACHE_CONTROL {
            let (verb, _, now) = invocation(arguments);
            return self
                .services
                .control(verb?, APACHE_UNIT, now, &self.agent_host, files)
                .map(written);
        }
        // The CloudWatch agent's own control program, which the documented procedure hands the
        // agent's configuration to and starts it with
        // ([`super::guest_cloudwatch_agent::controlled`]).
        if name == super::guest_cloudwatch_agent::AGENT_CONTROL_PROGRAM {
            return self
                .services
                .cloudwatch_agent_control(&self.agent_host, arguments, files);
        }
        // The program that SENDS what it reads to an address of this machine, which is how a
        // program inside the guest hands a datagram to something listening in it.
        if DATAGRAM_PROGRAMS.contains(&name) {
            return self.sent_datagram(arguments, standard_input);
        }
        if ::service_common::static_web_servers::INTERPRETERS.contains(&name) {
            return self
                .services
                .serve_module(arguments, working_directory, error_stream_file)
                .map(written);
        }
        if let Some(package) = package_named(name) {
            // The server itself, invoked with no option: every other form is one this guest
            // performs nothing of.
            if !arguments.is_empty() {
                return None;
            }
            return self.services.start_daemon(package).map(written);
        }
        None
    }

    /// The services of this guest, for a program that reads what it is listening with.
    fn held(&self) -> ::std::sync::MutexGuard<'_, GuestRuntime> {
        self.services.held()
    }

    /// What the datagram sender answers for one invocation: the address it names takes what the
    /// command read on standard input ([`GuestServices::send_datagram`]).
    ///
    /// Only its DATAGRAM form is a program of this guest (`nc -u <host> <port>`, the form every
    /// documented "send a StatsD value" line is written in): a connection is not something this
    /// emulator carries, so an invocation without it is one this guest performs nothing of, and
    /// so is one naming no address.
    fn sent_datagram(
        &self,
        arguments: &[String],
        standard_input: Option<&str>,
    ) -> Option<ProgramStreams> {
        if !arguments.iter().any(|word| is_datagram_option(word)) {
            return None;
        }
        let mut operands: Vec<&String> = Vec::new();
        let mut words = arguments.iter();
        while let Some(word) = words.next() {
            if word.starts_with('-') {
                // An option whose value is the NEXT word takes that word with it, so the
                // address is read off the operands alone.
                if DATAGRAM_VALUE_OPTIONS.contains(&word.as_str()) {
                    let _ = words.next();
                }
                continue;
            }
            operands.push(word);
        }
        let [host, port] = operands.as_slice() else {
            return None;
        };
        let port: u16 = port.parse().ok()?;
        self.services
            .send_datagram(host, port, standard_input.unwrap_or_default());
        Some(ProgramStreams {
            status: SUCCESS,
            output: Vec::new(),
            errors: Vec::new(),
        })
    }

    /// One package-manager invocation: its subcommand decides what it does, and the operands
    /// after it are the packages.
    fn package_manager(
        &self,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> ProgramStreams {
        let (subcommand, packages, _) = invocation(arguments);
        match subcommand.unwrap_or_default() {
            "install" | "reinstall" | "localinstall" => self.services.install(&packages, files),
            "remove" | "erase" | "autoremove" => written(self.services.remove(&packages)),
            // A manager asked to refresh its view of what it could install changes nothing
            // about this guest: every package it has is installed by name above.
            "update" | "upgrade" | "makecache" | "clean" | "check-update" | "list" => {
                ProgramStreams {
                    status: SUCCESS,
                    output: vec!["Nothing to do.".to_string()],
                    errors: Vec::new(),
                }
            }
            // An invocation naming no subcommand at all does nothing and SAYS so, as a
            // manager that was given no command to run does — on standard error, where what a
            // program reports it could not do goes.
            "" => ProgramStreams {
                status: NO_SUCH_PACKAGE,
                output: Vec::new(),
                errors: vec!["No command given.".to_string()],
            },
            unknown => ProgramStreams {
                status: NO_SUCH_PACKAGE,
                output: Vec::new(),
                errors: vec![format!("No such command: {unknown}.")],
            },
        }
    }
}

/// What a program that writes its answer to standard OUTPUT alone came to, as the two streams
/// the session takes ([`ProgramStreams`]): the lines it wrote and the status it exited with.
fn written(outcome: ProgramOutcome) -> ProgramStreams {
    ProgramStreams {
        status: outcome.status,
        output: outcome.output,
        errors: Vec::new(),
    }
}

/// One invocation read as a verb and its operands: the words that are not OPTIONS, the first
/// of them being the verb, with `--now` reported separately because it changes what an
/// `enable` or a `disable` does.
///
/// An option carrying a value of its own (`-t <type>`) is not among the forms these programs
/// perform: an option is one word here, which is what every invocation below is written with.
fn invocation(arguments: &[String]) -> (Option<&str>, Vec<&str>, bool) {
    let now = arguments.iter().any(|word| word == "--now");
    let mut words = arguments
        .iter()
        .map(String::as_str)
        .filter(|word| !word.starts_with('-'));
    let verb = words.next();
    (verb, words.collect(), now)
}

/// What one request to a guest's own server answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestHttpResponse {
    /// The status the server answered with.
    pub status: u16,
    /// The media type of the document it served, where it served one.
    pub content_type: Option<String>,
    /// The bytes of that document.
    pub body: Vec<u8>,
}

/// The status a static server answers the document it was asked for with.
pub const GUEST_HTTP_OK: u16 = 200;

/// The status it answers a DIRECTORY holding no index document with: a server with directory
/// listing off serves nothing for one.
pub const GUEST_HTTP_FORBIDDEN: u16 = 403;

/// The status it answers a path its document root holds nothing at with.
pub const GUEST_HTTP_NOT_FOUND: u16 = 404;

/// The status it answers a method it serves no document for with.
pub const GUEST_HTTP_METHOD_NOT_ALLOWED: u16 = 405;

/// The methods a static server serves a document for: the one that asks for it, and the one
/// that asks for everything but its body.
const GET_METHOD: &str = "GET";
const HEAD_METHOD: &str = "HEAD";

/// What `server` answers for a request for `path` with `method`, out of the guest's own files.
///
/// The path is resolved under the server's document root — its segments normalised, so a
/// request cannot name anything outside that root — and the answer is the file there, the
/// directory's own [`INDEX_DOCUMENT`] for a directory that holds one, a LISTING of what that
/// directory holds for a server that lists one ([`GuestServer::lists_directories`]), and
/// otherwise the status a server with no listing answers.
#[must_use]
pub fn served_by(
    server: &GuestServer,
    files: &BTreeMap<String, String>,
    method: &str,
    path: &str,
) -> GuestHttpResponse {
    served_from(server, &HeldFiles(files), method, path)
}

/// [`served_by`] over the tree as a PROGRAM of that guest reaches it
/// ([`ProgramFiles`]) — the LIVE tree of the session a command runs in, which is how a program
/// inside the machine reaches a server of the same machine
/// ([`super::guest_http_client`]) and sees the document the command before it wrote.
///
/// The ONE reading of what a guest's static server answers, so a request made from inside the
/// machine and one forwarded to it from outside cannot be answered two ways.
#[must_use]
pub fn served_from(
    server: &GuestServer,
    files: &dyn ProgramFiles,
    method: &str,
    path: &str,
) -> GuestHttpResponse {
    let method = method.trim().to_ascii_uppercase();
    if method != GET_METHOD && method != HEAD_METHOD {
        return GuestHttpResponse {
            status: GUEST_HTTP_METHOD_NOT_ALLOWED,
            content_type: None,
            body: Vec::new(),
        };
    }
    let requested = path.split(['?', '#']).next().unwrap_or(path);
    let under = resolved_path(&server.document_root, requested);
    let (status, served) = match files.read(&under) {
        Some(contents) => (
            GUEST_HTTP_OK,
            Some((
                ::service_common::web_media_type::media_type_of_path(&under).to_string(),
                contents,
            )),
        ),
        None => {
            let index = format!("{}/{INDEX_DOCUMENT}", under.trim_end_matches('/'));
            match files.read(&index) {
                Some(contents) => (
                    GUEST_HTTP_OK,
                    Some((
                        ::service_common::web_media_type::media_type_of_path(&index).to_string(),
                        contents,
                    )),
                ),
                // A directory the root holds without an index document: a server that LISTS
                // one answers what it holds, and one that does not will not serve it. Every
                // other path the root holds nothing at.
                None if !files.entries_in(&under).is_empty() => {
                    if server.lists_directories {
                        (
                            GUEST_HTTP_OK,
                            Some((LISTING_MEDIA_TYPE.to_string(), listing(files, &under))),
                        )
                    } else {
                        (GUEST_HTTP_FORBIDDEN, None)
                    }
                }
                None => (GUEST_HTTP_NOT_FOUND, None),
            }
        }
    };
    let Some((content_type, contents)) = served else {
        return GuestHttpResponse {
            status,
            content_type: None,
            body: Vec::new(),
        };
    };
    GuestHttpResponse {
        status,
        content_type: Some(content_type),
        // A `HEAD` asks for everything about the document but its body.
        body: if method == HEAD_METHOD {
            Vec::new()
        } else {
            contents.into_bytes()
        },
    }
}

/// What one request a server of this guest ANSWERED comes to in that server's own request log:
/// the file of the machine the line goes into, and the line itself.
///
/// `None` for a server whose request log this emulator holds nowhere
/// ([`GuestServer::request_log`]) and for one whose own format this workspace does not read
/// ([`::service_common::static_web_servers::request_log_line`]) — a server logs a line for every
/// request it answers, so what is not kept is where those lines went, never whether it answered.
///
/// The ONE reading of that for this guest, so a request answered over the loopback interface and
/// one carried to this machine across the account's network are logged alike: both are requests
/// the same server answered.
#[must_use]
pub fn request_logged(
    server: &GuestServer,
    client: &str,
    method: &str,
    path: &str,
    answered: &GuestHttpResponse,
    at: ::std::time::SystemTime,
) -> Option<(String, String)> {
    let file = server.request_log.clone()?;
    let line = ::service_common::static_web_servers::request_log_line(
        &server.program,
        &::service_common::static_web_servers::AnsweredRequest {
            client,
            method,
            path,
            status: answered.status,
            at,
        },
    )?;
    Some((file, line))
}

/// ADD `line` to the file `path` of a tree a program of the guest reaches, as a log is added to:
/// the line, ended by the terminator that closes it, after everything the file already holds.
///
/// `false` is a write the tree would not take — a path it does not accept, or a write past one
/// of its bounds — which leaves the log exactly as it was.
pub fn logged_line(files: &mut dyn ProgramFiles, path: &str, line: &str) -> bool {
    let mut held = match files.read(path) {
        Some(held) => held,
        None => {
            // The server OPENS its log the first time it answers, making the directory its own
            // configuration names for it.
            if let Some((directory, _)) = path.rsplit_once('/') {
                files.make_directories(directory);
            }
            String::new()
        }
    };
    held.push_str(line);
    held.push('\n');
    files.write(path, &held)
}

/// The files an instance HOLDS, as the seam a server reads them through: the map that
/// instance's storage is kept in ([`InstanceRecord::guest_files`]), which is what a caller
/// OUTSIDE the machine serves a request out of ([`served_by`]).
///
/// Read-only: serving a request writes nothing and removes nothing, so the writing half of the
/// seam does nothing and says so.
struct HeldFiles<'a>(&'a BTreeMap<String, String>);

impl ProgramFiles for HeldFiles<'_> {
    fn read(&self, path: &str) -> Option<String> {
        self.0.get(path).cloned()
    }

    fn write(&mut self, _path: &str, _contents: &str) -> bool {
        false
    }

    fn remove(&mut self, _path: &str) -> bool {
        false
    }

    fn entries_in(&self, path: &str) -> Vec<String> {
        let under = format!("{}/", path.trim_end_matches('/'));
        let mut names: Vec<String> = Vec::new();
        for held in self.0.keys() {
            let Some(rest) = held.strip_prefix(&under) else {
                continue;
            };
            // Only what lies DIRECTLY under the directory is an entry of it: a deeper path
            // names the directory between them instead.
            let name = rest.split('/').next().unwrap_or(rest).to_string();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }
}

/// The media type a directory LISTING is served as, as the module that writes one declares
/// it.
const LISTING_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// The LISTING of the directory `path`: the document a server that lists a directory answers
/// with, naming what that directory holds — each entry once, in path order, a directory with
/// the trailing `/` a listing gives it.
///
/// The shape is the one `SimpleHTTPRequestHandler` writes: the directory's own name as the
/// title and heading, and one link per entry. Every entry is a file of the guest's own
/// storage; nothing is listed that the storage does not hold.
fn listing(files: &dyn ProgramFiles, path: &str) -> String {
    let under = format!("{}/", path.trim_end_matches('/'));
    let mut entries: Vec<String> = Vec::new();
    for name in files.entries_in(path) {
        // A DIRECTORY of that directory is named with the trailing separator a listing gives
        // one, which is what makes it a link to the listing below it.
        let entry = if files.entries_in(&format!("{under}{name}")).is_empty() {
            name
        } else {
            format!("{name}/")
        };
        if !entries.contains(&entry) {
            entries.push(entry);
        }
    }
    entries.sort();
    let title = format!("Directory listing for {under}");
    let items: String = entries
        .iter()
        .map(|entry| format!("<li><a href=\"{entry}\">{entry}</a></li>\n"))
        .collect();
    format!(
        "<!DOCTYPE HTML>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>{title}</title>\n</head>\n<body>\n<h1>{title}</h1>\n<hr>\n<ul>\n{items}\
         </ul>\n<hr>\n</body>\n</html>\n"
    )
}

/// The absolute path a request for `path` names under `root`, with its segments normalised:
/// read through the ONE resolution this workspace has for a request against a served directory
/// ([`::service_common::static_web_servers::served_path`]), which is also what the script a
/// server EXECUTES is looked up under.
fn resolved_path(root: &str, path: &str) -> String {
    ::service_common::static_web_servers::served_path(root, path)
}

impl ComAmazonawsEc2Amazonec2State {
    /// The ports the guest of the instance `instance_id` names is listening on, in order.
    ///
    /// What another service asks to learn which ports of a registered instance anything
    /// answers on — a load balancer's health check of a target reads exactly this. A READ:
    /// nothing about the instance moves.
    ///
    /// Read beside [`Self::instance_guest_listening_is_known`]: an empty answer is a guest
    /// running no server this emulator holds, which is a statement that nothing listens only
    /// for a guest whose own program this emulator performed in full.
    #[must_use]
    pub fn instance_guest_server_ports(&self, instance_id: &str) -> Vec<i32> {
        self.serving_instance(instance_id)
            .map(|instance| instance.guest_runtime.listening.keys().copied().collect())
            .unwrap_or_default()
    }

    /// Whether what the guest of the instance `instance_id` names is LISTENING on is known at
    /// all — which is what makes [`Self::instance_guest_server_ports`] the whole truth about
    /// that machine's ports rather than the part of it this emulator could read.
    ///
    /// It is known for a guest whose own program was performed here in full: what such a
    /// machine runs is what that program installed and started, and this emulator holds every
    /// one of those servers ([`GuestRuntime::listening`]) — including the empty case, a
    /// machine given no program of its own, which runs nothing and listens on nothing.
    ///
    /// It is NOT known for a guest whose program asked for a command this emulator performs
    /// nothing of ([`GuestRuntime::unperformed_program`]): a program an instance behind a load
    /// balancer runs is there to serve something, so a machine that asked for one this
    /// emulator does not have may be listening on a port no record of it names. A caller that
    /// would otherwise read "no server on that port" out of this store reads that as the
    /// silence it is.
    ///
    /// `false` for an id this store holds no SERVING instance for, whose ports are not known
    /// either: nothing of what an instance that is not up runs is held anywhere.
    #[must_use]
    pub fn instance_guest_listening_is_known(&self, instance_id: &str) -> bool {
        self.serving_instance(instance_id)
            .is_some_and(|instance| !instance.guest_runtime.unperformed_program)
    }

    /// What the guest of the instance `instance_id` names answers for a request for `path`
    /// with `method` on `port` — `None` when nothing of that guest is listening there, which
    /// is a connection that cannot be made rather than a response.
    ///
    /// The one way another service reaches a workload an instance of this account runs: a
    /// load balancer forwarding a request to a target registered as this instance serves it
    /// from here. A READ: serving a request moves nothing about the instance, exactly as it
    /// moves nothing about the load balancer that forwarded it.
    #[must_use]
    pub fn serve_instance_guest_http(
        &self,
        instance_id: &str,
        port: i32,
        method: &str,
        path: &str,
    ) -> Option<GuestHttpResponse> {
        let instance = self.serving_instance(instance_id)?;
        let server = instance.guest_runtime.listening.get(&port)?;
        Some(served_by(server, &instance.guest_files, method, path))
    }

    /// The instance whose own interface holds `address`, for a caller that reaches a workload
    /// by the address it is registered at rather than by the instance's id.
    #[must_use]
    pub fn instance_id_at_address(&self, address: &str) -> Option<String> {
        let address = address.trim();
        if address.is_empty() {
            return None;
        }
        self.instances
            .values()
            .find(|instance| {
                instance.private_ip == address || instance.public_ip.as_deref() == Some(address)
            })
            .map(|instance| instance.instance_id.clone())
    }

    /// The instance `instance_id` names, where it has a guest that can answer at all: it is
    /// running and its operating system has come up.
    fn serving_instance(&self, instance_id: &str) -> Option<&InstanceRecord> {
        self.instances.get(instance_id).filter(|instance| {
            instance.state == InstanceStateName::Running && !instance.boots.is_empty()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a web server package names the same server however its name is written, and a
    /// name no package of this guest carries names none.
    #[test]
    fn a_package_name_names_the_server_the_distribution_ships() {
        // (the name, the package it names)
        let rows: &[(&str, Option<&str>)] = &[
            ("httpd", Some("httpd")),
            ("httpd.service", Some("httpd")),
            ("httpd24", Some("httpd")),
            ("nginx", Some("nginx")),
            ("nginx1", Some("nginx")),
            ("apache2", Some("apache2")),
            ("  nginx  ", Some("nginx")),
            ("httpdx", None),
            ("mariadb", None),
            ("", None),
        ];
        for (name, expected) in rows {
            let named = package_named(name).map(|package| package.name);
            assert_eq!(
                named, *expected,
                "case {name:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: what a server answers is the file its document root holds for the request's
    /// path — the root's own index document for the root itself — and the status a static
    /// server answers when the root holds nothing there; nothing outside the root can be
    /// named.
    #[test]
    fn a_server_answers_out_of_its_document_root() {
        let server = GuestServer {
            program: "httpd".to_string(),
            port: 80,
            document_root: "/var/www/html".to_string(),
            lists_directories: false,
            request_log: None,
        };
        let files: BTreeMap<String, String> = [
            ("/var/www/html/index.html", "<h1>root</h1>"),
            ("/var/www/html/health.txt", "ok"),
            ("/var/www/html/deeper/page.html", "deep"),
            ("/etc/not-under-the-root", "not served"),
        ]
        .into_iter()
        .map(|(path, contents)| (path.to_string(), contents.to_string()))
        .collect();
        /// One request a row makes of that server, and what it must answer.
        struct Asked {
            case: &'static str,
            method: &'static str,
            path: &'static str,
            status: u16,
            body: &'static str,
            content_type: Option<&'static str>,
        }
        let rows: &[Asked] = &[
            Asked {
                case: "the root",
                method: "GET",
                path: "/",
                status: GUEST_HTTP_OK,
                body: "<h1>root</h1>",
                content_type: Some("text/html"),
            },
            Asked {
                case: "a file by name",
                method: "GET",
                path: "/health.txt",
                status: GUEST_HTTP_OK,
                body: "ok",
                content_type: Some("text/plain"),
            },
            Asked {
                case: "a file in a subdirectory",
                method: "GET",
                path: "/deeper/page.html",
                status: GUEST_HTTP_OK,
                body: "deep",
                content_type: Some("text/html"),
            },
            Asked {
                case: "a query string, which names no file",
                method: "GET",
                path: "/health.txt?v=2",
                status: GUEST_HTTP_OK,
                body: "ok",
                content_type: Some("text/plain"),
            },
            Asked {
                case: "the body of a HEAD is empty",
                method: "HEAD",
                path: "/health.txt",
                status: GUEST_HTTP_OK,
                body: "",
                content_type: Some("text/plain"),
            },
            Asked {
                case: "a directory with no index document",
                method: "GET",
                path: "/deeper/",
                status: GUEST_HTTP_FORBIDDEN,
                body: "",
                content_type: None,
            },
            Asked {
                case: "a path the root holds nothing at",
                method: "GET",
                path: "/missing.html",
                status: GUEST_HTTP_NOT_FOUND,
                body: "",
                content_type: None,
            },
            Asked {
                case: "a path walking above the root",
                method: "GET",
                path: "/../../etc/not-under-the-root",
                status: GUEST_HTTP_NOT_FOUND,
                body: "",
                content_type: None,
            },
            Asked {
                case: "a method a static server does not serve",
                method: "POST",
                path: "/",
                status: GUEST_HTTP_METHOD_NOT_ALLOWED,
                body: "",
                content_type: None,
            },
        ];
        for Asked {
            case,
            method,
            path,
            status,
            body,
            content_type,
        } in rows
        {
            let answered = served_by(&server, &files, method, path);
            assert_eq!(
                answered.status, *status,
                "case {case:?}: expected status {status}, got {}",
                answered.status
            );
            assert_eq!(
                String::from_utf8_lossy(&answered.body),
                *body,
                "case {case:?}: expected body {body:?}, got {:?}",
                String::from_utf8_lossy(&answered.body)
            );
            assert_eq!(
                answered.content_type.as_deref(),
                *content_type,
                "case {case:?}: expected content type {content_type:?}, got {:?}",
                answered.content_type
            );
        }
    }

    /// RULE: a server that LISTS a directory answers one holding no index document with what
    /// that directory holds, and a server that does not list one serves nothing for it.
    #[test]
    fn a_directory_with_no_index_is_listed_only_by_a_server_that_lists_one() {
        let files: BTreeMap<String, String> = [
            ("/srv/site/notes.txt", "notes"),
            ("/srv/site/deeper/page.html", "deep"),
        ]
        .into_iter()
        .map(|(path, contents)| (path.to_string(), contents.to_string()))
        .collect();
        let listing_server = GuestServer {
            program: "http.server".to_string(),
            port: 8000,
            document_root: "/srv/site".to_string(),
            lists_directories: true,
            request_log: None,
        };
        let answered = served_by(&listing_server, &files, "GET", "/");
        assert_eq!(
            answered.status, GUEST_HTTP_OK,
            "expected a listing server to answer the directory, got {}",
            answered.status
        );
        let body = String::from_utf8_lossy(&answered.body).into_owned();
        for entry in ["notes.txt", "deeper/"] {
            assert!(
                body.contains(entry),
                "expected the listing to name {entry:?}, got {body:?}"
            );
        }
        assert_eq!(
            answered.content_type.as_deref(),
            Some(LISTING_MEDIA_TYPE),
            "expected the listing's own media type, got {:?}",
            answered.content_type
        );

        let quiet_server = GuestServer {
            lists_directories: false,
            ..listing_server
        };
        let answered = served_by(&quiet_server, &files, "GET", "/");
        assert_eq!(
            answered.status, GUEST_HTTP_FORBIDDEN,
            "expected a server that lists no directory to serve nothing for one, got {}",
            answered.status
        );
    }

    /// RULE: what a guest has installed and enabled survives a boot and what was listening
    /// does not — the init system starts the enabled units again, and nothing else.
    #[test]
    fn a_boot_starts_the_enabled_units_and_nothing_else() {
        let mut runtime = GuestRuntime::default();
        runtime.installed.insert("httpd".to_string());
        runtime.installed.insert("nginx".to_string());
        runtime.enabled.insert("httpd".to_string());
        runtime.listen("nginx", 80, "/usr/share/nginx/html", false, None);
        let restarted = runtime.restarted();
        assert_eq!(
            restarted.installed, runtime.installed,
            "expected the installed packages to survive the boot, got {:?}",
            restarted.installed
        );
        let listening: Vec<&str> = restarted
            .listening
            .values()
            .map(|server| server.program.as_str())
            .collect();
        assert_eq!(
            listening,
            ["httpd"],
            "expected only the enabled unit to be listening, got {listening:?}"
        );
        let server = restarted
            .listening
            .get(&80)
            .expect("the enabled unit listens on its own port");
        assert_eq!(
            server.document_root, "/var/www/html",
            "expected the package's own document root, got {:?}",
            server.document_root
        );
    }
}
