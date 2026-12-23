import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";

const cases = [
  ["morse-network", { keys: "a", faceKind: "face/indicator", morseSegments: true }],
  ["memory-lantern", { keys: "", editor: true, text: "ready" }],
  ["desk-telegraph", { keys: "calling\n", faceKind: "face/text", text: "calling" }],
  ["night-radio", { keys: "night report\n", faceKind: "face/text", text: "night report" }],
  ["little-seismograph", {
    keys: "",
    faceKind: "face/measurement-plot",
    text: "plot 1 samples · 0 omitted",
  }],
];
const selectedCases = new Set(JSON.parse(process.env.CONDUIT_PLOT_CASES_JSON ?? "null") ?? cases.map(([slug]) => `reviewed plot ${slug} runs browser-safe`));

for (const [slug, expected] of cases) {
  const caseName = `reviewed plot ${slug} runs browser-safe`;
  test(caseName, async ({ page }) => {
    test.skip(!selectedCases.has(caseName), "not selected by the admitted plot batch");
    try {
      const source = await readFile(`plots/${slug}/main.conduit`, "utf8");
      await page.goto("/");
      const evidence = await page.evaluate(async ({ source, slug, expected }) => {
      const response = await fetch("/target/wasm32-unknown-unknown/release/conduit_browser_runtime.wasm");
      if (!response.ok) throw new Error(`browser runtime fetch failed: ${response.status}`);
      const { instance } = await WebAssembly.instantiate(await response.arrayBuffer(), {});
      const api = instance.exports;
      const encoder = new TextEncoder();
      const decoder = new TextDecoder();
      const read = () => JSON.parse(decoder.decode(new Uint8Array(
        api.memory.buffer,
        api.conduit_browser_plot_output_ptr(),
        api.conduit_browser_plot_output_len(),
      )));
      const sourceBytes = encoder.encode(source);
      const hostBytes = encoder.encode(`browser/conformance/${slug}`);
      const bootBytes = encoder.encode(`browser-boot/conformance/${slug}`);
      const inputPointer = api.conduit_browser_plot_input_ptr();
      new Uint8Array(api.memory.buffer, inputPointer, sourceBytes.length).set(sourceBytes);
      if (api.conduit_browser_plot_admit_source_interaction(sourceBytes.length, 1n) < 0) {
        throw new Error(`source interaction refused: ${JSON.stringify(read())}`);
      }
      const input = new Uint8Array(
        api.memory.buffer,
        inputPointer,
        hostBytes.length + bootBytes.length + sourceBytes.length,
      );
      input.set(hostBytes);
      input.set(bootBytes, hostBytes.length);
      input.set(sourceBytes, hostBytes.length + bootBytes.length);
      if (api.conduit_browser_plot_start(hostBytes.length, bootBytes.length, sourceBytes.length, 1n) < 0) {
        throw new Error(`Plot start refused: ${JSON.stringify(read())}`);
      }
      let progress = read();
      const playId = progress.active_play_id;
      let effect = null;
      const keys = [...expected.keys];
      const keyBytes = (key) => {
        if (key === "\n") return new Uint8Array([0x28, 0, 0]);
        if (key === " ") return new Uint8Array([0x2c, 0, 0]);
        const usage = key.codePointAt(0) - "a".codePointAt(0) + 0x04;
        if (usage < 0x04 || usage > 0x1d) throw new Error(`unsupported scripted key ${key}`);
        return new Uint8Array([usage, 0, 0]);
      };
      for (let step = 0; step < 128 && !effect; step += 1) {
        if (!progress.effect_kind) {
          if (progress.disposition !== "waiting") throw new Error(`Play stopped before manifestation: ${JSON.stringify(progress)}`);
          if (api.conduit_browser_plot_poll_effect() < 0) throw new Error("effect poll refused");
          progress = read();
          continue;
        }
        let output = new Uint8Array();
        if (progress.effect_kind === "body-document") {
          // Runner fixture only. Workspace continuity exercises the IndexedDB Back.
          if (progress.request_sequence === 0 && progress.candidate_hex === null) output = new Uint8Array(8);
          else if (progress.request_sequence === 1) {
            output = Uint8Array.from(progress.candidate_hex.match(/../g), pair => Number.parseInt(pair, 16));
            if (new DataView(output.buffer).getBigUint64(0, true) !== 1n || decoder.decode(output.slice(8)) !== expected.text) {
              throw new Error("unexpected document publication");
            }
          } else throw new Error("unexpected document request");
        } else if (progress.effect_kind === "text-editor") {
          if (progress.editor.text === expected.text) { effect = progress; break; }
          const inserted = encoder.encode(expected.text);
          output = new Uint8Array(16 + inserted.length);
          const header = new DataView(output.buffer);
          header.setBigUint64(0, BigInt(progress.editor.revision), true);
          header.setUint32(8, 0, true);
          header.setUint32(12, Array.from(progress.editor.text).length, true);
          output.set(inserted, 16);
        } else if (progress.effect_kind === "key-event") {
          const key = keys.shift();
          if (key === undefined) {
            if (api.conduit_browser_plot_poll_effect() < 0) throw new Error("effect poll refused while face was pending");
            progress = read();
            continue;
          }
          output = keyBytes(key);
        } else if (progress.effect_kind === "saved-choice") {
          // This runner-conformance fixture supplies the authored initial identity.
          // The dedicated live keymap proof establishes the actual saved selector.
          output = encoder.encode(progress.choice.initial);
        } else if (progress.effect_kind === "manifestation") {
          const matches = expected.text
            ? progress.text === expected.text
            : progress.segments?.length > 0;
          if (matches) effect = progress;
        } else {
          throw new Error(`unexpected browser Host effect ${progress.effect_kind}`);
        }
        const play = encoder.encode(progress.active_play_id);
        const placement = encoder.encode(progress.placement_id);
        const bytes = new Uint8Array(api.memory.buffer, api.conduit_browser_plot_input_ptr(), play.length + placement.length + output.length);
        bytes.set(play);
        bytes.set(placement, play.length);
        bytes.set(output, play.length + placement.length);
        if (api.conduit_browser_plot_complete_effect(play.length, placement.length, progress.request_sequence ?? progress.observation_sequence, output.length) < 0) {
          throw new Error(`effect completion refused: ${JSON.stringify(read())}`);
        }
        progress = read();
      }
      if (!effect) throw new Error("bounded browser drive did not reach a manifestation");
      if (api.conduit_browser_plot_cancel() < 0) throw new Error(`Plot cancellation refused: ${JSON.stringify(read())}`);
      return { effect, receipt: read(), playId };
      }, { source, slug, expected });

      if (expected.editor) {
        expect(evidence.effect).toMatchObject({ effect_kind: "text-editor", editor: {revision:"1",text:expected.text} });
      } else {
        expect(evidence.effect).toMatchObject({ effect_kind: "manifestation", face_kind: expected.faceKind });
        if (expected.text) expect(evidence.effect.text).toBe(expected.text);
      }
      if (expected.morseSegments) {
        expect(evidence.effect.text).toBeNull();
        expect(evidence.effect.segments.length).toBeGreaterThan(0);
      }
      expect(evidence.receipt).toMatchObject({
        disposition: "cancelled",
        active_play_id: evidence.effect.active_play_id,
      });
      console.log(`CONDUIT_PLOT_EVIDENCE=${JSON.stringify({
        slug,
        status: "passed",
        plan_id: evidence.effect.plan_id,
        play_id: evidence.playId,
      })}`);
    } catch (error) {
      const reason = String(error?.message ?? error).slice(0, 2_000);
      const refused = reason.includes("Plot start refused:") || reason.includes("source interaction refused:");
      console.log(`CONDUIT_PLOT_EVIDENCE=${JSON.stringify({
        slug,
        status: refused ? "refused" : "failed",
        reason,
      })}`);
      throw error;
    }
  });
}
