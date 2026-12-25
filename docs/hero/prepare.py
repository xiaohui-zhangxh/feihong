#!/usr/bin/env python3
"""Build the hero animation's image assets from real Feihong captures.

Inputs (created here if missing):
  build/captures/{flow,fly}-<theme>.mov   real app animations, recorded through
                                          `capture.sh` (ProRes 4444 = true alpha)
  build/stills/<scene>@2x.png             headless RGBA snapshots of static scenes

Outputs:
  build/assets/<theme>/...webp            cropped frames, sized for their on-stage scale
  build/manifest.js                       window.HERO_ASSETS consumed by index.html
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from PIL import Image
import numpy as np

HERE = Path(__file__).resolve().parent
BUILD = HERE / "build"
CAPTURES = BUILD / "captures"
STILLS = BUILD / "stills"
ASSETS = BUILD / "assets"
REPO = HERE.parent.parent
FEIHONG_BIN = REPO / "target" / "debug" / "feihong"

THEMES = ["parchment", "signal", "feather"]
# On-stage scale for each theme's app frame (1x logical 950x775 -> CSS px).
DISPLAY_SCALE = {"parchment": 0.84, "signal": 0.58, "feather": 0.58}
FPS = 30
FRAME_W, FRAME_H = 1900, 1550  # 2x of 950x775

# Frame ranges (0-based, inclusive), measured from the captures' alpha curves.
FLY_RANGE = (0, 50)          # 1.7 s flight, lands as the resting envelope
OPEN_RANGE = (15, 39)        # 0.8 s opening (click is released at ~frame 14)
CLOSE_END = {"signal": 124, "parchment": 127, "feather": 130}  # duration 1.25 / 1.35 / 1.5 s
CLOSE_START = 87


def run(cmd: list[str]) -> None:
    subprocess.run(cmd, check=True)


def ensure_stills() -> None:
    STILLS.mkdir(parents=True, exist_ok=True)
    for theme in THEMES:
        for phase in ("rest", "open"):
            out = STILLS / f"{phase}-{theme}@2x.png"
            if out.exists():
                continue
            run([
                str(FEIHONG_BIN), "--window", "feihong", "--scene", f"{phase}-{theme}",
                "--size", "950x775", "--scale", "2", "--snap", str(out),
            ])


def extract_pngs(mov: Path, out_dir: Path) -> list[Path]:
    """Decode a capture to RGBA PNG frames (ffmpeg writes 1-based names)."""
    out_dir.mkdir(parents=True, exist_ok=True)
    run(["ffmpeg", "-v", "error", "-y", "-i", str(mov), str(out_dir / "f_%04d.png")])
    return sorted(out_dir.glob("f_*.png"))


def union_bbox(frames: list[Path], threshold: int = 6, pad: int = 24) -> tuple[int, int, int, int]:
    x0 = y0 = 10**9
    x1 = y1 = -1
    for f in frames:
        alpha = np.asarray(Image.open(f))[:, :, 3]
        ys, xs = np.where(alpha > threshold)
        if len(xs) == 0:
            continue
        x0, x1 = min(x0, int(xs.min())), max(x1, int(xs.max()) + 1)
        y0, y1 = min(y0, int(ys.min())), max(y1, int(ys.max()) + 1)
    x0 = max(0, x0 - pad)
    y0 = max(0, y0 - pad)
    x1 = min(FRAME_W, x1 + pad)
    y1 = min(FRAME_H, y1 + pad)
    # even edges keep the 2x -> logical division clean
    x0 -= x0 % 2
    y0 -= y0 % 2
    x1 += x1 % 2
    y1 += y1 % 2
    return x0, y0, x1, y1


def save_clip_frames(frames: list[Path], crop: tuple[int, int, int, int], scale: float,
                     out_dir: Path, quality: int) -> int:
    x0, y0, x1, y1 = crop
    w, h = x1 - x0, y1 - y0
    out_w, out_h = round(w * scale), round(h * scale)
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True)
    for i, f in enumerate(frames):
        im = Image.open(f).convert("RGBA").crop((x0, y0, x1, y1))
        if (out_w, out_h) != (w, h):
            im = im.resize((out_w, out_h), Image.LANCZOS)
        im.save(out_dir / f"{i:03d}.webp", "WEBP", quality=quality, method=4)
    return len(frames)


def save_still(src: Path, scale: float, out_path: Path, quality: int = 88) -> dict:
    im = Image.open(src).convert("RGBA")
    arr = np.asarray(im)[:, :, 3]
    ys, xs = np.where(arr > 2)
    pad = 28
    x0 = max(0, (int(xs.min()) - pad) // 2 * 2)
    y0 = max(0, (int(ys.min()) - pad) // 2 * 2)
    x1 = min(FRAME_W, (int(xs.max()) + 1 + pad + 1) // 2 * 2)
    y1 = min(FRAME_H, (int(ys.max()) + 1 + pad + 1) // 2 * 2)
    w, h = x1 - x0, y1 - y0
    out = im.crop((x0, y0, x1, y1)).resize((round(w * scale), round(h * scale)), Image.LANCZOS)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out.save(out_path, "WEBP", quality=quality, method=4)
    return {"src": str(out_path.relative_to(BUILD)), "crop": [x0, y0, w, h]}


def main() -> None:
    ensure_stills()
    if ASSETS.exists():
        shutil.rmtree(ASSETS)
    ASSETS.mkdir(parents=True, exist_ok=True)
    manifest: dict = {"fps": FPS, "frame": [950, 775], "themes": {}}

    with tempfile.TemporaryDirectory(prefix="feihong-hero-") as tmp:
        tmp = Path(tmp)
        for theme in THEMES:
            scale = DISPLAY_SCALE[theme]
            info: dict = {"scale": scale, "stills": {}, "clips": {}}
            for phase in ("rest", "open"):
                out_path = ASSETS / theme / f"{phase}.webp"
                info["stills"][phase] = save_still(STILLS / f"{phase}-{theme}@2x.png", scale, out_path)

            flow_mov = CAPTURES / f"flow-{theme}.mov"
            fly_mov = CAPTURES / f"fly-{theme}.mov"
            if not flow_mov.exists() or not fly_mov.exists():
                sys.exit(f"missing captures for {theme} (run capture.sh first)")

            flow_frames = extract_pngs(flow_mov, tmp / f"flow-{theme}")
            fly_src = extract_pngs(fly_mov, tmp / f"fly-{theme}")
            for name, frames, clip_dir in [
                ("fly", fly_src[FLY_RANGE[0]:FLY_RANGE[1] + 1], ASSETS / theme / "fly"),
                ("opening", flow_frames[OPEN_RANGE[0]:OPEN_RANGE[1] + 1], ASSETS / theme / "opening"),
                ("closing", flow_frames[CLOSE_START:CLOSE_END[theme] + 1], ASSETS / theme / "closing"),
            ]:
                crop = union_bbox(frames)
                n = save_clip_frames(frames, crop, scale, clip_dir, quality=82)
                x0, y0, x1, y1 = crop
                info["clips"][name] = {
                    "dir": str(clip_dir.relative_to(BUILD)),
                    "n": n,
                    "crop": [x0, y0, x1 - x0, y1 - y0],
                }
                print(f"{theme}/{name}: {n} frames crop={crop} ({x1 - x0}x{y1 - y0})")
            manifest["themes"][theme] = info

    (BUILD / "manifest.js").write_text("window.HERO_ASSETS = " + json.dumps(manifest, indent=1) + ";\n")
    print("wrote", BUILD / "manifest.js")


if __name__ == "__main__":
    main()
