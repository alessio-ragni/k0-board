import test from 'node:test'
import assert from 'node:assert/strict'
import * as m from '../app/requests-model.js'

const DAY = 86400000
test('every status has its tab', () => {
  const at = s => m.tabOf(s)
  for (const s of ['New', 'Needs info', 'In evaluation', 'Accepted', 'Blocked', 'In progress', 'In release']) assert.equal(at(s), 'open')
  assert.deepEqual(['Online', 'Answered'].map(at), ['validate', 'validate'])
  assert.deepEqual(['Validated', 'Closed'].map(at), ['done', 'done'])
})
test('a request can be closed until the work starts', () => {
  assert.ok(m.canClose('Accepted') && m.canClose('Blocked'))
  for (const s of ['In progress', 'In release', 'Online', 'Validated', 'Closed']) assert.ok(!m.canClose(s))
})
test('what waits for the client comes first, then the newest', () => {
  const r = [['New', 3], ['Needs info', 1], ['New', 5], ['Needs info', 2]].map(([status, requested_at]) => ({ status, requested_at }))
  assert.deepEqual(m.inOrder(r).map(x => x.requested_at), [2, 1, 5, 3])
})
test('filters', () => {
  const r = { key: 'T12', title: 'The map stays white', status: 'New', type: 'Bug', module: 'Maps', requester: 'Maria', links: [{ label: 'Jam', url: 'https://jam.dev/c/1' }] }
  assert.ok(m.passes(r, {}) && m.passes(r, { text: 'MAP t12' }) && m.passes(r, { text: 'jam', type: 'Bug' }))
  assert.ok(!m.passes(r, { text: 'map billing' }) && !m.passes(r, { module: 'Billing' }))
})
test('medians: 90 days, and no figure where nothing was measured', () => {
  const r = (ago, after) => ({ requested_at: 1000 * DAY - ago * DAY, times: { first_reply: after === null ? null : { at: 1, after } } })
  assert.deepEqual(m.medians([r(1, 10), r(2, 30), r(3, 20), r(91, 9999), r(4, null)], 1000 * DAY), { first_reply: 20, taken_on: null, closed: null })
  assert.equal(m.median([1, 3]), 2)
  assert.equal(m.median([0]), 0)
  assert.equal(m.duration(null), '–')
  assert.equal(m.duration(90 * 60000), '2 hours')
})
test('the history: how long each status lasted, and who', () => {
  const e = (kind, at, more) => ({ kind, at, by: 'client', who: 'Maria', status: '', ...more })
  const events = [e('status', 0, { status: 'New' }), e('edited', 1), e('status', 4, { status: 'Online', by: 'k0', who: '' }), e('validated', 9)]
  const line = m.history({ status: 'Validated', events }, 20)
  assert.deepEqual(line.map(l => [l.status || l.note, l.lasted, l.who]),
    [['New', 4, 'Maria'], ['Maria corrected it', undefined, undefined], ['Online', 5, ''], ['Validated', null, 'Maria']])
  const read = [...events, e('status', 9, { status: 'Validated' })]
  assert.equal(m.history({ status: 'Validated', events: read }, 20).length, 4, 'read by the computer, it is still one line')
  const going = m.history({ status: 'New', events: events.slice(0, 1) }, 20)
  assert.deepEqual([going[0].lasted, going[0].going], [20, true])
  assert.match(m.history({ status: 'New', events: [e('close_refused', 3, { by: 'k0' })] }, 9)[0].note, /Maria asked to close it/)
})
test('a file is named for what it is', () => {
  const n = m.fileName
  assert.deepEqual([n('a.PDF', 'application/pdf'), n('photo.jpeg', 'image/jpeg'), n('invoice.html', 'application/pdf'), n('pdf', 'application/pdf'), n('', 'image/png'), n('../x\u202egnp.exe', 'image/png'), n('a.html', 'text/html')],
    ['a.PDF', 'photo.jpeg', 'invoice.html.pdf', 'pdf.pdf', 'file.png', '..xgnp.exe.png', 'a.html.bin'])
})
test('links, as k0 finds them', () => {
  const said = 'Guarda qui: https://jam.dev/c/abc, poi (https://example.com/a_(b)) e HTTPS://Example.com/x?y=1.\nDi nuovo https://jam.dev/c/abc! http:// no'
  assert.deepEqual(m.linksIn(said), ['https://jam.dev/c/abc', 'https://example.com/a_(b)', 'HTTPS://Example.com/x?y=1'])
  assert.equal(m.pieces(said).map(p => p.text).join(''), said)
  assert.deepEqual(m.linksIn('javascript:alert(1) ftp://x.y'), [])
})
