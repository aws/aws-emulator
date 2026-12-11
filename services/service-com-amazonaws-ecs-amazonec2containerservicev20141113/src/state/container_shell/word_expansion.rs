// SPDX-License-Identifier: CC0-1.0

//! How one WORD of a container's program expands: the pieces its parser read, the parameters
//! and command substitutions among them, and the arithmetic a word may carry.
//!
//! Split out of [`super`] so that walk and this expansion each stay one file's worth of one
//! concern; every bound an expansion is held to is the session's own and is stated there.

use super::*;

impl ContainerShell {
    /// `word` with its expansions resolved, or `None` when it carries an expansion this
    /// container cannot resolve.
    ///
    /// The pieces come from `brush-parser`'s word parser, so what is quoted, what is a
    /// parameter expansion, what is a command substitution and what is literal text is the
    /// shell's own reading of the word. A parameter this session holds nothing for expands
    /// to nothing, which is what an unset parameter expands to, and an escape sequence
    /// stands for the character it escapes ([`escaped_text`]). An arithmetic expansion or a
    /// tilde prefix is an expansion whose value this container cannot resolve — it would have
    /// to resolve a home directory it does not have — so the word has no expansion here and
    /// the command carrying it is not run. Nor does a word that expands past
    /// [`MAX_EXPANSION_BYTES`], or one whose expansion would take the command past
    /// [`MAX_LINE_EXPANSION_BYTES`].
    pub(super) fn expand_word<'a>(&'a mut self, word: &str) -> ShellFuture<'a, Option<String>> {
        self.expand_word_at(word, MAX_WORD_DEPTH)
    }

    /// [`Self::expand_word`] with `depth` levels of nesting LEFT rather than the whole budget,
    /// for the expansion of a word that stands INSIDE another one: the text of an arithmetic
    /// expansion is itself expanded ([`Self::expand_arithmetic`]), so that nested expansion
    /// continues this walk's descent instead of starting a fresh one — which is what keeps the
    /// recursion of a word nesting arithmetic inside arithmetic inside [`MAX_WORD_DEPTH`].
    pub(super) fn expand_word_at<'a>(&'a mut self, word: &str, depth: usize) -> ShellFuture<'a, Option<String>> {
        let word = word.to_string();
        Box::pin(async move {
            let options = ::brush_parser::ParserOptions::default();
            let pieces = ::brush_parser::word::parse(&word, &options).ok()?;
            let expanded = self.expand_pieces(pieces, depth, false).await?;
            self.expansion_left = self.expansion_left.checked_sub(expanded.len())?;
            Some(expanded)
        })
    }

    /// [`Self::expand_word`]'s walk over the pieces a word parsed into, with `depth` levels
    /// of quoting left: a word nested past [`MAX_WORD_DEPTH`] has no expansion here, so
    /// this walk's own recursion stays in range whatever the word nests.
    ///
    /// `double_quoted` is whether these pieces stand INSIDE a double-quoted sequence, which
    /// is what decides how an escape sequence reads ([`escaped_text`]).
    pub(super) fn expand_pieces(
        &mut self,
        pieces: Vec<::brush_parser::word::WordPieceWithSource>,
        depth: usize,
        double_quoted: bool,
    ) -> ShellFuture<'_, Option<String>> {
        Box::pin(async move {
            let depth = depth.checked_sub(1)?;
            let mut expanded = String::new();
            for piece in pieces {
                let addition = match piece.piece {
                    ::brush_parser::word::WordPiece::Text(text)
                    | ::brush_parser::word::WordPiece::SingleQuotedText(text) => text,
                    ::brush_parser::word::WordPiece::DoubleQuotedSequence(inner) => {
                        self.expand_pieces(inner, depth, true).await?
                    }
                    ::brush_parser::word::WordPiece::ParameterExpansion(parameter) => {
                        self.expand_parameter(&parameter)?
                    }
                    ::brush_parser::word::WordPiece::CommandSubstitution(program)
                    | ::brush_parser::word::WordPiece::BackquotedCommandSubstitution(program) => {
                        self.expand_substitution(&program).await?
                    }
                    ::brush_parser::word::WordPiece::EscapeSequence(sequence) => {
                        escaped_text(&sequence, double_quoted)?
                    }
                    ::brush_parser::word::WordPiece::ArithmeticExpression(expression) => {
                        // `depth` and not the whole budget: the expression's own text is
                        // expanded, and that expansion is one level further down THIS walk.
                        self.expand_arithmetic(&expression.value, depth).await?
                    }
                    _ => return None,
                };
                if expanded.len().saturating_add(addition.len()) > MAX_EXPANSION_BYTES {
                    return None;
                }
                expanded.push_str(&addition);
            }
            Some(expanded)
        })
    }

    /// The value of an ARITHMETIC expansion (`$((…))`): the number its expression comes to in
    /// this session.
    ///
    /// The text's own parameter expansions are resolved first — `$((count + 1))` and
    /// `$(($count + 1))` are both written — and then the expression is parsed by
    /// `brush-parser`'s arithmetic grammar and evaluated over this session's variables by this
    /// workspace's one reading of shell arithmetic
    /// ([`::service_common::posix_shell_arithmetic`]), so an expansion that ASSIGNS sets the
    /// variable of this session.
    ///
    /// `None` is an expansion with no value, which makes the word carrying it one this
    /// container does not perform: text past the bound a parse is given
    /// ([`within_parse_bounds`], applied to what the expansion materialised rather than only
    /// to the line it came from), an expression nested past the `depth` its word has left,
    /// one that does not parse, one that module does not
    /// evaluate, and one whose arithmetic has no answer (a division by zero, an overflow).
    ///
    /// `depth` is how many levels of nesting the word carrying this expansion has left
    /// ([`Self::expand_word_at`]): resolving the text is a step DOWN that walk, so an
    /// expansion written inside another one spends a level rather than beginning again, and
    /// this recursion ends whatever the text nests.
    pub(super) fn expand_arithmetic<'a>(
        &'a mut self,
        text: &str,
        depth: usize,
    ) -> ShellFuture<'a, Option<String>> {
        let text = text.to_string();
        Box::pin(async move {
            let resolved = self
                .expand_word_at(&text, depth)
                .await
                .unwrap_or_else(|| text.clone());
            // The expansion above can have MATERIALISED text far longer and far more deeply
            // nested than the line itself — a variable's value expands inside the expression
            // — so the same bound a program is read under is applied to it before it reaches
            // a grammar.
            if !within_parse_bounds(&resolved) {
                return None;
            }
            let expression = ::brush_parser::arithmetic::parse(&resolved).ok()?;
            let value =
                ::service_common::posix_shell_arithmetic::evaluate(&expression, MAX_WORD_DEPTH, self)?;
            Some(value.to_string())
        })
    }

    /// The value a parameter expansion resolves to in this session.
    ///
    /// The plain form (`$NAME`, `${NAME}`) is the variable's value, empty when the session
    /// holds none — unless the program asked to be ended by exactly that (`set -u`), in which
    /// case the expansion has no value and the session ends with the shell's own diagnostic
    /// ([`Self::word_failure`]). The default-value form is the value or the default the
    /// expansion names, and WHICH values take the default is the form's own: `${NAME:-WORD}`
    /// substitutes it for a parameter that is unset or empty, `${NAME-WORD}` only for one that
    /// is unset, so a variable the container's environment sets to the empty string keeps it
    /// under the second form — and neither form reads an unset parameter as an error, because
    /// each STATES what to use instead. The length form (`${#NAME}`) is how many characters
    /// that value has. The POSITIONAL parameters are the operands the program was invoked with
    /// ([`script_positional_parameters`]): `$1`, `$2` and so on are those arguments, and one the
    /// invocation gave nothing at expands to nothing, the way an unset parameter does. The
    /// SPECIAL parameters a session answers about itself are resolved too: `$?`, "the decimal
    /// exit status of the most recent pipeline", `$0`, "the name of the shell or shell script",
    /// `$#`, "the number of positional parameters", and `$@`/`$*`, those parameters — joined by
    /// one space, since field splitting is a form this session does not perform. The length form
    /// and the two that remove a prefix or a suffix matching a pattern are this workspace's one
    /// reading of them ([`::service_common::posix_shell_parameter_expansion`]), which the other
    /// session of this workspace resolves through as well; every other form — a substring, a
    /// replacement, an indirection or another special parameter — is one this container does not
    /// resolve.
    ///
    /// The one NAME that is not a value the session holds is the shell's own `RANDOM`: "each
    /// time this parameter is referenced, it expands to a random integer between 0 and 32767",
    /// so each reference is a draw out of this session's own sequence and an assignment to it
    /// seeds that sequence ([`shell_random`], reached through [`Self::named_value`], which is
    /// the one reading of a name every form above and every arithmetic expansion goes
    /// through).
    pub(super) fn expand_parameter(
        &mut self,
        parameter: &::brush_parser::word::ParameterExpr,
    ) -> Option<String> {
        match parameter {
            ::brush_parser::word::ParameterExpr::Parameter {
                parameter: ::brush_parser::word::Parameter::Named(name),
                indirect: false,
            } => {
                let held = self.named_value(name);
                if held.is_none() && self.nounset {
                    self.unset_parameter = Some(name.clone());
                    return None;
                }
                Some(held.unwrap_or_default())
            }
            ::brush_parser::word::ParameterExpr::Parameter {
                parameter:
                    ::brush_parser::word::Parameter::Special(
                        ::brush_parser::word::SpecialParameter::LastExitStatus,
                    ),
                indirect: false,
            } => {
                // "?: Expands to the decimal exit status of the most recent pipeline", which
                // is how a program reads the status of the command before it.
                Some(self.last_status.to_string())
            }
            ::brush_parser::word::ParameterExpr::Parameter {
                parameter:
                    ::brush_parser::word::Parameter::Special(
                        ::brush_parser::word::SpecialParameter::ShellName,
                    ),
                indirect: false,
            } => {
                // "0: Expands to the name of the shell or shell script", which is the name
                // this container's program was invoked under — the one its invocation gave it,
                // and the shell's own for a program invoked with no name at all.
                Some(
                    self.positional
                        .first()
                        .cloned()
                        .unwrap_or_else(|| SHELL_NAME.to_string()),
                )
            }
            ::brush_parser::word::ParameterExpr::Parameter {
                parameter: ::brush_parser::word::Parameter::Positional(position),
                indirect: false,
            } => {
                // "$1, $2, …": the arguments the program was invoked with, which stand after
                // the name at index 0.
                Some(
                    self.positional
                        .get(*position as usize)
                        .cloned()
                        .unwrap_or_default(),
                )
            }
            ::brush_parser::word::ParameterExpr::Parameter {
                parameter:
                    ::brush_parser::word::Parameter::Special(
                        ::brush_parser::word::SpecialParameter::PositionalParameterCount,
                    ),
                indirect: false,
            } => {
                // "#: Expands to the decimal number of positional parameters", which counts the
                // arguments and not the name the program was invoked under.
                Some(self.positional.len().saturating_sub(1).to_string())
            }
            ::brush_parser::word::ParameterExpr::Parameter {
                parameter:
                    ::brush_parser::word::Parameter::Special(
                        ::brush_parser::word::SpecialParameter::AllPositionalParameters { .. },
                    ),
                indirect: false,
            } => {
                // "@" and "*": the positional parameters, joined by one space — this session
                // performs no field splitting, so both forms expand to the same word.
                Some(
                    self.positional
                        .iter()
                        .skip(1)
                        .cloned()
                        .collect::<Vec<String>>()
                        .join(" "),
                )
            }
            ::brush_parser::word::ParameterExpr::UseDefaultValues {
                parameter: ::brush_parser::word::Parameter::Named(name),
                indirect: false,
                test_type,
                default_value,
            } => {
                let drawn = self.named_value(name);
                let held = drawn.as_deref();
                let defaulted = match test_type {
                    // `${NAME:-WORD}`: unset OR null takes the default.
                    ::brush_parser::word::ParameterTestType::UnsetOrNull => {
                        held.is_none_or(str::is_empty)
                    }
                    // `${NAME-WORD}`: only unset takes it.
                    ::brush_parser::word::ParameterTestType::Unset => held.is_none(),
                };
                if defaulted {
                    Some(default_value.clone().unwrap_or_default())
                } else {
                    Some(held.unwrap_or_default().to_string())
                }
            }
            // The forms that compute from the value a variable holds — its length, and the
            // value with a prefix or a suffix matching a pattern removed — read by the ONE
            // reading of them this workspace has.
            other => ::service_common::posix_shell_parameter_expansion::computed(other, |name| {
                self.named_value(name)
            }),
        }
    }
}
