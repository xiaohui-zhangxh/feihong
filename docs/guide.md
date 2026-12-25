# 飞鸿 · Feihong

> 项目代号 `feihong` · 开源仓库 https://github.com/xiaohui-zhangxh/feihong · MIT License

飞鸿（Feihong）：一封来自星空的中国古代书信。macOS 顶部状态栏里的「收信」应用：监听一个本地 TCP 端口，收到一条 JSON 就是一封信。信封从屏幕远处飞来、落定、展平，停在你眼前；点一下拆开，展开信纸。三套皮都内置：**光讯（科技未来）**、**羊皮纸 · 火漆（欧洲中世纪）**、**尺素 · 飞鸽传书（中国古代）**；每套皮都配了自己的开源字体（全部 SIL OFL 1.1，子集随程序静态编译，离线可用，见《字体与排版》）。拆开后的信纸支持**可点击链接**（点一下用默认浏览器打开），**卡片宽度随内容自适应**，超长正文在信纸内滚动，不会跑出屏幕（见《链接、自适应宽度与长信滚动》）。

界面用 OpenCode 开源的 Rust 原生 UI 框架 **Rune** 绘制（Metal GPU 渲染，无 WebView / Electron / Chromium），应用壳、状态栏、TCP 与队列全部是 Rust。

同时内置给 AI 用的 **MCP 接口**（Streamable HTTP，默认 `127.0.0.1:7421/mcp`）和写给 AI 的 **`/setup` 提示页**（`http://127.0.0.1:7421/setup`）：把这条 URL 丢给你的 AI 客户端，它读完就知道怎么把飞鸿接成 MCP 工具并开始递信。MCP 有「亮灯 + 接入数量」：菜单里的 `● MCP` 表示最近 60 秒有客户端在用，状态栏图标的信封右上角会亮起一个小圆点。

**名字与图标**：名字取自「鸿雁传书 / 飞鸿」，指一封从远处飞来的信。图标是一张竖式古信笺：外太空的深蓝星夜（极淡的星汉）里，一张宣纸信纸微斜着停着——朱丝栏双框、右上「台启」、左上「飞鸿缄」、左下朱砂方印「信」，顶部小字「尺素」。没有羽毛、星球、流星等功能性很强的装饰；来源见 `assets/icon.svg`（`icon.png` 1024 / `icon.icns`）。

---

## 快速开始

```sh
cd feihong
cargo run --release                # 直接运行，状态栏出现信封图标
# 或
./scripts/build-app.sh             # 生成 dist/飞鸿.app 与安装包（带封面的 dmg + zip）
open dist/飞鸿.app
```

端口默认**自动**：TCP 从 `7420` 起、MCP 从 `7421` 起，被占用就自动加一（TCP 先绑，MCP 再绑，所以 7420 被占时是 TCP 7421 + MCP 7422）。实际在用的端口显示在菜单里，`/health` 与 `/setup` 里的地址也会自动跟着变。

发一封信（新开一个终端，把端口换成菜单里显示的 TCP 端口）：

```sh
python3 scripts/send.py --title '今晚 8 点发布窗口已确认' \
  --body '发布窗口定在今晚 20:00，相关同学已同步。'
```

或直接 `nc`：

```sh
echo '{"theme":"parchment","sender":"小秘书","title":"测试信件","body":"你好"}' | nc -N 127.0.0.1 7420
```

三套皮肤都看一遍：

```sh
python3 scripts/send.py --theme signal --icon '✦' --title '今晚 8 点发布窗口已确认' --body '……'
python3 scripts/send.py --theme parchment --icon '⚜' --title '今晚 8 点发布窗口已确认' --body '……'
python3 scripts/send.py --theme feather --icon '信' --title '发布之期已定' \
  --body '发布窗口定于今晚八时，诸事已备。回滚之策与值守名录，俱录于此。'
```

`scripts/demo.sh` 会按间隔依次发这三封。

### 端口配置

配置端口就是**固定端口**：固定端口一旦被占用，不会再自动加一，而是弹出一封信封警告说明是哪个端口、怎么排查，同时在后台继续重试；端口空出来后自动恢复监听。

优先级从低到高：内置自动默认 → 配置文件 → 环境变量 → 命令行参数。

| 方式 | 写法 | 说明 |
|---|---|---|
| 自动（默认） | 不配置 | TCP 从 7420、MCP 从 7421 起找第一个空闲端口 |
| 配置文件 | `~/Library/Application Support/Feihong/config.json`：`{"tcp_port": 7420, "mcp_port": 7421}` | 两个键都可选，写哪个固定哪个；`FEIHONG_CONFIG=/path/to/config.json` 可换路径 |
| 环境变量 | `FEIHONG_PORT=7420`、`FEIHONG_MCP_PORT=7421` | 设为固定端口 |
| 命令行 | `--port 7420` / `-p 7420` / `--port=7420`，`--mcp-port 7421` / `--mcp-port=7421` | 设为固定端口 |

固定端口被占用时：

- 弹出「光讯」主题的警告信：`TCP 端口 7420 被占用` 或 `MCP 端口 7421 被占用`，正文带排查命令（`lsof -nP -iTCP:<port> -sTCP:LISTEN`）与修改方法；同一端口持续被占只弹一次，端口恢复后再被占会再弹。
- 菜单对应的状态行显示 `✕ 端口 <N> 被占用（…）` / `MCP 端口 <N> 被占用（…）`。
- 固定端口占用时仍会用实际成功监听的端口重试；警告信在免打扰下也会弹出（属于系统提示，不是来信）。

测试用环境变量：`FEIHONG_START_DND=1`（启动即免打扰）、`FEIHONG_START_PAUSED=1`（启动即暂停、不绑 TCP）、`FEIHONG_MCP_ACTIVE_MS=4000`（MCP 灯亮窗口，默认 60000）。

---

## 分发给别人：未签名安装

本应用没有 Apple 开发者签名 / 公证。别人从浏览器、AirDrop、微信等收到压缩包后，macOS 会给文件加上隔离属性（`com.apple.quarantine`），双击 App 常见提示**「信封」已损坏，无法打开。你应该将它移到废纸篓**——这不是文件坏了，清掉隔离属性即可。

构建会生成分发物（`./scripts/build-app.sh`）：

| 文件 | 内容 |
|---|---|
| `dist/Feihong-0.6.0-macOS.dmg` | **带封面的安装盘**：宣纸质感封面、标题「飞鸿 FEIHONG」、从飞鸿指向 Applications 的虚线箭头与「拖动安装 / 一键复制到『应用程序』」提示；窗口内是 `飞鸿.app`、`Applications` 快捷方式（拖进去即装）、`安装飞鸿.command`、`安装说明.txt`。卷图标为飞鸿图标。由 `dmgbuild` 按 `packaging/dmg-settings.py` 生成（窗口 680×460，背景 `assets/dmg-background.png` + `@2x`）。 |
| `dist/Feihong-0.6.0-macOS.zip` | `飞鸿.app` + `安装飞鸿.command` + `安装说明.txt`（UTF-8 文件名，保留可执行位） |
| `dist/飞鸿-0.6.0-macOS/` | 同一份暂存目录 |

实拍封面：`docs/verification/dmg-cover.png`。

收件人照着 `安装说明.txt` 做即可，两种方式：

1. **推荐：从 DMG 拖一下** —— 双击 `Feihong-0.6.0-macOS.dmg`，把窗口左边「飞鸿」拖到右边「Applications」，首次打开被拦截时运行 `安装飞鸿.command`（右键 → 打开）或在终端执行一行 `xattr`（见下）。
2. **安装助手** —— 解压 zip（或从 DMG 拷出 `安装飞鸿.command`）后右键 `安装飞鸿.command` → 打开（弹窗再点打开）→ 它自动清除隔离属性、复制到 `/Applications/飞鸿.app`、校验并启动；也可手动：
   ```sh
   xattr -dr com.apple.quarantine /Applications/飞鸿.app
   ```
   若只提示「无法验证开发者」可右键 → 打开，或到「系统设置 → 隐私与安全性 → 仍要打开」；报「已损坏」时以 `xattr` 或安装助手为准。

完整图文说明与常见问题见 `docs/INSTALL.md`；安装包内同时带一份纯文本 `安装说明.txt`。本构建是 **Apple Silicon（arm64）**、macOS 13+。

---

## 给 AI 用：MCP、`/setup` 与接入灯

应用同时在本机开一个 HTTP 服务（默认 `127.0.0.1:7421`；自动端口时以菜单/`/health` 为准）：

| URL | 作用 |
|---|---|
| `GET /setup` | **写给 AI 的提示词**。无浏览器请求返回 Markdown；浏览器打开（`Accept: text/html`）返回带「一键复制提示词」的页面。入口处的提示词是：`读一下 http://127.0.0.1:7421/setup ，按里面的说明完成飞鸿（Feihong）MCP 的安装和使用。` 内容讲清信封是什么、怎么加进 AI 客户端 MCP 配置、工具与参数、`theme` 怎么选、何时该递信、隐私提醒、自检 `curl`、端口与排障。 |
| `POST /mcp` | MCP 端点（Streamable HTTP，无状态，JSON-RPC 2.0）：`initialize`（返回 `Mcp-Session-Id` 响应头）、`ping`、`tools/list`、`tools/call`；通知返回 `202`；支持 JSON 数组批量；响应为 `application/json`。 |
| `GET /` | 概览（浏览器打开 /setup 同款页面；其它请求返回 Markdown 链接页） |
| `GET /health` | JSON 健康检查：`paused`、`dnd`、`mcp_lit`、`mcp_clients_online`、`mcp_clients_total`、`mcp_clients[]`、版本与实际地址 |

内置 MCP 工具：

- **`send_letter`**：递一封信到用户屏幕。参数同 TCP 协议：`title` 必填；`body`、`theme`、`icon`、`sender`、`recipient`、`sent_at` 可选；`sender` 缺省为 `AI 助手`。成功返回 `structuredContent.status: accepted`（正在飞入）。**免打扰时不接收**：返回 `isError: true, status: "dnd"`，信被直接拒绝、不弹也不暂存；暂停接收时返回 `isError: true, status: "paused"`；缺标题等参数错误返回 `isError: true` 与可读中文原因。
- **`get_status`**：只读查询 `paused / dnd / queue_len / showing / tcp_listening / mcp_listening / tcp_port / mcp_port`，以及 `mcp_lit`、`mcp_clients_online`、`mcp_clients_total`、`mcp_clients[{name, version, online, seconds_ago, requests}]`。

### 接入数量与亮灯

- **什么算一个接入客户端**：在 `/mcp` 上调用过 `initialize` 的客户端按 `clientInfo.name + version` 去重计数（如 `OpenCode 2.6.7`、`Claude 1.2.3`）；`initialize` 返回 `Mcp-Session-Id`，后续带该头的请求都计入同一客户端并累加 `requests`；没带会话头的请求归到最近一次 `initialize` 的客户端，从未初始化过则记为「未标识客户端」。最多保留 32 个，按最近活跃淘汰。
- **亮灯**（`mcp_lit`）：最近 60 秒内有任何 `/mcp` 请求就亮（`GET /health`、`/setup` 不算）。超时没有请求就自动熄灭；窗口可用 `FEIHONG_MCP_ACTIVE_MS` 调整。
- **状态栏图标**：亮灯时信封右上角出现一个小圆点（带镂空光圈）；熄灭后回到普通信封图标。
- **菜单**：亮灯时显示 `● MCP · 已接入 N 个 AI 客户端 · 127.0.0.1:<port>/mcp`；从未接入显示 `○ MCP · 尚未接入 AI 客户端 · …`；曾接入但都超时显示 `○ MCP · 暂无在线客户端（共接入过 N 个）· …`。有客户端记录时还会有子菜单 `已接入的 AI 客户端（N）`，每行 `名字 版本 · 最近活跃 · 请求数`，离线标记 `· 离线`。

客户端接入（`/setup` 里有完整步骤）：

- **OpenCode**：`opencode mcp add feihong --url http://127.0.0.1:7421/mcp --global`，再 `opencode mcp list` 确认；配置热加载，如果当前会话还没有 `feihong` 工具，重载或新开会话。
- **其他 MCP 客户端**（Claude Desktop / Claude Code / Cursor / Windsurf 等）：在 `mcpServers` 里加 `"feihong": { "type": "http", "url": "http://127.0.0.1:7421/mcp" }`，重新加载/重启客户端。

说明：`/setup` 的静态副本在 `docs/setup.md`（默认端口版）；菜单「复制 AI 接入提示词」把上面那句提示词（含当前实际端口）放进剪贴板，「打开 AI 接入说明」用默认浏览器打开 `http://127.0.0.1:<mcp_port>/setup`。MCP 与 TCP 共用同一份队列和状态：暂停接收时 `/setup` 仍可读、但 `send_letter` 返回 `paused`；免打扰时不接收（返回 `dnd`，不暂存）。MCP 服务只监听 `127.0.0.1`。`/health` 的 `app` 字段为 `feihong`，`initialize` 的 `serverInfo` 为 `{"name":"feihong","title":"飞鸿 Feihong"}`。

---

## 状态栏与操作

状态栏只留一个信封小图标（亮灯时右上角带圆点）；点一下打开菜单：

| 菜单项 | 行为 |
|---|---|
| `● 正在收听 · 127.0.0.1:<port>` / `○ 已暂停接收` / `✕ 端口 … 被占用` | TCP 状态行（禁用）；绑定失败显示原因，后台每 1.5 秒重试；固定端口占用时另弹警告信 |
| `● MCP · 已接入 N 个 AI 客户端 · 127.0.0.1:<port>/mcp` | MCP 状态行（禁用）；`●` 亮灯 / `○` 未亮，带在线接入数量 |
| `已接入的 AI 客户端（N）▸` | 有客户端时出现：列出每个客户端（名字、版本、最近活跃、请求数、是否离线） |
| `暂停接收信封` | **关闭 TCP 监听 socket**，端口连不上（connection refused）；再点恢复重新绑定；MCP 不受影响 |
| `免打扰时不接收` | 勾选后：TCP 回 `{"ok":false,"status":"dnd"}`、MCP `send_letter` 返回 `isError + dnd`；**不弹出也不暂存**，正在排队的信也清空；取消勾选只恢复接收，不补发 |
| `发一封测试信 ▸` | 光讯 / 羊皮纸 · 火漆 / 尺素 · 飞鸽传书 / 三封连发（不经过 TCP/MCP；免打扰时不接收） |
| `复制 AI 接入提示词` | 把 `读一下 http://127.0.0.1:<mcp_port>/setup ，按里面的说明完成飞鸿（Feihong）MCP 的安装和使用。` 放进剪贴板 |
| `打开 AI 接入说明` | 用默认浏览器打开 `http://127.0.0.1:<mcp_port>/setup`（HTML 页面，含可复制提示词与全文） |
| `退出飞鸿` | 退出应用 |

（已按需求去掉「复制收听地址」；TCP 地址直接显示在第一条状态行里。）

使用动作：

- 信封落定后**点信封** → 拆开：信封淡出，信纸升起展开（光讯：锁环解锁；羊皮纸：火漆信纸滑出；飞鸽：朱印启封、竖排信笺展开）。
- 信纸上的**链接**：正文或标题里的 `https://…`、`www.…`、`mailto:…` 与 Markdown `[文字](https://…)` 会变成主题色的可点击链接（悬停高亮、手型光标）；点一下用默认浏览器打开，**不会收起信**。Markdown 链接只显示文字，悬停可看完整地址。
- **长信**：卡片会随内容变宽，但高度不超过屏幕（上下留边距）；放不下时标题与页脚固定不动，正文在信纸内滚动（底边渐隐提示还有内容，页脚提示改为「滚动阅读全文 / 滚动展读全文」，Esc 亦可）。所以不论内容多长，落款与右下角「收起 / 折起 / 合笺」都在屏幕内。
- 读完：**点信纸外的任意空白**、点右下角按钮（光讯「收起」/ 羊皮纸「折起」/ 尺素「合笺」）、或按 **Esc** → 按当前主题播放「销毁」特效后消失（见下节《看完之后：销毁特效》）。
- 尺素长文：竖列先加高（不超过屏幕），仍不够再加宽卡片（最宽 1000 pt），再不够时列区可**左右滑动**（竖排从右往左读，打开时停在第 1 列所在的右端）；「笺注」可上下滚动查看。
- 当前有一封信未收起时又来了新信 → 进入队列；当前信销毁/收起后下一封自动飞来。
- 没有信时 overlay 隐藏，不占资源；信封停着等待时只有信封本身接收鼠标，屏幕其余位置点击直接穿透给下面的应用。

---

## 看完之后：销毁特效

收起不是在原地淡出，而是按信封的皮肤演一段「阅后即焚」的销毁动画。三段动画都是真实帧驱动（`poll` + `tx.request_poll`），确定性的伪随机粒子布局（同一封每次播放一致），不依赖 RNG / 外部资源。

| 主题 | 名字 | 时长 | 画面 |
|---|---|---|---|
| `signal` 光讯 | **压平 · 远航** | 1.25 秒 | 信纸绕水平轴向后翻倒、在透视下压平成一条边（像一块面板翻成刀锋），随后化作一道冷白光刃，向纵深笔直飞去：按透视 1/d 越飞越小（`scale 1 → 0.02`），背后留下两圈青/琥珀冲击环、10 道向消失点收拢的拉丝光迹和 9 粒回缩星尘，最后收成一枚白青色星点与一点琥珀余辉，熄灭。太空远航感。 |
| `parchment` 羊皮纸 | **散作尘埃** | 1.35 秒 | 信纸在暖光里微微鼓起、失重上浮并淡去，纸面碎成 74 粒散点——米白纸屑、金箔、赭褐墨尘、火漆红碎片与少量白亮微尘——向外上方飘散、带轻微横向摆动；同时 7 团很淡的暖色雾团（类似被风托起的纸灰雾气）与 8 粒带柔光的尘埃向上浮起，最后全部淡出。不是燃尽，而是雾化散落。 |
| `feather` 尺素 | **化墨 · 朱印余温** | 1.5 秒 | 宣纸像墨滴入水一样化开、变淡；纸面从左下到右上腾起 7 道竖长墨晕（墨色、花青、淡墨烟柱）向上飘升；46 粒墨点（墨黑 / 花青 / 朱砂 / 纸色）带着螺旋摆动上升；左下朱印处亮起一圈朱红光晕并扩散出一圈印泥色圆环，12 粒朱金火星从印上盘旋升起；另有 6 片残笺 / 纸灰像小蝶一样翻转、摇摆着飘上去。水墨 + 朱砂的中国式消散。 |

- 动画期间该封信不接收鼠标点击（点击穿透），所以关闭后立刻点屏幕不会误触发；画面在特效结束后才隐藏 overlay 或让队列里的下一封飞入。
- 想单看某一段：无头场景 `close-signal` / `close-parchment` / `close-feather`，用 `--frames 90 --fps 60 --realtime --every 6 --out DIR` 导出帧，或见 `docs/verification/close-*.png` 连续帧。

---

## TCP 协议（备用 / 脚本用）

- 地址：`127.0.0.1:<tcp_port>`（只绑定本机回环；默认自动从 7420 起，实际值见菜单与 `/health`）。AI 客户端优先走上面的 MCP 接口；TCP 适合 shell 脚本、守护进程或没装 MCP 的场合。
- 格式：**NDJSON** —— 一行一个 JSON 对象，UTF-8，`\n` 结尾。一条连接可以连续发多行，每行都会得到一行 JSON 回复；读完即可关闭。
- 任一字段的未知字段会被忽略，方便以后扩展。

### 信件 `type: "letter"`（默认值）

```json
{
  "type": "letter",
  "theme": "signal",
  "icon": "✦",
  "sender": "小秘书",
  "recipient": "老板",
  "title": "今晚 8 点发布窗口已确认",
  "body": "发布窗口定在今晚 20:00，相关同学已同步。\n回滚脚本与值班表放在同一份文档里。",
  "sent_at": "2026-12-25T09:30:00+08:00"
}
```

| 字段 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `type` | 否 | `"letter"` | 另支持 `"ping"` |
| `theme` | 否 | `"parchment"` | `signal` / `parchment` / `feather`。别名：`future`、`光讯`、`科技` → signal；`classic`、`medieval`、`羊皮纸`、`火漆`、`复古` → parchment；`han`、`飞鸽`、`尺素`、`中国风` → feather |
| `icon` | 否 | 随主题 | 信封邮票 / 信纸头部 / 信纸落款的小图标，取前 4 个字符；默认 signal `✦`、parchment `⚜`、feather `信` |
| `sender` | 否 | `"匿名"` | 寄信人（≤40 字符） |
| `recipient` | 否 | `"你"` | 收信人（≤40 字符） |
| `title` | **是** | — | 标题（≤200 字符，不能为空） |
| `body` | 否 | `""` | 正文（≤8000 字符）；`\n` 分段；飞鸽主题按竖排分列，建议短笺 |
| `sent_at` | 否 | 收到时刻 | RFC 3339 优先（转成本地时区显示）；其它字符串原样显示；缺省用本地时间 |
| `id` | 否 | 自动生成 | 回执里原样带回，≤64 字符 |

回复（每行一条）：

```json
{"ok":true,"status":"accepted","id":"a8ffd512-1","theme":"signal"}
{"ok":false,"status":"dnd","error":"Do Not Disturb is on: the letter was not accepted or stored"}
{"ok":false,"error":"title is required"}
```

- `accepted`：已收下并进入显示队列（当前没有信时会立刻弹）。
- `dnd`：当前勾选了「免打扰时不接收」，信被拒绝、不弹也不暂存（`ok:false`）。
- 解析失败 / 缺标题 / 未知主题 / 未知 `type` / 超长 → `ok:false`，不会显示。
- `{"type":"ping"}` → `{"ok":true,"status":"pong"}`（不弹信，用于探活）。

---

## 三套皮肤（协议 `theme`）

每套皮肤从信封、打开后的信纸、字体到阅后销毁特效都是同一套语言；字体全部内置（OFL），不依赖系统装了哪些字体。

| `theme` | 方向 | 信封 | 点开后 |
|---|---|---|---|
| `signal` | 科技未来 · 光讯 | 切角深色玻璃壳、青→琥珀渐变描边、HUD 挂角、右上 `TX · 01` 徽章（JetBrains Mono）、信号锁环封缄「信」（思源宋体）；中文 思源黑体，拉丁标签 Chakra Petch；飞行时先是一个亮点脉冲 | 深色玻璃阅读卡：`INCOMING TRANSMISSION // 已解密`（Chakra Petch + 思源黑体）+ JetBrains Mono 时间戳、思源黑体 700 大标题、青色短线 + 琥珀尾点、`FROM / TO / ICON` 等宽感标签（Chakra Petch）、思源黑体正文（链接青色下划线）、`—— 发信人` 与圆形「信」印、`点击空白处收起 · Esc 亦可`（JetBrains Mono + 思源黑体）与「收起」按钮；短笺 520 pt 宽，长信最多加宽到 760 pt；固定端口警告信也用它 |
| `parchment` | 复古 · 欧洲中世纪羊皮纸火漆 | 羊皮纸、`SCRIPTOR · 寄信人`（Cinzel + 思源宋体）、寄信人宋体、鸢尾纹章邮票（思源宋体 + Cinzel `E · 01`）、邮戳与 EB Garamond 日期、酒红火漆「信」（思源宋体）+ 双丝带、`TO`（Cinzel）与宋体收信人、底边 `SIGILLVM · EPISTOLA` 铭文 | 双线框信纸（外朱线 + 内细线）：火漆徽记 + `EPISTOLA · 已启封`（Cinzel + 思源宋体）+ EB Garamond 斜体日期、思源宋体 700 大标题、朱红短线 + 菱形饰、思源宋体发信人/收信人行、**红框红字首字下沉**（像手抄本的花体首字母）、思源宋体正文（链接朱红下划线）、思源宋体落款 + 火漆印（下缀 Cinzel `SIGILLVM`）、`轻点空白处折起信笺 · Esc 亦可`（EB Garamond + 思源宋体）与「折起」胶囊按钮；短笺 500 pt 宽，长信最多加宽到 720 pt |
| `feather` | 复古 · 中国古代飞鸽传书 | 竖式 350×452 宣纸信封、朱线双框、顶部思源宋体 700 `尺 素 · 飞 鸽 传 书`、左上朱框**题签「尺素」**（马善政毛笔楷书）、右侧「致 … 台启」（飞鸿楷）、左侧「… 缄」、朱砂印「信」（思源宋体）、底部 EB Garamond 日期与朱点；飞行时先是一张写着毛笔「信」的素笺；长寄信人名自动缩小 | 竖排宣纸信笺：页眉毛笔「尺素」+ `· 已启封` 与 EB Garamond 日期；正文区左右成列、**朱丝栏**细线分列：右起为马善政毛笔标题列（每列 8 字，长信时每列随列高增加）、飞鸿楷（霞鹜文楷子集）正文列、飞鸿楷「…谨启」落款与毛笔「信」朱印；链接在竖列中显示为朱红 `①②…`（Markdown 链接保留文字 + 标记），下方**笺注**横向列出完整地址，点按打开；页脚 `轻点空白处合笺 · Esc 亦可` 与「合笺」按钮；长文先加高列、再加宽到最多 1000 pt，仍放不下时列区可左右滑动 |

### 字体与排版

| 主题 | 拉丁 / 数字 | 中文 | 气质 |
|---|---|---|---|
| 光讯 `signal` | **Chakra Petch**（500/600/700，HUD 方形切角）· **JetBrains Mono**（400/500，时间戳与数据） | **Noto Sans SC**（400/700，思源黑体） | 仪器面板 / 遥测数据 |
| 羊皮纸 `parchment` | **Cinzel**（600/700，罗马碑铭大写）· **EB Garamond**（400/500/600 + Italic，古籍正文与斜体邮戳） | **Noto Serif SC**（400/700，思源宋体） | 中世纪手抄本 / 印本古书 |
| 尺素 `feather` | **EB Garamond**（日期数字） | **Ma Shan Zheng**（马善政毛笔楷书，标题 / 题签 / 印章）· **Feihong Kai**（飞鸿楷，正文 / 落款；霞鹜文楷 v1.530 子集改名）· **Noto Serif SC**（700，印刷体小标题与印章） | 毛笔题签 / 楷书尺牍 |

- **为什么内置而不是用系统字体**：苹方 / 宋体 / 楷体因系统版本而异，且不随开源软件分发；换台 Mac 或别人电脑上看起来就是另一个产品。内置 OFL 子集后，三套主题在任何机器上、离线下都一致。
- **怎么打包**：`assets/fonts/` 放子集 TTF（GB2312 6763 字 + ASCII + 常用标点 + 本仓库源码/文档里出现的全部字符），`src/main.rs` 的 `FONTS` 用 `include_bytes!` 编进二进制，经 `AppSpec::fonts` 注册；不额外附带字体文件，也不联网下载。包体因此增加约 25 MB（子集化前原始字体合计约 90 MB）。
- **怎么混排**：`Family::Named("Chakra Petch, Noto Sans SC")` 这类 CSS 风格列表——一段文字里拉丁/数字落到第一个家族，中文自动落到第二个家族；`✦`、`⚜` 等装饰符号由系统字体兜底。
- **许可**：全部 SIL OFL 1.1；`assets/fonts/licenses/` 保留每个字体的版权与 OFL 原文，构建时复制进 `飞鸿.app/Contents/Resources/licenses/`。`Feihong Kai` 因修改（子集化）按 OFL 保留名条款改用独立家族名，版权仍归 LXGW；完整来源 / 版本 / 用途见 `assets/fonts/README.md`。

## 链接、自适应宽度与长信滚动

### 链接

标题和正文都是纯文本，但下面这些写法拆信后会变成可点击链接，默认浏览器打开（`mailto:` 交给邮件客户端），不收起信：

| 写法 | 显示 | 点击打开 |
|---|---|---|
| `https://example.com/a` / `http://…` | 原样 | 该地址 |
| `www.example.com/docs` | 原样 | `https://www.example.com/docs` |
| `mailto:hi@example.com` | 原样 | 写邮件 |
| `[Polaris 文档](https://polaris.shopify.com)` | 只显示 `Polaris 文档`（悬停看完整地址） | 括号里的地址 |
| `<https://example.com>` | 去掉尖括号 | 该地址 |

- 句末标点（`。，、；：！？.,;:!?'"`）和不成对的右括号不算链接；成对括号（如维基链接 `…/Feihong_(letter)`）保留在链接里；紧挨 URL 的中文正文不会被吞进链接。
- 不识别裸域名（`example.com`、`ai.engineer/speakers/...`）与 `ftp:` / `javascript:` 等其它 scheme；写给 AI 的 `/setup` 与工具说明里也提醒了「给完整 `https://` 或 Markdown 链接」。
- 视觉：光讯用青色下划线、羊皮纸用朱红下划线、尺素「笺注」用朱砂红；悬停时提亮并出现浅色圆角底 + 手型光标。链接按字节区间附着在 `text(...)` 上（`Link::new` + `Span`），跨行折行也能点。
- 尺素竖排里逐字成列，链接不直接嵌在竖列里：裸 URL 变成朱红 `①…` 标记，Markdown 链接保留文字再跟标记；下方「笺注」按编号列出可点击的完整地址 / `文字 · 地址`，两处对应。

### 宽度随内容自适应

| 主题 | 短笺（默认） | 长信最宽 | 怎么变宽 |
|---|---|---|---|
| 光讯 | 520 pt | 760 pt | 按正文 + 标题的阅读量平滑变宽；长标题尽量压到两行、裸 URL 尽量一行放完；不超屏幕（左右留边） |
| 羊皮纸 | 500 pt | 720 pt | 同上（正文 14.5 pt，约 28→41 字/行） |
| 尺素 | 500 pt | 1000 pt | 先让竖列变高（13 字/列 → 最多约 30+ 字/列，列高不超过屏幕）；仍超宽再加宽卡片、标题列每列字数随列高增加；最宽 1000 pt 后仍放不下才横向滑动 |

- 短笺保持原来的固定宽度与版式，`open-*.png` 与 0.5.0 逐像素几乎一致（仅时间文字不同）。
- 内容量用「全角字 = 1、ASCII ≈ 0.56」的阅读量估算（`src/layout.rs`），阈值 90–300 单位之间平滑过渡。

### 高度上限与滚动

- 卡片最大高度 = 窗口高度 − 上下留白（`vh × 5.5%`，28–72 pt，避开菜单栏与 Dock）；卡片永远不会高出屏幕。
- 光讯 / 羊皮纸：顶栏 + 标题 + 发信人（页眉）与分隔线 + 提示 + 按钮（页脚）固定，只有正文 + 落款在中间的滚动区里滚动。滚动区上限由实际测得的页眉 / 页脚高度算出（`Cx::layout_size`，首帧用估算值，布局稳定后重算）；`scroll_edge_fade` 在底边渐隐提示还有内容；滚轮在页眉、页脚或正文上都能滚动正文（`wheel_scrolls`）。
- 滚动区内边距/字号不变，所以短笺的视觉与旧版一致。
- 页脚提示会按内容量切换：短笺仍是「点击空白处收起 / 轻点空白处折起信笺 / 轻点空白处合笺 · Esc 亦可」；可能溢出时变成「滚动阅读全文 / 滚动展读全文 / …」；尺素横向溢出时为「左右滑动展读 · …」，同时纵向溢出时为「左右滑动展读 · 上下滚动看笺注 · 轻点空白处合笺」。
- 尺素横向滚动的列区用 RTL 滚动容器（`Direction::Rtl`，内部列仍按 LTR 排）：滚动偏移 0 在右端，所以拆开时看到的正是信的开头（标题列 → 正文首列），向左滑动读后面的列，到最左是落款与朱印。

## 验证

- `cargo test`：51 个单元测试通过，覆盖队列 / 免打扰不接收 / 收信轮转 / 关闭与销毁（逐主题时长、每帧 `request_poll` 重新挂起）/ TCP 协议解析与拒绝 / MCP / `/setup` / 菜单项 / 图标亮灭，以及 0.6.0 新增的：
  - 链接解析（`src/richtext.rs`）：四个连续 URL、句末标点剔除、成对括号、`www.`、`mailto:`、Markdown `[文字](url)` / `<url>` 标题与尖括号目标、链接文字里的字节区间（中文）、紧挨中文、非法 / 不支持 scheme 不识别；
  - 版式计算（`src/layout.rs`）：短笺保持原宽、长信变宽不超屏、裸 URL 尽量一行、尺素先加高再加宽再横向滚动、尺素链接转 `①②` 与笺注；
  - 视图交互（`src/ui.rs` 用 Rune `Runtime` 真排布局）：三套主题在 1728×1117 / 1280×700 / 960×640 下超长信都留在屏幕内、页脚按钮不随滚动移走、滚轮滚动正文（含在页眉上滚动）、点链接触发浏览器打开且不关信、点空白仍收起、滚动后「收起 / 折起 / 合笺」仍能点、短笺不滚动、拆信 / 销毁动画中卡片保持居中。
- 真实桌面运行验证：状态栏图标与菜单、TCP 监听 / 应答、三套皮肤从远处飞入到落定（`docs/verification/flight-*.png` 为实拍连续帧）。
- 字体与排版：全部快照由内置字体渲染（`docs/verification/rest-*.png`、`open-*.png`）；三套主题分别确认 Chakra Petch / JetBrains Mono / Noto Sans SC、Cinzel / EB Garamond / Noto Serif SC、Ma Shan Zheng / Feihong Kai / EB Garamond 生效，`✦`、`⚜` 回退正常；`cargo build --release` 无警告。
- 自适应宽度 / 长信 / 链接（0.6.0 新拍的 1728×1117 与 1280×700 无头快照）：
  - `docs/verification/long-{signal,parchment,feather}.png`：带 4 个链接的「交互体验学习」长信（1728×1117）——光讯 760 pt、羊皮纸 720 pt、尺素 694 pt（标题列 + 竖列 + 笺注四条可点链接）。
  - `docs/verification/scroll-{signal,parchment,feather}.png`：更长的「本周学习备忘」信在 1280×700 下的滚动状态——页眉 / 页脚固定、正文滚动、底边渐隐与提示文案；尺素在 1280×700 下进入横向滚动并停在最右的标题列（开头）。
  - 无头信纸场景新增：`long-*`（链接长信）、`scroll-*`（超长滚动样张）、`close-long-*`（宽 / 高卡片的销毁动画）。
- 无头渲染快照（`docs/verification/rest-*.png`、`open-*.png`）：
  ```sh
  ./target/debug/feihong --window feihong --scene rest-signal --size 1728x1117 --snap out.png
  # scenes: rest-* | open-* | long-*（链接长信）| scroll-*（超长滚动）| close-long-*
  #         fly-* / opening-* / close-* 用于无头动效检查
  # close-* 采样（真实时钟）：
  ./target/debug/feihong --window feihong --scene close-signal --size 1728x1117 \
    --frames 86 --fps 60 --realtime --every 6 --out /tmp/close-signal-frames
  ```
- 协议与状态实测：ping / bad json / 缺标题 / 未知主题 / 未知 type / dnd 拒绝 / paused（connection refused）/ 自动端口（7420 被占 → TCP 7421 + MCP 7422；7420、7421 都占 → 7422 + 7423）/ 固定端口（配置文件、命令行覆盖）/ 固定端口被占弹出警告信（TCP 与 MCP 各测一次）。
- MCP 实测（curl）：`GET /setup` Markdown 与 HTML 两种响应；`initialize` 协商版本、返回 `Mcp-Session-Id`、记录客户端；`notifications/initialized` 202；`tools/list`；`tools/call send_letter` 真实弹出信封；缺标题 `isError`；免打扰 `dnd` 且不弹不暂存；暂停 `paused`；两个客户端 initialize 后 `/health` 显示 `mcp_lit:true`、`mcp_clients_online:2` 与客户端列表；`FEIHONG_MCP_ACTIVE_MS=4000` 下 4 秒无请求灯自动熄灭（状态栏图标圆点消失）；`/health` 与 `/setup` 地址随实际端口变化。
- 无头点击验证：点信封触发拆信并停在信纸；点卡片不收起；点空白、点「收起」都收起并隐藏 overlay。

## 开源与许可

- 仓库：<https://github.com/xiaohui-zhangxh/feihong>（项目代号 `feihong`，crate 名 `feihong`）
- 协议：MIT（见 `LICENSE`）
- 第三方：界面框架 [Rune](https://github.com/anomalyco/rune)（MIT，pre-release，Cargo.lock 固定在 `dev` 的 `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`）；内置开源字体 8 个家族（Noto Sans SC、Noto Serif SC、Chakra Petch、JetBrains Mono、Cinzel、EB Garamond、Ma Shan Zheng、Feihong Kai），全部 SIL OFL 1.1，许可见 `assets/fonts/licenses/`，来源见 `assets/fonts/README.md`。

## 已知边界

- 只做 macOS（菜单栏 / `LSUIElement` / Rune 原生 Metal）。显示在鼠标所在显示器（`DisplayTarget::UnderPointer`）；全屏 overlay 是 transparent + `OverlayInput::Regions`。
- Rune 为 pre-release，Cargo 锁定在 `dev` 的 commit `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`。
- 链接只识别 `http(s)://`、`www.`、`mailto:`、`<url>` 与 Markdown `[文字](url)`；不识别裸域名、`ftp:`、`javascript:` 等；不支持图片 / HTML。极长的 URL（超过卡片内宽）会在卡片里自动折行，链接仍可点。
- 飞鸽主题正文是逐字竖排，适合短笺；很长的正文（约 300 字以上）会先把竖列加高到接近屏幕、再把卡片加宽到最多 1000 pt，仍未放完时列区左右滑动（从右端开头读起）；窗口很矮时「笺注」也可上下滚动。Latin 单词在竖排里按字符逐个竖排，这是中文竖排的固有表现；混排大量英文的建议用光讯 / 羊皮纸。
- 内置字体是 GB2312 + ASCII + 常用标点的子集；极小概率的生僻字 / 方言字会回退到系统字体（字形风格可能不同）。正文里的 Markdown 行内代码（反引号）按普通字符原样显示，不渲染成代码样式。
- 信封动画是真实帧驱动（`poll`）：约 1.7 秒飞入 → 落定 → 停驻时不重绘；拆信 0.8 秒；销毁特效：光讯 1.25 秒、羊皮纸 1.35 秒、尺素 1.5 秒（动画期间每帧调用 `tx.request_poll()` 重新挂起帧循环，否则 Rune 会在约 1.57 秒时停帧、导致落定状态与命中区发布不出来）。
- MCP 只实现 Streamable HTTP 无状态模式（`POST /mcp` 返回 `application/json`）；不支持旧的 HTTP+SSE 传输（`GET /mcp` 返回 405），无鉴权（只监听本机回环）。`Mcp-Session-Id` 仅用于接入统计与归类，不作为访问控制。
- 接入数量 / 亮灯按「最近 60 秒有 MCP 请求」计算，不是 TCP 长连接计数；只调 `/health` 不会亮灯。客户端记录保存在内存里，重启应用后清零。
- 免打扰是「不接收」：被拒的信不暂存、不补发；只有当前信已经展示时到达的信会在短队列里等当前信收起。
- 未做：开机自启、登录项、多显示器同时展示、在信纸里选中文字 / 复制正文（链接可点，正文选择未做）。
- 未签名 / 未公证：分发包需要按 `docs/INSTALL.md` 清除隔离属性；二进制为 Apple Silicon（arm64）构建。构建 DMG 需要 `uv`（`uvx --from dmgbuild dmgbuild`），没有时 `scripts/build-app.sh` 退化为普通 hdiutil 盘。

## 目录

```
Cargo.toml / Cargo.lock        Rust + Rune（pin git rev），版本 0.6.0
src/main.rs                    进程启动、端口计划（自动/固定/配置文件/参数）、overlay、状态栏、菜单动作、警告信、亮灯定时器
src/model.rs                   Letter / Theme / Flags / PortPolicy / McpPresence（接入统计与亮灯）/ 时间与示例信（含 long_* / scroll_* 压测样张）
src/richtext.rs                标题 / 正文的链接解析：裸 URL、www.、mailto:、Markdown 链接、尖括号链接与字节区间
src/layout.rs                  卡片自适应尺寸：阅读量估宽、高度上限、尺素竖列/笺注与横向滚动计划
src/server.rs                  TCP 监听（自动加一 / 固定）、NDJSON 解析与回执、暂停/恢复、信件字段校验（TCP/MCP 共用）
src/mcp.rs                     MCP Streamable HTTP 端点、send_letter/get_status、/setup 提示词与 HTML、/health、接入统计
src/tray.rs                    信封模板图标（含亮灯圆点）、动态菜单（状态行/客户端子菜单/免打扰不接收/提示词/说明）
src/ui.rs                      Rune 视图：三套信封 / 信纸、可点链接、固定页眉页脚 + 正文滚动、飞入 / 拆信 / 三套销毁特效（压平远航、散作尘埃、化墨朱印）、命中区、场景
assets/icon.svg / .png / .icns 飞鸿图标（外太空星夜 + 中国古代竖式信笺，无羽毛/星球）
assets/dmg-background.html/.png/@2x.png  DMG 封面底图（宣纸质感 + 拖动箭头）
assets/fonts/                  8 个 OFL 开源字体的子集 TTF + licenses/ + 来源说明 README.md
scripts/send.py                发一封测试信
scripts/demo.sh / build-app.sh 三封演示 / 打包 .app + 安装包（zip/dmg）
packaging/                     安装说明.txt、安装飞鸿.command、dmg-settings.py（DMG 窗口布局）
docs/INSTALL.md                未签名分发安装说明（给收件人 + 常见问题）
docs/setup.md                  /setup 提示词静态副本（默认端口）
docs/verification/             验证截图：rest / open / long / scroll / close（含 *-long）/ flight / dmg / icon 等
docs/style-tile.html / .png    双方向视觉风格板（rev.02）
docs/design-rationale.md       色调 / 布局理由
docs/verification/             无头快照与实拍动效连续帧（含 close-signal.png / close-parchment.png / close-feather.png 销毁特效连续帧）
```
