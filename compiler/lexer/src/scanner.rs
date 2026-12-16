//! Byte-level tokenization: trivia, literals, operators and EOF.

use super::token::{LexError, Lexed, Token, TokenKind, keyword};

mod number;
mod string;

/// Whether `ch` may continue an identifier (or follow a bigint suffix without
/// making the suffix part of a longer word).
pub(super) fn is_ident_continue(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// Tokenize UTF-8 source text. Spans are half-open byte offsets.
pub fn tokenize(source: &str) -> Lexed {
    Scanner::new(source).run()
}

struct Scanner<'a> {
    source: &'a str,
    pos: usize,
    tokens: Vec<Token>,
    errors: Vec<LexError>,
    /// Template literal state: inside literal text, plus the brace depth of
    /// each enclosing `${ … }` interpolation (innermost last).
    in_template: bool,
    template_braces: Vec<usize>,
}

impl<'a> Scanner<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            pos: 0,
            tokens: Vec::new(),
            errors: Vec::new(),
            in_template: false,
            template_braces: Vec::new(),
        }
    }

    fn run(mut self) -> Lexed {
        while self.pos < self.source.len() {
            if self.in_template {
                self.scan_template_part();
                continue;
            }
            let ch = self.peek().expect("position is inside the source");
            if ch.is_whitespace() {
                self.advance_char();
                continue;
            }
            if self.starts_with("//") {
                self.skip_line_comment();
                continue;
            }
            if self.starts_with("/*") {
                self.skip_block_comment();
                continue;
            }
            if ch.is_alphabetic() || ch == '_' || ch == '$' {
                self.lex_ident_or_keyword();
                continue;
            }
            if ch.is_ascii_digit() {
                self.lex_number();
                continue;
            }
            if ch == '"' || ch == '\'' {
                self.lex_string();
                continue;
            }
            if ch == '`' {
                self.in_template = true;
                continue;
            }
            self.lex_operator_or_unknown();
        }

        let end = self.source.len() as u32;
        self.tokens.push(Token {
            kind: TokenKind::Eof,
            lexeme: String::new(),
            start: end,
            end,
        });
        Lexed {
            tokens: self.tokens,
            errors: self.errors,
        }
    }

    fn peek(&self) -> Option<char> {
        self.source[self.pos..].chars().next()
    }

    fn starts_with(&self, text: &str) -> bool {
        self.source[self.pos..].starts_with(text)
    }

    fn advance_char(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        self.tokens.push(Token {
            kind,
            lexeme: self.source[start..self.pos].to_owned(),
            start: start as u32,
            end: self.pos as u32,
        });
    }

    fn skip_line_comment(&mut self) {
        while let Some(ch) = self.peek() {
            self.advance_char();
            if ch == '\n' {
                break;
            }
        }
    }

    fn skip_block_comment(&mut self) {
        let start = self.pos;
        self.advance_char();
        self.advance_char();
        while self.pos < self.source.len() && !self.starts_with("*/") {
            self.advance_char();
        }
        if self.starts_with("*/") {
            self.advance_char();
            self.advance_char();
        } else {
            self.errors.push(LexError {
                start: start as u32,
                end: self.pos as u32,
                message: "unterminated block comment".to_owned(),
            });
        }
    }

    fn lex_ident_or_keyword(&mut self) {
        let start = self.pos;
        while self.peek().is_some_and(is_ident_continue) {
            self.advance_char();
        }
        let kind = keyword(&self.source[start..self.pos]);
        self.push(kind, start);
    }

    /// Scan one literal chunk of a template literal, from the opening
    /// backtick (or the `}` resuming after an interpolation) through the
    /// closing backtick or the next `${`.
    fn scan_template_part(&mut self) {
        let start = self.pos;
        let resumed = self.source[start..].starts_with('}');
        self.advance_char(); // opening '`' or resuming '}'
        loop {
            match self.peek() {
                None => {
                    let kind = if resumed {
                        TokenKind::TemplateTail
                    } else {
                        TokenKind::TemplateNoSubstitution
                    };
                    self.push(kind, start);
                    self.in_template = false;
                    self.errors.push(LexError {
                        start: start as u32,
                        end: self.pos as u32,
                        message: "unterminated template literal".to_owned(),
                    });
                    return;
                }
                Some('`') => {
                    self.advance_char();
                    let kind = if resumed {
                        TokenKind::TemplateTail
                    } else {
                        TokenKind::TemplateNoSubstitution
                    };
                    self.push(kind, start);
                    self.in_template = false;
                    return;
                }
                Some('$') if self.starts_with("${") => {
                    self.pos += 2;
                    let kind = if resumed {
                        TokenKind::TemplateMiddle
                    } else {
                        TokenKind::TemplateHead
                    };
                    self.push(kind, start);
                    self.template_braces.push(0);
                    self.in_template = false;
                    return;
                }
                Some('\\') => {
                    let escape_start = self.pos;
                    self.advance_char();
                    self.consume_escape(escape_start);
                }
                Some(_) => {
                    self.advance_char();
                }
            }
        }
    }

    /// Consume digits in `radix`, allowing `_` only between two digits.
    fn lex_operator_or_unknown(&mut self) {
        let start = self.pos;
        // Interpolation braces adjust the template brace depth; the `}` that
        // closes an interpolation resumes template scanning instead of
        // emitting an RBrace token.
        if self.starts_with("{") {
            if let Some(depth) = self.template_braces.last_mut() {
                *depth += 1;
            }
            self.advance_char();
            self.push(TokenKind::LBrace, start);
            return;
        }
        if self.starts_with("}") {
            if let Some(&depth) = self.template_braces.last() {
                if depth == 0 {
                    self.template_braces.pop();
                    self.in_template = true;
                    return;
                }
                *self.template_braces.last_mut().expect("depth checked") -= 1;
            }
            self.advance_char();
            self.push(TokenKind::RBrace, start);
            return;
        }
        let operators: [(&str, TokenKind); 24] = [
            ("?.", TokenKind::QuestionDot),
            ("===", TokenKind::StrictEq),
            ("!==", TokenKind::StrictNotEq),
            ("==", TokenKind::EqEq),
            ("!=", TokenKind::BangEq),
            ("=>", TokenKind::Arrow),
            ("<=", TokenKind::Le),
            (">=", TokenKind::Ge),
            ("&&", TokenKind::AndAnd),
            ("||", TokenKind::OrOr),
            ("**", TokenKind::StarStar),
            ("++", TokenKind::PlusPlus),
            ("--", TokenKind::MinusMinus),
            ("+=", TokenKind::PlusEq),
            ("-=", TokenKind::MinusEq),
            ("*=", TokenKind::StarEq),
            ("/=", TokenKind::SlashEq),
            ("%=", TokenKind::PercentEq),
            ("(", TokenKind::LParen),
            (")", TokenKind::RParen),
            ("{", TokenKind::LBrace),
            ("}", TokenKind::RBrace),
            ("[", TokenKind::LBracket),
            ("]", TokenKind::RBracket),
        ];
        if let Some((text, kind)) = operators
            .iter()
            .find(|(text, _)| self.starts_with(text))
            .map(|(text, kind)| (*text, *kind))
        {
            self.pos += text.len();
            self.push(kind, start);
            return;
        }

        let single = match self.peek() {
            Some(',') => Some(TokenKind::Comma),
            Some(';') => Some(TokenKind::Semicolon),
            Some(':') => Some(TokenKind::Colon),
            Some('.') => Some(TokenKind::Dot),
            Some('+') => Some(TokenKind::Plus),
            Some('-') => Some(TokenKind::Minus),
            Some('*') => Some(TokenKind::Star),
            Some('/') => Some(TokenKind::Slash),
            Some('%') => Some(TokenKind::Percent),
            Some('=') => Some(TokenKind::Eq),
            Some('!') => Some(TokenKind::Bang),
            Some('?') => Some(TokenKind::Question),
            Some('&') => Some(TokenKind::Amp),
            Some('|') => Some(TokenKind::Pipe),
            Some('<') => Some(TokenKind::Lt),
            Some('>') => Some(TokenKind::Gt),
            _ => None,
        };

        match single {
            Some(kind) => {
                self.advance_char();
                self.push(kind, start);
            }
            None => {
                self.advance_char();
                self.push(TokenKind::Unknown, start);
                self.errors.push(LexError {
                    start: start as u32,
                    end: self.pos as u32,
                    message: "unexpected character".to_owned(),
                });
            }
        }
    }
}
