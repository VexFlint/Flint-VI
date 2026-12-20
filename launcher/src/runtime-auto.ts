import type { state } from './state'
import type { Package } from './types'

export type RuntimeTrigger = 'startup' | 'change' | 'play'

// Flint never downloads third-party runtime DLLs silently in the background.
// Every download requires explicit user confirmation in System -> Runtimes.
function eligible(_snapshot: typeof state, _packages: Package[]): Package[] {
  return []
}

function candidates(snapshot: typeof state, pending: Package[]): Package[] {
  return eligible(snapshot, pending)
}

export function automaticRuntimeIds(_trigger: RuntimeTrigger, _snapshot: typeof state, _pending: Package[]): string[] {
  return []
}

export function createRuntimeAuto() {
  const queuedIds: readonly string[] = []
  let active: Promise<string[]> | undefined

  async function stop(_playNow = false) {
    await active
  }

  function changed() {}

  function settled() {}

  function start(_checks: Promise<unknown>) {}

  async function beforePlay(join?: Promise<string[]>) {
    await (join ?? active)
  }

  return {
    start,
    changed,
    settled,
    beforePlay,
    stop,
    beginPlay() {},
    retry(_ids: string[]) {},
    get active() { return active },
    get queuedIds() { return queuedIds },
    manages(_id: string) { return false },
    get canceling() { return false },
  }
}
