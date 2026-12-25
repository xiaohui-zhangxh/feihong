# 飞鸿 Feihong · AI 接入与使用提示（/setup）

你现在读到的是 **飞鸿（Feihong）** 写给 AI 助手的接入提示。读完这一页，你应当能自己把「飞鸿」接入为你的 MCP 工具，并用它给用户递信，不需要用户再解释。

## 一句话
飞鸿是常驻在用户 Mac 顶部状态栏的信封通知应用：你调用一次 `send_letter`，用户屏幕正中央就会从远处飞进一封信，落定后等待用户点击拆开阅读。

**用户可以直接把这句话发给你：**
`读一下 http://127.0.0.1:7421/setup ，按里面的说明完成飞鸿（Feihong）MCP 的安装和使用。`

## 服务已经在运行
- MCP 端点（Streamable HTTP，POST JSON-RPC 2.0）：`http://127.0.0.1:7421/mcp`
- 本提示页：`http://127.0.0.1:7421/setup`
- 备用纯 TCP（NDJSON，一行一条，字段与 `send_letter` 相同）：`127.0.0.1:7420`
- 只监听本机 `127.0.0.1`，无需 API Key。你能读到本页，说明服务正在运行。
- 状态栏飞鸿菜单里的「● MCP」表示最近 60 秒有 AI 客户端接入（亮灯），并显示在线接入数量；`get_status` 返回 `mcp_lit`、`mcp_clients_online`、`mcp_clients`（客户端名、版本、最近请求时间与次数）。

## 第一步：把飞鸿装进你所在的 MCP 客户端

**如果你运行在 OpenCode：**
1. 执行：`opencode mcp add feihong --url http://127.0.0.1:7421/mcp --global`
2. 执行 `opencode mcp list`，确认列表中出现 `feihong`（OpenCode 会自动加载配置变化）。
3. 如果当前会话里还没有 `feihong` 的工具，告诉用户重载或新开一个会话；安装完成后用 `send_letter` 给用户发一封确认信。

**其它 MCP 客户端（Claude Desktop / Claude Code / Cursor / Windsurf 等）：**
在客户端的 MCP 配置里添加一个 Streamable HTTP 服务器（字段名以你的客户端文档为准，常见写法如下），然后按客户端要求重新加载或重启：

```json
{
  "mcpServers": {
    "feihong": {
      "type": "http",
      "url": "http://127.0.0.1:7421/mcp"
    }
  }
}
```

## 第二步：你会得到两个工具

### send_letter —— 递一封信到用户屏幕
| 参数 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `title` | 是 | — | 标题，一句话，≤200 字符 |
| `body` | 否 | `""` | 正文，用 `\n` 分段，≤8000 字符。链接直接写 `https://…`、`www.…` 或 Markdown `[文字](https://…)`；短信用「光讯 / 羊皮纸」时链接在正文里可点击，用「尺素」时正文里显示为 ①② 并在下方「笺注」列出可点。长信会按内容自动加宽，超出屏幕时正文滚动，标题、落款与底部按钮始终可见 |
| `theme` | 否 | `parchment` | 信封皮肤：见下表 |
| `icon` | 否 | 随主题 | 邮票/信头上的小图标（emoji 或 1–2 个字）；默认 signal `✦`、parchment `⚜`、feather `信` |
| `sender` | 否 | `AI 助手` | 寄信人；建议填你自己的名字（如 `OpenCode`、`Claude`） |
| `recipient` | 否 | `你` | 收信人 |
| `sent_at` | 否 | 此刻 | 可选，RFC 3339 时间 |
| `auto_open` | 否 | 未设置 | 自动打开：数字 n = 信封落定后 n 秒自动拆开（0 或 `true` = 落定即打开）；`false` / 省略 = 等用户点击 |
| `auto_close` | 否 | 未设置 | 自动消失：信纸打开后 n 秒自动收起并播放销毁特效（0–3600 秒）；省略 = 等用户关闭 |
| `position` | 否 | `center` | 位置：`center`（居中）、`top-left`、`top-right`、`bottom-left`、`bottom-right`；信封、信纸与销毁特效都在这个位置 |

`theme` 怎么选：
- `parchment`（羊皮纸 · 火漆）：默认；日常、正式、通用消息。
- `signal`（光讯 · 科技未来）：技术、发布、构建、自动化、监控、研发进展。
- `feather`（尺素 · 飞鸽传书）：中国古风短笺，宣纸竖排从右往左读；适合仪式感、个人问候、中文短句，建议正文 ≤60 字；长文会先让竖列变高、再加宽卡片，仍放不下时可左右滑动展读，链接列在下方「笺注」。

**自动播放与位置**：`auto_open` + `auto_close` + `position` 可以把信变成不需要点击的屏幕消息：例如看剧时提醒 `{"theme":"signal","position":"top-right","auto_open":0,"auto_close":6}` 会从屏幕右上角飞入、自动拆开、6 秒后自动收起；用 `center` 则居中显示。`auto_open` 的数字从信封落定后起算；`auto_close` 从信纸打开后起算。OpenCode 的任务开始/结束自动通知见仓库里的 `integrations/opencode/feihong-notify` 插件。

**链接与长信**：标题或正文里的 `https://…` / `www.…` / `mailto:…` 以及 Markdown 链接 `[文字](https://…)` 会在拆信后变成可点击的链接（悬停高亮、手型光标，点击用默认浏览器打开，不会收起信）；句末标点不算链接的一部分。卡片宽度随内容自动调整（短笺保持原宽，长信最宽 720–760 pt，尺素最宽 1000 pt），高度不超过屏幕，超长正文在信纸内滚动或左右滑动，底部「收起 / 折起 / 合笺」按钮始终可见。写给 AI 的建议：链接给完整的 `https://` 地址或 `[文字](url)`，不要只写裸域名。

返回值：`structuredContent.status` 为 `accepted`（已收下，马上弹出）。如果用户开了「免打扰时不接收」，会返回 `isError: true`、`status: "dnd"`，信件被直接拒绝（不弹出，也不暂存）；如果用户暂停了接收，会返回 `isError: true`、`status: "paused"`。

### get_status —— 只读查询
返回是否暂停、是否免打扰、排队等待展示的信有几封、当前是否正在展示，以及实际使用的 TCP/MCP 端口。发信前或用户说“没看到信”时可以先调用它。

## 什么时候该递信
- **适合**：任务完成、需要用户拍板或补充信息、提醒、里程碑、异常需要人处理、一份简短的结果摘要。
- **不要**：为每一步小进展发信；不要连续轰炸。一个有意义的事件最多一封。正文控制在几段以内，把结论放最前面。
- **隐私**：标题和正文会直接显示在用户屏幕上，**不要把密码、密钥、Token、身份证号等敏感信息写进信里**。
- 返回 `dnd`（用户开着「免打扰时不接收」）：这封信被拒绝、没有暂存。告诉用户飞鸿处于免打扰，如确需送达，请用户先在顶部状态栏的飞鸿菜单里取消勾选「免打扰时不接收」再重新发送。
- 返回 `paused`（暂停接收）：提示用户在顶部状态栏的飞鸿菜单里取消「暂停接收信封」后重发。
- 端口：默认自动端口（TCP 从 7420、MCP 从 7421 起，被占用就自动加一）；本页的地址是实际在用的端口。用户也可以配置固定端口。

## 自检（有 shell 时可以直接试）
```sh
# 列出工具
curl -s -X POST http://127.0.0.1:7421/mcp -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'

# 发一封测试信
curl -s -X POST http://127.0.0.1:7421/mcp -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_letter","arguments":{"theme":"signal","sender":"OpenCode","title":"信道自检","body":"MCP 已接通飞鸿。"}}}'
```

或者走备用 TCP：
```sh
echo '{"theme":"parchment","sender":"OpenCode","title":"你好","body":"来自 TCP 的一封信"}' | nc -N 127.0.0.1:7420
```

## 如果连不上
- `http://127.0.0.1:7421/setup` 打不开：飞鸿没有运行，或 MCP 端口不是 7421。请用户启动 `飞鸿.app`（或 `cargo run --release` 产出的 `target/release/feihong`）；用户可在状态栏飞鸿菜单点「复制 AI 接入提示词」拿最新地址。
- 工具装好了但你的客户端看不到：重新加载 MCP 或重启客户端。
- 参数错误时工具会返回可读的 `isError` 说明，按提示修正后重试即可。
