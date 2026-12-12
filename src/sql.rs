//! `parseSql` / `parseParams` from `MyBatisLogConsoleFilter`.
//!
//! Both are direct ports, including the types that need quoting: the original
//! wraps a value in single quotes when its `(Type)` is one of
//! `String, Date, Time, LocalDate, LocalTime, LocalDateTime, BigDecimal,
//! Timestamp`, and leaves it bare otherwise (`null`, `1(Long)`, …).

use std::collections::VecDeque;

const MARK: char = '?';

fn needs_brackets(kind: Option<&str>) -> bool {
    matches!(
        kind,
        Some("String" | "Date" | "Time" | "LocalDate" | "LocalTime" | "LocalDateTime" | "BigDecimal"
            | "Timestamp")
    )
}


/// How string literals and comments are lexed while substituting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Standard SQL: a literal runs `'…'` with `''` doubling, comments are
    /// `--` and `/* … */`, and a backslash is an ordinary character. Covers
    /// PostgreSQL (`standard_conforming_strings=on`; `#` is an operator) and
    /// ANSI.
    Ansi,
    /// Alias of [`Dialect::Ansi`] named for the database, so settings can be
    /// explicit; the lexing is identical.
    Postgres,
    /// MySQL default (`NO_BACKSLASH_ESCAPES` off): backslash escapes inside
    /// literals (`\'`, `\\`), and `#` starts a line comment.
    MySql,
}

impl Dialect {
    /// Parses the user-facing setting value; unknown values fall back to ANSI.
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("postgres") => Dialect::Postgres,
            Some("mysql") => Dialect::MySql,
            _ => Dialect::Ansi,
        }
    }

    fn backslash_escapes(self) -> bool {
        matches!(self, Dialect::MySql)
    }

    fn hash_starts_comment(self) -> bool {
        matches!(self, Dialect::MySql)
    }
}

/// `"null, 1(Long), 张三(String)"` → `[(null, None), (1, Long), (张三, String)]`.
pub fn parse_params(line: &str) -> VecDeque<(String, Option<String>)> {
    let line = line.trim_end_matches('\n');
    let mut queue = VecDeque::new();
    // `StringUtils.splitByWholeSeparator(line, ", ")` drops empty parts.
    for part in line.split(", ") {
        if part.is_empty() {
            continue;
        }
        // `substringBeforeLast(s, "(")`
        let value = match part.rfind('(') {
            Some(at) => &part[..at],
            None => part,
        };
        // `substringBetween(s, "(", ")")`
        let kind = match (part.find('('), part.rfind(')')) {
            (Some(open), Some(close)) if close > open => Some(part[open + 1..close].to_owned()),
            _ => None,
        };
        queue.push_back((value.to_owned(), kind));
    }
    queue
}

/// Replaces each `?` binding marker with the next parameter, quoting the ones
/// that need it. The scan walks the *original* SQL and appends replacement
/// text without re-reading it, so a `?` inside a parameter value is never
/// substituted again, a `?` inside a string literal or comment stays put, and
/// single quotes inside a value are doubled per SQL escaping.
///
/// Lexing follows `dialect` (see [`Dialect`]): under ANSI/PostgreSQL a
/// backslash is an ordinary character (so `'\'` closes at the second quote)
/// and `#>`/`#>>` are operators; under MySQL `'\'` / `'\\\\'` keep the literal
/// open and `#` starts a line comment.
pub fn parse_sql(
    sql: &str,
    mut params: VecDeque<(String, Option<String>)>,
    dialect: Dialect,
) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    let mut in_string = false;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    while let Some(c) = chars.next() {
        if in_line_comment {
            out.push(c);
            if c == '\n' {
                in_line_comment = false;
            }
            continue;
        }
        if in_block_comment {
            out.push(c);
            if c == '*' && chars.peek() == Some(&'/') {
                out.push(chars.next().unwrap());
                in_block_comment = false;
            }
            continue;
        }
        if in_string {
            out.push(c);
            if dialect.backslash_escapes() && c == '\\' {
                // Backslash escape inside a literal (MySQL default): the next
                // character — a quote or a backslash — is consumed verbatim.
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    // Doubled quote stays inside the literal.
                    out.push(chars.next().unwrap());
                } else {
                    in_string = false;
                }
            }
            continue;
        }
        match c {
            '\'' => {
                in_string = true;
                out.push(c);
            }
            '-' if chars.peek() == Some(&'-') => {
                in_line_comment = true;
                out.push(c);
                out.push(chars.next().unwrap());
            }
            '#' if dialect.hash_starts_comment() => {
                in_line_comment = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'*') => {
                in_block_comment = true;
                out.push(c);
                out.push(chars.next().unwrap());
            }
            MARK => {
                if let Some((value, kind)) = params.pop_front() {
                    if needs_brackets(kind.as_deref()) {
                        out.push('\'');
                        // SQL escapes a single quote inside a literal by doubling it.
                        for inner in value.chars() {
                            if inner == '\'' {
                                out.push('\'');
                            }
                            out.push(inner);
                        }
                        out.push('\'');
                    } else {
                        out.push_str(&value);
                    }
                } else {
                    // No parameters left: keep the marker as in the original.
                    out.push(MARK);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_value_and_type() {
        let params = parse_params("123(String)");
        assert_eq!(params[0].0, "123");
        assert_eq!(params[0].1.as_deref(), Some("String"));
    }

    #[test]
    fn keeps_nulls() {
        assert_eq!(parse_params("null, 1(Long), 张三(String), 18(Integer)").len(), 4);
        assert_eq!(parse_params("1(Long), 张三(String), null, 18(Integer)").len(), 4);
    }

    #[test]
    fn restores_the_statement() {
        let sql = "UPDATE mp_user SET name=? WHERE id=? AND name=? AND age=? AND email=? AND deleted=0";
        let params = parse_params("null, 1(Long), 张三(String), 18(Integer), x@y.com(String)");
        assert_eq!(
            parse_sql(sql, params, Dialect::Ansi),
            "UPDATE mp_user SET name=null WHERE id=1 AND name='张三' AND age=18 AND email='x@y.com' AND deleted=0"
        );
    }

    #[test]
    fn nulls_stay_bare() {
        let params = parse_params("null, null, null");
        assert_eq!(
            parse_sql("UPDATE mp_user SET name=? WHERE id=? AND name=?", params, Dialect::Ansi),
            "UPDATE mp_user SET name=null WHERE id=null AND name=null"
        );
    }

    #[test]
    fn dates_are_quoted() {
        let params = parse_params("2024-01-02(Timestamp)");
        assert_eq!(
            parse_sql("select * from t where c=? and d=?", params, Dialect::Ansi),
            "select * from t where c='2024-01-02' and d=?"
        );
    }

    #[test]
    fn question_mark_in_a_value_is_not_resubstituted() {
        // l0ng-ai review P2 #1: the value `why?` must not lose its `?` to the
        // next binding marker.
        let params = parse_params("why?(String), 7(Long)");
        assert_eq!(
            parse_sql("select * from t where note=? and id=?", params, Dialect::Ansi),
            "select * from t where note='why?' and id=7"
        );
    }

    #[test]
    fn question_mark_inside_a_string_literal_stays() {
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql("select '?' as label from t where id=?", params, Dialect::Ansi),
            "select '?' as label from t where id=7"
        );
    }

    #[test]
    fn quotes_inside_a_value_are_doubled() {
        let params = parse_params("O'Reilly(String)");
        assert_eq!(
            parse_sql("select * from t where name=?", params, Dialect::Ansi),
            "select * from t where name='O''Reilly'"
        );
    }

    #[test]
    fn markers_in_comments_are_left_alone() {
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql("select * -- why? here\nfrom t /* a? b */ where id=? /* x? */", params, Dialect::Ansi),
            "select * -- why? here\nfrom t /* a? b */ where id=7 /* x? */"
        );
    }

    #[test]
    fn postgres_json_hash_operator_is_not_a_comment() {
        // l0ng-ai review round 2, P2: `#>>` / `#>` are PostgreSQL JSON
        // extraction operators; the rest of the line must stay live.
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql("select payload #>> '{customer,name}' from events where id=?", params, Dialect::Postgres),
            "select payload #>> '{customer,name}' from events where id=7"
        );
    }

    #[test]
    fn backslash_escaped_quote_keeps_the_literal_open() {
        // l0ng-ai review round 2, P2: MySQL (NO_BACKSLASH_ESCAPES off) treats
        // \' as an escaped quote — the literal stays open, so the real marker
        // after it is still substituted, and `\\` is an escaped backslash.
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql("select 'it\\'s ? ok' as label from t where id=?", params, Dialect::MySql),
            "select 'it\\'s ? ok' as label from t where id=7"
        );
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql("select 'a\\\\b ? c' as x, d from t where id=?", params, Dialect::MySql),
            "select 'a\\\\b ? c' as x, d from t where id=7"
        );
    }

    #[test]
    fn postgres_standard_string_keeps_backslash_literal() {
        // l0ng-ai review round 3, P2: with standard_conforming_strings=on a
        // backslash is literal, so '\' closes at the second quote and the
        // marker after it is substituted.
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql(r"select '\' as slash from t where id=?", params, Dialect::Postgres),
            r"select '\' as slash from t where id=7"
        );
    }

    #[test]
    fn mysql_mode_lets_backslash_close_then_bind() {
        // Same query under MySQL would read differently; documented behaviour
        // difference between the dialects.
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql(r"select '\' as slash from t where id=?", params, Dialect::MySql),
            r"select '\' as slash from t where id=?"
        );
    }

    #[test]
    fn escaped_quote_inside_a_literal_is_handled() {
        let params = parse_params("7(Long)");
        assert_eq!(
            parse_sql("select 'it''s ? ok' as a, b from t where id=?", params, Dialect::Ansi),
            "select 'it''s ? ok' as a, b from t where id=7"
        );
    }

    #[test]
    fn extra_markers_are_kept_when_params_run_out() {
        let params = parse_params("1(Long)");
        assert_eq!(
            parse_sql("select * from t where a=? and b=? and c=?", params, Dialect::Ansi),
            "select * from t where a=1 and b=? and c=?"
        );
    }
}
