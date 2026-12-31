import { state } from './state'

/** Which engine Play opens on Linux. */
export function linuxEngine(): 'pengvin' | 'vodka' {
  const engine = state.config?.linux?.engine ?? 'auto'
  return engine === 'auto' ? state.boot?.platform?.automaticEngine ?? 'vodka' : engine
}
