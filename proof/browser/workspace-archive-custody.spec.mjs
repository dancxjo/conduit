// Real Workspace, real IndexedDB, real WASM. Each test gets a disposable
// browser context. No live Body, synthetic archive, or replacement ABI.
import { expect, test } from "@playwright/test";
import { BROWSER_COLD_PREPARATION_MS } from "./browser-preparation.mjs";
import { enterMemoryText, memoryEditor } from "./workspace-editor.mjs";
import { startStaticProduct } from "./static-product-server.mjs";

let entrance;
test.use({ trace: "off" }); // Do not retain even disposable invitation capabilities.
test.beforeEach(async () => { entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/"); });
test.afterEach(() => entrance?.child.kill());
const current = page => page.evaluate(() => globalThis.__conduitWorkspace?.current());
const settled = page => page.evaluate(() => globalThis.__conduitWorkspace.settled());
const playState = (page, state) => expect(page.locator("[data-play-state]")).toHaveText(state, { timeout: BROWSER_COLD_PREPARATION_MS });
const memory = page => page.getByLabel("Your plots").getByRole("button", { name: "Memory Lantern", exact: true });
async function arrived(page) {
  await expect.poll(async () => Boolean((await current(page))?.here_part_id), { timeout: BROWSER_COLD_PREPARATION_MS }).toBe(true);
  await settled(page);
  return current(page);
}
async function birth(page) {
  await page.goto(entrance.url);
  await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
  await page.getByLabel("Friendly Body name", { exact: true }).fill("Archive custody proof");
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  return arrived(page);
}
async function wake(page) {
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await playState(page, "Playing");
}
async function lull(page) {
  await page.getByRole("button", { name: "lull body", exact: true }).click();
  await playState(page, "Lulled");
  await settled(page);
}
async function pending(page) {
  // Exact installed read-only Durable observation; no mutation or ACK.
  return page.evaluate(async () => {
    const { bindBrowserRuntimeBridge } = await import(new URL("browser-runtime-bridge.mjs", location.href).href);
    const bridge = bindBrowserRuntimeBridge(globalThis.__conduitWorkspace.host.runtime, { context: "archive custody observation" });
    const result = bridge.workspaceRequest({ action: "Durable" });
    if (result.status < 0) throw Error(result.outputJson?.message ?? "Durable observation refused");
    return (result.outputJson.pending_archives ?? []).map(a => ({
      ordinal: a.ordinal, digest: a.digest.map(b => b.toString(16).padStart(2, "0")).join(""),
    }));
  });
}
async function retained(page, bodyId) {
  // Only archive identities and snapshot hash leave the disposable storage.
  return page.evaluate(async id => {
    const db = await new Promise((resolve, reject) => {
      const open = indexedDB.open("conduit-browser-host-applications", 2);
      open.onsuccess = () => resolve(open.result);
      open.onerror = () => reject(open.error);
      open.onupgradeneeded = () => { open.transaction.abort(); reject(Error("Workspace storage was not initialized")); };
    });
    try {
      const records = await new Promise((resolve, reject) => {
        const request = db.transaction("application-state", "readonly").objectStore("application-state").getAll();
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
      });
      const snapshot = records.find(record => record.key === "body-session" && record.encoding === "json"
        && JSON.parse(record.value).evidence?.body_id === id);
      if (!snapshot) throw Error("Exact retained Body snapshot absent");
      const archives = records.filter(record => record.applicationIdentity === snapshot.applicationIdentity
        && record.applicationVersion === snapshot.applicationVersion && record.key.startsWith("body-history/"));
      const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(snapshot.value));
      return { hash: Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join(""),
        archives: archives.map(({ key, immutable }) => ({ key, immutable })).sort((a, b) => a.key.localeCompare(b.key)) };
    } finally { db.close(); }
  }, bodyId);
}
async function removeCommittedPendingHead(page, bodyId) {
  // Fault case only in this disposable context: a retained snapshot names an
  // exact genuinely generated segment, but the corresponding commit is lost.
  await page.evaluate(async id => {
    const db = await new Promise((resolve, reject) => {
      const open = indexedDB.open("conduit-browser-host-applications", 2);
      open.onsuccess = () => resolve(open.result);
      open.onerror = () => reject(open.error);
    });
    try {
      await new Promise((resolve, reject) => {
        const tx = db.transaction("application-state", "readwrite"), store = tx.objectStore("application-state"), get = store.getAll();
        get.onsuccess = () => {
          try {
            const record = get.result.find(item => item.key === "body-session" && item.encoding === "json"
              && JSON.parse(item.value).evidence?.body_id === id);
            if (!record) throw Error("No exact retained snapshot");
            const snapshot = JSON.parse(record.value), summary = snapshot.evidence.compaction;
            const digest = summary.archive_head_digest.map(b => b.toString(16).padStart(2, "0")).join("");
            const head = get.result.find(item => item.applicationIdentity === record.applicationIdentity
              && item.key === `body-history/${summary.sealed_segments}-${digest}`);
            if (!head?.immutable) throw Error("No exact committed archive head");
            snapshot.pending_archives = [JSON.parse(head.value)];
            const value = JSON.stringify(snapshot);
            store.put({ ...record, value, valueBytes: new TextEncoder().encode(value).length });
            store.delete(head.identity);
          } catch (error) { tx.abort(); reject(error); }
        };
        tx.oncomplete = () => resolve();
        tx.onabort = () => reject(tx.error ?? Error("Archive fault transaction aborted"));
      });
    } finally { db.close(); }
  }, bodyId);
}
async function contentionPage(context) {
  const page = await context.newPage(), url = new URL("/__archive-contention", entrance.url).href;
  await page.route(url, route => route.fulfill({ status: 200, contentType: "text/html", body: "<!doctype html><title>Disposable archive contention</title>" }));
  await page.goto(url);
  return page;
}
async function lockArchiveStore(page) {
  // A genuine competing readwrite transaction, holding only reads. No
  // storage values are set or deleted and no persistence code is replaced.
  await page.evaluate(() => new Promise((resolve, reject) => {
    const open = indexedDB.open("conduit-browser-host-applications", 2);
    open.onerror = () => reject(open.error);
    open.onupgradeneeded = () => { open.transaction.abort(); reject(Error("Workspace storage was not initialized")); };
    open.onsuccess = () => {
      const db = open.result, tx = db.transaction("application-state", "readwrite"), store = tx.objectStore("application-state");
      const end = performance.now() + 5000;
      globalThis.archiveLockHeld = false;
      globalThis.releaseArchiveLock = false;
      let first = true;
      const again = () => {
        const get = store.get("__archive_custody_read_only_contention__");
        get.onsuccess = () => {
          if (first) { first = false; globalThis.archiveLockHeld = true; resolve(); }
          if (!globalThis.releaseArchiveLock && performance.now() < end) again();
        };
        get.onerror = () => reject(get.error);
      };
      tx.oncomplete = () => { globalThis.archiveLockHeld = false; db.close(); };
      tx.onabort = () => { globalThis.archiveLockHeld = false; db.close(); reject(tx.error); };
      again();
    };
  }));
}
async function invite(page) {
  await page.getByRole("button", { name: "parts / hosts", exact: true }).click();
  await page.getByLabel("parts and hosts").getByRole("button", { name: "Invite another host", exact: true }).click();
}
async function joinOnce(page, context, body) {
  await invite(page);
  await expect(page.locator('[data-application-key="invitation-status"]')).toContainText("Single-use Body invitation");
  const link = await page.locator('[data-application-key="invitation-link"]').textContent();
  const joining = await context.newPage();
  await joining.addInitScript(() => {
    const put = IDBObjectStore.prototype.put;
    globalThis.guestContinuityWrites = 0;
    IDBObjectStore.prototype.put = function(value, ...args) {
      if (typeof value?.key === "string" && (value.key === "body-session" || value.key.startsWith("body-history/"))) globalThis.guestContinuityWrites++;
      return put.call(this, value, ...args);
    };
  });
  await joining.goto(link);
  await joining.getByRole("button", { name: "Join this body", exact: true }).click();
  await expect(joining.locator(".member-card")).toHaveCount(2);
  await expect(page.locator(".member-card")).toHaveCount(2);
  const guest = await current(joining);
  expect(guest.body_id).toBe(body.body_id);
  expect(guest.host_id).not.toBe(body.host_id);
  expect(await joining.evaluate(() => ({ profile: globalThis.__conduitWorkspace.host.profile, writes: globalThis.guestContinuityWrites })))
    .toEqual({ profile: "ephemeral", writes: 0 });
  const ownerRecord = await retained(page, body.body_id);
  expect(ownerRecord.hash).toBe((await retained(joining, body.body_id)).hash);
  await joining.close();
  await settled(page);
  return link;
}
async function reopen(page, context, original) {
  const old = await current(page);
  await page.close();
  const returned = await context.newPage();
  await returned.goto(entrance.url);
  const actual = await arrived(returned);
  expect(actual.body_id).toBe(original.body_id);
  expect(actual.here_part_id).toBe(original.here_part_id);
  expect(actual.initial_plots).toEqual(original.initial_plots);
  expect(actual.boot_id).not.toBe(old.boot_id);
  return returned;
}

test("an ordinary stale Workspace save cannot overwrite a competing durable generation", async ({ page }) => {
  test.setTimeout(120_000);
  const first = await birth(page);
  const before = await retained(page, first.body_id);
  // Keep the existing one-page Body ownership lock. Inject a competing
  // storage publication using a genuine newer Rust foreground snapshot and
  // an independent IndexedDB connection, not a second owning Workspace.
  await page.evaluate(async () => {
    const { bindBrowserRuntimeBridge } = await import(new URL("browser-runtime-bridge.mjs", location.href));
    const { openBrowserApplicationStorage } = await import(new URL("browser-application-storage.mjs", location.href));
    const bridge = bindBrowserRuntimeBridge(globalThis.__conduitWorkspace.host.runtime, { context: "generation custody proof" });
    const current = bridge.workspaceRequest({ action: "Current" }).outputJson;
    const next = current.evidence.body.workset.plots.find(plot => plot.checked_plot_id !== current.foreground.checked_plot_id);
    if (!next) throw Error("Expected a second installed foreground");
    const selected = bridge.workspaceRequest({ action: "SelectPlot", plot: next });
    if (selected.status < 0) throw Error("Existing Rust selection refused");
    const snapshot = bridge.workspaceRequest({ action: "Durable" }).outputJson;
    if (snapshot.foreground.checked_plot_id !== next.checked_plot_id) throw Error("Wrong competing foreground");
    const db = await new Promise((resolve, reject) => {
      const open = indexedDB.open("conduit-browser-host-applications", 2);
      open.onsuccess = () => resolve(open.result); open.onerror = () => reject(open.error);
    });
    const records = await new Promise((resolve, reject) => {
      const get = db.transaction("application-state", "readonly").objectStore("application-state").getAll();
      get.onsuccess = () => resolve(get.result); get.onerror = () => reject(get.error);
    });
    db.close();
    const record = records.find(record => record.key === "body-session" && JSON.parse(record.value).evidence?.body_id === snapshot.evidence.body_id);
    const competitor = await openBrowserApplicationStorage(record.applicationIdentity, record.applicationVersion, record.packageDigest, { implementationRegistry: ["browser/indexeddb@1"] });
    try {
      const expected = await competitor.readJsonGeneration("body-session");
      await competitor.compareExchangeJsonBatch("body-session", expected, [{ key: "body-session", value: snapshot }]);
    } finally { competitor.close(); }
  });
  const winner = await retained(page, first.body_id);
  expect(winner.hash).not.toBe(before.hash);
  await page.locator("button[data-checked-plot-id]").first().click();
  await expect(settled(page)).rejects.toThrow("retained JSON changed before publication");
  expect(await retained(page, first.body_id)).toEqual(winner);
});

test("ordinary overlapping retained Wake and foreground write acknowledge one committed archive and allow invitation", async ({ page, context }) => {
  test.setTimeout(120_000 + 10 * BROWSER_COLD_PREPARATION_MS);
  const first = await birth(page), lock = await contentionPage(context);
  let challenged = false;
  for (let i = 0; i < 10 && !challenged; i++) {
    for (const phase of ["wake", "lull"]) {
      await lockArchiveStore(lock);
      await page.getByRole("button", { name: phase + " body", exact: true }).click();
      if (phase === "lull") await expect.poll(async () => (await current(page))?.state, { timeout: 3000 }).toBe("LULLED");
      else await playState(page, "Preparing");
      const before = await pending(page);
      expect(await lock.evaluate(() => globalThis.archiveLockHeld)).toBe(true);
      if (before.length) {
        // The actual pending tail is held before and after an ordinary tab
        // click; the owner's queue must not capture or acknowledge it twice.
        await page.locator("button[data-checked-plot-id]").last().click({ timeout: 1000 });
        expect(await pending(page)).toEqual(before);
        expect(await lock.evaluate(() => globalThis.archiveLockHeld)).toBe(true);
      }
      await lock.evaluate(() => { globalThis.releaseArchiveLock = true; });
      await settled(page);
      await playState(page, phase === "wake" ? "Playing" : "Lulled");
      if (i === 0 && phase === "wake") {
        await enterMemoryText(page, "A retained authored document under contention.");
        await settled(page);
      }
      if (!before.length) continue;
      challenged = true;
      expect(await pending(page)).toEqual([]);
      const committed = await retained(page, first.body_id);
      expect(committed.archives).toEqual(expect.arrayContaining(before.map(a => ({ key: `body-history/${a.ordinal}-${a.digest}`, immutable: true }))));
      if (phase === "wake") {
        await memory(page).click();
        await expect(memoryEditor(page)).toHaveValue("A retained authored document under contention.");
        await lull(page);
      }
      await joinOnce(page, context, first);
      const returned = await reopen(page, context, first);
      expect((await retained(returned, first.body_id)).archives).toEqual(expect.arrayContaining(committed.archives));
      await returned.close();
      // No owning document remains. Reopening the deliberately missing
      // committed head must refuse instead of silently erasing custody.
      await removeCommittedPendingHead(lock, first.body_id);
      const damaged = await retained(lock, first.body_id);
      const refused = await context.newPage();
      await refused.goto(entrance.url);
      await expect(refused.locator("[data-workspace-notice]")).toContainText("Retained archive is not durably committed", { timeout: BROWSER_COLD_PREPARATION_MS });
      expect(await retained(lock, first.body_id)).toEqual(damaged);
      await refused.close();
      break;
    }
  }
  expect(challenged).toBe(true);
  await lock.close();
});

test("actual archive batch abort preserves old generation, refuses effects, then a fresh Boot retries", async ({ page, context }) => {
  test.setTimeout(120_000 + 10 * BROWSER_COLD_PREPARATION_MS);
  // Fault injection deliberately aborts the actual transaction after both
  // archive and active snapshot puts are enqueued; never fakes a storage result.
  await context.addInitScript(() => {
    const put = IDBObjectStore.prototype.put, archiveTransactions = new WeakSet();
    globalThis.abortArchiveBatch = false;
    globalThis.realArchiveAbort = false;
    IDBObjectStore.prototype.put = function(value, ...args) {
      const result = put.call(this, value, ...args);
      if (typeof value?.key === "string" && value.key.startsWith("body-history/")) archiveTransactions.add(this.transaction);
      if (globalThis.holdSelection && value?.key === "body-session") {
        // Hold only delivery of the real transaction completion. The old
        // foreground remains interactive while re-selection is being saved.
        globalThis.holdSelection = false;
        const transaction = this.transaction;
        const listen = transaction.addEventListener.bind(transaction);
        transaction.addEventListener = (type, listener, options) => {
          if (type !== "complete") return listen(type, listener, options);
          listen(type, event => {
            globalThis.releaseSelection = () => listener.call(transaction, event);
          }, options);
        };
      }
      if (globalThis.abortArchiveBatch && value?.key === "body-session" && archiveTransactions.has(this.transaction)) {
        globalThis.abortArchiveBatch = false;
        globalThis.realArchiveAbort = true;
        this.transaction.abort();
      }
      return result;
    };
  });
  const first = await birth(page);
  await wake(page);
  await enterMemoryText(page, "A committed memory before interruption.");
  await settled(page);
  const revision = await memoryEditor(page).getAttribute("data-revision");
  await lull(page);
  let aborted = false;
  for (let i = 0; i < 10; i++) {
    const prior = await retained(page, first.body_id);
    await page.evaluate(() => { globalThis.abortArchiveBatch = true; });
    await page.getByRole("button", { name: "wake body", exact: true }).click();
    await expect.poll(async () => {
      const state = await page.locator("[data-play-state]").innerText();
      return ["Playing", "Refused", "Stopped", "Failed"].includes(state);
    }, { timeout: BROWSER_COLD_PREPARATION_MS }).toBe(true);
    if (!await page.evaluate(() => globalThis.realArchiveAbort)) {
      await settled(page);
      await page.evaluate(() => { globalThis.abortArchiveBatch = false; });
      await playState(page, "Playing");
      await lull(page);
      continue;
    }
    aborted = true;
    await expect(settled(page)).rejects.toThrow("browser durable storage is unavailable");
    expect(await retained(page, first.body_id)).toEqual(prior);
    await invite(page);
    await expect(page.locator("[data-workspace-notice]")).toContainText("browser durable storage is unavailable");
    await expect(page.locator('[data-application-key="invitation-link"]')).toHaveCount(0);
    const returned = await reopen(page, context, first);
    if (await returned.locator("[data-play-state]").innerText() === "Lulled") await wake(returned);
    else await playState(returned, "Playing");
    await settled(returned);
    await expect(memory(returned)).toHaveAttribute("aria-pressed", "true");
    await returned.evaluate(() => { globalThis.holdSelection = true; });
    await memory(returned).click();
    await returned.waitForFunction(() => Boolean(globalThis.releaseSelection));
    await expect(memoryEditor(returned)).toHaveValue("A committed memory before interruption.");
    await expect(memoryEditor(returned)).toHaveAttribute("data-revision", revision);
    const editor = memoryEditor(returned);
    await expect(editor).toBeEditable();
    await editor.click();
    await expect(editor).toBeFocused();
    await returned.evaluate(() => globalThis.releaseSelection());
    await settled(returned);
    await expect(editor).toBeFocused();
    await enterMemoryText(returned, "A committed memory after recovery.");
    await settled(returned);
    await lull(returned);
    expect((await retained(returned, first.body_id)).archives).toEqual(expect.arrayContaining(prior.archives));
    const link = await joinOnce(returned, context, first);
    const membership = await returned.evaluate(() => globalThis.__conduitWorkspace.evidence().evidence.membership);
    const repeat = await context.newPage();
    const replayErrors = [];
    repeat.on("pageerror", error => replayErrors.push(error.message));
    await repeat.goto(link);
    // Observe the real response to the ordinary signed repeat request. The
    // transient joining view can redraw its notice; inspect only the channel
    // disposition, never the invitation secret, signature or payload.
    await repeat.evaluate(() => {
      const encoded = new URLSearchParams(location.hash.slice(1)).get("body-invitation");
      const bytes = Uint8Array.from(atob(encoded.replaceAll("-", "+").replaceAll("_", "/")), c => c.charCodeAt(0));
      const { claim } = JSON.parse(new TextDecoder().decode(bytes));
      const channel = new BroadcastChannel("conduit.workspace/body-admission/" + claim.invitation_id);
      let requestId;
      channel.onmessage = ({ data }) => {
        if (data.type === "join-request") requestId = data.request_id;
        else if (data.request_id === requestId && ["join-result", "join-refusal"].includes(data.type)) {
          globalThis.repeatDisposition = { type: data.type, message: data.message ?? null };
          channel.close();
        }
      };
    });
    await repeat.getByRole("button", { name: "Join this body", exact: true }).click({ timeout: BROWSER_COLD_PREPARATION_MS });
    await expect.poll(() => repeat.evaluate(() => globalThis.repeatDisposition ?? null), { timeout: 20_000 }).toMatchObject({
      type: "join-refusal", message: expect.stringMatching(/Replay|consum|already/i),
    });
    expect(await returned.evaluate(() => globalThis.__conduitWorkspace.evidence().evidence.membership)).toEqual(membership);
    await expect(repeat.locator("[data-workspace-notice]")).toContainText(/Replay|consum|already/i);
    expect(replayErrors).toEqual([]);
    await repeat.close();
    await returned.close();
    break;
  }
  expect(aborted).toBe(true);
});

// The shipping reviewed Clock is genuinely selected and born through the UI.
// The changed 1s -> 2s authored Source is checked by the packaged WASM, but
// the private proposal is conditional only: no owner grant, funding, commit,
// or durable adoption is implied by invoking this diagnostic ABI.
test("private same-entry reviewed Source preparation never publishes the candidate", async ({ page }) => {
  test.setTimeout(120_000);
  await page.goto(entrance.url);
  const birthForm = page.locator(".body-birth-runner");
  for (const name of ["Memory Lantern", "Startup Chime", "Tutorial"]) {
    await birthForm.getByRole("checkbox", { name, exact: true }).uncheck();
  }
  await birthForm.getByRole("checkbox", { name: "Clock", exact: true }).check();
  await birthForm.getByLabel("Friendly Body name", { exact: true }).fill("Private Source revision proof");
  await birthForm.getByRole("button", { name: "Birth Body", exact: true }).click();
  const body = await arrived(page);
  await playState(page, "Lulled");
  expect(body.initial_plots).toHaveLength(1);
  expect(body.active_play_id).toBeFalsy();
  const before = await retained(page, body.body_id);
  expect(before.archives).toEqual([]); // This fresh one-Plot Body has no archived history.

  const proof = await page.evaluate(async body => {
    const { bindBrowserRuntimeBridge } = await import(new URL("browser-runtime-bridge.mjs", location.href).href);
    const { readReviewedPlotInventory, selectedReviewedSource } = await import(new URL("reviewed-plot-selection.mjs", location.href).href);
    const runtime = globalThis.__conduitWorkspace.host.runtime;
    const bridge = bindBrowserRuntimeBridge(runtime, { context: "private reviewed Source proof" });
    const response = await fetch(new URL("plots/initial-body.conduit", location.href));
    if (!response.ok) throw Error("Packaged reviewed inventory unavailable");
    const inventorySource = await response.text();
    const selected = readReviewedPlotInventory(runtime, inventorySource).plots.find(plot => plot.name === "clock-demo");
    if (!selected) throw Error("Packaged reviewed Clock absent");
    const currentSource = selectedReviewedSource(inventorySource, [selected]);
    const candidateBundle = JSON.parse(currentSource);
    const entry = candidateBundle.plots[0];
    if (candidateBundle.plots.length !== 1 || entry.entry !== selected.name || entry.source !== selected.source
      || entry.source.split("time/every(1s)").length !== 2) throw Error("Expected exact authored Clock cadence absent");
    entry.source = entry.source.replace("time/every(1s)", "time/every(2s)");
    const candidateSource = JSON.stringify(candidateBundle);
    const checked = readReviewedPlotInventory(runtime, candidateSource).plots.find(plot => plot.name === selected.name);
    if (!checked) throw Error("Revised checked Clock absent");
    const identity = ({ source_document_id, checked_plot_id }) => ({ source_document_id, checked_plot_id });
    const previous = identity(selected), next = identity(checked);
    const request = message => {
      const { status, outputJson, outputBytes } = bridge.workspaceRequest(message);
      return { status, outputJson, bytes: outputBytes ? new TextDecoder().decode(outputBytes) : null };
    };
    const read = message => {
      const result = request(message);
      if (result.status !== 0) throw Error(JSON.stringify(result.outputJson));
      return result;
    };
    const observed = () => ({
      current: read({ action: "Current" }).bytes,
      durable: read({ action: "Durable" }).bytes,
    });
    const original = observed(), steps = [];
    const step = (name, message) => {
      const result = request(message);
      const after = observed();
      if (after.current !== original.current || after.durable !== original.durable) {
        throw Error(`Private ${name} changed live or durable Body bytes`);
      }
      steps.push({ name, status: result.status, result: result.outputJson });
      return result.outputJson;
    };
    const proposal = {
      host_id: body.host_id, boot_id: body.boot_id, expected_revision: body.workload_revision,
      plot: next, current_source: currentSource, candidate_source: candidateSource,
      edit: { Replace: { previous } },
    };
    const prepare = changes => ({ action: "PrepareReviewedWorkset", proposal: { ...proposal, ...changes } });
    step("wrong-old-source", prepare({ current_source: candidateSource }));
    step("wrong-new-source", prepare({ candidate_source: currentSource }));
    step("wrong-revision", prepare({ expected_revision: body.workload_revision + 1 }));
    step("wrong-boot", prepare({ boot_id: "foreign/boot" }));
    const prepared = step("prepare", prepare({}));
    if (!prepared?.stage_id) throw Error("Private conditional stage absent");
    const stage = prepared.stage_id;
    const wrongStage = stage.map((byte, i) => i === 0 ? byte ^ 1 : byte);
    step("wrong-stage", { action: "InspectPreparedWorkset", stage_id: wrongStage });
    step("repeated-prepare", prepare({}));
    step("naked-commit", { action: "CommitPreparedWorkset", stage_id: stage, persisted: true });
    step("inspect", { action: "InspectPreparedWorkset", stage_id: stage });
    step("discard", { action: "DiscardPreparedWorkset", stage_id: stage });
    step("replay-inspect", { action: "InspectPreparedWorkset", stage_id: stage });
    step("replay-discard", { action: "DiscardPreparedWorkset", stage_id: stage });
    const second = step("prepare-again", prepare({}));
    if (!second?.stage_id) throw Error("Fresh conditional stage absent");
    step("old-stage-again", { action: "InspectPreparedWorkset", stage_id: stage });
    step("discard-again", { action: "DiscardPreparedWorkset", stage_id: second.stage_id });
    const digest = async text => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));
    return { previous, next, currentDigest: await digest(currentSource), candidateDigest: await digest(candidateSource), steps };
  }, body);
  expect(body.initial_plots).toEqual([proof.previous]);
  expect(proof.next.source_document_id).not.toBe(proof.previous.source_document_id);
  expect(proof.next.checked_plot_id).not.toBe(proof.previous.checked_plot_id);
  const steps = Object.fromEntries(proof.steps.map(step => [step.name, step]));
  for (const name of ["wrong-old-source", "wrong-new-source", "wrong-revision", "wrong-boot", "wrong-stage",
    "repeated-prepare", "naked-commit", "replay-inspect", "replay-discard", "old-stage-again"]) {
    expect(steps[name].status, name).toBe(-2);
    expect(steps[name].result, name).toMatchObject({ schema: "conduit.workspace/refusal@1", disposition: "refused" });
  }
  expect(steps["naked-commit"].result.code).toBe("InvalidRequest");
  for (const name of ["prepare", "inspect", "discard", "prepare-again", "discard-again"]) {
    expect(steps[name].status, name).toBe(0);
  }
  const prepared = steps.prepare.result;
  expect(prepared).toMatchObject({
    schema: "conduit.workspace/prepared-reviewed-workset@1", disposition: "conditional-plan-only",
    body_id: body.body_id, expected_revision: body.workload_revision, candidate_revision: body.workload_revision + 2,
    candidate_workset: [proof.next], current_source_digest: proof.currentDigest, source_digest: proof.candidateDigest,
    funded_preparation: false, published: false,
  });
  expect(prepared.stage_id).toHaveLength(32);
  expect(prepared.prospective_body_plan_id).toBeTruthy();
  expect(prepared.prospective_wake_id).toBeTruthy();
  expect(prepared.prospective_plot_plans).toHaveLength(1);
  expect(steps.inspect.result).toEqual(prepared);
  expect(steps.discard.result).toMatchObject({ stage_id: prepared.stage_id, published: false });
  expect(steps["prepare-again"].result.stage_id).not.toEqual(prepared.stage_id);
  expect(steps["discard-again"].result).toMatchObject({ stage_id: steps["prepare-again"].result.stage_id, published: false });
  await settled(page);
  expect(await current(page)).toEqual(body);
  expect(await retained(page, body.body_id)).toEqual(before);
});
