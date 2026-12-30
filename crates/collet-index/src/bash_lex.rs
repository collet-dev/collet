//! Pure incremental Bash completeness pushdown automaton and structural auto-indent
//! calculator (RFC-0004 §2.4.2, Law VI, Issue #19).

use crate::types::NestingDepth;

/// Syntactic completeness verdict for `Enter` dispatch in the 2D multiline line editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completeness {
    /// Input is syntactically balanced and ready to submit to `/bin/bash`.
    Complete,
    /// Input requires continuation lines (insert `\n` + auto-indent instead of `PS2`).
    Incomplete(IncompleteReason),
    /// Stray top-level closer (`fi`, `done`, `esac`, `}`, `)`); submit so Bash reports error.
    UnrecoverableClose,
}

/// Specific reason an input buffer is incomplete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncompleteReason {
    BackslashContinuation,
    UnclosedSingleQuote,
    UnclosedDoubleQuote,
    UnclosedAnsiCQuote,
    TrailingOperator,
    UnclosedSubstitution,
    UnclosedGroup,
    UnclosedCompoundBlock,
    UnclosedHeredoc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuoteState {
    None,
    Single,
    Double,
    AnsiC,
    Backtick,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Frame {
    Subshell,
    CmdSubst,
    ArithSubst,
    BraceGroup,
    IfBlock,
    LoopBlock,
    CaseBlock,
}

#[derive(Debug, Clone)]
struct HeredocSpec {
    delim: String,
    strip_tabs: bool,
}

struct LexState {
    quote: QuoteState,
    escaped: bool,
    in_comment: bool,
    cmd_pos: bool,
    trailing_op: bool,
    heredocs: Vec<HeredocSpec>,
    reading_heredoc_line: bool,
    line_buf: String,
    word_buf: String,
    stack: Vec<Frame>,
    unrecoverable: bool,
}

impl LexState {
    fn new() -> Self {
        Self {
            quote: QuoteState::None,
            escaped: false,
            in_comment: false,
            cmd_pos: true,
            trailing_op: false,
            heredocs: Vec::new(),
            reading_heredoc_line: false,
            line_buf: String::new(),
            word_buf: String::new(),
            stack: Vec::new(),
            unrecoverable: false,
        }
    }

    fn push_frame(&mut self, frame: Frame) {
        if self.stack.len() < usize::from(NestingDepth::MAX.as_u8()) {
            self.stack.push(frame);
        }
    }

    fn pop_matching(&mut self, expected: Frame) {
        if self.stack.last() == Some(&expected) {
            self.stack.pop();
        } else {
            self.unrecoverable = true;
        }
    }

    fn finish_word(&mut self) {
        if self.word_buf.is_empty() {
            return;
        }
        let word = core::mem::take(&mut self.word_buf);
        if self.cmd_pos {
            self.handle_cmd_keyword(&word);
        } else if word == "in" && self.stack.last() == Some(&Frame::CaseBlock) {
            self.cmd_pos = false;
        }
    }

    fn handle_cmd_keyword(&mut self, word: &str) {
        match word {
            "if" => {
                self.push_frame(Frame::IfBlock);
                self.cmd_pos = true;
            }
            "for" | "while" | "until" | "select" => {
                self.push_frame(Frame::LoopBlock);
                self.cmd_pos = word != "for" && word != "select";
            }
            "case" => {
                self.push_frame(Frame::CaseBlock);
                self.cmd_pos = false;
            }
            "{" => {
                self.push_frame(Frame::BraceGroup);
                self.cmd_pos = true;
            }
            "then" | "do" | "else" | "elif" | "!" => {
                self.cmd_pos = true;
            }
            "fi" => {
                self.pop_matching(Frame::IfBlock);
                self.cmd_pos = false;
            }
            "done" => {
                self.pop_matching(Frame::LoopBlock);
                self.cmd_pos = false;
            }
            "esac" => {
                self.pop_matching(Frame::CaseBlock);
                self.cmd_pos = false;
            }
            "}" => {
                self.pop_matching(Frame::BraceGroup);
                self.cmd_pos = false;
            }
            _ => {
                self.cmd_pos = false;
            }
        }
    }

    fn feed_heredoc_char(&mut self, ch: char) {
        if ch == '\n' {
            let line = core::mem::take(&mut self.line_buf);
            if let Some(hd) = self.heredocs.first() {
                let candidate = if hd.strip_tabs {
                    line.trim_start_matches('\t')
                } else {
                    line.as_str()
                };
                if candidate == hd.delim {
                    self.heredocs.remove(0);
                    if self.heredocs.is_empty() {
                        self.reading_heredoc_line = false;
                        self.cmd_pos = true;
                    }
                }
            }
        } else {
            self.line_buf.push(ch);
        }
    }

    fn finalize(mut self) -> Completeness {
        if self.reading_heredoc_line {
            let candidate = match self.heredocs.first() {
                Some(hd) if hd.strip_tabs => self.line_buf.trim_start_matches('\t'),
                _ => self.line_buf.as_str(),
            };
            if self
                .heredocs
                .first()
                .is_some_and(|hd| candidate == hd.delim)
            {
                self.heredocs.remove(0);
            }
        }
        if !self.in_comment && self.quote == QuoteState::None {
            self.finish_word();
        }
        if self.unrecoverable {
            return Completeness::UnrecoverableClose;
        }
        if !self.heredocs.is_empty() {
            return Completeness::Incomplete(IncompleteReason::UnclosedHeredoc);
        }
        match self.quote {
            QuoteState::Single => {
                return Completeness::Incomplete(IncompleteReason::UnclosedSingleQuote);
            }
            QuoteState::Double => {
                return Completeness::Incomplete(IncompleteReason::UnclosedDoubleQuote);
            }
            QuoteState::AnsiC => {
                return Completeness::Incomplete(IncompleteReason::UnclosedAnsiCQuote);
            }
            QuoteState::Backtick => {
                return Completeness::Incomplete(IncompleteReason::UnclosedSubstitution);
            }
            QuoteState::None => {}
        }
        if self.escaped {
            return Completeness::Incomplete(IncompleteReason::BackslashContinuation);
        }
        if let Some(top) = self.stack.last() {
            return Completeness::Incomplete(frame_reason(*top));
        }
        if self.trailing_op {
            return Completeness::Incomplete(IncompleteReason::TrailingOperator);
        }
        Completeness::Complete
    }
}

const fn frame_reason(frame: Frame) -> IncompleteReason {
    match frame {
        Frame::CmdSubst | Frame::ArithSubst => IncompleteReason::UnclosedSubstitution,
        Frame::Subshell | Frame::BraceGroup => IncompleteReason::UnclosedGroup,
        Frame::IfBlock | Frame::LoopBlock | Frame::CaseBlock => {
            IncompleteReason::UnclosedCompoundBlock
        }
    }
}

/// Classify whether `buf` is a complete Bash command or needs continuation lines.
#[must_use]
pub fn check_completeness(buf: &str) -> Completeness {
    let mut st = LexState::new();
    let chars: Vec<char> = buf.chars().collect();
    let mut i: usize = 0;

    while let Some(&ch) = chars.get(i) {
        if st.reading_heredoc_line {
            st.feed_heredoc_char(ch);
            i = i.saturating_add(1);
            continue;
        }
        if st.in_comment {
            if ch == '\n' {
                st.in_comment = false;
                st.cmd_pos = true;
                if !st.heredocs.is_empty() {
                    st.reading_heredoc_line = true;
                }
            }
            i = i.saturating_add(1);
            continue;
        }
        i = step_lex_char(&mut st, &chars, i, ch);
    }

    st.finalize()
}

fn step_lex_char(st: &mut LexState, chars: &[char], i: usize, ch: char) -> usize {
    if st.quote != QuoteState::None {
        step_quoted(st, ch);
        return i.saturating_add(1);
    }
    if st.escaped {
        st.escaped = false;
        if ch != '\n' {
            st.trailing_op = false;
        }
        return i.saturating_add(1);
    }
    step_unquoted(st, chars, i, ch)
}

fn step_quoted(st: &mut LexState, ch: char) {
    match st.quote {
        QuoteState::Single => {
            // Backslash is strictly literal inside single quotes!
            if ch == '\'' {
                st.quote = QuoteState::None;
            }
        }
        QuoteState::Double => {
            if st.escaped {
                st.escaped = false;
            } else if ch == '\\' {
                st.escaped = true;
            } else if ch == '"' {
                st.quote = QuoteState::None;
            }
        }
        QuoteState::AnsiC => {
            if st.escaped {
                st.escaped = false;
            } else if ch == '\\' {
                st.escaped = true;
            } else if ch == '\'' {
                st.quote = QuoteState::None;
            }
        }
        QuoteState::Backtick => {
            if st.escaped {
                st.escaped = false;
            } else if ch == '\\' {
                st.escaped = true;
            } else if ch == '`' {
                st.quote = QuoteState::None;
            }
        }
        QuoteState::None => {}
    }
}

fn step_unquoted(st: &mut LexState, chars: &[char], i: usize, ch: char) -> usize {
    let next = chars.get(i.saturating_add(1)).copied();
    match ch {
        '\\' => {
            st.escaped = true;
            i.saturating_add(1)
        }
        '\'' => {
            st.quote = QuoteState::Single;
            st.trailing_op = false;
            st.cmd_pos = false;
            i.saturating_add(1)
        }
        '"' => {
            st.quote = QuoteState::Double;
            st.trailing_op = false;
            st.cmd_pos = false;
            i.saturating_add(1)
        }
        '`' => {
            st.quote = QuoteState::Backtick;
            st.trailing_op = false;
            st.cmd_pos = false;
            i.saturating_add(1)
        }
        '$' => step_dollar(st, chars, i, next),
        '#' if st.word_buf.is_empty() => {
            st.in_comment = true;
            i.saturating_add(1)
        }
        ' ' | '\t' | '\r' => {
            st.finish_word();
            i.saturating_add(1)
        }
        '\n' => {
            st.finish_word();
            st.cmd_pos = true;
            if !st.heredocs.is_empty() {
                st.reading_heredoc_line = true;
            }
            i.saturating_add(1)
        }
        ';' => {
            st.finish_word();
            st.cmd_pos = true;
            st.trailing_op = false;
            i.saturating_add(1)
        }
        '|' => {
            st.finish_word();
            st.cmd_pos = true;
            st.trailing_op = true;
            if matches!(next, Some('|' | '&')) {
                i.saturating_add(2)
            } else {
                i.saturating_add(1)
            }
        }
        '&' => {
            st.finish_word();
            st.cmd_pos = true;
            if next == Some('&') {
                st.trailing_op = true;
                i.saturating_add(2)
            } else {
                st.trailing_op = false;
                i.saturating_add(1)
            }
        }
        '(' => {
            st.finish_word();
            st.push_frame(Frame::Subshell);
            st.cmd_pos = true;
            st.trailing_op = false;
            i.saturating_add(1)
        }
        ')' => {
            st.finish_word();
            step_close_paren(st, chars, i, next)
        }
        '<' if next == Some('<') => step_heredoc_op(st, chars, i),
        _ => {
            st.trailing_op = false;
            st.word_buf.push(ch);
            i.saturating_add(1)
        }
    }
}

fn step_dollar(st: &mut LexState, chars: &[char], i: usize, next: Option<char>) -> usize {
    st.trailing_op = false;
    if next == Some('\'') {
        st.quote = QuoteState::AnsiC;
        st.cmd_pos = false;
        return i.saturating_add(2);
    }
    if next == Some('(') {
        let next2 = chars.get(i.saturating_add(2)).copied();
        if next2 == Some('(') {
            st.push_frame(Frame::ArithSubst);
            return i.saturating_add(3);
        }
        st.push_frame(Frame::CmdSubst);
        st.cmd_pos = true;
        return i.saturating_add(2);
    }
    st.word_buf.push('$');
    i.saturating_add(1)
}

fn step_close_paren(st: &mut LexState, _chars: &[char], i: usize, next: Option<char>) -> usize {
    st.trailing_op = false;
    if st.stack.last() == Some(&Frame::ArithSubst) && next == Some(')') {
        st.stack.pop();
        st.cmd_pos = false;
        return i.saturating_add(2);
    }
    match st.stack.last() {
        Some(Frame::Subshell | Frame::CmdSubst) => {
            st.stack.pop();
            st.cmd_pos = false;
        }
        Some(Frame::CaseBlock) => {
            st.cmd_pos = true;
        }
        _ => {
            st.unrecoverable = true;
        }
    }
    i.saturating_add(1)
}

fn step_heredoc_op(st: &mut LexState, chars: &[char], i: usize) -> usize {
    st.finish_word();
    let third = chars.get(i.saturating_add(2)).copied();
    if third == Some('<') {
        // Here-string `<<<`: not a multiline heredoc.
        st.trailing_op = false;
        return i.saturating_add(3);
    }
    let (strip_tabs, mut j) = if third == Some('-') {
        (true, i.saturating_add(3))
    } else {
        (false, i.saturating_add(2))
    };
    while matches!(chars.get(j), Some(' ' | '\t')) {
        j = j.saturating_add(1);
    }
    let mut delim = String::new();
    while let Some(&c) = chars.get(j) {
        if c.is_ascii_whitespace() || matches!(c, ';' | '|' | '&' | '(' | ')') {
            break;
        }
        if c != '\'' && c != '"' && c != '\\' {
            delim.push(c);
        }
        j = j.saturating_add(1);
    }
    if !delim.is_empty() {
        st.heredocs.push(HeredocSpec { delim, strip_tabs });
    }
    j
}

/// Compute structural auto-indentation spaces for a newly inserted continuation line.
#[must_use]
pub fn compute_auto_indent(prefix_before_newline: &str) -> usize {
    let last_line = prefix_before_newline.rsplit('\n').next().unwrap_or("");
    let base_indent = last_line.bytes().take_while(|&b| b == b' ').count();
    let trimmed = last_line.trim_end();
    let opens_block = trimmed.ends_with("then")
        || trimmed.ends_with("do")
        || trimmed.ends_with("else")
        || trimmed.ends_with('{')
        || trimmed.ends_with('(')
        || trimmed.ends_with('|')
        || trimmed.ends_with("&&")
        || trimmed.ends_with("||")
        || trimmed.ends_with('\\');
    let extra = if opens_block { 2 } else { 0 };
    base_indent.saturating_add(extra).min(32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_quotes_escapes_compound_blocks_and_heredocs() {
        assert_eq!(check_completeness("echo hello"), Completeness::Complete);
        assert_eq!(
            check_completeness("echo if for done"),
            Completeness::Complete
        );
        assert_eq!(
            check_completeness("echo 'unclosed\\"),
            Completeness::Incomplete(IncompleteReason::UnclosedSingleQuote)
        );
        assert_eq!(
            check_completeness("echo \"unclosed\\\""),
            Completeness::Incomplete(IncompleteReason::UnclosedDoubleQuote)
        );
        assert_eq!(
            check_completeness("cargo test | "),
            Completeness::Incomplete(IncompleteReason::TrailingOperator)
        );
        assert_eq!(
            check_completeness("for x in a b; do\n  echo $x"),
            Completeness::Incomplete(IncompleteReason::UnclosedCompoundBlock)
        );
        assert_eq!(
            check_completeness("for x in a b; do\n  echo $x\ndone"),
            Completeness::Complete
        );
        assert_eq!(
            check_completeness("cat <<EOF\nhello"),
            Completeness::Incomplete(IncompleteReason::UnclosedHeredoc)
        );
        assert_eq!(
            check_completeness("cat <<EOF\nhello\nEOF"),
            Completeness::Complete
        );
        assert_eq!(check_completeness("fi"), Completeness::UnrecoverableClose);
    }

    #[test]
    fn auto_indent_adds_two_spaces_after_block_openers() {
        assert_eq!(compute_auto_indent("for x in a b; do"), 2);
        assert_eq!(compute_auto_indent("  if true; then"), 4);
        assert_eq!(compute_auto_indent("  echo ok"), 2);
    }
}
