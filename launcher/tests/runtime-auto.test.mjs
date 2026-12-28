import assert from 'node:assert/strict'
import test from 'node:test'
import { Script } from 'node:vm'
import ts from 'typescript'
import { runtimeHighlights, segmentedTitleControls } from '../src/controls.ts'
import { runtimePlan } from '../src/runtimePlan.ts'
import { launcherScript, statements } from './launcher-source.mjs'

// Verify Flint's opt-in runtime download policy:
// - never download silently on startup, settings changes, or Play;
// - require explicit confirmation on the System tab showing name, size, origin, and license;
// - dlss-nr and dlss-nr-compat stay out of the runtime catalog.
const names = [
  'eligible', 'candidates', 'automaticRuntimeIds', 'createRuntimeAuto', 'selectedRuntimes', 'settingValue',
  'runtimeDisclosure', 'confirmRuntimeDownload', 'installRuntimeIds', 'finishRuntimeInstall', 'refreshRuntimes',
  'runRuntimeAction', 'launchProcess', 'isBusyProcess', 'requiredSetupFailure', 'saveConfig', 'isLaunchModified', 'isNvidiaGpu', 'vendor',
  'formatBytes', 'esc',
]
const functions = statements.filter(node => ts.isFunctionDeclaration(node) && names.includes(node.name?.text))
assert.equal(functions.length, names.length)
const script = new Script(launcherScript(functions.map(node => node.getText().replace(/^export /, '')).join('\n')))
const tick = () => new Promise(resolve => setImmediate(resolve))

function fixture(missing = ['dlss', 'streamline']) {
  let serial = 0
  const launch = { dlssInt8: 'off', useMfgUnlocker: true, mfgUnlocker: '', autoRuntimes: false }
  const s = {
    calls: [], warnings: [], confirmations: [], runtimeBusy: false, backendText: String, runtimeHighlights, runtimePlan,
    confirmDecision: true,
    config: { launch, paths: { larpExe: 'fixture.exe' }, activeProfile: 'Default' },
    boot: { defaultLaunch: { ...launch }, platform: { agility: true, core: 'fixture.exe', runtimeDir: 'fixture' } },
    hardware: { vendorId: 0x10de, arch: 'ada' }, hardwarePending: false,
    runtimesChecked: true, runtimeRequest: 0, tab: 'Play', settingsLoaded: true,
    packages: ['agility', 'sdl', 'dlss', 'dlss-rr', 'dlss-latewarp', 'dlss-int8',
      'fsr', 'xess', 'streamline', 'mfg'].map(id => ({
      id,
      title: `Package ${id}`,
      status: missing.includes(id) ? 'Missing' : 'Verified',
    })),
    values: { frame_generation: '2x' }, pendingSettingWrites: {}, configQueue: Promise.resolve(), savingCount: 0,
    structuredClone, updateSyncPill() {}, pathsReady: () => true, flushPendingWrites: async () => {}, telemetry: {},
    renderPane() {}, updateChrome() {}, applyFirstRunPreset() {}, drawRuntimeProgress() {}, updateQuickGraphics() {}, updateFactsBar() {},
    drawSettingsTabContent() {}, refreshSettingsViewPreservingFocus() {}, getLanguage: () => 'en',
    t: (key, value) => value !== undefined ? key.replace('{0}', String(value)) : key,
    setNotice(text, error) {
      s.notice = text && { text, error }
      if (error) s.warnings.push(text)
    },
    async confirmAction(heading, body, action) {
      s.confirmations.push({ heading, body, action, tab: s.tab })
      return s.confirmDecision
    },
    async invoke(command, args) {
      if (command === 'begin_runtime_batch') {
        assert.equal(args.automatic, false)
        return ++serial
      }
      s.calls.push(command === 'install_runtimes' ? args.id : command)
      if (command === 'runtime_status') return { packages: s.packages, mismatch: null }
      if (command === 'install_runtimes') {
        assert.equal(args.automatic, false, 'silent automatic runtime downloads are forbidden')
        assert.equal(s.runtimeBusy, true)
        await s.download?.(args)
        return s.packages.map(pkg => pkg.id === args.id ? { ...pkg, status: 'Verified' } : pkg)
      }
      if (command === 'save_config') { s.saved = args.config; return }
      assert.equal(command, 'start_process')
      assert.equal(s.runtimeBusy, false)
    },
  }
  script.runInNewContext(s)
  s.runtimeAuto = s.createRuntimeAuto()
  return s
}

test('a saved Frame Warp preference only recommends Latewarp for compatible settings', () => {
  const s = fixture(['dlss-latewarp'])
  const ids = () => Array.from(s.selectedRuntimes().pending, pkg => pkg.id)
  s.hardware = { vendorId: 0x10de, arch: 'ampere' }
  s.config.launch.dlssInt8 = 'auto-precision'
  Object.assign(s.values, { frame_warp: 'on', upscaler: 'off' })
  assert.deepEqual(ids(), [])
  assert.ok(s.selectedRuntimes().optional.some(pkg => pkg.id === 'dlss-latewarp'))
  for (const alternate of ['fsr', 'xess']) {
    Object.assign(s.values, { upscaler: alternate, frame_generator: alternate, frame_generation: '2x' })
    assert.deepEqual(ids(), [])
    for (const rate of ['default', 'off']) {
      s.values.frame_generation = rate
      assert.deepEqual(ids(), ['dlss-latewarp'])
    }
    for (const generator of ['default', 'dlss']) {
      s.values.frame_generator = generator
      for (const { value } of segmentedTitleControls.frame_generation) {
        s.values.frame_generation = value
        assert.deepEqual(ids(), ['dlss-latewarp'])
      }
    }
  }
  s.hardware = { vendorId: 0x1002, arch: 'rdna3' }
  Object.assign(s.values, { upscaler: 'fsr', frame_generation: 'off' })
  assert.deepEqual(ids(), [])
  assert.equal(s.values.frame_warp, 'on')
})

test('startup, settings changes and Play never trigger silent downloads even if autoRuntimes is set true', async () => {
  const s = fixture(['agility', 'sdl', 'dlss', 'streamline'])
  s.config.launch.autoRuntimes = true
  for (const trigger of ['startup', 'change', 'play']) {
    assert.deepEqual(Array.from(s.automaticRuntimeIds(trigger, s, s.selectedRuntimes().pending)), [])
  }
  s.runtimeAuto.start(Promise.resolve())
  await tick()
  s.runtimeAuto.changed()
  s.runtimeAuto.settled()
  await s.runtimeAuto.beforePlay()
  await s.launchProcess('play')
  assert.deepEqual(s.calls, ['start_process'])
  assert.equal(s.confirmations.length, 0)
  assert.equal(s.runtimeAuto.manages('dlss'), false)
})

test('declining the System confirmation modal blocks runtime download completely', async () => {
  const s = fixture(['dlss'])
  s.confirmDecision = false
  await s.runRuntimeAction('dlss')
  assert.equal(s.tab, 'System')
  assert.equal(s.confirmations.length, 1)
  assert.match(s.confirmations[0].body, /Package dlss/)
  assert.match(s.confirmations[0].body, /~47 MiB/)
  assert.match(s.confirmations[0].body, /NVIDIA Corporation/)
  assert.match(s.confirmations[0].body, /NVIDIA DLSS SDK License/)
  assert.deepEqual(s.calls, [])
  assert.equal(s.runtimeBusy, false)
})

test('confirming manual install on System shows name, size, origin and license and shares one manual batch', async () => {
  const s = fixture(['dlss', 'streamline'])
  const batches = []
  s.download = ({ batch }) => batches.push(batch)
  await s.runRuntimeAction('all')
  assert.equal(s.tab, 'System')
  assert.equal(s.confirmations.length, 1)
  const { heading, body, action } = s.confirmations[0]
  assert.equal(heading, 'Install recommended')
  assert.equal(action, 'Download and install')
  for (const expected of [
    'Package dlss', 'NVIDIA Corporation (github.com/NVIDIA/DLSS)', 'NVIDIA DLSS SDK License',
    'Package streamline', 'NVIDIA Corporation (github.com/NVIDIA-RTX/Streamline)', 'MIT / NVIDIA RTX SDK License',
    'SHA-256',
  ]) {
    assert.ok(body.includes(expected), `missing disclosure: ${expected}`)
  }
  assert.deepEqual(s.calls, ['dlss', 'streamline'])
  assert.ok(batches[0] > 0)
  assert.equal(batches[0], batches[1])
  assert.equal(s.runtimeBusy, false)
})
