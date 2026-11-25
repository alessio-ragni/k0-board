import { check, section } from './harness.mjs'
import { storySentence, startMessage, resumeMessage } from '../server/opening.js'

const story = (over = {}) => ({ key_num: 42, title: 'CSV-Totals', body: '', prompt: '', lang: 'it', ...over })
const times = (text, part) => text.split(part).length - 1

section('The sentence a story goes by')
check('its TLDR line', storySentence(story({ body: 'TLDR: Totals add up.\n\nBecause.', prompt: 'Other' })), 'Totals add up.')
check('however it is spelled', storySentence(story({ body: '\n tl;dr : Totals.' })), 'Totals.')
check('an empty TLDR falls through', storySentence(story({ body: 'TLDR:', prompt: 'Do it' })), 'Do it')
check('a body without one is not a TLDR', storySentence(story({ body: 'Some why', prompt: 'Do it\nnow' })), 'Do it')
check('a command is not a sentence', storySentence(story({ prompt: '/k0-plan K42' })), 'CSV-Totals')
check('nothing but a title', storySentence(story()), 'CSV-Totals')

section('What a new session is opened with')
{
  const s = story({ body: 'TLDR: Totals add up.', prompt: 'Totals add up.\n\nBegin with /k0-plan.' })
  const said = startMessage(s)
  check('opens with the key and the sentence', said.split('\n')[0], 'TLDR K42: Totals add up.')
  check('says the sentence once', times(said, 'Totals add up.'), 1)
  check('keeps the rest of the prompt, last', said.endsWith('Begin with /k0-plan.'), true)
  check('asks for who, in the story\'s language', /who asked for it/.test(said) && said.includes('(it)'), true)
  const why = startMessage(story({ body: 'TLDR: X\n\nBecause. Valerio asked.' }), '/k0-plan K42')
  check('the rest of the body goes in, for the why and the who', why.includes('From the story:\nBecause. Valerio asked.'), true)
  check('and not the TLDR line again', times(why, 'X'), 1)
  check('a long one is cut', startMessage(story({ body: 'y'.repeat(5000) })).length < 2500, true)
  check('a prompt of its own is kept whole', startMessage(story({ prompt: 'One\nTwo', body: 'TLDR: X' })).endsWith('One\nTwo'), true)

  const planned = startMessage(s, '/k0-plan K42')
  check('a command stays first, alone on its line', planned.split('\n')[0], '/k0-plan K42')
  check('with the sentence under it', planned.split('\n')[2], 'TLDR K42: Totals add up.')
  check('and not the story\'s prompt', planned.includes('Begin with'), false)
  check('a command with more under it keeps it', startMessage(story(), '/x\nmore').endsWith('more'), true)
  check('a story with only a title still says it', startMessage(story()).startsWith('TLDR K42: CSV-Totals'), true)
  check('a provisional key is left out', startMessage(story({ key_num: -3 })).startsWith('TLDR: '), true)
  check('no language recorded', startMessage(story({ lang: '' })).includes('in my language'), true)
}

section('What a reopened session is told')
{
  const s = story({ body: 'TLDR: Totals add up.', prompt: 'Build it all' })
  check('the sentence', resumeMessage(s).startsWith('TLDR K42: Totals add up.'), true)
  check('to stop there', resumeMessage(s).includes('stop and wait'), true)
  check('never the old prompt', resumeMessage(s).includes('Build it all'), false)
}
