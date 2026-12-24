import { readReviewedPlotInventory } from "../../targets/browser/workspace/reviewed-plot-selection.mjs";
import { enterMemoryText, memoryEditor } from "./workspace-editor.mjs";
import { BROWSER_COLD_PREPARATION_MS, waitForWorkspacePreparation } from "./browser-preparation.mjs";
import { expect, test } from "@playwright/test";
import { cp, mkdtemp, readFile, symlink, rm, writeFile } from "node:fs/promises";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { startStaticProduct } from "./static-product-server.mjs";

let root, entrance;
test.beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), "conduit-workspace-continuity-"));
  await symlink(resolve("target/workspace-product"), join(root, "workspace"));
});

test.beforeEach(async () => { entrance = await startStaticProduct(root, "/conduit/"); });
test.afterEach(async () => {
  entrance?.child.kill();
  if (root) await rm(root, { recursive: true });
});

test("Workspace returns a retained Body to its Plots without a parallel application", async ({ page, context }) => {
  test.setTimeout(20_000 + BROWSER_COLD_PREPARATION_MS);
  await page.goto(new URL("workspace/", entrance.url).href);
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Playing");
  const first = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  // A live document owns the Body lock until it closes.
  await page.close();
  const returnedWorkspace = await context.newPage();
  await returnedWorkspace.goto(new URL("workspace/", entrance.url).href);
  await waitForWorkspacePreparation(returnedWorkspace);
  const returned = await returnedWorkspace.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(returned.body_id).toBe(first.body_id);
  expect(returned.host_id).toBe(first.host_id);
  expect(returned.boot_id).not.toBe(first.boot_id);
  expect(returned.active_play_id).not.toBe(first.active_play_id);
  await enterMemoryText(returnedWorkspace, "r");
});

test("Memory Lantern alone recovers the committed document and advances its revision after reload", async ({ page }) => {
  test.setTimeout(20_000 + 2 * BROWSER_COLD_PREPARATION_MS);
  await page.goto(new URL("workspace/", entrance.url).href);
  await page.getByRole("checkbox", { name: "Startup Chime", exact: true }).uncheck();
  await page.getByRole("checkbox", { name: "Tutorial", exact: true }).uncheck();
  await expect(page.getByRole("checkbox", { name: "Memory Lantern", exact: true })).toBeChecked();
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  const first = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(first.initial_plots).toHaveLength(1);
  const message = "In principio erat Verbum";
  const editor = memoryEditor(page);
  await enterMemoryText(page, "In principio");
  await enterMemoryText(page, message);
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  const revision = await editor.getAttribute("data-revision");
  expect(BigInt(revision)).toBeGreaterThan(1n);

  await page.reload();
  await waitForWorkspacePreparation(page);
  const next = await page.evaluate(() => globalThis.__conduitWorkspace.current());
  expect(next.initial_plots).toEqual(first.initial_plots);
  expect(next.body_id).toBe(first.body_id);
  expect(next.boot_id).not.toBe(first.boot_id);
  await expect(editor).toHaveValue(message);
  await expect(editor).toHaveAttribute("data-revision", revision);
  await page.screenshot({ path: test.info().outputPath("lantern-alone-recovered.png"), fullPage: true });
  await enterMemoryText(page, message + ".");
  await expect(editor).toHaveAttribute("data-revision", String(BigInt(revision) + 1n));
});

// Build a previous-Source fixture using the same reviewed package builder.
// Only the initial and library inventories differ. The Body is born through
// Workspace and no test code writes its identity, workset or document storage.
async function stagePreviousLantern() {
  const prior = join(root, "prior");
  await cp(resolve("target/workspace-product"), prior, { recursive: true });
  const source = await readFile("plots/memory-lantern/play.conduit", "utf8");
  for (const file of ["initial-body.conduit", "workspace-catalog.json"]) {
    const path = join(prior, "plots", file);
    const inventory = JSON.parse(await readFile(path, "utf8"));
    const plot = inventory.plots.find(item => item.slug === "memory-lantern");
    plot.source = source;
    if (file === "workspace-catalog.json") {
      expect(plot.previous).toBeDefined();
      Object.assign(plot, plot.previous);
      delete plot.previous;
      plot.required_kinds = ["face/editor", "text/edit-document"];
    }
    await writeFile(path, JSON.stringify(inventory));
  }
  await installFixture(prior);
}

async function installFixture(prior) {
  await promisify(execFile)(process.execPath, ["targets/browser/tools/build-browser-application-package.mjs",
    "targets/browser/workspace/workspace.application.template.json", prior, "workspace.application.json"]);
  await rm(join(root, "workspace"));
  await symlink(prior, join(root, "workspace"));
}

test("a retained Body adopts the reviewed Lantern replacement before waking", async ({ page }) => {
  test.setTimeout(30_000 + 3 * BROWSER_COLD_PREPARATION_MS);
  await stagePreviousLantern();
  await page.goto(new URL("workspace/", entrance.url).href);
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  const first = await current();
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  await rm(join(root, "workspace"));
  await symlink(resolve("target/workspace-product"), join(root, "workspace"));
  await page.reload();
  const update = page.getByRole("button", { name: "Update Memory Lantern", exact: true });
  await expect(update).toBeVisible({ timeout: BROWSER_COLD_PREPARATION_MS });
  expect((await current()).initial_plots).toEqual(first.initial_plots);
  await update.click();
  await waitForWorkspacePreparation(page);
  const upgraded = await current();
  expect(upgraded.body_id).toBe(first.body_id);
  expect(upgraded.initial_plots).toHaveLength(first.initial_plots.length);
  expect(upgraded.initial_plots.filter(plot => !first.initial_plots.some(old =>
    old.checked_plot_id === plot.checked_plot_id))).toHaveLength(1);
  await enterMemoryText(page, "In principio erat Verbum");
  await page.reload();
  await waitForWorkspacePreparation(page);
  const returned = await current();
  expect(returned.body_id).toBe(first.body_id);
  expect(returned.boot_id).not.toBe(upgraded.boot_id);
  await expect(memoryEditor(page)).toHaveValue("In principio erat Verbum");
  await expect(memoryEditor(page)).toHaveAttribute("data-revision", "1");
});

test("typed edits survive a new Wake and a committed clear survives reload", async ({ page }) => {
  test.setTimeout(30_000 + 3 * BROWSER_COLD_PREPARATION_MS);
  await page.goto(new URL("workspace/", entrance.url).href);
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  const editor = memoryEditor(page);
  const message = "In principio erat Verbum";
  await expect(editor).toBeEditable();
  await editor.pressSequentially(message);
  await expect(editor).toHaveAttribute("data-edit-disposition", "authoritative");
  await expect(editor).toHaveValue(message);
  const revision = await editor.getAttribute("data-revision");
  await page.getByRole("button", { name: "lull body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  await expect(editor).toHaveValue(message);
  await expect(editor).toHaveAttribute("data-revision", revision);
  await enterMemoryText(page, "");
  await page.reload();
  await waitForWorkspacePreparation(page);
  await expect(editor).toHaveValue("");
  await expect(editor).toHaveAttribute("data-revision", String(BigInt(revision) + 1n));
});

async function openNotebook(page, journalLifetime, draftLifetime) {
  test.setTimeout(30_000 + 3 * BROWSER_COLD_PREPARATION_MS);
  const product = join(root, "notebook");
  await cp(resolve("target/workspace-product"), product, { recursive: true });
  const initial = join(product, "plots/initial-body.conduit");
  const catalog = join(product, "plots/workspace-catalog.json");
  const bundle = JSON.parse(await readFile(initial, "utf8"));
  const library = JSON.parse(await readFile(catalog, "utf8"));
  const notebook = { slug: "notebook", title: "Notebook", entry: "notebook", face_profile: 0,
    source: (await readFile("proof/browser/notebook.conduit", "utf8"))
      .replace("for life", journalLifetime).replace("for this play", draftLifetime) };
  bundle.plots = [notebook, bundle.plots.find(plot => plot.entry === "tour")];
  const source = JSON.stringify(bundle);
  const { instance } = await WebAssembly.instantiate(await readFile(join(product, "runtime.wasm")), {});
  const checked = readReviewedPlotInventory(instance.exports, source).plots.find(plot => plot.name === "notebook");
  library.plots = [{ ...notebook, unavailable_hint: "Notebook requires a text editor and Body State.",
    source_document_id: checked.source_document_id,
    checked_plot_id: checked.checked_plot_id, required_kinds: checked.required_kinds },
    library.plots.find(plot => plot.entry === "tour")];
  await writeFile(initial, source);
  await writeFile(catalog, JSON.stringify(library));
  await installFixture(product);
  await page.goto(new URL("workspace/", entrance.url).href);
  await page.getByRole("checkbox", { name: "Notebook", exact: true }).check();
  await page.getByRole("checkbox", { name: "Tutorial", exact: true }).uncheck();
  await page.getByRole("button", { name: "Birth Body", exact: true }).click();
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  const journal = page.getByRole("textbox", { name: "Journal", exact: true });
  const draft = page.getByRole("textbox", { name: "Draft", exact: true });
  for (const [editor, text] of [[journal, "Keep this"], [draft, "Discard this"]]) {
    await editor.fill(text);
    await expect(editor).toHaveAttribute("data-revision", "1");
    await expect(editor).toHaveValue(text);
  }
  await page.evaluate(() => globalThis.__conduitWorkspace.settled());
  return { journal, draft };
}

test("Notebook keeps a journal and a transient draft in the same Body", async ({ page }) => {
  const { journal, draft } = await openNotebook(page, "for life", "for this play");
  await page.reload();
  await waitForWorkspacePreparation(page);
  await expect(journal).toHaveValue("Keep this");
  await expect(journal).toHaveAttribute("data-revision", "1");
  await expect(draft).toHaveValue("");
  await expect(draft).toHaveAttribute("data-revision", "0");
});

test("Notebook distinguishes a new Wake from a fresh browser Boot", async ({ page }) => {
  const { journal, draft } = await openNotebook(page, "for this boot", "for this wake");
  const current = () => page.evaluate(() => globalThis.__conduitWorkspace.current());
  const first = await current();
  await page.getByRole("button", { name: "lull body", exact: true }).click();
  await expect(page.locator("[data-play-state]")).toHaveText("Lulled");
  await page.getByRole("button", { name: "wake body", exact: true }).click();
  await waitForWorkspacePreparation(page);
  const second = await current();
  expect(second.boot_id).toBe(first.boot_id);
  expect(second.wake_id).toBeTruthy();
  expect(second.wake_id).not.toBe(first.wake_id);
  await expect(journal).toHaveValue("Keep this");
  await expect(journal).toHaveAttribute("data-revision", "1");
  await expect(draft).toHaveValue("");
  await expect(draft).toHaveAttribute("data-revision", "0");
  await page.reload();
  await waitForWorkspacePreparation(page);
  const third = await current();
  expect(third.body_id).toBe(first.body_id);
  expect(third.boot_id).not.toBe(first.boot_id);
  await expect(journal).toHaveValue("");
  await expect(journal).toHaveAttribute("data-revision", "0");
});

test("Notebook accepts omitted and explicit Step duration", async ({ page }) => {
  const { journal, draft } = await openNotebook(page, "", "for this step");
  await page.reload();
  await waitForWorkspacePreparation(page);
  for (const editor of [journal, draft]) await expect(editor).toHaveValue("");
});
