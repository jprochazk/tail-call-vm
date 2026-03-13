use std::collections::HashMap;
use std::fmt;

use logos::Logos;

use crate::bytecode::{self, Instruction, OP_ADD, OP_SUB};

// Lexer types

#[derive(Debug, Clone, Copy)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

#[derive(Logos, Debug, Clone, Copy, PartialEq, Eq)]
#[logos(skip r"[ \t\r]+")]
#[repr(u8)]
pub enum TokenKind {
    #[token("+")]
    Plus,
    #[token("-")]
    Minus,
    #[token("=")]
    Eq,
    #[token("(")]
    LParen,
    #[token(")")]
    RParen,
    #[token("\n")]
    Newline,
    #[regex("[0-9]+")]
    Int,
    #[regex("[a-zA-Z_][a-zA-Z0-9_]*")]
    Ident,
    Eof, // sentinel, not produced by logos
}

impl TokenKind {
    fn fixed_len(self) -> Option<u32> {
        match self {
            Self::Plus | Self::Minus | Self::Eq | Self::LParen | Self::RParen | Self::Newline => {
                Some(1)
            }
            Self::Eof => Some(0),
            Self::Int | Self::Ident => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

// Token buffer -- stores kinds and start offsets in parallel arrays.
// Spans for variable-width tokens are reconstructed by re-lexing.

pub struct TokenBuffer<'src> {
    src: &'src str,
    kind: Vec<TokenKind>,
    start: Vec<u32>,
}

impl<'src> TokenBuffer<'src> {
    pub fn lex(src: &'src str) -> Result<Self, CompileError> {
        let mut kind = Vec::new();
        let mut start = Vec::new();

        for (result, span) in TokenKind::lexer(src).spanned() {
            match result {
                Ok(tk) => {
                    kind.push(tk);
                    start.push(span.start as u32);
                }
                Err(()) => {
                    return Err(CompileError {
                        span: Span {
                            start: span.start as u32,
                            end: span.end as u32,
                        },
                        kind: ErrorKind::InvalidToken,
                        source: src.into(),
                    });
                }
            }
        }

        kind.push(TokenKind::Eof);
        start.push(src.len() as u32);

        Ok(Self { src, kind, start })
    }

    fn span_of(&self, index: usize) -> Span {
        let s = self.start[index];
        let kind = self.kind[index];

        if let Some(len) = kind.fixed_len() {
            return Span {
                start: s,
                end: s + len,
            };
        }

        // Re-lex one token so the span stays in sync with the logos grammar.
        let tail = &self.src[s as usize..];
        let mut lexer = TokenKind::lexer(tail);
        let span = match lexer.next() {
            Some(Ok(tk)) => {
                debug_assert_eq!(tk, kind);
                lexer.span()
            }
            _ => unreachable!("re-lex of known token must succeed"),
        };
        Span {
            start: s + span.start as u32,
            end: s + span.end as u32,
        }
    }

    fn token_at(&self, index: usize) -> Token {
        Token {
            kind: self.kind[index],
            span: self.span_of(index),
        }
    }

    fn lexeme(&self, span: Span) -> &'src str {
        &self.src[span.start as usize..span.end as usize]
    }

    fn len(&self) -> usize {
        self.kind.len()
    }
}

struct TokenCursor<'src> {
    buf: &'src TokenBuffer<'src>,
    pos: usize,
}

impl<'src> TokenCursor<'src> {
    fn new(buf: &'src TokenBuffer<'src>) -> Self {
        Self { buf, pos: 0 }
    }

    fn peek(&self) -> TokenKind {
        self.buf.kind[self.pos]
    }

    fn peek_next(&self) -> TokenKind {
        self.buf.kind[(self.pos + 1).min(self.buf.len() - 1)]
    }

    fn advance(&mut self) -> Token {
        let tok = self.buf.token_at(self.pos);
        if self.pos < self.buf.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn lexeme(&self, span: Span) -> &'src str {
        self.buf.lexeme(span)
    }
}

// Errors

#[derive(Debug)]
pub struct CompileError {
    pub span: Span,
    pub kind: ErrorKind,
    source: String,
}

#[derive(Debug)]
pub enum ErrorKind {
    InvalidToken,
    Unexpected { expected: &'static str },
    UndefinedVariable,
    IntegerOutOfRange,
}

fn line_col(src: &str, offset: u32) -> (usize, usize) {
    let off = offset as usize;
    let line = src[..off].bytes().filter(|&b| b == b'\n').count() + 1;
    let col = off - src[..off].rfind('\n').map(|p| p + 1).unwrap_or(0) + 1;
    (line, col)
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (line, col) = line_col(&self.source, self.span.start);
        let lexeme = &self.source[self.span.start as usize..self.span.end as usize];

        write!(f, "{line}:{col}: ")?;
        match &self.kind {
            ErrorKind::InvalidToken => write!(f, "invalid token `{lexeme}`"),
            ErrorKind::Unexpected { expected } => {
                if lexeme.is_empty() {
                    write!(f, "expected {expected}, found end of input")
                } else {
                    write!(f, "expected {expected}, found `{lexeme}`")
                }
            }
            ErrorKind::UndefinedVariable => write!(f, "undefined variable `{lexeme}`"),
            ErrorKind::IntegerOutOfRange => write!(f, "integer out of i16 range: `{lexeme}`"),
        }
    }
}

// Expression descriptors -- tracks where a value lives before it has been
// committed to a register. BinResult leaves the destination as a placeholder
// in the emitted instruction, patched when we know the target register.

#[derive(Debug, Clone, Copy)]
enum ExprDesc {
    Reg(u8),
    Int(i16),
    BinResult(usize), // index into code[], A field not yet assigned
}

// Compiler

struct Compiler<'src> {
    cursor: TokenCursor<'src>,
    source: &'src str,
    code: Vec<Instruction>,
    vars: HashMap<&'src str, u8>,
    next_reg: u8, // next register for a new variable (r0 = return value)
    temp_top: u8, // first free temp register (>= next_reg)
}

pub fn compile(source: &str) -> Result<Vec<Instruction>, CompileError> {
    let buf = TokenBuffer::lex(source)?;
    let mut c = Compiler {
        cursor: TokenCursor::new(&buf),
        source,
        code: Vec::new(),
        vars: HashMap::new(),
        next_reg: 1,
        temp_top: 1,
    };
    c.compile_program()?;
    Ok(c.code)
}

impl<'src> Compiler<'src> {
    fn error(&self, span: Span, kind: ErrorKind) -> CompileError {
        CompileError {
            span,
            kind,
            source: self.source.into(),
        }
    }

    fn skip_newlines(&mut self) {
        while self.cursor.peek() == TokenKind::Newline {
            self.cursor.advance();
        }
    }

    fn alloc_var(&mut self, name: &'src str) -> u8 {
        let reg = self.next_reg;
        self.next_reg += 1;
        self.temp_top = self.next_reg;
        self.vars.insert(name, reg);
        reg
    }

    fn alloc_temp(&mut self) -> u8 {
        let reg = self.temp_top;
        self.temp_top += 1;
        reg
    }

    fn patch_a(code: &mut [Instruction], idx: usize, a: u8) {
        code[idx] = (code[idx] & !(0xFF << 8)) | ((a as u32) << 8);
    }

    fn discharge_to(&mut self, desc: ExprDesc, target: u8) {
        match desc {
            ExprDesc::Reg(r) if r == target => {}
            ExprDesc::Reg(r) => self.code.push(bytecode::mov(target, r)),
            ExprDesc::Int(v) => self.code.push(bytecode::load_int(target, v)),
            ExprDesc::BinResult(idx) => Self::patch_a(&mut self.code, idx, target),
        }
    }

    fn ensure_reg(&mut self, desc: ExprDesc) -> u8 {
        match desc {
            ExprDesc::Reg(r) => r,
            ExprDesc::Int(v) => {
                let r = self.alloc_temp();
                self.code.push(bytecode::load_int(r, v));
                r
            }
            ExprDesc::BinResult(idx) => {
                let r = self.alloc_temp();
                Self::patch_a(&mut self.code, idx, r);
                r
            }
        }
    }

    fn compile_program(&mut self) -> Result<(), CompileError> {
        self.skip_newlines();

        while self.cursor.peek() != TokenKind::Eof {
            let is_assign =
                self.cursor.peek() == TokenKind::Ident && self.cursor.peek_next() == TokenKind::Eq;

            if is_assign {
                self.compile_assignment()?;
            } else {
                let desc = self.compile_expr()?;
                self.discharge_to(desc, 0);
            }

            self.temp_top = self.next_reg;
            self.skip_newlines();
        }

        self.code.push(bytecode::stop());
        Ok(())
    }

    fn compile_assignment(&mut self) -> Result<(), CompileError> {
        let tok = self.cursor.advance();
        let name = self.cursor.lexeme(tok.span);
        self.cursor.advance(); // '='

        let reg = if let Some(&r) = self.vars.get(name) {
            r
        } else {
            self.alloc_var(name)
        };

        let desc = self.compile_expr()?;
        self.discharge_to(desc, reg);
        Ok(())
    }

    /// expr = atom (('+' | '-') atom)*
    fn compile_expr(&mut self) -> Result<ExprDesc, CompileError> {
        let mut lhs = self.compile_atom()?;

        loop {
            let op = match self.cursor.peek() {
                TokenKind::Plus => OP_ADD,
                TokenKind::Minus => OP_SUB,
                _ => break,
            };
            self.cursor.advance();

            let rhs = self.compile_atom()?;
            let lhs_reg = self.ensure_reg(lhs);
            let rhs_reg = self.ensure_reg(rhs);

            let idx = self.code.len();
            self.code
                .push(bytecode::encode_abc(op, 0, lhs_reg, rhs_reg));

            lhs = ExprDesc::BinResult(idx);
        }

        Ok(lhs)
    }

    /// atom = INT | IDENT | '(' expr ')'
    fn compile_atom(&mut self) -> Result<ExprDesc, CompileError> {
        let tok = self.cursor.advance();
        match tok.kind {
            TokenKind::Int => {
                let lexeme = self.cursor.lexeme(tok.span);
                let v: i16 = lexeme
                    .parse()
                    .map_err(|_| self.error(tok.span, ErrorKind::IntegerOutOfRange))?;
                Ok(ExprDesc::Int(v))
            }
            TokenKind::Ident => {
                let name = self.cursor.lexeme(tok.span);
                let &reg = self
                    .vars
                    .get(name)
                    .ok_or_else(|| self.error(tok.span, ErrorKind::UndefinedVariable))?;
                Ok(ExprDesc::Reg(reg))
            }
            TokenKind::LParen => {
                let desc = self.compile_expr()?;
                let close = self.cursor.advance();
                if close.kind != TokenKind::RParen {
                    return Err(self.error(close.span, ErrorKind::Unexpected { expected: "`)`" }));
                }
                Ok(desc)
            }
            _ => Err(self.error(
                tok.span,
                ErrorKind::Unexpected {
                    expected: "expression",
                },
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disasm::disassemble;

    fn compile_and_disasm(source: &str) -> String {
        let code = compile(source).expect("compile failed");
        disassemble(&code)
    }

    #[test]
    fn example_from_spec() {
        insta::assert_snapshot!(compile_and_disasm("a = 1\nb = 1\na + b"));
    }

    #[test]
    fn single_literal() {
        insta::assert_snapshot!(compile_and_disasm("42"));
    }

    #[test]
    fn single_variable() {
        insta::assert_snapshot!(compile_and_disasm("x = 7\nx"));
    }

    #[test]
    fn chained_ops() {
        insta::assert_snapshot!(compile_and_disasm("a = 1\nb = 2\nc = 3\na + b + c"));
    }

    #[test]
    fn parens() {
        insta::assert_snapshot!(compile_and_disasm("a = 10\nb = 20\nc = 30\na + (b + c)"));
    }

    #[test]
    fn reassign_variable() {
        insta::assert_snapshot!(compile_and_disasm("x = 1\nx = x + 2\nx"));
    }

    #[test]
    fn subtraction() {
        insta::assert_snapshot!(compile_and_disasm("a = 10\nb = 3\na - b"));
    }

    #[test]
    fn literal_arithmetic() {
        insta::assert_snapshot!(compile_and_disasm("1 + 2 + 3"));
    }

    #[test]
    fn undefined_variable() {
        let err = compile("x + 1").unwrap_err();
        assert!(matches!(err.kind, ErrorKind::UndefinedVariable));
        insta::assert_snapshot!(err.to_string());
    }

    #[test]
    fn invalid_token() {
        let err = compile("a = 1 @ b").unwrap_err();
        assert!(matches!(err.kind, ErrorKind::InvalidToken));
        insta::assert_snapshot!(err.to_string());
    }

    #[test]
    fn error_line_col() {
        let err = compile("a = 1\nb = 2\na + z").unwrap_err();
        insta::assert_snapshot!(err.to_string());
    }
}
