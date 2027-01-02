import { BROWSER_COLD_PREPARATION_MS, waitForWorkspacePreparation } from "./browser-preparation.mjs";
import { expect, test } from "@playwright/test";
import { startStaticProduct } from "./static-product-server.mjs";

let entrance;

test.beforeEach(async () => {
  entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
});
test.afterEach(() => entrance?.child.kill());

test("Workspace Birth suggestions expose diverse structures while remaining editable metadata", async ({ page }) => {
  await page.goto(entrance.url);

  const birth = page.locator(".body-birth-runner");
  const name = birth.getByLabel("Friendly Body name");
  const tradition = birth.getByLabel("Naming tradition");
  await expect(birth.locator('[data-application-component="form-field"]')).toHaveCount(4);
  await expect(birth.locator('[data-application-key="initial-plots"]')).toHaveAttribute("data-application-component", "choice-group");
  for (const checkbox of await birth.getByRole("checkbox").all()) {
    if (await checkbox.isChecked()) await checkbox.uncheck();
  }
  await expect(birth.getByRole("checkbox", { name: "Morse Network" })).not.toBeChecked();
  await birth.getByRole("checkbox", { name: "Memory Lantern" }).check();
  await expect(birth.getByRole("checkbox", { name: "Memory Lantern" })).toBeChecked();
  await expect(birth.locator('[data-application-key="selected-plots"]')).toHaveText("Selected: 1");
  await expect(name).toHaveAttribute("aria-describedby", /\S+/);
  await expect(birth.getByLabel("Conduit Plot source")).toHaveAttribute("aria-describedby", /\S+/);
  await birth.getByText("Details and source", { exact: true }).click();
  const source = birth.getByLabel("Conduit Plot source");
  const syntax = birth.locator('[data-application-syntax="conduit"] .syntax-highlight');
  await expect(source).toHaveAttribute("data-syntax-disposition", "accepted");
  await expect(syntax.locator(".syntax-keyword").first()).toHaveText("plot");
  const editorGeometry = await birth.locator(".syntax-editor").evaluate((editor) => {
    const textarea = editor.querySelector("textarea").getBoundingClientRect();
    const backdrop = editor.querySelector(".syntax-highlight").getBoundingClientRect();
    return {
      left: Math.abs(textarea.left - backdrop.left),
      top: Math.abs(textarea.top - backdrop.top),
      width: Math.abs(textarea.width - backdrop.width),
      height: Math.abs(textarea.height - backdrop.height),
    };
  });
  expect(editorGeometry).toEqual({ left: 0, top: 0, width: 0, height: 0 });
  await expect(source).toHaveCSS("padding", await syntax.evaluate((element) => getComputedStyle(element).padding));
  await source.evaluate((element) => element.setSelectionRange(0, 4));
  const selectedStyle = await source.evaluate((element) => {
    const style = getComputedStyle(element, "::selection");
    return { color: style.color, fill: style.webkitTextFillColor };
  });
  expect(selectedStyle.color).not.toBe("rgba(0, 0, 0, 0)");
  expect(selectedStyle.fill).not.toBe("rgba(0, 0, 0, 0)");
  await expect(tradition.locator("option")).toHaveCount(24);

  await tradition.selectOption("chinese");
  await expect(name).toHaveValue(/^[\p{Script=Latin}\p{Mark}]+ [\p{Script=Latin}\p{Mark} ]+$/u);
  await expect(tradition.locator("option:checked")).toContainText("Chinese (romanized, family name first)");

  await tradition.selectOption("mexican");
  const mexicanParts = (await name.inputValue()).split(" ").length;
  expect(mexicanParts).toBeGreaterThanOrEqual(3);
  expect(mexicanParts).toBeLessThanOrEqual(4);

  await tradition.selectOption("icelandic");
  await expect(name).toHaveValue(/(?:son|dóttir|bur)$/);

  await tradition.selectOption("ukrainian");
  await expect(name).toHaveValue(/^[\p{Script=Latin}\p{Mark}'-]+ [\p{Script=Latin}\p{Mark}'-]+$/u);
  await expect(tradition.locator("option:checked")).toContainText("Ukrainian (official romanization)");

  await tradition.selectOption("ancient-hebrew");
  await expect(name).toHaveValue(/ (?:ben|bat) /);

  await tradition.selectOption("amharic");
  await expect(tradition.locator("option:checked")).toContainText("Amharic-style patronymic");
  expect((await name.inputValue()).split(" ").length).toBeGreaterThanOrEqual(2);
  expect((await name.inputValue()).split(" ").length).toBeLessThanOrEqual(3);

  await tradition.selectOption("portuguese");
  await expect(tradition.locator("option:checked")).toContainText("Portuguese multi-surname");
  expect((await name.inputValue()).split(" ").length).toBeGreaterThanOrEqual(3);
  expect((await name.inputValue()).split(" ").length).toBeLessThanOrEqual(4);

  await tradition.selectOption("tamil");
  await expect(tradition.locator("option:checked")).toContainText("Tamil patronymic plots");
  await expect(name).toHaveValue(/^(?:[A-Z]\. |[\p{Script=Latin}\p{Mark}]+ )[\p{Script=Latin}\p{Mark}]+$/u);

  await tradition.selectOption("indonesian");
  await expect(tradition.locator("option:checked")).toContainText("Indonesian complete personal-name plots");
  expect((await name.inputValue()).split(" ").length).toBeGreaterThanOrEqual(1);
  expect((await name.inputValue()).split(" ").length).toBeLessThanOrEqual(2);

  await tradition.selectOption("welsh");
  await expect(tradition.locator("option:checked")).toContainText("Welsh modern and patronymic plots");
  expect((await name.inputValue()).split(" ").length).toBeGreaterThanOrEqual(2);
  expect((await name.inputValue()).split(" ").length).toBeLessThanOrEqual(3);

  await tradition.selectOption("kurmanji");
  await expect(tradition.locator("option:checked")).toContainText("Kurdish Kurmanji (Latin script)");
  await expect(name).toHaveValue(/^[\p{Script=Latin}\p{Mark}]+ [\p{Script=Latin}\p{Mark}]+$/u);

  await tradition.selectOption("targus");
  await expect(tradition.locator("option:checked")).toContainText("The TARGUS family");
  await expect(name).toHaveValue("TARGUS TARGUS");
  await birth.getByRole("button", { name: "Suggest another name" }).click();
  await expect(name).toHaveValue("TARGUS TARGUS");

  const slot = birth.locator('[data-application-slot="birth-fields"]');
  const traditionRevision = Number(await slot.getAttribute("data-application-revision"));
  await tradition.selectOption("kurmanji");
  await expect(tradition).toHaveValue("kurmanji");
  expect(Number(await slot.getAttribute("data-application-revision"))).toBeGreaterThan(traditionRevision);
  const revision = Number(await slot.getAttribute("data-application-revision"));
  await birth.getByRole("button", { name: "Suggest another name" }).click();
  expect(Number(await slot.getAttribute("data-application-revision"))).toBeGreaterThan(revision);

  const birthAction = birth.getByRole("button", { name: "Birth Body", exact: true });
  const review = birth.locator('[data-application-key="birth-review"]');
  await expect(name).toHaveAccessibleName("Friendly Body name");
  await expect(tradition).toHaveAccessibleName("Naming tradition");
  const emptyRevision = Number(await slot.getAttribute("data-application-revision"));
  await name.fill("");
  await expect(name).toHaveValue("");
  expect(Number(await slot.getAttribute("data-application-revision"))).toBeGreaterThan(emptyRevision);
  // BirthDraft::selection refuses an empty name with InvalidName; the
  // Source view formats that exact readiness result and withholds Birth.
  await expect(review).toContainText("Name: (empty).");
  await expect(review).toContainText("Birth: unavailable (InvalidName).");
  await expect(birth.getByRole("button", {
    name: "Birth Body — unavailable: InvalidName", exact: true,
  })).toBeDisabled();

  const unicodeName = "Éléonore 雪";
  const namedRevision = Number(await slot.getAttribute("data-application-revision"));
  await name.fill(unicodeName);
  await expect(name).toHaveValue(unicodeName);
  expect(Number(await slot.getAttribute("data-application-revision"))).toBeGreaterThan(namedRevision);
  await expect(review).toContainText(`Name: ${unicodeName}.`);
  await expect(review).toContainText("Birth: subject to workload review.");
  await expect(birthAction).toBeEnabled();
  await birth.getByRole("button", { name: "Review workload", exact: true }).click();
  await birthAction.click();
  await expect(page.locator("[data-body-name]")).toHaveText(unicodeName);
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  const current = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(current.friendly_name).toBe(unicodeName);
  expect(current.body_id).toMatch(/^[0-9a-f]{64}$/u);
  expect(current.body_id).not.toBe(unicodeName);
});

async function openBirthReview(page) {
  await page.goto(entrance.url);
  const birth = page.locator(".body-birth-runner");
  const plot = name => birth.getByRole("checkbox", { name, exact: true });
  const action = birth.getByRole("button", { name: "Birth Body", exact: true });
  const review = birth.locator('[data-application-key="birth-review"]');
  const feedback = birth.locator('[data-application-slot="birth-feedback"]');
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  const seven = ["Memory Lantern", "Clock", "Startup Chime", "Patchbay",
    "Local Clock and Weather", "Wallpaper", "Ambient Home"];
  const assertRefusal = async (count, missing) => {
    await expect(review).toContainText(`Starting Plots selected: ${count} of`);
    await expect(review).not.toContainText("Birth: available");
    await expect(feedback).toContainText(`unknown capability '${missing}'`);
    await expect(feedback).toContainText("Edit the selected Plots");
    await action.click();
    await expect(feedback).toContainText(`unknown capability '${missing}'`);
    expect(await current()).toBeNull();
  };

  async function selectSeven() {
    // Keep matching defaults. Every actual edit runs a full checked review.
    await plot("Tutorial").uncheck();
    for (const name of seven) await plot(name).check();
    await expect(birth.getByRole("checkbox", { checked: true })).toHaveCount(7);
  }
  return { birth, plot, action, feedback, current, seven, assertRefusal, selectSeven };
}

test("Standard Birth refuses Ambient Home even as the only Plot", async ({ page }) => {
  const { birth, plot, assertRefusal } = await openBirthReview(page);
  await expect(page.getByText("Current profile: standard browser", { exact: true })).toBeVisible();
  for (const checkbox of await birth.getByRole("checkbox").all()) {
    if (await checkbox.isChecked()) await checkbox.uncheck();
  }
  await plot("Ambient Home").check();
  await assertRefusal(1, "face/resident-ambient-home");
});

test("Crèche checks the seven-Plot workset against each Boot before Birth and preserves edits", async ({ page }) => {
  const { plot, seven, assertRefusal, selectSeven } = await openBirthReview(page);
  await expect(page.getByText("Current profile: standard browser", { exact: true })).toBeVisible();
  await selectSeven();
  await assertRefusal(7, "face/resident-ambient-home");
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.getByRole("button", { name: "Use the Ambient Home profile", exact: true }).click();
  await expect(page.getByText("Current profile: Ambient Home", { exact: true })).toBeVisible();
  for (const name of seven) await expect(plot(name)).toBeChecked();
  await assertRefusal(7, "ambient/clock-weather-observation");
});

test("Editing the refused Ambient Home workset permits a five-Plot Birth", async ({ page }) => {
  const { plot, action, feedback, current, assertRefusal, selectSeven } = await openBirthReview(page);
  await page.getByRole("button", { name: "Use the Ambient Home profile", exact: true }).click();
  await expect(page.getByText("Current profile: Ambient Home", { exact: true })).toBeVisible();
  await selectSeven();
  await assertRefusal(7, "ambient/clock-weather-observation");
  await plot("Local Clock and Weather").uncheck();
  await plot("Wallpaper").uncheck();
  await expect(feedback).toContainText("Workload reviewed for 5 plots.");
  await action.click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  expect((await current()).initial_plots).toHaveLength(5);
});

test("Combined ambient profile admits seven reviewed Plots and returns to the same Body and Part", async ({ page }) => {
  test.setTimeout(30_000 + 3 * BROWSER_COLD_PREPARATION_MS);
  // Compare visible values to the live clock, allowing for a tick between
  // observation and inspection. No fixed or synthetic clock in this proof.
  const civil = new Intl.DateTimeFormat("en-US", {
    timeZone: "America/Los_Angeles", hourCycle: "h23",
    year: "numeric", month: "2-digit", day: "2-digit",
    hour: "2-digit", minute: "2-digit", second: "2-digit",
  });
  const assertCurrent = async locator => {
    await expect.poll(async () => {
      const text = await locator.innerText();
      const now = Date.now();
      return [now, now - 1000].some(instant => {
        const parts = Object.fromEntries(civil.formatToParts(instant).map(p => [p.type, p.value]));
        return text.includes(`${parts.year}-${parts.month}-${parts.day} · ${parts.hour}:${parts.minute}:${parts.second}`);
      });
    }).toBe(true);
  };
  let acquisitions = 0;
  await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route => {
    acquisitions++;
    return route.fulfill({ status: 429, headers: { "access-control-allow-origin": "*" } });
  });
  await page.goto(entrance.url);
  await page.getByRole("button", { name: "Use combined ambient profile without camera or microphone acquisition", exact: true }).click();
  await expect(page.getByText("Current profile: combined ambient without camera or microphone acquisition", { exact: true })).toBeVisible();
  const birth = page.locator(".body-birth-runner");
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  const seven = ["Memory Lantern", "Clock", "Startup Chime", "Patchbay",
    "Local Clock and Weather", "Wallpaper", "Ambient Home"];
  for (const checkbox of await birth.getByRole("checkbox").all()) {
    if (await checkbox.isChecked()) await checkbox.uncheck();
  }
  for (const name of seven) await birth.getByRole("checkbox", { name, exact: true }).check();
  for (const name of seven) await expect(birth.getByRole("checkbox", { name, exact: true })).toBeChecked();
  await expect(birth.getByRole("checkbox", { checked: true })).toHaveCount(7);
  await expect(birth.locator('[data-application-slot="birth-feedback"]')).toContainText("Workload reviewed for 7 plots.");
  await birth.getByRole("button", { name: "Birth Body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  const born = await current();
  expect(born.initial_plots).toHaveLength(7);
  expect(new Set(born.initial_plots.map(plot => plot.checked_plot_id)).size).toBe(7);
  expect(acquisitions).toBe(0);
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  const first = await current();
  expect(first.body_id).toBe(born.body_id);
  expect(acquisitions).toBe(1);
  expect(first.here_part_id).toBeTruthy();
  const residents = page.getByRole("navigation", { name: "Your plots" });
  await residents.getByRole("button", { name: "Ambient Home", exact: true }).click();
  const home = page.locator('[data-face-kind="face/resident-ambient-home"]:visible');
  await expect(home.locator("[data-ambient-home-clock]")).toContainText("America/Los_Angeles");
  await assertCurrent(home.locator("[data-ambient-home-clock]"));
  await expect(home.locator("[data-ambient-home-wallpaper]")).toContainText("Wallpaper unavailable");
  await residents.getByRole("button", { name: "Local Clock and Weather", exact: true }).click();
  const clock = page.locator('[data-face-kind="face/ambient-clock-weather"]:visible');
  await expect(clock).toContainText(/\d{4}-\d{2}-\d{2} · \d{2}:\d{2}:\d{2} · America\/Los_Angeles · Weather unavailable/u);
  const sequence = await clock.getAttribute("data-observation-sequence");
  expect(sequence).toMatch(/^\d+$/u);
  await expect(clock).not.toHaveAttribute("data-observation-sequence", sequence);
  await clock.getByText("Clock and weather details", { exact: true }).click();
  await expect(clock.locator("details p")).toBeVisible();
  await assertCurrent(clock.locator("details p"));
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await waitForWorkspacePreparation(page, { surfaceTitle: "Local Clock and Weather" });
  const returned = await current();
  expect(returned.body_id).toBe(first.body_id);
  expect(returned.here_part_id).toBe(first.here_part_id);
  expect(returned.host_id).toBe(first.host_id);
  expect(returned.boot_id).not.toBe(first.boot_id);
  expect(returned.initial_plots).toEqual(first.initial_plots);
  expect(acquisitions).toBe(2);
  await expect(clock).toContainText("Weather unavailable");
  await clock.getByText("Clock and weather details", { exact: true }).click();
  await expect(clock.locator("details p")).toBeVisible();
  await assertCurrent(clock.locator("details p"));
});

test("eight checked Plots require fresh local output consent and a real buffered Play", async ({ page }, info) => {
  test.setTimeout(30_000 + 3 * BROWSER_COLD_PREPARATION_MS);
  await page.route("https://science.nasa.gov/wp-json/wp/v2/apod-basic?**", route =>
    route.fulfill({ status: 429, headers: { "access-control-allow-origin": "*" } }));
  await page.addInitScript(() => {
    // Observe the native scheduling boundary without supplying samples,
    // replacing a destination, resuming the context or changing permissions.
    const start = AudioBufferSourceNode.prototype.start;
    window.pcmProof = { starts: 0, sounding: 0, cues: 0 };
    AudioBufferSourceNode.prototype.start = function (...args) {
      const result = start.apply(this, args);
      const block = this.buffer;
      if (block?.length === 57600) window.pcmProof.cues++;
      if (block && block.duration >= .040 && block.duration <= .042 && this.context.state === "running") {
        window.pcmProof.starts++;
        if (block.getChannelData(0).some(value => Math.abs(value) > .001)) window.pcmProof.sounding++;
      }
      return result;
    };
  });
  const audio = () => page.evaluate(() => window.pcmProof);
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  const button = name => page.getByRole("button", { name, exact: true });
  await page.goto(entrance.url);
  await button("Use combined ambient profile without camera or microphone acquisition").click();
  await expect(page.getByText(/Current profile: combined ambient/)).toBeVisible();
  const birth = page.locator(".body-birth-runner");
  const checkbox = name => birth.getByRole("checkbox", { name, exact: true });
  const eight = ["Memory Lantern", "Clock", "Startup Chime", "Pocket Theremin",
    "Patchbay", "Local Clock and Weather", "Wallpaper", "Ambient Home"];
  for (const box of await birth.getByRole("checkbox").all()) if (await box.isChecked()) await box.uncheck();
  for (const name of eight) await checkbox(name).check();
  const feedback = birth.locator('[data-application-slot="birth-feedback"]');
  await expect(feedback).toContainText("conduit.authority/use-browser-audio-output@1");
  await expect(feedback).toContainText("audio/pcm-frames@1");
  await button("Birth Body").click();
  expect(await current()).toBeNull();
  await button("Decline speaker output").click();
  await expect(birth.getByText(/Speaker output declined/)).toBeVisible();
  await button("Birth Body").click();
  expect(await current()).toBeNull();
  await checkbox("Pocket Theremin").uncheck();
  await expect(feedback).toContainText("Workload reviewed for 7 plots.");
  await checkbox("Pocket Theremin").check();
  await button("Allow speaker output for Birth").click();
  await expect(feedback).toContainText("Workload reviewed for 8 plots.");
  for (const name of eight) await expect(checkbox(name)).toBeChecked();
  await expect(birth.getByRole("checkbox", { checked: true })).toHaveCount(8);
  await button("Birth Body").click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  const born = await current();
  expect(born.initial_plots).toHaveLength(8);
  expect(new Set(born.initial_plots.map(plot => plot.checked_plot_id)).size).toBe(8);
  expect(await audio()).toEqual({ starts: 0, sounding: 0, cues: 0 });
  const wake = button("Allow speaker output and wake body");
  const placements = () => page.evaluate(() => globalThis.__conduitWorkspace.state().proposal.plan.plots
    .flatMap(part => part.plan.fragments.flatMap(fragment => fragment.placements))
    .filter(p => p.authority?.length)
    .map(p => ({ id: p.placement_id, authority: p.authority })));
  async function sound() {
    await wake.click();
    await waitForWorkspacePreparation(page);
    const playing = await current();
    expect(playing.active_play_id).toBeTruthy();
    const selected = await placements();
    const grants = selected.flatMap(p => p.authority);
    expect(grants.map(g => g.host_call_contract_id).sort()).toEqual([
      "conduit.host/browser-pcm-playback-drain@1", "conduit.host/browser-safe-pcm-playback@1",
    ]);
    for (const grant of grants) expect(grant).toMatchObject({
      contract_id: "conduit.authority/use-browser-audio-output@1",
      capability_id: "browser/webaudio-buffered-continuous-pcm@1", subject_kind: "audio/pcm-frames@1",
      host_id: playing.host_id, boot_id: playing.boot_id,
    });
    await page.getByRole("navigation", { name: "Your plots" })
      .getByRole("button", { name: "Pocket Theremin", exact: true }).click();
    const surface = page.locator("#plot-input[data-pocket-theremin]");
    await expect(surface).toBeVisible();
    await surface.scrollIntoViewIfNeeded();
    const box = await surface.boundingBox();
    await page.mouse.move(box.x + box.width * .5, box.y + box.height * .25);
    await page.mouse.down();
    try { await expect.poll(async () => (await audio()).sounding).toBeGreaterThan(3); }
    finally { await page.mouse.up(); }
    const { host_id, boot_id, body_id, here_part_id, active_play_id, initial_plots } = playing;
    const body = JSON.stringify({ host_id, boot_id, body_id, here_part_id, active_play_id, initial_plots, selected, audio: await audio() });
    console.log("buffered-play", body);
    await info.attach("buffered-play", { body, contentType: "application/json" });
    return playing;
  }
  const first = await sound();
  expect((await audio()).cues).toBe(1);
  await button("lull body").click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await page.reload();
  await expect(wake).toBeVisible();
  const returned = await current();
  expect(returned.body_id).toBe(first.body_id);
  expect(returned.here_part_id).toBe(first.here_part_id);
  expect(returned.host_id).toBe(first.host_id);
  expect(returned.boot_id).not.toBe(first.boot_id);
  expect(returned.initial_plots).toEqual(first.initial_plots);
  expect(returned.active_play_id).toBeFalsy();
  expect(await audio()).toEqual({ starts: 0, sounding: 0, cues: 0 });
  const next = await sound();
  expect(next.active_play_id).not.toBe(first.active_play_id);
  // Startup Chime runs once per explicit Wake. First wake Chime is a separate Plot.
  expect((await audio()).cues).toBe(1);
  await button("lull body").click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
});

test("output consent expires and edits revoke the exact reviewed selection before Birth", async ({ page }) => {
  await page.clock.install();
  await page.goto(entrance.url);
  const birth = page.locator(".body-birth-runner");
  const button = name => birth.getByRole("button", { name, exact: true });
  const grant = button("Allow speaker output for Birth");
  const feedback = birth.locator('[data-application-slot="birth-feedback"]');
  const plot = birth.getByRole("checkbox", { name: "Pocket Theremin", exact: true });
  await expect(plot).toBeVisible();
  await expect(grant).toBeHidden();
  await plot.check();
  await grant.click();
  await expect(feedback).toContainText("Workload reviewed");
  await page.clock.fastForward(61_000);
  await expect(birth.getByText(/Output consent expired/)).toBeVisible();
  await expect(feedback).toContainText("authority grant missing");
  await button("Birth Body").click();
  expect(await page.evaluate(() => globalThis.__conduitWorkspace.current())).toBeNull();
  await grant.click();
  await expect(feedback).toContainText("Workload reviewed");
  await plot.uncheck();
  await expect(grant).toBeHidden();
  await plot.check();
  await expect(feedback).toContainText("authority grant missing");
  await button("Birth Body").click();
  expect(await page.evaluate(() => globalThis.__conduitWorkspace.current())).toBeNull();
});
