import test from "node:test";
import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { createBrowserMonotonicTimer } from "./browser-monotonic-timer.mjs";
import { acquireBrowserPcmAudio, selectedPcmRenderPlacement, PCM_RENDER_BYTES, PCM_RENDER_PROFILE, PCM_RENDER_RESOURCE, PCM_RENDER_POOL, PCM_PLAY_POOL, PCM_PLAY_RESOURCE } from "./browser-pcm-audio.mjs";

class Target extends EventTarget { isConnected = true; }
class Track extends EventTarget {
  stopped = false;
  stop() { this.stopped = true; }
}

function fixture() {
  const target = new Target();
  const track = new Track();
  const audioData = {
    numberOfFrames: 2, numberOfChannels: 1, sampleRate: 16_000,
    allocationSize: () => 4,
    copyTo: async bytes => bytes.set([0, 0, 255, 127]),
    close() {},
  };
  let reads = 0;
  class Processor {
    readable = { getReader: () => ({
      read: async () => reads++ === 0 ? { value: audioData, done: false } : { done: true },
      cancel: async () => {},
    }) };
  }
  const mediaDevices = { getUserMedia: async () => ({
    getAudioTracks: () => [track], getTracks: () => [track],
  }) };
  const window = { crypto: webcrypto, setTimeout, clearTimeout, navigator: { mediaDevices } };
  return { target, track, Processor, mediaDevices, window };
}

test("push-to-talk emits exact bounded PCM then closes on release", async () => {
  const value = fixture();
  const audio = acquireBrowserPcmAudio({ ...value, pushToTalkTarget: value.target,
    TrackProcessor: value.Processor, AudioContext: undefined });
  value.target.dispatchEvent(new Event("pointerdown", { cancelable: true }));
  const frame = await audio.perform({ effect_kind: "audio-capture" }, new AbortController().signal);
  assert.equal(frame.length, 33);
  const view = new DataView(frame.buffer);
  assert.equal(frame[0], 0);
  assert.equal(view.getUint32(1, true), 16_000);
  assert.equal(frame[5], 0);
  assert.equal(view.getUint16(6, true), 2);
  assert.notEqual(view.getBigUint64(8, true), 0n);
  assert.equal(view.getBigUint64(16, true), 0n);
  assert.equal(view.getUint32(25, true), 4);
  value.target.dispatchEvent(new Event("pointerup", { cancelable: true }));
  assert.equal(await audio.perform({ effect_kind: "audio-capture" }, new AbortController().signal), undefined);
  assert.equal(value.track.stopped, true);
  await audio.close();
});

test("push-to-talk closes and releases the microphone at its independent block bound", async () => {
  const value = fixture();
  const audio = acquireBrowserPcmAudio({ ...value, pushToTalkTarget: value.target,
    TrackProcessor: value.Processor, AudioContext: undefined, maximumCaptureBlocks: 1 });
  value.target.dispatchEvent(new Event("pointerdown", { cancelable: true }));
  assert.ok(await audio.perform({ effect_kind: "audio-capture" }, new AbortController().signal));
  assert.equal(await audio.perform({ effect_kind: "audio-capture" }, new AbortController().signal), undefined);
  assert.equal(value.track.stopped, true);
  await audio.close();
});

test("playback applies the fixed safe gain within its admitted envelope", async () => {
  const value = fixture();
  let observedGain = null;
  class Context {
    state = "running"; currentTime = 0; destination = {};
    createBuffer(channels, frames, sampleRate) {
      assert.deepEqual([channels, frames, sampleRate], [1, 2, 16_000]);
      return { duration: 2 / 16_000, getChannelData: () => new Float32Array(2) };
    }
    createGain() { return { gain: { set value(value) { observedGain = value; } }, connect() {}, disconnect() {} }; }
    createBufferSource() {
      const source = new EventTarget();
      return Object.assign(source, { connect() {}, disconnect() {}, stop() {},
        start() { queueMicrotask(() => source.dispatchEvent(new Event("ended"))); } });
    }
    async close() {}
  }
  const audio = acquireBrowserPcmAudio({ ...value, pushToTalkTarget: value.target,
    TrackProcessor: value.Processor, AudioContext: Context });
  const frame = new Uint8Array(33);
  const view = new DataView(frame.buffer);
  frame[0] = 0; view.setUint32(1, 16_000, true); frame[5] = 0; view.setUint16(6, 2, true);
  view.setBigUint64(8, 1n, true); view.setUint32(25, 4, true); frame.set([0, 0, 255, 127], 29);
  await audio.perform({ effect_kind: "pcm-playback", maximum_gain_millionths: 50_000,
    frame_hex: Buffer.from(frame).toString("hex") }, new AbortController().signal);
  assert.equal(observedGain, 0.05);
  await assert.rejects(() => audio.perform({ effect_kind: "pcm-playback",
    maximum_gain_millionths: 50_001, frame_hex: Buffer.from(frame).toString("hex") },
  new AbortController().signal), /admitted envelope/);
  await audio.close();
});

function playbackFixture(renderPlacement = null) {
  const value = fixture();
  const sources = [];
  let context;
  class Context {
    state = "running"; currentTime = 0; destination = {};
    constructor() { context = this; }
    createBuffer(_channels, frames, rate) { return { duration: renderPlacement ? frames / rate : 0.04, getChannelData: () => new Float32Array(frames) }; }
    createGain() { return { gain: {}, connect() {}, disconnect() {} }; }
    createBufferSource() {
      const source = Object.assign(new EventTarget(), {
        connect() {}, disconnect() {}, stopped: false,
        start(when) { this.when = when; sources.push(this); },
        stop() { this.stopped = true; },
      });
      return source;
    }
    async close() {}
  }
  const audio = acquireBrowserPcmAudio({ ...value, pushToTalkTarget: value.target,
    TrackProcessor: value.Processor, AudioContext: Context, renderPlacement });
  const frame = new Uint8Array(33), view = new DataView(frame.buffer);
  view.setUint32(1, 16_000, true); view.setUint16(6, 2, true);
  view.setBigUint64(8, 1n, true); view.setUint32(25, 4, true);
  const effect = { effect_kind: "pcm-playback", maximum_gain_millionths: 50_000,
    frame_hex: Buffer.from(frame).toString("hex") };
  return { audio, sources, effect, context: () => context, end(index, when = sources[index].when + (renderPlacement ? 2000 / 48000 : 0.04)) {
    context.currentTime = when;
    sources[index].dispatchEvent(new Event("ended"));
  } };
}

test("PCM lookahead schedules adjacent blocks, bounds two sources, and drains finite output", async () => {
  const f = playbackFixture(), controller = new AbortController();
  await f.audio.perform(f.effect, controller.signal);
  let secondDone = false;
  const second = f.audio.perform(f.effect, controller.signal).then(() => { secondDone = true; });
  assert.equal(f.sources[0].when - f.context().currentTime, 0.04);
  assert.deepEqual(f.sources.map(source => source.when), [0.04, 0.08]);
  await Promise.resolve();
  assert.equal(secondDone, false);
  await assert.rejects(f.audio.perform(f.effect, controller.signal), /queue is full/);
  f.end(0);
  await second;
  const third = f.audio.perform(f.effect, controller.signal);
  assert.deepEqual(f.sources.map(source => source.when), [0.04, 0.08, 0.12]);
  f.end(1);
  await third;
  let drained = false;
  const drain = f.audio.perform({ effect_kind: "pcm-playback-drain" }, controller.signal)
    .then(() => { drained = true; });
  await Promise.resolve();
  assert.equal(drained, false);
  f.end(2);
  await drain;
  assert.equal(drained, true);
  await f.audio.close();
});

test("PCM cancellation and host close stop admitted sources immediately", async () => {
  const f = playbackFixture(), first = new AbortController(), second = new AbortController();
  await f.audio.perform(f.effect, first.signal);
  const pending = f.audio.perform(f.effect, second.signal);
  first.abort(); second.abort();
  await assert.rejects(pending, /cancelled/);
  assert.ok(f.sources.every(source => source.stopped));
  await f.audio.close();
  const g = playbackFixture();
  await g.audio.perform(g.effect, new AbortController().signal);
  await g.audio.close();
  assert.equal(g.sources[0].stopped, true);
});

test("PCM drain cancellation stops its whole remaining queue", async () => {
  const f = playbackFixture();
  await f.audio.perform(f.effect, new AbortController().signal);
  const controller = new AbortController();
  const drain = f.audio.perform({ effect_kind: "pcm-playback-drain" }, controller.signal);
  controller.abort();
  await assert.rejects(drain, /cancelled/);
  assert.equal(f.sources[0].stopped, true);
  await f.audio.close();
});

function bufferedPlacement() {
  return {
    placement_id: "buffered", kind_id: "audio/buffered-continuous-play",
    capability_id: "browser/webaudio-buffered-continuous-pcm@1",
    implementation_id: "browser/webaudio-buffered-continuous-pcm@1",
    execution_profile_id: PCM_RENDER_PROFILE, artifact_id: "conduit-browser-runtime/pcm-render-buffer-six@1",
    resources: [{ class_id: PCM_PLAY_RESOURCE, pool_id: PCM_PLAY_POOL, units: 1 },
      { class_id: PCM_RENDER_RESOURCE, pool_id: PCM_RENDER_POOL, units: PCM_RENDER_BYTES }],
  };
}
function bufferedEffect(index, frames = 2000) {
  const frame = new Uint8Array(29 + 2 * frames);
  const view = new DataView(frame.buffer);
  view.setUint32(1, 48000, true); view.setUint16(6, frames, true);
  view.setBigUint64(8, 123n, true); view.setBigUint64(16, BigInt(index * 2000), true);
  view.setUint32(25, 2 * frames, true);
  return { effect_kind: "pcm-playback", maximum_gain_millionths: 50_000,
    render_profile: PCM_RENDER_PROFILE, placement_id: "buffered", frame_hex: Buffer.from(frame).toString("hex") };
}
test("buffered render admission refuses short, foreign, duplicate and nonselected reservations", () => {
  const p = bufferedPlacement();
  assert.equal(selectedPcmRenderPlacement([p]), "buffered");
  assert.equal(selectedPcmRenderPlacement([]), null);
  for (const changed of [
    { ...p, execution_profile_id: "stale" },
    { ...p, resources: [p.resources[0], { ...p.resources[1], units: PCM_RENDER_BYTES - 1 }] },
    { ...p, implementation_id: "foreign" },
    { ...p, resources: [p.resources[0]] },
    { ...p, resources: [p.resources[0], p.resources[1], p.resources[1]] },
  ]) assert.throws(() => selectedPcmRenderPlacement([changed]), /render buffer/);
});
test("selected six-source render profile absorbs a finite 160ms callback stall without replay or gaps", async () => {
  const f = playbackFixture(selectedPcmRenderPlacement([bufferedPlacement()]));
  const controller = new AbortController();
  for (let index = 0; index < 5; index++) await f.audio.perform(bufferedEffect(index), controller.signal);
  let sixthDone = false;
  const sixth = f.audio.perform(bufferedEffect(5), controller.signal).then(() => { sixthDone = true; });
  await Promise.resolve();
  assert.equal(sixthDone, false);
  assert.equal(f.sources.length, 6);
  assert.equal(f.audio.capacity.renderBytes, PCM_RENDER_BYTES);
  assert.equal(f.sources[0].when, 0.210);
  await assert.rejects(f.audio.perform(bufferedEffect(6), controller.signal), /queue is full/);
  // Oldest source ended in the audio clock, but main JS got its event 160ms later.
  f.end(0, 0.210 + 2000 / 48000 + 0.160);
  await sixth;
  const seventh = f.audio.perform(bufferedEffect(6), controller.signal);
  assert.equal(f.sources.length, 7);
  for (let i = 1; i < f.sources.length; i++) {
    assert.ok(Math.abs(f.sources[i].when - f.sources[i-1].when - 2000 / 48000) < 1e-12);
  }
  f.end(1, f.context().currentTime);
  await seventh;
  controller.abort();
  assert.ok(f.sources.slice(2).every(source => source.stopped));
  await f.audio.close();
});
test("selected buffered render profile reports an actual underrun and rejects stale effects", async () => {
  const f = playbackFixture("buffered"), controller = new AbortController();
  await assert.rejects(f.audio.perform({ ...bufferedEffect(0), placement_id: "foreign" }, controller.signal), /selected render profile/);
  await assert.rejects(f.audio.perform(bufferedEffect(0, 1919), controller.signal), /admitted buffered stream/);
  await f.audio.perform(bufferedEffect(0), controller.signal);
  await assert.rejects(f.audio.perform(bufferedEffect(0), controller.signal), /admitted buffered stream/);
  f.end(0, 0.260);
  await assert.rejects(f.audio.perform(bufferedEffect(1), controller.signal), /render-clock underrun/);
  assert.equal(f.sources.length, 1); // No replacement silence or repeat.
  await f.audio.close();
  const legacy = playbackFixture();
  await assert.rejects(legacy.audio.perform(bufferedEffect(0), controller.signal), /selected render profile/);
  await legacy.audio.close();
});

// Real timer and PCM adapter logic, one independently controlled provider
// clock and runnable callback queue. Simulated kernel/JS work is charged between
// each actual timer completion and PCM HostCall, not hidden by a fake promise.
async function pacedBuffer(periodic, inject) {
  let now = 0, id = 0, index = 0, stalled = false, active = 0, peak = 0;
  const events = new Map(), schedules = [], ticks = [];
  const add = (callback, due, kind) => {
    events.set(++id, { callback, due, kind }); return id;
  };
  const window = { crypto: webcrypto, performance: { timeOrigin: 1234, now: () => now },
    setTimeout: (callback, delay) => add(callback, now + delay, "timer"),
    clearTimeout: key => events.delete(key), navigator: {} };
  class Context {
    state = "running"; destination = {};
    get currentTime() { return now / 1000; }
    createBuffer(_channels, frames, rate) { return { duration: frames / rate, getChannelData: () => new Float32Array(frames) }; }
    createGain() { return { gain: {}, connect() {}, disconnect() {} }; }
    createBufferSource() {
      const source = new EventTarget();
      return Object.assign(source, {
        connect() {}, disconnect() {},
        start(when) {
          schedules.push({ when, scheduledAt: now / 1000, duration: source.buffer.duration });
          active++; peak = Math.max(peak, active);
          source.event = add(() => { active--; source.dispatchEvent(new Event("ended")); },
            (when + source.buffer.duration) * 1000, "audio");
        },
        stop() { if (events.delete(source.event)) active--; },
      });
    }
    async close() {}
  }
  const timer = createBrowserMonotonicTimer(window, "host", "boot", periodic ? [{
    placement_id: "tempo", kind_id: "time/every", implementation_id: "browser/kernel-time-every@1",
    capability_id: "browser/kernel-time-every@1", execution_profile_id: "browser/kernel-time-every@1",
    artifact_id: "conduit-browser-runtime/installed-state-time@1", kind_contract_revision: "conduit.std/time-every@2",
    host_id: "host", boot_id: "boot",
    resources: [{ class_id: "conduit.resource/timer-slot@1", pool_id: "browser/timer", units: 1 }],
  }] : []);
  const audio = acquireBrowserPcmAudio({ window, pushToTalkTarget: new Target(), AudioContext: Context,
    renderPlacement: selectedPcmRenderPlacement([bufferedPlacement()]) });
  const controller = new AbortController(), slot = { pending: null, cancel: null };
  const run = async promise => {
    let done = false, error;
    promise.then(() => { done = true; }, e => { done = true; error = e; });
    while (!done) {
      for (let m = 0; m < 8; m++) await Promise.resolve();
      if (done) break;
      const [key, event] = [...events.entries()].sort((a,b) => a[1].due - b[1].due)[0] ?? [];
      assert.ok(event, "pending timer or source retirement must own a callback");
      events.delete(key); now = Math.max(now, event.due);
      if (inject && index === 600 && event.kind === "timer" && !stalled) { now += 160; stalled = true; }
      event.callback();
    }
    if (error) throw error;
  };
  try {
    for (; index < 1000; index++) {
      await run(timer.wait(40, controller.signal, slot, { placement_id: "tempo", active_play_id: "body/play", request_sequence: index }));
      ticks.push(now);
      now += 3; // sustained work > 41.667ms - 40ms ideal cadence margin
      await run(audio.perform(bufferedEffect(index), controller.signal));
    }
    await run(audio.perform({ effect_kind: "pcm-playback-drain", placement_id: "buffered", render_profile: PCM_RENDER_PROFILE }, controller.signal));
    return { schedules, ticks, peak, stalled };
  } finally { controller.abort(); await audio.close(); timer.close(); }
}
test("ordinary recurring timer + admitted PCM survives 1000 blocks, sustained work and a finite 160ms late callback", async () => {
  await assert.rejects(pacedBuffer(false, false), /render-clock underrun/);
  const actual = await pacedBuffer(true, true);
  assert.equal(actual.schedules.length, 1000);
  assert.equal(actual.ticks.length, 1000);
  assert.equal(actual.stalled, true);
  assert.ok(actual.peak <= 6);
  assert.ok(actual.ticks.every((t, i) => i === 0 || t >= actual.ticks[i-1]));
  for (let i = 1; i < actual.schedules.length; i++) {
    const prior = actual.schedules[i-1], next = actual.schedules[i];
    assert.ok(Math.abs(next.when - prior.when - prior.duration) < 1e-8);
    assert.ok(next.when + next.duration - next.scheduledAt <= 0.465);
  }
});
