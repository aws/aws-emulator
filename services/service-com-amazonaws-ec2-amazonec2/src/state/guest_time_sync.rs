// SPDX-License-Identifier: CC0-1.0

//! The TIME SOURCE one instance's guest synchronises its clock to, and the program it reports
//! that synchronisation with.
//!
//! # Why a guest needs this
//!
//! Everything a machine stamps is read against its clock: a script writes the window its work
//! happened in ([`super::guest_clock`]), a client then asks for the datapoints of exactly that
//! window, and a certificate, a signature or a signed request the machine makes is accepted only
//! while its clock agrees with the service's. So the first thing asked of a freshly launched
//! instance is whether its clock is SYNCHRONISED, and to WHAT — the client reads the machine's own
//! NTP client for it, because only the machine can say which source it selected. A guest whose
//! client answers nothing leaves "the clock is right" indistinguishable from "the clock was never
//! set", and every stamp that machine writes unverifiable.
//!
//! # What is real here
//!
//! The source is the one every instance has without configuring anything: the link-local
//! endpoint of the Amazon Time Sync Service ([`TIME_SYNC_ADDRESS`]), which the configuration the
//! current Amazon Linux images ship names as the client's server and which an instance reaches
//! through its own hypervisor rather than over the network — which is why no route, no security
//! group and no DHCP option is involved in reaching it, and why a machine with no egress at all
//! is still synchronised.
//!
//! What that endpoint serves is the clock every instant of this emulator is read off, and the
//! clock the guest reads is that same clock ([`super::guest_clock`]). The two are therefore not
//! two clocks compared by a measurement: they are ONE clock, so the offset, the skew and the
//! estimated error the client reports between them are zero rather than a figure made up to look
//! measured, and the client is synchronised from the moment the machine's operating system is up.
//! The REFERENCE ID is derived from the source's own address, the sample instants from how long
//! this boot has been up ([`super::guest_console::GUEST_UPTIME_PATH`]) and the poll interval the
//! shipped configuration states ([`POLL_EXPONENT`]), so a program that asks twice in one boot
//! reads a moving last exchange rather than a constant.
//!
//! The daemon is a unit the image ships ENABLED, like the machine's secure-shell daemon
//! ([`super::guest_sockets::SSH_DAEMON`]): it is running from the moment the init system came up,
//! and a program of the guest that stops it leaves the client with no daemon to ask — which is
//! what the client itself reports for that ([`CANNOT_TALK_TO_DAEMON`]), rather than a
//! synchronisation nothing stands behind.
//!
//! The program is a program OF THE GUEST, performed by the same bounded, in-process shell session
//! the guest's own boot script runs in ([`super::guest_console`]): it starts no process, opens no
//! socket and reaches no path of the host. An invocation asking for something this guest reports
//! nothing of — another command of that client, an option it does not read, a daemon on another
//! machine — answers as a command that could not be run.

use ::std::time::{Duration, SystemTime};

use ::chrono::{DateTime, Utc};
use ::service_common::posix_shell_session::{
    program_option_value, EnvironmentPrograms, ProgramFiles, ProgramInvocation, ProgramOutcome,
    ProgramStreams,
};

use super::guest_console::GUEST_UPTIME_PATH;
use super::guest_services::GuestServices;

/// The address the Amazon Time Sync Service answers an instance's NTP client at: "the Amazon
/// Time Sync Service is available through NTP at the `169.254.169.123` IPv4 address … for any
/// instance running in a VPC" (the EC2 documentation of an instance's clock), which is also the
/// address the `ntp-servers` DHCP option's documentation names as the service's own.
///
/// It is LINK-LOCAL: an instance reaches it through its own hypervisor, so nothing about the
/// network it is on decides whether its clock can be set.
pub const TIME_SYNC_ADDRESS: &str = "169.254.169.123";

/// The NTP daemon the current Amazon Linux images ship INSTALLED and ENABLED, which is what
/// holds the machine's clock on that source — a unit of the image, exactly like the machine's
/// secure-shell daemon ([`super::guest_sockets::SSH_DAEMON`]), so it is running from the moment
/// the init system of the machine has come up.
pub const NTP_DAEMON: &str = "chronyd";

/// The program a guest reports that daemon's synchronisation with, which is the daemon's own
/// control client.
pub const NTP_CLIENT_PROGRAM: &str = "chronyc";

/// The base-two LOGARITHM of the seconds between two exchanges with the source, which is what
/// the shipped configuration states for it (`minpoll 4 maxpoll 4`, so the interval is fixed at
/// this one) and what the client reports in its `Poll` column.
pub const POLL_EXPONENT: u32 = 4;

/// The STRATUM of the source: it serves the clock this whole emulator is read off, which is a
/// reference clock rather than another server's time.
///
/// CHOSEN, the way the facts a guest reads about its own machine that no API publishes are
/// ([`super::guest_console::DEFAULT_KERNEL_RELEASE`]): the service's own stratum is not a value
/// any EC2 API reports, and this emulator serves the time itself.
pub const SOURCE_STRATUM: u32 = 1;

/// What a client synchronised to that source is: one step further from the reference clock,
/// which is what a stratum IS.
const SYNCHRONISED_STRATUM: u32 = SOURCE_STRATUM + 1;

/// The reachability register of a source every poll has been answered by, which is the register
/// full — eight exchanges, eight answers — as the client prints it (octal).
const REACHABLE: u32 = 0o377;

/// What the client writes when the daemon it controls is not running: "506 Cannot talk to
/// daemon", the daemon-unreachable reply of its own protocol, written on standard error.
pub const CANNOT_TALK_TO_DAEMON: &str = "506 Cannot talk to daemon";

/// The status a program of this guest exits with when it did what it was asked.
const SUCCESS: i32 = 0;

/// The status the client exits with when it could not ask the daemon at all.
const NOT_ANSWERED: i32 = 1;

/// The client's command that waits until the clock is synchronised, and the most words it
/// carries: "waitsync \[max-tries \[max-correction \[max-skew \[interval\]\]\]\]".
const WAIT_COMMAND: &str = "waitsync";
const WAIT_COMMAND_WORDS: usize = 4;

/// Its command that reports the SYSTEM clock: "tracking — display system time information".
const TRACKING_COMMAND: &str = "tracking";

/// Its command that reports the SOURCES: "sources — display information about current sources".
const SOURCES_COMMAND: &str = "sources";

/// Its command that counts how many of them are online: "activity — check how many NTP sources
/// are online/offline".
const ACTIVITY_COMMAND: &str = "activity";

/// The options the two reporting commands above take, neither of which changes which sources
/// this machine has: `-a` asks for the sources that do not serve time as well (this machine has
/// none), and `-v` writes a legend of the columns above the same table.
const REPORT_OPTIONS: &[&str] = &["-a", "-v"];

/// The client's own options that change nothing about what this guest answers: whether an
/// address is printed numerically or resolved (this emulator publishes no name for the source,
/// so either way it is the address), which address family is asked for, and whether the client
/// writes its own debugging.
const IGNORED_OPTIONS: &[&str] = &["-n", "-N", "-4", "-6", "-d", "-a"];

/// The client's option that makes each remaining word a command of its own, rather than all of
/// them one command: "-m — allow multiple commands to be specified on the command line".
const MULTIPLE_COMMANDS_OPTION: &str = "-m";

/// Its options naming WHICH daemon to control: the host it runs on, and the port it listens for
/// control messages on.
const HOST_OPTIONS: &[&str] = &["-h"];
const PORT_OPTIONS: &[&str] = &["-p"];

/// The hosts that name the daemon of the machine the program is running ON, which is the only
/// daemon this guest's client reaches: its own loopback interface, by address or by the name
/// every machine resolves to it.
const OWN_DAEMON_HOSTS: &[&str] = &["localhost", "127.0.0.1", "::1"];

/// The offset and the estimated error the client reports for a source whose clock IS the clock
/// being read: none at all, written in the units the client writes a figure that small in.
const NO_OFFSET: &str = "+0ns";
const NO_ERROR: &str = "0ns";

/// The programs a guest reports its clock's synchronisation with, for a session that runs a
/// program of that guest.
///
/// `services` is the init record of the machine the session runs on: whether the daemon the
/// client controls is running is a fact of that record
/// ([`super::guest_services::GuestRuntime::stopped`]).
#[must_use]
pub fn time_sync_programs(services: &GuestServices) -> Box<dyn EnvironmentPrograms> {
    Box::new(TimeSyncPrograms {
        services: services.clone(),
    })
}

/// The REFERENCE ID of the source at `address`: the four bytes of that address, as the client
/// prints a reference id (upper-case hexadecimal).
///
/// Derived from the address rather than stored beside it, so the id the client reports and the
/// source it reports can never name two different servers. The address is read by the standard
/// library's own IPv4 parser rather than by anything written here, so a value that is no IPv4
/// address answers no id at all — which is a source this guest reports nothing of.
#[must_use]
pub fn reference_id(address: &str) -> Option<String> {
    let parsed: ::std::net::Ipv4Addr = address.trim().parse().ok()?;
    Some(
        parsed
            .octets()
            .iter()
            .map(|octet| format!("{octet:02X}"))
            .collect(),
    )
}

/// The time-sync programs of one machine's guest.
///
/// It holds the machine's init record and nothing else — no store guard, no engine and no host
/// handle is reachable from a program.
#[derive(Debug)]
struct TimeSyncPrograms {
    /// The init record of the machine, which is where whether the daemon is running lives.
    services: GuestServices,
}

impl EnvironmentPrograms for TimeSyncPrograms {
    /// The client's reporting commands, answered on standard output alone — the form every
    /// caller that does not read a diagnostic asks.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let streams = self.performed(name, arguments, files)?;
        Some(ProgramOutcome {
            status: streams.status,
            output: streams.output,
        })
    }

    /// The form the session asks, answered on BOTH streams: the client writes what it could not
    /// ask the daemon on standard error, the way it does on a machine.
    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        self.performed(invocation.name, invocation.arguments, files)
    }
}

impl TimeSyncPrograms {
    /// What one invocation of the client answers, or `None` for one this guest performs nothing
    /// of.
    ///
    /// A program named by its absolute path is the same program, as a shell resolving a name on
    /// `PATH` finds.
    fn performed(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        if name.rsplit('/').next().unwrap_or(name) != NTP_CLIENT_PROGRAM {
            return None;
        }
        let asked = Asked::read(arguments)?;
        // A machine whose daemon a program of its own guest stopped has nothing for the client
        // to ask, which is what the client says rather than a reading nothing took.
        if self.services.held().stopped.contains(NTP_DAEMON) {
            return Some(ProgramStreams {
                status: NOT_ANSWERED,
                output: Vec::new(),
                errors: vec![CANNOT_TALK_TO_DAEMON.to_string()],
            });
        }
        let reading = Reading::taken(files, SystemTime::now());
        let mut output = Vec::new();
        for command in &asked.commands {
            output.extend(reading.written(command)?);
        }
        Some(ProgramStreams {
            status: SUCCESS,
            output,
            errors: Vec::new(),
        })
    }
}

/// What ONE invocation of the client asks for: the commands it carries, in the order it carries
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    /// Each command as its own words: the whole of the command line for the usual invocation,
    /// and one per word for an invocation carrying several ([`MULTIPLE_COMMANDS_OPTION`]).
    commands: Vec<Vec<String>>,
}

impl Asked {
    /// What `arguments` ask for, or `None` for an invocation this guest performs nothing of: an
    /// option the client has that this guest reads nothing of, a daemon on another machine, or
    /// no command at all — the client's INTERACTIVE form, which has no session to read from
    /// here.
    fn read(arguments: &[String]) -> Option<Self> {
        let mut words = arguments.iter();
        let mut multiple = false;
        let mut operands: Vec<String> = Vec::new();
        while let Some(word) = words.next() {
            if !operands.is_empty() || !word.starts_with('-') {
                operands.push(word.clone());
                continue;
            }
            if IGNORED_OPTIONS.contains(&word.as_str()) {
                continue;
            }
            if word == MULTIPLE_COMMANDS_OPTION {
                multiple = true;
                continue;
            }
            if let Some(named) = program_option_value(word, &mut words, HOST_OPTIONS) {
                // The daemon of ANOTHER machine is not this guest's to report on.
                let named = named?;
                if !OWN_DAEMON_HOSTS.contains(&named.trim()) {
                    return None;
                }
                continue;
            }
            if let Some(named) = program_option_value(word, &mut words, PORT_OPTIONS) {
                // The port the local daemon listens for control messages on: a number is read,
                // and the daemon asked is the same daemon either way.
                named?.trim().parse::<u16>().ok()?;
                continue;
            }
            return None;
        }
        if operands.is_empty() {
            return None;
        }
        let commands = if multiple {
            // Each word is a command LINE of its own, so one carrying its own operands is read
            // as the words it is written out of.
            operands
                .iter()
                .map(|command| {
                    command
                        .split_whitespace()
                        .map(ToString::to_string)
                        .collect::<Vec<String>>()
                })
                .filter(|command| !command.is_empty())
                .collect()
        } else {
            vec![operands]
        };
        (!commands.is_empty()).then_some(Self { commands })
    }
}

/// The READING one invocation of the client answers out of: the instant it ran at, and how long
/// ago the client last exchanged with the source.
#[derive(Debug, Clone, Copy)]
struct Reading {
    /// The instant the program ran, which is the clock the source serves.
    now: SystemTime,
    /// The seconds since the client's last exchange with the source: the span this boot has been
    /// up, taken modulo the interval between two exchanges ([`POLL_EXPONENT`]), so a program
    /// asking later in the same boot reads a different one.
    since_exchange: u64,
}

impl Reading {
    /// The reading taken at `now` on a machine whose published uptime is in `files`.
    ///
    /// A machine publishing no uptime at all has no boot to count the exchanges of, which reads
    /// as the exchange having just happened — the state a client that has only just come up is
    /// in.
    fn taken(files: &dyn ProgramFiles, now: SystemTime) -> Self {
        let up = files
            .read(GUEST_UPTIME_PATH)
            .and_then(|published| published_seconds(&published))
            .unwrap_or(0);
        Self {
            now,
            since_exchange: up % Self::poll_seconds().max(1),
        }
    }

    /// The seconds between two exchanges with the source, which is what the poll exponent states.
    fn poll_seconds() -> u64 {
        1_u64 << POLL_EXPONENT
    }

    /// The instant of that last exchange, which is what the client reports as its reference time.
    fn exchanged_at(self) -> SystemTime {
        self.now
            .checked_sub(Duration::from_secs(self.since_exchange))
            .unwrap_or(self.now)
    }

    /// The lines ONE command of the client writes, or `None` for a command this guest reports
    /// nothing of.
    fn written(self, command: &[String]) -> Option<Vec<String>> {
        let (verb, words) = command.split_first()?;
        match verb.as_str() {
            WAIT_COMMAND => self.waited(words),
            TRACKING_COMMAND => words.is_empty().then(|| self.tracking()).flatten(),
            SOURCES_COMMAND => Self::reports_on(words).then(|| self.sources()),
            ACTIVITY_COMMAND => words.is_empty().then(Self::activity),
            // Every other command of that client is one this guest reports nothing of.
            _ => None,
        }
    }

    /// Whether `words` are options the reporting commands take ([`REPORT_OPTIONS`]).
    fn reports_on(words: &[String]) -> bool {
        words
            .iter()
            .all(|word| REPORT_OPTIONS.contains(&word.as_str()))
    }

    /// What the client writes for the command that WAITS for synchronisation.
    ///
    /// The clock the guest reads IS the clock the source serves, so the client is synchronised on
    /// its first try, within any correction and any skew the invocation named — which is the one
    /// line it writes before exiting as a client that reached synchronisation does.
    ///
    /// The words are the four the command takes, each a number of tries, seconds or parts per
    /// million; an invocation carrying something else is one this guest performs nothing of.
    fn waited(self, words: &[String]) -> Option<Vec<String>> {
        if words.len() > WAIT_COMMAND_WORDS {
            return None;
        }
        for word in words {
            word.parse::<f64>().ok().filter(|value| value.is_finite())?;
        }
        Some(vec![format!(
            "try: 1, refid: {refid}, correction: 0.000000000, skew: 0.000",
            refid = reference_id(TIME_SYNC_ADDRESS)?
        )])
    }

    /// What the client writes for the command that reports the SYSTEM clock: the source it is
    /// locked onto, the stratum that puts this machine at, the instant of the last exchange, and
    /// the offsets between the two clocks — which are one clock, so every figure of the
    /// difference is zero.
    fn tracking(self) -> Option<Vec<String>> {
        let members = [
            (
                "Reference ID",
                format!(
                    "{refid} ({TIME_SYNC_ADDRESS})",
                    refid = reference_id(TIME_SYNC_ADDRESS)?
                ),
            ),
            ("Stratum", SYNCHRONISED_STRATUM.to_string()),
            (
                "Ref time (UTC)",
                DateTime::<Utc>::from(self.exchanged_at())
                    .format("%a %b %d %H:%M:%S %Y")
                    .to_string(),
            ),
            (
                "System time",
                "0.000000000 seconds fast of NTP time".to_string(),
            ),
            ("Last offset", "+0.000000000 seconds".to_string()),
            ("RMS offset", "0.000000000 seconds".to_string()),
            ("Frequency", "0.000 ppm fast".to_string()),
            ("Residual freq", "+0.000 ppm".to_string()),
            ("Skew", "0.000 ppm".to_string()),
            ("Root delay", "0.000000000 seconds".to_string()),
            ("Root dispersion", "0.000000000 seconds".to_string()),
            (
                "Update interval",
                format!("{interval}.0 seconds", interval = Self::poll_seconds()),
            ),
            ("Leap status", "Normal".to_string()),
        ];
        Some(
            members
                .into_iter()
                .map(|(member, value)| format!("{member:<16}: {value}"))
                .collect(),
        )
    }

    /// What the client writes for the command that reports the SOURCES: its own column header,
    /// and one row for the source this machine has.
    ///
    /// The row's mode is a server, its state the one the client SELECTED (`*`), and its figures
    /// are read off the machine: the source's stratum, the interval the configuration fixes, a
    /// reachability register every exchange of which was answered, and the seconds since the
    /// last of them.
    fn sources(self) -> Vec<String> {
        let sample = format!("{NO_OFFSET:>7}[{NO_OFFSET:>7}] +/- {NO_ERROR:>6}");
        vec![
            "MS Name/IP address         Stratum Poll Reach LastRx Last sample".to_string(),
            "=".repeat(79),
            format!(
                "^* {TIME_SYNC_ADDRESS:<27}  {SOURCE_STRATUM:>2}  {POLL_EXPONENT:>2}   \
                 {REACHABLE:03o}  {since:>4}  {sample}",
                since = self.since_exchange
            ),
        ]
    }

    /// What the client writes for the command that COUNTS the sources: the source this machine
    /// has is online, and it has no other.
    fn activity() -> Vec<String> {
        vec![
            "200 OK".to_string(),
            "1 sources online".to_string(),
            "0 sources offline".to_string(),
            "0 sources doing burst (return to online)".to_string(),
            "0 sources doing burst (return to offline)".to_string(),
            "0 sources with unknown address".to_string(),
        ]
    }
}

/// The WHOLE seconds the kernel's own uptime file states this boot has been up: its first
/// field, which is "the uptime of the system (including time spent in suspend)"
/// ([`GUEST_UPTIME_PATH`]), read without its fraction.
///
/// `None` for contents that state no such span, which is what a machine publishing none of it
/// leaves.
fn published_seconds(published: &str) -> Option<u64> {
    let field = published.split_whitespace().next()?;
    field
        .split_once('.')
        .map_or(field, |(whole, _fraction)| whole)
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree holding exactly what the kernel publishes about one boot's uptime, which is what
    /// the sample instants are derived from.
    struct PublishedUptime(Option<String>);

    impl ProgramFiles for PublishedUptime {
        fn read(&self, path: &str) -> Option<String> {
            (path == GUEST_UPTIME_PATH)
                .then(|| self.0.clone())
                .flatten()
        }

        fn write(&mut self, _path: &str, _contents: &str) -> bool {
            false
        }

        fn remove(&mut self, _path: &str) -> bool {
            false
        }
    }

    /// `asked` as the argument vector a command line hands this program.
    fn words(asked: &[&str]) -> Vec<String> {
        asked.iter().map(|word| (*word).to_string()).collect()
    }

    /// The programs of a machine whose daemon is running, beside the tree the uptime `published`
    /// is in.
    fn running(published: Option<&str>) -> (Box<dyn EnvironmentPrograms>, PublishedUptime) {
        let services = GuestServices::default();
        (
            time_sync_programs(&services),
            PublishedUptime(published.map(ToString::to_string)),
        )
    }

    /// RULE: the client reports the link-local time source as the one it is locked onto, and
    /// reports the clock as synchronised to it — over the forms a script asks it in.
    #[test]
    fn the_client_reports_the_link_local_source_as_the_one_it_selected() {
        let (programs, mut files) = running(Some("41.00 82.00\n"));
        // (case, the name the command line carried, its words, text every answer must carry)
        let rows: [(&str, &str, &[&str], &[&str]); 7] = [
            (
                "the wait for synchronisation",
                NTP_CLIENT_PROGRAM,
                &["waitsync", "10", "0.1"],
                &["try: 1", "A9FEA97B"],
            ),
            (
                "the wait with no bound at all",
                NTP_CLIENT_PROGRAM,
                &["waitsync"],
                &["try: 1"],
            ),
            (
                "the sources table",
                NTP_CLIENT_PROGRAM,
                &["sources"],
                &["MS Name/IP address", "^* 169.254.169.123"],
            ),
            (
                "the sources table, addresses printed numerically, by the program's path",
                "/usr/bin/chronyc",
                &["-n", "sources"],
                &["^* 169.254.169.123"],
            ),
            (
                "the sources table with its legend asked for",
                NTP_CLIENT_PROGRAM,
                &["sources", "-v"],
                &["^* 169.254.169.123"],
            ),
            (
                "the system clock",
                NTP_CLIENT_PROGRAM,
                &["tracking"],
                &[
                    "Reference ID    : A9FEA97B (169.254.169.123)",
                    "Stratum         : 2",
                    "Leap status     : Normal",
                ],
            ),
            (
                "the count of sources",
                NTP_CLIENT_PROGRAM,
                &["activity"],
                &["1 sources online", "0 sources offline"],
            ),
        ];
        for (case, name, asked, carried) in rows {
            let answered = programs
                .run(name, &words(asked), &mut files)
                .unwrap_or_else(|| panic!("case {case:?}: the guest must perform this invocation"));
            assert_eq!(
                answered.status, SUCCESS,
                "case {case:?}: a client that reached the daemon succeeded, got {answered:?}"
            );
            let written = answered.output.join("\n");
            for wanted in carried {
                assert!(
                    written.contains(wanted),
                    "case {case:?}: expected {wanted:?} in what the client wrote, got {written:?}"
                );
            }
        }
    }

    /// RULE: the instant of the last exchange is derived from how long THIS boot has been up and
    /// the interval the configuration fixes — not a value stored once.
    #[test]
    fn the_last_exchange_is_derived_from_the_boot_s_own_uptime() {
        // (case, the uptime the kernel publishes, the seconds since the last exchange)
        let rows: [(&str, Option<&str>, u64); 6] = [
            ("a boot that has just come up", Some("0.00 0.00\n"), 0),
            ("part way to the first poll", Some("5.40 10.80\n"), 5),
            ("exactly on a poll", Some("16.00 32.00\n"), 0),
            ("past several polls", Some("100.50 201.00\n"), 4),
            ("a very long boot", Some("864000.00 1728000.00\n"), 0),
            ("a machine publishing none", None, 0),
        ];
        for (case, published, expected) in rows {
            let (programs, mut files) = running(published);
            let answered = programs
                .run(NTP_CLIENT_PROGRAM, &words(&["sources"]), &mut files)
                .unwrap_or_else(|| panic!("case {case:?}: the guest must report its sources"));
            let row = answered
                .output
                .last()
                .unwrap_or_else(|| panic!("case {case:?}: expected a row for the source"));
            let fields: Vec<&str> = row.split_whitespace().collect();
            // The row is `^* <address> <stratum> <poll> <reach> <lastrx> <sample…>`.
            let since = fields
                .get(5)
                .and_then(|field| field.parse::<u64>().ok())
                .unwrap_or_else(|| panic!("case {case:?}: expected a last-exchange field in {row:?}"));
            assert_eq!(
                since, expected,
                "case {case:?}: expected {expected} seconds since the last exchange, got \
                 {since} in {row:?}"
            );
            // The reference time the client reports is that same instant, so it is never ahead
            // of now and never further back than one interval.
            let tracking = programs
                .run(NTP_CLIENT_PROGRAM, &words(&["tracking"]), &mut files)
                .unwrap_or_else(|| panic!("case {case:?}: the guest must report its clock"))
                .output
                .join("\n");
            assert!(
                tracking.contains("Update interval : 16.0 seconds"),
                "case {case:?}: the interval is the one the configuration fixes, got {tracking:?}"
            );
        }
    }

    /// RULE: the reference id is the four bytes of the source's own address, and a value that is
    /// no such address is a source this guest reports nothing of.
    #[test]
    fn the_reference_id_is_the_source_s_address() {
        // (case, the address, the id the client prints for it)
        let rows: [(&str, &str, Option<&str>); 5] = [
            (
                "the link-local time source",
                TIME_SYNC_ADDRESS,
                Some("A9FEA97B"),
            ),
            ("a source on a private address", "10.0.0.2", Some("0A000002")),
            (
                "the broadcast address",
                "255.255.255.255",
                Some("FFFFFFFF"),
            ),
            ("an octet past a byte", "169.254.169.300", None),
            ("a value that is no address at all", "time.example", None),
        ];
        for (case, address, expected) in rows {
            let id = reference_id(address);
            assert_eq!(
                id.as_deref(),
                expected,
                "case {case:?}: expected the id {expected:?}, got {id:?}"
            );
        }
    }

    /// RULE: a client whose daemon a program of the guest stopped reports that it cannot ask it,
    /// rather than a synchronisation nothing stands behind.
    #[test]
    fn a_stopped_daemon_leaves_the_client_with_nothing_to_ask() {
        let services = GuestServices::default();
        let programs = time_sync_programs(&services);
        let mut files = PublishedUptime(Some("12.00 24.00\n".to_string()));
        services.held().stopped.insert(NTP_DAEMON.to_string());
        for case in [WAIT_COMMAND, TRACKING_COMMAND, SOURCES_COMMAND] {
            let invocation = ProgramInvocation {
                name: NTP_CLIENT_PROGRAM,
                arguments: &words(&[case]),
                standard_input: None,
                working_directory: "/",
                environment: &::std::collections::BTreeMap::new(),
                error_stream_file: None,
            };
            let answered = programs
                .run_invocation(&invocation, &mut files)
                .unwrap_or_else(|| panic!("case {case:?}: the client itself still runs"));
            assert_eq!(
                answered.status, NOT_ANSWERED,
                "case {case:?}: expected the status of a client that reached no daemon, got \
                 {answered:?}"
            );
            assert!(
                answered.output.is_empty()
                    && answered.errors == vec![CANNOT_TALK_TO_DAEMON.to_string()],
                "case {case:?}: expected {CANNOT_TALK_TO_DAEMON:?} on standard error and nothing \
                 on standard output, got {answered:?}"
            );
        }
    }

    /// RULE: an invocation this guest reports nothing of performs nothing, rather than answering
    /// a reading nothing took.
    #[test]
    fn an_invocation_this_guest_reports_nothing_of_performs_nothing() {
        let (programs, mut files) = running(Some("12.00 24.00\n"));
        // (case, the name the command line carried, its words)
        let rows: [(&str, &str, &[&str]); 8] = [
            ("another program entirely", "chrony", &["sources"]),
            ("a command of the client this guest has no reading of", NTP_CLIENT_PROGRAM, &["dump"]),
            ("no command at all, which is its interactive form", NTP_CLIENT_PROGRAM, &[]),
            ("an option it reads nothing of", NTP_CLIENT_PROGRAM, &["-c", "sources"]),
            ("the daemon of another machine", NTP_CLIENT_PROGRAM, &["-h", "10.0.0.9", "sources"]),
            ("a control port that is no port", NTP_CLIENT_PROGRAM, &["-p", "none", "sources"]),
            ("the clock report with an operand", NTP_CLIENT_PROGRAM, &["tracking", "all"]),
            ("the wait with a bound that is no number", NTP_CLIENT_PROGRAM, &["waitsync", "soon"]),
        ];
        for (case, name, asked) in rows {
            let answered = programs.run(name, &words(asked), &mut files);
            assert!(
                answered.is_none(),
                "case {case:?}: expected nothing to be performed of it, got {answered:?}"
            );
        }
    }

    /// RULE: one invocation carrying several commands answers each of them, in order.
    #[test]
    fn several_commands_in_one_invocation_are_each_answered() {
        let (programs, mut files) = running(Some("20.00 40.00\n"));
        let answered = programs
            .run(
                NTP_CLIENT_PROGRAM,
                &words(&["-m", "tracking", "activity"]),
                &mut files,
            )
            .expect("the guest must perform an invocation carrying several commands");
        let written = answered.output.join("\n");
        for wanted in ["Reference ID    : A9FEA97B", "1 sources online"] {
            assert!(
                written.contains(wanted),
                "expected {wanted:?} among what the client wrote, got {written:?}"
            );
        }
    }
}
