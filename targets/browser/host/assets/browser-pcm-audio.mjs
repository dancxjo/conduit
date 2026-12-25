import { BrowserHostEffectRefusal } from "./browser-plot-effects.mjs";

export const PCM_CAPTURE_RESOURCE = "conduit.resource/browser-microphone-turn@1";
export const PCM_CAPTURE_POOL = "browser/microphone-turn";
export const PCM_PLAY_RESOURCE = "conduit.resource/browser-audio-output@1";
export const PCM_PLAY_POOL = "browser/audio-output";
export const PCM_RENDER_RESOURCE = "conduit.resource/browser-audio-render-buffer@1";
export const PCM_RENDER_POOL = "browser/audio-render-buffer";
export const PCM_RENDER_BYTES = 98304;
export const PCM_RENDER_PROFILE = "browser/pcm-render-buffer-six@1";
const BUFFERED_SOURCES = 6, STARTUP_SECONDS = 0.210, MAXIMUM_HORIZON = 0.465;
const bufferedImplementation = "browser/webaudio-buffered-continuous-pcm@1";

export function selectedPcmRenderPlacement(placements) {
  const candidates = placements.filter(p => p.implementation_id === bufferedImplementation ||
    p.resources?.some(r => r.class_id === PCM_RENDER_RESOURCE));
  if (!candidates.length) return null;
  const [p] = candidates;
  if (candidates.length !== 1 || p.kind_id !== "audio/buffered-continuous-play" ||
      p.capability_id !== bufferedImplementation || p.implementation_id !== bufferedImplementation ||
      p.execution_profile_id !== PCM_RENDER_PROFILE ||
      p.artifact_id !== "conduit-browser-runtime/pcm-render-buffer-six@1" ||
      typeof p.placement_id !== "string" || !p.placement_id ||
      p.resources.filter(r => [PCM_PLAY_RESOURCE, PCM_RENDER_RESOURCE].includes(r.class_id)).length !== 2 ||
      p.resources.some(r => [PCM_PLAY_RESOURCE, PCM_RENDER_RESOURCE].includes(r.class_id) &&
        (r.protected != null || r.compute != null || r.content != null)) ||
      p.resources.filter(r => r.class_id === PCM_PLAY_RESOURCE && r.pool_id === PCM_PLAY_POOL && r.units === 1).length !== 1 ||
      p.resources.filter(r => r.class_id === PCM_RENDER_RESOURCE && r.pool_id === PCM_RENDER_POOL && r.units === PCM_RENDER_BYTES).length !== 1) {
    throw new Error("browser render buffer differs from its exact selected resource");
  }
  return p.placement_id;
}

const HEADER_BYTES = 29;
const MAXIMUM_FRAME_BYTES = 65_536;
const MAXIMUM_FRAMES = 2_048;
const MAXIMUM_TURN_MILLIS = 15_000;
const MAXIMUM_CAPTURE_BLOCKS = 8_191;
const MAXIMUM_SAFE_GAIN_MILLIONTHS = 50_000;

const refuse = (disposition, detail, message) => {
  throw new BrowserHostEffectRefusal(disposition, detail, message);
};

function encodeS16Frame({ bytes, sampleRate, channels, frames, clockId, startFrame }) {
  if (!(bytes instanceof Uint8Array) || bytes.length !== frames * channels * 2 ||
      !Number.isInteger(sampleRate) || sampleRate < 8_000 || sampleRate > 192_000 ||
      ![1, 2].includes(channels) || !Number.isInteger(frames) || frames < 1 ||
      frames > MAXIMUM_FRAMES || bytes.length > MAXIMUM_FRAME_BYTES ||
      typeof clockId !== "bigint" || clockId < 1n || typeof startFrame !== "bigint") {
    throw new Error("browser microphone produced PCM outside the admitted profile");
  }
  const encoded = new Uint8Array(HEADER_BYTES + bytes.length);
  const view = new DataView(encoded.buffer);
  encoded[0] = 0;
  view.setUint32(1, sampleRate, true);
  encoded[5] = channels - 1;
  view.setUint16(6, frames, true);
  view.setBigUint64(8, clockId, true);
  view.setBigUint64(16, startFrame, true);
  encoded[24] = 0;
  view.setUint32(25, bytes.length, true);
  encoded.set(bytes, HEADER_BYTES);
  return encoded;
}

function decodeFrame(encoded) {
  if (!(encoded instanceof Uint8Array) || encoded.length < HEADER_BYTES) {
    throw new Error("browser playback received malformed PCM");
  }
  const view = new DataView(encoded.buffer, encoded.byteOffset, encoded.byteLength);
  const representation = encoded[0];
  const sampleRate = view.getUint32(1, true);
  const channels = encoded[5] + 1;
  const frames = view.getUint16(6, true);
  const payloadBytes = view.getUint32(25, true);
  const bytesPerSample = [2, 3, 4][representation];
  if (!bytesPerSample || ![1, 2].includes(channels) || sampleRate < 8_000 ||
      sampleRate > 192_000 || frames < 1 || frames > MAXIMUM_FRAMES ||
      payloadBytes !== frames * channels * bytesPerSample ||
      encoded.length !== HEADER_BYTES + payloadBytes || encoded[24] > 1) {
    throw new Error("browser playback received PCM outside the admitted profile");
  }
  return { representation, sampleRate, channels, frames, clockId: view.getBigUint64(8, true), startFrame: view.getBigUint64(16, true), payload: encoded.subarray(HEADER_BYTES) };
}

function sample(frame, view, index) {
  const offset = index * [2, 3, 4][frame.representation];
  if (frame.representation === 0) return view.getInt16(offset, true) / 32768;
  if (frame.representation === 1) {
    let value = frame.payload[offset] | frame.payload[offset + 1] << 8 | frame.payload[offset + 2] << 16;
    if (value & 0x800000) value |= 0xff000000;
    return value / 8388608;
  }
  const value = view.getFloat32(offset, true);
  if (!Number.isFinite(value)) throw new Error("browser playback received non-finite PCM");
  return Math.max(-1, Math.min(1, value));
}

function randomClock(window) {
  const bytes = new Uint8Array(8);
  window.crypto.getRandomValues(bytes);
  let value = new DataView(bytes.buffer).getBigUint64(0, true);
  if (value === 0n) value = 1n;
  return value;
}

export function acquireBrowserPcmAudio({
  window,
  pushToTalkTarget,
  mediaDevices = window.navigator.mediaDevices,
  TrackProcessor = window.MediaStreamTrackProcessor,
  AudioContext = window.AudioContext,
  maximumCaptureBlocks = MAXIMUM_CAPTURE_BLOCKS,
  renderPlacement = null,
}) {
  if (!window || !pushToTalkTarget?.isConnected) throw new Error("push-to-talk control is unavailable");
  if (!Number.isInteger(maximumCaptureBlocks) || maximumCaptureBlocks < 1 ||
      maximumCaptureBlocks > MAXIMUM_CAPTURE_BLOCKS) throw new Error("capture block bound is invalid");
  let closed = false, pressed = false, waiter = null, capture = null, context = null, playbackTail = 0;
  const playback = [];
  const buffered = renderPlacement !== null;
  const maximumSources = buffered ? BUFFERED_SOURCES : 2;
  let stream = null;
  const requireProfile = effect => {
    if (buffered ? effect.render_profile !== PCM_RENDER_PROFILE || effect.placement_id !== renderPlacement
      : effect.render_profile !== undefined) throw new Error("PCM effect differs from its selected render profile");
  };
  const setPressed = value => {
    pressed = value;
    if (value && waiter) { const resolve = waiter; waiter = null; resolve(); }
    if (!value && capture) capture.stopped = true;
  };
  const down = event => { event.preventDefault(); setPressed(true); };
  const up = event => { event.preventDefault(); setPressed(false); };
  pushToTalkTarget.addEventListener("pointerdown", down);
  pushToTalkTarget.addEventListener("pointerup", up);
  pushToTalkTarget.addEventListener("pointercancel", up);
  pushToTalkTarget.addEventListener("lostpointercapture", up);

  const awaitPress = signal => new Promise((resolve, reject) => {
    if (pressed) return resolve();
    const abort = () => { waiter = null; reject(new Error("browser microphone capture cancelled")); };
    waiter = () => { signal.removeEventListener("abort", abort); resolve(); };
    signal.addEventListener("abort", abort, { once: true });
    if (signal.aborted) abort();
  });

  const stopCapture = async () => {
    const current = capture;
    capture = null;
    if (!current) return;
    window.clearTimeout(current.deadline);
    await current.reader.cancel().catch(() => {});
    for (const track of current.stream.getTracks()) track.stop();
  };

  async function startCapture(signal) {
    await awaitPress(signal);
    if (!mediaDevices?.getUserMedia || !TrackProcessor) refuse("failed", 10, "PCM microphone capture is unavailable");
    let stream;
    try {
      stream = await mediaDevices.getUserMedia({ video: false, audio: {
        sampleRate: { min: 8_000, max: 48_000 }, channelCount: { max: 2 },
        echoCancellation: true, noiseSuppression: true,
      } });
    } catch (error) {
      const denied = error?.name === "NotAllowedError" || error?.name === "SecurityError";
      refuse(denied ? "denied" : "failed", denied ? 11 : 12, `Microphone acquisition ${denied ? "denied" : "failed"}`);
    }
    const track = stream.getAudioTracks()[0];
    if (!track) { stream.getTracks().forEach(item => item.stop()); refuse("failed", 13, "Microphone has no audio track"); }
    const reader = new TrackProcessor({ track }).readable.getReader();
    capture = {
      stream, reader, stopped: !pressed, clockId: randomClock(window), startFrame: 0n,
      blocks: 0,
      deadline: window.setTimeout(() => { if (capture) capture.stopped = true; }, MAXIMUM_TURN_MILLIS),
    };
  }

  async function captureFrame(signal) {
    if (closed) throw new Error("browser PCM audio is closed");
    if (!capture) await startCapture(signal);
    if (capture.stopped || capture.blocks >= maximumCaptureBlocks || signal.aborted) {
      await stopCapture(); return undefined;
    }
    const current = capture;
    const { value, done } = await current.reader.read();
    if (done || !value) { await stopCapture(); refuse("failed", 14, "Microphone track ended"); }
    try {
      const frames = value.numberOfFrames;
      const channels = value.numberOfChannels;
      const options = { planeIndex: 0, format: "s16" };
      const size = value.allocationSize(options);
      if (size > MAXIMUM_FRAME_BYTES) throw new Error("microphone PCM block exceeds bound");
      const bytes = new Uint8Array(size);
      await value.copyTo(bytes, options);
      const encoded = encodeS16Frame({ bytes, sampleRate: value.sampleRate, channels, frames,
        clockId: current.clockId, startFrame: current.startFrame });
      current.startFrame += BigInt(frames);
      current.blocks += 1;
      return encoded;
    } finally {
      value.close();
    }
  }

  async function play(effect, signal) {
    requireProfile(effect);
    if (closed || typeof effect.frame_hex !== "string" || effect.frame_hex.length % 2 ||
        effect.frame_hex.length > (HEADER_BYTES + MAXIMUM_FRAME_BYTES) * 2 ||
        !Number.isInteger(effect.maximum_gain_millionths) ||
        effect.maximum_gain_millionths < 1 || effect.maximum_gain_millionths > MAXIMUM_SAFE_GAIN_MILLIONTHS) {
      throw new Error("browser PCM playback effect exceeds its admitted envelope");
    }
    const encoded = new Uint8Array(effect.frame_hex.length / 2);
    for (let index = 0; index < encoded.length; index += 1) {
      const value = Number.parseInt(effect.frame_hex.slice(index * 2, index * 2 + 2), 16);
      if (!Number.isInteger(value)) throw new Error("browser PCM playback effect is not hex");
      encoded[index] = value;
    }
    const frame = decodeFrame(encoded);
    if (buffered && (frame.frames * 1000 < frame.sampleRate * 40 ||
      frame.frames * 1000 > frame.sampleRate * 42 || frame.clockId === 0n ||
      (stream && (stream.clockId !== frame.clockId || stream.rate !== frame.sampleRate ||
        stream.channels !== frame.channels || stream.next !== frame.startFrame)))) {
      refuse("failed", 24, "PCM block does not preserve the admitted buffered stream");
    }
    if (!context) {
      if (typeof AudioContext !== "function") refuse("failed", 20, "Audio output is unavailable");
      try { context = new AudioContext({ sampleRate: frame.sampleRate }); }
      catch { refuse("failed", 21, "Audio output could not be opened"); }
    }
    try { if (context.state === "suspended") await context.resume(); }
    catch { refuse("denied", 22, "Audio output was denied"); }
    if (context.state !== "running") refuse("denied", 23, "Audio output is not running");
    if (playback.length >= maximumSources) throw new Error("browser PCM playback queue is full");
    const decodedBytes = frame.frames * frame.channels * 4;
    if (buffered && playback.reduce((total, item) => total + item.bytes, decodedBytes) > PCM_RENDER_BYTES) {
      refuse("failed", 25, "PCM render buffer reservation exhausted");
    }
    const view = new DataView(frame.payload.buffer, frame.payload.byteOffset, frame.payload.byteLength);
    const buffer = context.createBuffer(frame.channels, frame.frames, frame.sampleRate);
    for (let channel = 0; channel < frame.channels; channel += 1) {
      const output = buffer.getChannelData(channel);
      for (let index = 0; index < frame.frames; index += 1) {
        output[index] = sample(frame, view, index * frame.channels + channel);
      }
    }
    if (signal.aborted) throw new Error("browser PCM playback cancelled");
    const source = context.createBufferSource();
    const gain = context.createGain();
    gain.gain.value = effect.maximum_gain_millionths / 1_000_000;
    source.buffer = buffer;
    source.connect(gain); gain.connect(context.destination);

    const now = context.currentTime;
    if (buffered && stream && now > playbackTail) { source.disconnect(); gain.disconnect(); refuse("failed", 26, "PCM render-clock underrun"); }
    const start = buffered ? (stream ? playbackTail : now + STARTUP_SECONDS)
      : Math.max(now + (playback.length === 0 ? buffer.duration : 0), playbackTail);
    if (buffered && start + buffer.duration - now > MAXIMUM_HORIZON) {
      source.disconnect(); gain.disconnect(); refuse("failed", 25, "PCM render horizon exhausted");
    }
    let complete;
    const entry = { source, bytes: decodedBytes, ended: new Promise(resolve => { complete = resolve; }), stop: null };
    let finished = false;
    const finish = () => {
      if (finished) return;
      finished = true;
      signal.removeEventListener("abort", abort);
      source.disconnect(); gain.disconnect();
      const index = playback.indexOf(entry);
      if (index >= 0) playback.splice(index, 1);
      if (!buffered && playback.length === 0) playbackTail = context.currentTime;
      complete();
    };
    const abort = () => { try { source.stop(); } finally { finish(); } };
    entry.stop = abort;
    source.addEventListener("ended", finish, { once: true });
    signal.addEventListener("abort", abort, { once: true });
    playback.push(entry);
    if (!buffered) playbackTail = start + buffer.duration;
    try { source.start(start); } catch (error) { finish(); throw error; }
    if (buffered) playbackTail = start + buffer.duration;
    if (buffered) stream = { clockId: frame.clockId, rate: frame.sampleRate,
      channels: frame.channels, next: frame.startFrame + BigInt(frame.frames) };
    // One serialized HostCall credit acknowledges scheduling, never audible
    // completion. At capacity it waits for the oldest source to retire.
    if (playback.length === maximumSources) await Promise.race([playback[0].ended, entry.ended]);
    if (signal.aborted) throw new Error("browser PCM playback cancelled");
  }

  async function drainPlayback(signal) {
    if (signal.aborted) throw new Error("browser PCM playback cancelled");
    const abort = () => { for (const entry of [...playback]) entry.stop(); };
    signal.addEventListener("abort", abort, { once: true });
    try {
      await Promise.all(playback.map(entry => entry.ended));
      if (signal.aborted) throw new Error("browser PCM playback cancelled");
    } finally { signal.removeEventListener("abort", abort); }
  }

  async function perform(effect, signal) {
    if (effect.effect_kind === "audio-capture") return captureFrame(signal);
    if (effect.effect_kind === "pcm-playback") return play(effect, signal);
    if (effect.effect_kind === "pcm-playback-drain") { requireProfile(effect); return drainPlayback(signal); }
    throw new Error("unsupported browser PCM audio effect");
  }

  async function close() {
    if (closed) return;
    closed = true; setPressed(false);
    pushToTalkTarget.removeEventListener("pointerdown", down);
    pushToTalkTarget.removeEventListener("pointerup", up);
    pushToTalkTarget.removeEventListener("pointercancel", up);
    pushToTalkTarget.removeEventListener("lostpointercapture", up);
    for (const entry of [...playback]) entry.stop();
    await stopCapture();
    await context?.close();
  }

  // One serialized HostCall; opt-in profile reserves extra render storage.
  return Object.freeze({ capacity: Object.freeze({ capture: 1, playback: 1, ...(buffered ? { renderBytes: PCM_RENDER_BYTES } : {}) }), perform, close });
}
