// Writes the names and licences of the software k0 is made with, for the app to carry.
//
//   node scripts/licenses.mjs <target triple> <file>
//
// Every crate that ends up in k0-desk on that computer, from `cargo metadata`, with the licence
// files its package has. A text many share is written once, under all their names. A crate that
// ships no text is listed with its licence's name and its address. One with no licence at all, or
// under one that does not allow a closed app, stops it.
import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const [triple, out] = process.argv.slice(2)
if (!triple || !out) {
  console.error('usage: node scripts/licenses.mjs <target triple> <file>')
  process.exit(2)
}

const meta = JSON.parse(execFileSync('cargo', ['metadata', '--locked', '--format-version', '1', '--filter-platform', triple], { maxBuffer: 1 << 28 }))
const packages = new Map(meta.packages.map((p) => [p.id, p]))
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]))

// From the app down, through what is linked in: neither tests nor build scripts.
const seen = new Set()
const queue = [meta.packages.find((p) => p.name === 'k0-desk' && p.source === null).id]
while (queue.length) {
  const id = queue.pop()
  if (seen.has(id)) continue
  seen.add(id)
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) queue.push(d.pkg)
}

// "MIT OR GPL-2.0" leaves a choice; "GPL-2.0" alone, or with AND, does not.
const closed = (licence) => !licence.split(/\s+OR\s+|\//).every((l) => /\b(A?GPL|LGPL|SSPL|BUSL)\b/.test(l))
const ours = new Set(meta.workspace_members)
const others = [...seen].filter((id) => !ours.has(id)).map((id) => packages.get(id))
const wrong = others.filter((p) => (!p.license && !p.license_file) || (p.license && !closed(p.license)))
if (wrong.length) {
  console.error(`licences: not for a closed app: ${wrong.map((p) => `${p.name} ${p.version} (${p.license ?? 'none'})`).join(', ')}`)
  process.exit(1)
}

const name = (p) => `${p.name} ${p.version}`
others.sort((a, b) => name(a).localeCompare(name(b), 'en'))
const texts = new Map()
for (const p of others) {
  const dir = dirname(p.manifest_path)
  const files = readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(f.name))
    .map((f) => join(dir, f.name))
  for (const f of files) {
    const text = readFileSync(f, 'utf8').replace(/\r\n/g, '\n').trim()
    if (!text) continue
    if (!texts.has(text)) texts.set(text, new Set())
    texts.get(text).add(name(p))
  }
}

const line = '='.repeat(80)
const list = others.map((p) => `${name(p)} — ${p.license ?? 'see its text below'}${p.repository ? ` — ${p.repository}` : ''}`)
const bodies = [...texts].map(([text, who]) => `${line}\n${[...who].join(', ')}\n${line}\n\n${text}\n`)
writeFileSync(out, `k0 is made with the software below. Each part is under its own licence, and its source is at the
address beside its name.

${list.join('\n')}

${bodies.join('\n')}`)
console.log(`licences: ${others.length} parts, ${texts.size} texts, in ${out}`)
