# MyBatis Log for OpenIDEA

English | [简体中文](README.zh-CN.md)

Restores the `Preparing:` / `Parameters:` pairs MyBatis prints to the Run
console into whole, executable SQL — click one, copy it, or insert it at the
caret of the active editor.

![The tool window with captured statements](docs/screenshot-captured.png)

## Features

- **Capture** — subscribes to the Run console and rebuilds every statement
  pair live while your application runs. Nothing is restored from the console
  unless capture is on; turning it off stops collecting immediately.
- **Restore from clipboard** — paste a log (or run the command) and every
  pair in it becomes a statement, even without capture.
- **Searchable list** — every statement shows its kind (SEL / INS / UPD /
  DEL), a one-line preview, and opens the formatted SQL on the right.
- **SQL formatter** — clause-aware pretty-printing (indent, line breaks),
  faithful to the classic Hibernate-style behaviour MyBatis users know.
- **Insert at caret** — double-click a statement or press the button to drop
  it into the editor at the caret (multi-caret aware).
- **Console links** — a `Preparing:` line in any Run console becomes a link
  that opens the tool window.
- **Display settings** — font size, line height, per-kind statement colours,
  copy mode (formatted vs. raw one-liner), side-by-side or stacked layout,
  UI language (English / 中文). Everything applies immediately and persists.

  ![Display settings](docs/screenshot-display-zh.png)
- **History** — statements are kept across IDE restarts (capped, oldest
  evicted first; the cap and the parsing prefixes are configurable in the
  plugin settings page).
- **SQL dialect** — the settings page has a *SQL dialect* option that controls
  how string literals and comments are lexed while substituting parameters:

  | Dialect | String literals | `#` |
  | --- | --- | --- |
  | `ansi` *(default)* | `'\'` closes at the second quote (backslash is literal) | operator, not a comment |
  | `postgres` | same as `ansi` (`standard_conforming_strings=on`; `#>`, `#>>` are operators) | operator |
  | `mysql` | backslash escapes (`\'`, `\\` keep the literal open; `NO_BACKSLASH_ESCAPES` off) | starts a line comment |

  Pick the one your database uses, otherwise a marker inside a literal can be
  missed (MySQL) or a valid query can lose its parameter (PostgreSQL JSON
  extraction).

## Why it needs its capabilities

| Capability | Why |
| --- | --- |
| `run.output` *(optional)* | Read the Run console's stdout, where MyBatis prints the `Preparing:` / `Parameters:` pairs. Optional: without it, capture is unavailable but clipboard restore still works. |
| `clipboard` *(optional)* | Copy a restored statement from the tool window. |
| `clipboard.read` *(optional)* | Read the log you copied when you run "Restore from Clipboard". Only runs on your explicit command. |
| `editor.read` | Find the active editor and its carets to insert into. |
| `editor.write` | Insert the statement text at the caret. |
| `events` | Learn when capture should react to console output. |
| `storage` | Keep your statements and settings across IDE restarts. |

## Build

Requires Rust with the `wasm32-wasip2` target and the `openidea-plugin` CLI
(from an [OpenIDEA](https://github.com/l0ng-ai/openidea) release, or
`cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin`).

```sh
rustup target add wasm32-wasip2
openidea-plugin build     # builds dist/plugin.wasm and validates the package
cargo test                # unit tests
openidea-plugin link      # load it into a local OpenIDEA for development
```

## Enabling MyBatis logging in your application

The plugin needs both console lines. With Spring Boot:

```yaml
mybatis:
  configuration:
    log-impl: org.apache.ibatis.logging.stdout.StdOutImpl
```

Until the console prints them, the tool window waits:

![Waiting for Preparing:/Parameters: lines](docs/screenshot-empty-zh.png)

## License

[Apache-2.0](LICENSE)
