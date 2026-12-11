//! An SQL pretty-printer in the style of Hibernate's `BasicFormatterImpl`:
//! a tokeniser plus a clause-aware indenter. The tokeniser, the clause sets
//! and every state flag follow that classic behaviour, including its two
//! deliberate quirks — initial indent zero, no leading line separator.

use std::collections::HashSet;
use std::sync::OnceLock;

const WHITESPACE: &[char] = &[' ', '\n', '\r', '\x0c', '\t'];
const INDENT_STRING: &str = "    ";
const INITIAL: &str = "";

fn set(items: &[&'static str]) -> HashSet<&'static str> {
    items.iter().copied().collect()
}

struct Sets {
    begin_clauses: HashSet<&'static str>,
    end_clauses: HashSet<&'static str>,
    logical: HashSet<&'static str>,
    quantifiers: HashSet<&'static str>,
    dml: HashSet<&'static str>,
    misc: HashSet<&'static str>,
}

fn sets() -> &'static Sets {
    static SETS: OnceLock<Sets> = OnceLock::new();
    SETS.get_or_init(|| Sets {
        begin_clauses: set(&["left", "right", "inner", "outer", "group", "order"]),
        end_clauses: set(&["where", "set", "having", "join", "from", "by", "into", "union"]),
        logical: set(&["and", "or", "when", "else", "end"]),
        quantifiers: set(&["in", "all", "exists", "some", "any"]),
        dml: set(&["insert", "update", "delete"]),
        misc: set(&["select", "on"]),
    })
}

#[derive(Default)]
pub struct BasicFormatter;

impl BasicFormatter {
    pub fn format(&self, source: &str) -> String {
        FormatProcess::new(source).perform()
    }
}

/// Java's `StringTokenizer(sql, delimiters, true)`: every delimiter is its own
/// token and is also returned.
fn tokenize(sql: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for c in sql.chars() {
        let delimiter = matches!(
            c,
            '(' | ')' | '+' | '*' | '/' | '-' | '=' | '<' | '>' | '\'' | '`' | '"' | '[' | ']' | ',' | ' '
                | '\n' | '\r' | '\x0c' | '\t'
        );
        if delimiter {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            tokens.push(c.to_string());
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

struct FormatProcess {
    begin_line: bool,
    after_begin_before_end: bool,
    after_by_or_set_or_from_or_select: bool,
    after_values: bool,
    after_on: bool,
    after_between: bool,
    after_insert: bool,
    in_function: i32,
    parens_since_select: i32,
    paren_counts: Vec<i32>,
    after_by_or_from_or_selects: Vec<bool>,
    indent: i32,
    result: String,
    tokens: Vec<String>,
    cursor: usize,
    last_token: Option<String>,
    token: String,
    lc_token: String,
}

impl FormatProcess {
    fn new(sql: &str) -> Self {
        Self {
            begin_line: true,
            after_begin_before_end: false,
            after_by_or_set_or_from_or_select: false,
            after_values: false,
            after_on: false,
            after_between: false,
            after_insert: false,
            in_function: 0,
            parens_since_select: 0,
            paren_counts: Vec::new(),
            after_by_or_from_or_selects: Vec::new(),
            indent: 0,
            result: String::new(),
            tokens: tokenize(sql),
            cursor: 0,
            last_token: None,
            token: String::new(),
            lc_token: String::new(),
        }
    }

    fn next_token(&mut self) -> Option<String> {
        let token = self.tokens.get(self.cursor).cloned();
        if token.is_some() {
            self.cursor += 1;
        }
        token
    }

    fn has_more(&self) -> bool {
        self.cursor < self.tokens.len()
    }

    fn perform(mut self) -> String {
        self.result.push_str(INITIAL);

        while self.has_more() {
            let Some(token) = self.next_token() else { break };
            self.token = token;
            self.lc_token = self.token.to_lowercase();

            // Quoted runs: the original consumes up to the closing quote.
            match self.token.as_str() {
                "'" | "\"" | "[" => {
                    let close = match self.token.as_str() {
                        "'" => "'",
                        "\"" => "\"",
                        _ => "]",
                    };
                    loop {
                        let Some(t) = self.next_token() else { break };
                        self.token.push_str(&t);
                        if t == close || !self.has_more() {
                            break;
                        }
                    }
                }
                _ => {}
            }

            let s = sets();
            if self.after_by_or_set_or_from_or_select && self.token == "," {
                self.comma_after_by_or_from_or_select();
            } else if self.after_on && self.token == "," {
                self.comma_after_on();
            } else if self.token == "(" {
                self.open_paren();
            } else if self.token == ")" {
                self.close_paren();
            } else if s.begin_clauses.contains(self.lc_token.as_str()) {
                self.begin_new_clause();
            } else if s.end_clauses.contains(self.lc_token.as_str()) {
                self.end_new_clause();
            } else if self.lc_token == "select" {
                self.select();
            } else if s.dml.contains(self.lc_token.as_str()) {
                self.update_or_insert_or_delete();
            } else if self.lc_token == "values" {
                self.values();
            } else if self.lc_token == "on" {
                self.on();
            } else if self.after_between && self.lc_token == "and" {
                self.misc();
                self.after_between = false;
            } else if s.logical.contains(self.lc_token.as_str()) {
                self.logical();
            } else if is_whitespace(&self.token) {
                self.white();
            } else {
                self.misc();
            }

            if !is_whitespace(&self.token) {
                self.last_token = Some(self.lc_token.clone());
            }
        }
        self.result
    }

    fn comma_after_on(&mut self) {
        self.out();
        self.indent -= 1;
        self.newline();
        self.after_on = false;
        self.after_by_or_set_or_from_or_select = true;
    }

    fn comma_after_by_or_from_or_select(&mut self) {
        self.out();
        self.newline();
    }

    fn logical(&mut self) {
        if self.lc_token == "end" {
            self.indent -= 1;
        }
        self.newline();
        self.out();
        self.begin_line = false;
    }

    fn on(&mut self) {
        self.indent += 1;
        self.after_on = true;
        self.newline();
        self.out();
        self.begin_line = false;
    }

    fn misc(&mut self) {
        self.out();
        if self.lc_token == "between" {
            self.after_between = true;
        }
        if self.after_insert {
            self.newline();
            self.after_insert = false;
        } else {
            self.begin_line = false;
            if self.lc_token == "case" {
                self.indent += 1;
            }
        }
    }

    fn white(&mut self) {
        if !self.begin_line {
            self.result.push(' ');
        }
    }

    fn update_or_insert_or_delete(&mut self) {
        self.out();
        self.indent += 1;
        self.begin_line = false;
        if self.lc_token == "update" {
            self.newline();
        }
        if self.lc_token == "insert" {
            self.after_insert = true;
        }
    }

    fn select(&mut self) {
        self.out();
        self.indent += 1;
        self.newline();
        self.paren_counts.push(self.parens_since_select);
        self.after_by_or_from_or_selects.push(self.after_by_or_set_or_from_or_select);
        self.parens_since_select = 0;
        self.after_by_or_set_or_from_or_select = true;
    }

    fn out(&mut self) {
        self.result.push_str(&self.token);
    }

    fn end_new_clause(&mut self) {
        if !self.after_begin_before_end {
            self.indent -= 1;
            if self.after_on {
                self.indent -= 1;
                self.after_on = false;
            }
            self.newline();
        }
        self.out();
        if self.lc_token != "union" {
            self.indent += 1;
        }
        self.newline();
        self.after_begin_before_end = false;
        self.after_by_or_set_or_from_or_select =
            self.lc_token == "by" || self.lc_token == "set" || self.lc_token == "from";
    }

    fn begin_new_clause(&mut self) {
        if !self.after_begin_before_end {
            if self.after_on {
                self.indent -= 1;
                self.after_on = false;
            }
            self.indent -= 1;
            self.newline();
        }
        self.out();
        self.begin_line = false;
        self.after_begin_before_end = true;
    }

    fn values(&mut self) {
        self.indent -= 1;
        self.newline();
        self.out();
        self.indent += 1;
        self.newline();
        self.after_values = true;
    }

    fn close_paren(&mut self) {
        self.parens_since_select -= 1;
        if self.parens_since_select < 0 {
            self.indent -= 1;
            self.parens_since_select = self.paren_counts.pop().unwrap_or(0);
            self.after_by_or_set_or_from_or_select =
                self.after_by_or_from_or_selects.pop().unwrap_or(false);
        }
        if self.in_function > 0 {
            self.in_function -= 1;
        } else if !self.after_by_or_set_or_from_or_select {
            self.indent -= 1;
            self.newline();
        }
        self.out();
        self.begin_line = false;
    }

    fn open_paren(&mut self) {
        if is_function_name(self.last_token.as_deref()) || self.in_function > 0 {
            self.in_function += 1;
        }
        self.begin_line = false;
        if self.in_function > 0 {
            self.out();
        } else {
            self.out();
            if !self.after_by_or_set_or_from_or_select {
                self.indent += 1;
                self.newline();
                self.begin_line = true;
            }
        }
        self.parens_since_select += 1;
    }

    fn newline(&mut self) {
        self.result.push('\n');
        for _ in 0..self.indent.max(0) {
            self.result.push_str(INDENT_STRING);
        }
        self.begin_line = true;
    }
}

fn is_function_name(tok: Option<&str>) -> bool {
    let Some(tok) = tok else { return false };
    if tok.is_empty() {
        return false;
    }
    let begin = tok.chars().next().unwrap_or('\0');
    let is_identifier = begin.is_alphabetic() || begin == '_' || begin == '"';
    let s = sets();
    is_identifier
        && !s.logical.contains(tok)
        && !s.end_clauses.contains(tok)
        && !s.quantifiers.contains(tok)
        && !s.dml.contains(tok)
        && !s.misc.contains(tok)
}

fn is_whitespace(token: &str) -> bool {
    token.chars().count() == 1 && WHITESPACE.contains(&token.chars().next().unwrap_or('\0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every expectation below is the formatter's own verified output (the
    // unit tests lock it in).

    #[test]
    fn select_is_indented() {
        let out = BasicFormatter.format("select id, name from t where a = ? and b = ?");
        assert_eq!(out, "select\n    id,\n    name \nfrom\n    t \nwhere\n    a = ? \n    and b = ?");
    }

    #[test]
    fn function_parens_stay_inline() {
        let out = BasicFormatter.format("select count(*) from t");
        assert_eq!(out, "select\n    count(*) \nfrom\n    t");
    }

    #[test]
    fn quoted_string_is_one_token() {
        let out = BasicFormatter.format("select * from t where name = 'a b'");
        assert!(out.contains("'a b'"), "{out}");
    }

    #[test]
    fn update_breaks_after_keyword() {
        let out = BasicFormatter.format("update t set a = 1 where id = 2");
        assert_eq!(out, "update\n    t \nset\n    a = 1 \nwhere\n    id = 2");
    }
}
