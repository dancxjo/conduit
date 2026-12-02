import { expect } from "@playwright/test";
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { existsSync, mkdtempSync, readFileSync, unlinkSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import path from "node:path";

export async function installPatchbayBody(bundle, evidence) {
  const target = {
    "linux:x64": { artifact: "linux-x86_64", profile: "linux-ambient", socketBytes: 108 },
    "darwin:arm64": { artifact: "macos-aarch64", profile: "macos-ambient", socketBytes: 104 },
    "win32:x64": { artifact: "windows-x86_64", profile: "windows-ambient", socketBytes: 108 },
  }[`${process.platform}:${process.arch}`];
  if (!target) throw new Error("Installed Patchbay proof requires Linux x86-64, macOS ARM64 or Windows x86-64.");
  const windows = process.platform === "win32";
  const stateParent = windows ? process.env.LOCALAPPDATA : tmpdir();
  if (!stateParent) throw new Error("The installed Windows owner requires LocalAppData.");
  const temporary = mkdtempSync(path.join(stateParent, "cpb-"));
  const state = windows ? path.join(temporary, "s") : temporary;
  const executable = `conduit-${target.artifact}${windows ? ".exe" : ""}`;
  if (Buffer.byteLength(path.join(state, "control.sock")) >= target.socketBytes) {
    throw new Error("The temporary directory is too long for the installed owner socket.");
  }
  const installer = start => windows
    ? execFileSync(path.join(bundle, executable), [
        "host", "service", "install", path.join(bundle, `hosted-${target.artifact}.json`),
        "--state-dir", state, ...(start ? [] : ["--no-start"]),
      ], { encoding: "utf8", timeout: 30_000 })
    : execFileSync("sh", [
    path.join(bundle, `install-${target.artifact}.sh`), "--state-dir", state,
    ...(start ? [] : ["--no-start"]),
  ], {encoding: "utf8", timeout: 30_000});
  installer(false);
  const installation = JSON.parse(readFileSync(path.join(state, "installation.json"), "utf8"));
  const bundleIdentity = installation.release_bundle_sha256;
  expect(bundleIdentity).toMatch(/^sha256:[0-9a-f]{64}$/);
  const product = path.join(state, "releases", bundleIdentity.slice("sha256:".length), executable);
  expect(installation.product_executable).toBe(product);
  const command = (...args) => JSON.parse(execFileSync(product, args, {
    encoding: "utf8", timeout: 15_000, stdio: ["ignore", "pipe", "pipe"],
  }));
  execFileSync(product, ["host", "service", "configure",
    path.join(bundle, `${target.profile}.host.conduit`), "--image",
    path.join(bundle, `${target.profile}.image.json`), "--state-dir", state]);

  const errors = [];
  let service;
  const status = () => command("body", "status", "--state-dir", state, "--json");
  const launchd = process.platform === "darwin";
  const serviceLabel = launchd ? `gui/${process.getuid()}/org.conduit.host` : null;
  const launchAgent = path.join(homedir(), "Library/LaunchAgents/org.conduit.host.plist");
  const launchctl = (...args) => execFileSync("launchctl", args, {encoding: "utf8", timeout: 15_000});
  let ownsLaunchAgent = false;
  let launchPid = null;
  let windowsBoot = null;
  let ownsWindowsTask = false;
  const startService = async ({ foreground = false } = {}) => {
    if (windows && !foreground) {
      ownsWindowsTask = true;
      installer(true);
      const previousBoot = windowsBoot;
      try {
        await expect.poll(() => {
          try {
            const current = command("host", "service", "status", "--state-dir", state, "--json");
            if (!current.boot_id || current.boot_id === previousBoot) return false;
            windowsBoot = current.boot_id;
            return true;
          } catch {
            return false;
          }
        }, { timeout: 90_000, intervals: [2_000] }).toBe(true);
      } catch (error) {
        try {
          const task = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `
            Get-ScheduledTask -TaskName 'ConduitHost-*' -ErrorAction SilentlyContinue |
              Where-Object { $_.Actions.WorkingDirectory -eq $env:CONDUIT_FIXTURE_STATE } |
              ForEach-Object {
                $info = Get-ScheduledTaskInfo -InputObject $_
                [PSCustomObject]@{ State = [string]$_.State; LastTaskResult = $info.LastTaskResult; LastRunTime = $info.LastRunTime }
              } | ConvertTo-Json -Compress
          `], { env: { ...process.env, CONDUIT_FIXTURE_STATE: state }, timeout: 15_000 });
          const marker = JSON.parse(readFileSync(path.join(state, "runtime.json"), "utf8"));
          console.log("Windows restart evidence", task.toString().trim(), {
            previousBoot, markerBoot: marker.boot_id, markerPid: marker.process_id,
          });
        } catch (diagnosticError) {
          console.log("Windows restart evidence unavailable", String(diagnosticError));
        }
        throw error;
      }
      return;
    }
    if (launchd) {
      if (launchPid === null) {
        if (existsSync(launchAgent)) throw new Error("An existing Conduit LaunchAgent occupies this runner.");
        ownsLaunchAgent = true;
        installer(true);
      } else {
        launchctl("kickstart", "-k", serviceLabel);
      }
      const previousPid = launchPid;
      await expect.poll(() => {
        let label;
        try {
          label = launchctl("print", serviceLabel);
        } catch (error) {
          return {launchctl: String(error.stderr ?? error.message).trim()};
        }
        const lifecycle = label.split("\n").map(line => line.trim()).filter(line =>
          /^(?:state|pid|runs|last exit code|last terminating signal) = /.test(line));
        const pid = Number(label.match(/^\s*pid = (\d+)\s*$/m)?.[1]);
        let receiptPid = null;
        try {
          receiptPid = JSON.parse(readFileSync(path.join(state, "runtime.json"), "utf8")).process_id;
        } catch {}
        if (pid > 0 && pid !== previousPid && receiptPid === pid) {
          launchPid = pid;
          return true;
        }
        return {lifecycle, receiptPid, previousPid};
      }, {timeout: 60_000, intervals: [1000]}).toBe(true);
      console.log(`LaunchAgent owns installed service PID ${launchPid}.`);
      return;
    }
    service = spawn(product, ["host", "service", "run", "--state-dir", state], {
      stdio: ["ignore", "ignore", "pipe"],
    });
    service.stderr.on("data", data => errors.push(data.toString()));
    await expect.poll(() => {
      if (service.exitCode !== null) throw new Error(errors.join(""));
      try {
        const receipt = JSON.parse(readFileSync(path.join(state, "runtime.json"), "utf8"));
        return receipt.process_id;
      } catch {
        return null;
      }
    }, { timeout: foreground ? 60_000 : 15_000 }).toBe(service.pid);
  };
  const stopService = async () => {
    if (ownsWindowsTask) {
      execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `
        $ErrorActionPreference = 'Stop'
        Get-ScheduledTask -TaskName 'ConduitHost-*' -ErrorAction SilentlyContinue |
          Where-Object { $_.Actions.WorkingDirectory -eq $env:CONDUIT_FIXTURE_STATE } |
          ForEach-Object {
            Stop-ScheduledTask -InputObject $_
            Unregister-ScheduledTask -InputObject $_ -Confirm:$false
          }
      `], { env: { ...process.env, CONDUIT_FIXTURE_STATE: state }, timeout: 15_000 });
      ownsWindowsTask = false;
      return;
    }
    if (ownsLaunchAgent) {
      try {
        launchctl("bootout", serviceLabel);
      } finally {
        if (existsSync(launchAgent)) unlinkSync(launchAgent);
        ownsLaunchAgent = false;
      }
      return;
    }
    if (service?.exitCode === null && service.signalCode === null) {
      const closed = once(service, "exit");
      service.kill();
      await closed;
    }
  };
  const startPlay = () => command("body", "start", "--state-dir", state, "--maximum-millis", launchd ? "210000" : "120000");
  try {
    await startService();
    const birth = execFileSync(product, ["body", "birth", "--screen-free", "--state-dir", state], {
      encoding: "utf8", timeout: 30_000,
      input: ["focus creche.name", "edit value Installed Commons proof", "activate",
        "focus creche.plot.2", "edit value true", "activate",
        "focus creche.plot.3", "edit value true", "activate",
        "focus creche.birth", "activate", "quit", ""].join("\n"),
    });
    expect(birth).toContain("Body retained by this installed Host:");
    const retained = JSON.parse(readFileSync(path.join(state, "body/workset-sources.json"), "utf8"));
    expect(retained.entries.map(source => source.entry).sort()).toEqual(["ambient-resident", "patchbay"]);
    if (!status().realization?.play?.active_play_id) startPlay();
    await expect.poll(() => status().realization?.play?.active_play_id).toMatch(/^body-play\//);
    const first = status();
    expect(first.biography.body.workset.plots).toHaveLength(2);
    await evidence.attach("first-installed-play", {
      contentType: "application/json",
      body: JSON.stringify({ body: first.biography.body_id, host: first.host.host_id,
        boot: first.host.boot_id, play: first.realization.play.active_play_id, state }),
    });
    if (windows) {
      const marker = JSON.parse(readFileSync(path.join(state, "runtime.json"), "utf8"));
      await stopService();
      await expect.poll(() => {
        try {
          process.kill(marker.process_id, 0);
          return true;
        } catch (error) {
          if (error.code === "ESRCH") return false;
          throw error;
        }
      }, { timeout: 15_000 }).toBe(false);
    } else if (!launchd) {
      await stopService();
    }
    await startService({ foreground: windows });
    await expect.poll(() => {
      if (service && service.exitCode !== null) throw new Error(errors.join(""));
      try {
        return status().schema;
      } catch (error) {
        if (String(error.stderr).includes("retained body biography identity is invalid or stale")) {
          return null;
        }
        throw error;
      }
    }, { timeout: 15_000 }).toBe("conduit.body/owner-truth@1");
    const returned = status();
    expect(returned.biography.body_id).toBe(first.biography.body_id);
    expect(returned.host.host_id).toBe(first.host.host_id);
    expect(returned.host.boot_id).not.toBe(first.host.boot_id);
    const checkedPlot = entry => {
      const source = retained.entries.find(item => item.entry === entry);
      const sourceId = createHash("sha256").update("canonical-source:").update(source.source).digest("hex");
      const plots = first.biography.body.workset.plots.filter(plot => plot.source_document_id === sourceId);
      expect(plots).toHaveLength(1);
      return plots[0].checked_plot_id;
    };
    return { command, state, status, startPlay, stopService, errors, first,
      ambient: checkedPlot("ambient-resident"), patchbay: checkedPlot("patchbay") };
  } catch (error) {
    try { await stopService(); } catch (cleanupError) { errors.push(String(cleanupError)); }
    throw new Error(`Installed Body proof stopped in ${state}. ${errors.join("")}`, { cause: error });
  }
}
