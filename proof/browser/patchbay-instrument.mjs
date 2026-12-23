// Observe the installed maker controls and real Web Audio sources.
// The proof never starts a separate Body or issues a grant itself.
import { writeFile } from "node:fs/promises";
import { expect } from "@playwright/test";

export async function playSavedInstrument(page, info, basis) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Performance.enable");
  const taskSeconds = async () => (await cdp.send("Performance.getMetrics")).metrics
    .find(metric => metric.name === "TaskDuration").value;
  await expect(page.getByRole("button", { name: "Play saved audio", exact: true })).toBeEnabled();
  await page.evaluate(() => {
    let begin;
    document.querySelector('[data-maker-action="preview"]').addEventListener("click", () => { begin = performance.now(); }, { once: true, capture: true });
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
      if (blocks.length < 1443) blocks.push(entry);
      if (blocks.length === 1443) complete();
      return result;
    };
    window.previewMinute = {
      observed,
      read() {
        AudioBufferSourceNode.prototype.start = original;
        return { blocks, excerpt, highWater, connectedAfterStop: connected.size };
      },
    };
  });
  const before = await taskSeconds();
  await page.getByRole("button", { name: "Play saved audio", exact: true }).click();
  await expect(page.locator("#maker-status")).toContainText("Playing saved audio", { timeout: 15000 });
  await page.evaluate(() => window.previewMinute.observed);
  await page.getByRole("button", { name: "Stop audio", exact: true }).click();
  const result = await page.evaluate(() => ({
    ...window.previewMinute.read(),
    ...JSON.parse(document.querySelector("#audio-preview-evidence").textContent),
  }));
  expect(result.source_document_id).toBe(basis.source_document_id);
  expect(result.checked_plot_id).toBe(basis.checked_plot_id);
  expect(result.expanded_plot_id).toBe(basis.expanded_plot_id);
  expect(result.terminal_sign_id).toBeTruthy();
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
