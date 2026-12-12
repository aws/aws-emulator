// SPDX-License-Identifier: CC0-1.0

//! The CONSTANTS, the small types and the free functions a shell session reads its grammar and
//! its diagnostics with.
//!
//! Split out of the session's own module so each file groups one concern and the module root
//! stays inside this project's own length limit: every item here is exactly as it was written
//! there, and the session's parent module re-exports them, so every path that named one of them
//! still resolves. No behaviour is stated here that was not stated there.

use super::*;

/// The commands a session provides, as their names.
///
/// Each one's whole effect is inside the session, which is why it can be performed in
/// process: `echo` writes a line of the program's output, `cat` writes a file this session
/// holds, `true`, `false` and `:` answer a status, `exit` ends the session,
/// `export`/`unset` change its variables, and `set` changes the OPTIONS the commands after
/// it are performed under ([`ShellOption`]) — which is what a script's own first line does.
/// A command that is not one of these is either a
/// TEXT FILTER ([`TEXT_FILTER_COMMANDS`]) or a file utility ([`VOLUME_COMMANDS`]) this
/// session performs, or it needs a program, which is the environment's to provide
/// ([`EnvironmentPrograms`]) and not the shell's, and is answered as a command that could not
/// be run when the environment provides none of that name.
pub const BUILT_IN_COMMANDS: &[&str] = &[
    "echo",
    "cat",
    "true",
    "false",
    ":",
    "exit",
    "export",
    "unset",
    SET_COMMAND,
    BREAK_COMMAND,
    CONTINUE_COMMAND,
    RETURN_COMMAND,
    SEQUENCE_COMMAND,
    EXPRESSION_COMMAND,
];

/// The built-ins that leave the enclosing LOOP: `break` — "exit from the smallest enclosing
/// for, while, or until loop" — and `continue`, which goes on with "the next iteration of the
/// smallest enclosing" one. Each takes an optional count of enclosing loops to leave, and
/// neither is a command of its own: what it does is change which command runs NEXT
/// ([`ShellSession::run_loop_control`]), which is why a session holds it rather than the
/// command answering out of it.
pub(super) const BREAK_COMMAND: &str = "break";
pub(super) const CONTINUE_COMMAND: &str = "continue";

/// The built-in that leaves the enclosing FUNCTION: `return` — "exit the function … with the
/// exit status n" — which is how a function written as "answer this, or stop here" ends. Like
/// the two above it is not a command of its own: what it does is change which command runs next
/// ([`ShellSession::run_return`]).
pub(super) const RETURN_COMMAND: &str = "return";

/// What a shell says about a `return` performed where no function is running, which is the one
/// thing that built-in cannot do: there is no function for it to return from.
pub(super) const RETURN_OUTSIDE_A_FUNCTION: &str = "can only `return' from a function or sourced script";

/// The utility that writes a SEQUENCE of numbers — "print numbers from FIRST to LAST, in steps
/// of INCREMENT" — which is what a program written as "try this a few times" iterates over
/// (`for i in $(seq 6)`). Its whole effect is the lines it writes, which is why every session
/// performs it ([`ShellSession::run_sequence`]), and WHAT one invocation writes is this
/// workspace's one reading of that utility
/// ([`crate::posix_shell_numbers::sequence_written`]).
pub(super) const SEQUENCE_COMMAND: &str = crate::posix_shell_numbers::SEQUENCE_COMMAND;

/// The utility that writes the VALUE of the expression its ARGUMENTS make: "expr — evaluate
/// arguments as an expression", which is how a program written for a shell with no arithmetic
/// expansion of its own computes one (`total=$(expr $total + $i)`). Its whole effect is the
/// line it writes and the status it answers, which is why every session performs it
/// ([`ShellSession::run_expression`]), and WHICH words such an expression is made of is that
/// same one reading ([`crate::posix_shell_numbers::expression_text`]).
pub(super) const EXPRESSION_COMMAND: &str = crate::posix_shell_numbers::EXPRESSION_COMMAND;

/// The built-in utility that changes the OPTIONS the shell performs the rest of the program
/// under ([`ShellOption`]), which is what a script's own first line does.
pub(super) const SET_COMMAND: &str = "set";

/// What one program of the environment a session runs in answered: the status it exited
/// with and the lines it wrote.
#[derive(Debug, Clone)]
pub struct ProgramOutcome {
    /// The status the program exited with, which is the status the command carrying it
    /// answers.
    pub status: i32,
    /// The lines the program wrote, in the order it wrote them.
    pub output: Vec<String>,
}

/// The programs the ENVIRONMENT a session runs in provides, beyond the shell's own
/// utilities ([`BUILT_IN_COMMANDS`]).
///
/// A session asks this for a command whose name the catalog does not hold. An
/// implementation answers only out of state its own caller holds and out of the FILES of the
/// session's tree it is handed ([`ProgramFiles`]) — there is no process to start, no host
/// `PATH` to resolve against and no file of the host to open here — and answers `None`
/// for every name it provides no program for, which the session then reports as a command
/// it could not run.
pub trait EnvironmentPrograms: ::std::fmt::Debug + Send + Sync {
    /// What this environment's program `name` answers for `arguments`, or `None` when this
    /// environment provides no program called `name` — or performs nothing of that
    /// invocation of it.
    ///
    /// `files` is the tree of the session the command was written in: the files a program
    /// carrying one somewhere reads its source out of and writes its destination into. A
    /// program whose work touches no file leaves it alone.
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome>;

    /// [`Self::run`] for a program that reads STANDARD INPUT: `standard_input` is what the
    /// stage before it in a pipeline wrote, or the file an input redirection named, and
    /// `None` when the command was given neither.
    ///
    /// This is the form the session asks, so a program that reads its input (a login taking
    /// a password on standard input, a filter) overrides it; the default performs the
    /// invocation without reading one, which is what a program that ignores standard input
    /// does. A name this answers `None` for leaves the input in place for the utility the
    /// session falls back to.
    fn run_with_input(
        &self,
        name: &str,
        arguments: &[String],
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        let _ = standard_input;
        self.run(name, arguments, files)
    }

    /// [`Self::run_with_input`] for one whole INVOCATION: the form the session ASKS, which
    /// carries the environment the command runs with ([`ProgramInvocation::environment`]) and
    /// is answered on both of the program's streams ([`ProgramStreams`]).
    ///
    /// A program that reads the variables the session holds, or that writes a diagnostic of
    /// its own, overrides this; the default performs the invocation through
    /// [`Self::run_with_input`] and reports what it answered as standard output alone, which
    /// is what a program that reads no environment and writes no diagnostic does.
    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        self.run_with_input(
            invocation.name,
            invocation.arguments,
            invocation.standard_input,
            files,
        )
        .map(|outcome| ProgramStreams {
            status: outcome.status,
            output: outcome.output,
            errors: Vec::new(),
        })
    }

    /// Whether the program `name` with `arguments` RUNS ON once it has started, rather than
    /// returning to the shell that ran it: a server started in the FOREGROUND does not return,
    /// so it holds the program that started it — nothing written after it is performed, and the
    /// session ends with the status this invocation answered.
    ///
    /// `false` by default, which is what a program that runs to its end does. It is asked only
    /// of an environment that PERFORMED the invocation, so a catalog answers it for its own
    /// programs alone.
    fn runs_on(&self, name: &str, arguments: &[String]) -> bool {
        let _ = (name, arguments);
        false
    }

    /// Whether this environment PROVIDES a program called `name` at all, asked WITHOUT
    /// performing anything.
    ///
    /// A session never needs this — it asks a catalog to run a command and takes `None` for a
    /// name it provides nothing under — but a caller that has to decide whether a program
    /// EXISTS before running it does: starting a child process is a command search first and a
    /// run second, so a name nothing provides is reported as a program that is not there rather
    /// than as one that ran and failed.
    ///
    /// `false` by default, which is a catalog that cannot say: a caller then falls back to
    /// whatever it knows about the environment, and a catalog whose programs are reachable from
    /// such a caller answers for its own names.
    fn provides(&self, name: &str) -> bool {
        let _ = name;
        false
    }

    /// Whether the program `name` with `arguments` ends what it writes with a LINE
    /// TERMINATOR, which is what a program that writes lines does — and what the session
    /// therefore does with the last of [`ProgramStreams::output`].
    ///
    /// `false` is a program whose output is the BYTES it was asked to produce rather than
    /// lines of text: a transfer whose destination is the command's own standard output
    /// writes the payload verbatim, so nothing is added after the last byte of it and the
    /// command written after it continues on the same line. Such a program states what it
    /// wrote in [`ProgramStreams::output`] as the pieces its payload splits into on a line
    /// terminator, so a payload that DOES end with one still ends with it.
    ///
    /// `true` by default, which is what every program that writes lines does. It is asked
    /// only of an environment that PERFORMED the invocation, so a catalog answers it for
    /// its own programs alone.
    fn writes_trailing_newline(&self, name: &str, arguments: &[String]) -> bool {
        let _ = (name, arguments);
        true
    }
}

/// ONE invocation of a program the environment provides, as the session performs it.
///
/// It carries everything of the command that is not the session itself: the name it was
/// written with, the words after it, what it reads on standard input, and the VARIABLES the
/// session holds — which is the environment a program the shell runs is given, so an
/// interpreter or a utility that reads one is answered by what the lines before it set.
#[derive(Debug)]
pub struct ProgramInvocation<'a> {
    /// The name the command was written with ([`EnvironmentPrograms::run`]'s `name`).
    pub name: &'a str,
    /// The words after it.
    pub arguments: &'a [String],
    /// What the stage before it in a pipeline wrote, the text a here-document carries, or the
    /// file standard input was redirected from — `None` when the command was given none.
    pub standard_input: Option<&'a str>,
    /// The DIRECTORY the session is in, which is what a path the command names without one is
    /// resolved against — and what a program whose own default is "the directory I was started
    /// in" is started in.
    pub working_directory: &'a str,
    /// The variables the session holds, which are the environment this invocation runs with.
    pub environment: &'a BTreeMap<String, String>,
    /// The FILE of the session's tree the lines this command writes on standard ERROR land in,
    /// as that tree keys it — the file a redirection of that stream named, or the one standard
    /// output was redirected to where the command duplicated the two (`2>&1`) — and `None` for a
    /// command that redirected the stream nowhere.
    ///
    /// What it is for is a program that RUNS ON ([`EnvironmentPrograms::runs_on`]): such a
    /// program keeps writing after the command that started it is over — a server writes a line
    /// for every request it answers — so a caller that holds that program has to know the file
    /// those later lines go into. Everything a program that RETURNS writes it writes inside the
    /// call, and the session itself puts that where this names.
    pub error_stream_file: Option<&'a str>,
}

/// What one program answered on BOTH of its streams
/// ([`EnvironmentPrograms::run_invocation`]).
#[derive(Debug, Clone, Default)]
pub struct ProgramStreams {
    /// The status the program exited with, which is the status the command carrying it
    /// answers.
    pub status: i32,
    /// The lines it wrote to standard output, in the order it wrote them.
    pub output: Vec<String>,
    /// The lines it wrote to standard ERROR, in the order it wrote them — taken by the
    /// session's error stream, apart from the output above, so what a program reported it
    /// could not do is not part of what it wrote.
    pub errors: Vec<String>,
}

/// The programs of TWO environments over one session, asked in order.
///
/// What an environment provides is not always held in one place: a machine has the programs
/// its own owner installed in it, and a caller that reaches into that machine may supply the
/// ones only IT can — a program whose answers come from state the machine's owner cannot read.
/// This layers the two without either having to know the other's names: a command is asked of
/// the FIRST catalog, and of the second only where the first provides no program of that name,
/// so the machine's own program wins a name they both carry.
#[derive(Debug)]
pub struct LayeredPrograms {
    /// Asked first: the environment whose own programs these are.
    pub(super) own: Box<dyn EnvironmentPrograms>,
    /// Asked for a name the first provides nothing for.
    pub(super) supplied: Box<dyn EnvironmentPrograms>,
}

/// The two catalogs as one, `own` taking precedence ([`LayeredPrograms`]).
#[must_use]
pub fn layered(
    own: Box<dyn EnvironmentPrograms>,
    supplied: Box<dyn EnvironmentPrograms>,
) -> Box<dyn EnvironmentPrograms> {
    Box::new(LayeredPrograms { own, supplied })
}

impl EnvironmentPrograms for LayeredPrograms {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        self.own
            .run(name, arguments, files)
            .or_else(|| self.supplied.run(name, arguments, files))
    }

    fn run_with_input(
        &self,
        name: &str,
        arguments: &[String],
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        self.own
            .run_with_input(name, arguments, standard_input, files)
            .or_else(|| {
                self.supplied
                    .run_with_input(name, arguments, standard_input, files)
            })
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        self.own
            .run_invocation(invocation, files)
            .or_else(|| self.supplied.run_invocation(invocation, files))
    }

    /// Either catalog's answer: the names the two provide are each catalog's own, so a program
    /// that runs on is one of them answering for a program of its own.
    fn runs_on(&self, name: &str, arguments: &[String]) -> bool {
        self.own.runs_on(name, arguments) || self.supplied.runs_on(name, arguments)
    }

    /// The same: a program whose output is bytes rather than lines is one of the two
    /// catalogs answering for a program of its own, so either saying so is the answer.
    fn writes_trailing_newline(&self, name: &str, arguments: &[String]) -> bool {
        self.own.writes_trailing_newline(name, arguments)
            && self.supplied.writes_trailing_newline(name, arguments)
    }

    /// Either catalog's: a name one of them provides is a name this environment provides.
    fn provides(&self, name: &str) -> bool {
        self.own.provides(name) || self.supplied.provides(name)
    }
}

/// ONE catalog of programs, SHARED by several sessions.
///
/// A session owns the catalog it is given ([`ShellSession::with_environment_programs`]), and an
/// environment's programs are the same programs however many sessions run in it: the shell a
/// caller drives, and the child a program started by that shell asks for. This hands each of
/// them the one catalog rather than a copy of it, so a program reached through either is the
/// same program answering out of the same state.
#[derive(Debug)]
pub struct SharedPrograms {
    /// The catalog itself, held by every session it was handed to.
    pub(super) held: ::std::sync::Arc<dyn EnvironmentPrograms>,
}

/// `programs` as a catalog one more session can be given ([`SharedPrograms`]).
#[must_use]
pub fn shared(programs: &::std::sync::Arc<dyn EnvironmentPrograms>) -> Box<dyn EnvironmentPrograms> {
    Box::new(SharedPrograms {
        held: ::std::sync::Arc::clone(programs),
    })
}

impl EnvironmentPrograms for SharedPrograms {
    fn run(
        &self,
        name: &str,
        arguments: &[String],
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        self.held.run(name, arguments, files)
    }

    fn run_with_input(
        &self,
        name: &str,
        arguments: &[String],
        standard_input: Option<&str>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramOutcome> {
        self.held
            .run_with_input(name, arguments, standard_input, files)
    }

    fn run_invocation(
        &self,
        invocation: &ProgramInvocation<'_>,
        files: &mut dyn ProgramFiles,
    ) -> Option<ProgramStreams> {
        self.held.run_invocation(invocation, files)
    }

    fn runs_on(&self, name: &str, arguments: &[String]) -> bool {
        self.held.runs_on(name, arguments)
    }

    fn writes_trailing_newline(&self, name: &str, arguments: &[String]) -> bool {
        self.held.writes_trailing_newline(name, arguments)
    }

    fn provides(&self, name: &str) -> bool {
        self.held.provides(name)
    }
}

/// The value `word` carries for one of the options `names`, in either spelling an option takes
/// it in: joined to the option (`-tnfs4`, `--types=nfs4`) or as the next word.
///
/// The ONE reading of an option word for the PROGRAMS an environment provides
/// ([`EnvironmentPrograms`]), so two of them cannot read the same option grammar two ways:
/// `None` when `word` is not one of those options at all, and `Some(None)` for one written
/// with no value after it — the command's own usage failure, and so an invocation the program
/// performs nothing of.
///
/// `words` is the rest of the command's words, advanced only where the value is the next one.
#[must_use]
pub fn program_option_value<'a>(
    word: &str,
    words: &mut impl Iterator<Item = &'a String>,
    names: &[&str],
) -> Option<Option<String>> {
    for name in names {
        if word == *name {
            return Some(words.next().cloned());
        }
        if let Some(joined) = word.strip_prefix(name) {
            // `--name=value` carries its separator; `-nvalue` does not.
            let joined = joined.strip_prefix('=').unwrap_or(joined);
            if !joined.is_empty() {
                return Some(Some(joined.to_string()));
            }
        }
    }
    None
}

/// The FILES of the tree a session works over, as the ENVIRONMENT's own programs reach them.///
/// It is the same tree the session's redirections write and its `cat` reads — a machine's
/// where it was given one, and the session's own otherwise — so a program hands a file the
/// commands around it wrote on, and leaves one they read back. A path is a KEY of that tree:
/// nothing here opens, creates or removes a path of the host.
pub trait ProgramFiles {
    /// What reading `path` answers in that tree, or `None` when it holds no file there.
    fn read(&self, path: &str) -> Option<String>;

    /// The BYTES that file holds, for a program whose files are not text — an agent carrying an
    /// object onto the machine, which is bytes whatever is in it.
    ///
    /// A file of a tree IS bytes ([`crate::posix_shell_volume::ShellVolume::read_bytes`]), so a
    /// session whose tree holds them answers them here; the default is the bytes of the text
    /// above, which is what a tree holding text holds.
    fn read_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.read(path).map(String::into_bytes)
    }

    /// Write `contents` at `path`, replacing what the tree holds there.
    ///
    /// `false` is a write that did not happen — a path the tree does not accept, an entry it
    /// will not let a program write, or a write past one of its bounds — which the program
    /// reports as its own failure.
    fn write(&mut self, path: &str, contents: &str) -> bool;

    /// Write `bytes` at `path`, the counterpart of [`Self::read_bytes`]: what a program that
    /// carries an object onto the machine writes, whatever is in it.
    ///
    /// The default writes bytes that ARE text as that text and answers `false` for any other —
    /// a tree that holds text has nowhere to put them, which the program reports as its own
    /// failure.
    fn write_bytes(&mut self, path: &str, bytes: &[u8]) -> bool {
        match ::std::str::from_utf8(bytes) {
            Ok(text) => self.write(path, text),
            Err(_) => false,
        }
    }

    /// Remove the file at `path`, answering whether there was one to remove — what a program
    /// that MOVES a file does to the one it carried away.
    fn remove(&mut self, path: &str) -> bool;

    /// The names directly under the DIRECTORY `path` names (the tree's root for the empty
    /// path), each once and in path order — what a program that LISTS a directory answers.
    ///
    /// The default is empty, which is what a tree that holds no directory entry of its own
    /// answers for every path: an environment whose programs list a directory is one whose
    /// session implements this.
    fn entries_in(&self, path: &str) -> Vec<String> {
        let _ = path;
        Vec::new()
    }

    /// Whether the tree HOLDS an entry at `path` at all — a file, or a directory, empty or
    /// not — which is what a program asking whether a path EXISTS asks.
    ///
    /// The default is read as the entry a tree without directory entries of its own holds
    /// there: a file at the path, or a path something lies under. A session whose tree keeps
    /// directories answers out of those, so an EMPTY directory the machine has — a mount point
    /// the filesystem mounted on it holds nothing under yet — is a path that exists.
    fn holds(&self, path: &str) -> bool {
        self.read(path).is_some() || !self.entries_in(path).is_empty()
    }

    /// Make `path` a directory of that tree, with every directory above it, answering
    /// whether the tree now has it — what a program that INSTALLS something has to do for
    /// the directories what it installs ships, so the commands around it can write files
    /// under them.
    ///
    /// The default is `false`, which is "this tree has no directory to make": an environment
    /// whose programs make one is one whose session implements this.
    fn make_directories(&mut self, path: &str) -> bool {
        let _ = path;
        false
    }

    /// Mount the filesystem `tree` at `path` in that tree, so every path under it is a path
    /// of that filesystem from now on — what a program that MOUNTS one does.
    ///
    /// The filesystem is another component's, held by whoever owns it, and the program that
    /// mounts it is the one that could resolve it ([`crate::posix_shell_volume::MountedTree`]).
    /// `false` is a mount that did not happen, which the program reports as its own failure.
    ///
    /// The default is `false`, which is "nothing can be mounted into this tree": a session
    /// whose tree takes a mount is one that implements this.
    fn mount(&mut self, path: &str, tree: crate::posix_shell_volume::MountedTree) -> bool {
        let _ = (path, tree);
        false
    }

    /// Take the filesystem mounted at `path` away again, answering whether one was mounted
    /// there. The default is `false`, as [`Self::mount`]'s is.
    fn unmount(&mut self, path: &str) -> bool {
        let _ = path;
        false
    }

    /// What is mounted AT `path` exactly, and `None` for a path that is not a mount point —
    /// what a program LISTING the mounts of the machine answers out of.
    fn mounted_at(&self, path: &str) -> Option<crate::posix_shell_volume::MountFacts> {
        let _ = path;
        None
    }

    /// What filesystem `path` lies ON, and `None` for a path on the tree's own storage —
    /// what a program reporting the FILESYSTEM of a path answers out of.
    fn file_system_at(&self, path: &str) -> Option<crate::posix_shell_volume::MountFacts> {
        let _ = path;
        None
    }

    /// EVERY filesystem mounted into this tree, as `(mount point, what that mount reports)`.
    ///
    /// What a program that has to reach a mounted filesystem THROUGH ITS OWNER asks: the owner
    /// resolves what was mounted back from the mount's own report, and the mount point says
    /// which paths of the session are paths of it. The default is empty, which is what a tree
    /// nothing can be mounted into holds.
    fn mounts(&self) -> Vec<(String, crate::posix_shell_volume::MountFacts)> {
        Vec::new()
    }

    /// How many bytes the tree's OWN storage holds now, as one of its files accounts for its
    /// path and its contents — what a program reporting how FULL the filesystem is reports,
    /// and `None` for a tree that keeps no account of them.
    ///
    /// It counts the files a program may write and not the ones the service SEALED into the
    /// tree: a published seed is the service's own, not the machine's storage, which is the
    /// same reading the owner of the tree takes of it when the run is over
    /// ([`ShellSession::tree_files`]).
    fn stored_byte_count(&self) -> Option<usize> {
        None
    }
}

/// The commands a session whose tree is a MACHINE's — or its own WORKING tree
/// ([`ShellSession::with_file_utilities`]) — provides on top of [`BUILT_IN_COMMANDS`], as
/// their names.
///
/// Each one's whole effect is inside the session and the tree it works over: `printf` writes
/// one line of output, `mkdir`, `touch` and `rm` change the tree, `cp` and `mv` duplicate and
/// rename what it holds, `sync` flushes what was written to it (nothing is pending in a tree a
/// write reaches at once, so it writes nothing
/// and succeeds), `tee` writes what it reads
/// into the files it names and passes it on, `ls` names what the tree
/// holds, `test` (and its `[`
/// spelling) answers a question about it, `sh` performs a program in this same session —
/// `sh -c PROGRAM` the text it was given and `sh FILE` the script the TREE holds at that
/// path, which is how a machine's init system runs one line and how a script left in the
/// tree is run — `.` (with its bash `source` spelling) performs the commands of a file the
/// tree holds in this same session, which is how a program reads a file of assignments the
/// environment published to it, `mktemp` makes an entry of the tree under a name nothing else
/// holds and writes that name ([`posix_shell_files::TEMPORARY_COMMAND`]), `basename` and
/// `dirname` write one COMPONENT of a path of that tree
/// ([`crate::posix_shell_pathnames::PATHNAME_COMMANDS`]) — which is how a program puts the file
/// it found in one directory under another — and `sleep` states
/// the TIME the program took
/// ([`ShellSession::slept`]). A session given neither tree provides none of them: a
/// directory, a removal, a nested program and a file to read commands from are what an
/// environment with storage of its own has, and such a session's tree is only the files its
/// redirections left.
///
/// Every utility the shared file-utility reader performs over a session's tree
/// ([`posix_shell_files::FILE_COMMANDS`]) is named here or among [`BUILT_IN_COMMANDS`]: a
/// name it performs and no catalog holds would be resolved as a PROGRAM and reported as a
/// command the shell could not find, however completely this module implements it.
pub const VOLUME_COMMANDS: &[&str] = &[
    "printf",
    "mkdir",
    "touch",
    "rm",
    posix_shell_files::COPY_COMMAND,
    posix_shell_files::MOVE_COMMAND,
    SYNC_COMMAND,
    TEE_COMMAND,
    LIST_COMMAND,
    "test",
    "[",
    "sh",
    "bash",
    ".",
    "source",
    "sleep",
    posix_shell_files::TEMPORARY_COMMAND,
    crate::posix_shell_pathnames::BASE_NAME_COMMAND,
    crate::posix_shell_pathnames::DIRECTORY_NAME_COMMAND,
];

/// The command of [`VOLUME_COMMANDS`] that FLUSHES what was written to the tree, performed by
/// the shared file-utility reader like the other utilities that work over it.
pub(super) const SYNC_COMMAND: &str = "sync";

/// The commands only a session working over a MACHINE's tree provides
/// ([`ShellSession::in_volume`]), as their names: `cd` changes the DIRECTORY the paths a
/// program names without one are resolved against — "cd: change the working directory" — and
/// `pwd` writes it.
///
/// They are not among [`VOLUME_COMMANDS`] because a session whose tree is its OWN
/// ([`ShellSession::with_file_utilities`]) has no directory to be in: such a tree keys a file
/// by the path the program named, so neither command is one that session performs, and a name
/// its own environment provides a program for stays that program's.
pub const MACHINE_TREE_COMMANDS: &[&str] = &[CHANGE_DIRECTORY, PRINT_DIRECTORY];

/// The command of [`MACHINE_TREE_COMMANDS`] that changes the working directory, and the one
/// that writes it.
///
/// `pub` because a session OUTSIDE this module performs the same utility over a tree of its own
/// — the one an Amazon ECS container's program runs in — and the names, the variables and the
/// sentences below are the ONE reading of that utility this workspace keeps, so two sessions
/// cannot come to word it differently.
pub const CHANGE_DIRECTORY: &str = "cd";
pub(super) const PRINT_DIRECTORY: &str = "pwd";

/// The variable a shell publishes the working directory in: "PWD … shall be set by the cd
/// utility", beside the one it publishes the directory before it in, which is what `cd -`
/// changes back to.
pub const WORKING_DIRECTORY_VARIABLE: &str = "PWD";
pub const PREVIOUS_DIRECTORY_VARIABLE: &str = "OLDPWD";

/// The variable `cd` with no operand changes to: "if no directory operand is given and the
/// HOME environment variable is set to a non-empty value, the cd utility shall behave as if
/// the directory named in the HOME variable was specified".
pub const HOME_VARIABLE: &str = "HOME";

/// The operand `cd` takes for the directory the session was in BEFORE the last one.
pub const PREVIOUS_DIRECTORY_OPERAND: &str = "-";

/// The OPERAND one `cd` invocation names: the first word that is the previous-directory operand
/// ([`PREVIOUS_DIRECTORY_OPERAND`]) or is no option at all, and `None` for an invocation naming
/// none — which changes to the directory [`HOME_VARIABLE`] names.
#[must_use]
pub fn change_directory_operand(arguments: &[String]) -> Option<&str> {
    arguments
        .iter()
        .map(String::as_str)
        .find(|word| *word == PREVIOUS_DIRECTORY_OPERAND || !word.starts_with('-'))
}

/// What `cd` writes for an operand naming a path the tree holds a FILE at.
#[must_use]
pub fn change_directory_not_a_directory(named: &str) -> String {
    format!("{CHANGE_DIRECTORY}: {named}: Not a directory\n")
}

/// What it writes for an operand naming a path the tree holds nothing at.
#[must_use]
pub fn change_directory_not_found(named: &str) -> String {
    format!("{CHANGE_DIRECTORY}: {named}: No such file or directory\n")
}

/// What it writes for `cd -` in a session whose [`PREVIOUS_DIRECTORY_VARIABLE`] is unset: there
/// is no directory to change back to.
#[must_use]
pub fn change_directory_no_previous() -> String {
    format!("{CHANGE_DIRECTORY}: {PREVIOUS_DIRECTORY_VARIABLE} not set\n")
}

/// The command of [`VOLUME_COMMANDS`] that writes what it READS into the files it names: a
/// program's own way of putting a document somewhere, beside a redirection.
pub(super) const TEE_COMMAND: &str = "tee";

/// The one command of [`VOLUME_COMMANDS`] that only READS the tree, and so the one an
/// environment's own program for that name takes precedence over
/// ([`ShellSession::run_built_in`]): a caller whose storage has its own catalog of names
/// answers `ls` out of that catalog.
pub(super) const LIST_COMMAND: &str = "ls";

/// The variable a shell publishes the FIELD SEPARATORS in, which is what the result of an
/// expansion performed on an unquoted word is split on.
pub(super) const FIELD_SEPARATOR_VARIABLE: &str = "IFS";

/// The separators a word's expansions are split on when the session publishes none of its own:
/// "if IFS is not set, the shell shall behave as if the value of IFS is <space>, <tab> and
/// <newline>" (POSIX, IFS).
pub(super) const DEFAULT_FIELD_SEPARATORS: &str = " \t\n";

/// What the expression `arguments` make comes to, or `None` for one [`EXPRESSION_COMMAND`] does
/// not evaluate ([`crate::posix_shell_numbers::expression_text`], the one reading of which words
/// such an expression is made of).
///
/// The text those words make is read by the grammar this workspace reads an arithmetic expansion
/// with, so one evaluator answers both — and that text is held to `bounds` first
/// ([`within_parse_bounds`]), which is what keeps the grammar's own recursion in range over text
/// a program's expansions materialised.
pub(super) fn expression_value(arguments: &[String], bounds: &Bounds) -> Option<i64> {
    let written = crate::posix_shell_numbers::expression_text(arguments)?;
    if !within_parse_bounds(&written, bounds) {
        return None;
    }
    let expression = ::brush_parser::arithmetic::parse(&written).ok()?;
    posix_shell_arithmetic::evaluate(&expression, MOST_ARITHMETIC_DEPTH, &mut NoVariables)
}

/// The variables an [`EXPRESSION_COMMAND`] expression reads, which are none: its words reach it
/// already expanded by the shell that ran it.
#[derive(Debug)]
pub(super) struct NoVariables;

impl ArithmeticVariables for NoVariables {
    fn arithmetic_value(&self, _name: &str) -> Option<String> {
        None
    }

    fn set_arithmetic_value(&mut self, _name: &str, _value: i64) -> bool {
        false
    }
}

/// What expanding ONE word of a command line came to: the text of it, and where the expansion
/// of the program's own operands put a FIELD BOUNDARY inside it.
///
/// Every expansion but one contributes TEXT to the field being built, so a word carrying them
/// comes to the one field it is written as. The exception is the expansion of the operands
/// (`$@`), which "initially produc[es] one field for each" of them (POSIX, Special Parameters):
/// the first operand continues the field being built, each one after it starts a field of its
/// own, and the last is left open so that text written after the expansion continues it. A word
/// nothing was written into at all is NO field — which is what that expansion of a program given
/// no operands comes to.
#[derive(Debug, Default, Clone)]
pub(super) struct ExpandedWord {
    /// The fields written so far, in order; empty until something is written.
    pub(super) fields: Vec<String>,
}

impl ExpandedWord {
    /// Write `text` into the field being built, starting one where nothing has been written
    /// yet: a quoted empty string is a field, which is what the empty argument is written as.
    pub(super) fn written_text(&mut self, text: &str) {
        if self.fields.is_empty() {
            self.fields.push(String::new());
        }
        if let Some(field) = self.fields.last_mut() {
            field.push_str(text);
        }
    }

    /// Write the program's OPERANDS: one field each, the first continuing the field being built
    /// and the last left open for whatever the word writes after them. No operand at all writes
    /// nothing, so a word that is nothing but this expansion comes to no field.
    pub(super) fn written_operands(&mut self, operands: &[String]) {
        let Some((first, rest)) = operands.split_first() else {
            return;
        };
        self.written_text(first);
        for operand in rest {
            self.fields.push(operand.clone());
        }
    }

    /// Write what one piece of the word came to.
    pub(super) fn take(&mut self, addition: Addition) {
        match addition {
            Addition::Text(text) => self.written_text(&text),
            Addition::Operands(operands) => self.written_operands(&operands),
            Addition::Fields(word) => {
                let mut fields = word.fields.into_iter();
                if let Some(first) = fields.next() {
                    self.written_text(&first);
                }
                for field in fields {
                    self.fields.push(field);
                }
            }
        }
    }

    /// How many bytes of text this word holds, which is what an expansion bound is spent on.
    pub(super) fn bytes(&self) -> usize {
        self.fields.iter().map(String::len).sum()
    }

    /// This word as ONE value: its fields joined by one space, which is what a context that
    /// takes no field — an assignment, a redirection target, a pattern — reads.
    pub(super) fn joined(&self) -> String {
        self.fields.join(" ")
    }

    /// The fields this word came to.
    pub(super) fn fields(self) -> Vec<String> {
        self.fields
    }
}

/// What ONE piece of a word contributes to it ([`ExpandedWord::take`]).
#[derive(Debug, Clone)]
pub(super) enum Addition {
    /// Text, which continues the field being built.
    Text(String),
    /// The program's own operands, one field each.
    Operands(Vec<String>),
    /// What a quoted sequence inside the word came to, which carries its own boundaries.
    Fields(ExpandedWord),
}

impl Addition {
    /// How many bytes of text this piece adds.
    pub(super) fn bytes(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Operands(operands) => operands.iter().map(String::len).sum(),
            Self::Fields(word) => word.bytes(),
        }
    }
}

/// Whether the result of expanding `text` is SPLIT into fields: a word is split when it carries
/// an expansion and none of that expansion is quoted.
///
/// "The shell shall … treat as a field … the results of expansions", and a quoted expansion
/// is one field however many separators its value carries — which is what `"$held"` is written
/// for. A word carrying no expansion at all is one field too: the grammar has already split the
/// line into words, so the separators inside such a word were quoted when it was read. The test
/// is therefore made on the word AS WRITTEN, before anything of it is expanded, and it is
/// deliberately conservative: a word mixing a quoted piece with an unquoted expansion is left as
/// the one field it is today rather than split on a guess about which of its bytes came from
/// which piece.
pub(super) fn splits_into_fields(text: &str) -> bool {
    text.contains(['$', '`']) && !text.contains(['"', '\''])
}

/// How deeply ONE arithmetic expansion's expression is walked.
///
/// Not the depth a WORD's pieces are walked to ([`Bounds::word_depth`]): an expression a program
/// BUILDS out of a column of values carries one term per value — summing what `seq` wrote is a
/// hundred of them (`$(( $(seq 1 100 | tr '\n' +)0 ))`) — and evaluating it costs a level of
/// recursion per operator, so what it needs is a bound on the EXPRESSION rather than on the
/// nesting of a quoted word. The EMULATOR's own number, far above the terms such an expression
/// carries and far below what the stack a session's run is performed on holds; the TEXT the
/// expression is read out of is bounded before it is parsed at all
/// ([`within_parse_bounds`]).
pub(super) const MOST_ARITHMETIC_DEPTH: usize = 1_024;

/// The commands that only change HOW the command after them is run, and are therefore not
/// commands of their own: `nohup` — "invoke a utility immune to hangups", whose operands are
/// "the utility to be invoked" and its arguments — and `setsid`, which runs one in a session
/// of its own. This session has no signal to block and no session to lead, so the command
/// such a wrapper names IS the command performed, with the wrapper's remaining words as its
/// own ([`ShellSession::run_simple_command`]). A wrapper naming no utility runs nothing.
pub(super) const COMMAND_WRAPPERS: &[&str] = &["nohup", "setsid"];

/// The command that runs another one AS ANOTHER USER: `sudo` — "execute a command as another
/// user", whose operands after its own options are "the command to run and any arguments".
///
/// It is a wrapper of the same kind ([`COMMAND_WRAPPERS`]) with options of its own, which is
/// why it is read apart from them: the words it consumes are its own and not the command's.
/// The session has one identity and nothing to escalate — an agent delivering a script to a
/// machine runs it as the superuser already — so the command it names IS the command
/// performed, with the words after it as that command's own
/// ([`ShellSession::run_simple_command`]). A `sudo` naming no utility at all runs nothing,
/// which is its own usage failure.
pub(super) const PRIVILEGE_WRAPPER: &str = "sudo";

/// The options of [`PRIVILEGE_WRAPPER`] whose VALUE is the next word, so both words are the
/// wrapper's own rather than the command's (`sudo(8)`: the user, group, prompt, host, role,
/// type, chroot, directory and timeout a command may be run under, and the user a password is
/// read for). The `--option=value` spelling of each is one word and needs no entry.
pub(super) const PRIVILEGE_WRAPPER_VALUE_OPTIONS: &[&str] = &[
    "-u", "--user", "-g", "--group", "-p", "--prompt", "-h", "--host", "-r", "--role", "-t",
    "--type", "-R", "--chroot", "-D", "--chdir", "-T", "--command-timeout", "-C", "--close-from",
    "-U", "--other-user",
];

/// The options of [`PRIVILEGE_WRAPPER`] that name the USER the command is to run as, and the
/// one identity a session has: an agent's script runs as the superuser, which is the identity
/// the command the wrapper names is performed with. An invocation naming ANOTHER user asks for
/// an identity this session does not have, so it is one the wrapper performs nothing of rather
/// than one performed as the identity it has.
pub(super) const PRIVILEGE_WRAPPER_USER_OPTIONS: &[&str] = &["-u", "--user", "-U", "--other-user"];

/// See [`PRIVILEGE_WRAPPER_USER_OPTIONS`].
pub(super) const SUPERUSER: &str = "root";

/// The command that runs another one FOR A WHILE: `timeout` — "start COMMAND, and kill it if
/// still running after DURATION", whose operands are that duration, "the command to run and
/// any arguments".
///
/// It is a wrapper of the same kind as [`COMMAND_WRAPPERS`] with a duration of its own, so the
/// command it names IS the command performed ([`ShellSession::run_simple_command`]) — nothing
/// this session performs waits on anything outside it, and the only time a command here takes
/// is the time it STATES ([`ShellSession::run_sleep`]). What the duration then decides is
/// whether that command ran out of it: one that did is reported as this wrapper ended it
/// ([`TIMED_OUT_STATUS`]) rather than as the command's own answer. A `timeout` naming no
/// duration, or no utility, runs nothing.
///
/// So the duration is measured against the time the commands under it STATED, which is the
/// only time there is to spend here: a command that states none runs to its own end whatever
/// the duration says, and is held instead by the session's command budget
/// ([`Bounds::commands`]) — as is a command that states more than one session may
/// ([`Bounds::sleep_seconds`]).
pub(super) const DURATION_WRAPPER: &str = "timeout";

/// The options of [`DURATION_WRAPPER`] whose VALUE is the next word, so both words are the
/// wrapper's own rather than the command's (`timeout(1)`: the signal it sends and the further
/// duration after which it sends `KILL`). The `--option=value` spelling of each is one word and
/// needs no entry.
pub(super) const DURATION_WRAPPER_VALUE_OPTIONS: &[&str] = &["-s", "--signal", "-k", "--kill-after"];

/// The option of [`DURATION_WRAPPER`] that keeps the COMMAND's own answer for a command the
/// duration ran out on: "--preserve-status: exit with the same status as COMMAND, even when the
/// command times out".
pub(super) const PRESERVE_STATUS_OPTION: &str = "--preserve-status";

/// What [`DURATION_WRAPPER`] answers for a command it ended: "if the command times out, and
/// --preserve-status is not specified, then exit with status 124" (`timeout(1)`).
pub(super) const TIMED_OUT_STATUS: i32 = 124;

/// The command that runs another one AS A TRANSIENT UNIT of the machine's init system:
/// `systemd-run` — "create and start a transient .service or .scope unit and run the specified
/// COMMAND in it", which is how a program started from inside a machine is left RUNNING past
/// the command that started it (a server it leaves listening) or is held to a property the init
/// system enforces.
///
/// It is a wrapper of the same kind as [`COMMAND_WRAPPERS`] with options of its own, which is
/// why it is read apart from them: the words it consumes are its own, and the command it names
/// IS the command performed, with the words after it as that command's own
/// ([`ShellSession::run_simple_command`]). One naming no command at all runs nothing, which is
/// its own usage failure.
///
/// What differs from the wrappers above is what the INVOCATION answers for that command, which
/// is the unit's own contract: a transient SERVICE is started and left to run, so the
/// invocation answers whether it STARTED rather than what the command inside it came to, and
/// what that command writes reaches the init system's journal rather than this session's
/// streams. An invocation that WAITS for the unit answers the command's own status
/// ([`TRANSIENT_UNIT_WAITING_OPTIONS`]), and one that CONNECTS the unit's streams to the caller
/// — a scope, which runs the command in the caller's own context — writes what the command
/// wrote ([`TRANSIENT_UNIT_CONNECTED_OPTIONS`]).
///
/// Only a session that works in a MACHINE's tree performs it: the init system is part of a
/// machine, as the forms of [`ShellSession::in_volume`] are, and a session that is not in one
/// has no init system to hand a job to.
///
/// What the unit the job ran under is CALLED is not reported: the name the init system mints
/// for an invocation that names none, and the resources it accounts to a unit that has ended,
/// are values of that one run, so nothing of them is invented here.
pub(super) const TRANSIENT_UNIT_WRAPPER: &str = "systemd-run";

/// The special built-in that REPLACES the session with the command it names: "the `exec`
/// utility shall open, close, and/or copy file descriptors as specified by any redirections as
/// part of the command. If `exec` is specified with command, it shall replace the shell with
/// command without creating a new process."
///
/// So a command written with it IS the command performed, with the words after it as that
/// command's own — the same reading the wrappers above are given
/// ([`ShellSession::run_simple_command`]) — and what the program wrote AFTER it is not
/// performed at all: the session WAS that command, so it ends with the status that command
/// answered ([`ShellSession::exit_status`]). A container's or a script's own command uses it
/// exactly for that, handing its one process to the program it ends on.
///
/// `exec` with NO command is the other form: "if `exec` is specified without command, any
/// redirections shall take effect in the current shell execution environment" — a change to the
/// streams of the session ITSELF, which this session performs nothing of, so such an invocation
/// is reported as a command form that was not performed rather than silently dropping the
/// redirections it was asked to make. With neither a command nor a redirection there is nothing
/// to perform and nothing to drop, which is the no-op any shell answers.
pub(super) const EXEC_COMMAND: &str = "exec";

/// The options of [`EXEC_COMMAND`] whose VALUE is the next word: `-a name` passes `name` as the
/// zeroth argument of the command, which is the command's own argument vector rather than
/// anything this session reads. The `-c` and `-l` options carry no value and are dropped with
/// the wrapper's other words.
pub(super) const EXEC_VALUE_OPTIONS: &[&str] = &["-a"];

/// Whether `redirections` asks for nothing at all, which is what tells a bare [`EXEC_COMMAND`]
/// that performs nothing from one that was asked to change the session's own streams.
pub(super) fn redirects_nothing(redirections: &Redirections) -> bool {
    redirections.out.is_none()
        && redirections.error.is_none()
        && redirections.input.is_none()
        && redirections.input_text.is_none()
        && !redirections.error_to_out
        && !redirections.out_to_error
}

/// The FILE one command's standard ERROR is written to, as it wrote its redirections — `None`
/// for a command that redirected that stream nowhere, which leaves the lines on the stream the
/// session keeps.
///
/// It is the stream's OWN redirection where the command carries one; otherwise the file standard
/// output was redirected to, where the command duplicated the two AFTER opening that file
/// (`>>PATH 2>&1`, which is what sends a server's log into it). A duplication written BEFORE that
/// redirection points at the stream standard output pointed at then
/// ([`Redirections::error_to_out_file`]) rather than at the file, so it names no file here.
///
/// Read in one place, so what a program that goes on writing is told
/// ([`ProgramInvocation::error_stream_file`]) and where this session's own write of that stream
/// goes ([`ShellSession::write_stderr`]) cannot disagree.
pub(super) fn error_stream_path(redirections: &Redirections) -> Option<String> {
    if let Some((path, _)) = &redirections.error {
        return Some(path.clone());
    }
    if redirections.error_to_out && redirections.error_to_out_file {
        return redirections.out.as_ref().map(|(path, _)| path.clone());
    }
    None
}

/// The options of [`TRANSIENT_UNIT_WRAPPER`] whose VALUE is the next word, so both words are
/// the wrapper's own rather than the command's (`systemd-run(1)`: the unit, the properties, the
/// description, the slice, the service type, the identity, the niceness, the working directory,
/// the environment, the schedules a timer is made for and the manager the job is sent to). The
/// `--option=value` spelling of each is one word and needs no entry.
pub(super) const TRANSIENT_UNIT_VALUE_OPTIONS: &[&str] = &[
    "-u",
    "--unit",
    "-p",
    "--property",
    "--description",
    "--slice",
    "--service-type",
    "--uid",
    "--gid",
    "--nice",
    "--working-directory",
    "-E",
    "--setenv",
    "--expand-environment",
    "--on-active",
    "--on-boot",
    "--on-startup",
    "--on-unit-active",
    "--on-unit-inactive",
    "--on-calendar",
    "--timer-property",
    "--path-property",
    "--socket-property",
    "-H",
    "--host",
    "-M",
    "--machine",
];

/// The options of [`TRANSIENT_UNIT_WRAPPER`] that make the invocation WAIT for the unit, and so
/// answer the status the command inside it ended on: `--wait` — "synchronously wait for the
/// transient service to terminate", which propagates what it exited with — and the three forms
/// that run the command in the caller's own place rather than as a service left running
/// (`--scope`, `--pty`, `--pipe`, and the shell `--shell` starts, which is a pty).
pub(super) const TRANSIENT_UNIT_WAITING_OPTIONS: &[&str] = &[
    "--wait", "--scope", "-t", "--pty", "-P", "--pipe", "-S", "--shell",
];

/// The options of [`TRANSIENT_UNIT_WRAPPER`] that CONNECT the unit's streams to the caller, so
/// what the command wrote is what the invocation wrote: a `--scope`, whose command runs in the
/// caller's own context, and the two that attach its streams (`--pty`, `--pipe`, `--shell`).
/// Every other invocation leaves the command's output to the journal.
pub(super) const TRANSIENT_UNIT_CONNECTED_OPTIONS: &[&str] =
    &["--scope", "-t", "--pty", "-P", "--pipe", "-S", "--shell"];

/// The SECONDS a duration word states — `None` for a word that states no duration at all, or
/// one no finite number of seconds can hold.
///
/// One reading for both utilities that take one, which spell it the same way: `sleep`'s time
/// operand and the DURATION of [`DURATION_WRAPPER`] are "a floating point number with an
/// optional suffix: `s` for seconds (the default), `m` for minutes, `h` for hours or `d` for
/// days". What is checked is the SCALED value, which is the one answered: a word near the top
/// of the range states no duration once its suffix is applied to it.
pub(super) fn stated_seconds(operand: &str) -> Option<f64> {
    let (value, unit) = match operand.chars().next_back() {
        Some(suffix @ ('s' | 'm' | 'h' | 'd')) => (
            &operand[..operand.len().saturating_sub(suffix.len_utf8())],
            suffix,
        ),
        _ => (operand, 's'),
    };
    let stated = value.parse::<f64>().ok()?;
    let factor = match unit {
        'm' => 60.0,
        'h' => 3_600.0,
        'd' => 86_400.0,
        _ => 1.0,
    };
    let seconds = stated * factor;
    (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
}

/// The commands an assignment written before them persists in the session for: POSIX's
/// special built-in utilities, for which "variable assignments specified with special
/// built-in utilities remain in effect after the built-in completes". For every other command
/// an assignment before it is that command's environment alone.
pub(super) const PERSISTING_COMMANDS: &[&str] = &[":", ".", "exit", "export", "unset", SET_COMMAND];

/// One OPTION of the shell a program's `set` command turns on or off, out of the options
/// whose effect this session performs.
///
/// Each is an option POSIX gives `set`, and each changes how the commands AFTER it are
/// performed rather than doing anything itself — which is why a session holds them
/// ([`ShellOptions`]) instead of the command answering out of them. An option whose effect
/// this session does not perform is not here, and `set` fails closed for it like every other
/// form no session performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ShellOption {
    /// `-e`, `-o errexit`: "when this option is on, when any command fails … the shell
    /// immediately shall exit".
    ErrExit,
    /// `-u`, `-o nounset`: "the shell shall write a message to standard error when it tries
    /// to expand a variable that is not set and immediately exit".
    NoUnset,
    /// `-o pipefail`: the status of a pipeline is the last command in it that failed, and
    /// zero for one in which none did.
    PipeFail,
}

/// The letter `set` names an option by, for the options that have one: `-e` and `-u`.
/// `pipefail` is named only by `-o`, which is how the shell spells it.
pub(super) fn option_lettered(letter: char) -> Option<ShellOption> {
    match letter {
        'e' => Some(ShellOption::ErrExit),
        'u' => Some(ShellOption::NoUnset),
        _ => None,
    }
}

/// The option `set -o NAME` names, for the options this session performs.
pub(super) fn option_named(name: &str) -> Option<ShellOption> {
    match name {
        "errexit" => Some(ShellOption::ErrExit),
        "nounset" => Some(ShellOption::NoUnset),
        "pipefail" => Some(ShellOption::PipeFail),
        _ => None,
    }
}

/// The letter that names an option by its long NAME instead ([`option_named`]): the word
/// after the one carrying it, wherever in a group of letters it stands — `set -o pipefail`
/// and `set -uo pipefail` are the same option.
pub(super) const LONG_OPTION_LETTER: char = 'o';

/// Which of those options are ON in a session right now — all of them off for a session
/// whose program has not turned one on, which is how a shell starts.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ShellOptions {
    /// See [`ShellOption::ErrExit`].
    pub(super) errexit: bool,
    /// See [`ShellOption::NoUnset`].
    pub(super) nounset: bool,
    /// See [`ShellOption::PipeFail`].
    pub(super) pipefail: bool,
}

/// What the shell writes for the expansion of a variable it holds none of while
/// [`ShellOption::NoUnset`] is on, beside ending the program on a non-zero status:
/// `<name>: parameter not set`, under the name the shell writes its diagnostics with
/// ([`SHELL_NAME`]).
pub(super) const PARAMETER_NOT_SET: &str = "parameter not set";

/// What a shell writes about a command NAME its search resolved nothing for, and the name it
/// writes its own diagnostics under ([`ShellSession::command_not_found`]): a shell prefixes
/// one with the name it was invoked as, and this session is the `sh` a program's command
/// lines are performed by.
pub(super) const COMMAND_NOT_FOUND: &str = "command not found";
/// See [`COMMAND_NOT_FOUND`].
pub(super) const SHELL_NAME: &str = "sh";

/// What a shell writes about a WORD whose expansion it cannot perform
/// ([`ShellSession::not_performed`]): `<word>: bad substitution`, which is what a shell says
/// about a substitution it does not understand.
pub(super) const BAD_SUBSTITUTION: &str = "bad substitution";

/// What this session writes about a REDIRECTION it performs no form of, an ASSIGNMENT it
/// cannot make, and a command FORM it performs nothing of: each is a command that did not run,
/// so each says so ([`ShellSession::not_performed`]). A shell performs all three, so there is
/// no shell wording to take: these are this session's own, written in the one shape a shell's
/// diagnostics take.
pub(super) const REDIRECTION_NOT_PERFORMED: &str = "this redirection is not performed";

/// See [`REDIRECTION_NOT_PERFORMED`].
pub(super) const ASSIGNMENT_NOT_PERFORMED: &str = "this assignment is not performed";

/// See [`REDIRECTION_NOT_PERFORMED`].
pub(super) const COMMAND_FORM_NOT_PERFORMED: &str = "this command form is not performed";

/// What this session writes about a PROGRAM past the bounds a parse of one is given
/// ([`within_parse_bounds`]) and about one reached after the command budget is spent
/// ([`Bounds::commands`]): each is a program that did not run, so each says so. The emulator's
/// own wording, for the emulator's own bounds.
pub(super) const PAST_PARSE_BOUNDS: &str = "this program is past the bounds this shell reads one in";

/// See [`PAST_PARSE_BOUNDS`].
pub(super) const COMMAND_BUDGET_SPENT: &str = "this program has spent the commands one program may run";

/// What a shell writes about a program it could not PARSE, beside the status it exits with for
/// one ([`Statuses::syntax_error`]).
pub(super) const SYNTAX_ERROR: &str = "syntax error";

/// How a diagnostic names a COMPOUND command this session performs no form of — the control
/// flow a shell grammar admits beyond the forms [`ShellSession::run_compound`] performs.
pub(super) const COMPOUND_FORM: &str = "this compound command";

/// Whether the shell PATTERN `pattern` matches `value`, as a `case` clause compares them — and
/// `None` for a pattern this comparison does not READ, which is a command that did not run.
///
/// The comparison is this workspace's one wildcard match
/// ([`crate::iam_authorization::wildcard_match`], case-sensitive as a shell's is), which reads
/// two of the three constructs a `case` pattern is written with: `*` for any run of characters
/// and `?` for one. The third is the BRACKET EXPRESSION (`[abc]`, `[!a-z]`, `[0-9]`), which
/// that match does not read — so a pattern carrying one is answered `None` rather than compared
/// as the literal text it is not: a `case` that silently took another branch for a pattern it
/// did not understand would answer a question nothing decided.
///
/// The pattern arrives EXPANDED, so a wildcard that reached it through a quote is read as the
/// wildcard it spells.
///
/// It is PUBLIC because two sessions of this workspace compare a `case` pattern — this one and
/// the container shell of Amazon ECS — and one comparison is what keeps them from answering
/// differently about the same pattern.
#[must_use]
pub fn case_pattern_matches(pattern: &str, value: &str) -> Option<bool> {
    if pattern.contains(BRACKET_EXPRESSION_OPEN) {
        return None;
    }
    Some(crate::iam_authorization::wildcard_match(
        pattern, value, true,
    ))
}

/// What opens a BRACKET EXPRESSION in a shell pattern, which is the construct
/// [`case_pattern_matches`] does not read.
pub(super) const BRACKET_EXPRESSION_OPEN: char = '[';

/// How a diagnostic names a `case` PATTERN the comparison above does not read.
pub(super) const PATTERN_NOT_PERFORMED: &str = "this pattern is not performed";

/// What a shell writes about the FILE a redirection named and could not be opened or written
/// ([`ShellSession::cannot_create`]): `cannot create <path>`, the words a shell says it in,
/// followed by the path the redirection named.
pub(super) const CANNOT_CREATE: &str = "cannot create";

/// The diagnostic for a WORD this session could not expand: the word as the program wrote it,
/// then what a shell says about a substitution it does not understand
/// ([`BAD_SUBSTITUTION`]).
pub(super) fn bad_substitution(word: &str) -> String {
    format!("{word}: {BAD_SUBSTITUTION}")
}

/// How many bytes of a command a diagnostic NAMES it by ([`shown_command`]).
///
/// The command is a caller's text, and a diagnostic is kept for the caller to read, so what
/// one of them can make this process hold is bounded here. Wide enough for the whole of an
/// ordinary command line.
pub(super) const MAX_SHOWN_COMMAND_BYTES: usize = 512;

/// One command as the program wrote it — its name, then its words — for a diagnostic that has
/// to name it, cut on a character boundary at [`MAX_SHOWN_COMMAND_BYTES`].
pub(super) fn shown_command(name: Option<&str>, words: &[String]) -> String {
    let mut written = String::new();
    for part in name.into_iter().chain(words.iter().map(String::as_str)) {
        if !written.is_empty() {
            written.push(' ');
        }
        written.push_str(part);
        if written.len() >= MAX_SHOWN_COMMAND_BYTES {
            break;
        }
    }
    let mut cut = written.len().min(MAX_SHOWN_COMMAND_BYTES);
    while cut > 0 && !written.is_char_boundary(cut) {
        cut -= 1;
    }
    written.truncate(cut);
    written
}

/// The variable a shell searches a command NAME in the directories of: "PATH … shall be used
/// … to effect command interpretation". Searched over the TREE a session works over and over
/// nothing else ([`ShellSession::performed_tree_program`]).
pub(super) const SEARCH_PATH_VARIABLE: &str = "PATH";

/// The names a NESTED shell of this session is invoked under, which is also the whole of what
/// a resolved program's interpreter line may name: a program of this environment is performed
/// by this session, so a file asking for another interpreter asks for a program the
/// environment has to provide.
///
/// Shared with the callers that resolve a program before handing a line to a session, for the
/// reason [`command_base_name`] is.
pub const NESTED_SHELL_NAMES: &[&str] = &["sh", "bash"];

/// The last component of `path`, which is the name a program is known by.
///
/// Shared with the callers that resolve a program themselves before handing a line to a
/// session (`…lambda…::state::execution::guest_child_process`), so one reading of a program's
/// name serves both.
#[must_use]
pub fn command_base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The interpreter a script's own first line names (`#!/bin/sh`, `#!/usr/bin/env bash`), and
/// `None` for a file that names none — which is a file a shell runs itself.
///
/// The program `env` RUNS the one named after it, so the name read through it is that one.
/// Shared for the reason [`command_base_name`] is: a caller that decides whether it can run a
/// program at all reads its interpreter line the same way the session does.
#[must_use]
pub fn script_interpreter(text: &str) -> Option<String> {
    let line = text.lines().next()?.strip_prefix("#!")?.trim();
    let mut words = line.split_whitespace();
    let first = words.next()?;
    if command_base_name(first) == "env" {
        // `env NAME=VALUE … PROGRAM`: the program is the first word that is neither an
        // assignment nor an option of `env` itself.
        return words
            .find(|word| !word.contains('=') && !word.starts_with('-'))
            .map(str::to_string);
    }
    Some(first.to_string())
}

/// One stream of a finished session as the BYTES it wrote: the session keeps what a command
/// wrote as the LINES of it ([`ShellSession::output`], [`ShellSession::errors`]), so the stream
/// is those lines separated by the newlines between them, closed by one only when the program's
/// own last write was — `ends_with_newline`, which the session answers for each of its two
/// streams ([`ShellSession::output_ends_with_newline`],
/// [`ShellSession::errors_end_with_newline`]). A session that wrote nothing wrote no bytes at
/// all.
///
/// The ONE reading of that for every caller whose API reports a stream's bytes rather than its
/// lines, so two of them cannot differ about it: what such a member carries is what the program
/// wrote, and nothing terminates its last line for it.
#[must_use]
pub fn stream_text(lines: &[String], ends_with_newline: bool) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut written = lines.join("\n");
    if ends_with_newline {
        written.push('\n');
    }
    written
}

/// Hold `line` to `limit` bytes, cut on a character boundary — the ONE ceiling one line of a
/// kept stream is held to, applied wherever a line of it is written
/// ([`ShellSession::output`], [`ShellSession::errors`]).
pub(super) fn within_line_bytes(line: &mut String, limit: usize) {
    if line.len() <= limit {
        return;
    }
    let mut cut = limit;
    while cut > 0 && !line.is_char_boundary(cut) {
        cut -= 1;
    }
    line.truncate(cut);
}

/// What a shell adds to a signal number to report the status of a command a signal ended:
/// "the exit status of a command that terminated because it received a signal shall be
/// reported as greater than 128" — 128 plus the signal's number.
pub const EXIT_SIGNAL_BASE: i32 = 128;

/// The number of the signal a runtime KILLS a process with, which no handler can intercept:
/// `SIGKILL` is signal 9.
pub const SIGKILL_NUMBER: i32 = 9;

/// The status a program ends with when the environment it runs in KILLED it for using more
/// memory than that environment gives it ([`SessionConfig::memory`]): the kill is a
/// `SIGKILL`, so the status is [`EXIT_SIGNAL_BASE`] plus [`SIGKILL_NUMBER`].
pub const KILLED_BY_MEMORY_STATUS: i32 = EXIT_SIGNAL_BASE + SIGKILL_NUMBER;

/// The number of the signal a runtime ENDS a process with when it asks it to stop:
/// `SIGTERM` is signal 15.
pub const SIGTERM_NUMBER: i32 = 15;

/// The status a program ends with when the environment it runs in ENDED it for taking longer
/// than that environment allows it ([`SessionConfig::allowed_time`]): the end is a `SIGTERM`,
/// so the status is [`EXIT_SIGNAL_BASE`] plus [`SIGTERM_NUMBER`].
pub const ENDED_FOR_TIME_STATUS: i32 = EXIT_SIGNAL_BASE + SIGTERM_NUMBER;

/// The statuses a session answers with, so a service whose API reports a status reports the
/// one a shell answers for its own condition.
#[derive(Debug, Clone, Copy)]
pub struct Statuses {
    /// The status of a command that ran to success.
    pub success: i32,
    /// The status of a command that ran and answered failure, which is what the `false`
    /// utility is specified to do ("exit with a status code indicating failure").
    pub failure: i32,
    /// The status a shell reports for a line it could not parse — what `sh` is specified to
    /// exit with on a syntax error it detects.
    pub syntax_error: i32,
    /// The status a shell reports when "the utility to be executed could not be found",
    /// which is what a session answers for every command it provides no program for, for a
    /// command form it does not perform, and for a line past its bounds.
    pub could_not_run: i32,
}

impl Default for Statuses {
    /// The statuses POSIX gives those four conditions.
    fn default() -> Self {
        Self {
            success: 0,
            failure: 1,
            syntax_error: 2,
            could_not_run: 127,
        }
    }
}

/// How much one session may do. Every field is the EMULATOR'S number, not a modelled one:
/// the programs are caller-supplied text, so what one of them can cost is bounded here.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    /// How many commands one session performs before it is given up on. Latched: past it a
    /// line performs nothing at all.
    pub commands: usize,
    /// The longest line a session reads.
    pub command_bytes: usize,
    /// How many grouping indicators or reserved words one line may carry before the session
    /// gives up on reading it — what keeps the grammar's own recursion in range, since a
    /// parser descends once per nested group.
    pub nesting: usize,
    /// How many bytes one word's expansion may produce.
    pub expansion_bytes: usize,
    /// How many bytes ONE line's expansions may materialise at once, which is their SUM.
    pub line_expansion_bytes: usize,
    /// How many bytes of variables one session may hold at once.
    pub session_bytes: usize,
    /// How many variables one session may hold at once, so neither a few long values nor
    /// very many short ones grow the store without a stated ceiling.
    pub session_variables: usize,
    /// How deeply a word's expansion is walked, applied to the pieces a quoted word nests.
    pub word_depth: usize,
    /// How many command substitutions and `sh -c` programs one session performs, which is
    /// what bounds the work a program can reach by nesting one inside another. Each one
    /// also spends a command of [`Bounds::commands`].
    pub substitutions: usize,
    /// How deeply those substitutions and nested `sh -c` programs may nest, which is what
    /// keeps this module's own recursion in range.
    pub substitution_depth: usize,
    /// How many bytes ONE substitution may capture before it has no value at all, which is
    /// also what ONE stage of a pipeline may pass to the stage after it.
    pub substitution_bytes: usize,
    /// How many files one session's own tree holds at once.
    pub files: usize,
    /// How many bytes ONE of those files may hold, which is also how much of a redirected
    /// command's output is collected for it.
    pub file_bytes: usize,
    /// How many bytes the whole tree may hold at once, so neither a few large files nor very
    /// many small ones grow it without a stated ceiling.
    pub tree_bytes: usize,
    /// How many seconds of `sleep` one session may state in total ([`ShellSession::slept`]),
    /// so a caller that honours that time is never asked for an unbounded wait.
    pub sleep_seconds: u64,
}

impl Default for Bounds {
    /// Bounds far above any real program of the kinds these services carry, and far below
    /// what would cost the host anything noticeable.
    fn default() -> Self {
        Self {
            commands: 1_000,
            command_bytes: 16 * 1024,
            nesting: 64,
            expansion_bytes: 64 * 1024,
            line_expansion_bytes: 256 * 1024,
            session_bytes: 1024 * 1024,
            session_variables: 4_096,
            word_depth: 32,
            substitutions: 256,
            substitution_depth: 8,
            substitution_bytes: 64 * 1024,
            files: 256,
            file_bytes: 256 * 1024,
            tree_bytes: 4 * 1024 * 1024,
            sleep_seconds: 300,
        }
    }
}

/// How much of what a program WROTE a session keeps, for a caller that reports it.
///
/// A caller that reports no output leaves this absent, and then nothing is kept at all: the
/// bytes a command writes are not delivered anywhere, so a session that is not asked for
/// them does not grow with them.
#[derive(Debug, Clone, Copy)]
pub struct OutputLimits {
    /// How many lines one session keeps. Past it a line is not kept at all.
    pub lines: usize,
    /// How many bytes ONE kept line may carry. A longer line is TRUNCATED on a character
    /// boundary rather than dropped, so what the program wrote is still reported.
    pub line_bytes: usize,
}

/// What a session is constructed with: its statuses, its bounds, whether it keeps what
/// the program wrote, and how much MEMORY the environment it runs in gives it.
#[derive(Debug, Clone, Copy, Default)]
pub struct SessionConfig {
    /// See [`Statuses`].
    pub statuses: Statuses,
    /// See [`Bounds`].
    pub bounds: Bounds,
    /// See [`OutputLimits`]; `None` keeps no output.
    pub output: Option<OutputLimits>,
    /// How many BYTES of memory the environment this program runs in gives it.
    ///
    /// The CALLER's own fact rather than a bound of this module's — the memory a container's
    /// declaration states for it — and a HARD one: a program whose values would take what it
    /// holds past this much is KILLED where it stands
    /// ([`ShellSession::killed_for_memory`]), because that is what a runtime holding such a
    /// limit does to a process that goes past it. `None` for a caller whose environment
    /// states no such limit, which is held to [`Bounds`] alone.
    pub memory: Option<usize>,
}

/// The characters that open a nested group in a line, counted by [`within_parse_bounds`]: a
/// subshell or command substitution, a brace group or expansion, a bracket expression, and
/// the older command-substitution spelling.
pub(super) const NESTING_INDICATORS: [char; 4] = ['(', '{', '[', '`'];

/// The reserved WORDS that open or close a nested command in a line, counted by
/// [`within_parse_bounds`] beside [`NESTING_INDICATORS`]: the shell's compound commands nest
/// through these rather than through any character, so counting characters alone would leave
/// the grammar's recursion unbounded for a line of `if … then …`. The words that CLOSE one
/// are counted too, which can only make the count higher — an over-count refuses a line and
/// never admits one.
pub(super) const NESTING_WORDS: [&str; 16] = [
    "if", "then", "elif", "else", "fi", "while", "until", "for", "select", "case", "esac", "in",
    "do", "done", "function", "time",
];

/// The characters a reserved word may be glued to in a line: the shell's own separators and
/// operators. A word is counted when it stands between any of these (or whitespace), so
/// `:;if` carries an `if` exactly as `: ; if` does.
pub(super) const WORD_SEPARATORS: [char; 10] = [';', '&', '|', '(', ')', '{', '}', '<', '>', '!'];

/// The path a session's tree keys a file by, for the path a program named — `None` when the
/// program named no path at all.
///
/// A relative path is what a program's commands write, and `./name` and `name` are the same
/// file to them, so the one spelling that differs only in that prefix is folded into it.
/// Nothing else about the path is interpreted: it is a key in this session's own tree, never
/// a path on the host.
pub(super) fn file_path(named: &str) -> Option<String> {
    let trimmed = named.trim();
    let folded = trimmed.strip_prefix("./").unwrap_or(trimmed);
    (!folded.is_empty()).then(|| folded.to_string())
}

/// Whether `line` is inside the bounds a parse is given: its size, and how many nested
/// commands it opens — through a grouping character or a reserved word.
///
/// Checked WITHOUT parsing, which is the point: the parser is what the nesting bound
/// protects. The count can only be higher than the depth a parse descends to, never lower,
/// so it refuses a program and never admits one; a caller that hands this session a whole
/// SCRIPT therefore states the bound for a script's worth of groups, and sizes the stack its
/// run is performed on for that bound (`…ec2…::state::guest_commands`).
///
/// It is deliberately a COUNT and not a measured depth: a depth would have to be measured
/// through the program's quoting and its here-documents to stay an upper bound on what the
/// parse descends to, and a measure that is not an upper bound is no bound at all — a closing
/// character of a quoted word would leave a group it never entered, and a program could then
/// hold the measure near zero while nesting without end.
pub(super) fn within_parse_bounds(line: &str, bounds: &Bounds) -> bool {
    if line.len() > bounds.command_bytes {
        return false;
    }
    let grouped = line
        .chars()
        .filter(|character| NESTING_INDICATORS.contains(character))
        .count();
    let worded = line
        .split(|character: char| character.is_whitespace() || WORD_SEPARATORS.contains(&character))
        .filter(|word| NESTING_WORDS.contains(word))
        .count();
    grouped.saturating_add(worded) <= bounds.nesting
}

/// What one command SUBSTITUTION, or one redirected command, has captured so far.
#[derive(Debug, Default)]
pub(super) struct Capture {
    /// The bytes the commands inside it wrote to standard output.
    pub(super) text: String,
    /// How many of those bytes it may hold: what a file may hold for a redirected command
    /// ([`Bounds::file_bytes`]), and what a substitution may be worth
    /// ([`Bounds::substitution_bytes`]).
    pub(super) limit: usize,
    /// Set once it went past that limit, in which case the write did not happen at all and
    /// the substitution has no value rather than a clipped one.
    pub(super) overflowed: bool,
}
