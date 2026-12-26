import { BrowserHostEffectRefusal } from "./browser-plot-effects.mjs";

const unsupported = () => new BrowserHostEffectRefusal("failed", 6, "Browser monotonic timer unavailable or lost its Boot/session basis");

export function createBrowserMonotonicTimer(window, hostId, bootId, placements = []) {
  const performance = window.performance;
  if (!performance || typeof performance.now !== "function" ||
      !Number.isFinite(performance.timeOrigin) || typeof window.setTimeout !== "function" ||
      typeof window.clearTimeout !== "function") throw unsupported();
  const nonce = new Uint8Array(16);
  try { window.crypto.getRandomValues(nonce); } catch { throw unsupported(); }
  const basisId = `browser/performance-${Array.from(nonce, byte => byte.toString(16).padStart(2, "0")).join("")}`;
  const origin = performance.timeOrigin;
  let previous = -1;
  let closed = false;
  // Only an exact selected recurring TimeEvery Back gets a phase deadline.
  // Other timer calls retain their former individually relative wait law.
  const periodic = new Map();
  for (const p of placements) {
    if (p.kind_id !== "time/every" || p.implementation_id !== "browser/kernel-time-every@1") continue;
    if (periodic.has(p.placement_id) || p.host_id !== hostId || p.boot_id !== bootId ||
      p.capability_id !== p.implementation_id || p.execution_profile_id !== p.implementation_id ||
      p.artifact_id !== "conduit-browser-runtime/installed-state-time@1" ||
      p.kind_contract_revision !== "conduit.std/time-every@2" ||
      p.resources?.filter(r => r.class_id === "conduit.resource/timer-slot@1" &&
        r.pool_id === "browser/timer" && r.units === 1 && r.protected == null &&
        r.compute == null && r.content == null).length !== 1) {
      throw unsupported();
    }
    periodic.set(p.placement_id, { next: 0, period: null, play: null, deadline: null, pending: false });
  }
  const now = () => {
    if (closed || window.performance !== performance || performance.timeOrigin !== origin) throw unsupported();
    let value;
    try { value = performance.now(); } catch { throw unsupported(); }
    if (!Number.isFinite(value) || value < 0 || value < previous) throw unsupported();
    previous = value;
    return value;
  };
  now();
  return Object.freeze({
    hostId, bootId, basisId,
    nowMicros() {
      const micros = Math.floor(now() * 1000);
      if (!Number.isSafeInteger(micros)) throw unsupported();
      return micros;
    },
    wait(duration, signal, slot, effect) {
      if (!slot || slot.pending !== null || !Number.isSafeInteger(duration) || duration < 0 || duration > 60_000) {
        throw new Error("browser timer request exceeds acquisition");
      }
      return new Promise((resolve, reject) => {
        const cycle = periodic.get(effect?.placement_id);
        let deadline, firstDelay;
        try {
          const current = now();
          if (cycle && (cycle.pending || cycle.next !== effect.request_sequence ||
            !Number.isSafeInteger(effect.request_sequence) || effect.request_sequence >= 0xffffffff ||
            typeof effect.active_play_id !== "string" || !effect.active_play_id ||
            (cycle.play !== null && cycle.play !== effect.active_play_id) ||
            (cycle.period !== null && cycle.period !== duration))) throw unsupported();
          // Re-arm to the next phase deadline, not completion + period.
          // When backpressure or delayed JS has already passed it, the
          // one current requested observation is due now and reanchors.
          // Never emit a burst of synthetic missed ticks.
          deadline = cycle?.deadline != null && duration > 0
            ? Math.max(current, cycle.deadline + duration) : current + duration;
          firstDelay = Math.max(0, Math.ceil(deadline - current));
          if (cycle) cycle.pending = true;
        } catch (error) { reject(error); return; }
        let settled = false;
        const finish = error => {
          if (settled) return;
          settled = true;
          if (slot.pending !== null) window.clearTimeout(slot.pending);
          slot.pending = null; slot.cancel = null;
          if (cycle) {
            cycle.pending = false;
            if (!error) {
              cycle.next += 1; cycle.period = duration;
              cycle.play = effect.active_play_id; cycle.deadline = deadline;
            }
          }
          signal.removeEventListener("abort", abort);
          error ? reject(error) : resolve();
        };
        const abort = () => finish(new Error("browser timer cancelled"));
        const check = () => {
          if (settled) return;
          try {
            const remaining = deadline - now();
            if (remaining <= 0) finish();
            else slot.pending = window.setTimeout(check, Math.max(1, Math.ceil(remaining)));
          } catch (error) { finish(error); }
        };
        slot.cancel = abort;
        signal.addEventListener("abort", abort, { once: true });
        if (signal.aborted) { abort(); return; }
        try { slot.pending = window.setTimeout(check, firstDelay); }
        catch { finish(unsupported()); }
      });
    },
    close() { closed = true; periodic.clear(); },
  });
}
