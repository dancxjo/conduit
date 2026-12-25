// Explicit, temporary Workspace playback. The editor keeps its own saved
// document. The browser Host owns all scheduling, PCM and cancellation.
import { initializeBrowserHost } from "./browser-host-membership.mjs";
import { bindBrowserRuntimeBridge } from "./browser-runtime-bridge.mjs";
import { acquireBrowserBodyHost } from "./browser-body-host.mjs";

const playbackResources = new Set([
  "conduit.resource/runtime-memory@1", "conduit.resource/timer-slot@1",
  "conduit.resource/monotonic-millisecond-timer-slot@1", "conduit.resource/browser-audio-output@1",
  "conduit.resource/browser-audio-render-buffer@1",
]);

function checked(result) {
  if (result.status < 0) throw new Error(result.outputJson?.message ?? `Browser playback refused (${result.status})`);
  return result.outputJson;
}

export async function audition({ bytes, saved, basis, current, finished, observe }) {
  const { source, entry } = await saved(basis);
  const host = await initializeBrowserHost(bytes, { durable: false });
  if (!current()) throw new Error("The Plot changed before playback");
  const { runtime: api, hostId, bootId } = host;
  const bridge = bindBrowserRuntimeBridge(api, { context: "Patchbay playback" });
  const inventory = checked(bridge.crecheReviewedInventory(source));
  const { source_document_id, checked_plot_id, expanded_plot_id } = basis;
  const plot = { source_document_id, checked_plot_id };
  const selected = inventory.plots.find(item => item.name === entry &&
    item.source_document_id === source_document_id && item.checked_plot_id === checked_plot_id);
  if (!selected) throw new Error("The browser did not check the same saved Plot");

  // Installation is independent of granting an output for this one Wake.
  checked(bridge.crecheAdmitSourceInteraction(source, 1n));
  checked(bridge.crecheBirth({ host: hostId, boot: bootId, friendlyName: "Patchbay preview",
    initialPlots: [], source, sequence: 2n }));
  const encoder = new TextEncoder();
  checked(bridge.crecheAttachHere(encoder.encode(hostId), encoder.encode(bootId), 3n));
  const request = (action, fields) => checked(bridge.workspaceRequest({ action, ...fields }));
  const here = { host_id: hostId, boot_id: bootId };
  request("Arrive", { advertisement: host.membership.advertisement() });
  request("ChangeWorkset", { ...here, edit: "Install", plot, source, expected_revision: 0 });
  const proposal = request("Propose", { ...here, source, joined_lines: [], browser_audio_authority: "output-only" });
  const plan = proposal.plan.plots[0]?.plan;
  if (proposal.plan.plots.length !== 1 || plan?.expanded_plot_id !== expanded_plot_id ||
      plan.checked_plot_id !== checked_plot_id || plan.source_document_id !== source_document_id) {
    throw new Error("Playback Plan does not match this expanded Plot");
  }
  const resources = plan.fragments.flatMap(fragment => fragment.placements.flatMap(p => p.resources));
  if (!resources.some(resource => resource.class_id === "conduit.resource/browser-audio-output@1") ||
      resources.some(resource => !playbackResources.has(resource.class_id))) {
    throw new Error("Preview supports audio output, memory and timers only");
  }
  const evidence = {
    ...plot, expanded_plot_id, plan_id: plan.plan_id,
    placements: plan.fragments.flatMap(fragment => fragment.placements.map(
      ({ placement_id, implementation_id }) => ({ placement_id, implementation_id }))),
  };
  const root = document.createElement("div");
  root.hidden = true;
  document.body.append(root);
  let adapter, started, closed = false;
  function stop() {
    if (closed) return;
    closed = true;
    try {
      const receipt = adapter?.close()?.receipt;
      if (started) {
        if (receipt?.active_play_id !== started.play.active_play_id ||
            !["completed", "cancelled", "failed"].includes(receipt.disposition)) {
          throw new Error("Playback ended without a matching terminal receipt");
        }
        request("Lull", { ...here, terminated_play: started.play });
        observe({ ...evidence, play: started.play, terminal: receipt.disposition,
          terminal_sign_id: receipt.terminal_sign_id, timer_completions: receipt.timer_completions });
        return receipt;
      }
    } finally { root.remove(); }
  }
  try {
    adapter = acquireBrowserBodyHost({ api, hostId, bootId, proposal, inputTarget: root, outputRoot: root });
    started = adapter.start(proposal.wake.wake_sequence);
    request("Started", { ...here, play: started.play, wake_at_start: started.wake_at_start });
    observe({ ...evidence, play: started.play, terminal: null });
    const running = adapter.run();
    const settle = error => {
      if (closed) return;
      try {
        const receipt = stop();
        finished(error ?? (receipt.disposition === "completed" ? null : new Error(`Playback ${receipt.disposition}`)));
      } catch (failure) { finished(failure); }
    };
    running.then(() => settle(null), settle);
    return { stop, play: started.play };
  } catch (error) {
    stop();
    throw error;
  }
}
