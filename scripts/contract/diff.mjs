#!/usr/bin/env node
// The differential contract test: old k0 (Node, `~/k0/server/index.js`) and the Rust server are
// each started on a scratch home with the same fixtures, the same long sequence of API calls is
// replayed against each, and the answers and the `.k0/` files are compared.
//
//   node scripts/contract/diff.mjs                 synthetic fixtures, full write sequence
//   node scripts/contract/diff.mjs --real <k0.db>  a COPY of a real board, read routes only
//
// Safety: every server gets K0_HOME, K0_DB, K0_CONFIG and HOME under a fresh mktemp directory,
// K0_CLOUD=off, a random port ≥ 47000, and old k0 runs behind sandbox.mjs (no child processes, no
// signals, no network). Nothing here touches ~/.k0, ~/.claude or port 4319. The two servers run
// one after the other on the same paths, so a path in one answer is the same path in the other.

import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import http from 'node:http'
import { spawn, execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

const HERE = path.dirname(fileURLToPath(import.meta.url))
const ROOT = path.resolve(HERE, '..', '..')
const NODE_K0 = process.env.K0_NODE_ROOT || path.join(os.homedir(), 'k0')
const RUST_BIN =
  process.env.K0_RUST_BIN ||
  path.join(process.env.CARGO_TARGET_DIR || path.join(ROOT, 'target'), 'debug', 'k0-server')
const args = process.argv.slice(2)
const REAL = args[0] === '--real' ? args[1] : null
const VERBOSE = args.includes('-v')

if (REAL && path.resolve(REAL).startsWith(path.join(os.homedir(), '.k0'))) {
  console.error('Refusing: pass a COPY of the database, never ~/.k0/k0.db itself.')
  process.exit(2)
}

const SCRATCH = fs.mkdtempSync(path.join(os.tmpdir(), 'k0-contract-'))
const RUN = path.join(SCRATCH, 'run')
const HOME = path.join(RUN, 'home')
const K0HOME = path.join(RUN, 'k0home')
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))

// ── Servers ──────────────────────────────────────────────────────────────────

async function start(which, port) {
  const env = {
    PATH: '/usr/bin:/bin',
    HOME,
    K0_HOME: K0HOME,
    K0_DB: path.join(K0HOME, 'k0.db'),
    K0_CONFIG: path.join(K0HOME, 'config.json'),
    K0_CLOUD: 'off',
    K0_RUNNER: 'sandbox',
    K0_PORT: String(port),
    TMPDIR: os.tmpdir(),
  }
  const child =
    which === 'node'
      ? spawn(process.execPath, ['--import', path.join(HERE, 'sandbox.mjs'), path.join(NODE_K0, 'server', 'index.js')], { env, stdio: ['ignore', 'pipe', 'pipe'] })
      : spawn(RUST_BIN, [], { env, stdio: ['ignore', 'pipe', 'pipe'] })
  let log = ''
  child.stdout.on('data', (d) => (log += d))
  child.stderr.on('data', (d) => (log += d))
  for (let i = 0; i < 100; i++) {
    try {
      const r = await call({ port }, 'GET', '/api/desk')
      if (r.status === 200) return { child, port, log: () => log }
    } catch {
      /* not up yet */
    }
    await sleep(100)
  }
  child.kill()
  throw new Error(`${which} did not start:\n${log}`)
}

async function stop(s) {
  s.child.kill('SIGTERM')
  await new Promise((r) => (s.child.exitCode !== null ? r() : s.child.on('exit', r)))
}

function call(s, method, url, body, headers = {}) {
  const data = body === undefined ? null : typeof body === 'string' ? body : JSON.stringify(body)
  return new Promise((resolve, reject) => {
    const req = http.request(
      { host: '127.0.0.1', port: s.port, method, path: url, headers: { host: `127.0.0.1:${s.port}`, ...headers } },
      (res) => {
        let text = ''
        res.setEncoding('utf8')
        res.on('data', (c) => (text += c))
        res.on('end', () => {
          let json
          try {
            json = JSON.parse(text)
          } catch {
            json = text
          }
          resolve({ status: res.statusCode, body: json, type: res.headers['content-type'] })
        })
      }
    )
    req.on('error', reject)
    if (data !== null) req.write(data)
    req.end()
  })
}

// ── Fixtures ─────────────────────────────────────────────────────────────────

const REPO = (name) => path.join(HOME, name)

function fixtures() {
  fs.rmSync(RUN, { recursive: true, force: true })
  fs.mkdirSync(K0HOME, { recursive: true })
  for (const r of ['alpha', 'beta', 'gamma']) fs.mkdirSync(path.join(REPO(r), '.git'), { recursive: true })
  fs.mkdirSync(path.join(HOME, 'notes', 'docs'), { recursive: true })
  fs.writeFileSync(path.join(HOME, 'notes', 'docs', 'plan.md'), '# plan\n')
  fs.mkdirSync(path.join(HOME, 'fresh'), { recursive: true })
  fs.mkdirSync(path.join(HOME, 'tool', 'bin'), { recursive: true })
  fs.writeFileSync(path.join(HOME, 'tool', 'bin', 'x'), 'x')
  fs.mkdirSync(path.join(HOME, 'Library'), { recursive: true })
  // Phase B: files to list, read, save and serve, a dev-server command, and one past session of
  // Claude Code's in the scratch home (never the real ~/.claude).
  const put = (rel, text) => {
    const f = path.join(HOME, rel)
    fs.mkdirSync(path.dirname(f), { recursive: true })
    fs.writeFileSync(f, text)
  }
  put('alpha/README.md', '# Alpha\n\nThe first repository.\n')
  put('alpha/docs/guide.md', '---\ntitle: The guide\n---\n# Guide\n\nSee [the readme](../README.md).\n')
  put('alpha/site/index.html', '<!doctype html><title>Alpha</title><link rel="stylesheet" href="style.css"><h1>Alpha</h1>\n')
  put('alpha/site/style.css', 'h1 { color: teal }\n')
  put('alpha/notes.txt', 'first line\n')
  put('alpha/package.json', JSON.stringify({ name: 'alpha', scripts: { dev: 'vite' } }, null, 2) + '\n')
  const slug = REPO('alpha').replace(/[^a-zA-Z0-9]/g, '-')
  const at = '2026-12-01T10:00:00.000Z'
  put(`.claude/projects/${slug}/aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee.jsonl`, [
    { type: 'user', sessionId: 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee', cwd: REPO('alpha'), timestamp: at, message: { role: 'user', content: 'Make the header teal' } },
    { type: 'assistant', sessionId: 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee', cwd: REPO('alpha'), timestamp: '2026-12-01T10:01:00.000Z', message: { role: 'assistant', model: 'claude-opus-4-1', content: [{ type: 'text', text: 'Done.' }], usage: { input_tokens: 10, output_tokens: 20 } } },
  ].map((l) => JSON.stringify(l)).join('\n') + '\n')
  const day = new Date(Date.now() - 2 * 86_400_000)
  fs.utimesSync(path.join(HOME, '.claude', 'projects', slug, 'aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee.jsonl'), day, day)
  // An updated config: the update check off, so old k0 has no reason to ask npm anything.
  fs.writeFileSync(path.join(K0HOME, 'config.json'), JSON.stringify({ updateCheck: false }, null, 2) + '\n')
}

// ── The sequence ─────────────────────────────────────────────────────────────

const A = () => REPO('alpha')
const B = () => REPO('beta')
const G = () => REPO('gamma')

/** Each step: [label, method, url, body] or a function of the answers so far returning one. */
function steps() {
  const S = []
  const add = (label, fn) => S.push({ label, fn })
  const enc = encodeURIComponent
  const id = (ans, label) => ans[label]?.body?.id
  const story = (ans, label) => ans[label]?.body?.id

  add('listing of an empty repository', () => ['GET', `/api/backlog?repo=${enc(A())}`])
  add('listing refused outside a repository', () => ['GET', `/api/backlog?repo=${enc('/tmp/not-a-repo-k0')}`])
  add('listing refused with no repo', () => ['GET', '/api/backlog'])
  add('epic K1', () => ['POST', '/api/backlog/epic', { project_path: A(), title: '  Rewrite the engine ', body: 'Because.\n\n## Detail\n\nmore', lang: 'it' }])
  add('epic refused without title', () => ['POST', '/api/backlog/epic', { project_path: A(), title: '  ' }])
  add('epic refused outside a repo', () => ['POST', '/api/backlog/epic', { project_path: '/etc', title: 'x' }])
  add('epic round 1', (a) => ['POST', `/api/backlog/epic/${id(a, 'epic K1')}/round`, { n: 1, estimated_total: 3, question: 'What stays?\n## sub', answer: 'The **database**.' }])
  add('epic round without n', (a) => ['POST', `/api/backlog/epic/${id(a, 'epic K1')}/round`, { question: 'x' }])
  add('epic decision D1', (a) => ['POST', `/api/backlog/epic/${id(a, 'epic K1')}/decision`, { text: 'Keep the database as it is.' }])
  add('epic decision D2', (a) => ['POST', `/api/backlog/epic/${id(a, 'epic K1')}/decision`, { text: 'Write it in Rust.', source: 'plan' }])
  add('epic decision D3', (a) => ['POST', `/api/backlog/epic/${id(a, 'epic K1')}/decision`, { text: 'Write it in Rust, with tests.' }])
  add('epic decision empty', (a) => ['POST', `/api/backlog/epic/${id(a, 'epic K1')}/decision`, { text: '   ' }])
  add('epic D2 superseded by D3', (a) => ['PATCH', `/api/backlog/decision/${id(a, 'epic decision D2')}`, { superseded_by: id(a, 'epic decision D3') }])
  add('story K2 under the epic', () => ['POST', '/api/backlog/story', { project_path: A(), title: 'Port the database', epic_key: 'K1', description: 'One line about it', body: 'Why it matters.\n\n## Background\n\n```\n## not a heading\n```', prompt: 'Start with db.js', lang: 'it' }])
  add('task K3 of K2', () => ['POST', '/api/backlog/story', { project_path: A(), title: 'The migrations', parent_key: 'K2' }])
  add('story K4 in beta', () => ['POST', '/api/backlog/story', { project_path: B(), title: 'Cross-repository thing', color: 'blue' }])
  add('story K5 in alpha', () => ['POST', '/api/backlog/story', { project_path: A(), title: 'Fix the API!', color: 'pink', description: '' }])
  add('story with an unknown epic', () => ['POST', '/api/backlog/story', { project_path: A(), title: 'x', epic_key: 'K99' }])
  add('story with an unknown parent', () => ['POST', '/api/backlog/story', { project_path: A(), title: 'x', parent_key: 'K98' }])
  add('story refused without a repo', () => ['POST', '/api/backlog/story', { title: 'x' }])
  add('K2 decision D1', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/decision`, { text: 'Same schema, same file.' }])
  add('K2 decision D2', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/decision`, { text: 'WAL mode.' }])
  add('K2 decision D3', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/decision`, { text: 'WAL mode and foreign keys.', at: 1700000000000 }])
  add('K2 D2 superseded by D3', (a) => ['PATCH', `/api/backlog/decision/${id(a, 'K2 decision D2')}`, { superseded_by: id(a, 'K2 decision D3') }])
  add('supersede across owners refused', (a) => ['PATCH', `/api/backlog/decision/${id(a, 'K2 decision D1')}`, { superseded_by: id(a, 'epic decision D1') }])
  add('supersede by itself refused', (a) => ['PATCH', `/api/backlog/decision/${id(a, 'K2 decision D1')}`, { superseded_by: id(a, 'K2 decision D1') }])
  add('supersede unknown decision', () => ['PATCH', '/api/backlog/decision/9999', { superseded_by: 1 }])
  add('K2 round 1', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/round`, { n: 1, estimated_total: 2, question: 'Which file?', answer: '' }])
  add('K2 round 2', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/round`, { n: 2, question: 'And then?', answer: 'Then the mirror.\n\n### Notes\n\nfine' }])
  add('K2 round 1 again', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/round`, { n: 1, estimated_total: 2, question: 'Which file?', answer: 'db.js' }])
  add('K2 round "3"', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/round`, { n: '3', estimated_total: 'x', question: 'Strings?' }])
  add('K2 plan', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/plan`, { text: '## TLDR\n\nPort it.\n\n## Steps\n\n1. schema\n2. rules' }])
  add('K2 checklist', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/check`, { items: [{ text: 'Tests pass' }, { text: '  ' }, { text: 'Same file\nopens in both', state: 'pass', evidence: 'diff.mjs — line 1\nand two', by: 'user' }, { text: 'Skipped one', state: 'skip' }] }])
  add('K2 checklist refused without items', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/check`, { item: [] }])
  add('K2 check item patched', (a) => ['PATCH', `/api/backlog/check/${a['K2 checklist'].body.items[0].id}`, { state: 'fail', evidence: 'one failed' }])
  add('check item unknown', () => ['PATCH', '/api/backlog/check/9999', { state: 'pass' }])
  add('K2 verify run 1 incomplete', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/verify`, { run: 1, results: [{ label: 'D1', verdict: 'kept' }] }])
  add('K2 verify run 1', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/verify`, { run: 1, results: [{ label: 'D1', verdict: 'kept', evidence: 'db.rs:1' }, { decision_n: 3, verdict: 'Violated', evidence: 'no FK\nat all' }, { label: 'K1·D1', verdict: 'n/a' }, { decision_id: id(a, 'epic decision D3'), verdict: 'kept' }, { label: 'D9', verdict: 'kept' }, { label: 'D1', verdict: 'maybe' }] }])
  add('K2 verify run 1 again refused', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/verify`, { run: 1, results: [] }])
  add('K2 Done refused', (a) => ['PATCH', `/api/backlog/story/${story(a, 'story K2 under the epic')}`, { state: 'Done' }])
  add('K2 Done refused on the board', (a) => ['PATCH', `/api/story/${story(a, 'story K2 under the epic')}`, { completed: 1 }])
  add('K2 finish dry', () => ['POST', '/api/backlog/finish', { key: 'K2', repo: A(), dry: true }])
  add('K2 finish refused', () => ['POST', '/api/backlog/finish', { key: 'K2', repo: A() }])
  add('K2 live', (a) => ['GET', `/api/backlog/story/${story(a, 'story K2 under the epic')}/live`])
  add('K2 view', (a) => ['GET', `/api/backlog/story/${story(a, 'story K2 under the epic')}`])
  add('K2 verify run 2', (a) => ['POST', `/api/backlog/story/${story(a, 'story K2 under the epic')}/verify`, { run: 2, results: [{ label: 'D1', verdict: 'kept' }, { label: 'D3', verdict: 'kept' }, { label: 'K1·D1', verdict: 'na' }, { label: 'K1·D3', verdict: 'kept' }] }])
  add('arrow K2 waits on K4 (cross repo)', () => ['POST', '/api/backlog/dependency', { story_key: 'K2', depends_on_key: 'K4' }])
  add('arrow back refused', () => ['POST', '/api/backlog/dependency', { story_key: 'K4', depends_on_key: 'K2' }])
  add('arrow to itself refused', () => ['POST', '/api/backlog/dependency', { story_key: 'K2', depends_on_key: 'K2' }])
  add('arrow to nothing', () => ['POST', '/api/backlog/dependency', { story_key: 'K2', depends_on_key: 'K77' }])
  add('arrow K4 waits on K5', () => ['POST', '/api/backlog/dependency', { story_key: 'K4', depends_on_key: 'K5' }])
  add('arrow K5 → K2 closes a ring of three', () => ['POST', '/api/backlog/dependency', { story_key: 'K5', depends_on_key: 'K2' }])
  add('arrow by id: K3 waits on K5', (a) => ['POST', '/api/backlog/dependency', { story_id: story(a, 'task K3 of K2'), depends_on: story(a, 'story K5 in alpha') }])
  add('arrow flipped', (a) => ['POST', '/api/backlog/dependency', { story_id: story(a, 'task K3 of K2'), depends_on: story(a, 'story K5 in alpha'), flip: true }])
  add('arrow flip refused', () => ['POST', '/api/backlog/dependency', { story_key: 'K4', depends_on_key: 'K5', flip: true }])
  add('K2 linked', (a) => ['GET', `/api/backlog/story/${story(a, 'story K2 under the epic')}/linked`])
  add('next in alpha', () => ['GET', `/api/backlog/next?repo=${enc(A())}`])
  add('next in beta', () => ['GET', `/api/backlog/next?repo=${enc(B())}`])
  add('next in gamma (nothing)', () => ['GET', `/api/backlog/next?repo=${enc(G())}`])
  add('K5 starred and ordered', (a) => ['PATCH', `/api/backlog/story/${story(a, 'story K5 in alpha')}`, { starred: true, sort_hint: -1, keep_alive: true }])
  add('K3 planned', (a) => ['PATCH', `/api/backlog/story/${story(a, 'task K3 of K2')}`, { state: 'Planned', sort_hint: 2.5 }])
  add('K3 state nonsense ignored', (a) => ['PATCH', `/api/backlog/story/${story(a, 'task K3 of K2')}`, { state: 'Somewhere' }])
  add('next in alpha again', () => ['GET', `/api/backlog/next?repo=${enc(A())}`])
  add('K5 log', (a) => ['POST', `/api/backlog/story/${story(a, 'story K5 in alpha')}/log`, { text: 'Started.\n\nSecond paragraph\n  indented', session_id: 'abc' }])
  add('K5 log empty refused', (a) => ['POST', `/api/backlog/story/${story(a, 'story K5 in alpha')}/log`, { text: '' }])
  add('K5 attach', (a) => ['POST', `/api/backlog/story/${story(a, 'story K5 in alpha')}/attach`, { session_id: '0b4a3c1e-1111-4222-8333-444455556666', command: '/k0-work' }])
  add('K5 attach again (already)', (a) => ['POST', `/api/backlog/story/${story(a, 'story K5 in alpha')}/attach`, { session_id: '0b4a3c1e-1111-4222-8333-444455556666', command: 'k0-work' }])
  add('attach the same session elsewhere', (a) => ['POST', `/api/backlog/story/${story(a, 'task K3 of K2')}/attach`, { session_id: '0b4a3c1e-1111-4222-8333-444455556666', command: 'k0-plan' }])
  add('attach a bad id', (a) => ['POST', `/api/backlog/story/${story(a, 'task K3 of K2')}/attach`, { session_id: 'nope', command: 'k0-plan' }])
  add('attach a bad command', (a) => ['POST', `/api/backlog/story/${story(a, 'task K3 of K2')}/attach`, { session_id: '0b4a3c1e-1111-4222-8333-444455556667', command: 'rm -rf' }])
  add('start refuses a bad command', (a) => ['POST', `/api/backlog/story/${story(a, 'task K3 of K2')}/start`, { command: 'k0-nothing' }])
  add('K5 finish when idle', (a) => ['POST', `/api/backlog/story/${story(a, 'story K5 in alpha')}/finish`, { when: 'idle', by: '/k0-done' }])
  add('K5 view', (a) => ['GET', `/api/backlog/story/${story(a, 'story K5 in alpha')}`])
  add('K4 finish by key', () => ['POST', '/api/backlog/finish', { key: 'K4', repo: B(), by: 'the harness' }])
  add('K4 finish again', () => ['POST', '/api/backlog/finish', { key: 'K4', repo: B() }])
  add('finish an unknown key', () => ['POST', '/api/backlog/finish', { key: 'K404', repo: B() }])
  add('finish with nothing', () => ['POST', '/api/backlog/finish', {}])
  add('finish by a pid', () => ['POST', '/api/backlog/finish', { pid: 1 }])
  add('K4 reopened on the board', (a) => ['PATCH', `/api/story/${story(a, 'story K4 in beta')}`, { completed: false }])
  add('epic view', (a) => ['GET', `/api/backlog/epic/${id(a, 'epic K1')}`])
  add('epic live', (a) => ['GET', `/api/backlog/epic/${id(a, 'epic K1')}/live`])
  add('epic unknown', () => ['GET', '/api/backlog/epic/999'])
  add('epic renamed, state word ignored', (a) => ['PATCH', `/api/backlog/epic/${id(a, 'epic K1')}`, { title: 'Rewrite the whole engine', state: 'Working', sort_hint: 3 }])
  add('epic start refuses a bad command', (a) => ['POST', `/api/backlog/epic/${id(a, 'epic K1')}/start`, { command: 'nope' }])
  add('K2 renamed', (a) => ['PATCH', `/api/backlog/story/${story(a, 'story K2 under the epic')}`, { title: 'Port the database, all of it', parent_key: '' }])
  add('K3 out of the epic', (a) => ['PATCH', `/api/backlog/story/${story(a, 'task K3 of K2')}`, { epic_key: null }])
  add('K3 epic unknown', (a) => ['PATCH', `/api/backlog/story/${story(a, 'task K3 of K2')}`, { epic_key: 'K42' }])
  add('K5 moved to beta', (a) => ['PATCH', `/api/backlog/story/${story(a, 'story K5 in alpha')}`, { project_path: B() }])
  add('K2 its own parent refused quietly', (a) => ['PATCH', `/api/backlog/story/${story(a, 'story K2 under the epic')}`, { parent_story_id: story(a, 'story K2 under the epic') }])
  add('import sessions', () => ['POST', '/api/sessions/import', { items: [
    { session_id: '11111111-2222-4333-8444-555555555555', project_path: A(), title: 'fix now 2h', description: ' imported ', started_at: 1700000000000, ended_at: 1700000600000 },
    { session_id: '11111111-2222-4333-8444-555555555555', project_path: A(), title: 'twice' },
    { session_id: '', project_path: A(), title: 'x' },
    { session_id: '0b4a3c1e-1111-4222-8333-444455556666', project_path: A(), title: 'already' },
  ] }])
  add('dashboard story', () => ['POST', '/api/story', { title: ' From the plus ', project_path: A(), prompt: 'go' }])
  add('dashboard story refused', () => ['POST', '/api/story', { title: 'x' }])
  add('dashboard story renamed', (a) => ['PATCH', `/api/story/${id(a, 'dashboard story')}`, { title: 'From the plus button', color: 'green', auto_send: true }])
  add('dashboard story done', (a) => ['PATCH', `/api/story/${id(a, 'dashboard story')}`, { completed: true }])
  add('dashboard story reopened', (a) => ['PATCH', `/api/story/${id(a, 'dashboard story')}`, { completed: false }])
  add('dashboard Done with downstream', (a) => ['PATCH', `/api/story/${story(a, 'story K2 under the epic')}`, { completed: true, downstream: true }])
  add('card alias', (a) => ['PATCH', `/api/card/${id(a, 'dashboard story')}`, { starred: 1 }])
  add('story unknown', () => ['PATCH', '/api/story/99999', { title: 'x' }])
  add('listing of alpha', () => ['GET', `/api/backlog?repo=${enc(A())}`])
  add('listing of alpha, epic K1', () => ['GET', `/api/backlog?repo=${enc(A())}&epic=K1`])
  add('listing of alpha, epic K99', () => ['GET', `/api/backlog?repo=${enc(A())}&epic=K99`])
  add('listing of beta', () => ['GET', `/api/backlog?repo=${enc(B())}`])
  add('board', () => ['GET', '/api/board'])
  add('board again, same stamp', (a) => ['GET', `/api/board?since=${a.board.body.stamp}`])
  add('status', () => ['GET', '/api/status'])
  add('projects', () => ['GET', '/api/projects'])
  add('desk', () => ['GET', '/api/desk'])
  add('desk report', () => ['POST', '/api/desk/report', { windows: [{ session: 'feedface-0000-4000-8000-000000000001', state: 'awake', name: 'K9' }, { name: 'no session' }] }])
  add('desk next, nothing', () => ['GET', '/api/desk/next?wait=50'])
  add('desk answer unknown', () => ['POST', '/api/desk/answer', { id: 77, ok: true }])
  add('desk unknown', () => ['GET', '/api/desk/whatever'])
  // ── Phase B: the routes that reach the machine, with both programs kept inside it ──
  const K4 = (a) => story(a, 'story K4 in beta')
  const raw = (r) => enc(r)
  add('B sessions candidates', () => ['GET', '/api/sessions/candidates?days=30&per_repo=5'])
  add('B files of alpha', () => ['GET', `/api/files?repo=${enc(A())}`])
  add('B files changed for K4', (a) => ['GET', `/api/files?repo=${enc(A())}&story=${K4(a)}&only=changed`])
  add('B files search', () => ['GET', `/api/files?repo=${enc(A())}&q=guide`])
  add('B files of no repo', () => ['GET', `/api/files?repo=${enc('/etc')}`])
  add('B files exist', () => ['POST', '/api/files/exist', { repo: A(), paths: ['README.md', 'docs/guide.md', 'nope.md', '../etc/passwd'] }])
  add('B file read', () => ['GET', `/api/file?repo=${enc(A())}&path=docs/guide.md`])
  add('B file outside', () => ['GET', `/api/file?repo=${enc(A())}&path=../../etc/passwd`])
  add('B file missing', () => ['GET', `/api/file?repo=${enc(A())}&path=nope.md`])
  add('B file raw', () => ['GET', `/api/file/raw?repo=${enc(A())}&path=site/style.css`])
  add('B file save', () => ['POST', '/api/file/save', { repo: A(), path: 'notes.txt', text: 'first line\nsecond line\n' }])
  add('B file save refused', () => ['POST', '/api/file/save', { repo: A(), path: 'site/index.html', text: 'x' }])
  add('B file read after save', () => ['GET', `/api/file?repo=${enc(A())}&path=notes.txt`])
  add('B file reveal', () => ['POST', '/api/file/reveal', { repo: A(), path: 'README.md' }])
  add('B site page', () => ['GET', `/api/site/${raw(A())}/site/index.html`])
  add('B site outside', () => ['GET', `/api/site/${raw(A())}/../../etc/passwd`])
  add('B site missing', () => ['GET', `/api/site/${raw(A())}/site/nope.html`])
  add('B changelog week', () => ['GET', '/api/changelog?period=week'])
  add('B changelog write state', () => ['GET', '/api/changelog/write?period=week'])
  add('B usage', () => ['GET', '/api/usage?from=1700000000000&to=1700600000000'])
  add('B usage, too long a span', () => ['GET', '/api/usage?from=1&to=1700600000000'])
  add('B cloud', () => ['GET', '/api/cloud'])
  add('B cloud login with the cloud off', () => ['POST', '/api/cloud/login', { provider: 'github' }])
  add('B cloud unknown', () => ['GET', '/api/cloud/nothing'])
  add('B auth callback, refused', () => ['GET', '/auth/callback?error=access_denied&error_description=You%20said%20no%20%3Cb%3E'])
  add('B auth callback, nothing', () => ['GET', '/auth/callback'])
  add('B dictate', () => ['GET', '/api/dictate'])
  add('B dictate history', () => ['GET', '/api/dictate/history'])
  add('B mode nerd', () => ['POST', '/api/mode', { mode: 'nerd' }])
  add('B mode invented', () => ['POST', '/api/mode', { mode: 'turbo' }])
  add('B mode sleep', () => ['POST', '/api/mode', { mode: 'sleep' }])
  add('B server, unknown repository', () => ['POST', '/api/server', { path: '/etc', action: 'start' }])
  add('B server, unknown action', () => ['POST', '/api/server', { path: A(), action: 'dance' }])
  add('B server start', () => ['POST', '/api/server', { path: A(), action: 'start' }])
  add('B server stop', () => ['POST', '/api/server', { path: A(), action: 'stop' }])
  add('B windows relayout', () => ['POST', '/api/windows/relayout', {}])
  add('B knife without a repository', () => ['POST', '/api/projects/close-terminals', {}])
  add('B knife on beta', () => ['POST', '/api/projects/close-terminals', { project_path: B() }])
  add('B K4 focus', (a) => ['POST', `/api/story/${K4(a)}/focus`, {}])
  add('B K4 close', (a) => ['POST', `/api/story/${K4(a)}/close`, {}])
  add('B story focus unknown', () => ['POST', '/api/story/99999/focus', {}])
  add('B K4 start, bad permission mode', (a) => ['POST', `/api/story/${K4(a)}/start`, { permission_mode: 'yolo' }])
  add('B K4 start', (a) => ['POST', `/api/story/${K4(a)}/start`, {}])
  add('B K4 resume', (a) => ['POST', `/api/story/${K4(a)}/resume`, {}])
  add('B K4 started from the backlog', (a) => ['POST', `/api/backlog/story/${K4(a)}/start`, { command: '/k0-plan' }])
  add('B epic started', () => ['POST', '/api/backlog/epic/start', { project_path: A() }])
  add('B epic started without a repository', () => ['POST', '/api/backlog/epic/start', {}])
  add('B changelog written', () => ['POST', '/api/changelog/write?period=week'])
  add('B whatsnew', () => ['GET', '/api/whatsnew'])
  add('B cloud move', () => ['GET', '/api/cloud/move'])
  add('B dictate hello', () => ['POST', '/api/dictate/hello', { app: 'harness' }])
  add('B worktree without a session', () => ['POST', '/api/backlog/worktree', { action: 'state' }])
  add('B worktree unknown session', () => ['POST', '/api/backlog/worktree', { session_id: '99999999-9999-4999-8999-999999999999', action: 'state' }])
  add('B whatsnew seen', () => ['POST', '/api/whatsnew/seen', {}])
  add('delete K2 and its task', (a) => ['DELETE', `/api/backlog/story/${story(a, 'story K2 under the epic')}`])
  add('delete the dashboard story', (a) => ['DELETE', `/api/story/${id(a, 'dashboard story')}`])
  add('delete the epic', (a) => ['DELETE', `/api/backlog/epic/${id(a, 'epic K1')}`])
  add('listing of alpha after deletes', () => ['GET', `/api/backlog?repo=${enc(A())}`])
  add('unknown backlog route', () => ['GET', '/api/backlog/nothing'])
  add('unknown api route', () => ['GET', '/api/nothing'])
  add('invalid JSON', () => ['POST', '/api/backlog/story', '{"title": '])
  add('wrong Host', () => ['GET', '/api/status', undefined, { host: 'evil.example:80' }])
  add('foreign Origin', () => ['GET', '/api/status', undefined, { origin: 'http://evil.example' }])
  add('off: listing', () => ['OFF', '/api/backlog?repo=x'])
  add('off: next', () => ['GET', `/api/backlog/next?repo=${enc(A())}`])
  add('on again', () => ['ON', '/api/backlog'])
  add('restore gamma from a copy of alpha', () => ['RESTORE', `/api/backlog?repo=${enc(G())}`])
  add('gamma restored listing', () => ['GET', `/api/backlog?repo=${enc(G())}`])
  return S
}

// ── Normalising ──────────────────────────────────────────────────────────────

const TS_KEYS = /(_at|_since|^at|^now|^updatedAt|^last_used|^touched)$/
const ISO = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z/g
const UUIDISH = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/

function norm(v, key = '') {
  if (Array.isArray(v)) return v.map((x) => norm(x))
  if (v && typeof v === 'object') {
    const out = {}
    // A story's type and module, and the lists the board offers them from, are the app's alone
    // (K1273, docs/contract.md §10): old k0 has none of them.
    const story = 'title' in v && 'state' in v
    for (const [k, x] of Object.entries(v)) {
      // So are a client's tickets (K1274).
      if (k === 'tickets') continue
      // And a story's UAT (K1764).
      if (k === 'uat') continue
      if (k === 'types' || k === 'modules' || (story && (k === 'type' || k === 'module'))) continue
      out[k] = norm(x, k)
    }
    return out
  }
  if (typeof v === 'number' && TS_KEYS.test(key) && v > 1.6e12) return '<ms>'
  // A file's modification time (the fixtures are written afresh for each program) and a pid.
  if (typeof v === 'number' && (key === 'm' || key === 'mtime') && v > 1.6e12) return '<ms>'
  if (typeof v === 'number' && key === 'pid' && v > 0) return '<pid>'
  // A session started by each program has an id of its own.
  if (typeof v === 'string' && (key === 'session_id' || key === 'sessionId') && UUIDISH.test(v)) return '<session>'
  if (typeof v === 'string' && key === 'uid' && UUIDISH.test(v)) return '<uid>'
  if (typeof v === 'string') return v.replace(ISO, '<iso>')
  return v
}

/** What of the board is not the engine's to answer in phase A: the machine, git, versions. */
/**
 * Answers that differ on purpose, with what is set aside before comparing (docs/contract.md §10):
 * What's New lists the entries of the CHANGELOG.md the running program shipped with — old k0's own,
 * and none yet for the app.
 */
const EXPECTED = {
  'B whatsnew': (b) => (b && typeof b === 'object' ? { ...b, entries: '<the changelog each program ships with>' } : b),
}

/** `/api/status` says which engine answers (`engine: "rust"`); old k0 has no such field. */
function statusPart(b) {
  if (!b || typeof b !== 'object' || Array.isArray(b)) return b
  const { engine, ...rest } = b
  return rest
}

function boardPart(b) {
  if (!b || typeof b !== 'object') return b
  const { stamp, loads, machine, k0, mode, lid, reason, now, platform, update, ...rest } = b
  return rest
}

// ── Running one server through the sequence ──────────────────────────────────

async function replay(which) {
  fixtures()
  const port = 47000 + Math.floor(Math.random() * 15000)
  let s = await start(which, port)
  const answers = {}
  const out = []
  for (const step of steps()) {
    let [method, url, body, headers] = step.fn(answers)
    if (method === 'OFF' || method === 'ON') {
      const file = path.join(K0HOME, 'config.json')
      const cfg = JSON.parse(fs.readFileSync(file, 'utf8'))
      cfg.backlog = method === 'ON'
      await sleep(20)
      fs.writeFileSync(file, JSON.stringify(cfg, null, 2) + '\n')
      const later = new Date(Date.now() + (method === 'ON' ? 4000 : 2000))
      fs.utimesSync(file, later, later)
      method = 'GET'
    }
    if (method === 'RESTORE') {
      fs.cpSync(path.join(A(), '.k0'), path.join(G(), '.k0'), { recursive: true })
      method = 'GET'
    }
    const r = await call(s, method, url, body, headers)
    answers[step.label] = r
    let shown = r.body
    if (url.startsWith('/api/board')) shown = boardPart(shown)
    if (url.startsWith('/api/status')) shown = statusPart(shown)
    out.push({ label: step.label, type: r.type, method, url: url.replaceAll(encodeURIComponent(HOME), '<home>'), status: r.status, body: norm(shown) })
    if (VERBOSE) console.log(which, r.status, step.label)
    await sleep(5)
  }
  // The loop's own round after the last write.
  // Any request that is not a read wakes the loop: the final answers come after its round.
  await call(s, 'POST', '/api/desk/answer', {})
  await sleep(500)
  const FINAL = [
    ['listing of alpha', `/api/backlog?repo=${encodeURIComponent(A())}`],
    ['listing of beta', `/api/backlog?repo=${encodeURIComponent(B())}`],
    ['listing of gamma', `/api/backlog?repo=${encodeURIComponent(G())}`],
    ['next in beta', `/api/backlog/next?repo=${encodeURIComponent(B())}`],
    ['status', '/api/status'],
  ]
  const final = {}
  for (const [label, url] of FINAL) final[label] = norm(statusPart((await call(s, 'GET', url)).body))
  await stop(s)
  const files = snapshot()
  const schema = sql(path.join(K0HOME, 'k0.db'), "SELECT type, name, tbl_name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' AND tbl_name NOT LIKE 'ticket%' ORDER BY type, name")
  // Old k0 opens what the Rust engine wrote, and has to read it back the same way.
  let crossed = null
  if (which === 'rust') {
    const other = await start('node', 47000 + Math.floor(Math.random() * 15000))
    crossed = {}
    for (const [label, url] of FINAL) crossed[label] = norm((await call(other, 'GET', url)).body)
    await stop(other)
  }
  return { out, files, log: s.log(), schema, crossed, final }
}

function snapshot() {
  const files = {}
  for (const repo of ['alpha', 'beta', 'gamma']) {
    const dir = path.join(REPO(repo), '.k0')
    if (!fs.existsSync(dir)) continue
    for (const f of fs.readdirSync(dir, { recursive: true })) {
      const p = path.join(dir, f)
      if (fs.statSync(p).isFile()) files[`${repo}/.k0/${f}`] = fs.readFileSync(p, 'utf8')
    }
  }
  return files
}

/**
 * The one difference written on purpose (docs/contract.md §10): old k0 prints a story's description
 * under its title AND keeps the previous file's copy of it as a hand-written paragraph, so every
 * rewrite adds one more copy. The Rust engine writes it once. This takes old k0's extra copies out
 * — the paragraphs right under the title that repeat the first one — and says whether it had to.
 */
function descriptionOnce(name, text) {
  if (text === undefined || !name.includes('/stories/')) return { text, fixed: false }
  const lines = text.split('\n')
  const h1 = lines.findIndex((l) => /^# /.test(l))
  const end = lines.findIndex((l, i) => i > h1 && /^## /.test(l))
  if (h1 < 0 || end < 0) return { text, fixed: false }
  const lead = lines.slice(h1 + 1, end).join('\n').trim()
  const paras = lead.split(/\n\s*\n/).filter((p) => p.trim())
  if (paras.length < 2) return { text, fixed: false }
  let n = 1
  while (n < paras.length && paras[n] === paras[0]) n++
  if (n === 1) return { text, fixed: false }
  const kept = [paras[0], ...paras.slice(n)].join('\n\n')
  const out = [...lines.slice(0, h1 + 1), '', kept, '', ...lines.slice(end)].join('\n')
  return { text: out, fixed: true }
}

function compare(a, b, label) {
  const x = JSON.stringify(a)
  const y = JSON.stringify(b)
  if (x === y) return true
  console.log(`\n✗ ${label}`)
  console.log('  node:', x.length > 1500 ? x.slice(0, 1500) + '…' : x)
  console.log('  rust:', y.length > 1500 ? y.slice(0, 1500) + '…' : y)
  return false
}

async function synthetic() {
  const node = await replay('node')
  const rust = await replay('rust')
  if (process.env.K0_DUMP) {
    fs.writeFileSync(process.env.K0_DUMP + '.node.json', JSON.stringify(node.out, null, 1))
    fs.writeFileSync(process.env.K0_DUMP + '.rust.json', JSON.stringify(rust.out, null, 1))
  }
  let same = 0
  let differ = 0
  let expected = 0
  for (let i = 0; i < node.out.length; i++) {
    const a = node.out[i]
    const b = rust.out[i]
    const aside = EXPECTED[a.label] || ((x) => x)
    if (EXPECTED[a.label] && JSON.stringify(a.body) !== JSON.stringify(b.body)) expected++
    if (compare({ status: a.status, type: a.type, body: aside(a.body) }, { status: b.status, type: b.type, body: aside(b.body) }, `${a.label} (${a.method} ${a.url})`)) same++
    else differ++
  }
  const names = [...new Set([...Object.keys(node.files), ...Object.keys(rust.files)])].sort()
  let raw = 0
  let normal = 0
  let fileDiffer = 0
  let repeated = 0
  for (const n of names) {
    const once = descriptionOnce(n, node.files[n])
    if (once.fixed) repeated++
    const a = once.text
    const b = rust.files[n]
    if (a === b) raw++
    if (a !== undefined && b !== undefined && a.replace(ISO, '<iso>') === b.replace(ISO, '<iso>')) normal++
    else {
      fileDiffer++
      console.log(`\n✗ file ${n}`)
      console.log('--- node\n' + (a ?? '(missing)') + '\n--- rust\n' + (b ?? '(missing)'))
    }
  }
  const schemaSame = compare(node.schema, rust.schema, 'sqlite_master of a database each program created')
  let crossSame = 0
  for (const [label, body] of Object.entries(rust.crossed)) {
    const mine = rust.final[label]
    if (compare(mine, body, `old k0 reading the Rust database: ${label}`)) crossSame++
  }
  const blocked = (node.log.match(/\[sandbox\] blocked [^\n]*/g) || []).reduce((m, l) => ((m[l] = (m[l] || 0) + 1), m), {})
  console.log(`\nAPI calls: ${node.out.length}, identical ${same}, different ${differ}`)
  console.log(`  of which ${expected} identical only once the expected difference is set aside (${Object.keys(EXPECTED).join(', ')})`)
  console.log(`.k0 files: ${names.length}, byte-identical ${raw}, identical once timestamps are set aside ${normal}, different ${fileDiffer}`)
  console.log(`  of which ${repeated} differ only by old k0's repeated description (expected: Rust writes it once, contract §10)`)
  console.log(`schema: ${schemaSame ? 'identical' : 'DIFFERENT'}; old k0 reading the Rust-written database: ${crossSame}/${Object.keys(rust.crossed).length} answers identical`)
  console.log('old k0 asked the sandbox for:', JSON.stringify(blocked))
  return differ === 0 && fileDiffer === 0 && schemaSame && crossSame === Object.keys(rust.crossed).length
}

// ── A copy of a real board ───────────────────────────────────────────────────

function sql(db, query) {
  return execFileSync('/usr/bin/sqlite3', [db, query], { encoding: 'utf8' })
}

async function real(source) {
  const base = path.join(SCRATCH, 'real.db')
  fs.copyFileSync(source, base)
  // Every repository becomes a folder of the scratch home, before any server opens the file.
  const paths = sql(base, "SELECT project_path FROM story UNION SELECT project_path FROM epic UNION SELECT work_path FROM session WHERE work_path IS NOT NULL")
    .split('\n').filter(Boolean)
  const map = new Map()
  const used = new Set()
  for (const p of paths) {
    let name = path.basename(p) || 'root'
    while (used.has(name)) name += '_'
    used.add(name)
    map.set(p, path.join(HOME, name))
  }
  const q = (s) => `'${String(s).replaceAll("'", "''")}'`
  const updates = ['BEGIN']
  for (const [from, to] of map) {
    updates.push(`UPDATE story SET project_path = ${q(to)} WHERE project_path = ${q(from)}`)
    updates.push(`UPDATE epic SET project_path = ${q(to)} WHERE project_path = ${q(from)}`)
    updates.push(`UPDATE session SET work_path = ${q(to)} WHERE work_path = ${q(from)}`)
  }
  // Nothing that could reach a real window, process or server.
  updates.push('UPDATE session SET terminal_window_id = NULL, pid = NULL, proc_start = NULL')
  updates.push('DELETE FROM dev_server')
  updates.push("INSERT OR REPLACE INTO pref (key, value) VALUES ('mode', 'sleep')")
  updates.push('UPDATE sync_flag SET recording = 0')
  updates.push('COMMIT')
  sql(base, updates.join(';\n'))
  const left = sql(base, "SELECT COUNT(*) FROM story WHERE project_path NOT LIKE " + q(HOME + '/%')).trim()
  if (left !== '0') throw new Error(`${left} stories still point outside the scratch home`)

  const results = {}
  for (const which of ['node', 'rust']) {
    fs.rmSync(RUN, { recursive: true, force: true })
    fs.mkdirSync(K0HOME, { recursive: true })
    for (const to of map.values()) fs.mkdirSync(to, { recursive: true }) // no .git: nothing is written into them
    fs.writeFileSync(path.join(K0HOME, 'config.json'), JSON.stringify({ updateCheck: false }, null, 2) + '\n')
    fs.copyFileSync(base, path.join(K0HOME, 'k0.db'))
    const s = await start(which, 47000 + Math.floor(Math.random() * 15000))
    await sleep(500)
    const out = {}
    const get = async (label, url) => {
      const r = await call(s, 'GET', url)
      let body = norm(url.startsWith('/api/board') ? boardPart(r.body) : url.startsWith('/api/status') ? statusPart(r.body) : r.body)
      // `last_used` is when the loop last touched a repository's stories — set by each server's
      // first round, a few milliseconds apart — so the order among the freshest is not compared.
      const byPath = (list) => [...list].sort((x, y) => (x.path < y.path ? -1 : 1))
      if (label === 'projects') body = byPath(body)
      if (label === 'board') body = { ...body, projects: byPath(body.projects) }
      out[label] = { status: r.status, body }
    }
    await get('board', '/api/board')
    await get('status', '/api/status')
    await get('projects', '/api/projects')
    // Phase B reads over the same copy: what the sessions cost (the usage tables travel with the
    // database), the past sessions (none: the scratch home has no ~/.claude), the cloud switched off,
    // dictation, and the recap of the month (no git can run in either sandbox).
    await get('usage', `/api/usage?from=${Date.UTC(2026, 0, 1)}&to=${Date.UTC(2026, 11, 1)}`)
    await get('sessions candidates', '/api/sessions/candidates')
    await get('cloud', '/api/cloud')
    await get('dictate', '/api/dictate')
    await get('changelog month', '/api/changelog?period=month')
    const repos = [...new Set(map.values())].sort()
    for (const r of repos) {
      await get(`backlog ${path.basename(r)}`, `/api/backlog?repo=${encodeURIComponent(r)}`)
      await get(`next ${path.basename(r)}`, `/api/backlog/next?repo=${encodeURIComponent(r)}`)
    }
    const ids = sql(base, 'SELECT id FROM story ORDER BY id').split('\n').filter(Boolean)
    for (const i of ids) {
      await get(`story ${i}`, `/api/backlog/story/${i}`)
      await get(`live ${i}`, `/api/backlog/story/${i}/live`)
      await get(`linked ${i}`, `/api/backlog/story/${i}/linked`)
    }
    for (const i of sql(base, 'SELECT id FROM epic ORDER BY id').split('\n').filter(Boolean)) {
      await get(`epic ${i}`, `/api/backlog/epic/${i}`)
      await get(`epic live ${i}`, `/api/backlog/epic/${i}/live`)
    }
    await stop(s)
    results[which] = out
  }
  let same = 0
  let differ = 0
  for (const k of Object.keys(results.node)) {
    if (compare(results.node[k], results.rust[k], k)) same++
    else differ++
  }
  console.log(`\nReal board copy: ${Object.keys(results.node).length} read calls, identical ${same}, different ${differ}`)
  return differ === 0
}

try {
  const ok = REAL ? await real(REAL) : await synthetic()
  console.log(ok ? '\nGREEN' : '\nRED')
  process.exitCode = ok ? 0 : 1
} finally {
  if (!process.env.K0_KEEP) fs.rmSync(SCRATCH, { recursive: true, force: true })
  else console.log('scratch kept in', SCRATCH)
}
