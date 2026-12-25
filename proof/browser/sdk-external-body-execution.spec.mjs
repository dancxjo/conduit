import { BROWSER_COLD_PREPARATION_MS } from "./browser-preparation.mjs";
import { spawn } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { startPresenceProbe } from "./browser-presence-support.mjs";
import { preparationState, processOutput } from "./process-output.mjs";
import { prepareFieldStationPackage } from "./field-station-package.mjs";
import { birthWorkspaceEvidence } from "./workspace-body-evidence-support.mjs";

test.beforeAll(async ({}, testInfo) => {
  testInfo.setTimeout(120_000);
  await prepareFieldStationPackage();
});

test("a Workspace Body continues through the browser SDK without a Patchbay page runtime", async ({ page }) => {
  test.setTimeout(2 * BROWSER_COLD_PREPARATION_MS + 30_000);
  const journey = await openExternalBody(page, {
    friendlyName: "SDK Workbench",
    titles: ["Button Across the Room", "Clock", "Desk Telegraph"],
    plots: [
      ["button-across-room", "plots/button-across-room/main.conduit"],
      ["clock", "plots/clock/main.conduit"],
      ["desk_telegraph", "plots/desk-telegraph/main.conduit"],
    ],
  });
  try {
    await page.evaluate(() => globalThis.__conduitSdkParticipation.begin());
    const facePlacements = [
      ...journey.proposal.plan.plots.flatMap(({ plan }) => plan.fragments.flatMap(({ placements }) => placements)),
      ...journey.proposal.plan.mask_topologies.flatMap(({ chains }) => chains.slice(0, 1)
        .flatMap(({ plan }) => plan.fragments.flatMap(({ placements }) => placements))),
    ].filter(({ resources }) => resources.some(({ class_id }) => class_id === "conduit.resource/face-slot@1"));
    await expect(page.locator("#external-body-output output")).toHaveCount(facePlacements.length);
    expect(await page.locator("#external-body-output output").evaluateAll(outputs =>
      outputs.map(output => output.dataset.placementId).sort()))
      .toEqual(facePlacements.map(({ placement_id }) => placement_id).sort());
    await expect(page.locator("#external-body-output")).toContainText("3");
    await page.getByRole("group", { name: "External Body Play input", exact: true }).hover();
    await page.mouse.down();
    await expect(page.locator('[data-face-kind="face/indicator-state"]')).toHaveText("Button state: true");
    await page.mouse.up();
    await expect(page.locator('[data-face-kind="face/indicator-state"]')).toHaveText("Button state: false");
    await expect(page.locator('[data-face-kind="face/tick"]'))
      .toHaveText(/^Clock tick: \d+$/, { timeout: 15_000 });
    const { receipt, terminal } = await finishExternalBody(page, journey);
    expect(receipt).toMatchObject({
      schema: "conduit.tour/manifestation-receipt@3",
      active_play_id: journey.claim.play.active_play_id,
      disposition: "cancelled",
      timer_completions: 4,
      manifestation_completions: 6,
    });
    expect(terminal.body_planning.execution_claims.at(-1).phase.Terminal.disposition).toBe("cancelled");
    expect(receipt.kernel_signs).toMatchObject({
      host_id: journey.host.id,
      boot_id: journey.host.bootId,
      active_play_id: journey.claim.play.active_play_id,
    });
    expect(receipt.kernel_signs.placements.map(({ placement_id }) => placement_id).sort()).toEqual(
      journey.proposal.plan.plots.flatMap(({ plan }) => plan.fragments
        .flatMap(({ placements }) => placements.map(({ placement_id }) => placement_id))).sort(),
    );
  } finally {
    await journey.cleanup();
  }
});

test("Rosehip measurement processing and bounded history continue through the SDK", async ({ page }) => {
  test.setTimeout(2 * BROWSER_COLD_PREPARATION_MS + 30_000);
  const journey = await openExternalBody(page, {
    friendlyName: "Rosehip House",
    titles: ["Button Across the Room", "Little Seismograph"],
    plots: [
      ["button-across-room", "plots/button-across-room/main.conduit"],
      ["little-seismograph-display", "plots/little-seismograph/main.conduit"],
    ],
  });
  try {
    await page.evaluate(() => globalThis.__conduitSdkParticipation.begin());
    await expect(page.locator('[data-face-kind="face/measurement-plot"]'))
      .toHaveText("Measurements: plot 1 samples · 0 omitted");
    await expect(page.locator('[data-face-kind="face/measurement-threshold"]'))
      .toHaveText("Threshold state: threshold Above · Some(RoseAbove)");
    const { receipt, terminal } = await finishExternalBody(page, journey);
    expect(receipt).toMatchObject({
      schema: "conduit.tour/manifestation-receipt@3",
      active_play_id: journey.claim.play.active_play_id,
      disposition: "cancelled",
    });
    expect(terminal.body_planning.body_id).toBe(journey.bodyId);
    expect(terminal.body_planning.execution_claims).toHaveLength(1);
  } finally {
    await journey.cleanup();
  }
});

async function openExternalBody(page, { friendlyName, titles, plots }) {
  const temporary = await mkdtemp(join(tmpdir(), "conduit-sdk-external-body-"));
  const processes = [];
  const cleanup = async () => {
    for (const process of processes) if (process.exitCode === null) process.kill("SIGTERM");
    await rm(temporary, { recursive: true, force: true });
  };
  try {
    const { current, evidencePath } = await birthWorkspaceEvidence(
      page, temporary, friendlyName, titles, "body.json",
    );
    const probe = await startPresenceProbe(["--body-evidence", evidencePath]);
    processes.push(probe.process);
    const coordinator = await startCoordinator(evidencePath, probe.url, plots, processes);

    await page.goto(`/proof/browser/sdk-body-participation/?body=${encodeURIComponent(probe.url)}`);
    await expect(page.locator("#status")).toHaveText("Browser Host participating", { timeout: 15_000 });
    await expect.poll(() => page.evaluate(() => {
      const observed = globalThis.__conduitSdkParticipation?.evidence();
      return Boolean(observed?.biography && observed?.offer);
    })).toBe(true);

    const api = path => new URL(`/api/${path}`, coordinator.url).href;
    const observed = await page.evaluate(() => globalThis.__conduitSdkParticipation.evidence());
    await post(page, api("body-membership-evidence"), observed.biography);
    await post(page, api("body-host-offer-evidence"), observed.offer);
    const requirements = await get(page, api("body-planning-requirements"));
    const { executable, advertisement } = await page.evaluate(() => ({
      executable: globalThis.__conduitSdkParticipation.executionCapabilities(),
      advertisement: globalThis.__conduitSdkParticipation.participation.advertisement,
    }));
    // Membership includes independently installed webchat, media, Face nucleus
    // and Mask entrances, which are not ordinary SDK Body workload executors.
    // Compare the exact identities, not the current number of installations.
    const otherEntranceArtifacts = new Set([
      "conduit-browser-runtime/external-websocket-client@1",
      "conduit-browser-runtime/chat-state@1", "conduit-browser-runtime/chat-submit@1",
      "conduit-browser-runtime/chat-transport-text-adapter@1",
      "conduit-browser-runtime/human-media@1", "conduit-browser-runtime/face-nucleus@1",
    ]);
    const maskProfiles = new Set(["browser/mask@1", "browser/owner-face-full@1"]);
    const otherEntrance = offer =>
      otherEntranceArtifacts.has(offer.artifact_id) ||
      maskProfiles.has(offer.execution_profile_id);
    const buffered = "browser/webaudio-buffered-continuous-pcm@1";
    const ordinary = advertisement.capabilities.filter(offer => !otherEntrance(offer));
    expect(advertisement.capabilities.map(offer => offer.capability_id))
      .not.toContain(buffered);
    expect(advertisement.resources.map(resource => resource.class_id))
      .not.toContain("conduit.resource/browser-audio-render-buffer@1");
    expect(new Set(executable).size).toBe(executable.length);
    expect([...executable].sort()).toEqual([
      ...ordinary.map(offer => offer.capability_id), buffered,
    ].sort());
    for (const offer of advertisement.capabilities.filter(otherEntrance)) {
      expect(executable).not.toContain(offer.capability_id);
    }
    expect(executable).toContain("browser/kernel-audio-low-pass-q14@1");
    expect(executable).toContain("browser/dom-edit-document@1");
    expect(executable).toContain("browser/ambient-wallpaper@1");
    expect(executable).toContain("browser/face-ambient-wallpaper@1");
    expect(executable).toContain("browser/patchbay-accept-interaction@1");
    expect(executable).toContain("browser/kernel-text-edit-document@1");
    expect(executable).toContain("browser/dom-text-editor@1");
    expect(executable).toContain("browser/kernel-saved-choice@1");
    expect(executable).toContain("browser/webaudio-continuous-pcm@1");
    for (const identity of [
      "browser/exact-quantity-conversion@1", "browser/exact-temperature-difference-conversion@1",
      "browser/exact-quantity-comparison@1", "browser/exact-temperature-difference-comparison@1",
      "browser/converted-equals@1",
      "browser/unit-dimension@1", "browser/quantity-dimension@1",
    ]) expect(executable).toContain(identity);
    const selection = await page.evaluate(kindIds => {
      const sdk = globalThis.__conduitSdkParticipation;
      const executable = new Set(sdk.executionCapabilities());
      const advertisement = sdk.participation.advertisement;
      const capabilities = kindIds.map(kind => advertisement.capabilities
        .find(offer => offer.kind_id === kind && (executable.has(offer.capability_id) || kind === "face/browser-dom-mask")));
      if (capabilities.some(offer => !offer)) throw new Error("SDK Host cannot realize the active Body workset");
      const resourceClasses = new Set(capabilities
        .flatMap(offer => offer.resource_requirements.map(requirement => requirement.class_id)));
      return {
        capabilityIds: [...new Set(capabilities.map(offer => offer.capability_id))].sort(),
        resourcePoolIds: advertisement.resources
          .filter(offer => resourceClasses.has(offer.class_id)).map(offer => offer.pool_id).sort(),
      };
    }, [...requirements.kind_ids, ...requirements.mask_kind_ids]);
    await page.evaluate(requested =>
      globalThis.__conduitSdkParticipation.participation.requestOfferEvidence(requested), selection);
    await expect.poll(() => page.evaluate(() =>
      globalThis.__conduitSdkParticipation.evidence().offer?.stage)).toBe("Planning");
    const planningOffer = await page.evaluate(() => globalThis.__conduitSdkParticipation.evidence().offer);
    await post(page, api("body-host-planning-offer"), planningOffer);

    const proposal = await get(page, api("body-execution-proposal"));
    expect(proposal.plan.body_id).toBe(current.body_id);
    const observations = await page.evaluate(value =>
      globalThis.__conduitSdkParticipation.prepare(value), proposal);
    expect(observations.length).toBeGreaterThanOrEqual(2);
    const inspection = await page.evaluate(() =>
      globalThis.__conduitSdkParticipation.planInspection());
    expect(inspection).toMatchObject({
      schema: "conduit.browser/body-plan-inspection@1",
      bodyId: current.body_id,
      wakeId: proposal.wake.wake_id,
      planId: proposal.plan.plan_id,
    });
    expect(inspection.plan).toEqual(proposal.plan);
    await expect(page.locator("#body-plan-inspection")).toContainText(`Selected body Plan ${proposal.plan.plan_id}`);
    const placementCount = proposal.plan.plots.reduce((count, plot) => count
      + plot.plan.fragments.reduce((subtotal, fragment) => subtotal + fragment.placements.length, 0), 0);
    await expect(page.locator("#body-plan-inspection [data-placement-id]")).toHaveCount(placementCount);
    const host = await page.evaluate(() => globalThis.__conduitSdkParticipation.host.current());
    const claimed = await post(page, api("body-execution"), {
      schema: "conduit.body/execution-request@1",
      action: { kind: "Claim", plan_id: proposal.plan.plan_id, host_id: host.id, boot_id: host.bootId },
    });
    const claim = claimed.body_planning.execution_claims.at(-1);
    const started = await page.evaluate(identity =>
      globalThis.__conduitSdkParticipation.start(identity), claim.play);
    expect(started.play).toEqual(claim.play);
    await post(page, api("body-execution"), {
      schema: "conduit.body/execution-request@1",
      action: { kind: "Started", play: claim.play, wake_at_start: started.wakeAtStart },
    });
    // Explicit Node-backed HTTP carrier: real owner response bytes cross this
    // bounded transport; this proves no direct cross-origin browser fetch claim.
    await page.exposeFunction('__conduitBodyOwnerCarrier', async request => {
      const url = new URL(request.url);
      const methods = new Map([
        ['/api/body-face-publication', 'GET'], ['/api/body-face-acknowledge', 'POST'],
        ['/api/body-face-interact', 'POST'], ['/api/body-execution', 'POST'],
      ]);
      if (url.origin !== new URL(coordinator.url).origin || url.search || url.hash
          || methods.get(url.pathname) !== request.method || !Array.isArray(request.body)
          || request.body.length > 1024 * 1024
          || request.body.some(byte => !Number.isInteger(byte) || byte < 0 || byte > 255)
          || (request.method === 'GET' && request.body.length)) throw new Error('Refused owner HTTP carrier request');
      const response = await page.request.fetch(url.href, { method: request.method,
        ...(request.method === 'POST' ? { data: Buffer.from(request.body), headers: { 'Content-Type': 'application/json' } } : {}) });
      const bytes = await response.body();
      if (bytes.length > 2 * 1024 * 1024) throw new Error('Owner response exceeds carrier bound');
      return { status: response.status(), bytes: Array.from(bytes) };
    });
    const bodyFace = await page.evaluate(async coordinator => {
      const shown = await globalThis.__conduitSdkParticipation.showBodyFace(coordinator);
      return { view: shown.view, observation: shown.observation };
    }, coordinator.url);
    expect(bodyFace.view).toMatchObject({ show_state: 'available', interactions_admitted: true });
    expect(bodyFace.observation.mask_show.show.host_id).toBe(host.id);
    expect(bodyFace.observation.mask_show.show.boot_id).toBe(host.bootId);
    expect(bodyFace.observation.execution.remote_signs.length).toBeGreaterThan(0);
    return { api, bodyId: current.body_id, claim, cleanup, host, proposal };
  } catch (error) {
    await cleanup();
    throw error;
  }
}

async function finishExternalBody(page, journey) {
  const ownerFace = page.locator('#body-owner-face');
  const menu = ownerFace.locator('details[data-body-menu]');
  await expect(menu).toHaveCount(1);
  if (!(await menu.evaluate(node => node.open))) await menu.locator(':scope > summary').click();
  await menu.getByRole('button', { name: 'Lull', exact: true }).click();
  await expect(page.locator('#body-owner-face')).toHaveAttribute('data-body-face-disposition', 'lulled');
  const receipt = await page.evaluate(() => globalThis.__conduitSdkParticipation.cancel());
  const terminal = await get(page, journey.api('snapshot'));
  expect(terminal.body_planning.lifecycle).toBe('Lulled');
  return { receipt, terminal };
}

async function startCoordinator(evidencePath, invitation, plots, processes) {
  const budget = preparationState(BROWSER_COLD_PREPARATION_MS);
  const process = spawn("target/debug/conduit-browser-patchbay-workbench", [
    "--body-evidence", evidencePath,
    "--external-reader",
    "--body-mask", "browser-dom",
    "--body-invitation", invitation,
    ...plots.flatMap(([name, source]) => ["--plot", name, source]),
  ], { cwd: new URL("../..", import.meta.url).pathname, stdio: ["ignore", "pipe", "pipe"] });
  processes.push(process);
  const match = await processOutput(process, /PATCHBAY_HTML_URL=(http:\/\/127\.0\.0\.1:\d+)/,
    "Body coordinator", budget);
  return { url: match[1] };
}

async function get(page, url) {
  const response = await page.request.get(url);
  if (!response.ok()) throw new Error(`${url} returned ${response.status()}: ${await response.text()}`);
  return response.json();
}

async function post(page, url, data) {
  const response = await page.request.post(url, { data });
  if (!response.ok()) throw new Error(`${url} returned ${response.status()}: ${await response.text()}`);
  return response.json();
}
