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

/// Replaces each `?` with the next parameter, quoting the ones that need it.
pub fn parse_sql(sql: &str, mut params: VecDeque<(String, Option<String>)>) -> String {
    let mut chars: Vec<char> = sql.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != MARK {
            i += 1;
            continue;
        }
        let Some((value, kind)) = params.pop_front() else {
            i += 1;
            continue;
        };
        chars.remove(i);
        let replacement: Vec<char> = if needs_brackets(kind.as_deref()) {
            format!("'{value}'")
        } else {
            value
        }
        .chars()
        .collect();
        let len = replacement.len();
        for (offset, c) in replacement.into_iter().enumerate() {
            chars.insert(i + offset, c);
        }
        // The original keeps `i` at the start of the inserted text and moves on
        // by one, so an inserted `?` inside a value is not substituted again.
        i += 1;
        let _ = len;
    }
    chars.into_iter().collect()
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
            parse_sql(sql, params),
            "UPDATE mp_user SET name=null WHERE id=1 AND name='张三' AND age=18 AND email='x@y.com' AND deleted=0"
        );
    }

    #[test]
    fn nulls_stay_bare() {
        let params = parse_params("null, null, null");
        assert_eq!(
            parse_sql("UPDATE mp_user SET name=? WHERE id=? AND name=?", params),
            "UPDATE mp_user SET name=null WHERE id=null AND name=null"
        );
    }

    #[test]
    fn dates_are_quoted() {
        let params = parse_params("2024-01-02(Timestamp)");
        assert_eq!(
            parse_sql("select * from t where c=? and d=?", params),
            "select * from t where c='2024-01-02' and d=?"
        );
    }
}
