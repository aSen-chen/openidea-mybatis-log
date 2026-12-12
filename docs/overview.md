# MyBatis Log for OpenIDEA

Restores the `Preparing:` / `Parameters:` pairs MyBatis prints to the Run
console into whole, executable SQL — click one, copy it, or insert it at the
caret of the active editor.

![The tool window with captured statements](screenshot-captured.png)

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

  ![Display settings](screenshot-display-zh.png)
- **SQL dialect** — a settings option (`ansi` / `postgres` / `mysql`) controls
  how string literals, backslashes and comments are lexed while substituting
  parameters: PostgreSQL JSON operators (`#>`, `#>>`) keep working, and MySQL
  `\'` escapes round-trip without corrupting values.
- **History** — statements are kept across IDE restarts (capped, oldest
  evicted first; the cap and the parsing prefixes are configurable in the
  plugin settings page).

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

## Enabling MyBatis logging in your application

The plugin needs both console lines. With Spring Boot:

```yaml
mybatis:
  configuration:
    log-impl: org.apache.ibatis.logging.stdout.StdOutImpl
```

Until the console prints them, the tool window waits:

![Waiting for Preparing:/Parameters: lines](screenshot-empty-zh.png)
