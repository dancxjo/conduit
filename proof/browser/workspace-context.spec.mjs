import { expect, test } from "@playwright/test";
import { BROWSER_COLD_PREPARATION_MS, waitForWorkspacePreparation } from "./browser-preparation.mjs";
import { startStaticProduct } from "./static-product-server.mjs";
import { enterMemoryText, memoryEditor } from "./workspace-editor.mjs";
import { serveTestPhotoDeck } from "./workspace-test-photo-deck.mjs";

// The pinned full Chromium owns actual window activation. Its separate
// headless shell keeps both documents focused across bringToFront().
test.use({ channel: "chromium" });

let entrance;
test.beforeEach(async () => {
  entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
});
test.afterEach(() => entrance?.child.kill());

const current = page => page.evaluate(() => globalThis.__conduitWorkspace.current());
const resident = (page, name) => page.getByRole("navigation", { name: "Your plots" })
  .getByRole("button", { name, exact: true });

async function wakeAmbientBody(page, { wallpaper = false } = {}) {
  await page.goto(entrance.url);
  await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
  await page.getByRole("checkbox", { name: "Local Clock and Weather", exact: true }).check();
  if (wallpaper) {
    await serveTestPhotoDeck(page);
    await page.getByRole("checkbox", { name: "Wallpaper", exact: true }).check();
  }
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
}

test("real window focus transfer fences pending edits while the admitted clock advances", async ({ page, context }) => {
  test.setTimeout(30_000 + BROWSER_COLD_PREPARATION_MS);
  const peer = await context.newPage();
  await peer.goto("data:text/html,<title>Adjacent window</title><button>Work here</button>");
  await page.bringToFront();
  await wakeAmbientBody(page);
  for (const window of [page, peer]) {
    const cdp = await context.newCDPSession(window);
    await cdp.send("Emulation.setFocusEmulationEnabled", { enabled: false });
  }
  await resident(page, "Memory Lantern").click();
  await enterMemoryText(page, "before");
  const editor = memoryEditor(page);
  await expect(editor).toBeEditable();
  const identity = await current(page);
  const clock = page.locator('[data-face-kind="face/ambient-clock-weather"]');
  await expect(clock).toHaveAttribute("data-observation-sequence", /^\d+$/u);
  await peer.bringToFront();
  await expect.poll(() => page.evaluate(() => [document.hasFocus(), document.visibilityState])).toEqual([false, "visible"]);
  await expect(editor).not.toBeEditable();
  await expect(editor).toHaveAttribute("data-edit-disposition", "focus-suspended");
  const whileBlurred = await clock.getAttribute("data-observation-sequence");
  await expect(clock).not.toHaveAttribute("data-observation-sequence", whileBlurred);
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  await page.bringToFront();
  await expect(editor).toHaveAttribute("data-edit-disposition", "authoritative");
  await expect(editor).toHaveValue("before");
  await enterMemoryText(page, "after");
  expect((await current(page)).active_play_id).toBe(identity.active_play_id);
  await page.getByRole("button", { name: "lull body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  await peer.bringToFront();
  await page.bringToFront();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  expect((await current(page)).active_play_id).toBeFalsy();
});

test("a narrow Workspace opens, inspects and leaves the same live room display by keyboard", async ({ page }, testInfo) => {
  test.setTimeout(30_000 + BROWSER_COLD_PREPARATION_MS);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.clock.setFixedTime(new Date("2026-11-25T12:00:00Z"));
  await wakeAmbientBody(page, { wallpaper: true });
  await resident(page, "Wallpaper").click();
  const identity = await current(page);
  const wallpaper = page.locator('[data-face-kind="face/ambient-wallpaper-observation"]');
  const photo = wallpaper.getByRole("img", { name: "Wallpaper photo 1", exact: true });
  await expect(photo).toBeVisible();
  const imageId = await photo.getAttribute("data-identity");
  expect(imageId).toMatch(/^[0-9a-f]{64}$/u);
  const placement = await wallpaper.getAttribute("data-placement-id");
  const open = page.getByRole("button", { name: "Open room display" });
  await expect(open).toBeFocused();
  await open.press("Enter");
  const room = page.getByRole("dialog", { name: "Room display" });
  await expect(room.getByRole("button", { name: "Return to Workspace" })).toBeFocused();
  await expect(room.getByRole("img", { name: "Wallpaper photo 1" })).toHaveAttribute("data-identity", imageId);
  await expect(room.locator('[data-face-kind="face/ambient-wallpaper-observation"]')).toHaveAttribute("data-placement-id", placement);
  await expect(room).toContainText("Test photographer");
  await page.screenshot({ path: testInfo.outputPath("room-display-narrow.png") });
  const details = room.getByText("Photo details", { exact: true });
  const license = room.getByText(/License not supplied by provider/i);
  await expect(license).toBeHidden();
  await page.keyboard.press("Tab");
  await expect(details).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(license).toBeVisible();
  const clock = room.locator('[data-face-kind="face/ambient-clock-weather"]');
  await expect(clock.locator("time")).toHaveText("04:00:00");
  await expect(license).toContainText("NASA APOD/2026-11-24");
  await expect(license).toContainText("Selected 2026-11-25T12:00:00.000Z");
  await expect(license).toContainText("Next rotation 2026-11-25T12:05:00.000Z");
  await expect(clock).toHaveAttribute("data-observation-sequence", /^\d+$/u);
  const sequence = await clock.getAttribute("data-observation-sequence");
  await expect(clock).not.toHaveAttribute("data-observation-sequence", sequence);
  await page.clock.setFixedTime(new Date("2026-11-25T12:05:01Z"));
  const nextPhoto = room.getByRole("img", { name: "Wallpaper photo 2" });
  await expect(nextPhoto).toBeVisible();
  await expect(nextPhoto).not.toHaveAttribute("data-identity", imageId);
  await expect(license).toBeVisible();
  await expect(details).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(room).toBeHidden();
  await expect(open).toBeFocused();
  await expect(wallpaper.getByRole("img", { name: "Wallpaper photo 2" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
  const returned = await current(page);
  for (const key of ["body_id", "host_id", "boot_id", "active_play_id"]) {
    expect(returned[key]).toBe(identity[key]);
  }
});

test("the room reports a failed photo acquisition and an absent local clock", async ({ page }) => {
  test.setTimeout(30_000 + BROWSER_COLD_PREPARATION_MS);
  await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route => route.fulfill({
    status: 429, headers: { "access-control-allow-origin": "*" },
  }));
  await page.goto(entrance.url);
  await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
  await page.getByRole("checkbox", { name: "Wallpaper", exact: true }).check();
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  await resident(page, "Wallpaper").click();
  await page.getByRole("button", { name: "Open room display" }).click();
  const room = page.getByRole("dialog", { name: "Room display" });
  await expect(room).toContainText("Wallpaper unavailable: The photograph provider rate-limited acquisition");
  await expect(room).toContainText("A single local clock is unavailable for this display.");
  await expect(room.getByRole("img")).toHaveCount(0);
  await room.getByRole("button", { name: "Return to Workspace" }).click();
  await expect(room).toBeHidden();
  await expect(resident(page, "Wallpaper")).toHaveAttribute("aria-pressed", "true");
});

test("an open room reconciles clock withdrawal and replacement without moving the photo", async ({ page }) => {
  await page.goto(new URL("workspace-room.mjs", entrance.url).href);
  await page.setContent(`
    <main>
      <h2 id="surface-title" tabindex="-1">Wallpaper</h2>
      <button data-enter-room>Open room display</button>
      <div data-plot-output>
        <output data-placement-id="photo">Photo</output>
        <output data-placement-id="clock"><time>08:00</time><button aria-label="Clock details"></button></output>
      </div>
      <dialog class="room-display" aria-label="Room display">
        <button data-exit-room>Return to Workspace</button>
        <div data-room-photo></div><div data-room-clock></div>
      </dialog>
    </main>
  `);
  await page.evaluate(async () => {
    const { bindRoomDisplay } = await import(location.href);
    const partition = (placement_id, kind_id) => ({
      plan: { fragments: [{ placements: [{ placement_id, kind_id }] }] },
    });
    const photo = partition("photo", "face/ambient-wallpaper-observation");
    const clock = id => partition(id, "face/ambient-clock-weather");
    const room = bindRoomDisplay(document.querySelector("main"));
    room.update(photo, { plots: [photo, clock("clock")] });
    // Model the existing owner's retirement and publication of exact slots.
    window.changeClock = replacement => {
      document.querySelector('[data-placement-id="clock"]')?.remove();
      const plots = [photo];
      if (replacement) {
        const output = document.createElement("output");
        output.dataset.placementId = "replacement";
        output.textContent = "09:00";
        document.querySelector("[data-plot-output]").append(output);
        plots.push(clock("replacement"));
      }
      room.update(photo, { plots });
    };
    window.withdrawPhoto = () => {
      document.querySelector('[data-placement-id="photo"]').remove();
      room.update(null);
    };
  });
  const dialog = page.getByRole("dialog", { name: "Room display" });
  const clock = dialog.locator("[data-room-clock]");
  await page.getByRole("button", { name: "Open room display" }).click();
  await expect(clock).toHaveText("08:00");
  await clock.getByRole("button", { name: "Clock details" }).focus();
  await page.evaluate(() => window.changeClock(false));
  await expect(dialog.getByRole("button", { name: "Return to Workspace" })).toBeFocused();
  await expect(clock).toHaveText("A single local clock is unavailable for this display.");
  await expect(dialog.locator("[data-room-photo] output")).toHaveAttribute("data-placement-id", "photo");
  await page.evaluate(() => window.changeClock(true));
  await expect(clock).toHaveText("09:00");
  await dialog.getByRole("button", { name: "Return to Workspace" }).click();
  await expect(page.locator('[data-plot-output] [data-placement-id="replacement"]')).toHaveText("09:00");
  await page.getByRole("button", { name: "Open room display" }).click();
  await page.evaluate(() => window.withdrawPhoto());
  await expect(dialog).toBeHidden();
  await expect(page.getByRole("heading", { name: "Wallpaper" })).toBeFocused();
});


test("a short room display shows the photograph and its credit together", async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 320 });
  await page.goto(new URL("workspace-room.mjs", entrance.url).href);
  await page.setContent(`
    <link rel="stylesheet" href="./workspace.css">
    <dialog class="room-display">
      <button>Return to Workspace</button>
      <div data-room-photo>
        <output data-face-kind="face/ambient-wallpaper-observation">
          <figure style="margin:0">
            <canvas width="400" height="300" style="max-width:100%;height:auto"></canvas>
            <figcaption>Photo · Photographer <details><summary>Photo details</summary><p>License</p></details></figcaption>
          </figure>
        </output>
      </div>
      <div data-room-clock>
        <time>09:00</time>
        <details><summary>Clock and weather details</summary>
          <p>2026-12-04 · 09:00 · America/Los_Angeles · Weather stale · Seattle · Clear · -1.25 °C · Example weather service · Observed 2026-12-04 08:00:00.001 UTC · Expires 2026-12-04 08:59:00.002 UTC</p>
        </details>
      </div>
    </dialog>
  `);
  await page.evaluate(() => document.querySelector("dialog").showModal());
  const photo = page.locator("canvas");
  const details = page.getByText("Photo details", { exact: true });
  await expect(photo).toBeInViewport({ ratio: 1 });
  await expect(details).toBeInViewport({ ratio: 1 });
  await details.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByText("License", { exact: true })).toBeVisible();
  await page.keyboard.press("Enter");
  await page.setViewportSize({ width: 320, height: 200 });
  const weather = page.getByText("Clock and weather details", { exact: true });
  await weather.press("Enter");
  await expect(weather.locator("..")).toHaveAttribute("open", "");
  await expect(photo).toBeInViewport();
  await expect(page.getByRole("button", { name: "Return to Workspace" })).toBeInViewport({ ratio: 1 });
});
