# feihong-notify · OpenCode 任务通知插件

把 OpenCode 的任务开始 / 结束通过 **飞鸿 Feihong** 自动显示到屏幕上：两封信都会自动打开、停留几秒后自动消失，不需要点击；位置可选居中或四个角落（默认右上角，看剧时不挡画面）。

- 监听 OpenCode v2 事件：`session.execution.started`、`session.execution.succeeded`、`session.execution.failed`、`session.execution.interrupted`
- 默认忽略子代理（subagent）会话；需要时设 `notifySubagents: true`
- 通过飞鸿的 TCP 协议（`127.0.0.1:7420` 起自动找端口；也会读 `FEIHONG_PORT` 与飞鸿配置里的固定端口）发信；飞鸿没运行或开着免打扰时静默跳过，不影响任务

## 安装（本机）

1. 确认飞鸿 0.7.0+ 已安装并在运行（状态栏有信封图标）。
2. 把本目录复制或软链到 OpenCode 的插件目录：

   ```sh
   ln -sfn /path/to/feihong/integrations/opencode/feihong-notify ~/.config/opencode/plugins/feihong-notify
   ```

3. 在 `~/.config/opencode/opencode.json` 的 `plugins` 数组里加入（配置改完 OpenCode 会自动重载）：

   ```json
   {
     "package": "./plugins/feihong-notify",
     "options": {
       "position": "top-right",
       "autoClose": 6
     }
   }
   ```

## 配置项（都写在 `options` 里，均可省略）

| 选项 | 默认 | 说明 |
|---|---|---|
| `position` | `"top-right"` | `center` / `top-left` / `top-right` / `bottom-left` / `bottom-right` |
| `startPosition` / `endPosition` | 跟随 `position` | 开始 / 结束通知分别用不同位置，例如开始右上、结束居中 |
| `autoClose` | 未设置 | 同时设置开始 / 结束信的自动关闭秒数 |
| `startAutoClose` / `endAutoClose` | 4 / 8 | 开始 / 结束信的停留秒数，优先于 `autoClose` |
| `startTheme` / `endTheme` | `"signal"` / `"parchment"` | 信纸主题（`signal` 光讯 / `parchment` 羊皮纸 / `feather` 尺素） |
| `notifyStart` / `notifyEnd` | `true` | 关掉某一类通知 |
| `notifySubagents` | `false` | 是否也为子代理会话发通知 |
| `port` | 自动 | 指定飞鸿 TCP 端口；不填会读 `FEIHONG_PORT`、飞鸿配置的固定端口，再扫 7420–7432 |
| `debug` | `false` | 把收到的执行事件与发信结果写到 `/tmp/feihong-notify-debug.log`（排查用） |

## 发出的信长什么样

- 开始：主题 `signal`，标题 `任务开始 · <会话标题或目录名>`，正文含会话标题、目录、代理、状态；`auto_open: 0`、`auto_close: startAutoClose`。
- 结束：主题 `parchment`，标题 `任务完成 / 任务失败 / 任务中断 · <会话标题>`，正文含会话、结果（失败附错误信息 / 中断附原因）、用时、目录；`auto_open: 0`、`auto_close: endAutoClose`。
