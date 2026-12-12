// Loaded with `node --import` in front of old k0's server when the contract harness runs it.
//
// Old k0 reaches the machine through child processes — `sudo pmset`, `caffeinate`, `osascript`,
// `open`, `git`, `ps` — and through `process.kill` and `fetch`. Under the harness none of that may
// happen: the owner is using this Mac. Every child process becomes `/usr/bin/false` (which fails,
// and k0 treats a failed command as "not available"), every signal but 0 is dropped, and every
// network request is refused. What was asked for is written to stderr so the run can be audited.

import { createRequire, syncBuiltinESMExports } from 'node:module'

const require = createRequire(import.meta.url)
const cp = require('node:child_process')
const FALSE = '/usr/bin/false'
const say = (what) => process.stderr.write(`[sandbox] blocked ${what}\n`)

const tail = (rest) => (Array.isArray(rest[0]) ? rest.slice(1) : rest)

const { spawn, execFile, exec, spawnSync, execFileSync, execSync } = cp
cp.spawn = (cmd, ...rest) => (say(`spawn ${cmd}`), spawn(FALSE, [], ...tail(rest).filter((x) => typeof x === 'object')))
cp.execFile = (cmd, ...rest) => (say(`execFile ${cmd}`), execFile(FALSE, [], ...tail(rest)))
cp.exec = (cmd, ...rest) => (say(`exec ${String(cmd).split(' ')[0]}`), exec(FALSE, ...rest))
cp.fork = (mod) => (say(`fork ${mod}`), spawn(FALSE, []))
cp.spawnSync = (cmd, ...rest) => (say(`spawnSync ${cmd}`), spawnSync(FALSE, [], ...tail(rest)))
cp.execFileSync = (cmd, ...rest) => (say(`execFileSync ${cmd}`), execFileSync(FALSE, [], ...tail(rest)))
cp.execSync = (cmd, ...rest) => (say(`execSync ${String(cmd).split(' ')[0]}`), execSync(FALSE, ...rest))
syncBuiltinESMExports()

const kill = process.kill.bind(process)
process.kill = (pid, signal) => {
  if (signal === 0) return kill(pid, 0)
  say(`kill ${pid} ${signal ?? 'SIGTERM'}`)
  return true
}

globalThis.fetch = async (url) => {
  say(`fetch ${url}`)
  throw new Error('network blocked by the contract sandbox')
}
