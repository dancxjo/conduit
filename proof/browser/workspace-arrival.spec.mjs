import { memoryEditor, enterMemoryText } from "./workspace-editor.mjs";
import { BROWSER_COLD_PREPARATION_MS, waitForWorkspacePreparation } from "./browser-preparation.mjs";
import { observeRealAudio } from "./browser-audio-proof.mjs";
import { expect, test } from "@playwright/test";
import { readFileSync } from "node:fs";
import { startStaticProduct } from "./static-product-server.mjs";

let entrance;
test.beforeEach(async () => { entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/"); });
test.afterEach(() => entrance?.child.kill());

async function inventory(page) {
  const response = await page.request.get(new URL("plots/initial-body.conduit", entrance.url).href);
  expect(response.ok()).toBe(true);
  return response.json();
}

function selectedSource(bundled, names) {
  return bundled.plots
    .filter((plot) => names.includes(plot.entry ?? plot.slug.replaceAll('-', '_')))
    .map((plot) => plot.source.trimEnd())
    .join("\n\n");
}

test("Crib retains checked Stem at Birth without acquiring builder authority", async ({ page }) => {
  await page.goto(entrance.url);
  const birth = page.locator(".body-birth-runner");
  const stem = birth.getByRole("checkbox", { name: "Stem", exact: true });
  await expect(stem).toBeVisible();
  await expect(stem).not.toBeChecked();
  const bundled = await inventory(page);
  expect(bundled.plots.find(plot => plot.slug === "stem")).toMatchObject({
    title: "Stem",
    entry: "stem/main",
  });
  await stem.check();
  await birth.getByRole("button", { name: "Birth Body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  const resident = page.getByRole("navigation", { name: "Your plots" }).getByRole("button", { name: "Stem", exact: true });
  await expect(resident).toBeVisible();
  const checkedPlotId = await resident.getAttribute("data-checked-plot-id");
  const body = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(body.initial_plots).toEqual(expect.arrayContaining([
    expect.objectContaining({ checked_plot_id: checkedPlotId }),
  ]));
  expect(body.active_play_id).toBeFalsy();
  await resident.click();
  const configuration = page.locator("[data-workspace-stem]");
  await configuration.getByRole("button", { name: "Review Host", exact: true }).click();
  await expect(configuration.getByRole("button", { name: "Prepare Seed", exact: true })).toBeVisible();
  expect((await page.evaluate(() => globalThis.__conduitWorkspace.current())).active_play_id).toBeFalsy();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Refused");
  const afterRefusal = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(afterRefusal.body_id).toBe(body.body_id);
  expect(afterRefusal.active_play_id).toBeFalsy();
});

test("resident Stem prepares and joins a local Host into the same Body", async ({ page }) => {
  test.setTimeout(150_000);
  await page.goto(entrance.url);
  const birth = page.locator(".body-birth-runner");
  await birth.getByRole("checkbox", { name: "Stem", exact: true }).check();
  await birth.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("navigation", { name: "Your plots" }).getByRole("button", { name: "Stem", exact: true }).click();
  const before = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  const configuration = page.locator("[data-workspace-stem]");
  await configuration.getByRole("button", { name: "Review Host", exact: true }).click();
  await configuration.getByRole("button", { name: "Prepare Seed", exact: true }).click();
  const launch = configuration.getByRole("button", { name: "Launch and join browser Host", exact: true });
  await expect(launch).toBeVisible({ timeout: 75_000 });
  await page.getByRole("button", { name: "lull body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  expect((await page.evaluate(() => globalThis.__conduitWorkspace.current())).body_id).toBe(before.body_id);
  await configuration.getByRole("button", { name: "Prepare Seed", exact: true }).click();
  await expect(launch).toBeVisible({ timeout: 75_000 });
  await launch.click();
  await expect(launch).toBeHidden();
  await expect.poll(() => page.evaluate(() =>
    globalThis.__conduitWorkspace.evidence().evidence.membership.parts.length), { timeout: 45_000 }).toBe(2);
  const after = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(after.body_id).toBe(before.body_id);
  expect(after.host_id).toBe(before.host_id);
  expect(after.boot_id).toBe(before.boot_id);
});

test("Birth hands off to a Lulled Body; Wake starts listening Plots and reload preserves the body", async ({ page }, testInfo) => {
  test.setTimeout(20_000 + 2 * BROWSER_COLD_PREPARATION_MS);
  await page.setViewportSize({ width: 1280, height: 1000 });
  await page.goto(entrance.url);
  const birth = page.locator(".body-birth-runner");
  await expect(birth.getByRole("heading", { name: "A body of your own" })).toBeVisible();
  await expect(birth.getByRole("checkbox", { name: "Memory Lantern", exact: true })).toBeChecked();
  await birth.getByLabel("Friendly Body name", { exact: true }).fill("Roseau");
  await birth.getByRole("checkbox", { name: "Desk Telegraph", exact: true }).check();
  await page.screenshot({ path: testInfo.outputPath("workspace-birth.png"), fullPage: true });
  await birth.getByRole("button", { name: "Birth Body", exact: true }).click();
  await expect(page.locator("[data-body-name]")).toHaveText("Roseau");
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  await expect(page.locator("#surface-guidance")).toContainText("Wake it to start its plots");
  await expect(page.locator("#plot-input")).toHaveAttribute("aria-disabled", "true");
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  await expect(page.locator("[data-wake-body]")).toBeHidden();
  const identity = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  const first = await identity();
  await expect(page.getByRole("navigation", { name: "Your plots" }).locator("[data-checked-plot-id]")).toHaveCount(4);
  const plots = page.getByRole("navigation", { name: "Your plots" });
  const lantern = plots.getByRole("button", { name: "Memory Lantern", exact: true });
  const telegraph = plots.getByRole("button", { name: "Desk Telegraph", exact: true });
  await lantern.click();
  await expect(lantern).toHaveAttribute("aria-pressed", "true");
  const output = page.locator("[data-plot-output] output:visible");
  const editor = memoryEditor(page);
  await enterMemoryText(page, "h");
  await enterMemoryText(page, "hi");
  await telegraph.click();
  await expect(telegraph).toHaveAttribute("aria-pressed", "true");
  await expect(page.locator("#plot-input")).toBeFocused();
  await page.keyboard.press("o");
  await page.keyboard.press("k");
  await page.keyboard.press("Enter");
  await expect(output).toHaveText("Received message: ok");
  await lantern.click();
  await expect(lantern).toHaveAttribute("aria-pressed", "true");
  await expect(editor).toHaveValue("hi");
  // Read the authoritative selected partition, rather than pinning a topology
  // census or accepting a footer that still names the previous Plot.
  const selectionEvidence = await page.evaluate(() => globalThis.__conduitWorkspace.evidence());
  const lanternId = await lantern.getAttribute("data-checked-plot-id");
  expect(selectionEvidence.foreground.checked_plot_id).toBe(lanternId);
  expect(selectionEvidence.realization.plan.plan_id).toBe(first.plan_id);
  expect(selectionEvidence.realization.play.active_play_id).toBe(first.active_play_id);
  const partition = selectionEvidence.realization.plan.plots.find(item => item.plot.checked_plot_id === lanternId);
  expect(partition.plot).toEqual(selectionEvidence.foreground);
  expect(partition.plan.fragments).toHaveLength(1);
  const { placements, connections } = partition.plan.fragments[0];
  const state = placements.find(node => node.kind_id === "state/value");
  const view = placements.find(node => node.kind_id === "face/edit-document");
  expect(state).toBeDefined();
  expect(view).toBeDefined();
  expect(connections).toEqual(expect.arrayContaining([
    expect.objectContaining({ source_placement_id: state.placement_id, sink_placement_id: view.placement_id }),
    expect.objectContaining({ source_placement_id: view.placement_id, sink_placement_id: state.placement_id }),
  ]));
  const flow = `${placements.length} Gears · ${connections.length} Cords`;
  expect(selectionEvidence.foreground_flow).toBe(flow);
  await expect(page.locator("[data-flow-label]")).toHaveText(flow);
  await editor.focus();
  await expect(editor).toBeFocused();
  await editor.press("Backspace");
  await expect(editor).toHaveValue("h");
  expect((await identity()).active_play_id).toBe(first.active_play_id);
  expect((await identity()).plan_id).toBe(first.plan_id);
  await page.screenshot({ path: testInfo.outputPath("workspace-listening.png"), fullPage: true });

  await telegraph.click();
  await expect(telegraph).toHaveAttribute("aria-pressed", "true");
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await waitForWorkspacePreparation(page);
  await expect(page.locator("#surface-title")).toHaveText("Desk Telegraph");
  const restored = await identity();
  expect(restored.body_id).toBe(first.body_id);
  expect(restored.host_id).toBe(first.host_id);
  expect(restored.boot_id).not.toBe(first.boot_id);
  expect(restored.plan_id).not.toBe(first.plan_id);
  expect(restored.active_play_id).not.toBe(first.active_play_id);
  await page.keyboard.press("n");
  await page.keyboard.press("Enter");
  await expect(output).toHaveText("Received message: n");
  await page.screenshot({ path: testInfo.outputPath("workspace-returned.png"), fullPage: true });
  await page.getByRole("button", { name: "lull body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  expect((await identity()).body_id).toBe(first.body_id);
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await waitForWorkspacePreparation(page, { expectedState: "Lulled" });
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  await expect(page.getByRole("button", { name: "wake body", exact: true })).toBeVisible();
  expect((await identity()).active_play_id).toBeUndefined();
});

test("a failed started-state save cancels the real Play before dispatching effects", async ({ page }) => {
  test.setTimeout(20_000 + BROWSER_COLD_PREPARATION_MS);
  await observeRealAudio(page);
  await page.addInitScript(() => {
    const put = IDBObjectStore.prototype.put;
    globalThis.__failedBodyWrites = 0;
    IDBObjectStore.prototype.put = function(record, ...args) {
      if (record.key === "body-session" && typeof record.value === "string") {
        const value = JSON.parse(record.value);
        if (value.schema === "conduit.workspace/body@1" && value.evidence.wakes?.some(wake => wake.lifecycle === "Playing")) {
          globalThis.__failedBodyWrites += 1;
          throw new DOMException("Injected Body storage exhaustion", "QuotaExceededError");
        }
      }
      return put.call(this, record, ...args);
    };
  });
  await page.goto(entrance.url);
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Stopped");
  await expect(page.locator("#surface-guidance")).toContainText("Your body could not be saved");
  await expect(page.getByRole("button", { name: "wake body", exact: true })).toBeDisabled();
  await expect(page.locator("#plot-input")).toHaveAttribute("aria-disabled", "true");
  const result = await page.evaluate(() => ({ state: globalThis.__conduitWorkspace.state(), writes: globalThis.__failedBodyWrites }));
  expect(result.writes).toBe(1);
  expect(result.state.terminal.disposition).toBe("cancelled");
  expect(result.state.refusal.code).toBe("QuotaExceededError");
  expect(result.state.terminal.active_play_id).toBe(result.state.play.active_play_id);
  expect(result.state.terminal.manifestation_completions).toBe(0);
  expect(await page.evaluate(() => globalThis.__cueAudio.starts.length)).toBe(0);
  await expect(page.locator("[data-plot-output] output")).toHaveCount(0);
});

test("a second window cannot recover a body while its first host is alive", async ({ page, context }) => {
  await page.goto(entrance.url);
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  const other = await context.newPage();
  await other.goto(entrance.url);
  await expect(other.locator("[data-workspace-notice]")).toContainText("This body is open in another window");
  await expect(other.locator("[data-workspace-surface]")).toBeHidden();
  await enterMemoryText(page, "a");
  await other.close();
});

test("Birth and the listening surface fit a narrow window", async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(entrance.url);
  await expect(page.getByRole("heading", { name: "A body of your own" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  await enterMemoryText(page, "h");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await page.screenshot({ path: testInfo.outputPath("workspace-narrow.png"), fullPage: true });
});

test("an intentionally empty Body remains lulled without inventing a play", async ({ page }) => {
  await page.goto(entrance.url);
  await page.getByRole("checkbox", { name: "Memory Lantern", exact: true }).uncheck();
  await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
  await page.getByRole("checkbox", { name: "Tutorial", exact: true }).uncheck();
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  await expect(page.getByRole("heading", { name: "No Plots installed", exact: true })).toBeVisible();
  await expect(page.locator("#plot-input")).toBeHidden();
  await expect(page.getByRole("button", { name: "wake body", exact: true })).toBeHidden();
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  const original = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(original.body_id).toBeTruthy();
  expect(original.host_id).toBeTruthy();
  expect(original.boot_id).toBeTruthy();
  expect(original.active_play_id).toBeUndefined();
  await page.reload();
  await waitForWorkspacePreparation(page, { expectedState: "Lulled" });
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  const returned = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(returned.body_id).toBe(original.body_id);
  expect(returned.host_id).toBe(original.host_id);
  expect(returned.boot_id).toBeTruthy();
  expect(returned.boot_id).not.toBe(original.boot_id);
  expect(returned.active_play_id).toBeUndefined();
});

test("contextual tutorial follows the real Body instead of retaining lesson progress", async ({ page }) => {
  // Reload prepares retained state before the ordinary semantic checks resume.
  test.setTimeout(20_000 + BROWSER_COLD_PREPARATION_MS);
  await page.goto(entrance.url);
  const tutorial = page.locator('[data-body-tutorial]');
  await expect(tutorial).toBeHidden();
  await page.getByRole('button', { name: 'Birth Body', exact: true }).click();
  await expect(tutorial).toContainText('Wake this body');
  await expect(tutorial).toContainText('Lifecycle evidence');
  await expect(tutorial).toContainText('Wake through an admitted plan and Play; Establish an exact current plan; Start ordinary plot work; Repair a real failed Wake; Admit another host.');
  await expect(tutorial.getByRole('button', { name: 'Wake the retained body' })).toBeVisible();
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(tutorial).toContainText('Explore this Body');
  await expect(tutorial).toContainText('Additional lifecycle evidence remains: Repair a real failed Wake; Admit another host.');
  await page.getByRole('button', { name: 'lull body', exact: true }).click();
  await expect(tutorial).toContainText('Retained rest is not completion');
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await expect(tutorial).toContainText('Retained rest is not completion', { timeout: BROWSER_COLD_PREPARATION_MS });
});

test("explicit Finish retires work, records provenance, and restores as read-only Fulfilled history", async ({ page }) => {
  // Reload prepares retained state before the ordinary semantic checks resume.
  test.setTimeout(20_000 + BROWSER_COLD_PREPARATION_MS);
  await page.goto(entrance.url);
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "Finish body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Fulfilled");
  await expect(page.locator("#surface-guidance")).toContainText("biography remains available");
  await expect(page.getByRole("button", { name: "wake body", exact: true })).toBeHidden();
  await expect(page.getByRole("button", { name: "Finish body", exact: true })).toBeHidden();
  const terminal = await page.evaluate(() => {
    const snapshot = globalThis.__conduitWorkspace.evidence();
    return { current: globalThis.__conduitWorkspace.current(), record: snapshot.evidence.records.at(-1) };
  });
  expect(terminal.current.state).toBe("FULFILLED");
  expect(terminal.record.kind.Fulfilled.attribution).toContain("operator/browser/");
  expect(terminal.record.kind.Fulfilled.settled_obligations[0].obligation_id).toBe("obligation/workspace-runtime-empty");

  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await expect(page.locator("[data-play-state]")).toHaveText("Fulfilled", { timeout: BROWSER_COLD_PREPARATION_MS });
  await expect(page.getByRole("button", { name: "+ Plots", exact: true })).toHaveCount(0);
  await page.locator('[data-inspect="lifecycle"]').click();
  await expect(page.getByText("Exact lifecycle evidence", { exact: true })).toBeVisible();
  expect((await page.evaluate(() => globalThis.__conduitWorkspace.current())).state).toBe("FULFILLED");
});

async function liveEvidence(page) {
  await page.locator('[data-inspect="lifecycle"]').click();
  const result = JSON.parse(await page.locator('[data-inspection-content] pre').textContent());
  await page.locator('[data-close-inspection]').click();
  return result.active_observation;
}

async function expectNoAudioHostCompletions(page) {
  const observation = await liveEvidence(page);
  const plan = await page.evaluate(() => globalThis.__conduitWorkspace.evidence().realization.plan);
  const audioPlacements = plan.plots.flatMap(plot => plot.plan.fragments.flatMap(fragment =>
    fragment.placements.filter(placement => placement.kind_id === 'sound/startup-chime')
      .map(placement => placement.placement_id)));
  expect(audioPlacements).toHaveLength(1);
  const audioNodes = new Set(observation.placements
    .filter(placement => audioPlacements.includes(placement.placement_id)).map(placement => placement.node));
  expect(audioNodes.size).toBe(1);
  expect(observation.host_completions.records.filter(record => audioNodes.has(record.node))).toEqual([]);
}

test("a sound-only Body renders the original cue through real browser audio and settles idle", async ({ page }, testInfo) => {
  await observeRealAudio(page);
  await page.goto(entrance.url);
  await page.getByLabel('Friendly Body name', { exact: true }).fill('Chime');
  await page.getByRole('checkbox', { name: 'Memory Lantern', exact: true }).uncheck();
  await page.getByRole('checkbox', { name: 'Tutorial', exact: true }).uncheck();
  await expect(page.getByRole('checkbox', { name: 'Startup Chime', exact: true })).toBeChecked();
  await page.screenshot({ path: testInfo.outputPath('chime-birth.png'), fullPage: true });
  await page.getByRole('button', { name: 'Birth Body', exact: true }).click();
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Idle');
  const audio = await page.evaluate(() => globalThis.__cueAudio);
  expect(audio.starts).toEqual([{ frames: 57600, sampleRate: 48000, channels: 1, state: 'running' }]);
  expect(audio.ended).toBe(1);
  await expect(page.locator('#plot-input')).toBeHidden();
  await expect(page.locator('[data-plot-output] output')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'wake body', exact: true })).toBeHidden();
  const evidence = await liveEvidence(page);
  expect(evidence.host_completions.records.map(record => record.disposition)).toEqual(['completed']);
  await page.screenshot({ path: testInfo.outputPath('chime-idle.png'), fullPage: true });
  await page.getByRole('button', { name: 'lull body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Lulled');
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Idle');
  expect(await page.evaluate(() => globalThis.__cueAudio.starts.length)).toBe(2);
});

test("first-wake audio stays silent after reload of the same body with a fresh Boot", async ({ page }) => {
  test.setTimeout(20_000 + BROWSER_COLD_PREPARATION_MS);
  await observeRealAudio(page);
  await page.goto(entrance.url);
  await page.getByRole('checkbox', { name: 'Memory Lantern', exact: true }).uncheck();
  await page.getByRole('checkbox', { name: 'Startup Chime', exact: true }).uncheck();
  await page.getByRole('checkbox', { name: 'Tutorial', exact: true }).uncheck();
  await page.getByRole('checkbox', { name: 'First wake Chime', exact: true }).check();
  await page.getByRole('button', { name: 'Birth Body', exact: true }).click();
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Idle');
  expect(await page.evaluate(() => globalThis.__cueAudio.starts.length)).toBe(1);
  const first = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await waitForWorkspacePreparation(page, { expectedState: 'Idle' });
  await expect(page.locator('[data-play-state]')).toHaveText('Idle');
  const returned = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(returned.body_id).toBe(first.body_id);
  expect(returned.boot_id).not.toBe(first.boot_id);
  expect(returned.active_play_id).not.toBe(first.active_play_id);
  expect(await page.evaluate(() => globalThis.__cueAudio.starts.length)).toBe(0);
  expect((await liveEvidence(page)).host_completions.records).toEqual([]);
});

test("removing the default cue survives reload and a later first-wake installation stays silent", async ({ page }) => {
  // This journey completes several wake/lull cycles, real audio and a persisted reload.
  test.setTimeout(60_000 + BROWSER_COLD_PREPARATION_MS);
  await observeRealAudio(page);
  await page.goto(entrance.url);
  await page.getByRole('checkbox', { name: 'Tutorial', exact: true }).uncheck();
  await page.getByRole('button', { name: 'Birth Body', exact: true }).click();
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  await expect.poll(() => page.evaluate(() => globalThis.__cueAudio.ended)).toBe(1);
  const original = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  const card = title => page.locator('[data-application-key^="library-plot-"]').filter({ hasText: title });
  await page.getByRole('button', { name: '+ Plots', exact: true }).click();
  await card('Startup Chime').getByRole('button', { name: 'Remove', exact: true }).click();
  await expect(card('Startup Chime')).toContainText('Not in your body');
  await card('First wake Chime').getByRole('button', { name: 'Use', exact: true }).click();
  await expect(page.locator('#surface-title')).toHaveText('First wake Chime');
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  expect(await page.evaluate(() => globalThis.__cueAudio.starts.length)).toBe(1);
  await expectNoAudioHostCompletions(page);

  await page.getByRole('button', { name: 'lull body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Lulled');
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  expect(await page.evaluate(() => globalThis.__cueAudio.starts.length)).toBe(1);
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await waitForWorkspacePreparation(page);
  const restored = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(restored.body_id).toBe(original.body_id);
  expect(restored.boot_id).not.toBe(original.boot_id);
  expect(await page.evaluate(() => globalThis.__cueAudio.starts.length)).toBe(0);
  await expectNoAudioHostCompletions(page);
  await page.getByRole('button', { name: '+ Plots', exact: true }).click();
  await expect(card('Startup Chime')).toContainText('Not in your body');
  await expect(card('First wake Chime')).toContainText('In your body');
  await page.getByRole('button', { name: 'back to the surface', exact: true }).click();
  await page.getByRole('navigation', { name: 'Your plots' }).getByRole('button', { name: 'Memory Lantern', exact: true }).click();
  await enterMemoryText(page, "a");
});

test("unavailable audio is omitted by default and an explicitly installed cue cannot stop other Plots", async ({ page }, testInfo) => {
  await page.addInitScript(() => { window.AudioContext = undefined; });
  await page.goto(entrance.url);
  await expect(page.getByRole('checkbox', { name: 'Startup Chime', exact: true })).not.toBeChecked();
  await page.getByRole('checkbox', { name: 'Startup Chime', exact: true }).check();
  await page.getByRole('button', { name: 'Birth Body', exact: true }).click();
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  await enterMemoryText(page, "a");
  const evidence = await liveEvidence(page);
  expect(evidence.host_completions.records.some(record => record.disposition === 'failed' && record.failure_code === 'host_call_failed' && record.failure_detail === 1)).toBe(true);
  await page.screenshot({ path: testInfo.outputPath('chime-unavailable-body-listening.png'), fullPage: true });
});

test("a suspended real audio context reports denial while the body keeps listening", async ({ page }) => {
  await page.addInitScript(() => {
    const AudioContext = window.AudioContext;
    window.AudioContext = class extends AudioContext {
      constructor(...args) { super(...args); this.suspend(); }
    };
  });
  await page.goto(entrance.url);
  await page.getByRole('button', { name: 'Birth Body', exact: true }).click();
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  await enterMemoryText(page, "b");
  const evidence = await liveEvidence(page);
  expect(evidence.host_completions.records.some(record => record.disposition === 'denied' && record.failure_code === 'host_call_denied' && record.failure_detail === 2)).toBe(true);
});

test("Workspace Birth binds naming, search, exact selection, review, and receipt", async ({ page }) => {
  test.setTimeout(test.info().timeout + BROWSER_COLD_PREPARATION_MS);
  await page.goto(entrance.url);
  const birth = page.locator('.body-birth-runner');
  await expect(birth.getByRole('heading', { name: 'A body of your own', exact: true })).toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });

  const name = birth.getByLabel('Friendly Body name', { exact: true });
  const tradition = birth.getByLabel('Naming tradition', { exact: true });
  await expect(tradition.locator('option')).toHaveCount(24);
  await tradition.selectOption('roman');
  await expect(tradition.locator('option:checked')).toContainText('Roman');
  await name.fill('Juniper Signalhouse');
  await expect(name).toHaveValue('Juniper Signalhouse');

  const memory = birth.getByRole('checkbox', { name: 'Memory Lantern', exact: true });
  const desk = birth.getByRole('checkbox', { name: 'Desk Telegraph', exact: true });
  await memory.check();
  await birth.getByRole('checkbox', { name: 'Startup Chime', exact: true }).uncheck();
  await birth.getByRole('checkbox', { name: 'Tutorial', exact: true }).uncheck();
  const selected = birth.locator('[data-application-key="selected-plots"]');
  const initialCount = Number((await selected.textContent()).match(/\d+/u)?.[0]);
  expect(initialCount).toBeGreaterThan(0);

  const search = birth.getByLabel('Search Plots', { exact: true });
  await search.fill('no-such-plot');
  await expect(birth.locator('[data-application-key="initial-plots"]')).toHaveText(
    'No Plots match your search. — Your selected plots are still included.',
  );
  await expect(selected).toHaveText(`Selected: ${initialCount}`);
  await search.fill('');
  await expect(memory).toBeChecked();
  await desk.check();
  await expect(selected).toHaveText(`Selected: ${initialCount + 1}`);
  await desk.uncheck();
  await expect(selected).toHaveText(`Selected: ${initialCount}`);
  await desk.check();

  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  const restored = page.locator('.body-birth-runner');
  await expect(restored.getByRole('checkbox', { name: 'Memory Lantern', exact: true })).toBeChecked();
  await expect(restored.getByRole('checkbox', { name: 'Desk Telegraph', exact: true })).toBeChecked();

  await restored.getByText('Details and source', { exact: true }).click();
  const source = restored.getByLabel('Selected Conduit Plot source', { exact: true });
  const bundled = await inventory(page);
  const expectedSource = selectedSource(bundled, ['memory_lantern', 'desk_telegraph']);
  await expect(source).toHaveValue(expectedSource);
  await restored.getByRole('button', { name: 'Review workload', exact: true }).click();
  await expect(restored.locator('[data-application-key="review-basis"]')).toContainText(
    'current host OFFER(s); no permission or resource acquired; no Body Plan or Play created',
  );
  await expect(restored.locator('[data-application-key="birth-status"]')).toHaveText('Workload reviewed for 2 plots.');

  await restored.getByRole('button', { name: 'Birth Body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Lulled');
  const receipt = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(receipt.state).toBe('LULLED');
  expect(receipt.workload_revision).toBe(0);
  expect(receipt.active_play_id).toBeUndefined();
  expect(receipt.initial_plots).toHaveLength(2);
  expect(receipt.initial_plots).toEqual([
    { source_document_id: expect.any(String), checked_plot_id: expect.any(String) },
    { source_document_id: expect.any(String), checked_plot_id: expect.any(String) },
  ]);
  expect(new Set(receipt.initial_plots.map(({ source_document_id }) => source_document_id)).size).toBe(2);
  expect(new Set(receipt.initial_plots.map(({ checked_plot_id }) => checked_plot_id)).size).toBe(2);
});

test('Workspace Birth serves the canonical reviewed inventory source without edits', async ({ page }) => {
  await page.goto(entrance.url);
  const bundled = await inventory(page);
  for (const { slug } of bundled.plots) {
    const canonical = readFileSync(new URL(`../../plots/${slug}/main.conduit`, import.meta.url), 'utf8');
    expect(bundled.plots.find(plot => plot.slug === slug)?.source).toBe(canonical);
  }

  const birth = page.locator('.body-birth-runner');
  await birth.getByRole('checkbox', { name: 'Startup Chime', exact: true }).uncheck();
  await birth.getByRole('checkbox', { name: 'Tutorial', exact: true }).uncheck();
  await birth.getByRole('checkbox', { name: 'Desk Telegraph', exact: true }).check();
  await birth.getByText('Details and source', { exact: true }).click();
  const source = birth.getByLabel('Selected Conduit Plot source', { exact: true });
  await expect(source).toHaveValue(selectedSource(bundled, ['memory_lantern', 'desk_telegraph']));
  await expect(source).not.toHaveValue(/conduit\.creche\/reviewed-plot-bundle/u);
});

test('Workspace Birth controls remain bounded and usable at a narrow width', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(entrance.url);
  const birth = page.locator('.body-birth-runner');
  await expect(birth.getByRole('heading', { name: 'A body of your own', exact: true })).toBeVisible();
  const [plots, name, sourceDetails, editor] = await Promise.all([
    birth.locator('[data-application-slot="birth-fields"] [data-application-key="initial-plots"]').boundingBox(),
    birth.getByLabel('Friendly Body name', { exact: true }).boundingBox(),
    birth.locator('.birth-face .birth-details').boundingBox(),
    birth.locator('.birth-face').boundingBox(),
  ]);
  for (const box of [plots, name, sourceDetails, editor]) expect(box).not.toBeNull();
  expect(name.y + name.height).toBeLessThanOrEqual(plots.y);
  expect(plots.y + plots.height).toBeLessThanOrEqual(sourceDetails.y);
  for (const box of [plots, name, sourceDetails]) {
    expect(box.x).toBeGreaterThanOrEqual(editor.x);
    expect(box.x + box.width).toBeLessThanOrEqual(editor.x + editor.width);
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  await birth.getByText('Details and source', { exact: true }).click();
  await expect(birth.getByLabel('Selected Conduit Plot source', { exact: true })).toBeVisible();
});
