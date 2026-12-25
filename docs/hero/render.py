#!/usr/bin/env python3
"""Render the Feihong hero animation (docs/hero) to stills, frames and the README GIF.

  python3 render.py --stills 1.2,4.1,8.6,11.4   # quick look -> build/preview/*.png
  python3 render.py --all                       # every frame at 20 fps -> build/frames
  python3 render.py --encode                    # frames -> docs/preview.gif + docs/preview.webp
"""

from __future__ import annotations

import argparse
import functools
import http.server
import socketserver
import subprocess
import sys
import threading
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
BUILD = HERE / "build"
FPS_OUT = 20  # 50 ms per GIF frame

GIF_W, GIF_H = 900, 506   # 16:9, rendered ~1:1 by GitHub's README column
GIF_COLORS = 160
POSTER_FRAME = int(11.4 * FPS_OUT)  # lockup held still


def serve() -> tuple[socketserver.TCPServer, int]:
    class Quiet(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args):  # noqa: D401
            pass

    handler = functools.partial(Quiet, directory=str(REPO))
    httpd = socketserver.ThreadingTCPServer(("127.0.0.1", 0), handler)
    httpd.daemon_threads = True
    port = httpd.server_address[1]
    threading.Thread(target=httpd.serve_forever, daemon=True).start()
    return httpd, port


def open_page(port: int):
    from playwright.sync_api import sync_playwright

    pw = sync_playwright().start()
    browser = pw.chromium.launch()
    page = browser.new_page(viewport={"width": 1200, "height": 675}, device_scale_factor=2)
    page.goto(f"http://127.0.0.1:{port}/docs/hero/index.html", wait_until="load")
    page.evaluate("() => document.fonts.ready.then(() => true)")
    return pw, browser, page


# Seek the timeline, wait until the frame layers' images are decoded, then paint.
SETTLE_JS = """
async (t) => {
  window.__seek(t);
  const imgs = [...document.images].filter((im) => {
    const fr = im.closest('.frame');
    return im.src && im.getAttribute('src') && (!fr || fr.style.display !== 'none');
  });
  await Promise.all(imgs.map((im) => im.decode().catch(() => {})));
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
}
"""


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--stills", help="comma separated times (seconds)")
    ap.add_argument("--all", action="store_true")
    ap.add_argument("--encode", action="store_true")
    args = ap.parse_args()

    httpd, port = serve()
    try:
        if args.stills:
            from PIL import Image

            pw, browser, page = open_page(port)
            out_dir = BUILD / "preview"
            out_dir.mkdir(parents=True, exist_ok=True)
            for raw in args.stills.split(","):
                t = float(raw)
                page.evaluate(SETTLE_JS, t)
                out = out_dir / f"t{t:05.2f}.png"
                page.screenshot(path=str(out), type="png")
                im = Image.open(out)
                im.resize((im.width // 2, im.height // 2), Image.LANCZOS).save(out_dir / f"t{t:05.2f}-half.png")
                print("still", t, "->", out)
            browser.close()
            pw.stop()

        if args.all:
            pw, browser, page = open_page(port)
            total = page.evaluate("() => window.HERO_TOTAL")
            n = int(round(total * FPS_OUT))
            out_dir = BUILD / "frames"
            out_dir.mkdir(parents=True, exist_ok=True)
            for f in out_dir.glob("f_*.png"):
                f.unlink()
            for i in range(n):
                t = i / FPS_OUT
                page.evaluate(SETTLE_JS, t)
                page.screenshot(path=str(out_dir / f"f_{i:04d}.png"), type="png")
                if i % 20 == 0:
                    print(f"frame {i}/{n} (t={t:.2f}s)", flush=True)
            browser.close()
            pw.stop()
            print("rendered", n, "frames ->", out_dir)

        if args.encode:
            encode()
    finally:
        httpd.shutdown()


def encode() -> None:
    from PIL import Image

    frames = BUILD / "frames"
    n = len(list(frames.glob("f_*.png")))
    if n == 0:
        sys.exit("no frames (run --all first)")

    gif = REPO / "docs" / "preview.gif"
    raw = BUILD / "preview.raw.gif"
    vf = (
        f"scale={GIF_W}:{GIF_H}:flags=lanczos,split[s0][s1];"
        f"[s0]palettegen=max_colors={GIF_COLORS}:stats_mode=diff[p];"
        "[s1][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle"
    )
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-framerate", str(FPS_OUT),
        "-i", str(frames / "f_%04d.png"),
        "-vf", vf, "-loop", "0", str(raw),
    ], check=True)
    # ImageMagick's optimizer rewrites frame rectangles/disposal ~5% smaller.
    try:
        subprocess.run(["magick", str(raw), "-layers", "Optimize", str(gif)], check=True)
    except (OSError, subprocess.CalledProcessError):
        raw.replace(gif)
    raw.unlink(missing_ok=True)
    print(f"gif: {gif} {gif.stat().st_size / 1e6:.2f} MB  {GIF_W}x{GIF_H} @ {FPS_OUT}fps  {n} frames")

    # Static poster (Retina 2x, WebP) for people who need one still.
    poster = REPO / "docs" / "preview.webp"
    im = Image.open(frames / f"f_{POSTER_FRAME:04d}.png").convert("RGB")
    im.resize((1800, 1013), Image.LANCZOS).save(poster, "WEBP", quality=90, method=6)
    print(f"poster: {poster} {poster.stat().st_size / 1e3:.0f} KB")


if __name__ == "__main__":
    main()
