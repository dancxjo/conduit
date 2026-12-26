import test from "node:test";
import assert from "node:assert/strict";
import { registerHooks } from "node:module";
// The host configuration imports files laid out only in staged products.
// No Stem provider is used here; make any accidental call fail explicitly.
const hook = registerHooks({
  resolve(specifier, context, nextResolve) {
    if (specifier === "./workspace-host-configuration.mjs" &&
        context.parentURL?.endsWith("/workspace-session.mjs")) {
      return { url: "data:text/javascript,export function prepareWorkspaceStemProvider(){throw Error('Stem outside fixture')}", shortCircuit: true };
    }
    return nextResolve(specifier, context);
  }
});
const { openWorkspaceSession } = await import("../../targets/browser/workspace/workspace-session.mjs");
hook.deregister();
import { runtime } from "../../targets/browser/host/assets/browser-runtime-bridge-fixture.mjs";

// Finite ABI mock with Rust's exact-tail acknowledgement rule. This is a
// workspace scheduling proof, not a Rust Body or IndexedDB integration proof.
function fixture(records = new Map(), profile = "durable") {
  const api = runtime({ inputPointer: 65536, inputCapacity: 4096, outputCapacity: 4096 });
  const body = { schema: "conduit.workspace/body@1", evidence: { body_id: "body/fixture" } };
  const pending = [];
  const acknowledgements = [];
  const actions = [];
  let ordinal = 0;
  let beforeBatch;
  function archive() {
    const item = { body_id: body.evidence.body_id, ordinal: ++ordinal, digest: Array(32).fill(ordinal), fixture: "archive" };
    body.evidence.compaction = { sealed_segments: ordinal, archive_head_digest: item.digest };
    pending.push(item);
    return item;
  }
  const snapshot = () => ({ ...body, pending_archives: structuredClone(pending) });
  const reply = (value, status = 0) => {
    api.setWorkspaceOutput(new TextEncoder().encode(JSON.stringify(value)));
    return status;
  };
  api.conduit_workspace_request = length => {
    const request = JSON.parse(new TextDecoder().decode(new Uint8Array(api.memory.buffer, 65536, length)));
    actions.push(request.action);
    switch (request.action) {
      case "Arrive": case "Current": case "OpenAdmitted": return reply(body);
      case "Restore": return reply(body);
      case "Durable": return reply(snapshot());
      case "AcknowledgeArchives": {
        if (JSON.stringify(pending.at(-1)?.digest) !== JSON.stringify(request.head_digest)) {
          return reply({ code: "HistoryArchivePersistenceRequired", message: "Workspace refused: ArchivePersistenceRequired" }, -1);
        }
        acknowledgements.push(request.head_digest[0]);
        pending.splice(0);
        return reply(body);
      }
      case "CreateInvitation": return reply({ schema: "test/invitation", invitation_id: "fixture-invite" });
      case "Lull": archive(); return reply(body);
      case "AdmitInvitation": archive(); return reply({ schema: "conduit.workspace/admission-receipt@1", body, durable: snapshot() });
      case "SelectPlot": return reply({ message: "Not admitted", code: "UninstalledPlot" }, -1);
      default: throw Error("unexpected " + request.action);
    }
  };
  const storage = {
    async readJson(key) { return records.has(key) ? structuredClone(records.get(key)) : null; },
    async readJsonGeneration(key) { return records.has(key) ? JSON.stringify(records.get(key)) : null; },
    async compareExchangeJsonBatch(key, expected, entries) {
      await beforeBatch?.();
      if (expected !== (records.has(key) ? JSON.stringify(records.get(key)) : null)) throw Error('retained JSON changed before publication');
      const next = new Map(records);
      for (const { key, value, immutable } of entries) {
        if (immutable && next.has(key)) assert.deepEqual(next.get(key), value);
        next.set(key, structuredClone(value));
      }
      for (const [key, value] of next) records.set(key, value);
    },
  };
  const session = openWorkspaceSession({ host: { runtime: api, hostId: "host/fixture", bootId: "boot/fixture", profile, membership: { advertisement: () => ({}) } }, storage });
  return {
    session, archive, actions, pending, records, acknowledgements,
    failNextBatch() { beforeBatch = async () => { beforeBatch = null; throw Error('fixture storage refused'); }; },
    blockNextBatch() {
      let entered, release;
      const started = new Promise(resolve => { entered = resolve; });
      const gate = new Promise(resolve => { release = resolve; });
      beforeBatch = async () => { beforeBatch = null; entered(); await gate; };
      return { started, release };
    },
  };
}

test("overlapping retain and invite acknowledge the same archive only once", async () => {
  const f = fixture();
  await f.session.arrive();
  f.archive();
  const gate = f.blockNextBatch();
  const first = f.session.save();
  await gate.started;
  const invitation = f.session.createInvitation(new Uint8Array(32), new Uint8Array(32), 1000);
  gate.release();
  await first;
  assert.equal((await invitation).invitation_id, "fixture-invite");
  assert.deepEqual(f.acknowledgements, [1]);
  assert.equal(f.pending.length, 0);
  assert.equal(f.session.persistenceFailure(), null);
});

test("a concurrent lifecycle mutation cannot move the pending tail before the archive commits", async () => {
  const f = fixture();
  await f.session.arrive();
  f.archive();
  const gate = f.blockNextBatch();
  const first = f.session.save();
  await gate.started;
  const second = f.session.lull(null);
  const both = Promise.all([first, second]);
  gate.release();
  await both;
  assert.deepEqual(f.acknowledgements, [1, 2]);
  assert.equal(f.pending.length, 0);
  assert.equal(f.records.size, 3);
});

test("admission persists sealed segments atomically and acknowledges them before receipt delivery", async () => {
  const f = fixture();
  await f.session.arrive();
  await f.session.admitInvitation({}, {}, 1000);
  assert.equal(f.pending.length, 0);
  assert.deepEqual(f.acknowledgements, [1]);
  assert.ok(f.records.has("body-history/1-" + "01".repeat(32)));
});

test("ordinary request refusal does not latch persistence failure", async () => {
  const f = fixture();
  await f.session.arrive();
  await assert.rejects(async () => f.session.selectPlot({}), /Not admitted/);
  await f.session.save();
  assert.equal(f.session.persistenceFailure(), null);
});

test("a failed archive transaction cannot acknowledge or admit a later invite", async () => {
  const f = fixture();
  await f.session.arrive();
  const previous = structuredClone(f.records.get("body-session"));
  f.archive();
  f.failNextBatch();
  await assert.rejects(f.session.save(), /fixture storage refused/);
  await assert.rejects(f.session.settled(), /fixture storage refused/);
  await assert.rejects(f.session.createInvitation(new Uint8Array(32), new Uint8Array(32)), /fixture storage refused/);
  assert.equal(f.actions.includes("CreateInvitation"), false);
  assert.deepEqual(f.acknowledgements, []);
  assert.equal(f.pending.length, 1);
  assert.deepEqual(f.records.get("body-session"), previous);
  assert.equal(f.session.persistenceFailure()?.message, "fixture storage refused");
});

test("an invitation cannot be delivered until its queued preceding archive transaction commits", async () => {
  const f = fixture();
  await f.session.arrive();
  f.archive();
  const gate = f.blockNextBatch();
  const preceding = f.session.save();
  await gate.started;
  const invitation = f.session.createInvitation(new Uint8Array(32), new Uint8Array(32));
  await Promise.resolve();
  assert.equal(f.actions.includes("CreateInvitation"), false);
  gate.release();
  await preceding;
  await invitation;
  assert.deepEqual(f.acknowledgements, [1]);
});

test("restore preserves an already committed pending archive without acknowledging it a second time", async () => {
  const f = fixture();
  const archived = f.archive();
  f.pending.splice(0);
  const previous = { schema:"conduit.workspace/body@1", evidence:{body_id:"body/fixture", compaction:{sealed_segments:archived.ordinal, archive_head_digest:archived.digest}}, pending_archives:[archived] };
  f.records.set("body-session", previous);
  const key = "body-history/1-" + "01".repeat(32);
  f.records.set(key, archived);
  await f.session.restore();
  assert.deepEqual(f.records.get(key), archived);
  assert.deepEqual(f.acknowledgements, []);
  assert.equal(f.records.get("body-session").pending_archives.length, 0);
});

test("restore refuses to discard a retained pending segment that was not durably committed", async () => {
  const f = fixture();
  const archived = f.archive();
  f.pending.splice(0);
  const previous = { schema:"conduit.workspace/body@1", evidence:{body_id:"body/fixture", compaction:{sealed_segments:archived.ordinal, archive_head_digest:archived.digest}}, pending_archives:[archived] };
  f.records.set("body-session", previous);
  await assert.rejects(f.session.restore(), /Retained archive is not durably committed/);
  assert.equal(f.actions.includes("Restore"), false);
  assert.deepEqual(f.records.get("body-session"), previous);
});

test("restore refuses foreign or stale pending archive identity even when matching bytes are present", async () => {
  for (const defect of ["foreign", "stale-head", "pressure"]) {
    const f = fixture();
    const archived = f.archive();
    f.pending.splice(0);
    const snapshot = { schema:"conduit.workspace/body@1",
      evidence:{body_id:"body/fixture", compaction:{sealed_segments:archived.ordinal, archive_head_digest:archived.digest}},
      pending_archives:[archived] };
    if (defect === "foreign") archived.body_id = "body/foreign";
    if (defect === "stale-head") snapshot.evidence.compaction.archive_head_digest = Array(32).fill(2);
    if (defect === "pressure") snapshot.pending_archives = Array(9).fill(archived);
    f.records.set("body-session", snapshot);
    f.records.set("body-history/1-" + "01".repeat(32), archived);
    await assert.rejects(f.session.restore(), /Retained archive is not durably committed|Retained archive list is invalid/);
    assert.equal(f.actions.includes("Restore"), false);
    assert.deepEqual(f.acknowledgements, []);
    assert.deepEqual(f.records.get("body-session"), snapshot);
  }
});


test("a stale Workspace cannot overwrite a newer generation even with no pending archives", async () => {
  const first = fixture();
  await first.session.arrive();
  const stale = fixture(first.records);
  await stale.session.restore();
  first.archive();
  await first.session.save();
  const retained = structuredClone(first.records.get("body-session"));
  await assert.rejects(stale.session.save(), /retained JSON changed before publication/);
  assert.deepEqual(first.records.get("body-session"), retained);
  assert.equal(stale.session.persistenceFailure()?.message, "retained JSON changed before publication");
  await assert.rejects(stale.session.createInvitation(new Uint8Array(32), new Uint8Array(32)), /retained JSON changed/);
  assert.equal(stale.actions.includes("CreateInvitation"), false);
});

test("a new unobserved Workspace may not replace an existing retained generation", async () => {
  const first = fixture();
  await first.session.arrive();
  first.archive(); await first.session.save();
  const retained = structuredClone(first.records.get("body-session"));
  const unobserved = fixture(first.records);
  await assert.rejects(unobserved.session.arrive(), /retained JSON changed before publication/);
  assert.deepEqual(first.records.get("body-session"), retained);
  assert.equal(unobserved.acknowledgements.length, 0);
});


test("ephemeral admitted guest does not publish or acknowledge the owner's durable generation", async () => {
  const owner = fixture();
  await owner.session.arrive(); owner.archive(); await owner.session.save();
  const retained = structuredClone(owner.records.get("body-session"));
  const guest = fixture(owner.records, "ephemeral");
  assert.equal(await guest.session.restore(), null);
  await guest.session.openAdmitted({ evidence: retained.evidence, admission: {} });
  await guest.session.save();
  assert.deepEqual(owner.records.get("body-session"), retained);
  guest.archive();
  await assert.rejects(guest.session.save(), /Ephemeral Host has no durable archive backing/);
  assert.deepEqual(guest.acknowledgements, []);
  assert.equal(guest.pending.length, 1);
  await assert.rejects(guest.session.createInvitation(new Uint8Array(32), new Uint8Array(32)), /no durable archive backing/);
  assert.equal(guest.actions.includes("CreateInvitation"), false);
  assert.deepEqual(owner.records.get("body-session"), retained);
});
