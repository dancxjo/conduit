import test from "node:test";
import assert from "node:assert/strict";
import { drainBrowserEffects } from "./browser-plot-effects.mjs";
import { acquireBrowserPcmAudio, PCM_RENDER_PROFILE } from "./browser-pcm-audio.mjs";

test("Stop aborts admitted PCM after its early Host completion", async () => {
  const controller = new AbortController();
  const observed = [];
  const pcm = { effect_kind: "pcm-playback", active_play_id: "play", placement_id: "audio", request_sequence: 0 };
  const timer = { effect_kind: "timer", active_play_id: "play", placement_id: "clock", request_sequence: 0 };
  let progress = pcm, completed = 0;
  await drainBrowserEffects({
    api: {
      conduit_browser_plot_pending_capacity: () => 2,
      conduit_browser_plot_poll_effect: () => { progress = { disposition: "waiting" }; return 0; },
    },
    initialProgress: pcm,
    readOutput: () => progress,
    bridge: { browserPlotCompleteEffect() { completed++; progress = timer; return { status: 0 }; } },
    async perform(effect, signal) {
      observed.push({ effect, signal });
      if (effect.effect_kind === "timer") return new Promise(() => {});
    },
    signal: controller.signal,
    onWaiting(effects) {
      if (completed && effects.some(effect => effect.effect_kind === "timer")) queueMicrotask(() => controller.abort());
    },
  });
  assert.equal(completed, 1);
  assert.equal(observed.length, 2);
  assert.ok(observed.every(({ signal }) => signal.aborted));
});

test("ordinary effect drain cancels all six buffered sources including five acknowledged calls", async () => {
  class Target extends EventTarget { isConnected = true; }
  async function play(playId, buffered, count) {
    const sources = [], acknowledged = [], controller = new AbortController();
    class Context {
      state = "running"; currentTime = 0; destination = {};
      createBuffer(_channels, frames, rate) { return { duration: frames / rate, getChannelData: () => new Float32Array(frames) }; }
      createGain() { return { gain: {}, connect() {}, disconnect() {} }; }
      createBufferSource() {
        const source = new EventTarget();
        return Object.assign(source, { stopped: false, connect() {}, disconnect() {},
          start() { sources.push(source); }, stop() { source.stopped = true; } });
      }
      async close() {}
    }
    const audio = acquireBrowserPcmAudio({ window: { navigator: {} }, pushToTalkTarget: new Target(), AudioContext: Context,
      renderPlacement: buffered ? "audio" : null });
    const effect = sequence => {
      const frame = new Uint8Array(29 + 4000), view = new DataView(frame.buffer);
      view.setUint32(1, 48000, true); view.setUint16(6, 2000, true);
      view.setBigUint64(8, 21n, true); view.setBigUint64(16, BigInt(sequence * 2000), true);
      view.setUint32(25, 4000, true);
      return { effect_kind: "pcm-playback", active_play_id: playId, placement_id: "audio",
        request_sequence: sequence, maximum_gain_millionths: 50000, frame_hex: Buffer.from(frame).toString("hex"),
        ...(buffered ? { render_profile: PCM_RENDER_PROFILE } : {}) };
    };
    let progress = effect(0);
    const running = drainBrowserEffects({
      api: { conduit_browser_plot_pending_capacity: () => 1,
        conduit_browser_plot_poll_effect: () => { progress = { disposition: "waiting" }; return 0; } },
      initialProgress: progress, readOutput: () => progress, signal: controller.signal,
      bridge: { browserPlotCompleteEffect(_api, value) {
        // The fixture bridge only drives the next actual effect; audio
        // settlement comes from the real adapter and controller.
        acknowledged.push(value);
        progress = effect(acknowledged.length);
        return { status: 0 };
      } },
      perform: (value, signal) => audio.perform(value, signal),
      onWaiting() {
        if (acknowledged.length === count - 1 && sources.length === count) queueMicrotask(() => controller.abort());
      },
    });
    assert.equal(await running, undefined);
    assert.equal(acknowledged.length, count - 1);
    assert.equal(sources.length, count);
    assert.ok(sources.every(s => s.stopped));
    await audio.close();
    // Even if the platform delivers an old completion after retirement,
    // the successor receives neither an old acknowledgement nor old PCM.
    for (const source of sources) source.dispatchEvent(new Event("ended"));
    await Promise.resolve();
    assert.equal(acknowledged.length, count - 1);
    return sources;
  }
  const old = await play("play/buffered", true, 6);
  const replacement = await play("play/legacy", false, 2);
  assert.ok(old.every(s => s.stopped && !replacement.includes(s)));
});
