#!/usr/bin/env python3
"""Send one letter to the 信封 Envelope app over its line-delimited TCP protocol."""
import argparse
import json
import socket
import sys

p = argparse.ArgumentParser(description=__doc__)
p.add_argument("--host", default="127.0.0.1")
p.add_argument("--port", type=int, default=7420)
p.add_argument("--theme", default="parchment", help="signal | parchment | feather")
p.add_argument("--icon", default=None)
p.add_argument("--sender", default="小秘书")
p.add_argument("--recipient", default="老板")
p.add_argument("--title", default="")
p.add_argument("--body", default="")
p.add_argument("--sent-at", default=None)
p.add_argument("--position", default=None, help="center | top-left | top-right | bottom-left | bottom-right")
p.add_argument("--auto-open", type=float, default=None, help="seconds after landing to open (0 = as soon as it lands)")
p.add_argument("--auto-close", type=float, default=None, help="seconds the opened card stays before closing")
p.add_argument("--ping", action="store_true")
a = p.parse_args()
if not a.ping and not a.title:
    p.error("--title is required unless --ping")

msg = {"type": "ping"} if a.ping else {
    "type": "letter",
    "theme": a.theme,
    "sender": a.sender,
    "recipient": a.recipient,
    "title": a.title,
    "body": a.body,
}
if a.icon:
    msg["icon"] = a.icon
if a.sent_at:
    msg["sent_at"] = a.sent_at
if a.position:
    msg["position"] = a.position
if a.auto_open is not None:
    msg["auto_open"] = a.auto_open
if a.auto_close is not None:
    msg["auto_close"] = a.auto_close

with socket.create_connection((a.host, a.port), timeout=5) as s:
    s.sendall((json.dumps(msg, ensure_ascii=False) + "\n").encode())
    s.shutdown(socket.SHUT_WR)
    reply = s.makefile("r", encoding="utf-8").read().strip()
print(reply)
sys.exit(0 if '"ok":true' in reply.replace(" ", "") or '"ok": true' in reply else 1)
