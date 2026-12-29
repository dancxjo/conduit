// Reuse the checked Face realization; this module only owns Show presentation.
import "../handbook/owner-face-component.mjs";

const sequences = new WeakMap();
const visibilityWaits = new WeakMap();
const supportsAction = action => [
  'patchbay/select-plot@1', 'patchbay/edit-subject@1', 'patchbay/change-masks@1',
].includes(action.intent);

export async function renderPatchbayPublication({ observation, root, signal, play, present, storage }) {
  visibilityWaits.get(root)?.();
  const publication = observation?.publication;
  const current = () => play?.state === 'playing' && !signal.aborted && root.isConnected;
  if (!publication || !current()) throw new Error('Patchbay presentation is no longer current');
  let component = root.querySelector('conduit-owner-face');
  let status = root.querySelector('[data-patchbay-status]');
  if (!component || !status) {
    component = root.ownerDocument.createElement('conduit-owner-face');
    status = root.ownerDocument.createElement('p');
    status.dataset.patchbayStatus = '';
    status.setAttribute('role', 'status');
    root.replaceChildren(component, status);
  }
  const invoke = async ({ view, action, arguments: actionArguments }) => {
    if (!current()) return;
    component.disabled = true;
    status.textContent = '';
    try {
      const sequence = (sequences.get(play) ?? 0) + 1;
      sequences.set(play, sequence);
      const accepted = await play.submitPatchbayFaceAction({ view, actionId: action.identity,
        target: action.target, arguments: actionArguments, sequence });
      if (!current()) return;
      const effect = accepted.publication.effect;
      const next = play.refreshPatchbayFace({ body_plan_id: accepted.body_plan_id,
        active_play_id: accepted.active_play_id, show_id: effect.show_id,
        face_id: effect.face_id, face_revision: effect.face_revision });
      await renderPatchbayPublication({ observation: next, root, signal, play, present, storage });
    } catch (error) {
      if (!current()) return;
      status.textContent = `${error.code ?? 'PatchbayRefused'}: ${error.message}`;
      // Re-read authoritative truth; never replay or automatically re-acknowledge.
      try {
        const latest = play.patchbayObservation().publication;
        if (latest) component.show(latest.view, { invoke, supportsAction });
        component.disabled = false;
      } catch (failure) {
        status.textContent += ' Current Face unavailable: ' + failure.message;
        root.replaceChildren(component, status);
        component.hidden = false;
      }
    }
  };
  component.hidden = false;
  let view = publication.view;
  component.show(publication.view, { invoke, supportsAction });
  if (publication.view.show_state === 'prepared') {
    // A retained hidden resident has content, but no acknowledged presentation.
    if (!component.checkVisibility({ visibilityProperty: true })) {
      if (!current()) return;
      const Observer = root.ownerDocument.defaultView?.ResizeObserver;
      if (Observer) {
        const stop = () => {
          observer.disconnect(); signal.removeEventListener('abort', stop);
          if (visibilityWaits.get(root) === stop) visibilityWaits.delete(root);
        };
        const observer = new Observer(() => {
          if (!current()) { stop(); return; }
          if (!component.checkVisibility({ visibilityProperty: true })) return;
          stop(); // One visibility wake, not an acknowledgement retry loop.
          renderPatchbayPublication({ observation: play.patchbayObservation(), root, signal, play, present, storage })
            .catch(error => { if (current()) status.textContent = `${error.code ?? 'PatchbayRefused'}: ${error.message}`; });
        });
        visibilityWaits.set(root, stop);
        signal.addEventListener('abort', stop, { once: true });
        observer.observe(component);
      }
      return;
    }
    if (!current() || !component.isConnected) throw new Error('Patchbay DOM was removed before acknowledgement');
    const effect = publication.effect;
    const shown = play.acknowledgePatchbayFace({ show_id: effect.show_id,
      manifestation_id: effect.manifestation_id, mask_plan_id: effect.mask_plan_id,
      active_play_id: effect.mask_play.active_play_id, placement_id: effect.placement_id,
      face_id: effect.face_id, face_revision: effect.face_revision });
    observation = shown;
    view = shown.publication.view;
    component.show(view, { invoke, supportsAction });
  }
  component.disabled = false;
  if (present && observation.publication.observation && current()) await present({ root, component, view, invoke, storage, signal, observation, status });
}

// Keep number and unit spellings intact. The draft owner checks every submitted field.
export function presentQuantityEntry(parent, initial, submit) {
  const document = parent.ownerDocument;
  const form = document.createElement('form');
  form.className = 'pb-quantity';
  function field(title, hint, text = '') {
    const label = document.createElement('label');
    const input = document.createElement('input');
    label.append(title,input);
    input.placeholder = hint;
    input.value = text;
    input.maxLength = 32768;
    form.append(label);
    return input;
  }
  const value = field('Value',initial && !initial.line ? 'Whole number' : 'e.g. 20.5',initial?.value);
  const unit = field('Unit','e.g. °C or %',initial?.unit);
  const units = document.createElement('div');
  for (const symbol of ['°C','%','m','Hz']) {
    const choice = document.createElement('button');
    choice.type = 'button';
    choice.textContent = symbol;
    choice.onclick = () => { unit.value = symbol; };
    units.append(choice);
  }
  form.append(units);
  const name = !initial && field('Display name','Optional');
  const note = document.createElement('small');
  note.textContent = initial ? (initial.line ? 'Edit this exact literal in the draft.' : 'This mapping accepts whole numbers.') :
    'Decimals use an exact literal and wrapper. Name a display to connect it. Draft only.';
  const action = document.createElement('button');
  action.type = 'submit';
  action.textContent = initial ? 'Update draft' : 'Add to draft';
  form.append(note,action);
  form.onsubmit = event => {
    event.preventDefault();
    if (form.isConnected && !parent.hidden) submit(value.value.trim(),unit.value.trim(),name && name.value);
  };
  parent.append(form);
  value.focus();
}

export function presentDraftSettings(parent, settings, apply) {
  const document = parent.ownerDocument;
  for (const setting of settings) {
    const row = document.createElement('div');
    row.className = 'pb-setting';
    const label = document.createElement('label');
    const input = document.createElement('input');
    label.append(setting.key,input);
    input.setAttribute('aria-label', setting.key);
    input.inputMode = setting.input_mode ?? 'numeric';
    input.maxLength = input.inputMode === 'numeric' ? 21 : 32768;
    input.value = setting.value;
    const submit = document.createElement('button');
    submit.type = 'button';
    submit.textContent = 'Apply';
    submit.onclick = () => apply({kind:'Configure',gear:setting.gear,key:setting.key,value:input.value});
    submit.disabled = true;
    input.oninput = () => { submit.disabled = input.value === setting.value; };
    input.onkeydown = event => {
      event.stopPropagation();
      if (event.key === 'Enter') { event.preventDefault(); submit.click(); }
      if (event.key === 'Escape') { input.value = setting.value; submit.disabled = true; }
    };
    row.append(label,submit);
    parent.append(row);
  }
}

// Expansion lists anonymous expressions first. Keep a declared Quantity by
// its trigger on the canvas without changing the checked graph or Source.
export function quantityLayout(cards) {
  const ordered = cards.slice();
  for (const card of cards) {
    if (!card.after || !cards.includes(card.after)) continue;
    ordered.splice(ordered.indexOf(card),1);
    ordered.splice(ordered.indexOf(card.after)+1,0,card);
  }
  return ordered;
}
