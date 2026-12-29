import assert from "node:assert/strict";

// The Downloads face names concrete published archive families, not a count of
// every artifact in a release. Keep the hosted installer distinct from QEMU.
const release = "https://github.com/dancxjo/conduit/releases/latest/download/";
const downloads = [
  ["On your computer", "Linux · x86_64", "hosted-linux.tar.gz"],
  ["On your computer", "Linux · ARM64 (AArch64)", "hosted-linux-arm64.tar.gz"],
  ["On your computer", "Windows · x86_64", "hosted-windows.tar.gz"],
  ["On your computer", "Browser package", "browser.tar.gz"],
  ["Boot ConduitOS", "PC · x86_64", "conduitos-x86_64.tar.gz"],
  ["Boot ConduitOS", "PC · IA-32", "conduitos-ia32.tar.gz"],
  ["Boot ConduitOS", "ARM64 (AArch64) · QEMU virt", "conduitos-aarch64.tar.gz"],
  ["Boot ConduitOS", "RISC-V 64 · QEMU virt", "conduitos-riscv64.tar.gz"],
  ["Boot ConduitOS", "LoongArch64 · QEMU virt", "conduitos-loongarch64.tar.gz"],
];

export async function verifyPublicDownloads(page) {
  const section = page.locator("#get-conduit");
  assert(await section.isVisible(), "Downloads section is missing");
  const links = await section.locator(".download-list a").evaluateAll(anchors => anchors.map(a => a.href));
  assert.equal(new Set(links).size, links.length, "Downloads must not duplicate release archive links");
  const checked = [];
  for (const [group, label, asset] of downloads) {
    const container = section.locator(".download-groups > section").filter({
      has: page.getByRole("heading", { name: group, exact: true }),
    });
    assert.equal(await container.count(), 1, `Missing download group ${group}`);
    const link = container.getByRole("link", { name: label, exact: true });
    assert.equal(await link.count(), 1, `Missing or duplicated ${label}`);
    assert(await link.isVisible(), `${label} is hidden`);
    assert.equal(await link.getAttribute("href"), release + asset, `${label} targets the wrong archive`);
    checked.push({ group, label, asset, href: release + asset });
  }
  const manifest = section.getByRole("link", { name: "release file manifest (checksums)", exact: true });
  assert.equal(await manifest.count(), 1, "The release manifest must be discoverable from Downloads");
  assert.equal(await manifest.getAttribute("href"), release + "manifest.json");
  return checked;
}
