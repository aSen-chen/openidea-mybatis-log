# MyBatis Log for OpenIDEA

[English](README.md) | 简体中文

把 MyBatis 打到运行控制台里的 `Preparing:` / `Parameters:` 两行还原成完整、可执行的 SQL —— 点一下即可查看、复制,或直接插入到当前编辑器的光标处。

![工具窗口:已捕获的语句列表与格式化 SQL](docs/screenshot-captured.png)

## 功能

- **捕获** —— 订阅运行控制台,应用运行时实时还原每一对语句。不开捕获就不会从控制台收集;关掉捕获立即停止。
- **从剪贴板还原** —— 粘贴一段日志(或运行对应命令),里面的每一对语句都会成为一条记录,不需要开捕获。
- **语句列表** —— 每条语句带类型标记(SEL / INS / UPD / DEL)和单行预览,点开右侧显示格式化后的 SQL。
- **SQL 格式化** —— 按子句缩进、换行的经典排版风格,与 MyBatis 用户熟悉的 Hibernate 风格一致。
- **插入到光标处** —— 双击语句或点按钮,把 SQL 插入当前编辑器的光标位置(支持多光标)。
- **控制台链接** —— 任何运行控制台里的 `Preparing:` 行都会变成一个链接,点击打开本工具窗口。
- **显示设置** —— 字体大小、行间距、五类语句颜色、复制模式(格式化 / 原始单行)、左右或上下分栏、界面语言(English / 中文)。全部即时生效并持久保存。

  ![显示设置面板](docs/screenshot-display-zh.png)
- **历史记录** —— 语句跨 IDE 重启保留(有上限,先淘汰最旧的;上限与解析前缀可在插件设置页调整)。
- **SQL 方言** —— 设置页新增 *SQL dialect* 选项,控制替换参数时如何识别字符串字面量与注释:

  | 方言 | 字符串字面量 | `#` |
  | --- | --- | --- |
  | `ansi` *(默认)* | `'\'` 在第二个引号处闭合(反斜杠是普通字符) | 运算符,不是注释 |
  | `postgres` | 同 `ansi`(`standard_conforming_strings=on`;`#>`、`#>>` 是运算符) | 运算符 |
  | `mysql` | 反斜杠转义(`\'`、`\\` 使字面量保持打开;即 `NO_BACKSLASH_ESCAPES` 关闭) | 行注释 |

  请按你的数据库选择,否则字面量里的占位符可能漏替换(MySQL),或合法查询丢参数(PostgreSQL JSON 提取)。

## 为什么需要这些能力

| 能力 | 理由 |
| --- | --- |
| `run.output` *(可选)* | 读取运行控制台的标准输出——MyBatis 的 `Preparing:` / `Parameters:` 就打在这里。可选:不授权时无法捕获,但剪贴板还原仍可用。 |
| `clipboard` *(可选)* | 把还原出的语句复制到剪贴板。 |
| `clipboard.read` *(可选)* | 运行「从剪贴板还原」时读取你复制的日志。仅在你主动运行命令时执行。 |
| `editor.read` | 找到当前编辑器和其中的光标位置。 |
| `editor.write` | 把语句文本插入光标处。 |
| `events` | 感知控制台输出、驱动捕获。 |
| `storage` | 跨 IDE 重启保留语句和设置。 |

## 构建

需要 Rust(含 `wasm32-wasip2` target)和 `openidea-plugin` 命令行工具(来自
[OpenIDEA](https://github.com/l0ng-ai/openidea) 发布包,或
`cargo install --locked --git https://github.com/l0ng-ai/openidea ide-host --bin openidea-plugin`)。

```sh
rustup target add wasm32-wasip2
openidea-plugin build     # 构建 dist/plugin.wasm 并校验插件包
cargo test                # 单元测试
openidea-plugin link      # 链接到本机 OpenIDEA 进行开发调试
```

## 在应用里开启 MyBatis 日志

插件需要控制台同时打出这两行。Spring Boot 配置:

```yaml
mybatis:
  configuration:
    log-impl: org.apache.ibatis.logging.stdout.StdOutImpl
```

控制台还没打出这两行时,工具窗口处于等待状态:

![等待 Preparing:/Parameters: 行](docs/screenshot-empty-zh.png)

## 许可证

[Apache-2.0](LICENSE)
