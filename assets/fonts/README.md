# 内置字体（开源，SIL OFL 1.1）

飞鸿把下面这些开源字体以 **子集（GB2312 6763 字 + ASCII + 常用标点 + 源码/文档中出现的字符）** 的形式静态编译进程序（`include_bytes!`，`AppSpec::fonts`），运行时不依赖系统是否安装、也不联网。

| 家族名（程序中） | 文件 | 原始字体 / 版本 | 用途 | 许可 |
|---|---|---|---|---|
| `Noto Sans SC` | `NotoSansSC-Regular.ttf` / `-Bold.ttf` | [Noto Sans SC](https://github.com/google/fonts/tree/main/ofl/notosanssc)（variable `wght`，实例化为 400 / 700） | 光讯：中文标题 / 正文 | OFL 1.1 |
| `Chakra Petch` | `ChakraPetch-Medium.ttf` / `-SemiBold.ttf` / `-Bold.ttf` | [Chakra Petch](https://github.com/google/fonts/tree/main/ofl/chakrapetch)（静态 500 / 600 / 700） | 光讯：拉丁 HUD 标题与标签 | OFL 1.1 |
| `JetBrains Mono` | `JetBrainsMono-Regular.ttf` / `-Medium.ttf` | [JetBrains Mono](https://github.com/google/fonts/tree/main/ofl/jetbrainsmono)（variable，400 / 500） | 光讯：时间戳与数据标签 | OFL 1.1 |
| `Noto Serif SC` | `NotoSerifSC-Regular.ttf` / `-Bold.ttf` | [Noto Serif SC](https://github.com/google/fonts/tree/main/ofl/notoserifsc)（variable，400 / 700） | 羊皮纸：中文宋体；尺素：印章与印刷体小标题 | OFL 1.1（保留名 `Source`，本子集未使用） |
| `Cinzel` | `Cinzel-SemiBold.ttf` / `-Bold.ttf` | [Cinzel](https://github.com/google/fonts/tree/main/ofl/cinzel)（variable，600 / 700） | 羊皮纸：拉丁铭文大写标题 | OFL 1.1 |
| `EB Garamond` | `EBGaramond-Regular/Medium/SemiBold.ttf`、`EBGaramond-Italic.ttf` | [EB Garamond](https://github.com/google/fonts/tree/main/ofl/ebgaramond)（variable，400/500/600 + Italic 400） | 羊皮纸：拉丁正文与邮戳日期；尺素：日期数字 | OFL 1.1 |
| `Feihong Kai` | `FeihongKai-Regular.ttf` / `-Medium.ttf` | 基于 [LXGW WenKai（霞鹜文楷）v1.530](https://github.com/lxgw/LxgwWenKai/releases/tag/v1.530) 子集化改名 | 尺素：楷体正文、落款、题签 | OFL 1.1（因修改/子集化按 OFL 要求改用独立家族名；版权声明与许可原文保留） |
| `Ma Shan Zheng` | `MaShanZheng-Regular.ttf` | [Ma Shan Zheng（马善政毛笔楷书）](https://github.com/google/fonts/tree/main/ofl/mashanzheng) | 尺素：毛笔标题 / 印章 / 题签 | OFL 1.1 |

- 每个字体的许可原文在 `licenses/`（随仓库与发行包一起提供；OFL 允许打包再分发，只要保留版权与许可）。
- 子集只做了字符裁剪、可变字体实例化与家族名规范化（`Chakra Petch` / `Feihong Kai` / `Noto *` 等同家族多字重统一到 typographic family；`Feihong Kai` 按 OFL 保留名条款改名），没有改动字形设计。
- 程序里用 CSS 风格字体列表做混排，例如 `"Chakra Petch, Noto Sans SC"`：拉丁/数字用 Chakra Petch，中文自动落到 Noto Sans SC；`"Ma Shan Zheng, Feihong Kai"`：标题用毛笔楷书，缺字回退到飞鸿楷。
- 缺字时 Rune 还会回退到系统字体（如 `✦`、`⚜` 这些装饰符号由系统字体补齐）。
