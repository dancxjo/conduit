import { serveTestPhotoDeck } from "./workspace-test-photo-deck.mjs";
import { expect, test } from "@playwright/test";
import { BROWSER_COLD_PREPARATION_MS, waitForWorkspacePreparation } from "./browser-preparation.mjs";
import { observeRealAudio } from "./browser-audio-proof.mjs";
import { startStaticProduct } from "./static-product-server.mjs";

test("Crib Wallpaper shows exact photos, rotates, and returns to the same Body", async ({ page }) => {
  test.setTimeout(30_000 + 3 * BROWSER_COLD_PREPARATION_MS);
  const entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
  try {
    await observeRealAudio(page);
    await page.clock.setFixedTime(new Date("2026-11-25T12:00:00Z"));
    await page.goto(entrance.url);
    await serveTestPhotoDeck(page);
    const wallpaper = page.getByRole("checkbox", { name: "Wallpaper", exact: true });
    await expect(wallpaper).toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });
    await expect(page.getByRole("checkbox", { name: "Startup Chime", exact: true })).toBeChecked();
    await page.getByRole("checkbox", { name: "Local Clock and Weather", exact: true }).check();
    await page.getByRole("checkbox", { name: "Patchbay", exact: true }).check();
    await wallpaper.check();
    await page.getByRole("button", { name: "Birth Body", exact: true }).click();
    await page.getByRole("button", { name: "wake body", exact: true }).click();
    await waitForWorkspacePreparation(page);
    const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
    const first = await current();
    await expect.poll(() => page.evaluate(() => globalThis.__cueAudio.ended)).toBe(1);
    await page.getByRole("navigation", { name: "Your plots" })
      .getByRole("button", { name: "Wallpaper", exact: true }).click();
    const output = page.locator('[data-face-kind="face/ambient-wallpaper-observation"]:visible');
    await expect(output.getByRole("img", { name: "Wallpaper photo 1", exact: true })).toBeVisible();
    await expect(output).toContainText("Test photographer");
    await expect(output).not.toContainText("<a href");
    const canvas = output.locator("canvas");
    const readPixel = () => canvas.evaluate(element =>
      Array.from(element.getContext("2d").getImageData(0, 0, 1, 1).data));
    expect(await readPixel()).toEqual([255, 0, 0, 255]);
    const firstIdentity = await canvas.getAttribute("data-identity");
    expect(firstIdentity).toMatch(/^[0-9a-f]{64}$/u);
    await page.clock.setFixedTime(new Date("2026-11-25T12:05:01Z"));
    await expect(output.getByRole("img", { name: "Wallpaper photo 2", exact: true })).toBeVisible();
    await expect(canvas).not.toHaveAttribute("data-identity", firstIdentity);
    expect(await readPixel()).toEqual([0, 128, 0, 255]);
    await page.evaluate(() => globalThis.__conduitWorkspace.settled());
    await page.reload();
    await waitForWorkspacePreparation(page, { surfaceTitle: "Wallpaper" });
    await expect(output.getByRole("img", { name: "Wallpaper photo 1", exact: true })).toBeVisible();
    const returned = await current();
    expect(returned.body_id).toBe(first.body_id);
    expect(returned.host_id).toBe(first.host_id);
    expect(returned.boot_id).not.toBe(first.boot_id);
    const residents = page.getByRole("navigation", { name: "Your plots" });
    await residents.getByRole("button", { name: "Local Clock and Weather", exact: true }).click();
    await expect(page.locator('[data-face-kind="face/ambient-clock-weather"]:visible'))
      .toContainText("America/Los_Angeles");
    const checkedWallpaper = await residents.getByRole("button", { name: "Wallpaper", exact: true })
      .getAttribute("data-checked-plot-id");
    expect(checkedWallpaper).toBeTruthy();
    await residents.getByRole("button", { name: "Patchbay", exact: true }).click();
    const patchbay = page.locator('[data-plot-output] > output:not([hidden]) conduit-owner-face');
    await expect(patchbay).toHaveAttribute("aria-busy", "false");
    // The spatial workbench is the default; explicitly use the accessible linear route.
    const board = page.getByRole("region", { name: "Patchbay workbench" });
    await expect(board).toBeVisible();
    await expect(patchbay).toBeHidden();
    await board.getByRole("button", { name: "Linear view", exact: true }).click();
    await expect(patchbay).toBeVisible();
    const menu = patchbay.locator("details[data-body-menu]");
    await menu.locator(":scope > summary").click();
    const inspect = menu.getByRole("button", { name: "Inspect Wallpaper", exact: true });
    expect(JSON.parse(await inspect.getAttribute("data-owner-focus"))).toEqual([
      returned.body_id, expect.stringMatching(/^patchbay\.plot\.\d+$/u), `plot/${checkedWallpaper}`, "submit",
    ]);
    const face = await patchbay.getAttribute("data-face-id");
    await inspect.click();
    await expect(patchbay).not.toHaveAttribute("data-face-id", face);
    expect((await current()).active_play_id).toBe(returned.active_play_id);
  } finally {
    entrance.child.kill();
  }
});

test("Wallpaper reports provider throttling while the resident clock advances", async ({ page }) => {
  test.setTimeout(30_000 + 2 * BROWSER_COLD_PREPARATION_MS);
  const entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
  try {
    await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route => route.fulfill({
      status: 429,
      headers: { "access-control-allow-origin": "*" },
    }));
    await page.goto(entrance.url);
    const wallpaper = page.getByRole("checkbox", { name: "Wallpaper", exact: true });
    await expect(wallpaper).toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });
    await wallpaper.check();
    await page.getByRole("checkbox", { name: "Local Clock and Weather", exact: true }).check();
    await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
    await page.getByRole("button", { name: "Birth Body", exact: true }).click();
    await page.getByRole("button", { name: "wake body", exact: true }).click();
    await waitForWorkspacePreparation(page);
    const residents = page.getByRole("navigation", { name: "Your plots" });
    await residents.getByRole("button", { name: "Wallpaper", exact: true }).click();
    await expect(page.locator('[data-face-kind="face/ambient-wallpaper-observation"]:visible'))
      .toHaveText("Wallpaper unavailable: The photograph provider rate-limited acquisition");
    await residents.getByRole("button", { name: "Local Clock and Weather", exact: true }).click();
    const clock = page.locator('[data-face-kind="face/ambient-clock-weather"]:visible');
    await expect(clock).toContainText("America/Los_Angeles");
    const sequence = await clock.getAttribute("data-observation-sequence");
    expect(sequence).toMatch(/^\d+$/u);
    await expect(clock).not.toHaveAttribute("data-observation-sequence", sequence);
  } finally {
    entrance.child.kill();
  }
});

test("Ambient Home uses one planned Face and restores the same Body after browser reentry", async ({ page }) => {
  test.setTimeout(45_000 + 2 * BROWSER_COLD_PREPARATION_MS);
  const entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  try {
    await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route => route.fulfill({
      status: 429,
      headers: { "access-control-allow-origin": "*" },
    }));
    await page.goto(entrance.url);
    await page.getByRole("button", { name: "Use the Ambient Home profile", exact: true }).click();
    await expect(page.getByRole("button", { name: "Use the standard browser profile", exact: true }))
      .toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });
    await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
    await page.getByRole("button", { name: "Birth Body", exact: true }).click();
    const born = await current();
    await page.getByRole("button", { name: "+ Plots", exact: true }).click();
    await page.getByRole("textbox", { name: "Find a plot", exact: true }).fill("Ambient Home");
    const card = page.locator('[data-application-key^="library-plot-"]').filter({ hasText: /^Ambient Home/u });
    await card.getByRole("button", { name: "Use", exact: true }).click();
    await waitForWorkspacePreparation(page);

    const home = page.locator('[data-face-kind="face/resident-ambient-home"]:visible');
    const clock = home.locator("[data-ambient-home-clock]");
    const wallpaper = home.locator("[data-ambient-home-wallpaper]");
    await expect(home).toHaveCount(1);
    await expect(home).toHaveAttribute("data-show-id", /.+/u);
    const firstPlay = (await current()).active_play_id;
    await expect(home).toHaveAttribute("data-active-play-id", firstPlay);
    await expect(wallpaper).toHaveText("Wallpaper unavailable: The photograph provider rate-limited acquisition");
    await expect(clock).toContainText("America/Los_Angeles");
    const placement = await home.getAttribute("data-placement-id");
    expect(placement).toBeTruthy();
    const sequence = await home.getAttribute("data-observation-sequence");
    expect(sequence).toMatch(/^\d+$/u);
    await expect(home).not.toHaveAttribute("data-observation-sequence", sequence);
    await expect(home).toHaveAttribute("data-placement-id", placement);

    await page.evaluate(() => globalThis.__conduitWorkspace.settled());
    await page.reload();
    await expect(page.getByRole("navigation", { name: "Your plots" })
      .getByRole("button", { name: "Ambient Home", exact: true })).toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });
    expect((await current()).body_id).toBe(born.body_id);
    expect((await current()).here_part_id).toBe(born.here_part_id);
    await waitForWorkspacePreparation(page);
    expect((await current()).active_play_id).not.toBe(firstPlay);
    await page.getByRole("navigation", { name: "Your plots" })
      .getByRole("button", { name: "Ambient Home", exact: true }).click();
    await expect(clock).toContainText("America/Los_Angeles");
    await expect(home).toHaveAttribute("data-active-play-id", (await current()).active_play_id);
  } finally {
    entrance.child.kill();
  }
});

test("Ambient Home paints admitted pixels and keeps the photo credit with the clock", async ({ page }) => {
  test.setTimeout(30_000 + 2 * BROWSER_COLD_PREPARATION_MS);
  await page.setViewportSize({ width: 390, height: 480 });
  const entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
  try {
    const provider = "https://assets.science.nasa.gov/dynamicimage/assets/science/";
    const cors = { "access-control-allow-origin": "*" };
    const photos = await page.evaluate(() => ["blue", "red", "green", "black"].map(color => {
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = 2;
      const context = canvas.getContext("2d");
      context.fillStyle = color;
      context.fillRect(0, 0, 2, 2);
      return canvas.toDataURL("image/png").split(",")[1];
    }));
    await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route => route.fulfill({
      headers: cors,
      json: photos.map((_, index) => ({ date: `2026-11-${24 - index}`,
        title: `Home photograph ${index + 1}`, media_type: "image",
        hdurl: `${provider}home-fixture-${index}.png`, copyright: "Fixture photographer" })),
    }));
    await page.route(`${provider}**`, route => {
      const index = Number(new URL(route.request().url()).pathname.match(/home-fixture-(\d)\.png$/u)?.[1]);
      return route.fulfill({
        headers: cors, contentType: "image/png", body: Buffer.from(photos[index], "base64"),
      });
    });
    await page.clock.setFixedTime(new Date("2026-11-25T12:00:00Z"));
    await page.goto(entrance.url);
    await page.getByRole("button", { name: "Use the Ambient Home profile", exact: true }).click();
    await expect(page.getByRole("button", { name: "Use the standard browser profile", exact: true }))
      .toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });
    await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
    await page.getByRole("checkbox", { name: "Ambient Home", exact: true }).check();
    await page.getByRole("button", { name: "Birth Body", exact: true }).click();
    await page.getByRole("button", { name: "wake body", exact: true }).click();
    await waitForWorkspacePreparation(page);
    await page.getByRole("navigation", { name: "Your plots" })
      .getByRole("button", { name: "Ambient Home", exact: true }).click();

    const home = page.locator('[data-face-kind="face/resident-ambient-home"]:visible');
    const image = home.getByRole("img", { name: "Home photograph 1", exact: true });
    await expect(image).toBeVisible();
    await expect(home).toHaveAttribute("data-show-id", /.+/u);
    expect(await image.evaluate(canvas =>
      Array.from(canvas.getContext("2d").getImageData(0, 0, 1, 1).data))).toEqual([0, 0, 255, 255]);
    const play = await home.getAttribute("data-active-play-id");
    const openRoom = page.getByRole("button", { name: "Open room display", exact: true });
    const managementShow = await home.getAttribute("data-show-id");
    await expect(home).toHaveAttribute("data-home-context", "workspace");
    await openRoom.click();
    const room = page.getByRole("dialog", { name: "Room display" });
    await expect(room.locator('[data-face-kind="face/resident-ambient-home"]')).toHaveAttribute("data-active-play-id", play);
    await expect(home).toHaveAttribute("data-home-context", "room");
    await expect(home).not.toHaveAttribute("data-show-id", managementShow);
    const overview = await home.getAttribute("data-show-id");
    await expect(room.getByRole("group", { name: "Ambient Home", exact: true })).toBeVisible();
    await expect(home).toHaveAttribute("aria-live", "off");
    await expect(home.locator("figcaption")).toContainText("Fixture photographer");
    await expect(home.locator("figcaption details")).toBeHidden();
    await expect(home.locator("[data-ambient-home-clock] time")).toBeVisible();
    await expect(image).toBeInViewport();
    await expect(home.locator("[data-ambient-home-clock] time")).toBeInViewport();
    await expect(home.locator("[data-ambient-home-clock] time")).toContainText(/Local time \d{2}:\d{2}/u);
    await home.getByRole("button", { name: "Inspect Home", exact: true }).click();
    await expect(home).toHaveAttribute("data-home-context", "inspection");
    await expect(home).not.toHaveAttribute("data-show-id", overview);
    await expect(home.locator("figcaption details")).toBeVisible();
    await expect(home.locator("figcaption")).toContainText("Fixture photographer");
    await expect(home.locator("figcaption")).toContainText("License not supplied by provider");
    const inspection = await home.getAttribute("data-show-id");
    const returnToHome = home.getByRole("button", { name: "Return to Home", exact: true });
    const returnToWorkspace = room.getByRole("button", { name: "Return to Workspace", exact: true });
    await expect(returnToHome).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(returnToWorkspace).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(returnToHome).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(home).toHaveAttribute("data-home-context", "room");
    await expect(home).not.toHaveAttribute("data-show-id", inspection);
    await expect(home).toHaveAttribute("data-active-play-id", play);
    await expect(home.getByRole("button", { name: "Inspect Home", exact: true })).toBeFocused();
    await expect(room).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(room).toBeHidden();
    await expect(openRoom).toBeFocused();
    await expect(home).toHaveAttribute("data-home-context", "workspace");
    await expect(home).toHaveAttribute("data-active-play-id", play);
    await expect(home.locator("figcaption details")).toBeHidden();
    await expect(home.locator("[data-ambient-home-clock]")).toContainText("America/Los_Angeles");
  } finally {
    entrance.child.kill();
  }
});

test("a co-resident Home and Patchbay transfer the graphical Mask through an explicit Wake", async ({ page }) => {
  test.setTimeout(55_000 + 2 * BROWSER_COLD_PREPARATION_MS);
  const entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  try {
    await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route => route.fulfill({
      status: 429,
      headers: { "access-control-allow-origin": "*" },
    }));
    await page.goto(entrance.url);
    await page.getByRole("button", { name: "Use the Ambient Home profile", exact: true }).click();
    await expect(page.getByRole("button", { name: "Use the standard browser profile", exact: true }))
      .toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });
    await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
    for (const title of ["Ambient Home", "Patchbay"]) {
      await page.getByRole("checkbox", { name: title, exact: true }).check();
    }
    await page.getByRole("button", { name: "Birth Body", exact: true }).click();
    const resident = title => page.getByRole("navigation", { name: "Your plots" })
      .getByRole("button", { name: title, exact: true });
    const wake = async () => {
      await page.getByRole("button", { name: "wake body", exact: true }).click();
      await waitForWorkspacePreparation(page);
      return current();
    };
    const lull = async () => {
      await page.getByRole("button", { name: "lull body", exact: true }).click();
      await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
    };
    await resident("Patchbay").click();
    const first = await wake();
    const patchbay = page.locator("[data-plot-output] > output:not([hidden]) conduit-owner-face");
    await expect(patchbay).toHaveAttribute("aria-busy", "false");

    await resident("Ambient Home").click();
    await expect(page.getByText("Room Display is unavailable in this Play.", { exact: false })).toBeVisible();
    expect((await current()).active_play_id).toBe(first.active_play_id);
    await lull();
    const homePlay = await wake();
    const home = page.locator('[data-face-kind="face/resident-ambient-home"]:visible');
    await expect(home).toHaveAttribute("data-show-id", /.+/u);
    const homeShow = await home.getAttribute("data-show-id");
    expect(homePlay.body_id).toBe(first.body_id);
    expect(homePlay.here_part_id).toBe(first.here_part_id);
    expect(homePlay.active_play_id).not.toBe(first.active_play_id);

    await resident("Patchbay").click();
    await expect(page.getByText("The interactive Patchbay is unavailable in this Play.", { exact: false })).toBeVisible();
    await lull();
    const returned = await wake();
    await expect(patchbay).toHaveAttribute("aria-busy", "false");
    await expect(page.locator(`[data-show-id="${homeShow}"]`)).toHaveCount(0);
    expect(returned.body_id).toBe(first.body_id);
    expect(returned.here_part_id).toBe(first.here_part_id);
    expect(returned.active_play_id).not.toBe(homePlay.active_play_id);
  } finally {
    entrance.child.kill();
  }
});
