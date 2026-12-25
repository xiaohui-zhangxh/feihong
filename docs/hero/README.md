# README 首图动画（`docs/hero`）

产出是仓库根 `README.md` 的第一张图：

- `docs/preview.gif` — 900×506，20 fps，12.6 秒循环，约 5.0 MB（GIF 无音轨、自动播放，GitHub README 在约 880 px 宽的正文栏里接近 1:1 显示）
- `docs/preview.webp` — 1800×1013 静态海报（取自动画结尾的品牌帧）

## 动画里演了什么

三幕，12.6 秒无缝循环：

| 时间 | 画面 |
|---|---|
| 0.2–5.9 s | **羊皮纸 · 居中**：信封带着光晕从小光点飞入、落定；鼠标移到火漆印上点击（波纹）→ 信纸展开；停留约 1.4 秒后点「折起」→ 金色光斑散开消失 |
| 5.7–10.3 s | **光讯 · 右上角** + **尺素 · 左下角**：两封信先后飞入角落，不需要点击，自己打开，再各自自动消失（光讯收成光环与光点，尺素散成墨痕纸屑与朱印） |
| 9.9–12.6 s | **落款**：飞鸿（毛笔字）+「信」朱印 + FEIHONG + 标语「让 AI 把信递到你的屏幕上」+ 三套主题与能力一行；最后淡出回到干净背景，接下一轮循环 |

右上角菜单栏里的飞鸿图标在信出现期间会亮起小圆点（对应 App 的接入亮灯）；底部的两段字幕分别说明「AI 发来一封信，飞到你的屏幕上 / 点开，是一张精美的信纸」与「也能自动打开、自动消失 / 停在屏幕角落，不挡画面」。

## 素材都是真的

画面里的信封、信纸、飞入 / 拆信 / 销毁特效**全部是飞鸿 App 自己的渲染帧**，不是重画的近似图：

- `capture.sh` 用 headless 方式录制 `target/debug/feihong`：`rest-<theme>` 场景 + 一段定时输入脚本（0.4 s 点信封、2.8 s 点空白关闭）录成 `flow-<theme>.mov`，`fly-<theme>` 场景录成 `fly-<theme>.mov`；共 6 段，2x 分辨率（1900×1550）、30 fps、**ProRes 4444**（带 alpha 通道，透明背景、阴影与辉光都是真实 alpha）。3 个主题的静态停留帧用 `--snap` 输出 2x RGBA PNG。
- 为什么必须用 debug 二进制：release 二进制在这台机器上跑 `--snap` / `--video` 会挂住；debug 版正常。
- 为什么不用普通 H.264 录屏：H.264 没有 alpha，暗色卡片（光讯）无法从黑底里正确还原透明度；ProRes 4444 一步到位，导出帧直接就是 RGBA。
- 只有光标 SVG、点击波纹、字幕、背景氛围光、浮尘与品牌落款是网页层（`index.html` / `hero.css` / `hero.js`）。字体直接引用仓库内置的 OFL 字体（`assets/fonts/`），没有新增字体许可。

## 重新生成

在仓库根执行：

```sh
cargo build                        # 需要 target/debug/feihong
docs/hero/capture.sh               # 可选：重录 6 段真实动画 → docs/hero/build/captures/
python3 docs/hero/prepare.py       # 抽帧、裁剪、缩放、生成 build/manifest.js
python3 docs/hero/render.py --all --encode   # 逐帧截图 → 编码 docs/preview.gif + docs/preview.webp
```

只看某几个时间点（不重编 GIF，几秒出图）：

```sh
python3 docs/hero/render.py --stills 1.2,2.5,4.1,8.6,11.4
# 输出在 docs/hero/build/preview/t*.png（2400×1350，2x）与 *-half.png
```

依赖：`cargo build` 出的 debug 版飞鸿、Python 3 + Pillow + Playwright（Chromium）、`ffmpeg`、ImageMagick（`magick`，没有时自动退回未优化的 GIF）。

`docs/hero/build/` 是构建缓存（录屏、抽帧、WebP、2400×1350 主帧），已在 `.gitignore` 里，不提交。

## 文件

| 文件 | 作用 |
|---|---|
| `capture.sh` | 录真实动画：`build/captures/{flow,fly}-<theme>.mov` 与 `click.json` |
| `prepare.py` | 解码 mov、按相位截取帧段、算裁剪框、按舞台显示尺寸导出 WebP、生成 `build/manifest.js`；静态 `rest/open` 用 `--snap` 现场生成 |
| `index.html` / `hero.css` / `hero.js` | 1200×675 的网页舞台：背景、菜单栏、真实帧层、字幕、光标/点击波纹、落款；`window.__seek(t)` 是纯函数，任意时间点可重现 |
| `render.py` | Playwright 2x 截图（`--stills` / `--all`）；`--encode` 用 ffmpeg 生成调色板 + 逐帧差分 GIF，再交给 ImageMagick 优化，同时导出静态海报 |

## 调整入口

- **时间轴 / 字幕 / 光标 / 光晕 / 落款文字**：`hero.js` 顶部的 `TL`、`CURSOR_MOVES`、`captionWindow(...)` 调用；DOM 结构在 `index.html`，样式在 `hero.css`。
- **三套主题在舞台上的位置和大小**：`hero.css` 的 `#frame-parchment` / `#frame-signal` / `#frame-feather`（`left` / `top` / `scale`），比例要与 `prepare.py` 的 `DISPLAY_SCALE` 一致（导出帧按该缩放存图，避免浪费与发虚）。
- **截取的帧区间 / 裁剪**：`prepare.py` 里的 `FLY_RANGE`、`OPEN_RANGE`、`CLOSE_START`、`CLOSE_END` 与 `union_bbox()`；帧区间按录屏的 alpha 曲线量出来（30 fps：飞入 0–50、拆信 15–39、关闭 87–末尾）。
- **GIF 尺寸 / 色数 / 海报帧**：`render.py` 顶部 `GIF_W`、`GIF_H`、`GIF_COLORS`、`POSTER_FRAME`。

## 取舍与边界

- **为什么是 900×506、20 fps、160 色**：先按 1200×675 / 20 fps / 192 色编过一版是 9.8 MB，对 README 首图太重；逐项压到 900×506、调色板 160 色、`bayer_scale=5`、ImageMagick 优化后约 5.0 MB，仍保持 20 fps 与可读的正文，在 GitHub 正文栏（约 880 px）接近原生像素显示。再小就要降分辨率或帧率，暂不值得。
- **为什么不用视频/webm**：GitHub README 不支持 `<video>` 嵌入；GIF 是唯一在所有客户端都自动播放的格式。`docs/preview.webp` 留作静态兜底/分享封面。
- **为什么有两份素材（`--snap` 静态帧 + 录屏动态帧）**：录屏帧带 alpha 但经过一次 ProRes 压缩，静止停留用 2x `--snap` 更干净；两者在拼接处实测差异很小（平均误差 < 1/255），看不出切换。
- **为什么循环能无缝**：首尾都是同一张干净背景（`pFly` 从 0.18 s 才开始、落款 12.5 s 前淡完），浮尘的漂移在 12.6 秒周期上闭合。改时间轴时保留这两点。
- **限制**：GIF 只有 1x 像素；若 App 的示例信件、主题绘制或动效时长有改动，需重跑 `capture.sh → prepare.py → render.py` 更新全部素材；时间轴里的阶段时长（如 0.8 s 拆信、1.35 s 羊皮纸销毁）与录屏段是一一对应的，改 App 时长要同步 `TL`。
