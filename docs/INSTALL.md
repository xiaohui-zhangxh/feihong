# 飞鸿 Feihong · 安装说明（未签名分发版）

分发给同事 / 朋友的是 `dist/Feihong-0.7.0-macOS.dmg`（带封面的安装盘）与 `dist/Feihong-0.7.0-macOS.zip`，里面包含 `飞鸿.app`、`安装飞鸿.command` 与 `安装说明.txt`；DMG 窗口另有 `Applications` 快捷方式（拖进去即装）。本应用没有 Apple 开发者签名与公证，下载后 macOS 会因隔离属性（quarantine）拦截，常见提示：

> 「飞鸿」已损坏，无法打开。你应该将它移到废纸篓。

**这不是文件坏了**，按下面任一种方法安装即可。

## 方法一（推荐）：从 DMG 拖一下 + 清隔离属性

1. 双击 `Feihong-0.7.0-macOS.dmg`，弹出带封面的安装窗口：左边「飞鸿」、右边「Applications」，中间是「拖动安装 / 一键复制到『应用程序』」的箭头；下方还有 `安装飞鸿.command` 与 `安装说明.txt`。
2. 把「飞鸿」拖到右边的 `Applications` 文件夹（提示已存在时点「替换」）。
3. 首次打开被拦截时，任选一种清理隔离属性：
   - **安装助手**：把 `安装飞鸿.command` 拖到桌面或从 zip 解压出来，右键 → 打开 → 弹窗再点打开；它会清除隔离属性、复制到 `/Applications/飞鸿.app`、校验并启动。
   - **手动一行**（终端）：`xattr -dr com.apple.quarantine /Applications/飞鸿.app`
4. 之后双击 `/Applications/飞鸿.app` 即可。

## 方法二：zip + 安装助手（或手动）

1. 解压 `Feihong-0.7.0-macOS.zip`（不要在压缩包里直接双击），确认 `飞鸿.app`、`安装飞鸿.command`、`安装说明.txt` 在同一文件夹。
2. 右键 `安装飞鸿.command` → 打开 → 弹窗再点打开（或终端输入 `bash ` 后把脚本拖进终端窗口回车）。
3. 助手会依次：清除隔离属性 → 复制到 `/Applications/飞鸿.app` → 再清除隔离属性 → `codesign --verify` 自检 → `open` 启动。

助手做的事（等价于终端里两行）：

```sh
xattr -dr com.apple.quarantine 飞鸿.app
cp -R 飞鸿.app /Applications/ && xattr -dr com.apple.quarantine /Applications/飞鸿.app && open /Applications/飞鸿.app
```

## 为什么会被说成「已损坏」

- 从浏览器 / AirDrop / 微信等下载的文件会带 `com.apple.quarantine` 扩展属性；Gatekeeper 检查到 App 只有 ad-hoc 签名、没有 Developer ID 与公证时就会拦截，Sequoia 及以后常直接显示「已损坏，移到废纸篓」。
- `xattr -dr com.apple.quarantine <App>` 只删除下载隔离标记，不改 App 本身；本机 `codesign --verify --deep --strict` 能通过（ad-hoc 签名有效）。
- 如果只提示「无法验证开发者」，也可以右键 → 打开，或到「系统设置 → 隐私与安全性」点「仍要打开」；但出现「已损坏」时通常只有 `xattr` 命令或安装助手有效。
- 通过 `curl` / `scp` / `git` 等方式传入、不带隔离属性的文件可直接打开；本机自己打包后直接运行也不需要这一步。

## 安装后的首次使用

1. 顶部状态栏出现信封图标（`LSUIElement`，不占 Dock；图标是外太空星夜里的中国古代竖式信笺：宣纸、朱丝栏、台启/飞鸿缄、朱砂方印「信」）。
2. 端口默认自动：TCP 从 `7420`、MCP 从 `7421` 起，被占用就自动加一；实际端口显示在菜单第一、二行。
3. 点开菜单应看到：
   - `● 正在收听 · 127.0.0.1:<TCP端口>`（或 `○ 已暂停接收信封`）
   - `● MCP · 已接入 N 个 AI 客户端 · 127.0.0.1:<MCP端口>/mcp`（没客户端时是 `○ MCP · 尚未接入 AI 客户端 …`）
   - `已接入的 AI 客户端（N）▸`（有客户端时才出现，列出名字、版本、最近活跃、请求数）
   - `暂停接收信封`、`免打扰时不接收`
   - `发一封测试信 ▸ 光讯 / 羊皮纸 · 火漆 / 尺素 · 飞鸽传书 / 三封连发`（三套皮肤各配自己的开源字体：思源黑体 + Chakra Petch、思源宋体 + Cinzel / EB Garamond、毛笔楷书 + 霞鹜文楷子集，字体随程序内置、离线可用，许可在 App 的 Resources/licenses）
   - `复制 AI 接入提示词`、`打开 AI 接入说明`
   - `退出信封`
4. 先看效果：菜单 →「发一封测试信」→ 选一个皮肤。
5. 让 AI 递信：在 AI 客户端里说：

   > 读一下 http://127.0.0.1:7421/setup ，按里面的说明完成飞鸿（Feihong）MCP 的安装和使用。

   （端口自动变化时以菜单为准；点菜单「复制 AI 接入提示词」会复制带实际端口的那句话，点「打开 AI 接入说明」可在浏览器里看到并复制。）
6. 接入成功时状态栏信封图标右上角会亮起一个小圆点，菜单第二行变成 `● MCP · 已接入 N 个 AI 客户端`；60 秒没有 MCP 请求后灯自动熄灭。

### 看完之后

读完信点空白处、点右下角按钮（「收起」/「折起」/「合笺」）或按 Esc，信封会按主题播放一段销毁特效后消失：光讯「压平远航」（信纸压平化作光刃飞向深空，留星点熄灭）、羊皮纸「散作尘埃」（碎屑与暖雾向上飘散）、尺素「化墨 · 朱印余温」（墨晕墨点盘旋上升，朱印亮起朱红光晕与火星）。时长 1.25–1.5 秒；期间点击穿透，结束后才隐藏或让下一封飞入。

### 链接与长信

- 标题或正文里出现 `https://…`、`www.…`、`mailto:…` 或 Markdown `[文字](https://…)` 时，拆信后它们会显示为主题色的可点击链接：鼠标移上去有手型和浅色底，点一下用默认浏览器打开，信不会收起；Markdown 链接只显示文字，悬停可看完整地址。句末的句号 / 逗号不算链接。
- 尺素（竖排）主题里，链接在竖列里显示为朱红 `①②…`，下方「笺注」区域横向列出完整地址，点「笺注」里的链接打开。
- 信长了卡片会自动变宽（光讯最多 760 pt、羊皮纸 720 pt、尺素 1000 pt），但高度永远不会超过屏幕：放不下时标题和页脚固定，正文在信纸内滚动（底边渐隐提示还有内容，页脚提示会写「滚动阅读全文 / 滚动展读全文」）；尺素更长时列区可左右滑动（打开时停在最右的标题列），页脚按钮始终看得见。
- 自动播放（给脚本 / AI 用）：发信时可以带 `auto_open`（落定后 n 秒自动打开，`0` = 落定即打开）、`auto_close`（信纸打开后 n 秒自动收起）和 `position`（`center` 或 `top-left` / `top-right` / `bottom-left` / `bottom-right`）。这样信会像屏幕通知一样自动弹开、几秒后自动消失；看剧时把位置设到角落就不挡画面。
- OpenCode 任务通知：仓库 `integrations/opencode/feihong-notify` 是 OpenCode v2 插件，任务开始/结束自动发一封自动打开、自动消失的信（默认右上角；本机装好后开始信右上、完成信居中）。安装方式见该目录 `README.md` 与 `docs/guide.md`。

### 两个开关的区别

- `暂停接收信封`：关闭 TCP 监听端口（脚本 / TCP 发信连不上）；MCP 仍可用但 `send_letter` 会返回 `paused`。
- `免打扰时不接收`：照常监听，但新来的信（TCP、MCP、测试信）一律拒绝——不弹出、不暂存、不补发；TCP 返回 `dnd`，MCP 返回 `isError + dnd`。固定端口被占用的警告信不受免打扰影响。

### 固定端口

不配置就是自动端口。想固定：

- 配置文件 `~/Library/Application Support/Feihong/config.json`：`{"tcp_port": 7420, "mcp_port": 7421}`（写哪个固定哪个）；
- 或环境变量 `FEIHONG_PORT=7420` / `FEIHONG_MCP_PORT=7421`；
- 或启动参数 `--port 7420` / `--mcp-port 7421`。

固定端口被别的程序占用时不会换口：信封会弹出一封「光讯」主题的警告信（`TCP 端口 7420 被占用` / `MCP 端口 7421 被占用`），正文写明排查命令和改法，并在后台继续重试；端口释放后自动恢复。

## 常见问题

| 现象 | 处理 |
|---|---|
| 双击 App 提示「已损坏，移到废纸篓」 | 不要点移到废纸篓；关掉弹窗，执行 `xattr -dr com.apple.quarantine /Applications/飞鸿.app` 后再双击；或直接用安装助手 |
| 提示「无法验证开发者 / 身份不明的开发者」 | 右键 App → 打开 → 再点打开；或 系统设置 → 隐私与安全性 → 仍要打开 |
| 双击 `安装飞鸿.command` 没反应 / 提示无法打开 | 右键 → 打开；或终端执行 `bash ` + 把脚本拖进终端 + 回车 |
| `xattr` 报 Operation not permitted / Permission denied | 确认路径正确；必要时命令前加 `sudo`（输入开机密码，屏幕不回显） |
| 菜单栏看不到信封图标 | 稍等几秒或重新打开 `/Applications/飞鸿.app`；检查菜单栏图标是否被刘海/其他图标挤掉；固定端口被占用时会弹警告信，菜单第一行显示原因并自动重试 |
| 固定端口被占 / 弹出一封「端口被占用」的信 | 关闭占用端口的程序（`lsof -nP -iTCP:<端口> -sTCP:LISTEN`），或改配置文件里的 `tcp_port` / `mcp_port` 后重启信封；不配置端口则自动从 7420 / 7421 起找空闲端口 |
| AI 接入后怎么知道成功了 | 状态栏信封图标右上角亮起小圆点，菜单第二行变为 `● MCP · 已接入 N 个 AI 客户端`，子菜单能看到客户端名字与请求次数 |
| 不小心点了「移到废纸篓」 | 从废纸篓拖回「应用程序」，再执行 `xattr` 命令；或重新挂载 DMG / 重新解压安装包 |
| 点了信里的链接没反应 / 想复制链接 | 链接默认用系统默认浏览器打开（`mailto:` 用邮件客户端）；若系统没有可用的浏览器处理程序会静默失败——把地址复制出来即可。Markdown 链接悬停 1 秒可看到完整地址 |
| 信很长，底部按钮还在吗 / 怎么看完 | 在的：页眉和页脚固定，正文在中间滚动（滚轮放在标题、正文或页脚上都能滚）。尺素长信列区可左右滑动，打开时停在第一列所在的右端，「笺注」可上下滚动 |
| 要卸载 | 菜单「退出飞鸿」，把 `/Applications/飞鸿.app` 拖进废纸篓；如想彻底清干净可删 `~/Library/Application Support/Feihong` |

## 系统要求与分发注意

- macOS 13+；**Apple Silicon（arm64）**，Intel 机器需要另行交叉编译（同样未签名，同样按本说明处理）。
- 只监听 `127.0.0.1`（默认从 TCP 7420 / HTTP 7421 起自动选空闲端口），不联网、不需要账号、不收集数据。
- 分发物：`dist/Feihong-0.7.0-macOS.dmg`（带封面、可拖动安装）与 `dist/Feihong-0.7.0-macOS.zip`（内容相同，另含 `Applications` 快捷方式仅在 DMG 中）。
- 重新打包：`./scripts/build-app.sh`（构建 release、生成带图标的 `飞鸿.app`、装入安装助手与安装说明、打 zip，并用 dmgbuild 按 `packaging/dmg-settings.py` 生成带封面与拖动箭头的 dmg）。

## 给维护者：打包与验证命令

```sh
cd feihong
./scripts/build-app.sh
unzip -l dist/Feihong-0.7.0-macOS.zip

# 模拟下载隔离：给副本加上 quarantine 属性，再跑安装助手到临时目录验证
cp -R dist/飞鸿-0.7.0-macOS/飞鸿.app /tmp/Feihong-test.app
xattr -w com.apple.quarantine "0083;00000000;Safari;" /tmp/Feihong-test.app
# 把测试副本放入临时“安装包目录”，执行：
FEIHONG_INSTALL_DIR=/tmp/env-install FEIHONG_NO_OPEN=1 bash packaging/安装飞鸿.command
xattr -p com.apple.quarantine /tmp/env-install/飞鸿.app   # 应输出 No such xattr
```
