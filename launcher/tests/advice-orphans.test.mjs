import assert from 'node:assert/strict'
import { readdirSync, readFileSync } from 'node:fs'
import test from 'node:test'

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
  assert.equal(files.length, 13)
  for (const file of files) {
    const { default: messages } = await import(new URL(file, locales))
    for (const [key, value] of Object.entries(messages)) {
      assert.doesNotMatch(key, /dlss-nr/, file + ' key: ' + key)
      assert.doesNotMatch(value, /dlss-nr/, file + ' value: ' + value)
    }
  }
})
