// Writes core/data/emoji.txt: every emoji there is, what it's called, and what it has to do with.
//
//     npm pack emojibase-data && tar -xzf emojibase-data-*.tgz
//     node design/emoji/make.mjs package
//
// The data is from https://emojibase.dev (MIT, see core/data/LICENSE-Emojibase.txt). A line is the emoji, its group, the version of
// Unicode's emoji it came with, whether it comes in skin tones ("t"), its names (as other chat apps know them), and behind
// a "|" more words to find it by.

import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

const from = process.argv[2]
if (!from) throw new Error('node design/emoji/make.mjs FOLDER_OF_EMOJIBASE_DATA')
const read = (name) => JSON.parse(readFileSync(join(from, 'en', name), 'utf8'))
// GitHub's, Slack's, and those of many others. The newest ones only have a name in the last.
const codes = ['github', 'iamcal', 'joypixels'].map((name) => read(`shortcodes/${name}.json`))
const newest = read('shortcodes/emojibase.json')

// Only parts of others: letters for flags, skin tones, hair.
const parts = 2
const tones = ['🏻', '🏼', '🏽', '🏾', '🏿']
const clean = (name) => name === '-1' ? name : name.toLowerCase().replaceAll('-', '_')
const split = (label) => label.toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').split(/[^\p{L}\p{N}]+/u).filter(Boolean)
// Nobody has to find them by these.
const crude = /^(ass|asshole|balls|bitch|boob|boobs|booty|butt|cock|cum|dick|fuck|fucked|fucking|fml|horny|penis|piss|sex|sexy|shit|stfu|tits|wtf|af|litaf)$/

const all = read('data.json').filter((one) => one.group !== undefined && one.group !== parts).sort((a, b) => a.order - b.order)
/** What can have a skin tone, by itself or in others. */
const persons = new Set(all.filter((one) => one.skins).map((one) => [...one.emoji.replace('\uFE0F', '')]).filter((letters) => letters.length === 1).flat())
/** The same with one: after everything in it that can have it, in place of the mark for a picture. Hands between two people
 *  don't. `with_tone` in core/src/emoji.rs does the same. */
const toned = (emoji, tone) => [...emoji].reduce((done, letter) => {
  if (persons.has(letter) && (letter !== '🤝' || emoji === '🤝')) return done + letter + tone
  return letter === '\uFE0F' && done.endsWith(tone) ? done : done + letter
}, '')

const lines = all.map((one) => {
  // One letter is too little to go by.
  const called = (known) => known.flatMap((names) => names[one.hexcode] ?? []).filter((name) => name.length > 1).map(clean)
  const names = new Set([...[called(codes), called([newest])].find((names) => names.length) ?? [], split(one.label).join('_')])
  for (const name of names) if (!/^([a-z0-9_+]{2,}|-1)$/.test(name)) throw new Error(`${one.emoji} ${name}`)
  const words = new Set([...split(one.label), ...(one.tags ?? []).flatMap(split)].filter((word) => word.length > 1 && !names.has(word) && !crude.test(word)))
  // Those of several people, each with a tone of their own, aren't offered.
  const alike = tones.map((_, at) => (one.skins ?? []).find(({ tone }) => tone === at + 1 || Array.isArray(tone) && tone.every((of) => of === at + 1)))
  const can = alike.every(Boolean)
  if (can) alike.forEach((skin, at) => { if (toned(one.emoji, tones[at]) !== skin.emoji) throw new Error(`${one.emoji} ${skin.emoji} isn't ${toned(one.emoji, tones[at])}`) })
  return `${one.emoji} ${one.group} ${one.version} ${can ? 't' : '-'} ${[...names].join(' ')}${words.size ? ' | ' : ''}${[...words].join(' ')}`
})
writeFileSync(new URL('../../core/data/emoji.txt', import.meta.url), lines.join('\n') + '\n')
console.log(`${lines.length} emoji`)
