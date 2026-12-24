#!/bin/bash
# 飞鸿 Feihong · 安装助手（未签名分发版）
# 作用：清除 macOS 隔离属性 → 复制到「应用程序」→ 校验 → 启动。
# 测试用环境变量：FEIHONG_INSTALL_DIR（默认 /Applications）、FEIHONG_NO_OPEN=1。
set -uo pipefail
cd "$(dirname "$0")"

APP_SRC="飞鸿.app"
TARGET_ROOT="${FEIHONG_INSTALL_DIR:-/Applications}"
DEST="$TARGET_ROOT/飞鸿.app"

echo "=============================================="
echo "  飞鸿 Feihong · 安装助手"
echo "=============================================="
echo

if [ ! -d "$APP_SRC" ]; then
  echo "✗ 找不到 飞鸿.app。"
  echo "  请把本脚本和 飞鸿.app 放在同一个文件夹里（从 DMG 或 zip 里一起拷出来）。"
  echo
  [ -t 0 ] && read -r -p "按回车关闭..." _
  exit 1
fi

echo "① 清除下载隔离属性（macOS 会把未签名 App 标记为「已损坏」）..."
xattr -dr com.apple.quarantine "$APP_SRC" 2>/dev/null || true

echo "② 复制到：$DEST"
if ! mkdir -p "$TARGET_ROOT" 2>/dev/null; then
  echo "✗ 无法写入 $TARGET_ROOT。请改用「手动安装」或把 App 直接拖进「应用程序」。"
  [ -t 0 ] && read -r -p "按回车关闭..." _
  exit 1
fi

if [ -d "$DEST" ]; then
  if [ -t 0 ]; then
    read -r -p "   已存在 $DEST，是否覆盖？[y/N] " ans
    case "$ans" in
      y|Y) rm -rf "$DEST" ;;
      *) echo "已取消。"; exit 0 ;;
    esac
  else
    rm -rf "$DEST"
  fi
fi

if ! cp -R "$APP_SRC" "$DEST"; then
  echo "✗ 复制失败（可能没有写入权限）。请改用「手动安装」把 App 拖进「应用程序」后执行："
  echo "    xattr -dr com.apple.quarantine /Applications/飞鸿.app"
  [ -t 0 ] && read -r -p "按回车关闭..." _
  exit 1
fi
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true

echo "③ 检查应用..."
if codesign --verify --deep --strict "$DEST" 2>/dev/null; then
  echo "   本机校验通过。"
else
  echo "   校验有警告（未签名版正常现象，可继续使用）。"
fi

echo "④ 启动飞鸿..."
if [ "${FEIHONG_NO_OPEN:-0}" != "1" ]; then
  open "$DEST" || true
fi

echo
echo "完成！顶部状态栏会出现信封小图标（Dock 里不会出现）。"
echo "· 先看效果：点菜单 →「发一封测试信」→ 选一个皮肤。"
echo "· 让 AI 递信：对 AI 说「读一下 http://127.0.0.1:7421/setup ，按里面的说明完成飞鸿（Feihong）MCP 的安装和使用」。"
echo "· 若图标没出现：请稍等几秒，或重新打开「应用程序/飞鸿.app」。"
echo "· 卸载：菜单点「退出飞鸿」，再把 飞鸿.app 从「应用程序」拖进废纸篓。"
echo
if [ -t 0 ]; then
  read -r -p "按回车关闭本窗口..." _
fi
