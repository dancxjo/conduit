import test from "node:test";
import assert from "node:assert/strict";
import { createBodyInputRouting } from "../../targets/browser/host/assets/browser-body-input.mjs";

function setup() {
  let selected = "notes", waiting;
  const plots = ["notes", "morse"].map(plot => ({ plot: { checked_plot_id: plot }, plan: { fragments: [{ placements: [{ placement_id: `${plot}/keys`, kind_id: "input/keyboard" }] }] } }));
  const routing = createBodyInputRouting({ plots, foreground: () => selected, maximumPlacements: 32 });
  routing.attach({ nextKeyboard: () => new Promise((resolve, reject) => { waiting = { resolve, reject }; }) });
  const next = (plot, signal = new AbortController().signal) => routing.next("keyboard", `${plot}/keys`, signal);
  const capture = (usage, phase = 0) => {
    const canonical_bytes = Uint8Array.of(usage, phase, 0);
    return { canonical_bytes, delivery_plot: routing.capture("keyboard", canonical_bytes) };
  };
  const send = async event => {
    assert.ok(waiting, "one acquired reader is armed");
    const pending = waiting; waiting = null; pending.resolve(event);
    await Promise.resolve();
  };
  const close = () => { routing.close(); waiting?.reject(new Error("closed")); };
  return { routing, next, capture, send, close, select(plot) { selected = plot; } };
}

test("foreground changes route future keys while preserving background pending requests", async () => {
  const f = setup();
  let notesDone = false;
  const notes = f.next("notes").then(value => { notesDone = true; return value; });
  const morse = f.next("morse");
  f.select("morse");
  await f.send(f.capture(4));
  assert.equal((await morse).delivery_plot, "morse");
  assert.equal(notesDone, false);
  f.select("notes");
  await f.send(f.capture(5));
  assert.equal((await notes).delivery_plot, "notes");
  f.close();
});

test("queued keys retain capture focus and held-key releases stay with their press", async () => {
  const f = setup();
  const first = f.next("notes");
  const down = f.capture(4);
  f.select("morse");
  await f.send(down);
  assert.equal((await first).delivery_plot, "notes");
  await f.send(f.capture(4, 1));
  assert.equal((await f.next("notes")).canonical_bytes[1], 1);
  const next = f.next("morse");
  await f.send(f.capture(4));
  assert.equal((await next).delivery_plot, "morse");
  f.close();
});

test("cancelling one input request does not cancel another plot's request", async () => {
  const f = setup();
  const controller = new AbortController();
  const cancelled = assert.rejects(f.next("notes", controller.signal), { code: "Cancelled" });
  const morse = f.next("morse");
  controller.abort();
  await cancelled;
  f.select("morse");
  await f.send(f.capture(4));
  assert.equal((await morse).delivery_plot, "morse");
  f.close();
});

test("uninstalled identities and duplicate requests refuse without consuming input", async () => {
  const f = setup();
  const first = f.next("notes");
  await assert.rejects(f.next("notes"), /already has a pending/);
  await assert.rejects(f.next("unknown"), /outside the admitted/);
  f.select("unknown");
  assert.throws(() => f.capture(4), /outside the admitted/);
  f.select("notes");
  await f.send(f.capture(4));
  assert.equal((await first).delivery_plot, "notes");
  f.close();
});

test("ordered pressure terminates only the affected Plot stream", async () => {
  const f = setup();
  const notes = f.next("notes");
  f.select("morse");
  for (let usage = 4; usage < 13; usage++) await f.send(f.capture(usage));
  await assert.rejects(f.next("morse"), { code: "Pressure" });
  f.select("notes");
  await f.send(f.capture(20));
  assert.equal((await notes).canonical_bytes[0], 20);
  assert.deepEqual(f.routing.pressure().map(({ plot, occupancy, terminal }) => ({ plot, occupancy, terminal })), [
    { plot: "morse", occupancy: 0, terminal: "Pressure" },
    { plot: "notes", occupancy: 0, terminal: null },
  ]);
  f.close();
});

test('pointer delivery follows its captured Plot and unrelated input cannot fill its queue', async () => {
  let selected = 'pointer', consume, stopped = false;
  const plots = ['pointer', 'notes'].map(plot => ({ plot: { checked_plot_id: plot }, plan: { fragments: [{ placements: [{ placement_id: `${plot}/input`, kind_id: plot === 'pointer' ? 'input/pointer-source' : 'input/keyboard' }] }] } }));
  const routing = createBodyInputRouting({ plots, foreground: () => selected, maximumPlacements: 32 });
  routing.attach({ observePointer(listener) { consume = listener; return () => { stopped = true; }; } });
  const signal = new AbortController().signal;
  const waiting = routing.next('pointer', 'pointer/input', signal);
  const event = { position_x: 250000, delivery_plot: routing.capture('pointer', null) };
  selected = 'notes';
  for (let i = 0; i < 100; i++) assert.equal(routing.capture('pointer', null), null);
  assert.equal(routing.capture('button', { pressed: true }), null);
  consume(event);
  assert.equal((await waiting).position_x, 250000);
  await assert.rejects(routing.next('pointer', 'notes/input', signal), { code: 'StalePlacement' });
  routing.close();
  assert.equal(stopped, true);
});

test("pointer pressure coalesces 100,000 observations through one reusable slot", async () => {
  let consume;
  const plots = [{ plot: { checked_plot_id: "theremin" }, plan: { fragments: [{ placements: [{ placement_id: "theremin/pointer", kind_id: "input/pointer-source" }] }] } }];
  const routing = createBodyInputRouting({ plots, foreground: () => "theremin", maximumPlacements: 1 });
  routing.attach({ observePointer(listener) { consume = listener; return () => {}; } });
  const signal = new AbortController().signal;
  const first = routing.next("pointer", "theremin/pointer", signal);
  for (let sequence = 0; sequence < 100_000; sequence += 1) {
    consume(Object.freeze({
      schema: "input/pointer-event@1",
      delivery_plot: routing.capture("pointer", null),
      position_x: sequence,
      position_y: sequence * 2,
      delta_x: 1,
      delta_y: -1,
      primary_pressed: sequence % 2 === 0,
      coalesced: 0,
      dropped: 0,
      queue_capacity: 1,
      sequence,
    }));
  }
  assert.equal((await first).sequence, 0);
  const latest = await routing.next("pointer", "theremin/pointer", signal);
  assert.equal(latest.sequence, 99_999);
  assert.equal(latest.position_x, 99_999);
  assert.equal(latest.primary_pressed, false);
  assert.equal(latest.delta_x, 99_999);
  assert.equal(latest.delta_y, -99_999);
  assert.equal(latest.coalesced, 99_998);
  assert.deepEqual(routing.pressure(), [{
    kind: "pointer", plot: "theremin", capacity: 1, occupancy: 0,
    accepted: 100_000, delivered: 2, coalesced: 99_998, dropped: 0,
    refusals: 0, terminal: null,
  }]);
  routing.close();
});

test("ordered storage is reusable across repeated queue wraparound", async () => {
  const f = setup();
  for (let sequence = 0; sequence < 1_024; sequence += 1) {
    const pending = f.next("notes");
    await f.send(f.capture(4 + (sequence % 20), sequence % 2));
    const value = await pending;
    assert.equal(value.canonical_bytes[0], 4 + (sequence % 20));
    assert.equal(value.canonical_bytes[1], sequence % 2);
  }
  assert.deepEqual(f.routing.pressure(), [{
    kind: "keyboard", plot: "notes", capacity: 8, occupancy: 0,
    accepted: 1_024, delivered: 1_024, coalesced: 0, dropped: 0,
    refusals: 0, terminal: null,
  }]);
  f.close();
});

test("withdrawal flushes queued captures and preserves only funded waiters", async () => {
  const f = setup();
  const pending = f.next("notes");
  f.select("morse");
  await f.send(f.capture(4));
  f.routing.withdrawFocus({ code: "FocusLost" });
  assert.equal(f.routing.pressure()[0].occupancy, 0);
  assert.equal(f.capture(5).delivery_plot, null);
  f.routing.resumeFocus();
  f.select("notes");
  await f.send(f.capture(6));
  assert.equal((await pending).canonical_bytes[0], 6);
  f.close();
});

test("a delivered press without its release and page loss cannot regain input", async () => {
  for (const code of ["FocusLost", "PageLost"]) {
    const f = setup();
    const down = f.next("notes");
    await f.send(f.capture(4));
    await down;
    const next = f.next("notes");
    f.routing.withdrawFocus(Object.assign(new Error(code), { code }));
    const expected = code === "PageLost" ? code : "InputContinuityLost";
    await assert.rejects(next, { code: expected });
    f.routing.resumeFocus();
    await assert.rejects(f.next("notes"), { code: expected });
    f.close();
  }
});

test("blur drops the coalesced pointer slot and fences callbacks from the old capture", async () => {
  const plots = [{ plot: { checked_plot_id: "pointer" }, plan: { fragments: [{ placements: [
    { placement_id: "p", kind_id: "input/pointer-source" },
  ] }] } }];
  const routing = createBodyInputRouting({ plots, foreground: () => "pointer", maximumPlacements: 1 });
  let consume;
  routing.attach({ observePointer(send) { consume = send; return () => {}; } });
  const next = () => routing.next("pointer", "p", new AbortController().signal);
  const event = sequence => ({ sequence, primary_pressed: false, delivery_plot: "pointer" });
  const first = next();
  consume(event(0));
  await first;
  consume(event(1)); consume(event(2));
  const stale = consume;
  routing.withdrawFocus({ code: "PageInactive" });
  assert.equal(routing.pressure()[0].occupancy, 0);
  assert.equal(routing.pressure()[0].dropped, 1);
  const pending = next();
  routing.resumeFocus();
  stale(event(3));
  consume(event(4));
  assert.equal((await pending).sequence, 4);
  routing.close();
});

test("native disclosure and an unselected route do not take pointer capture", async () => {
  const { openBrowserHumanInput } = await import("../../targets/browser/host/assets/browser-human-input.mjs");
  const surface = new EventTarget();
  const window = new EventTarget();
  surface.ownerDocument = { defaultView: window, visibilityState: "visible" };
  const captures = [];
  surface.setPointerCapture = id => captures.push(id);
  const calls = [];
  let selected = false, control = false;
  const boot = { host_id: "host", boot_id: "boot", implementations: ["browser/pointer-events@1"] };
  const owner = openBrowserHumanInput({ target: surface, boot, routeInput(kind, value) {
    calls.push([kind, value.pressed]);
    return selected ? "plot" : null;
  } });
  const pointer = (type, buttons) => {
    const event = Object.assign(new Event(type), { pointerId: 3, buttons });
    event.composedPath = () => [control ? { closest: selector => selector.includes("summary") } : surface];
    surface.dispatchEvent(event);
  };
  const down = owner.nextButton();
  control = true;
  pointer("pointerdown", 1);
  control = false;
  pointer("pointerup", 0);
  assert.deepEqual(calls, []);
  pointer("pointerdown", 1);
  pointer("pointerup", 0);
  assert.deepEqual(captures, []);
  selected = true;
  pointer("pointerdown", 1);
  assert.equal((await down).pressed, true);
  const up = owner.nextButton();
  control = true;
  pointer("pointerup", 0);
  assert.equal((await up).pressed, false);
  assert.deepEqual(captures, [3]);
  owner.close();
});

test("a pointer release returns to the Plot that received its press after foreground changes", async () => {
  let selected = "first", consume;
  const plots = ["first", "second"].map(plot => ({
    plot: { checked_plot_id: plot },
    plan: { fragments: [{ placements: [{ placement_id: plot, kind_id: "input/pointer-source" }] }] },
  }));
  const routing = createBodyInputRouting({ plots, foreground: () => selected, maximumPlacements: 2 });
  routing.attach({ observePointer(callback) { consume = callback; return () => {}; } });
  const next = plot => routing.next("pointer", plot, new AbortController().signal);
  const observe = (sequence, pressed) => {
    const delivery_plot = routing.capture("pointer", { pressed });
    consume({ sequence, primary_pressed: pressed, delivery_plot });
    return delivery_plot;
  };
  const press = next("first");
  assert.equal(observe(0, true), "first");
  assert.equal((await press).primary_pressed, true);
  selected = "second";
  const release = next("first");
  assert.equal(observe(1, false), "first");
  assert.equal((await release).primary_pressed, false);
  const hover = next("second");
  assert.equal(observe(2, false), "second");
  assert.equal((await hover).sequence, 2);
  routing.close();
});
