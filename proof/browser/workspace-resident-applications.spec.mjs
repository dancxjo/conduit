import { expect, test } from "@playwright/test";
import { startStaticProduct } from "./static-product-server.mjs";
import { BROWSER_COLD_PREPARATION_MS } from "./browser-preparation.mjs";

let entrance;
const current = page => page.evaluate(() => globalThis.__conduitWorkspace.current());
// Read the retained runtime observation through its packaged, checked bridge.
// This never submits or acknowledges an interaction.
const patchbayObservation = page => page.evaluate(async () => {
  const { bindBrowserRuntimeBridge } = await import(new URL('browser-runtime-bridge.mjs', location.href).href);
  return bindBrowserRuntimeBridge(globalThis.__conduitWorkspace.host.runtime,
    { context: 'Workspace Patchbay proof observation' }).patchbayObservation();
});
const visiblePlotOutput = page => page.locator("[data-plot-output] > output:not([hidden])");

test.beforeEach(async ({ page }) => {
  entrance = await startStaticProduct("target/workspace-product", "/conduit/workspace/");
  await page.setViewportSize({ width: 1280, height: 1000 });
});
test.afterEach(() => entrance?.child.kill());

test("the first body runs and can remove its resident Tutorial Plot without losing its face", async ({ page }) => {
  // Cold Birth/Wake and shelf preparation consume their existing finite budget;
  // retain the ordinary controls and all removal/identity assertions.
  test.setTimeout(20_000 + BROWSER_COLD_PREPARATION_MS);
  await page.goto(entrance.url);
  await expect(page.getByRole("checkbox", { name: "Tutorial", exact: true })).toBeChecked();
  await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  const tutorial = page.locator("[data-body-tutorial]");
  await expect(tutorial).toContainText("Wake this body");
  const born = await current(page);
  await expect(page.getByRole("navigation", { name: "Your plots" }).getByRole("button", { name: "Tutorial", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  const resident = tutorial.locator("[data-body-tutorial-resident] > output");
  await expect(resident).toContainText("Try a Plot, inspect what happened, then try again.");
  await expect(resident).toHaveAttribute("data-active-play-id", (await current(page)).active_play_id);
  await expect(tutorial.locator("[data-body-tutorial-core]")).toBeHidden();
  await page.getByRole("button", { name: "+ Plots", exact: true }).click();
  const card = page.locator('[data-application-key^="library-plot-"]').filter({ hasText: /^Tutorial/u });
  await card.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(card).toContainText("Not in your body");
  await page.getByRole("button", { name: "back to the surface", exact: true }).click();
  await expect(tutorial).toBeHidden();
  await expect(page.locator("[data-workspace-surface]")).toBeVisible();
  expect((await current(page)).initial_plots).toHaveLength(born.initial_plots.length - 1);
});

test("resident canonical Patchbay inspects a typed subject and retains an unhandled edit request", async ({ page }, testInfo) => {
  test.setTimeout(20_000 + BROWSER_COLD_PREPARATION_MS);
  await page.goto(entrance.url);
  await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
  await page.getByRole("checkbox", { name: "Patchbay", exact: true }).check();
  await page.getByRole("checkbox", { name: "Desk Telegraph", exact: true }).check();
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  const born = await current(page);
  await page.locator("[data-checked-plot-id]").filter({ hasText: "Patchbay" }).click();
  const patchbay = visiblePlotOutput(page);
  await expect(patchbay).toContainText("Active plots on this body");
  const component = patchbay.locator('conduit-owner-face');
  await expect(component).toHaveAttribute('aria-busy', 'false');
  const menu = component.locator('details[data-body-menu]');
  const board = patchbay.getByRole('region', { name: 'Patchbay workbench' });
  await expect(board).toBeVisible();
  const openPlot = name => board.getByRole('button', { name: 'Open ' + name, exact: true });
  const scene = board.locator('.pb-scene');
  const camera = () => scene.evaluate(node => node.style.transform);
  const capture = async name => {
    expect(await page.evaluate(() => document.documentElement.scrollHeight <= innerHeight
      && document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.screenshot({ path: testInfo.outputPath(name + '.png') });
  };
  const desk = page.getByRole('navigation', { name: 'Your plots' })
    .getByRole('button', { name: 'Desk Telegraph', exact: true });
  const deskId = await desk.getAttribute('data-checked-plot-id');
  const card = board.locator(`article[data-subject="plot/${deskId}"]`);
  await expect(card).toContainText('Desk Telegraph');
  await expect(board.locator('article')).toHaveCount(born.initial_plots.length);
  await expect(board.locator('path')).toHaveCount(0);
  await capture('body');
  await page.setViewportSize({ width: 390, height: 844 });
  await board.getByRole('button', { name: 'Arrange' }).click();
  await capture('body-narrow');
  await page.setViewportSize({ width: 1280, height: 1000 });
  await board.getByRole('button', { name: 'Arrange' }).click();
  const handle = card.locator('small').first();
  const beforeMove = await card.boundingBox();
  const grip = await handle.boundingBox();
  await page.mouse.move(grip.x + 5, grip.y + 5);
  await page.mouse.down();
  await page.mouse.move(grip.x + 17, grip.y + 25, { steps: 5 });
  await page.mouse.up();
  const afterMove = await card.boundingBox();
  expect(afterMove.x - beforeMove.x).toBeCloseTo(12);
  expect(afterMove.y - beforeMove.y).toBeCloseTo(20);
  await board.getByRole('button', { name: 'Zoom out' }).click();
  await board.locator('.pb-area').press('ArrowRight');
  const home = await camera();
  const heading = card.getByRole('button', { name: 'Desk Telegraph', exact: true });
  const top = await card.evaluate(node => node.offsetTop);
  await heading.press('Shift+ArrowDown');
  const moved = await card.evaluate(node => node.style.top);
  expect(parseFloat(moved) - top).toBe(24);
  expect((await current(page)).active_play_id).toBe(born.active_play_id);
  await openPlot('Desk Telegraph').press('Enter');
  await expect(board.locator('[aria-current]')).toHaveText('Desk Telegraph');
  const publication = (await patchbayObservation(page)).publication;
  expect(publication.view.subjects.find(s => s.identity === 'plot/' + deskId).flags)
    .toContainEqual({ name: 'patchbay-selected', value: true });
  await board.getByRole('button', { name: 'Fit all' }).click();
  const parent = await camera();
  await capture('desk-telegraph');
  await openPlot('encode').click();
  await expect(board.locator('[aria-current]')).toHaveText('encode');
  const wrap = board.locator('article');
  await expect(wrap).toHaveCount(1);
  const gearId = await wrap.getAttribute('data-subject');
  expect(publication.observation.face.properties).toContainEqual({
    subject: gearId, name: 'plot-path', value: { Text: 'desk_telegraph / encode' },
  });
  await wrap.locator('.pb-name').click();
  const inspector = board.getByRole('complementary');
  await expect(inspector).toContainText('kind-id: record/text-to-typed');
  await inspector.getByRole('button', { name: 'Close' }).click();
  await wrap.locator('.pb-port.receiving').press('Enter');
  await expect(inspector).toContainText('value-kind: value/text');
  await inspector.getByRole('button', { name: 'Close' }).click();
  await page.setViewportSize({ width: 390, height: 844 });
  await capture('encode-narrow');
  await page.setViewportSize({ width: 1280, height: 1000 });
  await board.getByRole('button', {name:'Desk Telegraph', exact:true}).click();
  expect(await camera()).toBe(parent);
  await expect(board.locator('article.pb-selected')).toContainText('encode');
  await board.locator('.pb-crumb').first().click();
  expect(await camera()).toBe(home);
  expect(await card.evaluate(node => node.style.top)).toBe(moved);
  await expect(card).toHaveClass(/pb-selected/);
  await board.getByRole('button', { name:'Memory Lantern', exact:true }).dblclick();
  await expect(board.locator('[aria-current]')).toHaveText('Memory Lantern');
  await expect(board.locator('path')).toHaveCount(2);
  await capture('memory-lantern');
  const cord = board.getByRole('button', { name: /^Cord current/ });
  await cord.press('Enter');
  await expect(inspector).toContainText('source-port: port/memory_lantern/message/output/current');
  await expect(inspector).toContainText('sink-port: port/memory_lantern/view/input/document');
  await board.getByRole('button', {name:'Linear view'}).click();
  await menu.locator(':scope > summary').click();
  const lantern = page.getByRole('navigation', { name: 'Your plots' })
    .getByRole('button', { name: 'Memory Lantern', exact: true });
  const checkedPlotId = await lantern.getAttribute('data-checked-plot-id');
  expect(checkedPlotId).toMatch(/^[0-9a-f]{64}$/);
  const inspect = menu.getByRole('button', { name: 'Inspect Memory Lantern', exact: true });
  await expect(inspect).toBeEnabled();
  expect(JSON.parse(await inspect.getAttribute('data-owner-focus')))
    .toEqual([born.body_id, expect.stringMatching(/^patchbay\.plot\.\d+$/), `plot/${checkedPlotId}`, 'submit']);
  const initialFace = await component.getAttribute('data-face-id');
  await inspect.click();
  await expect(component).not.toHaveAttribute('data-face-id', initialFace);
  await expect(component).toHaveAttribute('aria-busy', 'false');
  const edit = menu.locator('form[data-owner-action="patchbay.edit.current"]');
  const subject = edit.getByRole('combobox', { name: 'Subject to edit', exact: true });
  await expect(subject).toBeEnabled();
  const subjectId = await subject.locator('option').evaluateAll(options =>
    options.find(option => option.value && !option.disabled)?.value);
  expect(subjectId).toBeTruthy();
  await subject.selectOption(subjectId);
  const submit = edit.getByRole('button', { name: 'Edit a subject', exact: true });
  expect(JSON.parse(await submit.getAttribute('data-owner-focus')))
    .toEqual([born.body_id, 'patchbay.edit.current', `plot/${checkedPlotId}`, 'submit']);
  await expect(submit).toBeEnabled();
  await submit.click();
  await expect(component).toContainText('Edit requested against the exact inspected subject; no authority was inferred.');
  await page.screenshot({ path: testInfo.outputPath('resident-patchbay-exact-edit.png'), fullPage: true });
  expect((await current(page)).body_id).toBe(born.body_id);
  expect((await current(page)).active_play_id).toBe(born.active_play_id);

  await board.getByRole('button', { name: 'Canvas', exact: true }).click();
  await page.getByRole('button', { name: 'lull body', exact: true }).click();
  await expect(page.getByRole('button', { name: 'wake body', exact: true })).toBeEnabled();
  await page.reload();
  await page.getByRole('button', { name: 'wake body', exact: true }).click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  await page.getByRole('navigation', { name: 'Your plots' })
    .getByRole('button', { name: 'Patchbay', exact: true }).click();
  await expect(card).toBeVisible();
  expect((await current(page)).body_id).toBe(born.body_id);
  expect(await camera()).toBe(home);
  expect(await card.evaluate(node => node.style.top)).toBe(moved);
});

test('author a checked Plot from the resident Patchbay canvas', async ({ page }, testInfo) => {
  test.setTimeout(40_000 + BROWSER_COLD_PREPARATION_MS);
  await page.goto(entrance.url);
  const control = name => page.getByRole('button',{name,exact:true});
  await page.getByRole('checkbox',{name:'Startup Chime',exact:true}).uncheck();
  await page.getByRole('checkbox',{name:'Patchbay',exact:true}).check();
  await control('Birth Body').click();
  await control('wake body').click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  const born = await current(page);
  const browserErrors = [];
  page.on('pageerror', error => browserErrors.push(error.message));
  await page.getByRole('navigation',{name:'Your plots'}).getByRole('button',{name:'Patchbay',exact:true}).click();
  const board = visiblePlotOutput(page).getByRole('region',{name:'Patchbay workbench'});
  const press = name => board.getByRole('button',{name,exact:true}).click({timeout:5000});
  await press('Make a Plot');
  await expect(board).toContainText('Add a Gear to start');
  const add = async id => {
    await press('Add Gear');
    await board.getByRole('searchbox').fill(id);
    await board.locator(`[data-kind="${id}"]`).click({timeout:3000});
    await expect(board.locator('article').filter({hasText:id})).toHaveCount(1);
  };
  for (const id of ['audio/continuous-tone','audio/dsp/low-pass','audio/apply-gain','audio/continuous-play','scalar/literal','time/every']) await add(id);
  const port = id => board.locator(`[data-port="port/making/${id}"]`);
  const cords = board.locator('path[data-subject]');
  const message = visiblePlotOutput(page).locator('[data-patchbay-status]');
  await press('Fit all');
  const gain = board.getByRole('textbox', { name:'value', exact:true });
  const retention = board.getByRole('textbox', { name:'retention-q14', exact:true });
  await retention.fill('99999999');
  await retention.press('Enter');
  await expect(message).toContainText('InvalidSetting');
  await retention.press('Escape');
  await expect(retention).toHaveValue('8192');
  await retention.fill('12345');
  await retention.press('Enter');
  await gain.fill('500000');
  await gain.press('Enter');
  await page.screenshot({path:testInfo.outputPath('before-wire.png')});
  await port('literal/output/value').dragTo(port('low-pass/input/source-audio'),{timeout:4000});
  await expect(message).toContainText('Incompatible');
  await expect(cords).toHaveCount(0);
  const connections = [
    ['continuous-tone/output/audio','low-pass/input/source-audio'],
    ['low-pass/output/audio','apply-gain/input/source-audio'],
    ['apply-gain/output/audio','continuous-play/input/audio'],
    ['literal/output/value','apply-gain/input/amplitude'],
    ['every/output/tick','continuous-tone/input/cadence'],
  ];
  for (const [i,[start,end]] of connections.entries()) {
    if (i === 0) await port(start).dragTo(port(end),{timeout:4000});
    else {
      await port(start).press('Enter');
      await port(end).press('Enter');
    }
    await expect(cords).toHaveCount(i+1);
  }
  await press('low-pass');
  await press('Duplicate Gear');
  await expect(board.locator('article')).toHaveCount(7);
  await press('low-pass-2');
  await press('Remove Gear');
  await expect(board.locator('article')).toHaveCount(6);
  await press('low-pass');
  await press('Remove Gear');
  await expect(cords).toHaveCount(3);
  await press('Undo');
  await expect(cords).toHaveCount(5);
  await cords.first().press('Enter');
  await press('Remove Cord');
  await expect(cords).toHaveCount(4);
  await press('Undo');
  await expect(cords).toHaveCount(5);
  await press('Redo');
  await expect(cords).toHaveCount(4);
  await press('Undo');
  await press('Source');
  const source = await board.locator('pre').innerText();
  expect(source).toContain('low-pass: audio/dsp/low-pass(12345)');
  expect(source).toContain('literal: scalar/literal(500000)');
  expect(source).toContain('continuous-tone.audio >> low-pass.source-audio');
  expect(source).toContain('low-pass.audio >> apply-gain.source-audio');
  expect(source).toContain('apply-gain.audio >> continuous-play.audio');
  expect(source).toContain('literal.value >> apply-gain.amplitude');
  expect(source).not.toContain('literal.value >> low-pass');
  expect(source).toContain('every.tick >> continuous-tone.cadence');
  await testInfo.attach('making.conduit', {body:source,contentType:'text/plain'});
  await press('Close');
  await press('Save draft');
  await expect(message).toHaveText('Draft saved in this Workspace.');
  expect((await current(page)).active_play_id).toBe(born.active_play_id);
  await page.screenshot({path:testInfo.outputPath('draft.png')});
  await press('Add Gear');
  await board.getByRole('searchbox').fill('audio');
  await page.screenshot({path:testInfo.outputPath('palette.png')});
  await board.getByRole('searchbox').press('Escape');
  await page.setViewportSize({width:390,height:844});
  await press('Fit all');
  await page.screenshot({path:testInfo.outputPath('draft-narrow.png')});
  await page.setViewportSize({width:1280,height:1000});
  await press('Fit all');
  await control('lull body').click();
  await expect(control('wake body')).toBeEnabled();
  await page.reload();
  await control('wake body').click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  await page.getByRole('navigation',{name:'Your plots'}).getByRole('button',{name:'Patchbay',exact:true}).click();
  await press('Make a Plot');
  await expect(cords).toHaveCount(5);
  await expect(gain).toHaveValue('500000');
  await expect(retention).toHaveValue('12345');
  await press('Source');
  expect(await board.locator('pre').innerText()).toEqual(source);
  await press('Close');
  await add('math/scale');
  await port('literal/output/value').press('Enter');
  await port('scale/input/in').press('Enter');
  await expect(cords).toHaveCount(6);
  await press('Source');
  await expect(board.locator('pre')).toContainText('literal.value >> scale.in');
  expect(browserErrors).toEqual([]);
});

test('ordinary quantity and history authoring preserves typed Cords, names and saved Source', async ({page}, testInfo) => {
  test.setTimeout(40_000 + BROWSER_COLD_PREPARATION_MS);
  await page.goto(entrance.url);
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  const control = name => page.getByRole('button', {name, exact:true});
  await page.getByRole('checkbox', {name:'Startup Chime', exact:true}).uncheck();
  await page.getByRole('checkbox', {name:'Patchbay', exact:true}).check();
  await control('Birth Body').click();
  await control('wake body').click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  const active = await current();
  await page.getByRole('navigation', {name:'Your plots'}).getByRole('button', {name:'Patchbay', exact:true}).click();
  const output = page.locator('[data-plot-output] > output:not([hidden])');
  const board = output.getByRole('region', {name:'Patchbay workbench'});
  const press = name => board.getByRole('button', {name, exact:true}).click();
  const status = output.locator('[data-patchbay-status]');
  await press('Make a Plot');
  const add = async (id, label) => {
    await press('Add Gear');
    await board.getByRole('searchbox').fill(id);
    await board.locator(`[data-kind="${id}"]`).click();
    if (label) {
      await board.getByRole('textbox', {name:'Data name', exact:true}).fill(label);
      await press('Place Gear');
    }
    await expect(board.locator('article').filter({hasText:id})).toBeVisible();
  };
  await add('scalar/literal');
  await add('math/map-quantity');
  await add('structured-info/wrap-quantity');
  await add('face/quantity', 'Simulated humidity');
  const setting = name => board.getByRole('textbox', {name, exact:true});
  await setting('unit').fill('not-a-unit');
  await setting('unit').press('Enter');
  await expect(status).toContainText('InvalidSetting');
  await setting('unit').press('Escape');
  await expect(setting('unit')).toHaveValue('Hz');
  await setting('unit').fill('%');
  await setting('unit').press('Enter');
  await setting('value').fill('650000');
  await setting('value').press('Enter');
  const port = id => board.locator(`[data-port="port/making/${id}"]`);
  const connect = async (from, to) => {
    await port(from).press('Enter');
    await port(to).press('Enter');
  };
  await connect('literal/output/value', 'quantity/input/input');
  await expect(status).toContainText('Incompatible Ports');
  await expect(status).toContainText('IncompatibleInfo');
  await connect('literal/output/value', 'map-quantity/input/in');
  await connect('map-quantity/output/out', 'wrap-quantity/input/in');
  await connect('wrap-quantity/output/out', 'quantity/input/input');
  for (const kind of ['data/measurement-observation', 'data/measurement-count-window', 'data/measurement-plot']) await add(kind);
  await add('face/measurement-plot', 'Simulated humidity history');
  await connect('map-quantity/output/out', 'measurement-observation/input/quantity');
  await connect('measurement-observation/output/measurement', 'measurement-count-window/input/measurement');
  await expect(status).toContainText('Incompatible Ports');
  await expect(status).toContainText('IncompatibleTemporal');
  await testInfo.attach('history-flow-refusal', {body:await status.innerText(), contentType:'text/plain'});
  await connect('measurement-count-window/output/window', 'measurement-plot/input/window');
  await connect('measurement-plot/output/series', 'measurement-plot-2/input/series');
  await connect('map-quantity/output/out', 'measurement-count-window/input/profile');
  await expect(status).toContainText('Incompatible Ports');
  await expect(status).toContainText('IncompatibleInfo');
  await press('Source');
  const source = await board.locator('pre').innerText();
  expect(source).toContain('literal: scalar/literal(650000)');
  expect(source).toContain('face/quantity("Simulated humidity")');
  expect(source).toContain('wrap-quantity.out >> quantity.input');
  expect(source).toContain('measurement-plot.series >> measurement-plot-2.series');
  expect(source).not.toContain('>> measurement-count-window.profile');
  expect(source).not.toContain('literal.value >> quantity.input');
  expect(source).not.toContain('measurement-observation.measurement >> measurement-count-window.measurement');
  await testInfo.attach('quantity-authoring.conduit', {body:source, contentType:'text/plain'});
  await press('Close');
  await press('Save draft');
  await expect(status).toHaveText('Draft saved in this Workspace.');
  expect((await current()).active_play_id).toBe(active.active_play_id);
  expect((await current()).initial_plots).toEqual(active.initial_plots);
  await testInfo.attach('saved-quantity-draft', {body:await page.screenshot(), contentType:'image/png'});
  await control('lull body').click();
  await expect(control('wake body')).toBeEnabled();
  await page.reload();
  await control('wake body').click();
  await expect(page.locator('[data-play-state]')).toHaveText('Playing');
  await page.getByRole('navigation', {name:'Your plots'}).getByRole('button', {name:'Patchbay', exact:true}).click();
  await press('Make a Plot');
  await expect(setting('unit')).toHaveValue('%');
  await press('Source');
  expect(await board.locator('pre').innerText()).toEqual(source);
  expect((await current()).body_id).toBe(active.body_id);
  expect((await current()).initial_plots).toEqual(active.initial_plots);
  await testInfo.attach('reopened-source', {body:await page.screenshot(), contentType:'image/png'});
});
