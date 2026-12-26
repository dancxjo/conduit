import { defineConfig } from "@playwright/test";

export function browserProofPort(value = "4173") {
  if (!/^[0-9]{4,5}$/.test(value)) throw new Error("CONDUIT_BROWSER_HOST_PORT must be a decimal loopback port");
  const port = Number(value);
  if (!Number.isSafeInteger(port) || port < 1024 || port > 65_535) {
    throw new Error("CONDUIT_BROWSER_HOST_PORT must be between 1024 and 65535");
  }
  return String(port);
}

export function browserProofShard(value = "default") {
  if (!/^[a-z0-9][a-z0-9_-]{0,47}$/.test(value)) {
    throw new Error("CONDUIT_BROWSER_PROOF_SHARD must be a bounded local identity");
  }
  return value;
}

const port = browserProofPort(process.env.CONDUIT_BROWSER_HOST_PORT);
const shard = browserProofShard(process.env.CONDUIT_BROWSER_PROOF_SHARD);

export default defineConfig({
  testDir: ".",
  testMatch: [
    "signal-dom-host.spec.mjs",
    "websocket-line.spec.mjs",
    "distributed-signal.spec.mjs",
    "text-lab-live.spec.mjs",
    "distributed-toggle.spec.mjs",
    "conduit-site.spec.mjs",
    "webchat.spec.mjs",
    "pool-webchat.spec.mjs",
    "r1-three-peer-input.spec.mjs",
    "triple-signal.spec.mjs",
    "face-nucleus.spec.mjs",
    "product-masthead-name.spec.mjs",
    "application-syntax-face.spec.mjs",
    "browser-host-calls.spec.mjs",
    "browser-pointer.spec.mjs",
    "browser-human-input.spec.mjs",
    "browser-keymap.spec.mjs",
    "browser-preparation.spec.mjs",
    "browser-host-entrance.spec.mjs",
    "field-station-clock.spec.mjs",
    "static-body-application.spec.mjs",
    "thermostat-local.spec.mjs",
    "sdk-body-participation.spec.mjs",
    "sdk-external-body-execution.spec.mjs",
    "browser-bundle-build.spec.mjs",
    "browser-boot-profile.spec.mjs",
    "reviewed-plot-conformance.spec.mjs",
    "exact-quantity.spec.mjs",
    "native-value-types.spec.mjs",
    "scoped-glyphs.spec.mjs",
    "web-accessibility.spec.mjs",
    "owner-face-component.spec.mjs",
    "owner-component-admission.spec.mjs",
    "owner-face-look-contracts.spec.mjs",
    "browser-lifetime.spec.mjs",
    "owner-face-current-value.spec.mjs",
    "owner-look-controls.spec.mjs",
    "owner-face-reachability.spec.mjs",
    "creche-avr.spec.mjs",
    "creche-orange-pi.spec.mjs",
    "creche-raspberry-pi.spec.mjs",
    "creche-conduitos.spec.mjs",
    "creche-native-zip.spec.mjs",
    "creche-native-disk.spec.mjs",
    "creche-rendezvous.spec.mjs",
    "creche-browser-configuration.spec.mjs",
    "workspace-arrival.spec.mjs",
    "workspace-shared-journey.spec.mjs",
    "workspace-birth-naming.spec.mjs",
    "workspace-mixed-membership.spec.mjs",
    "workspace-membership.spec.mjs",
    "workspace-archive-custody.spec.mjs",
    "workspace-library.spec.mjs",
    "workspace-wallpaper.spec.mjs",
    "workspace-context.spec.mjs",
    "workspace-resident-applications.spec.mjs",
    "workspace-continuity.spec.mjs",
    "browser-media-host.spec.mjs",
    "browser-device-base.spec.mjs",
    "browser-usb-device-base.spec.mjs",
    "rp2040-browser-deployment.spec.mjs",
    "esp32-browser-deployment.spec.mjs",
    "browser-body-camera-realization.spec.mjs",
    "browser-presence.spec.mjs",
    "browser-webrtc-body.spec.mjs",
    "browser-body-time.spec.mjs",
    "firefly-choir.spec.mjs",
    "webrtc-datachannel-line.spec.mjs",
    "native-webrtc-line.spec.mjs",
    "protected-line.spec.mjs",
  ],
  // Playwright diff capture fetches the PR base with depth=1 and truncates
  // history required by retained evidence ancestry checks.
  captureGitInfo: { commit: true, diff: false },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  timeout: 20_000,
  outputDir: `test-results/${shard}`,
  reporter: "line",
  use: {
    baseURL: `http://127.0.0.1:${port}`,
    trace: "retain-on-failure",
  },
  webServer: {
    command: `cd ../.. && node proof/browser/static-server.mjs ${port}`,
    url: `http://127.0.0.1:${port}/proof/browser/signal-dom-host.test.html`,
    reuseExistingServer: !process.env.CI,
    timeout: 10_000,
  },
  projects: [
    { name: "chromium", use: { browserName: "chromium" } },
    {
      name: "firefox",
      testMatch: ["browser-webrtc-body.spec.mjs"],
      use: { browserName: "firefox" },
    },
  ],
});
