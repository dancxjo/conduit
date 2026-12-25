import { openBrowserTextEditor } from "./browser-text-editor.mjs";
import { acquireBrowserAudioCue, AUDIO_CUE_RESOURCE, AUDIO_CUE_POOL } from "./browser-audio-cue.mjs";
import { acquireBrowserPcmAudio, PCM_CAPTURE_RESOURCE as CAPTURE, PCM_CAPTURE_POOL as CAP_POOL, PCM_PLAY_RESOURCE as PLAY, PCM_PLAY_POOL as PLAY_POOL, PCM_RENDER_RESOURCE as RENDER, PCM_RENDER_POOL as RENDER_POOL, PCM_RENDER_BYTES as RENDER_BYTES, selectedPcmRenderPlacement as selectRender } from "./browser-pcm-audio.mjs";
import { createBodyInputRouting } from "./browser-body-input.mjs";
import { openBrowserHumanInput } from "./browser-human-input.mjs";
import { BrowserHostEffectRefusal, createPitchTonePerformer, drainBrowserEffects } from "./browser-plot-effects.mjs";
import { openBrowserSavedChoice } from "./browser-saved-choice.mjs";
import { BrowserStorageRefusal } from "./browser-application-storage.mjs";
import { executeResourceStorageEffect, prepareStateScope, prepareStateSlot } from "./browser-resource-storage.mjs";
import { CIVIL_CLOCK_REPLY_BYTES, prepareBrowserCivilClockReply } from "./browser-civil-clock.mjs";
import { createBrowserMonotonicTimer as acquireClock } from "./browser-monotonic-timer.mjs";
import { manifestAmbientHome, manifestWallpaper, prepareBrowserWallpaperDeck, presentHomeShow, selectHomeMaskSlots } from "./browser-wallpaper-deck.mjs";
import { manifestApplicationView } from "./application-face.mjs";
import { bindBrowserRuntimeBridge } from "./browser-runtime-bridge.mjs";

const FACE = "conduit.resource/face-slot@1";
const INPUT = "conduit.resource/browser-window-input@1";
const TIMER = "conduit.resource/timer-slot@1";
const KEEP_STATE = "conduit.resource/body-state-slot@1";
const SAVED_CHOICE = "conduit.resource/saved-choice-slot@1";
const TEMPLATE = "conduit.resource/named-pattern-storage-slot@1";
const CLOCK = "conduit.resource/monotonic-millisecond-timer-slot@1";
const CIVIL_CLOCK = "conduit.resource/browser-civil-clock-slot@1";
const WALLPAPER = "conduit.resource/browser-wallpaper-slot@1";
const HOME_OBSERVATION = "browser/ambient-home-observation@1";
const WALLPAPER_CLOCK = "conduit.host/browser-wallpaper-clock@1";
const CIVIL_CLOCK_OPERATION = "conduit.host/browser-civil-clock@1";
const MEMORY = "conduit.resource/runtime-memory@1";
// The Rust scheduler prepares and checks this finite backing/scratch pool
// before start; the page owns its admission observation, not a second allocation.
const MEMORY_CAPACITY = 8 * 1024 * 1024;
const STEM = "conduit.resource/stem-provision@1";
const SNAPSHOT = "resource/snapshot@1";
const SNAPSHOT_PUBLISH = "conduit.host/resource-snapshot-publish@1";
const SNAPSHOT_READ = "conduit.host/resource-snapshot-read@1";
const pools = new Map([
  [AUDIO_CUE_RESOURCE, AUDIO_CUE_POOL],
  [CAPTURE, CAP_POOL], [PLAY, PLAY_POOL], [RENDER, RENDER_POOL],
  [CIVIL_CLOCK, "browser/civil-clock"],
  [WALLPAPER, "browser/wallpaper"],
  [MEMORY, "browser/runtime-memory"],
  [FACE, "browser/face"], [INPUT, "browser/window-input"],
  [KEEP_STATE, "browser/body-state"],
  [SAVED_CHOICE, "browser/saved-choice"], [TEMPLATE, "browser/named-pattern-storage"], [TIMER, "browser/timer"], [CLOCK, "browser/monotonic-millisecond-timer"],
]);

function readOutput(bridge) {
  return bridge.browserPlotReadOutputJson();
}

function refuseUnavailableExecutionLine(proposal, fragment) {
  const error = new Error("Body proposal selected an admitted host without a current execution Line");
  error.code = "ExecutionLineUnavailable";
  error.refusal = Object.freeze({
    schema: "conduit.body/wake-refusal@1",
    rejections: Object.freeze([Object.freeze({
      reason_code: "execution.line-unavailable",
      category: "Connectivity",
      stage: "Browser Host acquisition",
      resource: "remote-fragment-execution-line",
      required: 1,
      available: 0,
      host_id: proposal.authority_host_id,
      boot_id: proposal.authority_boot_id,
      plan_id: proposal.plan.plan_id,
      checked_plot_ids: proposal.plan.plots.map(({ plot }) => plot.checked_plot_id),
      selected_host_id: fragment.host_id,
      selected_boot_id: fragment.boot_id,
    })]),
  });
  throw error;
}

/** Acquire this page host's local resources before coordinator start admission.
 * The exact proposal is still only a proposal. No WASM Play is started here.
 * One owner per WASM instance prevents duplicate page-side resource ownership.
 */
const owners = new WeakSet();
/** Manifest the exact textual Face value and its optional end insertion cue.
 * The cue is decoration; it never enters retained text or owns edit state.
 */
export function manifestBrowserText(output, effect) {
  const dataLabel = effect.data_label;
  if (effect.insertion_caret === true) {
    output.dataset.insertionCaret = "end";
    const label = output.ownerDocument.createElement("span");
    label.dataset.textLabel = "";
    label.textContent = dataLabel ?? "";
    const value = output.ownerDocument.createElement("span");
    value.dataset.textValue = "";
    value.textContent = effect.text;
    const caret = output.ownerDocument.createElement("span");
    caret.dataset.textInsertionCaret = "";
    caret.setAttribute("aria-hidden", "true");
    output.replaceChildren(label, value, caret);
  } else {
    delete output.dataset.insertionCaret;
    output.textContent = typeof dataLabel === "string" ? `${dataLabel}: ${effect.text}` : effect.text;
  }
}

export async function prepareBrowserBodyHost(options) {
  const { proposal, hostId, bootId, externallyManagedPlanIds = [] } = options;
  const planned = proposal?.plan?.plots?.some(({ plan }) =>
    !externallyManagedPlanIds.includes(plan.plan_id) && plan.fragments.some(fragment =>
      fragment.host_id === hostId && fragment.boot_id === bootId
      && fragment.placements.some(placement =>
        placement.implementation_id === "browser/ambient-wallpaper@1"
        || placement.implementation_id === HOME_OBSERVATION)));
  if (!planned) return acquireBrowserBodyHost(options);

  const deadline = AbortSignal.timeout(15_000);
  let wallpaperDeck;
  try {
    wallpaperDeck = await prepareBrowserWallpaperDeck({
      fetch: globalThis.fetch.bind(globalThis),
      latestDate: new Date().toISOString().slice(0, 10),
      signal: deadline,
    });
  } catch (error) {
    if (!deadline.aborted) throw error;
    wallpaperDeck = { reason: "provider-unavailable" };
  }
  try {
    return acquireBrowserBodyHost({ ...options, wallpaperDeck });
  } catch (error) {
    wallpaperDeck.release?.();
    throw error;
  }
}

export function acquireBrowserBodyHost({ api, hostId, bootId, proposal: suppliedProposal, inputTarget, outputRoot, foregroundPlot,
  faceRootFor, onApplicationEvent, onPatchbayOwnerRequest, onPatchbayPublication, onTutorialPresenterRequest, stemProvider, storage, wallpaperDeck, externallyManagedPlanIds = [] }) {
  const proposal = structuredClone(suppliedProposal);
  const external = new Set(externallyManagedPlanIds);
  if (owners.has(api)) throw new Error("browser Body resources already acquired");
  if ([hostId, bootId].some(identity => typeof identity !== "string" || identity.length < 1 || identity.length > 256) ||
      proposal?.schema !== "conduit.body/execution-proposal@1" ||
      proposal.wake?.lifecycle !== "AwaitingPlan" || proposal.wake.plans.length !== 0 ||
      !Array.isArray(proposal.plan?.plots) || proposal.plan.plots.length < 1 || proposal.plan.plots.length > 16 ||
      !Array.isArray(externallyManagedPlanIds) || external.size !== externallyManagedPlanIds.length ||
      externallyManagedPlanIds.some(identity => typeof identity !== "string" || !identity) ||
      !outputRoot?.isConnected || !inputTarget?.isConnected) {
    throw new Error("invalid browser Body acquisition inputs");
  }
  const bridge = bindBrowserRuntimeBridge(api, { context: "browser Body host runtime" });
  if (api.conduit_browser_plot_human_machinery() < 0) throw new Error("browser machinery unavailable");
  const machinery = readOutput(bridge);
  const maximumPlacements = machinery?.limits?.maximum_gears;
  if (machinery.schema !== "conduit.browser/selected-human-machinery@1" || !Array.isArray(machinery.implementations) || machinery.implementations.length > 64 ||
      !Number.isSafeInteger(maximumPlacements) || maximumPlacements < 1) throw new Error("invalid browser machinery");
  const patchbayOwners = new Set(proposal.plan.plots.filter(part =>
    part.plan.fragments.some(fragment => fragment.placements.some(placement =>
      placement.kind_id === 'patchbay/accept-interaction' ||
      (placement.kind_id === 'application/retained' && placement.configuration?.some(entry =>
        entry.key === 'application' && entry.value?.Text === 'patchbay')))))
    .map(part => part.plot.checked_plot_id));
  const placements = [];
  const placementPlots = new Map();
  const matchedExternal = new Set();
  for (const plot of proposal.plan.plots) {
    if (external.has(plot.plan.plan_id)) {
      const local = plot.plan.fragments.filter(fragment => fragment.host_id === hostId && fragment.boot_id === bootId);
      if (plot.plan.fragments.length < 2 || local.length !== 1) {
        throw new Error("external Body Plot does not name one exact browser fragment");
      }
      matchedExternal.add(plot.plan.plan_id);
      continue;
    }
    if (plot.plan.fragments.length !== 1) throw new Error("distributed Body Plot requires an external manager");
    const fragment = plot.plan.fragments[0];
    if (fragment.host_id !== hostId || fragment.boot_id !== bootId || fragment.offer_generation !== 1) {
      refuseUnavailableExecutionLine({ ...proposal, authority_host_id: hostId, authority_boot_id: bootId }, fragment);
    }
    for (const placement of fragment.placements) {
      if (placementPlots.has(placement.placement_id)) throw new Error("duplicate browser Body placement identity");
      placementPlots.set(placement.placement_id, plot.plot?.checked_plot_id ?? plot.plan.checked_plot_id);
      placements.push(placement);
    }
    if (placements.length > maximumPlacements) throw new Error("browser Body placement bound exceeded");
  }
  const maskTopologies = proposal.plan.mask_topologies ?? [];
  const homeMasks = selectHomeMaskSlots(maskTopologies);
  if (!Array.isArray(maskTopologies) || maskTopologies.length > 16) throw new Error('browser Mask topology bound exceeded');
  const canonicalPatchbayOwners = new Set(maskTopologies
    .filter(topology => topology.face?.source_placement_id == null && patchbayOwners.has(topology.face?.plot?.checked_plot_id))
    .map(topology => topology.face.plot.checked_plot_id));
  for (const topology of maskTopologies) {
    if (canonicalPatchbayOwners.has(topology.face?.plot?.checked_plot_id) && typeof onPatchbayPublication !== 'function') {
      throw new Error('canonical Patchbay requires a selected browser Face renderer');
    }
    if (!Array.isArray(topology.chains) || topology.chains.length > 8) throw new Error('browser Mask chain bound exceeded');
    // Standby routes require replacement admission.
    for (const chain of topology.chains.slice(0, 1)) {
      if (chain.plan?.fragments?.length !== 1) throw new Error('browser Mask requires one exact local fragment');
      const fragment = chain.plan.fragments[0];
      if (fragment.host_id !== hostId || fragment.boot_id !== bootId || fragment.offer_generation !== 1) {
        throw new Error('browser Mask differs from the current Host');
      }
      for (const placement of fragment.placements) {
        if (placementPlots.has(placement.placement_id)) throw new Error('duplicate browser Body placement identity');
        placementPlots.set(placement.placement_id, topology.face?.plot?.checked_plot_id);
        placements.push(placement);
        if (placements.length > maximumPlacements) throw new Error('browser Body placement bound exceeded');
      }
    }
  }
  if (matchedExternal.size !== external.size) throw new Error("external Body Plot is absent from the proposal");
  if (!placements.length) throw new Error("browser Body requires at least one locally managed Plot");
  const renderPlacement = selectRender(placements);
  const demand = new Map();
  const stateSlots = new Map();
  const scope = prepareStateScope(api, hostId, bootId, proposal);
  const snapshotPlacements = new Map();
  let stemPlacement = null;
  const civilClocks = new Map();
  let wallpaperPlacement = null;
  for (const placement of placements) {
    if (!Array.isArray(placement.resources) || placement.resources.length > 64) throw new Error("browser resource binding bound exceeded");
    const home = placement.implementation_id === HOME_OBSERVATION;
    if (home && (placement.kind_id !== "ambient/resident-observation"
        || !placement.resources.some(resource => resource.class_id === WALLPAPER)
        || !placement.resources.some(resource => resource.class_id === CIVIL_CLOCK))) {
      throw new Error("Ambient Home requires both planned observation resources");
    }
    for (const resource of placement.resources) {
      if (resource.class_id === STEM) {
        if (stemPlacement || resource.units !== 1 || placement.kind_id !== "stem/prepare"
            || typeof stemProvider?.observe !== "function" || typeof stemProvider?.perform !== "function") {
          throw new Error("Stem requires one selected private preparation owner");
        }
        stemPlacement = placement;
        continue;
      }
      if (resource.class_id === SNAPSHOT) {
        const content = resource.content;
        const contract = placement.host_calls?.[0]?.contract_id;
        if (resource.units !== 1 || typeof resource.pool_id !== "string" || !resource.pool_id
          || !content || content.owner_host !== hostId
          || content.owner_boot !== bootId || content.base_id !== "browser/indexeddb"
          || content.residence_profile !== "browser/indexeddb@1"
          || content.contract?.retention !== "ExternalDurable"
          || content.contract?.sharing !== "SingleWriterPublished"
          || content.contract?.access !== (contract === SNAPSHOT_PUBLISH ? "WriteCandidatePublish" : "ReadPublished")
          || placement.host_calls?.length !== 1 || ![SNAPSHOT_PUBLISH, SNAPSHOT_READ].includes(contract)
          || placement.authority?.length !== 1
          || placement.authority[0].host_call_contract_id !== contract
          || placement.authority[0].host_id !== hostId || placement.authority[0].boot_id !== bootId
          || placement.authority[0].subject_kind !== placement.kind_id
          || placement.authority[0].capability_id !== placement.capability_id
          || placement.authority[0].contract_id !== "authority/resource-snapshot@1"
          || storage?.implementationId !== "browser/indexeddb@1"
          || storage.state !== "Initialized"
          || typeof storage.publishBytes !== "function" || typeof storage.readBytes !== "function") {
          throw new Error("snapshot binding lacks its selected durable storage or exact authority");
        }
        if (snapshotPlacements.has(placement.placement_id)) throw new Error("duplicate snapshot resource binding");
        snapshotPlacements.set(placement.placement_id, { poolId: resource.pool_id, contract });
        continue;
      }
      if (pools.get(resource.class_id) !== resource.pool_id ||
          !Number.isSafeInteger(resource.units) || resource.units < 1) {
        throw new Error("unsupported browser Body resource binding");
      }
      if (resource.class_id === KEEP_STATE) {
        const id = placement.placement_id;
        if (stateSlots.has(id) || resource.units !== 1) throw new Error("invalid State allocation");
        stateSlots.set(id, prepareStateSlot(storage, placement, placementPlots.get(id), scope));
      }
      if (resource.class_id === WALLPAPER) {
        const call = placement.host_calls?.[0];
        if (!wallpaperDeck || wallpaperPlacement || resource.units !== 1
            || placement.host_calls?.length !== 1
            || call?.contract_id !== (home ? CIVIL_CLOCK_OPERATION : WALLPAPER_CLOCK)
            || call.maximum_output_bytes !== (home ? CIVIL_CLOCK_REPLY_BYTES : 8)
            || call.maximum_input_bytes !== 0) {
          throw new Error("wallpaper binding differs from its prepared Host resource");
        }
        wallpaperPlacement = placement.placement_id;
      }
      if (resource.class_id === CIVIL_CLOCK) {
        const call = placement.host_calls?.[0];
        const timezone = placement.configuration?.find(entry => entry.key === "timezone")?.value?.Text;
        if (resource.units !== 1 || civilClocks.size !== 0 ||
            placement.host_calls?.length !== 1 || call?.contract_id !== CIVIL_CLOCK_OPERATION ||
            call.maximum_output_bytes !== CIVIL_CLOCK_REPLY_BYTES) {
          throw new Error("civil clock binding differs from its planned operation");
        }
        civilClocks.set(placement.placement_id, prepareBrowserCivilClockReply(timezone));
      }
      demand.set(resource.class_id, (demand.get(resource.class_id) ?? 0) + resource.units);
    }
  }
  if (demand.has(SAVED_CHOICE) && (storage?.implementationId !== "browser/indexeddb@1" || storage.state !== "Initialized" || typeof storage.readJson !== "function" || typeof storage.writeJson !== "function")) {
    throw new Error("saved choice requires initialized durable browser storage before Play");
  }
  if (snapshotPlacements.size > (storage?.bounds?.maximumRecords ?? 0)) {
    throw new Error("snapshot resource demand exceeds selected storage bounds");
  }
  for (const [kind, units] of demand) {
    const capacity = [FACE, INPUT, AUDIO_CUE_RESOURCE].includes(kind) ? 16
      : kind === RENDER ? RENDER_BYTES : kind === MEMORY ? MEMORY_CAPACITY : kind === TIMER ? maximumPlacements : kind === SAVED_CHOICE || kind === KEEP_STATE ? 4 : 1;
    if (units > capacity) throw new Error("browser Body resource demand exceeds local bounds");
  }
  const boot = { host_id: hostId, boot_id: bootId, offer_generation: 1, implementation_registry: machinery.implementations };
  const routing = foregroundPlot ? createBodyInputRouting({ plots: proposal.plan.plots, foreground: foregroundPlot, maximumPlacements }) : null;
  const slots = new Map();
  const applicationChannels = new Map();
  const applicationChannel = checkedPlotId => {
    let channel = applicationChannels.get(checkedPlotId);
    if (!channel) {
      channel = { queue: [], bytes: 0, waiter: null, manifestation: null };
      applicationChannels.set(checkedPlotId, channel);
    }
    return channel;
  };
  const publishApplicationEvent = (checkedPlotId, event) => {
    const channel = applicationChannel(checkedPlotId);
    channel.manifestation?.nextEvent();
    if (channel.waiter) {
      const waiter = channel.waiter;
      channel.waiter = null;
      waiter.resolve(event.encoded);
    } else if (channel.queue.length >= 8 || channel.bytes + event.encoded.length > 131072) {
      throw new Error("browser application event queue pressure");
    } else {
      channel.queue.push(event.encoded);
      channel.bytes += event.encoded.length;
    }
    onApplicationEvent?.(Object.freeze({ checkedPlotId, event }));
  };
  const nextApplicationEvent = (checkedPlotId, signal) => {
    const channel = applicationChannel(checkedPlotId);
    const queued = channel.queue.shift();
    if (queued) {
      channel.bytes -= queued.length;
      return Promise.resolve(queued);
    }
    if (channel.waiter) throw new Error("browser application event request already pending");
    return new Promise((resolve, reject) => {
      const abort = () => {
        if (channel.waiter?.abort === abort) channel.waiter = null;
        reject(new Error("browser application event cancelled"));
      };
      channel.waiter = { resolve: value => { signal.removeEventListener("abort", abort); resolve(value); }, abort };
      signal.addEventListener("abort", abort, { once: true });
      if (signal.aborted) abort();
    });
  };
  const reportPatchbayDisposition = (message, { refreshLegacy = true } = {}) => {
    assertCurrent();
    const channel = applicationChannels.get(message.owner_checked_plot_id);
    const refresh = refreshLegacy && message.outcome !== 'Uncertain' && channel?.manifestation;
    if (refresh && !channel.waiter && (channel.queue.length >= 8 || channel.bytes + 1 > 131072)) {
      throw new Error('browser application observation queue pressure');
    }
    const observation = bridge.patchbayRequestDisposition(message);
    if (refresh && observation.pending_owner_request === null) {
      // Existing legacy empty observation requests a new view through the
      // admitted event/state/view path. It never retries the owner request.
      const bytes = new Uint8Array([0]);
      if (channel.waiter) {
        const waiter = channel.waiter; channel.waiter = null; waiter.resolve(bytes);
      } else { channel.queue.push(bytes); channel.bytes += bytes.length; }
    }
    return observation;
  };
  let lastPatchbayRequest = null;

  // WASM owner leases and prepares template storage before Play.
  const templateSlots = new Set();
  const faceTimers = new Map();
  const elements = [];
  let audio = null;
  let pcmAudio = null, pushToTalk = null;
  const dispatchController = new AbortController();
  let closeResult = null;
  let input = null, timerSlots = [], clock = false, monotonicTimer = null, closed = false, started = null, completion = null, startAccepted = false, terminal = null;
  let startOutcome = "not-attempted";
  // Rust-owned admitted Fore receipt joins this dispatcher.
  const textEditors = new Map();
  let inputProgress = null, inputWake = null;
  const admittedInput = {
    take() { const value = inputProgress; inputProgress = null; return value; },
    subscribe(callback) { inputWake = callback; return () => { inputWake = null; }; },
  };
  const window = outputRoot.ownerDocument.defaultView;
  const tone = createPitchTonePerformer(window);
  owners.add(api);
  try {
    if (demand.has(AUDIO_CUE_RESOURCE)) {
      if (!machinery.implementations.some(entry => entry.id === "browser/audio-cue@1")) throw new Error("audio cue machinery is not installed");
      audio = acquireBrowserAudioCue({ api, window, placements: placements.filter(item => item.resources.some(resource => resource.class_id === AUDIO_CUE_RESOURCE)) });
      if (audio.capacity !== demand.get(AUDIO_CUE_RESOURCE)) throw new Error("audio acquisition differs from demand");
    }
    if (demand.has(CAPTURE) || demand.has(PLAY)) {
      pushToTalk = outputRoot.ownerDocument.createElement("button");
      pushToTalk.type = "button";
      pushToTalk.textContent = "Hold to talk";
      pushToTalk.hidden = !demand.has(CAPTURE);
      pushToTalk.dataset.conduitPushToTalk = "";
      outputRoot.append(pushToTalk);
      elements.push(pushToTalk);
      pcmAudio = acquireBrowserPcmAudio({ window, pushToTalkTarget: pushToTalk, renderPlacement });
    }
    for (const placement of placements) {
      if (placement.resources.some(resource => resource.class_id === TEMPLATE)) templateSlots.add(placement.placement_id);
    }
    if (templateSlots.size !== (demand.get(TEMPLATE) ?? 0)) throw new Error("template storage acquisition differs from demand");
    if (demand.has(INPUT)) {
      input = openBrowserHumanInput({ target: inputTarget, boot, routeInput: routing?.capture, focusOwner: routing });
      routing?.attach(input);
    }
    if (demand.has(TIMER) || demand.has(CLOCK)) {
      monotonicTimer = acquireClock(window, hostId, bootId, placements);
      timerSlots = Array.from({ length: demand.get(TIMER) ?? 0 }, () => ({ pending: null, cancel: null }));
      clock = demand.has(CLOCK);
    }
    for (const placement of placements.filter(item => item.resources.some(resource => resource.class_id === FACE))) {
      if (!machinery.implementations.some(entry => entry.id === "browser/dom-face@1")) throw new Error("browser face not installed");
      const output = outputRoot.ownerDocument.createElement("output");
      output.dataset.placementId = placement.placement_id;
      if (["face/ambient-wallpaper-observation", "face/ambient-clock-weather"].includes(placement.kind_id)) {
        output.setAttribute("aria-live", "off");
      }
      output.setAttribute("aria-label", placement.gear_id);
      const selectedRoot = faceRootFor?.(Object.freeze({
        checkedPlotId: placementPlots.get(placement.placement_id),
        placementId: placement.placement_id,
        gearId: placement.gear_id,
      })) ?? outputRoot;
      if (!selectedRoot?.isConnected || selectedRoot.ownerDocument !== outputRoot.ownerDocument) {
        throw new Error("browser face root is unavailable");
      }
      selectedRoot.append(output);
      elements.push(output);
      slots.set(placement.placement_id, output);
      faceTimers.set(placement.placement_id, { pending: null, cancel: null });
    }
    if (slots.size !== (demand.get(FACE) ?? 0)) throw new Error("face acquisition does not match demand");
  } catch (error) {
    monotonicTimer?.close();audio?.close();pcmAudio?.close();routing?.close();input?.close();elements.forEach(element => element.remove());owners.delete(api);throw error;
  }

  const assertCurrent = () => {
    if (closed || !outputRoot.isConnected || !inputTarget.isConnected ||
        elements.some(element => !element.isConnected)) throw new Error("browser Body resources lost");
  };
  const dispatchPatchbayOwnerRequest = async (observation, signal, output, refreshLegacy = true) => {
    assertCurrent();
    if (observation.body_plan_id !== started.play.plan_id || observation.active_play_id !== started.play.active_play_id
        || observation.face?.basis?.body_id !== started.play.body_id) throw new Error('Patchbay owner request differs from this Body Play');
    const pending = observation.pending_owner_request;
    if (!pending || typeof onPatchbayOwnerRequest !== 'function' || !patchbayOwners.has(observation.owner_checked_plot_id)) return observation;
    const revision = pending.application_revision;
    const key = `${observation.owner_checked_plot_id}/${revision}`;
    if (lastPatchbayRequest === key) return observation;
    lastPatchbayRequest = key; // Never retry an uncertain or concurrently in-flight effect.
    let report;
    try {
      report = await onPatchbayOwnerRequest(Object.freeze({ observation, signal }));
      if (!['Completed', 'Rejected', 'Cancelled', 'Uncertain'].includes(report?.outcome)
          || typeof report.evidenceId !== 'string' || !report.evidenceId.trim()
          || new TextEncoder().encode(report.evidenceId).length > 256) throw new Error('Invalid Patchbay owner handler report');
    } catch (error) {
      if (output) output.dataset.ownerRequestRefusal = String(error?.message ?? error).slice(0, 256);
      report = { outcome: 'Uncertain', evidenceId: `browser/patchbay-handler-uncertain/${revision}` };
    }
    if (closed) return observation;
    return reportPatchbayDisposition({
      body_id: started.play.body_id, body_plan_id: started.play.plan_id,
      active_play_id: started.play.active_play_id, owner_checked_plot_id: observation.owner_checked_plot_id,
      application_revision: revision, outcome: report.outcome, evidence_id: report.evidenceId,
    }, { refreshLegacy });
  };
  let presentedPatchbayShow = null;
  const presentPatchbayPublication = async (observation, signal) => {
    if (!observation.publication || typeof onPatchbayPublication !== 'function') return false;
    if (observation.body_plan_id !== started.play.plan_id || observation.active_play_id !== started.play.active_play_id
        || observation.face?.basis?.body_id !== started.play.body_id) throw new Error('Patchbay publication differs from this Body Play');
    const effect = observation.publication.effect;
    if (presentedPatchbayShow === effect.show_id) return true;
    const maskRoot = slots.get(effect.placement_id);
    if (!maskRoot?.isConnected) throw new Error('Patchbay Mask slot is unavailable');
    presentedPatchbayShow = effect.show_id; // No automatic retry after renderer uncertainty.
    await onPatchbayPublication(Object.freeze({ observation, root: maskRoot, signal }));
    assertCurrent();
    return true;
  };
  const observations = () => {
    assertCurrent();
    if (startAccepted) throw new Error("browser Body resources are reserved by its play");
    const ordinary = [...demand.keys()].map(class_id => ({
      host_id: hostId, boot_id: bootId, offer_generation: 1,
      pool_id: pools.get(class_id), class_id, health: "Ready",
      // Adapter counts come from acquired state; memory names the finite
      // runtime pool whose exact prepared demand is checked at start.
      unreserved_units: class_id === CIVIL_CLOCK ? civilClocks.size : class_id === WALLPAPER ? Number(Boolean(wallpaperPlacement)) : class_id === MEMORY ? MEMORY_CAPACITY : class_id === AUDIO_CUE_RESOURCE ? audio.capacity : class_id === CAPTURE ? pcmAudio.capacity.capture : class_id === PLAY ? pcmAudio.capacity.playback : class_id === RENDER ? pcmAudio.capacity.renderBytes : class_id === FACE ? slots.size : class_id === INPUT ? demand.get(INPUT) : class_id === KEEP_STATE ? stateSlots.size : class_id === SAVED_CHOICE ? demand.get(SAVED_CHOICE) : class_id === TEMPLATE ? templateSlots.size : class_id === TIMER ? timerSlots.length : Number(clock),
      utilized_units: 0, sign_id: `browser-resource/${bootId}/${window.crypto.randomUUID()}`,
    }));
    const snapshotPools = new Map();
    for (const { poolId } of snapshotPlacements.values()) {
      snapshotPools.set(poolId, (snapshotPools.get(poolId) ?? 0) + 1);
    }
    if (stemPlacement) ordinary.push(stemProvider.observe(stemPlacement));
    return ordinary.concat([...snapshotPools].map(([pool_id, unreserved_units]) => ({
      host_id: hostId, boot_id: bootId, offer_generation: 1,
      pool_id, class_id: SNAPSHOT, health: "Ready", unreserved_units,
      utilized_units: 0, sign_id: `browser-resource/${bootId}/${window.crypto.randomUUID()}`,
    })));
  };
  const delay = (duration, signal, owner, effect) => monotonicTimer.wait(duration, signal, owner, effect);
  const savedChoices = new Map();
  const perform = async (effect, signal) => {
    assertCurrent();
    if (effect.host_id !== hostId || effect.boot_id !== bootId ||
        effect.active_play_id !== started.play.active_play_id) throw new Error("browser effect identity mismatch");
    if (effect.effect_kind === "stem-prepare") {
      if (stemPlacement?.placement_id !== effect.placement_id) {
        throw new Error("Stem effect differs from its selected preparation owner");
      }
      return stemProvider.perform(effect, signal);
    }
    if (effect.effect_kind === "body-state") {
      const perform = stateSlots.get(effect.placement_id);
      if (!perform) throw new Error("State storage was not admitted");
      try { return await perform(effect, started.play.body_id, signal); }
      catch (error) {
        if (!(error instanceof BrowserStorageRefusal)) throw error;
        const detail = { QuotaExhausted: 221, CorruptRecord: 222, StaleGeneration: 223, VersionMismatch: 224 }[error.code] ?? 225;
        throw new BrowserHostEffectRefusal("failed", detail, `State storage refused: ${error.code}`);
      }
    }
    if (effect.effect_kind === "resource-publish" || effect.effect_kind === "resource-read") {
      const selected = snapshotPlacements.get(effect.placement_id);
      const expected = effect.effect_kind === "resource-publish" ? SNAPSHOT_PUBLISH : SNAPSHOT_READ;
      if (!selected || selected.contract !== expected) throw new Error("snapshot effect differs from its planned placement");
      try {
        const result = await executeResourceStorageEffect(storage, effect, {
          host_id: hostId, boot_id: bootId, active_play_id: started.play.active_play_id,
          placement_id: effect.placement_id, request_sequence: effect.request_sequence,
        });
        if (signal.aborted) throw new BrowserHostEffectRefusal("failed", 214, "snapshot effect was retired");
        return result.record ?? new Uint8Array();
      } catch (error) {
        if (!(error instanceof BrowserStorageRefusal) ||
            ["StaleResourceEffect", "InvalidResourceEffect", "ResourceRecordBound"].includes(error.code)) throw error;
        throw new BrowserHostEffectRefusal("failed", 211, `snapshot storage refused: ${error.code}`);
      }
    }
    if (effect.effect_kind === "audio-cue") {
      if (!audio) throw new Error("audio cue slot not acquired");
      return audio.perform(effect, signal);
    }
    if (effect.effect_kind === "audio-capture" || effect.effect_kind === "pcm-playback" || effect.effect_kind === "pcm-playback-drain") {
      if (!pcmAudio) throw new Error("browser PCM audio slot not acquired");
      return pcmAudio.perform(effect, signal);
    }
    if (effect.effect_kind === "pitch-tone") return tone(effect, signal);
    if (effect.effect_kind === "timer") {
      const availableTimer = timerSlots.find(slot => slot.pending === null);
      if (!availableTimer) throw new Error("browser timer slot was not acquired");
      return delay(effect.duration_millis, signal, availableTimer, effect);
    }
    if (effect.effect_kind === "civil-clock-observation") {
      const sample = civilClocks.get(effect.placement_id);
      if (!sample || effect.maximum_output_bytes !== CIVIL_CLOCK_REPLY_BYTES) {
        throw new Error("civil clock effect differs from its acquired placement");
      }
      signal.throwIfAborted();
      try {
        return sample(window.Date.now());
      } catch (error) {
        if (!(error instanceof RangeError)) throw error;
        throw new BrowserHostEffectRefusal("failed", 223, "civil clock reading outside the admitted profile");
      }
    }
    if (effect.effect_kind === "wallpaper-clock") {
      if (effect.placement_id !== wallpaperPlacement || effect.maximum_output_bytes !== 8) {
        throw new Error("wallpaper clock differs from its acquired placement");
      }
      signal.throwIfAborted();
      const now = window.Date.now();
      if (!Number.isSafeInteger(now) || now < 0) throw new Error("wallpaper clock unavailable");
      const bytes = new Uint8Array(8);
      new DataView(bytes.buffer).setBigUint64(0, BigInt(now), true);
      return bytes;
    }
    if (effect.effect_kind === "clock-observation") {
      if (!clock) throw new Error("browser clock not acquired");
      const bytes = new Uint8Array(8);
      new DataView(bytes.buffer).setBigUint64(0, BigInt(monotonicTimer.nowMicros()), true);
      return bytes;
    }
    if (effect.effect_kind === "text-editor") {
      const container = slots.get(effect.placement_id);
      if (!container || !effect.editor) throw new Error("editor Face not admitted");
      let editor = textEditors.get(effect.placement_id);
      if (!editor) { editor = openBrowserTextEditor(container); textEditors.set(effect.placement_id, editor); }
      try { return await editor.next(effect.editor, signal); }
      catch (error) { if (signal.aborted || error?.code === "FocusLost") throw error; throw new BrowserHostEffectRefusal("failed", 222, `text editor refused: ${error.message}`); }
    }
    if (effect.effect_kind === "saved-choice") {
      if (!demand.has(SAVED_CHOICE) || !effect.choice) throw new Error("saved choice was not admitted");
      let choice = savedChoices.get(effect.placement_id);
      if (!choice) {
        if (savedChoices.size >= demand.get(SAVED_CHOICE)) throw new Error("saved choice capacity exhausted");
        const container = slots.get(effect.placement_id);
        if (!container) throw new Error("saved choice Face was not acquired");
        container.dataset.faceKind = "face/application-view";
        container.dataset.activePlayId = effect.active_play_id;
        container.dataset.checkedPlotId = effect.checked_plot_id;
        container.setAttribute("aria-label", effect.choice.label);
        choice = openBrowserSavedChoice({ configuration: effect.choice, storage, container });
        savedChoices.set(effect.placement_id, choice);
      }
      try { return await choice.next(signal); }
      catch (error) { throw new BrowserHostEffectRefusal("failed", 221, `saved choice refused: ${error.code ?? error.message}`); }
    }
    if (effect.effect_kind === "pointer-event") {
      if (!input || !routing) throw new Error("routed pointer input not acquired");
      const event = await routing.next("pointer", effect.placement_id, signal);
      assertCurrent();
      const status = api.conduit_browser_plot_encode_pointer(event.position_x, event.position_y,
        event.delta_x, event.delta_y, event.primary_pressed ? 1 : 0, event.coalesced,
        event.dropped, event.queue_capacity, event.sequence);
      if (status < 0) throw new Error("pointer encoding refused");
      return bridge.browserPlotReadOutputBytes();
    }
    if (effect.effect_kind === "key-event" || effect.effect_kind === "button-transition") {
      if (!input) throw new Error("browser input not acquired");
      const abort = () => { if (!routing) input.cancelPending(); };
      signal.addEventListener("abort", abort, { once: true });
      try {
        if (signal.aborted) throw new Error("browser input cancelled");
        if (effect.effect_kind === "key-event") return (await (routing ? routing.next("keyboard", effect.placement_id, signal) : input.nextKeyboard())).canonical_bytes;
        const event = await (routing ? routing.next("button", effect.placement_id, signal) : input.nextButton());
        assertCurrent();
        if (api.conduit_tour_encode_button_transition(event.pressed ? 1 : 0, BigInt(event.sequence)) < 0) throw new Error("button encoding refused");
        return bridge.browserPlotReadOutputBytes();
      } finally { signal.removeEventListener("abort", abort); }
    }
    if (effect.effect_kind === "application-event") {
      return nextApplicationEvent(effect.checked_plot_id, signal);
    }
    if (effect.effect_kind === "tutorial-presenter-request") {
      if (typeof onTutorialPresenterRequest !== "function") throw new Error("tutorial Presenter request owner is unavailable");
      return onTutorialPresenterRequest(effect);
    }
    if (effect.effect_kind === "manifestation") {
      if (effect.face_kind === "face/resident-ambient-home" && homeMasks.has(effect.placement_id)) return;
      const output = slots.get(effect.placement_id);
      if (!output) throw new Error("browser face slot not acquired");
      output.dataset.hostId = effect.host_id;
      output.dataset.bootId = effect.boot_id;
      output.dataset.bodyPlanId = started.play.plan_id;
      output.dataset.planId = effect.plan_id;
      output.dataset.activePlayId = effect.active_play_id;
      output.dataset.placementId = effect.placement_id;
      output.dataset.faceId = effect.face_id;
      output.dataset.observationSequence = effect.observation_sequence;
      output.dataset.faceKind = effect.face_kind;
      const dataLabel = effect.data_label;
      if (typeof dataLabel === "string") {
        output.dataset.dataLabel = dataLabel;
        output.setAttribute("aria-label", dataLabel);
      }
      const namedValue = value => typeof dataLabel === "string" ? `${dataLabel}: ${value}` : value;
      if (effect.face_kind === "face/resident-ambient-home") {
        manifestAmbientHome(output, effect, (surface, value) => manifestWallpaper(surface, value, wallpaperDeck));
        return;
      }
      if (effect.face_kind === "face/ambient-wallpaper-observation") {
        manifestWallpaper(output, effect.wallpaper, wallpaperDeck);
        return;
      }
      if (effect.face_kind === "face/application-view" && Array.isArray(effect.application_view)) {
        if (canonicalPatchbayOwners.has(effect.checked_plot_id)) {
          // Startup presents the prepared publication independently. This old
          // view output can neither replace it nor re-acknowledge its Show.
          return;
        }
        const channel = applicationChannel(effect.checked_plot_id);
        let applicationSurface = output;
        if (typeof dataLabel === "string") {
          let heading = output.querySelector(':scope > [data-application-data-label]');
          applicationSurface = output.querySelector(':scope > [data-named-application-surface]');
          if (!heading || !applicationSurface) {
            heading = output.ownerDocument.createElement("p");
            heading.dataset.applicationDataLabel = "";
            applicationSurface = output.ownerDocument.createElement("div");
            applicationSurface.dataset.namedApplicationSurface = "";
            output.replaceChildren(heading, applicationSurface);
          }
          heading.textContent = dataLabel;
        }
        channel.manifestation = manifestApplicationView(Uint8Array.from(effect.application_view), applicationSurface, {
          eventCapacity: 8,
          eventByteCapacity: 131072,
          choiceScope: effect.active_play_id,
          onEvent: event => publishApplicationEvent(effect.checked_plot_id, event),
        });
        if (patchbayOwners.has(effect.checked_plot_id)) {
          await dispatchPatchbayOwnerRequest(bridge.patchbayObservation(), signal, output);
        }
      } else if (effect.face_kind === "face/ambient-clock-weather" && typeof effect.local_time === "string") {
        if (!output.querySelector("time")) {
          const doc = output.ownerDocument;
          const details = doc.createElement("details");
          const summary = doc.createElement("summary");
          summary.textContent = "Clock and weather details";
          details.append(summary, doc.createElement("p"));
          output.replaceChildren(doc.createElement("time"), details);
        }
        output.querySelector("time").textContent = effect.local_time;
        output.querySelector("p").textContent = effect.text;
      } else if (typeof effect.text === "string") {
        manifestBrowserText(output, effect);
      }
      else if (effect.face_kind === "face/indicator" && Array.isArray(effect.segments) && effect.segments.length <= 256) {
        for (const segment of effect.segments) {
          assertCurrent();
          output.textContent = namedValue(segment.level ? "on" : "off");
          await delay(segment.units * effect.unit_millis, signal, faceTimers.get(effect.placement_id));
        }
        output.textContent = namedValue("off");
      } else throw new Error("unsupported browser manifestation");
      return;
    }
    throw new Error(`unsupported browser Body effect ${effect.effect_kind}`);
  };
  return Object.freeze({
    observations,
    monotonicObservation() {
      assertCurrent();
      if (!clock || !monotonicTimer) throw new Error("browser Body clock not acquired");
      return Object.freeze({
        host_id: monotonicTimer.hostId,
        boot_id: monotonicTimer.bootId,
        basis_id: monotonicTimer.basisId,
        scale: "Microseconds",
        ticks: monotonicTimer.nowMicros(),
      });
    },
    evidence() {
      if (terminal) return terminal.kernel_signs ?? null;
      if (!started || closed) return null;
      if (api.conduit_browser_plot_signs() < 0) throw new Error("active body observation is unavailable");
      return readOutput(bridge);
    },
    start(playSequence) {
      assertCurrent();
      if (startAccepted || !Number.isSafeInteger(playSequence) || playSequence < 1) throw new Error("browser Body start refused");
      const request = {
        wake: proposal.wake,
        plan: proposal.plan,
        local_host_id: hostId,
        local_boot_id: bootId,
        externally_managed_plan_ids: [...external],
        body_evidence: proposal.body_evidence ?? null,
        owner_face_revision: proposal.owner_face_revision ?? null,
        source: proposal.source ?? "",
        foreground_checked_plot_id: foregroundPlot?.() ?? proposal.plan.plots[0].plot?.checked_plot_id ?? proposal.plan.plots[0].plan.checked_plot_id,
        play_sequence: playSequence,
        observations: observations(),
        wallpaper: wallpaperPlacement ? {
          placement_id: wallpaperPlacement,
          observation: JSON.stringify(wallpaperDeck.metadata
            ? { metadata: wallpaperDeck.metadata } : { reason: wallpaperDeck.reason }),
        } : null,
      };
      startOutcome = "unknown";
      const { status: startStatus, outputJson } = bridge.browserBodyStart(request);
      if (startStatus < 0) {
        startOutcome = "refused-before-play";
        const refusal = outputJson;
        const rejection = refusal?.rejections?.[0];
        const detail = rejection
          ? `${rejection.stage} could not fit ${rejection.resource}: required ${rejection.required}, available ${rejection.available} on Host ${rejection.host_id} / Boot ${rejection.boot_id}`
          : refusal?.message ?? "no refusal detail";
        const error = new Error(`browser Body admission refused (${startStatus}): ${detail}`);
        error.status = startStatus;error.refusal = refusal;
        throw error;
      }
      startOutcome = "accepted";
      startAccepted = true;
      started = outputJson;
      if (started.schema !== "conduit.browser/body-started@1" ||
          typeof started.play?.active_play_id !== "string" || !started.play.active_play_id ||
          started.play.plan_id !== proposal.plan.plan_id || started.play.wake_id !== proposal.wake.wake_id ||
          started.play.body_id !== proposal.plan.body_id) throw new Error("invalid browser Body start output");
      scope.activate();
      if (started.progress?.schema === "conduit.tour/manifestation-receipt@3") terminal = started.progress;
      return started;
    },
    run() {
      assertCurrent();
      if (!started || completion) throw new Error("browser Body must be started exactly once before dispatch");
      completion = (async () => {
        if (canonicalPatchbayOwners.size) {
          const observation = bridge.patchbayObservation();
          if (!canonicalPatchbayOwners.has(observation.owner_checked_plot_id)
              || !await presentPatchbayPublication(observation, dispatchController.signal)) {
            throw new Error('captured canonical Patchbay publication is unavailable');
          }
        }
        return drainBrowserEffects({ api, initialProgress: started.progress, readOutput: () => readOutput(bridge), perform, bridge,
          signal: dispatchController.signal, isCurrent: () => !closed, admittedInput,
          onCompleted(effect) {
            if (effect.effect_kind === "stem-prepare") stemProvider.completed?.();
            const mask = homeMasks.get(effect.placement_id);
            if (mask && effect.face_kind === "face/resident-ambient-home") {
              presentHomeShow(bridge, started.play, effect, slots.get(mask),
                (surface, value) => manifestWallpaper(surface, value, wallpaperDeck));
            }
          },
        });
      })()
        .then(receipt => {
          if (receipt?.schema === "conduit.tour/manifestation-receipt@3") terminal = receipt;
          return receipt ?? terminal;
        });
      return completion;
    },
    patchbayObservation() { assertCurrent(); return bridge.patchbayObservation(); },
    acknowledgePatchbayFace(message) { assertCurrent(); return bridge.patchbayAcknowledge(message); },
    async submitPatchbayInteraction(message) {
      assertCurrent();
      const observation = bridge.patchbayInteract(message);
      return dispatchPatchbayOwnerRequest(observation, dispatchController.signal, null, false);
    },
    refreshPatchbayFace(message) { assertCurrent(); return bridge.patchbayRefresh(message); },
    patchbayRequestDisposition(message) { return reportPatchbayDisposition(message); },
    thermostatFace() { assertCurrent(); return bridge.thermostatFace(); },
    acknowledgeThermostatFace(acknowledgement) { assertCurrent(); return bridge.thermostatAcknowledge(acknowledgement); },
    submitThermostatInteraction(interaction) {
      assertCurrent();
      if (inputProgress) throw new Error('Local Fore progress awaits dispatch');
      const receipt = bridge.thermostatInteract(interaction);
      inputProgress = receipt.progress;
      inputWake?.();
      return receipt;
    },
    close() {
      if (closed) return closeResult;
      closed = true;
      dispatchController.abort();
      wallpaperDeck?.release?.();
      for (const editor of textEditors.values()) editor.close();
      for (const choice of savedChoices.values()) choice.close();
      monotonicTimer?.close();
      audio?.close();
      pcmAudio?.close();
      routing?.close();
      input?.close();
      for (const timer of timerSlots) timer.cancel?.();
      for (const timer of faceTimers.values()) timer.cancel?.();
      const status = (startAccepted || startOutcome === "unknown") && !terminal ? api.conduit_tour_cancel() : null;
      try {
        const receipt = status !== null && status >= 0 ? readOutput(bridge) : terminal;
        terminal = receipt;
        closeResult = { status, receipt, startOutcome };
        return closeResult;
      } finally { elements.forEach(element => element.remove());owners.delete(api); }
    },
  });
}
