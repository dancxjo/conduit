import { writeFile } from "node:fs/promises";
// Playback proof for the exact saved maker export. The harness owns only
// the document and observations. Real Wasm and browser Host own the Play.
import { expect } from "@playwright/test";

export async function playSavedInstrument(page, info, source) {
  const wasm = process.env.CONDUIT_BROWSER_RUNTIME_WASM ??
    "target/wasm32-unknown-unknown/release/conduit_browser_runtime.wasm";
  await page.route("http://localhost/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/") return route.fulfill({ contentType: "text/html",
      body: "<button>Enable test playback</button><main></main>" });
    if (path === "/runtime.wasm") return route.fulfill({ contentType: "application/wasm", path: wasm });
    if (!/^\/[a-z0-9-]+\.mjs$/.test(path)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", path: "targets/browser/host/assets" + path });
  });
  await page.goto("http://localhost/");
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Performance.enable");
  const taskSeconds = async () => (await cdp.send("Performance.getMetrics")).metrics
    .find(metric => metric.name === "TaskDuration").value;
  await page.evaluate(async source => {
    const { initializeBrowserHost } = await import("/browser-host-membership.mjs");
    const { bindBrowserRuntimeBridge } = await import("/browser-runtime-bridge.mjs");
    const { acquireBrowserBodyHost } = await import("/browser-body-host.mjs");
    const bytes = new Uint8Array(await (await fetch("/runtime.wasm")).arrayBuffer());
    const { runtime: api, hostId: host, bootId: boot, membership } =
      await initializeBrowserHost(bytes, { durable: false });
    const bridge = bindBrowserRuntimeBridge(api, { context: "Patchbay instrument proof" });
    const check = ({ status, outputJson }) => {
      if (status < 0) throw new Error(outputJson?.message ?? `Runtime refusal ${status}`);
      return outputJson;
    };
    const inventory = check(bridge.crecheReviewedInventory(source));
    if (inventory.plots.length !== 1) throw new Error("Expected one saved instrument");
    const { source_document_id, checked_plot_id } = inventory.plots[0];
    check(bridge.crecheAdmitSourceInteraction(source, 1n));
    check(bridge.crecheBirth({ host, boot, friendlyName: "Studio", initialPlots: [], source, sequence: 2n }));
    const encoder = new TextEncoder();
    check(bridge.crecheAttachHere(encoder.encode(host), encoder.encode(boot), 3n));
    const request = (action, fields) => check(bridge.workspaceRequest({ action, ...fields }));
    const here = { host_id: host, boot_id: boot };
    request("Arrive", { advertisement: membership.advertisement() });
    request("ChangeWorkset", { ...here, edit: "Install", plot: { source_document_id, checked_plot_id },
      source, expected_revision: 0 });
    const run = async () => {
      const begin = performance.now();
      const proposal = request("Propose", { ...here, source, joined_lines: [], browser_audio_authority: true });
      const root = document.querySelector("main");
      const adapter = acquireBrowserBodyHost({ api, hostId: host, bootId: boot, proposal,
        inputTarget: root, outputRoot: root });
      const original = AudioBufferSourceNode.prototype.start;
      const blocks = [];
      // Retain a two-second pre-gain digital excerpt, never a microphone recording.
      const excerpt = [];
      const connected = new Set();
      let highWater = 0, complete;
      const observed = new Promise(resolve => { complete = resolve; });
      AudioBufferSourceNode.prototype.start = function(when) {
        const buffer = this.buffer;
        const sample = buffer.getChannelData(0);
        if (blocks.length < 48) excerpt.push(Array.from(sample));
        let peak = 0;
        for (const value of sample) peak = Math.max(peak, Math.abs(value));
        const entry = { when, scheduledAt: this.context.currentTime, frames: buffer.length,
          channels: buffer.numberOfChannels, rate: buffer.sampleRate, peak, elapsed: performance.now() - begin };
        const result = original.call(this, when);
        // Observe the same disconnect that retires a source on completion
        // or cancellation. An ended notification may arrive after retirement.
        const disconnect = this.disconnect;
        this.disconnect = function(...args) {
          const result = disconnect.apply(this, args);
          if (!args.length) connected.delete(this);
          return result;
        };
        connected.add(this);
        highWater = Math.max(highWater, connected.size);
        blocks.push(entry);
        if (blocks.length === 1443) complete();
        return result;
      };
      try {
        const started = adapter.start(1);
        request("Started", { ...here, play: started.play, wake_at_start: started.wake_at_start });
        const running = adapter.run();
        await Promise.race([observed, running]);
        const { receipt } = adapter.close();
        await running;
        request("Lull", { ...here, terminated_play: started.play });
        return { blocks, excerpt, highWater, connectedAfterStop: connected.size, source_document_id, checked_plot_id, play: started.play,
          terminal: receipt.disposition, placements: proposal.plan.plots[0].plan.fragments.flatMap(
            fragment => fragment.placements.map(({ placement_id, implementation_id }) => ({ placement_id, implementation_id }))) };
      } finally {
        adapter.close();
        AudioBufferSourceNode.prototype.start = original;
      }
    };
    document.querySelector("button").onclick = () => { window.instrumentRun = run(); };
  }, source);
  const before = await taskSeconds();
  await page.getByRole("button", { name: "Enable test playback" }).click();
  const result = await page.evaluate(() => window.instrumentRun);
  result.rendererTaskSeconds = (await taskSeconds()) - before;
  await cdp.detach();
  const { blocks } = result;
  const samples = result.excerpt.flat();
  delete result.excerpt;
  const wav = Buffer.alloc(44 + samples.length * 2);
  wav.write("RIFF"); wav.writeUInt32LE(wav.length - 8, 4); wav.write("WAVEfmt ", 8);
  wav.writeUInt32LE(16, 16); wav.writeUInt16LE(1, 20); wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(48000, 24); wav.writeUInt32LE(96000, 28);
  wav.writeUInt16LE(2, 32); wav.writeUInt16LE(16, 34); wav.write("data", 36);
  wav.writeUInt32LE(samples.length * 2, 40);
  samples.forEach((value, index) => wav.writeInt16LE(Math.round(value * 32768), 44 + index * 2));
  const audio = info.outputPath("instrument-pre-gain.wav");
  await writeFile(audio, wav);
  await info.attach("instrument-pre-gain.wav", { path: audio, contentType: "audio/wav" });
  const gaps = blocks.slice(1).filter((block, index) =>
    Math.abs(block.when - blocks[index].when - blocks[index].frames / blocks[index].rate) > 1 / 48000);
  result.schedulingGaps = gaps.length;
  result.minimumLeadMs = Math.min(...blocks.map(({ when, scheduledAt }) => (when - scheduledAt) * 1000));
  const path = info.outputPath("instrument-schedule.json");
  await writeFile(path, JSON.stringify(result));
  await info.attach("instrument-schedule.json", { path, contentType: "application/json" });
  expect(result.terminal).toBe("cancelled");
  expect(result.highWater).toBe(2);
  expect(result.connectedAfterStop).toBe(0);
  expect(blocks).toHaveLength(1443);
  expect(blocks.every(block => block.rate === 48000 && block.frames === 2000 &&
    block.channels === 1 && block.peak > 0 && block.peak <= 1)).toBe(true);
  expect(result.schedulingGaps).toBe(0);
  expect(result.placements.filter(p => p.implementation_id === "browser/kernel-audio-low-pass-q14@1")).toHaveLength(2);
}
