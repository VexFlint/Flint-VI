import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import { registerHooks } from 'node:module'
import test from 'node:test'

registerHooks({
  resolve(specifier, context, next) {
    return next(specifier.startsWith('.') && !specifier.endsWith('.ts') && !specifier.endsWith('.mjs')
      ? specifier + '.ts' : specifier, context)
  },
})

const { friendlyDescriptions, launchFields, padActions, padKey, pathFields } = await import('../src/controls.ts')
const { PALETTE_PRESETS } = await import('../src/palette.ts')
const { actionContexts, bindingDefaults } = await import('../src/pages/settings/bindings.ts')
const { settingCopy } = await import('../src/pages/settings/copy.ts')
const { settingsSections, startOnly } = await import('../src/pages/settings/sections.ts')

test('catalogs do not promise a 2 GB shader heap for the NVIDIA profile', async () => {
  const locales = new URL('../src/locales/', import.meta.url)
  const files = readdirSync(locales).filter(name => name.endsWith('.ts'))
  assert.ok(files.includes('fr.ts'))
  for (const file of files) {
    const { default: messages } = await import(new URL(file, locales))
    for (const key of Object.keys(messages)) {
      if (/NVIDIA Profile/i.test(key)) {
        assert.doesNotMatch(key, /2\s*GB shader heap/i, file + ': ' + key)
      }
    }
  }
})

test('presets and locale catalogs do not reference dropped dlss-nr packages', async () => {
  const presets = readFileSync(new URL('../src/pages/settings/presets.ts', import.meta.url), 'utf8')
  assert.doesNotMatch(presets, /dlss-nr/)
  const locales = new URL('../src/locales/', import.meta.url)
  const files = readdirSync(locales).filter(name => name.endsWith('.ts'))
  assert.equal(files.length, 14)
  for (const file of files) {
    const { default: messages } = await import(new URL(file, locales))
    for (const [key, value] of Object.entries(messages)) {
      assert.doesNotMatch(key, /dlss-nr/, file + ' key: ' + key)
      assert.doesNotMatch(value, /dlss-nr/, file + ' value: ' + value)
    }
  }
})

test('every editable launcher, title, path and binding setting belongs to one section and has translations', async () => {
  const rust = path => readFileSync(new URL(path, import.meta.url), 'utf8')
  const bindings = rust('../src-tauri/src/bindings.rs')
  const title = rust('../../crates/larp-game/src/settings.rs')
  const runtimes = rust('../src-tauri/src/runtimes.rs')
  assert.doesNotMatch(runtimes, /\.is_nr\s*\(/)

  const regular = [...title.matchAll(/key: "([^"]+)"[\s\S]*?target: ([^,\n]+)[\s\S]*?when: When::(\w+)/g)]
  const raw = [...title.matchAll(/untested\("([^"]+)".*When::(\w+)/g)]
  const definitions = [
    ...regular.map(([, key]) => ({ key, advanced: false })),
    ...raw.map(([, key]) => ({ key, advanced: true })),
  ]
  const sections = settingsSections(definitions)
  assert.equal(sections.length, 10)
  assert.equal(raw.length, 81)
  const actions = [...bindings.match(/const ACTION_KEYS:[^=]+= &(\[[^;]+\]);/)[1].matchAll(/"(\w+)"/g)].map(m => m[1])
  const expected = [
    ...[...launchFields, ...pathFields, ...definitions].map(f => f.key).filter(key => !key.startsWith('controller_remap_')),
    ...padActions.map((_, at) => padKey(at)),
    ...actions, ...Object.keys(bindingDefaults),
    'theme', 'palette', 'language', 'uiScale', 'version', 'experimental', 'keybinds', 'buttons', 'preset', 'driverProfile',
    'rememberWindowState', 'crashReports', 'playtime', 'desktopShortcut', 'aspectRatio', 'quitGame', 'longPage', 'playPage', 'clearNews',
  ]
  const keys = sections.flatMap(s => s.keys)
  assert.equal(keys.length, new Set(keys).size)
  assert.deepEqual(keys.sort(), expected.sort())
  assert.deepEqual(Object.keys(actionContexts).sort(), actions.sort())
  assert.deepEqual([...startOnly].sort(), [
    ...regular.filter(m => m[3] === 'Start').map(m => m[1]),
    ...raw.filter(m => m[2] === 'Start').map(m => m[1]), 'enabled', 'prompts',
  ].sort())

  const brands = /^(?:Xbox|PlayStation|DLSS|XeSS|FSR|RCAS|CAS|NIS|NVIDIA Reflex|Flint|HDR10|Series [XS]|USB|LS\+RS|[LR][SBT]|[A-Z]|MB|GB|MiB|GiB|flint-vi\.exe)$/
  const required = new Set([
    'About Flint',
    'Free software under GPL-3.0-or-later. Built upon VODKA (skuza-oss/vodka) and LARP (larpcity/larp), keeping all upstream credits and save paths intact.',
    ...PALETTE_PRESETS.flatMap(p => [p.name, p.tagline]),
    ...Object.values(friendlyDescriptions).filter(Boolean),
    ...Object.values(settingCopy).flatMap(c => [c.label, c.description].filter(Boolean)),
    ...[...title.matchAll(/(?:label: |untested\("[^"]+", )"([^"]+)"/g)].map(m => m[1]),
    ...[...runtimes.matchAll(/detail: "([^"]+)"/g)].map(m => m[1]),
  ].filter(k => /[a-z]/i.test(k) && !brands.test(k)))

  const tokens = text => (text.match(/\{\d+\}|<\/?[a-z]+>/gi) ?? []).sort()
  const locales = new URL('../src/locales/', import.meta.url)
  const files = readdirSync(locales).filter(name => name.endsWith('.ts'))
  assert.equal(files.length, 14)
  for (const file of files) {
    const { default: catalog } = await import(new URL(file, locales))
    assert.deepEqual([...required].filter(key => !Object.hasOwn(catalog, key) || !catalog[key].trim()), [], file)
    for (const { tagline } of PALETTE_PRESETS) {
      assert.notEqual(catalog[tagline], tagline, file + ' untranslated ' + tagline)
    }
    for (const [source, text] of Object.entries(catalog)) {
      assert.deepEqual(tokens(text), tokens(source), file + ' ' + source)
    }
  }
})
