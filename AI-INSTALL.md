# 飞鸿 Feihong · AI 安装说明

这份说明写给 AI 助手（能执行终端命令的 Agent）：请帮用户在这台 Mac 上安装「飞鸿 Feihong」，并把飞鸿的 MCP 工具接进你所在的客户端。能自动执行的步骤直接做；只有缺少权限、下载失败或需要用户在客户端里确认时，再把原因和下一步告诉用户。

- 官方仓库与最新安装包：https://github.com/xiaohui-zhangxh/feihong/releases/latest
- 飞鸿是常驻 macOS 顶部状态栏的信封通知应用：接通后你调用 MCP 工具 `send_letter`，用户屏幕中央就会从远处飞进一封信。它只监听本机 `127.0.0.1`，不需要账号，不收集数据。
- 目前只提供 Apple Silicon（arm64）构建，需要 macOS 13 或更新；应用未签名（ad-hoc），安装后必须清除 `com.apple.quarantine` 隔离属性。

## 0. 先检查环境

```sh
uname -s                 # 必须是 Darwin
uname -m                 # 必须是 arm64
sw_vers -productVersion  # 需要 13.0 或更新
```

只要有一项不满足就停止，告诉用户：飞鸿目前只有 Apple Silicon（M 系列）macOS 13+ 的安装包，不能在这台机器上安装。不要尝试用 Rosetta 或其它平台的包。

## 1. 下载、解压并安装到 /Applications

在 macOS 上执行：

```sh
set -euo pipefail

TMP="$(mktemp -d /tmp/feihong-install.XXXXXX)"
cd "$TMP"

# 从 GitHub 最新 Release 找 *-macOS.zip
curl -fsSL https://api.github.com/repos/xiaohui-zhangxh/feihong/releases/latest -o release.json
ZIP_URL="$(grep -oE '"browser_download_url"[[:space:]]*:[[:space:]]*"[^"]*-macOS\.zip"' release.json | head -1 | sed -E 's/.*"(https:[^"]+)".*/\1/')"
test -n "$ZIP_URL" || { echo "没找到 *-macOS.zip 安装包，请检查 release.json 或询问用户"; exit 1; }
echo "下载：$ZIP_URL"
curl -fL --retry 3 "$ZIP_URL" -o feihong.zip

# zip 里是「飞鸿-x.y.z-macOS/飞鸿.app + 安装脚本 + 安装说明」，用 ditto 保留中文文件名
ditto -x -k feihong.zip ./pkg
APP_SRC="$(find ./pkg -maxdepth 2 -name '飞鸿.app' -type d | head -1)"
test -d "$APP_SRC"
echo "解压完成：$APP_SRC"

# 退出旧版本并覆盖安装
pkill -f '/Applications/飞鸿.app/Contents/MacOS/feihong' 2>/dev/null || true
sleep 0.5
rm -rf /Applications/飞鸿.app
cp -R "$APP_SRC" /Applications/飞鸿.app

# 未签名版必须清隔离属性（只清这个 App，不要关闭 Gatekeeper / SIP）
xattr -dr com.apple.quarantine /Applications/飞鸿.app 2>/dev/null || true
codesign --verify --deep --strict /Applications/飞鸿.app && echo "codesign OK"

open /Applications/飞鸿.app
rm -rf "$TMP"
```

注意：

- 如果 `/Applications` 提示没有权限：不要静默使用 sudo 读密码；告诉用户需要管理员权限，请用户授权或手动把 `飞鸿.app` 拖进「应用程序」后再继续。
- 如果 GitHub API 被限流或 curl 失败：改用 `gh release download --repo xiaohui-zhangxh/feihong --pattern '*-macOS.zip' --dir /tmp`（已登录 `gh` 时），或让用户从 https://github.com/xiaohui-zhangxh/feihong/releases/latest 手动下载 zip 并解压到 `/Applications`。

## 2. 找到实际在用的 MCP 地址

飞鸿默认监听 `127.0.0.1:7421/mcp`；端口被占用时会自动加一，所以以 `/health` 返回的 `mcp` 字段为准：

```sh
MCP_URL=""
SETUP_URL=""
for i in $(seq 1 40); do
  # 先从 lsof 找飞鸿占用的端口，同时兜底扫 7421–7431（默认从 7421 起自动加一）
  for p in $(lsof -nP -iTCP -sTCP:LISTEN 2>/dev/null | grep -w feihong | sed -E 's/.*:([0-9]+) \(LISTEN\).*/\1/' | sort -u) $(seq 7421 7431); do
    if H="$(curl -fsS --max-time 1 "http://127.0.0.1:$p/health" 2>/dev/null)" \
      && printf '%s' "$H" | grep -q '"app":"feihong"'; then
      MCP_URL="$(printf '%s' "$H" | sed -nE 's/.*"mcp":"([^"]+)".*/\1/p')"
      SETUP_URL="$(printf '%s' "$H" | sed -nE 's/.*"setup":"([^"]+)".*/\1/p')"
      [ -n "$MCP_URL" ] && break 2
    fi
  done
  sleep 0.25
done
echo "MCP_URL=$MCP_URL"
echo "SETUP_URL=$SETUP_URL"
test -n "$MCP_URL"
```

正常会打印类似 `MCP_URL=http://127.0.0.1:7421/mcp`。下面的命令请把 `$MCP_URL` 换成这个实际地址。

## 3. 把 MCP 接进你所在的客户端

在你的客户端里添加一个名为 `feihong` 的 Streamable HTTP MCP 服务器，地址就是上面的 `MCP_URL`。

- **OpenCode**：先看 `opencode mcp list`。如果没有 `feihong`，执行（把地址换成实际 `MCP_URL`）：
  ```sh
  opencode mcp add feihong --url http://127.0.0.1:7421/mcp --global
  ```
- **Claude Code**：先看 `claude mcp get feihong`。如果没有配置，执行：
  ```sh
  claude mcp add --transport http --scope user feihong http://127.0.0.1:7421/mcp
  ```
- **其它 MCP 客户端**：按该客户端的 MCP 配置方式添加 Streamable HTTP 服务器 `feihong`，常见写法是：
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
  如果不确定当前客户端的配置位置或格式，不要乱改其它文件：直接告诉用户已装好、请用户在客户端里手动添加这个 MCP 地址，并告知之后新开会话或重载客户端即可。
- 如果 `feihong` 已经存在且地址正确，不用重复添加；改了配置后需要让用户重载客户端或新开会话，MCP 工具才会出现。

先不依赖客户端，直接确认 MCP 服务本身可用：

```sh
curl -fsS -X POST http://127.0.0.1:7421/mcp \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'
```

把 URL 换成实际 `MCP_URL`。返回的 `tools` 里应包含 `send_letter` 与 `get_status`。

## 4. 读使用说明并发一封确认信

装好后先读一遍飞鸿写给 AI 的使用说明（Markdown，把 URL 换成实际 `SETUP_URL`）：

```sh
curl -fsS http://127.0.0.1:7421/setup
```

里面有 `send_letter` / `get_status` 的完整参数、三套主题怎么选、免打扰、以及「标题和正文会显示在屏幕上，不要写密码 / 密钥」等隐私提醒。之后给用户递信都按这份说明来。

确认安装成功：

- 如果你的客户端里已经能看到 `feihong` 的 `get_status` / `send_letter` 工具：调用一次 `send_letter` 发确认信，参数用 `theme: "parchment"`、`title: "飞鸿已安装"`、`body: "飞鸿已装好并接入 MCP。\n点开信封看看，再点空白处收起。"`（技术 / 发布类内容用 `"signal"`，中国古风短笺用 `"feather"`）。
- 如果工具还没加载（刚配置完 MCP 通常要新开会话或重载客户端）：先用 curl 发同一封确认信验证安装，再让用户新开会话 / 重载客户端试一次 `get_status`：

```sh
curl -fsS -X POST http://127.0.0.1:7421/mcp \
  -H 'Content-Type: application/json' \
  -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_letter","arguments":{"theme":"parchment","title":"飞鸿已安装","body":"飞鸿已装好并接入 MCP。\n点开信封看看，再点空白处收起。"}}}'
```

用户屏幕中央会飞进一封羊皮纸信封：点开是信纸，点空白处、右下角「折起」或按 Esc 会播放销毁特效后消失。

如果返回 `isError` / `status: "dnd"`：用户在顶部状态栏飞鸿菜单里勾选了「免打扰时不接收」，请用户取消勾选后再发送，不要循环重试。

## 5.（可选）OpenCode 任务开始 / 结束自动通知

仅当用户正在用 OpenCode，并且希望每次任务开始 / 结束时屏幕自动弹出一封信（自动打开、几秒后自动消失）时，才做这一步；改 OpenCode 配置前先备份，按用户当前配置合并，不要覆盖其它设置。

1. 装插件（一个文件）：

   ```sh
   mkdir -p ~/.config/opencode/plugins/feihong-notify
   curl -fsSL https://raw.githubusercontent.com/xiaohui-zhangxh/feihong/main/integrations/opencode/feihong-notify/index.ts \
     -o ~/.config/opencode/plugins/feihong-notify/index.ts
   ```

2. 在 `~/.config/opencode/opencode.json` 的 `plugins` 数组里加入（保留已有插件）：

   ```json
   {
     "package": "./plugins/feihong-notify",
     "options": {
       "position": "top-right",
       "autoClose": 6
     }
   }
   ```

3. 保存后 OpenCode 会自动热加载。之后任务开始 / 结束时会自动递信：默认右上角、`auto_open: 0`（落定即打开）、几秒后自动收起；可加 `startPosition` / `endPosition`（例如完成信居中）或 `startAutoClose` / `endAutoClose`。插件说明见 https://github.com/xiaohui-zhangxh/feihong/tree/main/integrations/opencode/feihong-notify

## 常见情况

| 情况 | 处理 |
|---|---|
| 双击 / 打开提示「已损坏，无法打开」或「无法验证开发者」 | 执行 `xattr -dr com.apple.quarantine /Applications/飞鸿.app` 后重新 `open /Applications/飞鸿.app`；不要关闭 Gatekeeper / SIP |
| 写入 `/Applications` 提示没有权限 | 不要静默 sudo；请用户授权或手动把 `飞鸿.app` 拖进「应用程序」 |
| 等了几秒 `/health` 仍连不上 | 用 `pgrep -fl feihong` 看进程是否存在；重新 `open /Applications/飞鸿.app` 再试；让用户看顶部状态栏是否出现信封图标 |
| 客户端里看不到 `send_letter` | 先 `curl` 上面的 `tools/list` 确认 MCP 服务正常（正常说明只需重载客户端或新开会话）；再检查 `opencode mcp list` / `claude mcp get feihong` |
| 菜单里的「● MCP」亮灯 | 最近 60 秒有 MCP 请求时亮灯，状态栏信封图标右上角会出现小圆点；调用成功后菜单会显示「已接入 N 个 AI 客户端」 |
| 端口不是 7421 | 正常现象：默认自动端口（TCP 从 7420、MCP 从 7421 起，被占用就加一）；一律以 `/health` 返回的 `MCP_URL` 为准 |
| 用户想卸载 | 先退出飞鸿（菜单「退出飞鸿」），把 `/Applications/飞鸿.app` 拖进废纸篓；可选删除 `~/Library/Application Support/Feihong`；若装过 OpenCode 插件，再删 `~/.config/opencode/plugins/feihong-notify` 并从 `opencode.json` 的 `plugins` 去掉对应项 |
