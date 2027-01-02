import test from "node:test";
import assert from "node:assert/strict";
import { acquireBrowserBodyHost } from "../../targets/browser/host/assets/browser-body-host.mjs";

const ABI_IDENTITY = new TextEncoder().encode("conduit.browser/runtime-abi");

function fixture({ applicationEvent = false, stem = false, timer = false, timerEffects = timer ? 1 : 0, timerDuration = 10_000, clock = false, inputUnits = 0, text = "hello", manifestation = {}, quiescent = false, immediate = false } = {}) {
  const memory = new WebAssembly.Memory({ initial: 8 });
  let length = 0, starts = 0, cancels = 0, polls = 0, completions = 0, request;
  const output = value => {
    const bytes = new TextEncoder().encode(JSON.stringify(value));
    new Uint8Array(memory.buffer, 0, bytes.length).set(bytes);length = bytes.length;
  };
  new Uint8Array(memory.buffer, 448 * 1024, ABI_IDENTITY.length).set(ABI_IDENTITY);
  const effect = index => ({ host_id: "host", boot_id: "boot", active_play_id: "play", placement_id: `placement-${index}`, plan_id: "partition", request_sequence: index,
    ...(stem ? { effect_kind: "stem-prepare", maximum_output_bytes: 65 } : applicationEvent ? { effect_kind: "application-event", checked_plot_id: "checked/application", request_sequence: index } : timerEffects ? { effect_kind: "timer", duration_millis: timerDuration } : {
      effect_kind: "manifestation", face_id: "face", observation_sequence: index,
      face_kind: "face/text", data_label: "Greeting", text, ...manifestation,
    }) });
  const api = {
    memory,
    conduit_browser_runtime_abi_revision: () => 1,
    conduit_browser_runtime_abi_identity_ptr: () => 448 * 1024,
    conduit_browser_runtime_abi_identity_len: () => ABI_IDENTITY.length,
    conduit_browser_plot_human_machinery() { output({ schema: "conduit.browser/selected-human-machinery@1", limits: { maximum_gears: 32 }, implementations: [{ id: "browser/dom-face@1", revision: 1 }, { id: "browser/pointer-events@1", revision: 1 }] });return 0; },
    conduit_browser_plot_output_ptr: () => 0, conduit_browser_plot_output_len: () => length,
    conduit_browser_body_input_ptr: () => 256 * 1024, conduit_browser_body_input_capacity: () => 256 * 1024,
    conduit_browser_body_start(length) {
      starts++;request = JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, 256 * 1024, length)));
      output({ schema: "conduit.browser/body-started@1", play: {
        active_play_id: "play", plan_id: "body-plan", wake_id: "wake", body_id: "body",
      }, progress: immediate
        ? { schema: "conduit.tour/manifestation-receipt@3", disposition: "completed", active_play_id: "play" } : effect(0) });return 0;
    },
    conduit_browser_plot_pending_capacity: () => 16,
    conduit_browser_plot_poll_effect() {
      output(++polls < timerEffects ? effect(polls) : { disposition: "waiting" });return 0;
    },
    conduit_browser_plot_input_ptr: () => 128 * 1024, conduit_browser_plot_input_capacity: () => 64 * 1024,
    conduit_browser_plot_complete_effect() {
      completions++;
      output(quiescent
        ? { schema: "conduit.browser/pending-effects@1", disposition: "quiescent_awaiting_input", active_play_id: "play" }
        : completions < timerEffects ? { disposition: "waiting" }
          : { schema: "conduit.tour/manifestation-receipt@3", disposition: "completed", active_play_id: "play" });return 0;
    },
    conduit_tour_cancel() { cancels++;output({ schema: "conduit.tour/manifestation-receipt@3", disposition: "cancelled", active_play_id: "play" });return 0; },
  };
  const window = { setTimeout, clearTimeout, performance, crypto };
  const document = { defaultView: window, createElement() { return { dataset: {}, setAttribute() {}, remove() { this.isConnected = false; } }; } };
  const outputRoot = { isConnected: true, ownerDocument: document, children: [], append(element) { this.children.push(element);element.isConnected = true; } };
  const inputTarget = Object.assign(new EventTarget(), {
    isConnected: true,
    nodeType: 1,
    ownerDocument: document,
    getBoundingClientRect: () => ({ width: 1, height: 1, left: 0, top: 0 }),
  });
  const resource = stem
    ? { pool_id: "browser/stem/private", class_id: "conduit.resource/stem-provision@1", units: 1 }
    : inputUnits > 0
    ? { pool_id: "browser/window-input", class_id: "conduit.resource/browser-window-input@1", units: inputUnits }
    : clock ? { pool_id: "browser/monotonic-millisecond-timer", class_id: "conduit.resource/monotonic-millisecond-timer-slot@1", units: 1 }
    : timerEffects ? { pool_id: "browser/timer", class_id: "conduit.resource/timer-slot@1", units: 1 }
      : { pool_id: "browser/face", class_id: "conduit.resource/face-slot@1", units: 1 };
  const placements = Array.from({ length: timerEffects || 1 }, (_, index) => ({ placement_id: `placement-${index}`, gear_id: `gear-${index}`, ...(stem ? { kind_id: "stem/prepare" } : {}), resources: [resource] }));
  const proposal = { schema: "conduit.body/execution-proposal@1", wake: {
    wake_id: "wake", lifecycle: "AwaitingPlan", plans: [],
  }, plan: { plan_id: "body-plan", body_id: "body", plots: [{ plan: { fragments: [{
    host_id: "host", boot_id: "boot", offer_generation: 1, placements,
  }] } }] } };
  return { api, proposal, outputRoot, inputTarget, hostId: "host", bootId: "boot", count: () => ({ starts, cancels }), request: () => request, output };
}

test("Stem uses the selected private observation and the ordinary effect dispatcher", async () => {
  const f = fixture({ stem: true });
  assert.throws(() => acquireBrowserBodyHost(f), /selected private preparation owner/);
  const observed = { pool_id: "browser/stem/private", sign_id: "stem-resource/current" };
  const performed = [];
  const owner = acquireBrowserBodyHost({
    ...f,
    stemProvider: {
      observe(placement) {
        assert.equal(placement.placement_id, "placement-0");
        return observed;
      },
      perform(effect) {
        performed.push(effect);
        return new Uint8Array(65);
      },
    },
  });
  try {
    owner.start(1);
    assert.deepEqual(f.request().observations, [observed]);
    assert.equal((await owner.run()).disposition, "completed");
    assert.deepEqual(performed.map(effect => [effect.active_play_id, effect.placement_id, effect.request_sequence]),
      [["play", "placement-0", 0]]);
  } finally {
    owner.close();
  }
});

test("one acquired window-input adapter reports every admitted logical input unit", () => {
  const f = fixture({ inputUnits: 16 });
  const owner = acquireBrowserBodyHost(f);
  assert.equal(owner.observations()[0].unreserved_units, 16);
  owner.close();
});

test("acquired browser clock exposes a basis-qualified sample and refuses after close", () => {
  const owner = acquireBrowserBodyHost(fixture({ clock: true }));
  const first = owner.monotonicObservation();
  const second = owner.monotonicObservation();
  assert.deepEqual([first.host_id, first.boot_id, first.scale], ["host", "boot", "Microseconds"]);
  assert.match(first.basis_id, /^browser\/performance-[0-9a-f]{32}$/);
  assert.equal(second.basis_id, first.basis_id);
  assert.ok(second.ticks >= first.ticks);
  owner.close();
  assert.throws(() => owner.monotonicObservation(), /resources lost/);
  const withoutClock = acquireBrowserBodyHost(fixture({ timer: true }));
  assert.throws(() => withoutClock.monotonicObservation(), /clock not acquired/);
  withoutClock.close();
});

test("three admitted timer slots run independently through the page Host", async () => {
  const f = fixture({ timerEffects: 3, timerDuration: 0 });
  const owner = acquireBrowserBodyHost(f);
  assert.equal(owner.observations()[0].unreserved_units, 3);
  owner.start(1);
  const receipt = await owner.run();
  assert.equal(receipt.disposition, "completed");
  owner.close();
});

test("a synchronously completed Body retains its receipt before dispatch or retirement", () => {
  const f = fixture({ immediate: true }), owner = acquireBrowserBodyHost(f);
  const started = owner.start(1);
  const closed = owner.close();
  assert.deepEqual(closed.receipt, started.progress);
  assert.equal(closed.receipt.disposition, "completed");
  assert.equal(f.count().cancels, 0);
});

test("acquisition reports owned slots without starting a play or copying offer capacity", async () => {
  const f = fixture();
  const owner = acquireBrowserBodyHost(f);
  assert.equal(f.count().starts, 0);
  assert.equal(f.outputRoot.children.length, 1);
  assert.equal(owner.observations()[0].unreserved_units, 1);
  assert.throws(() => acquireBrowserBodyHost(f), /already acquired/);
  const original = structuredClone(f.proposal);
  f.proposal.plan.plots.length = 0;
  owner.start(1);
  assert.deepEqual(f.request().plan, original.plan);
  assert.throws(() => owner.observations(), /reserved/);
  const receipt = await owner.run();
  assert.equal(receipt.disposition, "completed");
  assert.equal(f.outputRoot.children[0].textContent, "Greeting: hello");
  assert.deepEqual(f.outputRoot.children[0].dataset, {
    hostId: "host",
    bootId: "boot",
    bodyPlanId: "body-plan",
    planId: "partition",
    activePlayId: "play",
    placementId: "placement-0",
    faceId: "face",
    observationSequence: 0,
    faceKind: "face/text",
    dataLabel: "Greeting",
  });
  assert.throws(() => owner.run(), /exactly once/);
  const closed = owner.close();
  assert.equal(closed.status, null);
  assert.equal(closed.receipt, receipt);
  assert.equal(f.count().cancels, 0);
  assert.equal(f.outputRoot.children[0].isConnected, false);
});

test("wrong Boot, excessive demand, unsupported pools, and lost slots refuse", () => {
  for (const change of [
    f => { f.bootId = "wrong"; },
    f => { f.proposal.plan.plots[0].plan.fragments[0].placements[0].resources[0].units = 33; },
    f => { f.proposal.plan.plots[0].plan.fragments[0].placements[0].resources[0].pool_id = "other"; },
  ]) {
    const f = fixture();change(f);
    assert.throws(() => acquireBrowserBodyHost(f));
    assert.equal(f.count().starts, 0);
  }
  const f = fixture(), owner = acquireBrowserBodyHost(f);
  f.outputRoot.children[0].remove();
  assert.throws(() => owner.start(1), /resources lost/);
  assert.equal(f.count().starts, 0);
  owner.close();
});

test("a plan selecting another admitted host retains an exact pre-play Line refusal", () => {
  const f = fixture();
  f.proposal.plan.plan_id = "body-plan";
  f.proposal.plan.plots[0].plot = { checked_plot_id: "checked/plot" };
  f.proposal.plan.plots[0].plan.plan_id = "partition";
  const fragment = f.proposal.plan.plots[0].plan.fragments[0];
  fragment.host_id = "host/remote";
  fragment.boot_id = "boot/remote";
  assert.throws(() => acquireBrowserBodyHost(f), error => {
    assert.equal(error.code, "ExecutionLineUnavailable");
    assert.deepEqual(error.refusal.rejections, [{
      reason_code: "execution.line-unavailable",
      category: "Connectivity",
      stage: "Browser Host acquisition",
      resource: "remote-fragment-execution-line",
      required: 1,
      available: 0,
      host_id: "host",
      boot_id: "boot",
      plan_id: "body-plan",
      checked_plot_ids: ["checked/plot"],
      selected_host_id: "host/remote",
      selected_boot_id: "boot/remote",
    }]);
    return true;
  });
  assert.equal(f.count().starts, 0);
});

test("Body placement admission follows the runtime envelope instead of a duplicated page constant", () => {
  const f = fixture();
  const fragment = f.proposal.plan.plots[0].plan.fragments[0];
  fragment.placements = Array.from({ length: 32 }, (_, index) => ({
    placement_id: `placement-${index}`,
    gear_id: `gear-${index}`,
    resources: [],
  }));
  const owner = acquireBrowserBodyHost(f);
  owner.close();
  fragment.placements.push({ placement_id: "placement-overflow", gear_id: "gear-overflow", resources: [] });
  assert.throws(() => acquireBrowserBodyHost(f), /placement bound exceeded/);
});

test("an exact externally managed distributed Plot stays in the body Plan but outside the local scheduler", () => {
  const f = fixture();
  f.proposal.plan.plots[0].plan.plan_id = "plan/local";
  f.proposal.plan.plots.push({ plan: { plan_id: "plan/voice", fragments: [
    { host_id: "host", boot_id: "boot", offer_generation: 1, placements: [] },
    { host_id: "host/voice", boot_id: "boot/voice", offer_generation: 4, placements: [] },
  ] } });
  assert.throws(() => acquireBrowserBodyHost(f), /requires an external manager/);
  const owner = acquireBrowserBodyHost({ ...f, externallyManagedPlanIds: ["plan/voice"] });
  owner.start(1);
  assert.deepEqual(f.request().externally_managed_plan_ids, ["plan/voice"]);
  assert.equal(f.request().plan.plots.length, 2);
  owner.close();
});

test("closing pending timer work settles the dispatcher and releases the owner", async () => {
  const f = fixture({ timer: true }), owner = acquireBrowserBodyHost(f);
  owner.start(1);
  const running = owner.run();
  const closed = owner.close();
  assert.equal(closed.receipt.disposition, "cancelled");
  assert.equal(await running, closed.receipt);
  assert.equal(owner.close(), closed);
  assert.equal(f.count().cancels, 1);
  owner.close();
  assert.equal(f.count().cancels, 1);
  const replacement = acquireBrowserBodyHost(f);
  replacement.close();
});

test("closing a quiescent Play cancels it instead of mistaking pending effects for a terminal receipt", async () => {
  const f = fixture({ quiescent: true }), owner = acquireBrowserBodyHost(f);
  owner.start(1);
  const pending = await owner.run();
  assert.equal(pending.disposition, "quiescent_awaiting_input");
  const closed = owner.close();
  assert.equal(closed.receipt.schema, "conduit.tour/manifestation-receipt@3");
  assert.equal(closed.receipt.disposition, "cancelled");
  assert.equal(f.count().cancels, 1);
});

test("adapter failure is not converted into successful execution", async () => {
  const f = fixture({ text: null }), owner = acquireBrowserBodyHost(f);
  owner.start(1);
  await assert.rejects(owner.run(), /unsupported browser manifestation/);
  owner.close();
  assert.equal(f.count().cancels, 1);
});

test("pre-start refusal and an unknown WASM start outcome remain distinct", () => {
  for (const [start, outcome, cancels] of [
    [() => -1, "refused-before-play", 0],
    [() => { throw new Error("WASM trap"); }, "unknown", 1],
  ]) {
    const f = fixture();f.api.conduit_browser_body_start = start;
    const owner = acquireBrowserBodyHost(f);
    assert.throws(() => owner.start(1));
    const result = owner.close();
    assert.equal(result.startOutcome, outcome);
    assert.equal(f.count().cancels, cancels);
    if (outcome === "unknown") assert.equal(result.receipt.disposition, "cancelled");
    else assert.equal(result.receipt, null);
  }
  const f = fixture(), owner = acquireBrowserBodyHost(f);
  assert.throws(() => owner.start(0));
  assert.equal(owner.close().startOutcome, "not-attempted");
});

test("first access to the body input arena may replace the WASM memory buffer", () => {
  const f = fixture();
  let grown = false;
  f.api.conduit_browser_body_input_ptr = () => {
    if (!grown) {
      grown = true;
      f.api.memory.grow(8);
    }
    return 256 * 1024;
  };
  const owner = acquireBrowserBodyHost(f);
  owner.start(1);
  assert.equal(f.request().play_sequence, 1);
  owner.close();
});

test("malformed successful start output still retires the acquired session", () => {
  const f = fixture();
  const start = f.api.conduit_browser_body_start;
  f.api.conduit_browser_body_start = length => {
    start(length);f.output({ schema: "wrong-start-envelope" });return 0;
  };
  const owner = acquireBrowserBodyHost(f);
  assert.throws(() => owner.start(1), /invalid browser Body start output/);
  assert.throws(() => owner.observations(), /reserved/);
  assert.equal(owner.close().receipt.disposition, "cancelled");
  assert.equal(f.count().cancels, 1);
});

test('the kernel-local template slot has one preparation owner and is released on close', () => {
  const f = fixture();
  const resource = f.proposal.plan.plots[0].plan.fragments[0].placements[0].resources[0];
  Object.assign(resource, { pool_id: 'browser/named-pattern-storage', class_id: 'conduit.resource/named-pattern-storage-slot@1' });
  const owner = acquireBrowserBodyHost(f);
  assert.equal(owner.observations()[0].unreserved_units, 1);
  assert.equal(f.count().starts, 0);
  assert.throws(() => acquireBrowserBodyHost(f), /already acquired/);
  owner.close();
  assert.throws(() => owner.observations(), /resources lost/);
  const next = acquireBrowserBodyHost(f);
  next.close();
  resource.units = 2;
  assert.throws(() => acquireBrowserBodyHost(f), /exceeds local bounds/);
});


test("closing an application-event-only Play settles dispatch without a later user action", async () => {
  const f = fixture({ applicationEvent: true });
  const owner = acquireBrowserBodyHost(f);
  owner.start(1);
  const completion = owner.run();
  const closed = owner.close();
  assert.equal(closed.receipt.disposition, "cancelled");
  assert.equal(await completion, closed.receipt);
  assert.equal(owner.close(), closed);
  assert.equal(f.count().cancels, 1);
  const replacement = acquireBrowserBodyHost(f);
  replacement.start(2);
  replacement.close();
});

test("closing a failed dispatcher preserves its original rejection and returns a cancellation receipt", async () => {
  const f = fixture({ text: null });
  const owner = acquireBrowserBodyHost(f);
  owner.start(1);
  const completion = owner.run();
  let original;
  await assert.rejects(completion, error => { original = error; return /unsupported browser manifestation/.test(error.message); });
  const closed = owner.close();
  assert.equal(closed.receipt.disposition, "cancelled");
  await assert.rejects(completion, error => error === original);
  assert.equal(owner.close(), closed);
});

test("runtime memory bindings admit the finite pool and refuse aggregate excess", () => {
  const f = fixture();
  const placement = f.proposal.plan.plots[0].plan.fragments[0].placements[0];
  placement.resources.push({ pool_id: "browser/runtime-memory", class_id: "conduit.resource/runtime-memory@1", units: 1024 });
  const owner = acquireBrowserBodyHost(f);
  const memory = owner.observations().find(item => item.class_id === "conduit.resource/runtime-memory@1");
  assert.equal(memory.unreserved_units, 8 * 1024 * 1024);
  owner.close();
  placement.resources.at(-1).units = 8 * 1024 * 1024 + 1;
  assert.throws(() => acquireBrowserBodyHost(f), /resource demand exceeds local bounds/);
});

test("saved-choice acquisition reports its exact admitted units and requires initialized storage", () => {
  const f = fixture();
  const placement = f.proposal.plan.plots[0].plan.fragments[0].placements[0];
  placement.resources.push({ pool_id: "browser/saved-choice", class_id: "conduit.resource/saved-choice-slot@1", units: 4 });
  assert.throws(() => acquireBrowserBodyHost(f), /saved choice requires initialized durable browser storage/);
  const storage = { implementationId: "browser/indexeddb@1", state: "Initialized", async readJson() { return null; }, async writeJson() {} };
  const owner = acquireBrowserBodyHost({ ...f, storage });
  const acquired = owner.observations().find(item => item.class_id === "conduit.resource/saved-choice-slot@1");
  assert.equal(acquired.unreserved_units, 4);
  assert.equal(acquired.utilized_units, 0);
  assert.equal(f.count().starts, 0);
  owner.close();
  placement.resources.at(-1).units = 5;
  assert.throws(() => acquireBrowserBodyHost({ ...f, storage }), /resource demand exceeds local bounds/);
  assert.throws(() => acquireBrowserBodyHost({ ...f, storage: { ...storage, state: "Unavailable" } }), /saved choice requires initialized durable browser storage/);
});

test("canonical Patchbay input dispatches one owner effect without replaying a legacy event", async () => {
  const f = fixture();
  const part = f.proposal.plan.plots[0];
  part.plot = { checked_plot_id: "checked/patchbay" };
  Object.assign(part.plan.fragments[0].placements[0], {
    kind_id: "application/retained", configuration: [{ key: "application", value: { Text: "patchbay" } }],
  });
  let calls = 0, dispositions = 0, finish;
  let pending = { application_revision: 7, request: { EditCurrent: {} } };
  const observation = () => ({ schema: "conduit.browser/patchbay-observation@1",
    body_plan_id: "body-plan", active_play_id: "play", owner_checked_plot_id: "checked/patchbay",
    face: { basis: { body_id: "body" } }, mask_show: null, interaction_admitted: false,
    pending_owner_request: pending,
  });
  f.api.conduit_tour_input_ptr = () => 128 * 1024;
  f.api.conduit_tour_input_capacity = () => 8192;
  f.api.conduit_browser_patchbay_interact = () => { f.output(observation()); return 0; };
  f.api.conduit_browser_patchbay_request_disposition = () => {
    dispositions++; pending = null; f.output(observation()); return 0;
  };
  const owner = acquireBrowserBodyHost({ ...f, onPatchbayOwnerRequest: async ({ signal }) => {
    calls++; assert.equal(signal.aborted, false);
    await new Promise(resolve => { finish = resolve; });
    return { outcome: "Completed", evidenceId: "editor/exact-source" };
  } });
  try {
    owner.start(1);
    const first = owner.submitPatchbayInteraction({ sequence: 1 });
    const concurrent = await owner.submitPatchbayInteraction({ sequence: 2 });
    assert.equal(concurrent.pending_owner_request.application_revision, 7);
    assert.equal(calls, 1);
    finish();
    assert.equal((await first).pending_owner_request, null);
    assert.equal(dispositions, 1);
    assert.equal(calls, 1);
  } finally { owner.close(); }
});

test("Body acquisition reserves captured Mask slots and refuses shared placement identities", () => {
  const f = fixture();
  const maskPlacement = { placement_id: "mask-placement", gear_id: "mask-renderer",
    resources: [{ pool_id: "browser/face", class_id: "conduit.resource/face-slot@1", units: 1 }] };
  f.proposal.plan.mask_topologies = [{ face: { plot: { checked_plot_id: "checked/patchbay" } },
    chains: [{ plan: { fragments: [{ host_id: "host", boot_id: "boot", offer_generation: 1,
      placements: [maskPlacement] }] } }] }];
  const owner = acquireBrowserBodyHost(f);
  try {
    assert.equal(owner.observations().find(pool => pool.pool_id === "browser/face").unreserved_units, 2);
    assert.equal(f.outputRoot.children.length, 2);
  } finally { owner.close(); }
  const duplicate = fixture();
  duplicate.proposal.plan.mask_topologies = structuredClone(f.proposal.plan.mask_topologies);
  duplicate.proposal.plan.mask_topologies[0].chains[0].plan.fragments[0].placements[0].placement_id = "placement-0";
  assert.throws(() => acquireBrowserBodyHost(duplicate), /duplicate browser Body placement/);
});

test("selected Patchbay rendering starts without legacy output and ignores an inline canvas", async () => {
  for (const legacyOutput of [true, false]) {
  const f = fixture();
  const part = f.proposal.plan.plots[0];
  part.plot = { checked_plot_id: "checked/patchbay" };
  Object.assign(part.plan.fragments[0].placements[0], {
    kind_id: legacyOutput ? "application/retained" : "patchbay/accept-interaction",
    configuration: legacyOutput ? [{ key: "application", value: { Text: "patchbay" } }] : [],
  });
  f.proposal.plan.mask_topologies = [{ face: { plot: part.plot }, chains: [{ plan: { fragments: [{
    host_id: "host", boot_id: "boot", offer_generation: 1, placements: [{
      placement_id: "mask-slot", gear_id: "mask", resources: [{
        pool_id: "browser/face", class_id: "conduit.resource/face-slot@1", units: 1,
      }],
    }],
  }] } }] }];
  const start = f.api.conduit_browser_body_start;
  f.api.conduit_browser_body_start = length => {
    start(length);
    f.output({ schema: "conduit.browser/body-started@1", play: {
      active_play_id: "play", plan_id: "body-plan", wake_id: "wake", body_id: "body",
    }, progress: legacyOutput ? { effect_kind: "manifestation", host_id: "host", boot_id: "boot",
      active_play_id: "play", plan_id: "partition", placement_id: "placement-0", request_sequence: 0,
      checked_plot_id: "checked/patchbay", face_kind: "face/application-view", application_view: [255],
    } : { schema: "conduit.browser/pending-effects@1", disposition: "externally_admitted_input", active_play_id: "play", pending_effects: 0 } });
    return 0;
  };
  f.api.conduit_browser_patchbay_observation = () => {
    f.output({ schema: "conduit.browser/patchbay-observation@1", body_plan_id: "body-plan",
      active_play_id: "play", owner_checked_plot_id: "checked/patchbay", face: { basis: { body_id: "body" } },
      mask_show: null, interaction_admitted: false, publication: { effect: { placement_id: "mask-slot", show_id: "canonical-show" } },
    }); return 0;
  };
  assert.throws(() => acquireBrowserBodyHost(f), /canonical Patchbay requires a selected browser Face renderer/);
  assert.equal(f.outputRoot.children.length, 0);
  assert.equal(f.count().starts, 0);
  let rendered = 0;
  let presented;
  const presentation = new Promise(resolve => { presented = resolve; });
  const owner = acquireBrowserBodyHost({ ...f, onPatchbayPublication: ({ root, signal }) => {
    rendered++; presented(); assert.equal(root.dataset.placementId, "mask-slot"); assert.equal(signal.aborted, false);
  } });
  try {
    owner.start(1);
    const running = owner.run();
    if (legacyOutput) await running;
    else { await presentation; owner.close(); await running; }
    assert.equal(rendered, 1);
  }
  finally { owner.close(); }
  }
});


test('legacy Patchbay proposals do not require a canonical startup observation', async () => {
  const f = fixture();
  const part = f.proposal.plan.plots[0];
  part.plot = { checked_plot_id: 'checked/patchbay' };
  Object.assign(part.plan.fragments[0].placements[0], {
    kind_id: 'application/retained', configuration: [{ key: 'application', value: { Text: 'patchbay' } }],
  });
  f.api.conduit_browser_patchbay_observation = () => { throw new Error('not a canonical route'); };
  const owner = acquireBrowserBodyHost(f);
  try { owner.start(1); await owner.run(); assert.equal(f.outputRoot.children[0].textContent, 'Greeting: hello'); }
  finally { owner.close(); }
});

test("the acquired civil clock returns a fixed reply for its exact planned placement", async () => {
  const f = fixture();
  const clock = f.proposal.plan.plots[0].plan.fragments[0].placements[0];
  clock.resources = [{ pool_id: "browser/civil-clock", class_id: "conduit.resource/browser-civil-clock-slot@1", units: 1 }];
  clock.host_calls = [{ contract_id: "conduit.host/browser-civil-clock@1", maximum_output_bytes: 28 }];
  clock.configuration = [{ key: "timezone", value: { Text: "America/Los_Angeles" } }];
  f.outputRoot.ownerDocument.defaultView.Date = { now: () => 1_793_523_600_876 };
  let reply;
  f.api.conduit_browser_body_start = () => {
    f.output({
      schema: "conduit.browser/body-started@1",
      play: { active_play_id: "play", plan_id: "body-plan", wake_id: "wake", body_id: "body" },
      progress: {
        host_id: "host", boot_id: "boot", active_play_id: "play", plan_id: "partition",
        placement_id: "placement-0", request_sequence: 0,
        effect_kind: "civil-clock-observation", maximum_output_bytes: 28,
      },
    });
    return 0;
  };
  const complete = f.api.conduit_browser_plot_complete_effect;
  f.api.conduit_browser_plot_complete_effect = (play, placement, sequence, length) => {
    const bytes = new Uint8Array(f.api.memory.buffer, 128 * 1024 + play + placement, length);
    reply = Uint8Array.from(bytes);
    return complete(play, placement, sequence, length);
  };
  assert.throws(() => {
    clock.host_calls[0].maximum_output_bytes = 27;
    acquireBrowserBodyHost(f);
  }, /differs from its planned operation/);
  clock.host_calls[0].maximum_output_bytes = 28;
  const owner = acquireBrowserBodyHost(f);
  assert.equal(owner.observations()[0].unreserved_units, 1);
  owner.start(1);
  try {
    assert.equal((await owner.run()).disposition, "completed");
    assert.equal(reply.length, 28);
    assert.equal(new DataView(reply.buffer).getBigUint64(0, true), 1_793_523_600_876n);
    assert.equal(new TextDecoder().decode(reply.subarray(10)), "2026-11-0101:00:00");
  } finally {
    owner.close();
  }
});

test("Ambient Home hands its selected deck to the same placement as the civil clock", async () => {
  const f = fixture({ immediate: true });
  const placement = f.proposal.plan.plots[0].plan.fragments[0].placements[0];
  const wallpaper = { pool_id: "browser/wallpaper", class_id: "conduit.resource/browser-wallpaper-slot@1", units: 1 };
  const clock = { pool_id: "browser/civil-clock", class_id: "conduit.resource/browser-civil-clock-slot@1", units: 1 };
  Object.assign(placement, {
    implementation_id: "browser/ambient-home-observation@1",
    kind_id: "ambient/resident-observation",
    resources: [wallpaper],
    host_calls: [{ contract_id: "conduit.host/browser-civil-clock@1", maximum_input_bytes: 0, maximum_output_bytes: 28 }],
    configuration: [{ key: "timezone", value: { Text: "America/Los_Angeles" } }],
  });
  const wallpaperDeck = { reason: "provider-unavailable" };
  assert.throws(() => acquireBrowserBodyHost({ ...f, wallpaperDeck }), /both planned observation resources/);
  placement.resources.push(clock);
  assert.throws(() => acquireBrowserBodyHost(f), /differs from its prepared Host resource/);
  const owner = acquireBrowserBodyHost({ ...f, wallpaperDeck });
  try {
    assert.deepEqual(owner.observations().map(row => [row.pool_id, row.unreserved_units]), [
      ["browser/wallpaper", 1], ["browser/civil-clock", 1],
    ]);
    owner.start(1);
    assert.equal((await owner.run()).disposition, "completed");
    assert.deepEqual(f.request().wallpaper, {
      placement_id: placement.placement_id,
      observation: JSON.stringify(wallpaperDeck),
    });
  } finally {
    owner.close();
  }
});

test("one planned Home manifestation keeps clock and unavailable wallpaper on the same Face", async () => {
  const f = fixture({
    text: "2026-11-01 · 01:00:00 · America/Los_Angeles",
    manifestation: {
      face_kind: "face/resident-ambient-home",
      wallpaper: { status: "unavailable", reason: "provider-unavailable" },
    },
  });
  const document = f.outputRoot.ownerDocument;
  const createElement = document.createElement;
  document.createElement = () => ({
    ...createElement(),
    ownerDocument: document,
    querySelector() { return null; },
    replaceChildren(...children) { this.children = children; },
  });
  const owner = acquireBrowserBodyHost(f);
  try {
    owner.start(1);
    assert.equal((await owner.run()).disposition, "completed");
    assert.equal(f.outputRoot.children.length, 1);
    const [face] = f.outputRoot.children;
    assert.equal(face.dataset.placementId, "placement-0");
    assert.equal(face.dataset.activePlayId, "play");
    assert.equal(face.dataset.faceKind, "face/resident-ambient-home");
    const [wallpaper, clock] = face.children;
    assert.equal(wallpaper.dataset.ambientHomeWallpaper, "");
    assert.equal(wallpaper.textContent, "Wallpaper unavailable: provider-unavailable");
    assert.equal(clock.dataset.ambientHomeClock, "");
    assert.equal(clock.textContent, "2026-11-01 · 01:00:00 · America/Los_Angeles");
  } finally {
    owner.close();
  }
});

test("two independent readers bind one deck, reject excess demand and release once", async () => {
  const f = fixture({ immediate: true });
  const placements = f.proposal.plan.plots[0].plan.fragments[0].placements;
  const wallpaper = { pool_id: "browser/wallpaper", class_id: "conduit.resource/browser-wallpaper-slot@1", units: 1 };
  const clock = { pool_id: "browser/civil-clock", class_id: "conduit.resource/browser-civil-clock-slot@1", units: 1 };
  const civilCall = { contract_id: "conduit.host/browser-civil-clock@1", maximum_input_bytes: 0, maximum_output_bytes: 28 };
  const configuration = [{ key: "timezone", value: { Text: "America/Los_Angeles" } }];
  Object.assign(placements[0], {
    implementation_id: "browser/ambient-home-observation@1", kind_id: "ambient/resident-observation",
    resources: [wallpaper, clock], host_calls: [civilCall], configuration,
  });
  placements.push({
    placement_id: "image", implementation_id: "browser/ambient-wallpaper@1", resources: [wallpaper],
    host_calls: [{ contract_id: "conduit.host/browser-wallpaper-clock@1", maximum_input_bytes: 0, maximum_output_bytes: 8 }],
  }, {
    placement_id: "clock", implementation_id: "browser/ambient-clock-weather@1", resources: [clock],
    host_calls: [civilCall], configuration,
  });
  let releases = 0;
  const options = { ...f, wallpaperDeck: { reason: "provider-unavailable", release() { releases++; } } };
  for (const reader of [placements[1], placements[2]]) {
    placements.push({ ...reader, placement_id: "extra" });
    assert.throws(() => acquireBrowserBodyHost(options), /binding differs/);
    placements.pop();
  }
  assert.equal(f.count().starts, 0);
  const owner = acquireBrowserBodyHost(options);
  try {
    assert.deepEqual(owner.observations().map(row => [row.pool_id, row.unreserved_units]), [
      ["browser/wallpaper", 2], ["browser/civil-clock", 2],
    ]);
    owner.start(1);
    assert.equal((await owner.run()).disposition, "completed");
    assert.deepEqual(f.request().wallpaper, {
      placement_id: "placement-0", second_placement_id: "image",
      observation: JSON.stringify({ reason: "provider-unavailable" }),
    });
  } finally {
    owner.close();
    owner.close();
  }
  assert.equal(releases, 1);
});
