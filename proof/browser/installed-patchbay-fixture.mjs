import { expect } from "@playwright/test";
import { execFile, execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdtempSync, readFileSync, unlinkSync } from "node:fs";
import { createConnection } from "node:net";
import { homedir, tmpdir } from "node:os";
import path from "node:path";

export async function installPatchbayBody(bundle, evidence) {
  const target = {
    "linux:x64": { artifact: "linux-x86_64", profile: "linux-ambient", socketBytes: 108 },
    "darwin:arm64": { artifact: "macos-aarch64", profile: "macos-ambient", socketBytes: 104 },
  }[`${process.platform}:${process.arch}`];
  if (!target) throw new Error("Installed Patchbay proof requires Linux x86-64 or macOS ARM64.");
  const state = mkdtempSync(path.join(tmpdir(), "cpb-"));
  if (Buffer.byteLength(path.join(state, "control.sock")) >= target.socketBytes) {
    throw new Error("The temporary directory is too long for the installed owner socket.");
  }
  const installer = start => execFileSync("sh", [
    path.join(bundle, `install-${target.artifact}.sh`), "--state-dir", state,
    ...(start ? [] : ["--no-start"]),
  ], {encoding: "utf8", timeout: 30_000});
  installer(false);
  const installation = JSON.parse(readFileSync(path.join(state, "installation.json"), "utf8"));
  const bundleIdentity = installation.release_bundle_sha256;
  expect(bundleIdentity).toMatch(/^sha256:[0-9a-f]{64}$/);
  const product = path.join(state, "releases", bundleIdentity.slice("sha256:".length), `conduit-${target.artifact}`);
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
  const startService = async () => {
    if (launchd) {
      if (launchPid === null) {
        if (existsSync(launchAgent)) throw new Error("An existing Conduit LaunchAgent occupies this runner.");
        ownsLaunchAgent = true;
        installer(true);
      } else {
        launchctl("kickstart", "-k", serviceLabel);
      }
      const previousPid = launchPid;
      let observedPid = null;
      try {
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
          if (pid > 0) observedPid = pid;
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
      } catch (error) {
        if (observedPid !== null) {
          const sample = path.join(state, "launchd-startup.sample");
          try {
            execFileSync("/usr/bin/sample", [String(observedPid), "1", "1", "-file", sample], {
              timeout: 8_000,
            });
            await evidence.attach("launchd-startup-sample", {path: sample, contentType: "text/plain"});
          } catch (sampleError) {
            errors.push(`Launchd sample unavailable: ${String(sampleError.stderr ?? sampleError.message)}`);
          }
        }
        throw error;
      }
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
    }, { timeout: 15_000 }).toBe(service.pid);
  };
  const stopService = async () => {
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
  const startPlay = () => command("body", "start", "--state-dir", state, "--maximum-millis", "210000");
  try {
    await startService();
    const controlSocket = existsSync(path.join(state, "control.sock"));
    console.log(`Installed owner readiness: control socket present=${controlSocket}`);
    const statusStarted = Date.now();
    try {
      status();
      console.log(`Read-only Body status replied in ${Date.now() - statusStarted} ms.`);
    } catch (error) {
      console.log(`Read-only Body status refused in ${Date.now() - statusStarted} ms: ${String(error.stderr ?? error.message)}`);
    }
    await new Promise((resolve) => {
      const started = Date.now();
      const socket = createConnection({ path: path.join(state, "control.sock"), allowHalfOpen: true });
      const chunks = [];
      let size = 0;
      let connected = false;
      socket.setTimeout(4_000, () => socket.destroy(new Error("read-only diagnostic deadline")));
      socket.on("connect", () => {
        connected = true;
        const token = readFileSync(path.join(state, "control.token"));
        const request = JSON.stringify({ kind: "body-inspect", protocol: 1, token: [...token] });
        token.fill(0);
        socket.end(request);
      });
      socket.on("data", chunk => {
        size += chunk.length;
        if (size > 2 * 1024 * 1024) socket.destroy(new Error("diagnostic response exceeded bound"));
        else chunks.push(chunk);
      });
      socket.on("error", error => console.log(`Node AF_UNIX connected=${connected}, failure=${error.code ?? error.message}`));
      socket.on("end", () => {
        const reply = size ? JSON.parse(Buffer.concat(chunks).toString("utf8")) : {};
        console.log(`Node AF_UNIX reply kind=${reply.kind ?? "absent"}, code=${reply.code ?? "none"}, elapsed=${Date.now() - started} ms`);
      });
      socket.on("close", resolve);
    });
    const birthStarted = Date.now();
    const birth = await new Promise((resolve, reject) => {
      const child = execFile(product, ["body", "birth", "--screen-free", "--state-dir", state], {
        encoding: "utf8", timeout: 30_000,
      }, (error, stdout, stderr) => {
        console.log(`Birth process ended in ${Date.now() - birthStarted} ms. stdout bytes=${Buffer.byteLength(stdout)}`);
        const diagnostics = stderr.split("\n").filter(line =>
          /^local control diagnostic: (?:connect|set write timeout|write request|shutdown write|set read timeout|read reply):/.test(line));
        for (const line of diagnostics) console.log(line);
        if (error) {
          error.stdout = stdout;
          error.stderr = stderr;
          reject(error);
        } else {
          resolve(stdout);
        }
      });
      child.stdin.on("error", reject);
      child.stdin.end(["focus creche.name", "edit value Installed Commons proof", "activate",
        "focus creche.plot.2", "edit value true", "activate",
        "focus creche.plot.3", "edit value true", "activate",
        "focus creche.birth", "activate", "quit", ""].join("\n"));
    });
    expect(birth).toContain("Body retained by this installed Host:");
    const workset = path.join(state, "body/workset-sources.json");
    if (!existsSync(workset)) {
      throw Object.assign(new Error("Birth exited without retaining its selected workset"), {stdout: birth});
    }
    const retained = JSON.parse(readFileSync(workset, "utf8"));
    expect(retained.entries.map(source => source.entry)).toEqual(["ambient-resident", "patchbay"]);
    const beforeWake = status();
    if (!beforeWake.realization?.play?.active_play_id) {
      const requested = startPlay();
      console.log(`Installed Wake request accepted: ${requested.schema} ${requested.play_state}`);
    }
    try {
      await expect.poll(() => status().realization?.play?.active_play_id ?? "", {
        timeout: 20_000,
      }).toMatch(/^body-play\//);
    } catch (error) {
      const found = status();
      console.log(`Installed Wake truth: ${JSON.stringify({
        schema: found.schema,
        state: found.biography?.body?.state ?? null,
        realization: Object.keys(found.realization ?? {}),
        play: Object.keys(found.realization?.play ?? {}),
        refusal: found.realization?.refusal?.code ?? null,
      })}`);
      throw error;
    }
    const first = status();
    expect(first.biography.body.workset.plots).toHaveLength(2);
    await evidence.attach("first-installed-play", {
      contentType: "application/json",
      body: JSON.stringify({ body: first.biography.body_id, host: first.host.host_id,
        boot: first.host.boot_id, play: first.realization.play.active_play_id, state }),
    });
    if (!launchd) await stopService();
    await startService();
    await expect.poll(() => {
      if (!launchd && service.exitCode !== null) throw new Error(errors.join(""));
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
    const [ambient, patchbay] = first.biography.body.workset.plots;
    return { command, state, status, startPlay, stopService, errors, first,
      ambient: ambient.checked_plot_id, patchbay: patchbay.checked_plot_id };
  } catch (error) {
    try { await stopService(); } catch (cleanupError) { errors.push(String(cleanupError)); }
    const retention = ["body/owner-transaction.json", "body/workset-sources.json"]
      .map(file => `${file}=${existsSync(path.join(state, file))}`).join(" ");
    const birthOutput = String(error.stdout ?? "");
    throw new Error(
      `Installed Body proof stopped in ${state}. ${retention} ` +
      `Birth transcript bytes=${Buffer.byteLength(birthOutput)}. ${errors.join("")}`,
      { cause: error },
    );
  }
}
