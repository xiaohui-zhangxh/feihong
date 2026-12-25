/**
 * feihong-notify — OpenCode plugin: send a 飞鸿 (Feihong) letter when a session starts and
 * when it finishes. The letters open by themselves, stay a few seconds, then close again,
 * so they work as auto-playing screen messages (for example while watching TV).
 *
 * Load it from opencode.json:
 *   plugins: [{ "package": "./plugins/feihong-notify", "options": { "position": "top-right" } }]
 */
import { Plugin } from "@opencode/plugin"
import { connect } from "node:net"
import { appendFileSync } from "node:fs"
import { readFile } from "node:fs/promises"
import { homedir } from "node:os"
import { basename, join } from "node:path"

type Position = "center" | "top-left" | "top-right" | "bottom-left" | "bottom-right"

type Options = {
  /** Fixed TCP port; by default the plugin reads Feihong's config file and scans 7420–7432. */
  port?: number
  /** Where the letters appear: center or a corner. Default "top-right". */
  position?: Position
  /** Override the position for the "task started" letter only. */
  startPosition?: Position
  /** Override the position for the "task finished" letter only. */
  endPosition?: Position
  /** Seconds an opened letter stays on screen before it closes itself (sets both start and end). */
  autoClose?: number
  /** Start / end letter lifetime in seconds (defaults 4 and 8, or autoClose when set). */
  startAutoClose?: number
  endAutoClose?: number
  startTheme?: string
  endTheme?: string
  /** Set either to false to turn off start or end notifications. */
  notifyStart?: boolean
  notifyEnd?: boolean
  /** Also notify for subagent (child) sessions. Default false. */
  notifySubagents?: boolean
  debug?: boolean
}

type SessionLike = {
  id?: string
  parentID?: string
  title?: string
  agent?: string
  location?: { directory?: string }
}

type EventLike = {
  type?: string
  data?: { sessionID?: string; error?: { message?: string; type?: string }; reason?: string }
}

const POSITIONS: Position[] = ["center", "top-left", "top-right", "bottom-left", "bottom-right"]

function isPosition(value: unknown): value is Position {
  return typeof value === "string" && (POSITIONS as string[]).includes(value)
}

function seconds(value: unknown, fallback: number): number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 ? Math.min(value, 3600) : fallback
}

function formatDuration(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000))
  if (total < 60) return `${total} 秒`
  const minutes = Math.floor(total / 60)
  const rest = total % 60
  return rest ? `${minutes} 分 ${rest} 秒` : `${minutes} 分`
}

function shortLabel(info: SessionLike | undefined, sessionID: string): string {
  const title = info?.title?.trim()
  if (title && title !== "New session") return title
  const dir = info?.location?.directory
  if (dir) return basename(dir)
  return sessionID.slice(0, 12)
}

/** Port from FEIHONG_PORT or Feihong's config file, when the user pinned one. */
async function configuredPort(): Promise<number | undefined> {
  const env = process.env.FEIHONG_PORT?.trim()
  if (env && /^\d+$/.test(env)) return Number(env)
  try {
    const path = join(homedir(), "Library", "Application Support", "Feihong", "config.json")
    const parsed = JSON.parse(await readFile(path, "utf8")) as { tcp_port?: unknown; port?: unknown }
    const port = parsed.tcp_port ?? parsed.port
    if (typeof port === "number" && Number.isInteger(port) && port > 0 && port < 65536) return port
  } catch {}
  return undefined
}

function sendToPort(port: number, line: string): Promise<string | undefined> {
  return new Promise((resolve) => {
    let done = false
    let reply = ""
    const socket = connect({ host: "127.0.0.1", port })
    const finish = (value?: string) => {
      if (done) return
      done = true
      clearTimeout(timer)
      socket.destroy()
      resolve(value)
    }
    const timer = setTimeout(() => finish(undefined), 350)
    socket.setEncoding("utf8")
    socket.on("connect", () => socket.write(line + "\n"))
    socket.on("data", (chunk: string) => {
      reply += chunk
      if (reply.includes("\n")) finish(reply.trim())
    })
    socket.on("error", () => finish(undefined))
    socket.on("close", () => finish(reply.trim() || undefined))
  })
}

type SharedListener = {
  refs: number
  controller: AbortController
}

// OpenCode loads a configured plugin once per open location; all those instances share one
// event stream, so keep a single global listener or every event would send N duplicate letters.
const guard = globalThis as typeof globalThis & { __feihongNotifyListener?: SharedListener }

type FeihongLetter = {
  theme: string
  sender?: string
  recipient?: string
  title: string
  body: string
  auto_open: number
  auto_close: number
  position: Position
}

async function sendLetter(letter: FeihongLetter, explicitPort: number | undefined, dbg: (message: string) => void): Promise<void> {
  const ports: number[] = []
  if (explicitPort) ports.push(explicitPort)
  const configured = await configuredPort()
  if (configured) ports.push(configured)
  for (let port = 7420; port <= 7432; port++) ports.push(port)

  const line = JSON.stringify({ type: "letter", ...letter })
  for (const port of [...new Set(ports)]) {
    const reply = await sendToPort(port, line)
    if (!reply) continue
    // Feihong always answers one JSON object with "ok" / "status"; anything else is another service.
    if (!reply.includes('"ok"') && !reply.includes('"status"')) continue
    dbg(`port ${port}: ${reply}`)
    return
  }
  dbg("Feihong is not reachable on 127.0.0.1:7420–7432")
}

export default Plugin.define({
  id: "feihong-notify",
  async setup(ctx) {
    const raw = (ctx.options ?? {}) as Options
    const debug = raw.debug === true
    const dbgFile = process.env.FEIHONG_NOTIFY_DEBUG_FILE || "/tmp/feihong-notify-debug.log"
    const dbg = (message: string) => {
      if (!debug) return
      try {
        appendFileSync(dbgFile, `${new Date().toISOString()} [${process.pid}] options=${JSON.stringify(raw)} ${message}\n`)
      } catch {}
    }
    const existing = guard.__feihongNotifyListener
    if (existing) {
      existing.refs += 1
      dbg(`reuse listener (refs=${existing.refs})`)
      return () => {
        existing.refs = Math.max(0, existing.refs - 1)
        if (existing.refs === 0 && guard.__feihongNotifyListener === existing) {
          guard.__feihongNotifyListener = undefined
          existing.controller.abort()
        }
      }
    }
    const shared: SharedListener = { refs: 1, controller: new AbortController() }
    guard.__feihongNotifyListener = shared
    dbg("setup listener")
    const explicitPort = typeof raw.port === "number" && Number.isInteger(raw.port) ? raw.port : undefined
    const basePosition: Position = isPosition(raw.position) ? raw.position : "top-right"
    const startPosition: Position = isPosition(raw.startPosition) ? raw.startPosition : basePosition
    const endPosition: Position = isPosition(raw.endPosition) ? raw.endPosition : basePosition
    const startAutoClose = seconds(raw.startAutoClose, seconds(raw.autoClose, 4))
    const endAutoClose = seconds(raw.endAutoClose, seconds(raw.autoClose, 8))
    const startTheme = typeof raw.startTheme === "string" && raw.startTheme ? raw.startTheme : "signal"
    const endTheme = typeof raw.endTheme === "string" && raw.endTheme ? raw.endTheme : "parchment"
    const notifyStart = raw.notifyStart !== false
    const notifyEnd = raw.notifyEnd !== false
    const notifySubagents = raw.notifySubagents === true

    const startedAt = new Map<string, number>()
    const sessionCache = new Map<string, SessionLike>()

    const getSession = async (sessionID: string, fresh = false): Promise<SessionLike | undefined> => {
      if (!fresh) {
        const cached = sessionCache.get(sessionID)
        if (cached) return cached
      }
      try {
        const info = (await ctx.session.get({ sessionID })) as unknown as SessionLike | undefined
        if (info) {
          sessionCache.set(sessionID, info)
          if (sessionCache.size > 500) sessionCache.delete(sessionCache.keys().next().value as string)
        }
        return info
      } catch {
        return sessionCache.get(sessionID)
      }
    }

    const handle = async (event: EventLike) => {
      const type = event?.type
      const sessionID = event?.data?.sessionID
      if (!type || !sessionID) return
      const isStart = type === "session.execution.started"
      const isEnd =
        type === "session.execution.succeeded" ||
        type === "session.execution.failed" ||
        type === "session.execution.interrupted"
      if (!isStart && !isEnd) return
      if (isStart && !notifyStart) return
      if (isEnd && !notifyEnd) return

      const info = await getSession(sessionID, isEnd)
      if (!notifySubagents && info?.parentID) return
      const label = shortLabel(info, sessionID)
      const dir = info?.location?.directory

      if (isStart) {
        startedAt.set(sessionID, Date.now())
        const lines = [`会话：${label}`]
        if (dir) lines.push(`目录：${dir}`)
        if (info?.agent) lines.push(`代理：${info.agent}`)
        lines.push("状态：开始执行")
        await sendLetter(
          {
            theme: startTheme,
            sender: "OpenCode",
            recipient: "你",
            title: `任务开始 · ${label}`,
            body: lines.join("\n"),
            auto_open: 0,
            auto_close: startAutoClose,
            position: startPosition,
          },
          explicitPort,
          dbg,
        )
        return
      }

      const started = startedAt.get(sessionID)
      startedAt.delete(sessionID)
      const elapsed = started ? Date.now() - started : undefined
      const outcome =
        type === "session.execution.succeeded"
          ? "已完成"
          : type === "session.execution.failed"
            ? `失败${event.data?.error?.message ? `：${event.data.error.message}` : ""}`
            : `已中断${event.data?.reason ? `（${event.data.reason}）` : ""}`
      const titlePrefix =
        type === "session.execution.succeeded" ? "任务完成" : type === "session.execution.failed" ? "任务失败" : "任务中断"
      const lines = [`会话：${label}`, `结果：${outcome}`]
      if (elapsed !== undefined) lines.push(`用时：${formatDuration(elapsed)}`)
      if (dir) lines.push(`目录：${dir}`)
      await sendLetter(
        {
          theme: endTheme,
          sender: "OpenCode",
          recipient: "你",
          title: `${titlePrefix} · ${label}`,
          body: lines.join("\n"),
          auto_open: 0,
          auto_close: endAutoClose,
          position: endPosition,
        },
        explicitPort,
        dbg,
      )
    }

    const controller = shared.controller
    void (async () => {
      try {
        for await (const rawEvent of ctx.event.subscribe({
          types: [
            "session.execution.started",
            "session.execution.succeeded",
            "session.execution.failed",
            "session.execution.interrupted",
          ],
          signal: controller.signal,
        })) {
          const event = rawEvent as unknown as EventLike
          dbg(`event ${event.type} ${JSON.stringify(event.data ?? {})}`)
          void handle(event).catch((error) => {
            dbg(`handler failed ${error instanceof Error ? error.stack ?? error.message : String(error)}`)
          })
        }
      } catch (error) {
        if (!controller.signal.aborted) dbg(`event pump failed ${error instanceof Error ? error.stack ?? error.message : String(error)}`)
      }
    })()

    return () => {
      shared.refs = Math.max(0, shared.refs - 1)
      if (shared.refs === 0 && guard.__feihongNotifyListener === shared) {
        guard.__feihongNotifyListener = undefined
        shared.controller.abort()
      }
    }
  },
})
