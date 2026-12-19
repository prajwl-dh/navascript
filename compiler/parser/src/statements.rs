//! Statement and control-flow parsing.

use navascript_ast::{
    Block, ElseBranch, ExprKind, ForOfStmt, ForStmt, Ident, IfStmt, Param, Span, Stmt, StmtKind,
    SwitchCase, SwitchStmt, TryStmt, VariableDecl, WhileStmt,
};
use navascript_lexer::TokenKind;

use super::parser::Parser;

impl<'a> Parser<'a> {
    pub(super) fn parse_block(&mut self) -> Option<Block> {
        let open = self.expect(TokenKind::LBrace, "expected '{'")?;
        let statements = self.parse_until(
            |kind| matches!(kind, TokenKind::RBrace | TokenKind::Eof),
            Self::parse_stmt,
        );
        let close = self.expect(TokenKind::RBrace, "expected '}'")?;
        Some(Block {
            statements,
            span: Span::new(self.file, open.start as usize, close.end as usize),
        })
    }

    /// An `if`/`else` branch is either a block or one statement (TypeScript
    /// allows `if (x) return;`). A lone statement is wrapped in a synthetic
    /// block so the AST shape stays uniform.
    pub(super) fn parse_branch(&mut self) -> Option<Block> {
        if self.kind() == TokenKind::LBrace {
            return self.parse_block();
        }
        let statement = self.parse_stmt()?;
        let span = statement.span;
        Some(Block {
            statements: vec![statement],
            span,
        })
    }

    pub(super) fn parse_stmt(&mut self) -> Option<Stmt> {
        if !self.enter() {
            return None;
        }
        let result = self.parse_stmt_inner();
        self.leave();
        result
    }

    pub(super) fn parse_stmt_inner(&mut self) -> Option<Stmt> {
        let start = self.current().start;
        let kind = match self.kind() {
            TokenKind::Return => {
                self.bump();
                let value = if self.kind() == TokenKind::Semicolon || self.kind() == TokenKind::Eof
                {
                    None
                } else {
                    Some(self.parse_expr(0)?)
                };
                self.expect_semicolon();
                StmtKind::Return(value)
            }
            TokenKind::If => StmtKind::If(self.parse_if()?),
            TokenKind::While => StmtKind::While(self.parse_while()?),
            TokenKind::Do => StmtKind::DoWhile(self.parse_do_while()?),
            TokenKind::For => self.parse_for()?,
            TokenKind::Break => {
                self.bump();
                self.expect_semicolon();
                StmtKind::Break
            }
            TokenKind::Continue => {
                self.bump();
                self.expect_semicolon();
                StmtKind::Continue
            }
            TokenKind::Throw => {
                self.bump();
                let value = self.parse_expr(0)?;
                self.expect_semicolon();
                StmtKind::Throw(value)
            }
            TokenKind::Try => StmtKind::Try(self.parse_try()?),
            TokenKind::Switch => StmtKind::Switch(self.parse_switch()?),
            TokenKind::LBrace => StmtKind::Block(self.parse_block()?),
            TokenKind::Let | TokenKind::Const | TokenKind::Var => {
                StmtKind::Variable(self.parse_variable_decl()?)
            }
            TokenKind::Semicolon => {
                self.bump();
                StmtKind::Empty
            }
            _ => {
                let expr = self.parse_expr(0)?;
                self.expect_semicolon();
                StmtKind::Expr(expr)
            }
        };
        let end = self.previous_end(start as usize);
        Some(Stmt {
            kind,
            span: Span::new(self.file, start as usize, end),
        })
    }

    pub(super) fn parse_if(&mut self) -> Option<IfStmt> {
        self.bump(); // `if`
        self.expect(TokenKind::LParen, "expected '(' after 'if'")?;
        let condition = self.parse_expr(0)?;
        self.expect(TokenKind::RParen, "expected ')' after condition")?;
        let then_branch = self.parse_branch()?;
        let else_branch = if self.eat(TokenKind::Else) {
            if self.kind() == TokenKind::If {
                Some(ElseBranch::If(Box::new(self.parse_if()?)))
            } else {
                Some(ElseBranch::Block(self.parse_branch()?))
            }
        } else {
            None
        };
        Some(IfStmt {
            condition,
            then_branch,
            else_branch,
        })
    }

    pub(super) fn parse_while(&mut self) -> Option<WhileStmt> {
        self.bump(); // `while`
        self.expect(TokenKind::LParen, "expected '(' after 'while'")?;
        let condition = self.parse_expr(0)?;
        self.expect(TokenKind::RParen, "expected ')' after condition")?;
        let body = self.parse_branch()?;
        Some(WhileStmt { condition, body })
    }

    pub(super) fn parse_do_while(&mut self) -> Option<WhileStmt> {
        self.bump(); // `do`
        let body = self.parse_branch()?;
        self.expect(TokenKind::While, "expected 'while' after 'do' body")?;
        self.expect(TokenKind::LParen, "expected '(' after 'while'")?;
        let condition = self.parse_expr(0)?;
        self.expect(TokenKind::RParen, "expected ')' after condition")?;
        self.expect_semicolon();
        Some(WhileStmt { condition, body })
    }

    /// `for (init; condition; update)` or `for (let x of iterable)`. `of` is
    /// recognised contextually so it remains usable as an ordinary identifier.
    pub(super) fn parse_for(&mut self) -> Option<StmtKind> {
        let start = self.current().start as usize;
        self.bump(); // `for`
        self.expect(TokenKind::LParen, "expected '(' after 'for'")?;
        let init = if self.eat(TokenKind::Semicolon) {
            None
        } else if matches!(
            self.kind(),
            TokenKind::Let | TokenKind::Const | TokenKind::Var
        ) {
            self.bump(); // declaration keyword
            let name = self.parse_ident("expected a variable name")?;
            if self.kind() == TokenKind::Ident && self.current().lexeme == "of" {
                self.bump(); // contextual `of`
                let iterable = self.parse_expr(0)?;
                self.expect(TokenKind::RParen, "expected ')' after for-of header")?;
                let body = self.parse_branch()?;
                return Some(StmtKind::ForOf(ForOfStmt {
                    binding: name,
                    iterable,
                    body,
                    decl: true,
                }));
            }
            let ty = if self.eat(TokenKind::Colon) {
                Some(self.parse_type_annotation()?)
            } else {
                None
            };
            let value = if self.eat(TokenKind::Eq) {
                Some(self.parse_expr(0)?)
            } else {
                None
            };
            self.expect_semicolon();
            let end = self.previous_end(start);
            Some(Box::new(Stmt {
                kind: StmtKind::Variable(VariableDecl {
                    name,
                    ty,
                    init: value,
                }),
                span: Span::new(self.file, start, end),
            }))
        } else {
            let expr = self.parse_expr(0)?;
            if self.kind() == TokenKind::Ident && self.current().lexeme == "of" {
                let binding = match &expr.kind {
                    ExprKind::Ident(name) => Ident {
                        name: name.clone(),
                        span: expr.span,
                    },
                    _ => {
                        self.error("for-of binding must be an identifier", expr.span);
                        Ident {
                            name: String::new(),
                            span: expr.span,
                        }
                    }
                };
                self.bump(); // contextual `of`
                let iterable = self.parse_expr(0)?;
                self.expect(TokenKind::RParen, "expected ')' after for-of header")?;
                let body = self.parse_branch()?;
                return Some(StmtKind::ForOf(ForOfStmt {
                    binding,
                    iterable,
                    body,
                    decl: false,
                }));
            }
            self.expect_semicolon();
            let span = expr.span;
            Some(Box::new(Stmt {
                kind: StmtKind::Expr(expr),
                span,
            }))
        };

        let condition = if self.kind() == TokenKind::Semicolon {
            None
        } else {
            Some(self.parse_expr(0)?)
        };
        self.expect_semicolon();
        let update = if self.kind() == TokenKind::RParen {
            None
        } else {
            Some(self.parse_expr(0)?)
        };
        self.expect(TokenKind::RParen, "expected ')' after for header")?;
        let body = self.parse_branch()?;
        Some(StmtKind::For(ForStmt {
            init,
            condition,
            update,
            body,
        }))
    }

    /// Parse `switch (disc) { case v: stmts... default: stmts... }`. Case
    /// bodies run until the next clause header; fallthrough is a lowering
    /// concern, so the AST keeps clauses in source order.
    pub(super) fn parse_switch(&mut self) -> Option<SwitchStmt> {
        self.bump(); // `switch`
        self.expect(TokenKind::LParen, "expected '(' after 'switch'")?;
        let discriminant = self.parse_expr(0)?;
        self.expect(TokenKind::RParen, "expected ')' after switch discriminant")?;
        self.expect(TokenKind::LBrace, "expected '{' after switch discriminant")?;
        let mut cases = Vec::new();
        let mut seen_default = false;
        while self.kind() != TokenKind::RBrace && self.kind() != TokenKind::Eof {
            let test = if self.eat(TokenKind::Case) {
                let test = self.parse_expr(0)?;
                self.expect(TokenKind::Colon, "expected ':' after case expression")?;
                Some(test)
            } else if self.eat(TokenKind::Default) {
                if seen_default {
                    self.error("multiple default clauses in switch", self.current_span());
                }
                seen_default = true;
                self.expect(TokenKind::Colon, "expected ':' after 'default'")?;
                None
            } else {
                self.error(
                    "expected 'case' or 'default' in switch",
                    self.current_span(),
                );
                return None;
            };
            let mut body = Vec::new();
            while !matches!(
                self.kind(),
                TokenKind::Case | TokenKind::Default | TokenKind::RBrace | TokenKind::Eof
            ) {
                // parse_stmt guarantees advancement through parse_until-style
                // recovery only via parse_block; guard against stalls here.
                let before = self.pos;
                if let Some(stmt) = self.parse_stmt() {
                    body.push(stmt);
                }
                if self.pos == before {
                    self.bump();
                }
            }
            cases.push(SwitchCase { test, body });
        }
        self.expect(TokenKind::RBrace, "expected '}' after switch body")?;
        Some(SwitchStmt {
            discriminant,
            cases,
        })
    }

    /// Parse `try { ... } catch [(e [: T])] { ... } [finally { ... }]`. The
    /// binding and its annotation are both optional (JavaScript forms); the
    /// checker infers an unannotated binding's type from thrown values.
    pub(super) fn parse_try(&mut self) -> Option<TryStmt> {
        let start = self.current().start as usize;
        self.bump(); // `try`
        let body = self.parse_block()?;
        if !self.eat(TokenKind::Catch) {
            self.error(
                "expected 'catch' after 'try' body (a catch clause is required)",
                self.current_span(),
            );
            return None;
        }
        let catch_param = if self.kind() == TokenKind::LBrace {
            None // `catch { ... }` — no binding at all
        } else {
            self.expect(TokenKind::LParen, "expected '(' after 'catch'")?;
            let param_start = self.current().start as usize;
            let name = self.parse_ident("expected a catch binding name")?;
            let ty = if self.eat(TokenKind::Colon) {
                Some(self.parse_type_annotation()?)
            } else {
                None
            };
            self.expect(TokenKind::RParen, "expected ')' after catch binding")?;
            let end = self.previous_end(param_start);
            Some(Param {
                name,
                ty,
                span: Span::new(self.file, param_start, end),
            })
        };
        let catch_body = self.parse_block()?;
        let finally_body = if self.eat(TokenKind::Finally) {
            Some(self.parse_block()?)
        } else {
            None
        };
        let end = self.previous_end(start);
        Some(TryStmt {
            body,
            catch_param,
            catch_body,
            finally_body,
            span: Span::new(self.file, start, end),
        })
    }
}
