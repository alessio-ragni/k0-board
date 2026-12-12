// Drives the installed `claude` CLI over stream-json and records every line both ways.
import { spawn, execFileSync } from 'node:child_process'
import { appendFileSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'

export const BIN = homedir() + '/.local/bin/claude'
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

/** The environment of a terminal, not of the Claude Code session this may be running inside. */
export function cleanEnv() {
  const env = { ...process.env, CLAUDE_CODE_ENABLE_TODO_TOOLS: '1' }
  for (const k of Object.keys(env)) if (k === 'CLAUDECODE' || k === 'AI_AGENT' || k === 'CLAUDE_PID' || k === 'CLAUDE_EFFORT' || (k.startsWith('CLAUDE_CODE_') && k !== 'CLAUDE_CODE_ENABLE_TODO_TOOLS')) delete env[k]
  return env
}

export class Claude {
  constructor({ cwd, args = [], log }) {
    this.t0 = performance.now()
    this.log = log
    if (log) writeFileSync(log, '')
    this.msgs = []
    this.waiters = []
    this.onRequest = () => null
    this.n = 0
    this.p = spawn(BIN, ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--include-partial-messages', '--verbose', '--permission-prompt-tool', 'stdio', ...args], { cwd, env: cleanEnv(), stdio: ['pipe', 'pipe', 'pipe'] })
    this.err = ''
    this.p.stderr.on('data', (d) => (this.err += d))
    this.exited = new Promise((r) => this.p.on('exit', (code, sig) => { this.code = code ?? sig; r(this.code); this.poke() }))
    let buf = ''
    this.p.stdout.on('data', (d) => {
      buf += d
      let i
      while ((i = buf.indexOf('\n')) >= 0) {
        const line = buf.slice(0, i); buf = buf.slice(i + 1)
        if (!line.trim()) continue
        let m; try { m = JSON.parse(line) } catch { m = { type: 'UNPARSED', line } }
        const at = performance.now() - this.t0
        this.record('out', at, m)
        this.msgs.push({ at, m })
        if (m.type === 'control_request') { const a = this.onRequest(m.request, m.request_id); if (a) this.answer(m.request_id, a) }
        this.poke()
      }
    })
  }
  record(dir, at, m) { if (this.log) appendFileSync(this.log, JSON.stringify({ dir, at: Math.round(at), m }) + '\n') }
  poke() { for (const w of [...this.waiters]) w() }
  send(m) { this.record('in', performance.now() - this.t0, m); this.p.stdin.write(JSON.stringify(m) + '\n') }
  say(content) { const at = performance.now() - this.t0; this.send({ type: 'user', message: { role: 'user', content }, parent_tool_use_id: null }); return at }
  control(request) { const request_id = `k0-${++this.n}`; this.send({ type: 'control_request', request_id, request }); return this.until((m) => m.type === 'control_response' && m.response?.request_id === request_id, 60000).then((x) => x?.m.response) }
  answer(request_id, response) { this.send({ type: 'control_response', response: { subtype: 'success', request_id, response } }) }
  until(test, ms = 180000, from = 0) {
    let i = from
    return new Promise((res) => {
      const t = setTimeout(() => done(null), ms)
      const done = (v) => { clearTimeout(t); this.waiters = this.waiters.filter((w) => w !== look); res(v) }
      const look = () => { for (; i < this.msgs.length; i++) if (test(this.msgs[i].m)) return done({ ...this.msgs[i], i }); if (this.code !== undefined) done(null) }
      this.waiters.push(look); look()
    })
  }
  close() { this.p.stdin.end(); return this.exited }
  footprint() { return footprint(this.p.pid) }
}
export function footprint(pid) {
  try { const m = /Footprint:\s+([\d.]+)\s+(KB|MB|GB)/.exec(execFileSync('footprint', ['-p', String(pid)], { stdio: ['ignore', 'pipe', 'ignore'] }).toString()); return m ? Math.round(m[1] * { KB: 1 / 1024, MB: 1, GB: 1024 }[m[2]]) : null } catch { return null }
}
