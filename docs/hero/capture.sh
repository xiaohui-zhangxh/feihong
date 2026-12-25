#!/bin/sh
# Record the real Feihong animations used by the README hero.
#
#   docs/hero/capture.sh
#
# Needs the debug binary (cargo build). The release binary hangs on --snap/--video,
# so the debug one is intentional. Captures are ProRes 4444 with an alpha channel:
# a transparent background and true per-pixel alpha (shadows and glows included).
set -eu

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
bin="$repo/target/debug/feihong"
out="$here/build/captures"
mkdir -p "$out"

[ -x "$bin" ] || { echo "missing $bin — run: cargo build" >&2; exit 1; }

# 0.40 s: click the wax seal (opens the letter). 2.80 s: click blank space (closes it).
cat > "$out/click.json" <<'EOF'
[{"t":0.4,"type":"click","x":475,"y":387},{"t":2.8,"type":"click","x":60,"y":60}]
EOF

for theme in signal parchment feather; do
  "$bin" --window feihong --scene "rest-$theme" --size 950x775 --scale 2 \
    --fps 30 --duration 4.6 --realtime --script "$out/click.json" \
    --video "$out/flow-$theme.mov" --prores 4444 > "$out/flow-$theme.log" 2>&1
  echo "recorded flow-$theme.mov"
done

for theme in signal parchment feather; do
  "$bin" --window feihong --scene "fly-$theme" --size 950x775 --scale 2 \
    --fps 30 --duration 1.9 --realtime \
    --video "$out/fly-$theme.mov" --prores 4444 > "$out/fly-$theme.log" 2>&1
  echo "recorded fly-$theme.mov"
done

echo "captures -> $out"
