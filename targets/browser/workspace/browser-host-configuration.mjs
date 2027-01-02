const CATALOG_SCHEMA = "conduit.creche/browser-configuration-catalog@1";
const REVIEW_SCHEMA = "conduit.creche/checked-browser-configuration@1";
const encoder = new TextEncoder();
const decoder = new TextDecoder();

export function createBrowserConfigurationOutfitter({ host, faceFor, restoredSelection = null, onChange, onPrepareStem, onLaunchStem }) {
  const catalog = call(host.runtime, "conduit_creche_browser_configuration_catalog");
  requireCatalog(catalog);
  let selected = new Set(restoredSelection?.implementations ?? catalog.defaults);
  let checked = null;
  let diagnostic = null;
  let faceRevision = 0;

  if (restoredSelection) {
    try {
      checked = review(host.runtime, restoredSelection);
      selected = new Set(checked.selected_implementations);
    } catch (error) {
      diagnostic = error instanceof Error ? error.message : String(error);
      selected = new Set([...selected].filter((identity) => catalog.entries.some((entry) => entry.implementation_id === identity)));
    }
  }

  return Object.freeze({
    required: true,
    render(seedReady = false) {
      const root = document.createElement("section");
      root.className = "browser-configuration";
      const face = faceFor(root);
      if (checked) {
        const mode = seedReady ? "stem-ready" : onPrepareStem ? "stem-review" : "review";
        const slot = faceSlot(root, "browser-configuration-review");
        presentView(face, slot.dataset.applicationSlot, mode, null, (event) => {
          if (event.revision !== faceRevision) return;
          if (seedReady) {
            if (event.action === "stem.launch" && event.kind === 1 && event.value.length === 0) onLaunchStem();
          } else if (event.action === "configuration.edit") {
            checked = null;
            onChange();
          } else if (onPrepareStem && event.action === "stem.prepare" && event.kind === 1 && event.value.length === 0) {
            onPrepareStem(selection());
          }
        });
        return root;
      }
      const groups = [...new Set(catalog.entries.map((entry) => entry.group))];
      const actionsSlot = faceSlot(root, "browser-configuration-actions");
      presentView(face, actionsSlot.dataset.applicationSlot, "actions", null, (event) => {
        const presets = new Map([
          ["configuration.preset.minimal", ["browser/dom@1", "browser/dom-face@1"]],
          ["configuration.preset.interactive", catalog.defaults],
          ["configuration.preset.custom", [...selected]],
        ]);
        if (presets.has(event.action)) {
          selected = new Set(presets.get(event.action));
          checked = null;
          diagnostic = null;
          onChange();
        } else if (event.action === "configuration.review") {
          try { checked = review(host.runtime, selection()); diagnostic = null; }
          catch (error) { diagnostic = error instanceof Error ? error.message : String(error); }
          onChange();
        }
      });
      groups.forEach((group, index) => {
        const groupSlot = faceSlot(root, `browser-configuration-group-${index}`);
        presentView(face, groupSlot.dataset.applicationSlot, "group", group, (event) => {
          const match = /^implementation\.change-(\d+)$/u.exec(event.action);
          const entry = match ? catalog.entries[Number(match[1])] : null;
          if (!entry) throw new Error("browser configuration event is not admitted");
          if (decoder.decode(event.value) === "true") selected.add(entry.implementation_id);
          else selected.delete(entry.implementation_id);
          diagnostic = null;
          onChange();
        });
      });
      return root;

      function presentView(view, slot, mode, group, onEvent) {
        const request = encoder.encode(JSON.stringify({
          revision: ++faceRevision,
          mode,
          catalog_generation: checked?.catalog_generation ?? catalog.generation,
          implementations: [...selected].sort(),
          group,
          diagnostic: mode === "actions" ? diagnostic : null,
        }));
        if (request.length > host.runtime.conduit_creche_input_capacity()) {
          throw new Error("browser configuration face request exceeds its bound");
        }
        new Uint8Array(host.runtime.memory.buffer, host.runtime.conduit_creche_input_ptr(), request.length).set(request);
        const code = host.runtime.conduit_creche_browser_configuration_view(request.length);
        if (code < 0) {
          throw outputError(host.runtime, "browser configuration face", code);
        }
        const encodedView = new Uint8Array(
          host.runtime.memory.buffer,
          host.runtime.conduit_creche_output_ptr(),
          host.runtime.conduit_creche_output_len(),
        ).slice();
        view.present(slot, encodedView, { onEvent(event) {
          view.nextEvent(slot);
          onEvent(event);
        } });
      }
    },
    checked: () => checked,
    selection,
  });

  function selection() {
    return Object.freeze({
      catalog_generation: restoredSelection?.catalog_generation ?? catalog.generation,
      implementations: Object.freeze([...selected].sort()),
    });
  }
}

function faceSlot(root, identity) {
  const slot = root.ownerDocument.createElement("div");
  slot.dataset.applicationSlot = identity;
  root.append(slot);
  return slot;
}

export function prepareCheckedBrowserSpore({ host, checked, selection, imageDigest, nowMillis, entropy }) {
  if (!checked || checked.schema !== REVIEW_SCHEMA) throw new TypeError("checked browser configuration is required");
  const digest = encoder.encode(imageDigest);
  const selectionBytes = encoder.encode(JSON.stringify(selection));
  const input = new Uint8Array(host.runtime.memory.buffer, host.runtime.conduit_creche_input_ptr(), 32 + digest.length + selectionBytes.length);
  input.set(entropy);
  input.set(digest, 32);
  input.set(selectionBytes, 32 + digest.length);
  const code = host.runtime.conduit_creche_prepare_selected_browser_spore(digest.length, selectionBytes.length, BigInt(nowMillis));
  if (code < 0) throw outputError(host.runtime, "browser configuration handoff", code);
  const prepared = readOutput(host.runtime);
  if (prepared.browser_configuration_id !== checked.configuration_id
    || prepared.browser_profile_id !== checked.profile_id
    || prepared.browser_configuration_source !== checked.canonical_source) {
    throw new Error("browser make did not consume the exact reviewed configuration");
  }
  return prepared;
}

function review(runtime, selection) {
  const bytes = encoder.encode(JSON.stringify(selection));
  const input = new Uint8Array(runtime.memory.buffer, runtime.conduit_creche_input_ptr(), bytes.length);
  input.set(bytes);
  const code = runtime.conduit_creche_review_browser_configuration(bytes.length);
  if (code < 0) throw outputError(runtime, "browser Host configuration review", code);
  const value = readOutput(runtime);
  if (value.schema !== REVIEW_SCHEMA) throw new TypeError("browser Host review schema is incompatible");
  return Object.freeze(value);
}

function requireCatalog(catalog) {
  if (catalog?.schema !== CATALOG_SCHEMA || !Number.isSafeInteger(catalog.generation)
    || !Array.isArray(catalog.entries) || !Array.isArray(catalog.defaults)) {
    throw new TypeError("browser configuration catalog contract is incomplete");
  }
}

function call(runtime, name) {
  const code = runtime[name]();
  if (code < 0) throw outputError(runtime, name, code);
  return readOutput(runtime);
}

function readOutput(runtime) {
  return JSON.parse(decoder.decode(new Uint8Array(runtime.memory.buffer, runtime.conduit_creche_output_ptr(), runtime.conduit_creche_output_len())));
}

function outputError(runtime, operation, code) {
  let message = `${operation} refused (${code})`;
  try { message = readOutput(runtime).message ?? message; } catch {}
  return new Error(message);
}

// Output review is ephemeral. No grant, permission flag or AudioContext is
// serialized into the Body. Each Wake must acquire its own output again.
const scope = 'buffered-output';
const demand = plot => plot.required_kinds.includes('audio/buffered-continuous-play');
const validity = 60_000;

async function checkSpeaker(event) {
  if (!event?.isTrusted || !navigator.userActivation?.isActive) {
    throw new Error('Speaker output needs a current user gesture.');
  }
  if (typeof AudioContext !== 'function') throw new Error('Browser audio output is unavailable.');
  // Confirm actual device acquisition without scheduling a sound. Browser
  // policy can leave resume pending instead of rejecting the request.
  let context, timer;
  try {
    context = new AudioContext();
    if (context.state === 'suspended') await Promise.race([
      context.resume(),
      new Promise((_, reject) => { timer = setTimeout(() => reject(new Error('Activation expired')), 3000); }),
    ]);
    if (context.state !== 'running') throw new Error('Speaker unavailable');
  } catch {
    throw new Error('Browser denied speaker output or activation expired. Check audio settings and try again.');
  } finally {
    clearTimeout(timer);
    if (context && context.state !== 'closed') await context.close();
  }
}

export function birthOutput(section, host, refresh) {
  let selection, grant, expiry, generation = 0;
  const reason = section.querySelector('p');
  const [allow, decline] = section.querySelectorAll('button');
  function reset() {
    generation++;
    clearTimeout(expiry);
    grant = null;
    allow.disabled = false;
  }
  function explain(message) {
    reason.textContent = message + ' Allow only buffered speaker playback and drain for these selections on this browser for one minute. No microphone. Wake asks again. You can also uncheck the Plot.';
  }
  allow.addEventListener('click', async event => {
    reset();
    const attempt = generation;
    allow.disabled = true;
    try {
      await checkSpeaker(event);
      if (generation !== attempt || !section.isConnected) return;
      grant = { host_id: host.hostId, boot_id: host.bootId, scope, until: performance.now() + validity };
      reason.textContent = 'Speaker output checked for this selection. Birth within one minute or allow again. Wake asks separately.';
      expiry = setTimeout(() => {
        if (generation !== attempt || !section.isConnected || section.closest('[hidden]')) return;
        reset();
        explain('Output consent expired.');
        refresh();
      }, validity);
    } catch (error) {
      if (generation !== attempt) return;
      explain(error.message);
    } finally {
      if (generation === attempt && section.isConnected) {
        allow.disabled = false;
        refresh();
      }
    }
  });
  decline.addEventListener('click', () => {
    reset();
    explain('Speaker output declined.');
    refresh();
  });
  return plots => {
    const key = JSON.stringify(plots.map(p => [p.source_document_id, p.checked_plot_id]));
    if (selection !== key) {
      reset();
      selection = key;
      const sources = plots.filter(demand);
      section.hidden = !sources.length;
      if (sources.length) explain(sources.map(p => p.title).join(', ') + ' needs audio output.');
    }
    if (!grant) return null;
    if (grant.host_id !== host.hostId || grant.boot_id !== host.bootId || performance.now() >= grant.until) {
      reset();
      explain('Output consent expired or belongs to a different browser session.');
      return null;
    }
    return { host_id: grant.host_id, boot_id: grant.boot_id, scope };
  };
}

export function workspaceWake(button, guidance, session, inventory, owner) {
  const requiresOutput = body => body?.initial_plots.some(id => inventory.plots.some(p =>
    p.source_document_id === id.source_document_id && p.checked_plot_id === id.checked_plot_id && demand(p)));
  let checking = false;
  function label(body) {
    button.lastChild.textContent = requiresOutput(body) ? 'Allow speaker output and wake body' : 'wake body';
  }
  async function wake(legacy, event, provider) {
    const body = session.current();
    if (!requiresOutput(body)) return owner()?.wake(legacy, provider);
    if (checking) return;
    label(body);
    if (!event) {
      guidance.textContent = 'Speaker output needs your consent for this Wake. Choose Allow speaker output and wake body.';
      return;
    }
    checking = true;
    try {
      await checkSpeaker(event);
      const current = session.current();
      if (body.body_id !== current?.body_id || body.workload_revision !== current.workload_revision
          || body.host_id !== current.host_id || body.boot_id !== current.boot_id) {
        throw new Error('The workset or browser session changed. Review it before allowing output.');
      }
      await owner().wake(scope, provider);
    } catch (error) {
      guidance.textContent = error.message;
    } finally {
      checking = false;
    }
  }
  return { label, wake };
}
