import { Claude, sleep, footprint, cleanEnv, BIN } from './claude.mjs'
import { randomUUID } from 'node:crypto'
import { spawn, execFileSync } from 'node:child_process'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { homedir } from 'node:os'
const cwd = process.argv[2], id = randomUUID(), base = ['--allow-dangerously-skip-permissions', '--permission-mode', 'plan', '--model', 'sonnet']
const usage = (r) => { const u = r?.m.usage ?? {}; return `cache read ${u.cache_read_input_tokens} write ${u.cache_creation_input_tokens}` }
const turn = async (c, text) => { const n = c.msgs.length, s = c.say(text); const d = await c.until((m) => m.type === 'stream_event' && m.event?.delta?.type === 'text_delta', 90000, n); const r = await c.until((m) => m.type === 'result', 90000, n); console.log(`  "${String(r?.m.result).slice(0, 60)}" first word ${Math.round(d?.at - s)} ms, total ${Math.round(r?.at - s)} ms, ${usage(r)}`) }
// An interactive session in a pseudo terminal: what a Terminal window runs, minus the window.
const PTY = `import pty,os,sys,select,time,fcntl,termios,struct
pid,fd=pty.fork()
if pid==0: os.execv(sys.argv[1],sys.argv[1:])
fcntl.ioctl(fd,termios.TIOCSWINSZ,struct.pack('HHHH',50,160,0,0))
print('PID',pid,flush=True);t=time.time();buf=b'';seen=False
fcntl.fcntl(0,fcntl.F_SETFL,os.O_NONBLOCK)
while True:
  r,_,_=select.select([fd,0],[],[],1)
  if fd in r:
    try: d=os.read(fd,65536)
    except OSError: break
    if not d: break
    buf=(buf+d)[-200000:]
    if not seen and '❯'.encode() in buf: seen=True; print('READY',round((time.time()-t)*1000),flush=True)
  if 0 in r:
    d=os.read(0,65536)
    if not d: break
    os.write(fd,d)
`
const terminal = (args) => new Promise((res) => {
  const p = spawn('python3', ['-I', '-c', PTY, BIN, ...args], { cwd, env: { ...cleanEnv(), TERM: 'xterm-256color' } }); let out = ''
  p.stderr.on('data', (d) => process.stdout.write(d)); p.stdout.on('data', (d) => { out += d; const m = /PID (\d+)[\s\S]*READY (\d+)/.exec(out); if (m && !p.done) { p.done = 1; res({ p, pid: +m[1], ready: +m[2], type: (s) => p.stdin.write(s) }) } })
  setTimeout(() => res({ p, pid: +(/PID (\d+)/.exec(out)?.[1]), ready: null, type: (s) => p.stdin.write(s) }), 30000)
})
const stop = async (t) => { try { process.kill(t.pid) } catch {} await sleep(1500); t.p.kill() }

console.log('== window session, then parked, then back')
let c = new Claude({ cwd, args: [...base, '--session-id', id] }); await c.control({ subtype: 'initialize' }); console.log('  start', Math.round(performance.now() - c.t0), 'ms')
await turn(c, 'Remember the word TANGERINE. Reply only: ok'); await turn(c, 'Reply only: ready'); await sleep(2000); console.log('  idle', c.footprint(), 'MB'); let t = performance.now(); await c.close(); console.log('  park', Math.round(performance.now() - t), 'ms')
c = new Claude({ cwd, args: ['--allow-dangerously-skip-permissions', '--permission-mode', 'plan', '--model', 'sonnet', '--resume', id] }); await c.control({ subtype: 'initialize' }); console.log('  wake', Math.round(performance.now() - c.t0), 'ms')
await turn(c, 'Which word did I ask you to remember? Only the word.'); await c.close()
console.log('== the same conversation in a terminal')
let x = await terminal([...base, '--resume', id]); console.log('  ready', x.ready, 'ms'); await sleep(4000); console.log('  idle', footprint(x.pid), 'MB')
x.type('Say the remembered word backwards, then stop.'); await sleep(600); x.type('\r'); await sleep(12000); console.log('  after a turn', footprint(x.pid), 'MB'); await stop(x)
console.log('== and back in a window')
c = new Claude({ cwd, args: [...base, '--resume', id] }); await c.control({ subtype: 'initialize' }); await turn(c, 'What was my previous message to you, word for word?'); await c.close()
console.log('ID', id)
console.log('== big conversations, loaded only, nothing sent, forked')
const P = homedir() + '/.claude/projects/-Users-admin-k0', files = readdirSync(P).filter((f) => f.endsWith('.jsonl')).map((f) => [f.slice(0, -6), statSync(P + '/' + f).size / 1e6, statSync(P + '/' + f).mtimeMs]).filter((f) => Date.now() - f[2] > 864e5).sort((a, b) => a[1] - b[1])
for (const q of [0.5, 0.9, 1]) { const [sid, mb] = files[Math.min(files.length - 1, Math.floor(files.length * q))]
  c = new Claude({ cwd: homedir() + '/k0', args: [...base, '--resume', sid, '--fork-session'] }); const ok = await c.control({ subtype: 'initialize' }); const ms = Math.round(performance.now() - c.t0); await sleep(5000); const w = c.footprint(); await c.close()
  x = await terminal([...base, '--resume', sid, '--fork-session']); await sleep(6000); const tm = footprint(x.pid); console.log(`  ${mb.toFixed(1)} MB: window ${ms} ms ${w} MB (${ok?.subtype}) | terminal ${x.ready} ms ${tm} MB`); await stop(x) }
process.exit(0)
