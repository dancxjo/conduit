import "./browser-resource-publication.cases.mjs";
import { expect, test } from "@playwright/test";

const IDS = [
  "browser/dom@1",
  "browser/media-devices-camera@1",
  "browser/websocket@1",
];

test.beforeEach(async ({ page }) => page.goto("/proof/browser/signal-dom-host.test.html"));

test("durable storage is offered only when its exact implementation is selected and available", async ({ page }) => {
  const fixture = await makeImage(["browser/dom@1"]);
  const selectedFixture = await makeImage(["browser/indexeddb@1"]);
  const result = await page.evaluate(async ({ fixture, selectedFixture, artifactDigest }) => {
    const boot = await import(new URL("../../targets/browser/host/assets/browser-boot-profile.mjs", location.href).href);
    const image = { ...fixture, bytes: new Uint8Array(fixture.bytes) };
    const common = {
      imageBytes: image.bytes, expectedImageId: image.id, expectedProfileId: image.profileId,
      runtimeBytes: new Uint8Array(fixture.runtimeBytes), bootModuleDigest: fixture.bootModuleDigest,
      artifactContentDigest: artifactDigest, bootId: "boot/storage",
      availableImplementations: ["browser/dom@1", "browser/indexeddb@1"].map((id) => ({ id, revision: 1 })),
    };
    const omitted = await boot.admitBrowserBoot({ ...common, observations: { "browser/dom@1": { api_supported: true } } });
    const selectedImage = { ...selectedFixture, bytes: new Uint8Array(selectedFixture.bytes) };
    const selected = await boot.admitBrowserBoot({
      ...common, imageBytes: selectedImage.bytes, expectedImageId: selectedImage.id,
      expectedProfileId: selectedImage.profileId,
      observations: { "browser/indexeddb@1": { api_supported: true, secure_context: true, resource_ready: true } },
    });
    return { omitted, selected };
  }, {
    fixture: { ...fixture, bytes: Array.from(fixture.bytes) },
    selectedFixture: { ...selectedFixture, bytes: Array.from(selectedFixture.bytes) },
    artifactDigest: digest("6"),
  });
  expect(result.omitted.inspection.some(({ implementation_id }) => implementation_id === "browser/indexeddb@1")).toBe(false);
  expect(result.selected.inspection[0]).toMatchObject({ implementation_id: "browser/indexeddb@1", configured: true, initialized: true, offered: true });
});

test("selected durable storage reopens one maximum bounded binary value exactly", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const module = await import(new URL("../../targets/browser/host/assets/browser-application-storage.mjs", location.href).href);
    const selected = { implementationRegistry: ["browser/indexeddb@1"] };
    const digest = `sha256:${"a".repeat(64)}`;
    const first = await module.openBrowserApplicationStorage("proof/history-snapshot", 1, digest, selected);
    const source = new Uint8Array(first.bounds.maximumValueBytes);
    source[0] = 0x43;
    source[1] = 0x48;
    source[source.length - 1] = 0x54;
    await first.writeBytes("timeline", source);
    source[0] = 0;
    first.close();

    const incompatible = await module.openBrowserApplicationStorage("proof/history-snapshot", 2, digest, selected);
    let versionMismatch;
    try { await incompatible.readBytes("timeline"); } catch (error) { versionMismatch = error.code; }
    incompatible.close();

    const reopened = await module.openBrowserApplicationStorage("proof/history-snapshot", 1, digest, selected);
    const restored = await reopened.readBytes("timeline");
    let kindMismatch;
    try { await reopened.readJson("timeline"); } catch (error) { kindMismatch = error.code; }
    await reopened.writeJson("metadata", { entries: 2 });
    let jsonMismatch;
    try { await reopened.readBytes("metadata"); } catch (error) { jsonMismatch = error.code; }
    let oversize;
    try { await reopened.writeBytes("oversize", new Uint8Array(reopened.bounds.maximumValueBytes + 1)); }
    catch (error) { oversize = error.code; }
    let wrongValue;
    try { await reopened.writeBytes("wrong-value", [1, 2, 3]); }
    catch (error) { wrongValue = error.code; }
    await reopened.clearApplication();
    const afterClear = await reopened.readBytes("timeline");
    reopened.close();
    return {
      byteLength: restored.byteLength,
      first: restored[0],
      second: restored[1],
      last: restored.at(-1),
      versionMismatch,
      kindMismatch,
      jsonMismatch,
      oversize,
      wrongValue,
      afterClear,
    };
  });
  expect(result).toEqual({
    byteLength: 64 * 1024,
    first: 0x43,
    second: 0x48,
    last: 0x54,
    versionMismatch: "VersionMismatch",
    kindMismatch: "ValueKindMismatch",
    jsonMismatch: "ValueKindMismatch",
    oversize: "ValueBound",
    wrongValue: "ValueEncoding",
    afterClear: null,
  });
});

test("exact JSON generation CAS commits source, biography and archives together", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import('/targets/browser/host/assets/browser-application-storage.mjs');
    const selected = { implementationRegistry: ['browser/indexeddb@1'] };
    const open = (version = 1) => openBrowserApplicationStorage('proof/workset-generation-cas', version, "sha256:" + "a".repeat(64), selected);
    const a = await open(), b = await open();
    const key = 'body-continuity';
    const initial = { source: 'plot A {}', durable: { body: 'same', revision: 1 } };
    const entry = value => ({ key, value });
    const archive = (name, value) => ({ key: 'body-history/' + name, value, immutable: true });
    const attempt = async fn => { try { await fn(); return 'committed'; } catch (error) { return error.code; } };
    const before = await a.readJsonGeneration(key);
    await a.compareExchangeJsonBatch(key, null, [entry(initial)]);
    const expected = await a.readJsonGeneration(key);
    const left = { source: 'plot A {}\nplot B {}', durable: { body: 'same', revision: 2 } };
    const right = { source: 'plot A {}\nplot C {}', durable: { body: 'same', revision: 2 } };
    // Two genuine connections, serialized by the IndexedDB write transaction.
    const race = await Promise.all([
      attempt(() => a.compareExchangeJsonBatch(key, expected, [archive('left', { ordinal: 1, digest: 'left' }), entry(left)])),
      attempt(() => b.compareExchangeJsonBatch(key, expected, [archive('right', { ordinal: 1, digest: 'right' }), entry(right)])),
    ]);
    const winner = race[0] === 'committed' ? 'left' : 'right';
    const loser = winner === 'left' ? 'right' : 'left';
    const winningValue = winner === 'left' ? left : right;
    const actual = await a.readJsonGeneration(key);
    const failures = [];
    failures.push(await attempt(() => b.compareExchangeJsonBatch(key, expected, [archive('stale', {}), entry(initial)])));
    // Same semantic JSON, deliberately different retained representation.
    failures.push(await attempt(() => b.compareExchangeJsonBatch(key, ' ' + actual, [archive('reformatted', {}), entry(initial)])));
    failures.push(await attempt(() => b.compareExchangeJsonBatch(key, actual, [archive(winner, { ordinal: 9 }), entry(initial)])));
    failures.push(await attempt(() => b.compareExchangeJsonBatch(key, actual, [archive('omission', {})])));
    failures.push(await attempt(() => b.compareExchangeJsonBatch(key, actual, [entry(initial), entry(left)])));
    failures.push(await attempt(() => b.compareExchangeJsonBatch(key, actual, [entry('x'.repeat(a.bounds.maximumValueBytes + 1))])));
    const incompatible = await open(2);
    failures.push(await attempt(() => incompatible.compareExchangeJsonBatch(key, null, [entry(initial)])));
    incompatible.close();
    await a.writeBytes('byte-generation', new Uint8Array([1]));
    failures.push(await attempt(() => a.compareExchangeJsonBatch('byte-generation', null, [{ key: 'byte-generation', value: {} }])));
    await a.writeJson('json-null', null);
    const nullGeneration = await a.readJsonGeneration('json-null');
    failures.push(await attempt(() => a.compareExchangeJsonBatch('json-null', null, [{ key: 'json-null', value: {} }])));
    // Abort the actual transaction on its last native put success, before commit.
    const originalPut = IDBObjectStore.prototype.put;
    let aborted = false;
    IDBObjectStore.prototype.put = function(value, ...args) {
      const request = originalPut.call(this, value, ...args);
      if (value?.key === key) request.addEventListener('success', () => {
        aborted = true; this.transaction.abort();
      }, { once: true });
      return request;
    };
    let fault;
    try { fault = await attempt(() => a.compareExchangeJsonBatch(key, actual, [archive('aborted', {}), entry(initial)])); }
    finally { IDBObjectStore.prototype.put = originalPut; }
    a.close(); b.close();
    const reopened = await open();
    const retained = await reopened.readJsonGeneration(key);
    const winnerArchive = await reopened.readJson('body-history/' + winner);
    const noPartial = await Promise.all([loser, 'stale', 'reformatted', 'omission', 'aborted'].map(name => reopened.readJson('body-history/' + name)));
    // Exact immutable replay may be part of a newly authorized transition.
    const next = { source: 'plot A {}', durable: { body: 'same', revision: 3 } };
    await reopened.compareExchangeJsonBatch(key, retained, [archive(winner, winnerArchive), entry(next)]);
    const final = await reopened.readJson(key);
    const initialExact = expected === JSON.stringify(initial);
    const winningExact = retained === JSON.stringify(winningValue);
    await reopened.clearApplication(); reopened.close();
    return { before, initialExact, race: race.sort(), winningExact, winnerArchive: winnerArchive.digest === winner, failures, nullGeneration, aborted, fault, noPartial, final };
  });
  expect(result).toEqual({
    before: null, initialExact: true, race: ['StaleGeneration', 'committed'], winningExact: true, winnerArchive: true,
    failures: ['StaleGeneration', 'StaleGeneration', 'PublishedImmutable', 'AdmissionBound', 'DuplicateKey', 'ValueBound', 'VersionMismatch', 'ValueKindMismatch', 'StaleGeneration'],
    nullGeneration: 'null', aborted: true, fault: 'StorageUnavailable', noPartial: [null, null, null, null, null],
    final: { source: 'plot A {}', durable: { body: 'same', revision: 3 } },
  });
});

test("Body history and its newer active snapshot commit atomically", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const module = await import(new URL("../../targets/browser/host/assets/browser-application-storage.mjs", location.href).href);
    const storage = await module.openBrowserApplicationStorage(
      "proof/body-history-transaction", 1, `sha256:${"c".repeat(64)}`,
      { implementationRegistry: ["browser/indexeddb@1"] },
    );
    const segment = { schema: "conduit.body/biography-archive-segment@1", ordinal: 1, digest: [1, 2, 3] };
    await storage.writeJsonBatch([
      { key: "body-history/1-010203", value: segment, immutable: true },
      { key: "body-session", value: { schema: "conduit.workspace/body@1", archive_head: [1, 2, 3] } },
    ]);
    // A replay after interruption is idempotent when the sealed bytes match.
    await storage.writeJsonBatch([
      { key: "body-history/1-010203", value: segment, immutable: true },
      { key: "body-session", value: { schema: "conduit.workspace/body@1", archive_head: [1, 2, 3] } },
    ]);
    let replacement;
    try {
      await storage.writeJsonBatch([
        { key: "body-history/1-010203", value: { ...segment, ordinal: 2 }, immutable: true },
        { key: "body-session", value: { schema: "conduit.workspace/body@1", archive_head: [9] } },
      ]);
    } catch (error) { replacement = error.code; }
    const retained = {
      segment: await storage.readJson("body-history/1-010203"),
      session: await storage.readJson("body-session"),
    };
    await storage.clearApplication();
    storage.close();
    return { retained, replacement };
  });
  expect(result).toEqual({
    retained: {
      segment: { schema: "conduit.body/biography-archive-segment@1", ordinal: 1, digest: [1, 2, 3] },
      session: { schema: "conduit.workspace/body@1", archive_head: [1, 2, 3] },
    },
    replacement: "PublishedImmutable",
  });
});

test("binary durable storage keeps corruption and application quota exhaustion distinct", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const module = await import(new URL("../../targets/browser/host/assets/browser-application-storage.mjs", location.href).href);
    const selected = { implementationRegistry: ["browser/indexeddb@1"] };
    const digest = `sha256:${"b".repeat(64)}`;
    const corrupt = await module.openBrowserApplicationStorage("proof/history-corrupt", 1, digest, selected);
    await corrupt.writeBytes("timeline", new Uint8Array([1, 2, 3]));

    const request = indexedDB.open("conduit-browser-host-applications", 2);
    const database = await new Promise((resolve, reject) => {
      request.addEventListener("success", () => resolve(request.result), { once: true });
      request.addEventListener("error", () => reject(request.error), { once: true });
    });
    const transaction = database.transaction("application-state", "readwrite");
    const store = transaction.objectStore("application-state");
    const identity = "proof/history-corrupt@1\u0000timeline";
    const record = await new Promise((resolve, reject) => {
      const get = store.get(identity);
      get.addEventListener("success", () => resolve(get.result), { once: true });
      get.addEventListener("error", () => reject(get.error), { once: true });
    });
    store.put({ ...record, valueBytes: record.valueBytes + 1 });
    await new Promise((resolve, reject) => {
      transaction.addEventListener("complete", resolve, { once: true });
      transaction.addEventListener("abort", () => reject(transaction.error), { once: true });
      transaction.addEventListener("error", () => reject(transaction.error), { once: true });
    });
    database.close();
    let corruptRecord;
    try { await corrupt.readBytes("timeline"); } catch (error) { corruptRecord = error.code; }
    await corrupt.clearApplication();
    corrupt.close();

    const quota = await module.openBrowserApplicationStorage("proof/history-quota", 1, digest, selected);
    const valuesThatFit = quota.bounds.maximumApplicationBytes / quota.bounds.maximumValueBytes;
    const value = new Uint8Array(quota.bounds.maximumValueBytes);
    for (let index = 0; index < valuesThatFit; index += 1) {
      await quota.writeBytes(`timeline-${index}`, value);
    }
    let quotaExhausted;
    try { await quota.writeBytes("timeline-overflow", value); }
    catch (error) { quotaExhausted = error.code; }
    const overflowAbsent = await quota.readBytes("timeline-overflow");
    await quota.clearApplication();
    quota.close();
    return { corruptRecord, quotaExhausted, overflowAbsent, valuesThatFit };
  });
  expect(result).toEqual({
    corruptRecord: "CorruptRecord",
    quotaExhausted: "ApplicationCapacityExhausted",
    overflowAbsent: null,
    valuesThatFit: 16,
  });
});

test("device PROFILE selection offers only acquisition without permission or resource claims", async ({ page }) => {
  const ids = ["browser/webserial@1", "browser/webusb@1"];
  const fixture = await makeImage(ids);
  const result = await page.evaluate(async ({ ids, fixture, artifactDigest }) => {
    const boot = await import(new URL("../../targets/browser/host/assets/browser-boot-profile.mjs", location.href).href);
    const image = { ...fixture, bytes: new Uint8Array(fixture.bytes) };
    return boot.admitBrowserBoot({
      imageBytes: image.bytes,
      expectedImageId: image.id,
      expectedProfileId: image.profileId,
      runtimeBytes: new Uint8Array(fixture.runtimeBytes),
      bootModuleDigest: fixture.bootModuleDigest,
      artifactContentDigest: artifactDigest,
      bootId: "boot/devices",
      availableImplementations: ids.map((id) => ({ id, revision: 1 })),
      observations: Object.fromEntries(ids.map((id) => [id, {
        api_supported: true, secure_context: true, permission: "prompt", resource_ready: false,
      }])),
    });
  }, { ids, fixture: { ...fixture, bytes: Array.from(fixture.bytes) }, artifactDigest: digest("8") });
  expect(result.offers).toEqual([
    expect.objectContaining({ offer_id: "device/acquire-webserial@1", resource_identity: null }),
    expect.objectContaining({ offer_id: "device/acquire-webusb@1", resource_identity: null }),
  ]);
});

test("exact IMAGE gates a superset runtime into only selected implementations and current offers", async ({ page }) => {
  const fixture = await makeImage(IDS.slice(0, 2));
  const result = await page.evaluate(async ({ ids, fixture, artifactDigest }) => {
    const boot = await import(new URL("../../targets/browser/host/assets/browser-boot-profile.mjs", location.href).href);
    const image = { ...fixture, bytes: new Uint8Array(fixture.bytes) };
    const snapshot = await boot.admitBrowserBoot({
      imageBytes: image.bytes,
      expectedImageId: image.id,
      expectedProfileId: image.profileId,
      runtimeBytes: new Uint8Array(fixture.runtimeBytes),
      bootModuleDigest: fixture.bootModuleDigest,
      artifactContentDigest: artifactDigest,
      bootId: "boot/one",
      availableImplementations: ids.map((id) => ({ id, revision: 1 })),
      observations: {
        "browser/dom@1": { api_supported: true },
        "browser/media-devices-camera@1": { api_supported: true, secure_context: true, permission: "denied", resource_ready: false },
      },
      bundleVariant: "superset",
    });
    return snapshot;
  }, { ids: IDS, fixture: { ...fixture, bytes: Array.from(fixture.bytes) }, artifactDigest: digest("a") });

  expect(result.implementation_registry.map(({ id }) => id)).toEqual([
    "browser/dom@1", "browser/media-devices-camera@1",
  ]);
  expect(result.inspection).toEqual([
    expect.objectContaining({ implementation_id: "browser/dom@1", configured: true, admitted: true, initialized: true, resource_ready: true, offered: true }),
    expect.objectContaining({ implementation_id: "browser/media-devices-camera@1", offer_id: "media/acquire-camera@1", configured: true, admitted: true, initialized: true, resource_ready: true, offered: true, refusal: null }),
  ]);
  expect(result.inspection.some(({ implementation_id }) => implementation_id === "browser/websocket@1")).toBe(false);
});

test("unsupported, initialization, permission, provider, endpoint authority, and successful offer states remain distinct", async ({ page }) => {
  const fixture = await makeImage(IDS);
  const states = await page.evaluate(async ({ ids, fixture, artifactDigest }) => {
    const boot = await import(new URL("../../targets/browser/host/assets/browser-boot-profile.mjs", location.href).href);
    const image = { ...fixture, bytes: new Uint8Array(fixture.bytes) };
    const availableImplementations = ids.map((id) => ({ id, revision: 1 }));
    async function inspect(observations) {
      const snapshot = await boot.admitBrowserBoot({
        imageBytes: image.bytes, expectedImageId: image.id, expectedProfileId: image.profileId,
        runtimeBytes: new Uint8Array(fixture.runtimeBytes), bootModuleDigest: fixture.bootModuleDigest,
        artifactContentDigest: artifactDigest, bootId: "boot/matrix", availableImplementations, observations,
      });
      return Object.fromEntries(snapshot.inspection.map((item) => [item.implementation_id, item]));
    }
    return {
      unsupported: await inspect({
        "browser/dom@1": { api_supported: false },
        "browser/media-devices-camera@1": { api_supported: true, secure_context: true, permission: "granted", resource_ready: true },
        "browser/websocket@1": { api_supported: true, secure_context: true, provider_ready: true },
      }),
      initialization: await inspect({
        "browser/dom@1": { api_supported: true, initialization_failure: true },
        "browser/media-devices-camera@1": { api_supported: true, secure_context: true, permission: "denied" },
        "browser/websocket@1": { api_supported: true, secure_context: true, provider_ready: false },
      }),
      endpoint: await inspect({
        "browser/dom@1": { api_supported: true },
        "browser/media-devices-camera@1": { api_supported: true, secure_context: true, permission: "denied" },
        "browser/websocket@1": { api_supported: true, secure_context: true, provider_ready: true, endpoint_ready: false, authority_ready: true },
      }),
      authority: await inspect({
        "browser/dom@1": { api_supported: true },
        "browser/media-devices-camera@1": { api_supported: true, secure_context: true, permission: "denied" },
        "browser/websocket@1": { api_supported: true, secure_context: true, provider_ready: true, endpoint_ready: true, authority_ready: false },
      }),
      successful: await inspect({
        "browser/dom@1": { api_supported: true },
        "browser/media-devices-camera@1": { api_supported: true, secure_context: true, permission: "granted", resource_ready: true, resource_identity: "camera/front" },
        "browser/websocket@1": { api_supported: true, secure_context: true, provider_ready: true, endpoint_ready: true, authority_ready: true },
      }),
    };
  }, { ids: IDS, fixture: { ...fixture, bytes: Array.from(fixture.bytes) }, artifactDigest: digest("b") });

  expect(states.unsupported["browser/dom@1"].refusal).toBe("UnsupportedApi");
  expect(states.initialization["browser/dom@1"].refusal).toBe("InitializationFailed");
  expect(states.initialization["browser/media-devices-camera@1"]).toMatchObject({
    offer_id: "media/acquire-camera@1", offered: true, refusal: null,
  });
  expect(states.initialization["browser/websocket@1"].refusal).toBe("ProviderUnavailable");
  expect(states.endpoint["browser/websocket@1"].refusal).toBe("EndpointUnavailable");
  expect(states.authority["browser/websocket@1"].refusal).toBe("EndpointAuthorityAbsent");
  expect(states.successful["browser/websocket@1"]).toMatchObject({ offered: true, resource_ready: true });
  expect(states.successful["browser/media-devices-camera@1"]).toMatchObject({ offered: true, resource_ready: true, resource_identity: "camera/front" });
});

test("permission and acquired-resource observations do not collapse the media acquisition offer", async ({ page }) => {
  const fixture = await makeImage([IDS[1]]);
  const result = await page.evaluate(async ({ ids, fixture, artifactDigest }) => {
    const boot = await import(new URL("../../targets/browser/host/assets/browser-boot-profile.mjs", location.href).href);
    const image = { ...fixture, bytes: new Uint8Array(fixture.bytes) };
    const common = {
      imageBytes: image.bytes, expectedImageId: image.id, expectedProfileId: image.profileId,
      runtimeBytes: new Uint8Array(fixture.runtimeBytes), bootModuleDigest: fixture.bootModuleDigest,
      artifactContentDigest: artifactDigest, bootId: "boot/loss",
      availableImplementations: ids.map((id) => ({ id, revision: 1 })),
      observations: { [ids[1]]: { api_supported: true, secure_context: true, permission: "granted", resource_ready: true, resource_identity: "camera/7" } },
    };
    const before = await boot.admitBrowserBoot(common);
    const realization = boot.bindBrowserOfferRealization(before, {
      realizationId: "realization/7", offerId: "media/acquire-camera@1", formId: "plot/unchanged", planId: "plan/7",
    });
    const after = boot.refreshBrowserBootTruth(before, {
      [ids[1]]: { api_supported: true, secure_context: true, permission: "granted", resource_ready: false, resource_lost: true },
    });
    return { before, after, loss: boot.reconcileBrowserOfferRealizations(before, after, [realization]) };
  }, { ids: IDS, fixture: { ...fixture, bytes: Array.from(fixture.bytes) }, artifactDigest: digest("c") });

  expect(result.after.image_id).toBe(result.before.image_id);
  expect(result.after.profile_id).toBe(result.before.profile_id);
  expect(result.before.inspection[0]).toMatchObject({ offered: true, offer_id: "media/acquire-camera@1" });
  expect(result.after.inspection[0]).toMatchObject({ offered: true, offer_id: "media/acquire-camera@1" });
  expect(result.loss).toEqual([]);
  expect(result.after.inspection[0].resource_identity).toBeNull();
});

test("WebRTC signaling bootstrap and exact session grant remain separate from DataChannel offer truth", async ({ page }) => {
  const implementation = "browser/webrtc-datachannel@1";
  const fixture = await makeImage([implementation]);
  const result = await page.evaluate(async ({ implementation, fixture, artifactDigest }) => {
    const boot = await import(new URL("../../targets/browser/host/assets/browser-boot-profile.mjs", location.href).href);
    const image = { ...fixture, bytes: new Uint8Array(fixture.bytes) };
    const common = {
      imageBytes: image.bytes, expectedImageId: image.id, expectedProfileId: image.profileId,
      runtimeBytes: new Uint8Array(fixture.runtimeBytes), bootModuleDigest: fixture.bootModuleDigest,
      artifactContentDigest: artifactDigest, bootId: "boot/webrtc",
      availableImplementations: [{ id: implementation, revision: 1 }],
    };
    const observation = {
      api_supported: true, secure_context: true, provider_ready: true,
      endpoint_ready: true, authority_ready: true,
    };
    const noSignaling = await boot.admitBrowserBoot({ ...common, observations: { [implementation]: observation } });
    const noGrant = await boot.admitBrowserBoot({
      ...common, observations: { [implementation]: { ...observation, signaling_ready: true } },
    });
    const ready = await boot.admitBrowserBoot({
      ...common, observations: { [implementation]: { ...observation, signaling_ready: true, session_grant_ready: true } },
    });
    const realization = boot.bindBrowserOfferRealization(ready, {
      realizationId: "line-realization/webrtc/1", offerId: "line/webrtc-datachannel@1",
      formId: "plot/portable-camera", planId: "plan/webrtc/1",
    });
    return { noSignaling, noGrant, ready, realization };
  }, { implementation, fixture: { ...fixture, bytes: Array.from(fixture.bytes) }, artifactDigest: digest("7") });

  expect(result.noSignaling.inspection[0]).toMatchObject({ offered: false, refusal: "SignalingBootstrapAbsent" });
  expect(result.noGrant.inspection[0]).toMatchObject({ offered: false, refusal: "SessionGrantAbsent" });
  expect(result.ready.inspection[0]).toMatchObject({ offered: true, resource_ready: true });
  expect(result.realization).toMatchObject({
    implementation_id: implementation,
    plot_id: "plot/portable-camera",
    plan_id: "plan/webrtc/1",
    admitted_offer_generation: 1,
  });
  expect(result.realization).not.toHaveProperty("body_id");
  expect(result.realization).not.toHaveProperty("signaling_url");
});

test("superset and reduced bundles yield equivalent semantic truth while stale IMAGE and missing selected code refuse", async ({ page }) => {
  const fixture = await makeImage([IDS[0], IDS[2]]);
  const result = await page.evaluate(async ({ ids, fixture, artifactDigest }) => {
    const boot = await import(new URL("../../targets/browser/host/assets/browser-boot-profile.mjs", location.href).href);
    const image = { ...fixture, bytes: new Uint8Array(fixture.bytes) };
    const observations = {
      [ids[0]]: { api_supported: true },
      [ids[2]]: { api_supported: true, secure_context: true, provider_ready: true, endpoint_ready: true, authority_ready: true },
    };
    const input = {
      imageBytes: image.bytes, expectedImageId: image.id, expectedProfileId: image.profileId,
      runtimeBytes: new Uint8Array(fixture.runtimeBytes), bootModuleDigest: fixture.bootModuleDigest,
      artifactContentDigest: artifactDigest, bootId: "boot/parity", observations,
    };
    const superset = await boot.admitBrowserBoot({ ...input, availableImplementations: ids.map((id) => ({ id, revision: 1 })), bundleVariant: "superset" });
    const reduced = await boot.admitBrowserBoot({ ...input, availableImplementations: [ids[0], ids[2]].map((id) => ({ id, revision: 1 })), bundleVariant: "reduced-modules" });
    const capture = async (operation) => { try { await operation(); return "accepted"; } catch (error) { return error.code; } };
    const changedValue = JSON.parse(new TextDecoder().decode(image.bytes));
    changedValue.source_configuration_id = artifactDigest;
    const changed = new TextEncoder().encode(JSON.stringify(changedValue));
    return {
      superset: { registry: superset.implementation_registry, offers: superset.offers, inspection: superset.inspection },
      reduced: { registry: reduced.implementation_registry, offers: reduced.offers, inspection: reduced.inspection },
      stale: await capture(() => boot.admitBrowserBoot({ ...input, imageBytes: changed, availableImplementations: ids.map((id) => ({ id, revision: 1 })) })),
      absent: await boot.admitBrowserBoot({ ...input, availableImplementations: [{ id: ids[0], revision: 1 }] }),
    };
  }, { ids: IDS, fixture: { ...fixture, bytes: Array.from(fixture.bytes) }, artifactDigest: digest("d") });

  expect(result.reduced).toEqual(result.superset);
  expect(result.stale).toBe("ImageDigestMismatch");
  expect(result.absent.inspection.find(({ implementation_id }) => implementation_id === "browser/websocket@1")).toMatchObject({ admitted: false, offered: false, refusal: "ImplementationCodeAbsent" });
  expect(result.reduced.inspection.every(({ admitted }) => admitted)).toBe(true);
});

async function makeImage(implementations) {
  const runtimeBytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]);
  const runtimeDigest = await hash(runtimeBytes);
  const bootModuleDigest = digest("5");
  const payload = {
    schema: "conduit.browser/bundle-image@1",
    build_id: `build:${digest("1")}`,
    target_id: "browser/wasm32/page",
    profile_id: digest("2"),
    source_configuration_id: digest("3"),
    reviewed_distribution: { distribution_id: "fixture", distribution_digest: digest("4"), runtime_abi: "conduit.browser/runtime-abi@1", toolchain_identity: "fixture", source_commit: "fixture" },
    implementations: implementations.map((id) => ({ id, revision: 1, artifact: "browser-runtime-superset.wasm" })),
    boot_module: { role: "profile-gated-boot", path: "browser-boot-profile.mjs", sha256: bootModuleDigest },
    files: [
      { path: "runtime.wasm", bytes: runtimeBytes.byteLength, sha256: runtimeDigest, media_type: "application/wasm" },
      { path: "browser-boot-profile.mjs", bytes: 1, sha256: bootModuleDigest, media_type: "text/javascript" },
    ],
  };
  const imageHash = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify(payload))));
  const id = `image:sha256:${Array.from(imageHash, (byte) => byte.toString(16).padStart(2, "0")).join("")}`;
  return { id, profileId: payload.profile_id, bytes: new TextEncoder().encode(JSON.stringify({ ...payload, image_id: id })), runtimeBytes, bootModuleDigest };
}

function digest(character) { return `sha256:${character.repeat(64)}`; }
async function hash(bytes) {
  const value = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  return `sha256:${Array.from(value, (byte) => byte.toString(16).padStart(2, "0")).join("")}`;
}

test("JSON recovery refuses corrupt byte metadata and retains the original records", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import('/targets/browser/host/assets/browser-application-storage.mjs');
    const application = 'proof/json-corruption';
    const storage = await openBrowserApplicationStorage(application, 1, `sha256:${'d'.repeat(64)}`,
      { implementationRegistry: ['browser/indexeddb@1'] });
    await storage.writeJson('source', { source: 'retained' });
    const request = indexedDB.open('conduit-browser-host-applications', 2);
    const database = await new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result); request.onerror = () => reject(request.error);
    });
    const identity = `${application}@1\u0000source`;
    const readRaw = async () => {
      const tx = database.transaction('application-state', 'readonly');
      const request = tx.objectStore('application-state').get(identity);
      return new Promise((resolve, reject) => { request.onsuccess = () => resolve(request.result); request.onerror = () => reject(request.error); });
    };
    const original = await readRaw();
    const variants = [
      { ...original, valueBytes: original.valueBytes + 1 },
      { ...original, valueBytes: -1 },
      { ...original, valueBytes: 1.5 },
      { ...original, value: 1, valueBytes: 1 },
      { ...original, value: JSON.stringify('x'.repeat(64 * 1024)), valueBytes: 64 * 1024 + 2 },
    ];
    const outcomes = [];
    for (const record of variants) {
      const tx = database.transaction('application-state', 'readwrite');
      tx.objectStore('application-state').put(record);
      await new Promise((resolve, reject) => { tx.oncomplete = resolve; tx.onabort = () => reject(tx.error); });
      let code = 'accepted';
      try { await storage.readJson('source'); } catch (error) { code = error.code; }
      const retained = await readRaw();
      outcomes.push({ code, unchanged: retained.value === record.value && retained.valueBytes === record.valueBytes });
    }
    const restore = database.transaction('application-state', 'readwrite');
    restore.objectStore('application-state').put(original);
    await new Promise((resolve, reject) => { restore.oncomplete = resolve; restore.onabort = () => reject(restore.error); });
    const maximumText = 'é'.repeat((storage.bounds.maximumValueBytes - 2) / 2);
    await storage.writeJson('source', maximumText);
    const exactBoundary = await storage.readJson('source') === maximumText;
    await storage.clearApplication(); storage.close(); database.close();
    return { outcomes, exactBoundary };
  });
  expect(result).toEqual({ outcomes: Array(5).fill({ code: 'CorruptRecord', unchanged: true }), exactBoundary: true });
});

test("corrupt host byte accounting refuses every publication without changing records", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import('/targets/browser/host/assets/browser-application-storage.mjs');
    const selected = { implementationRegistry: ['browser/indexeddb@1'] };
    const digest = `sha256:${'e'.repeat(64)}`;
    const source = await openBrowserApplicationStorage('proof/corrupt-accounting', 1, digest, selected);
    const target = await openBrowserApplicationStorage('proof/accounting-target', 1, digest, selected);
    await source.writeJson('retained', { source: 'keep me' });
    const request = indexedDB.open('conduit-browser-host-applications', 2);
    const database = await new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result); request.onerror = () => reject(request.error);
    });
    const identity = 'proof/corrupt-accounting@1\u0000retained';
    const tx = database.transaction('application-state', 'readwrite');
    const store = tx.objectStore('application-state');
    const get = store.get(identity);
    const original = await new Promise((resolve, reject) => { get.onsuccess = () => resolve(get.result); get.onerror = () => reject(get.error); });
    store.put({ ...original, valueBytes: NaN });
    await new Promise((resolve, reject) => { tx.oncomplete = resolve; tx.onabort = () => reject(tx.error); });
    const operations = [
      () => target.writeJson('single', { next: true }),
      () => target.writeJsonBatch([{ key: 'batch', value: { next: true } }]),
      () => target.compareExchangeJsonBatch('cas', null, [{ key: 'cas', value: { next: true } }]),
      () => target.writeBytes('bytes', new Uint8Array([1])),
      () => target.publishBytes('published', new Uint8Array([2])),
      () => source.writeJson('replacement', { next: true }),
    ];
    const codes = [];
    for (const operation of operations) {
      try { await operation(); codes.push('accepted'); } catch (error) { codes.push(error.code); }
    }
    const read = database.transaction('application-state', 'readonly').objectStore('application-state').getAll();
    const records = await new Promise((resolve, reject) => { read.onsuccess = () => resolve(read.result); read.onerror = () => reject(read.error); });
    const unchanged = records.length === 1 && records[0].value === original.value && Number.isNaN(records[0].valueBytes);
    await source.clearApplication(); await target.clearApplication(); source.close(); target.close(); database.close();
    return { codes, unchanged };
  });
  expect(result).toEqual({ codes: Array(6).fill('CorruptRecord'), unchanged: true });
});

test("application namespace separators cannot alias and delete another application's record", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import('/targets/browser/host/assets/browser-application-storage.mjs');
    const selected = { implementationRegistry: ['browser/indexeddb@1'] };
    const digest = `sha256:${'f'.repeat(64)}`;
    const application = 'proof/namespace';
    const key = 'branch@1\u0000record';
    const owner = await openBrowserApplicationStorage(application, 1, digest, selected);
    await owner.writeJson(key, { source: 'original' });
    let code = 'accepted';
    try {
      const alias = await openBrowserApplicationStorage(`${application}@1\u0000branch`, 1, digest, selected);
      await alias.deleteJson('record');
      alias.close();
    } catch (error) { code = error.code; }
    const retained = await owner.readJson(key);
    // An ordinary identity containing @ remains valid and independent.
    const independent = await openBrowserApplicationStorage(`${application}@1`, 2, digest, selected);
    await independent.writeJson(key, { source: 'independent' });
    const other = await independent.readJson(key);
    await owner.clearApplication(); await independent.clearApplication(); owner.close(); independent.close();
    return { code, retained, other };
  });
  expect(result).toEqual({ code: 'AdmissionBound', retained: { source: 'original' }, other: { source: 'independent' } });
});

test("corrupt record ownership cannot bypass immutable publication", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import('/targets/browser/host/assets/browser-application-storage.mjs');
    const application = 'proof/immutable-ownership';
    const storage = await openBrowserApplicationStorage(application, 1, `sha256:${'a'.repeat(64)}`,
      { implementationRegistry: ['browser/indexeddb@1'] });
    await storage.writeJsonBatch([{ key: 'original', value: { evidence: 'retain' }, immutable: true }]);
    const request = indexedDB.open('conduit-browser-host-applications', 2);
    const database = await new Promise((resolve, reject) => { request.onsuccess = () => resolve(request.result); request.onerror = () => reject(request.error); });
    const identity = `${application}@1\u0000original`;
    const readRaw = async () => {
      const get = database.transaction('application-state', 'readonly').objectStore('application-state').get(identity);
      return new Promise((resolve, reject) => { get.onsuccess = () => resolve(get.result); get.onerror = () => reject(get.error); });
    };
    const original = await readRaw();
    const results = [];
    for (const change of [{ applicationIdentity: 'proof/other-owner' }, { applicationVersion: 2 }, { key: 'other-key' },
      { immutable: 'true' }, { immutable: 1 }, { immutable: null }, { immutable: [] },
      { packageDigest: 'unchecked' }]) {
      const record = { ...original, ...change };
      const tx = database.transaction('application-state', 'readwrite');
      tx.objectStore('application-state').put(record);
      await new Promise((resolve, reject) => { tx.oncomplete = resolve; tx.onabort = () => reject(tx.error); });
      const codes = [];
      for (const write of [() => storage.writeJson('original', { evidence: 'replacement' }),
        () => storage.writeJsonBatch([{ key: 'original', value: { evidence: 'replacement' } }]),
        () => storage.compareExchangeJsonBatch('original', original.value, [{ key: 'original', value: { evidence: 'replacement' } }])]) {
        try { await write(); codes.push('accepted'); } catch (error) { codes.push(error.code); }
      }
      results.push({ codes, unchanged: JSON.stringify(await readRaw()) === JSON.stringify(record) });
    }
    // Explicit test teardown through the raw connection; refusal must not repair ownership.
    const cleanup = database.transaction('application-state', 'readwrite');
    cleanup.objectStore('application-state').delete(identity);
    await new Promise((resolve, reject) => { cleanup.oncomplete = resolve; cleanup.onabort = () => reject(cleanup.error); });
    database.close(); storage.close(); return results;
  });
  expect(result).toEqual(Array(8).fill({ codes: ['CorruptRecord', 'CorruptRecord', 'CorruptRecord'], unchanged: true }));
});

test("storage version changes release the connection and fence the old handle", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import('/targets/browser/host/assets/browser-application-storage.mjs');
    const application = 'proof/version-change';
    const storage = await openBrowserApplicationStorage(application, 1, `sha256:${'b'.repeat(64)}`,
      { implementationRegistry: ['browser/indexeddb@1'] });
    await storage.writeJson('source', { source: 'retained' });
    const request = indexedDB.open('conduit-browser-host-applications', 3);
    let blocked = false;
    let observed;
    const observation = new Promise(resolve => { observed = resolve; });
    const upgraded = new Promise((resolve, reject) => {
      request.onblocked = () => { blocked = true; observed(); };
      request.onsuccess = () => { observed(); resolve(request.result); };
      request.onerror = () => reject(request.error);
    });
    await observation;
    let stale = 'accepted';
    try { await storage.writeJson('late', { source: 'stale' }); } catch (error) { stale = error.code; }
    storage.close();
    const database = await upgraded;
    const read = database.transaction('application-state', 'readonly').objectStore('application-state').getAll();
    const records = await new Promise((resolve, reject) => { read.onsuccess = () => resolve(read.result); read.onerror = () => reject(read.error); });
    database.close();
    return { blocked, stale, records: records.map(record => ({ key: record.key, value: JSON.parse(record.value) })) };
  });
  expect(result).toEqual({ blocked: false, stale: 'StaleApplicationGeneration',
    records: [{ key: 'source', value: { source: 'retained' } }] });
});

for (const path of ['created', 'existing', 'race', 'reset', 'malformed']) {
  test(`Host identity connections settle before database upgrade (${path})`, async ({ page }) => {
    const result = await page.evaluate(async path => {
      const { openBrowserHostIdentity, resetBrowserHostIdentity } = await import('/targets/browser/host/assets/browser-host-identity.mjs');
      const first = await openBrowserHostIdentity();
      let stable = true;
      let refused = false;
      if (path === 'existing') stable = (await openBrowserHostIdentity()).hostId === first.hostId;
      if (path === 'race') {
        await resetBrowserHostIdentity();
        const identities = await Promise.all([openBrowserHostIdentity(), openBrowserHostIdentity()]);
        stable = identities[0].hostId === identities[1].hostId;
      }
      if (path === 'reset') await resetBrowserHostIdentity();
      if (path === 'malformed') {
        const open = indexedDB.open('conduit-browser-host-applications', 2);
        const database = await new Promise((resolve, reject) => { open.onsuccess = () => resolve(open.result); open.onerror = () => reject(open.error); });
        const tx = database.transaction('browser-host-identity', 'readwrite');
        const store = tx.objectStore('browser-host-identity');
        const get = store.get('durable-browser-host');
        const record = await new Promise((resolve, reject) => { get.onsuccess = () => resolve(get.result); get.onerror = () => reject(get.error); });
        store.put({ ...record, seed: Array(32).fill(0) });
        await new Promise((resolve, reject) => { tx.oncomplete = resolve; tx.onabort = () => reject(tx.error); });
        database.close();
        try { await openBrowserHostIdentity(); } catch { refused = true; }
      }
      const request = indexedDB.open('conduit-browser-host-applications', 3);
      const upgrade = await new Promise((resolve, reject) => {
        request.onblocked = () => resolve('blocked');
        request.onsuccess = () => { request.result.close(); resolve('upgraded'); };
        request.onerror = () => reject(request.error);
      });
      return { upgrade, stable, refused };
    }, path);
    expect(result).toEqual({ upgrade: 'upgraded', stable: true, refused: path === 'malformed' });
  });
}

test("Host identity refuses sparse signing seeds without filling or replacing them", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserHostIdentity } = await import('/targets/browser/host/assets/browser-host-identity.mjs');
    await openBrowserHostIdentity();
    const open = indexedDB.open('conduit-browser-host-applications', 2);
    const database = await new Promise((resolve, reject) => { open.onsuccess = () => resolve(open.result); open.onerror = () => reject(open.error); });
    const readRaw = async () => {
      const get = database.transaction('browser-host-identity', 'readonly').objectStore('browser-host-identity').get('durable-browser-host');
      return new Promise((resolve, reject) => { get.onsuccess = () => resolve(get.result); get.onerror = () => reject(get.error); });
    };
    const original = await readRaw();
    const put = async record => {
      const tx = database.transaction('browser-host-identity', 'readwrite');
      tx.objectStore('browser-host-identity').put(record);
      await new Promise((resolve, reject) => { tx.oncomplete = resolve; tx.onabort = () => reject(tx.error); });
    };
    const outcomes = [];
    for (const index of [0, 15, 31]) {
      const seed = new Array(32); seed[index] = 1;
      await put({ ...original, seed });
      let refused = false;
      try { await openBrowserHostIdentity(); } catch { refused = true; }
      const retained = await readRaw();
      outcomes.push({ refused, unchanged: retained.hostId === original.hostId
        && retained.seed.length === 32 && Object.keys(retained.seed).length === 1 && retained.seed[index] === 1 });
    }
    // Actual zero bytes are valid when all 32 positions exist and the seed is nonzero.
    const dense = Array(32).fill(0); dense[15] = 1;
    await put({ ...original, seed: dense });
    const restored = await openBrowserHostIdentity();
    const exactDense = restored.hostId === original.hostId && restored.seed.every((byte, index) => byte === dense[index]);
    database.close(); return { outcomes, exactDense };
  });
  expect(result).toEqual({ outcomes: Array(3).fill({ refused: true, unchanged: true }), exactDense: true });
});

for (const client of ['application', 'identity']) {
  test(`blocked ${client} startup refuses without a deferred schema upgrade`, async ({ page }) => {
    const result = await page.evaluate(async client => {
      const nativeFactory = indexedDB;
      const descriptor = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB');
      const first = nativeFactory.open('conduit-browser-host-applications', 1);
      first.onupgradeneeded = () => first.result.createObjectStore('legacy');
      const held = await new Promise((resolve, reject) => { first.onsuccess = () => resolve(first.result); first.onerror = () => reject(first.error); });
      let blocked, terminal;
      const blockedEvent = new Promise(resolve => { blocked = resolve; });
      const terminalEvent = new Promise(resolve => { terminal = resolve; });
      Object.defineProperty(globalThis, 'indexedDB', { configurable: true, value: { open(...args) {
        const request = nativeFactory.open(...args);
        request.addEventListener('blocked', blocked, { once: true });
        request.addEventListener('success', terminal, { once: true });
        request.addEventListener('error', terminal, { once: true });
        return request;
      } } });
      try {
        const attempt = client === 'application'
          ? (await import('/targets/browser/host/assets/browser-application-storage.mjs')).openBrowserApplicationStorage(
            'proof/blocked', 1, `sha256:${'c'.repeat(64)}`, { implementationRegistry: ['browser/indexeddb@1'] })
          : (await import('/targets/browser/host/assets/browser-host-identity.mjs')).openBrowserHostIdentity();
        const outcome = attempt.then(value => { value.close?.(); return 'opened'; }, error =>
          client === 'application' ? error.code : /blocked/.test(error.message) ? 'blocked' : error.message);
        await blockedEvent;
        held.close();
        const code = await outcome;
        await terminalEvent;
        const inspect = nativeFactory.open('conduit-browser-host-applications');
        const database = await new Promise((resolve, reject) => { inspect.onsuccess = () => resolve(inspect.result); inspect.onerror = () => reject(inspect.error); });
        const retained = { version: database.version, stores: Array.from(database.objectStoreNames) };
        database.close();
        return { code, retained };
      } finally { held.close(); Object.defineProperty(globalThis, 'indexedDB', descriptor); }
    }, client);
    expect(result).toEqual({ code: client === 'application' ? 'StorageUnavailable' : 'blocked',
      retained: { version: 1, stores: ['legacy'] } });
  });
}

test("retained bytes admit one successor across connections and reject stale generations", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import("/targets/browser/host/assets/browser-application-storage.mjs");
    const open = () => openBrowserApplicationStorage("proof/retained", 1, `sha256:${"a".repeat(64)}`,
      { implementationRegistry: ["browser/indexeddb@1"] });
    const first = await open();
    const second = await open();
    const publish = (handle, expected, next) => handle.compareExchangeBytes("slot", expected, next)
      .then(() => "Committed", error => error.code);
    const empty = new Uint8Array();
    await first.compareExchangeBytes("slot", null, empty);
    const duplicate = await publish(second, null, empty);
    const race = await Promise.all([publish(first, empty, Uint8Array.of(1)), publish(second, empty, Uint8Array.of(2))]);
    const winner = await second.readBytes("slot");
    const prior = winner.slice();
    const successor = Uint8Array.of(3);
    const commit = publish(second, winner, successor);
    winner.fill(0);
    successor.fill(0);
    const outcome = await commit;
    const stale = await publish(first, prior, Uint8Array.of(4));
    first.close();
    second.close();
    const reopened = await open();
    const recovered = Array.from(await reopened.readBytes("slot"));
    reopened.close();
    return { duplicate, race: race.sort(), outcome, stale, recovered };
  });
  expect(result).toEqual({ duplicate: "StaleGeneration", race: ["Committed", "StaleGeneration"],
    outcome: "Committed", stale: "StaleGeneration", recovered: [3] });
});

test("Body State recovery fences a previous Play and isolates Body and Gear slots", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import("/targets/browser/host/assets/browser-application-storage.mjs");
    const { prepareStateSlot } = await import("/targets/browser/host/assets/browser-resource-storage.mjs");
    const storage = await openBrowserApplicationStorage("proof/document", 1, `sha256:${"a".repeat(64)}`,
      { implementationRegistry: ["browser/indexeddb@1"] });
    const signal = new AbortController().signal;
    const open = (body, gear = "note") => {
      const placement = { placement_id: crypto.randomUUID(), gear_id: gear, kind_id: "state/value",
        implementation_id: "browser/indexeddb-body-state@1", host_calls: [{ contract_id: "conduit.host/browser-body-state@1" }] };
      const perform = prepareStateSlot(storage, placement, "checked");
      return (request_sequence, candidate_hex = "0000000000000000") => perform({
        schema: "conduit.browser/body-state-effect@1", checked_plot_id: "checked", gear_id: gear,
        placement_id: placement.placement_id, maximum_output_bytes: 264, request_sequence, candidate_hex,
      }, body, signal);
    };
    const original = open("one");
    await original(0);
    const committed = await original(1, "010000000000000061");
    const fresh = open("one");
    const recovered = await fresh(0);
    const stale = await original(2, "020000000000000062").catch(error => error.code);
    const other = await open("two")(0);
    const sibling = await open("one", "second")(0);
    const after = await open("one")(0);
    storage.close();
    return { stale, exact: [committed, recovered, after].every(bytes => bytes.length === 9 && bytes[0] === 1 && bytes[8] === 97),
      isolated: [other, sibling].every(bytes => bytes.length === 8 && bytes.every(byte => byte === 0)) };
  });
  expect(result).toEqual({ stale: "StaleGeneration", exact: true, isolated: true });
});

test("KEEP reserves its maximum before Current and refuses corrupt recovery", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import("/targets/browser/host/assets/browser-application-storage.mjs");
    const { prepareStateSlot } = await import("/targets/browser/host/assets/browser-resource-storage.mjs");
    const storage = await openBrowserApplicationStorage("proof/document-failure", 1, `sha256:${"b".repeat(64)}`,
      { implementationRegistry: ["browser/indexeddb@1"] });
    const placement = { placement_id: "writer", gear_id: "note", kind_id: "state/value",
      implementation_id: "browser/indexeddb-body-state@1", host_calls: [{ contract_id: "conduit.host/browser-body-state@1" }] };
    const signal = new AbortController().signal;
    let key;
    const open = () => {
      const perform = prepareStateSlot({ ...storage, readBytes(id) { key = id; return storage.readBytes(id); } }, placement, "checked");
      return (request_sequence, candidate_hex = "0000000000000000") => perform({
        schema: "conduit.browser/body-state-effect@1", checked_plot_id: "checked", gear_id: "note",
        placement_id: "writer", maximum_output_bytes: 264, request_sequence, candidate_hex,
      }, "body", signal);
    };
    const writer = open();
    await writer(0);
    await writer(1, "010000000000000061");
    const committed = await storage.readBytes(key);
    const { maximumApplicationBytes, maximumValueBytes } = storage.bounds;
    let remaining = maximumApplicationBytes - committed.length;
    for (let i = 0; remaining > 0; i++) {
      const size = Math.min(remaining, maximumValueBytes);
      await storage.writeBytes("filler/" + i, new Uint8Array(size));
      remaining -= size;
    }
    const failure = await openOther().catch(error => error.code);
    function openOther() {
      const other = prepareStateSlot(storage, placement, "other");
      return other({ schema: "conduit.browser/body-state-effect@1", checked_plot_id: "other", gear_id: "note",
        placement_id: "writer", maximum_output_bytes: 264, request_sequence: 0, candidate_hex: "00" }, "body", signal);
    }
    await writer(2, "0200000000000000" + "62".repeat(256));
    const recovered = Array.from(await open()(0));
    const damaged = await storage.readBytes(key);
    damaged[damaged.length - 1] ^= 1;
    await storage.writeBytes(key, damaged);
    const corrupt = await open()(0).catch(error => error.code);
    const after = await storage.readBytes(key);
    storage.close();
    return { failure, recovered, corrupt, unchanged: damaged.every((byte, i) => byte === after[i]) };
  });
  expect(result).toEqual({ failure: "ApplicationCapacityExhausted", recovered: [2, 0, 0, 0, 0, 0, 0, 0, ...Array(256).fill(98)],
    corrupt: "CorruptRecord", unchanged: true });
});

test("KEEP cancellation before dispatch prevents a write and cancellation during commit reports its outcome", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { openBrowserApplicationStorage } = await import("/targets/browser/host/assets/browser-application-storage.mjs");
    const { prepareStateSlot } = await import("/targets/browser/host/assets/browser-resource-storage.mjs");
    const storage = await openBrowserApplicationStorage("proof/cancel", 1, `sha256:${"c".repeat(64)}`,
      { implementationRegistry: ["browser/indexeddb@1"] });
    const placement = { placement_id: "writer", gear_id: "flag", kind_id: "state/value",
      implementation_id: "browser/indexeddb-body-state@1", host_calls: [{ contract_id: "conduit.host/browser-body-state@1" }] };
    const request = (sequence, value) => ({
      schema: "conduit.browser/body-state-effect@1", checked_plot_id: "flags", gear_id: "flag",
      placement_id: "writer", maximum_output_bytes: 1, request_sequence: sequence, candidate_hex: value,
    });
    const current = new AbortController();
    const late = new AbortController();
    let dispatched = 0;
    const writer = prepareStateSlot({ ...storage, compareExchangeBytes(...args) {
      const transaction = storage.compareExchangeBytes(...args);
      if (++dispatched === 2) late.abort();
      return transaction;
    } }, placement, "flags");
    await writer(request(0, "00"), "body", current.signal);
    current.abort();
    const early = await writer(request(1, "01"), "body", current.signal).catch(error => error.name);
    const committed = await writer(request(1, "01"), "body", late.signal);
    const next = prepareStateSlot(storage, placement, "flags");
    const recovered = await next(request(0, "00"), "body", new AbortController().signal);
    storage.close();
    return { early, dispatched, committed: [...committed], recovered: [...recovered] };
  });
  expect(result).toEqual({ early: "AbortError", dispatched: 2, committed: [1], recovered: [1] });
});

for (const phase of ["before commit", "after commit"]) {
  test(`KEEP recovers after the page disappears ${phase} without acknowledgement`, async ({ page }) => {
    // Navigate from the test driver only after the actual transaction boundary,
    // while the writer is still unable to acknowledge. An engine's choice of
    // abandonment error is not the evidence that a fresh realm recovered KEEP.
    let reportBoundary;
    const boundary = new Promise(resolve => { reportBoundary = resolve; });
    await page.exposeFunction("keepInterruptionBoundary", reportBoundary);
    async function run(write) {
      return page.evaluate(async ({ publish, phase }) => {
        const { openBrowserApplicationStorage } = await import("/targets/browser/host/assets/browser-application-storage.mjs");
        const { prepareStateSlot } = await import("/targets/browser/host/assets/browser-resource-storage.mjs");
        const storage = await openBrowserApplicationStorage("proof/interrupted", 1, `sha256:${"d".repeat(64)}`,
          { implementationRegistry: ["browser/indexeddb@1"] });
        const placement = { placement_id: "writer", gear_id: "flag", kind_id: "state/value",
          implementation_id: "browser/indexeddb-body-state@1", host_calls: [{ contract_id: "conduit.host/browser-body-state@1" }] };
        // Keep the unfulfilled promise reachable from this actual old realm.
        const proof = publish ? { boundary: null, acknowledged: false, park: new Promise(() => {}) } : null;
        if (proof) globalThis.__keepInterruptionProof = proof;
        let calls = 0;
        const perform = prepareStateSlot({ ...storage, async compareExchangeBytes(...args) {
          if (++calls !== 2) return storage.compareExchangeBytes(...args);
          let transaction;
          if (phase === "before commit") {
            const put = IDBObjectStore.prototype.put;
            let transactionOutcome, queued = 0;
            IDBObjectStore.prototype.put = function (...values) {
              const request = put.apply(this, values);
              if (this.name === "application-state" && values[0]?.applicationIdentity === "proof/interrupted") {
                queued++;
                transactionOutcome = new Promise(resolve => {
                  this.transaction.addEventListener("abort", () => resolve("aborted"), { once: true });
                  this.transaction.addEventListener("complete", () => resolve("committed"), { once: true });
                });
                this.transaction.abort();
              }
              return request;
            };
            let refusal;
            try { await storage.compareExchangeBytes(...args); }
            catch (error) { refusal = error; }
            finally { IDBObjectStore.prototype.put = put; }
            if (queued !== 1 || refusal?.name !== "BrowserStorageRefusal" || refusal.code !== "StorageUnavailable") {
              throw new Error("Expected precisely one deliberately aborted storage write", { cause: refusal });
            }
            transaction = await transactionOutcome;
            if (transaction !== "aborted") throw new Error("The pre-commit transaction did not abort");
          } else {
            await storage.compareExchangeBytes(...args);
            transaction = "committed";
          }
          proof.boundary = { transaction, calls };
          await globalThis.keepInterruptionBoundary(proof.boundary);
          await proof.park;
        } }, placement, "flags");
        const request = sequence => perform({
          schema: "conduit.browser/body-state-effect@1", checked_plot_id: "flags", gear_id: "flag",
          placement_id: "writer", maximum_output_bytes: 1, request_sequence: sequence, candidate_hex: sequence ? "01" : "00",
        }, "body", new AbortController().signal);
        const recovered = await request(0);
        if (publish) {
          await request(1);
          proof.acknowledged = true;
        }
        storage.close();
        return [...recovered];
      }, { publish: write, phase });
    }
    let settled = false;
    const oldOutcome = run(true).then(
      value => { settled = true; return { kind: "returned", value }; },
      error => { settled = true; return { kind: "rejected", message: error.message }; },
    );
    const expectedBoundary = { transaction: phase === "before commit" ? "aborted" : "committed", calls: 2 };
    // An unrelated application rejection or unexpected return before the
    // barrier is a test failure, not an interchangeable interruption outcome.
    expect(await Promise.race([boundary.then(value => ({ kind: "boundary", value })), oldOutcome]))
      .toEqual({ kind: "boundary", value: expectedBoundary });
    expect(await page.evaluate(() => ({
      boundary: globalThis.__keepInterruptionProof.boundary,
      acknowledged: globalThis.__keepInterruptionProof.acknowledged,
    }))).toEqual({ boundary: expectedBoundary, acknowledged: false });
    expect(settled).toBe(false);
    await Promise.all([
      page.waitForEvent("framenavigated", { predicate: frame => frame === page.mainFrame() }),
      page.reload({ waitUntil: "load" }),
    ]);
    expect(await page.evaluate(() => Object.hasOwn(globalThis, "__keepInterruptionProof"))).toBe(false);
    const abandoned = await oldOutcome;
    expect(abandoned.kind).toBe("rejected");
    // Chromium may report the disappearing evaluation as context destruction
    // or promise collection. Only these browser-level outcomes are admitted,
    // and only after transaction, no-ack and fresh-realm checks above.
    expect(abandoned.message).toMatch(/^page\.evaluate: (?:Execution context was destroyed(?:, most likely because of a navigation)?|Resulting promise was garbage collected)\.?$/i);
    expect(await run(false)).toEqual([phase === "before commit" ? 0 : 1]);
  });
}

test("volatile KEEP fences replacement Plays and expires only at its own boundary", async ({ page }) => {
  const result = await page.evaluate(async () => {
    const { prepareStateSlot, prepareStateScope } = await import("/targets/browser/host/assets/browser-resource-storage.mjs");
    const api = {};
    function play(gear, duration, wakeId, bootId = "boot-a") {
      const placement = { placement_id: "writer", gear_id: gear, kind_id: "state/value",
        configuration: [{ key: "retained-duration", value: { Text: duration } }],
        implementation_id: "browser/volatile-state@1", host_calls: [{ contract_id: "conduit.host/browser-body-state@1" }] };
      const scope = prepareStateScope(api, "host", bootId, { plan: { body_id: "body" }, wake: { wake_id: wakeId } });
      const perform = prepareStateSlot(null, placement, "flags", scope);
      scope.activate();
      return async (sequence, value = "00", signal = new AbortController().signal) => {
        const bytes = await perform({
          schema: "conduit.browser/body-state-effect@1", checked_plot_id: "flags", gear_id: gear,
          placement_id: "writer", maximum_output_bytes: 1, request_sequence: sequence, candidate_hex: value,
        }, "body", signal);
        return bytes[0];
      };
    }
    const first = play("flag", "wake", "wake-a");
    await first(0);
    await first(1, "01");
    const next = play("flag", "wake", "wake-a");
    const replacement = await next(0);
    const stale = await first(2).catch(error => error.code);
    const cancelled = await next(1, "00", AbortSignal.abort()).catch(error => error.name);
    const preserved = await play("flag", "wake", "wake-a")(0);
    const boot = play("session", "boot", "wake-a");
    await boot(0);
    await boot(1, "01");
    const newWake = await play("flag", "wake", "wake-b")(0);
    const sameBoot = await play("session", "boot", "wake-b")(0);
    await play("two", "boot", "wake-b")(0);
    const last = play("three", "boot", "wake-b");
    await last(0);
    const full = await Promise.resolve().then(() => play("overflow", "boot", "wake-b")).catch(error => error.code);
    const stillOwned = await last(1, "01");
    const newBoot = await play("session", "boot", "wake-c", "boot-b")(0);
    return { replacement, stale, cancelled, preserved, newWake, sameBoot, full, stillOwned, newBoot };
  });
  expect(result).toEqual({ replacement: 1, stale: "StaleGeneration", cancelled: "AbortError",
    preserved: 1, newWake: 0, sameBoot: 1, full: "QuotaExhausted", stillOwned: 1, newBoot: 0 });
});
