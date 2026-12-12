# Changelog

## 0.1.5
- Bilingual marketplace Overview (English / 简体中文) with real screenshots, via description-file + localized Markdown.
- Marketplace What's New now lists every version from this changelog.

## 0.1.4

- Value encoding follows the SQL dialect: backslashes in parameter values are doubled in `mysql` mode, so Windows paths and `\n`-like sequences survive round-trip. ANSI/PostgreSQL keep them literal. (Review round 4)

## 0.1.3

- Literal lexing is dialect-aware: a new *SQL dialect* setting (`ansi` / `postgres` / `mysql`) controls backslash escapes and `#` comments. PostgreSQL standard strings (`'\'`) and JSON operators (`#>`, `#>>`) work; MySQL `\'` escapes round-trip. (Review round 3)

## 0.1.2

- `#` is no longer treated as a line comment: PostgreSQL JSON operators (`#>`, `#>>`) keep their parameters bindable. (Review round 2)

## 0.1.1

- Parameter values containing `?` are no longer resubstituted; `?` inside SQL string literals and comments stays put; single quotes in values are escaped (`O''Reilly`).
- Console parser state is keyed by run id and stream, so two concurrent runs pair their own Preparing:/Parameters: lines.
- Statement ids start at 0: Copy and Insert at caret work for the first statement.

## 0.1.0

- Initial release: live capture, clipboard restore, statement list with SEL/INS/UPD/DEL kinds, Hibernate-style formatter, insert at caret, console links, display settings (font, colours, copy mode, layout, 中文/EN), history across restarts.
