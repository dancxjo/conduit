import { decodeVisualLook } from "../host/assets/application-look.mjs";
import { decorate, iconForRole, iconForIntent } from "./owner-face-icons.mjs";
// A reusable browser realization of the checked owner Face. The SDK owns the
// Mask Plan, Play, Show acknowledgement and typed return route; this element
// owns only native controls and appearance.
const encoder = new TextEncoder();
const argumentValidity = (value, maximum, minimum = 0) => !value.isWellFormed() ? 'Use valid Unicode text.'
  : encoder.encode(value).length < minimum ? `Use at least ${minimum} UTF-8 bytes.`
  : encoder.encode(value).length > maximum ? `Use at most ${maximum} UTF-8 bytes.` : '';
const exactChoiceLabel = value => JSON.stringify(value).replace(/[\s\u007f]/gu,
  character => `\\u${character.charCodeAt(0).toString(16).padStart(4, '0')}`);
const faceNode = (tag, text, className) => {
  const node = document.createElement(tag);
  node.textContent = text;
  if (className) node.className = className;
  return node;
};

import { ownerFacePointerReachable } from "./owner-face-pointer.mjs";

// Project supplied wording; never look up membership or choose between Bodies.
export function presentedBodySubject(subjects) {
  const bodies = subjects.filter(subject => subject.role === 'Body');
  if (bodies.length !== 1) return;
  const body = bodies[0];
  if (typeof body.name !== 'string' || !body.name.trim()
    || ![undefined, 'Primary', 'Context'].includes(body.disclosure)) return;
  return body;
}

export class OwnerFacePresentation {
  #element;
  #surface;
  #invoke;
  #projectCollections;
  #supportsAction = () => true;
  #disabled = true;
  #dispatched = false;
  #pendingFocus;
  #render;
  #layoutObserver;
  constructor(element, surface) {
    this.#element = element;
    this.#surface = surface;
    this.#surface.addEventListener('focusin', event => {
      const control = event.target;
      if (!control.dataset.ownerFocus) return;
      const visibleControl = control.matches('input[type=radio]') ? control.closest('label') : control;
      if (!this.#reachable(control, visibleControl)) return;
      // Native focus can begin a CSS smooth scroll. Enter may arrive before
      // that scroll exposes the control, so settle its ordinary focus path
      // before activation checks the current pointer geometry. Occlusion and
      // interaction authority are still checked independently at dispatch.
      visibleControl.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
    });
  }
  retire() {
    this.#layoutObserver?.disconnect();
    // A removed surface no longer owns an active encounter. Reattachment or
    // re-enabling controls must not revive its old event-to-action bindings.
    this.#render = undefined;
    this.#dispatched = true;
    this.disabled = true;
    this.busy = false;
    this.#pendingFocus = undefined;
  }
  // The owner supplies actual pending Face work independently of input agency.
  set busy(value) {
    this.#element.setAttribute('aria-busy', String(Boolean(value)));
  }
  set disabled(value) {
    const focused = value ? this.#focusedState() : undefined;
    if (focused) this.#pendingFocus = focused;
    this.#disabled = Boolean(value);
    for (const control of this.#surface.querySelectorAll('button, input, select, textarea')) {
      control.disabled = this.#disabled || control.dataset.unavailable === 'true';
    }
  }
  #focusedState() {
    const control = this.#element.shadowRoot.activeElement;
    if (!control?.dataset.ownerFocus) return;
    return { key: control.dataset.ownerFocus, value: control.value,
      start: control.selectionStart, end: control.selectionEnd, direction: control.selectionDirection };
  }
  #ready(view, action, render) {
    return render === this.#render && !this.#disabled && view.show_state === 'available'
      && view.interactions_admitted === true && action.availability === 'available'
      && this.#supportsAction(action);
  }
  #reachable(control, visibleControl = control) {
    // Native focus/activation requires a visible, enabled control. This is a
    // renderer guard; the SDK and owner still check interaction authority.
    if (!this.#element.isConnected || control.matches(':disabled')) return false;
    // Inertness follows the composed tree, including slotted content and
    // ancestors outside this element's shadow root. It does not hide boxes.
    for (let node = control; node; node = node.assignedSlot ?? node.parentElement ?? node.getRootNode().host) {
      if (node.inert || node.hidden) return false;
    }
    // Custom radio inputs are transparent inside their visible native label.
    if (!control.checkVisibility({ visibilityProperty: true })
      || !visibleControl.checkVisibility({ visibilityProperty: true, opacityProperty: true })) return false;
    const bounds = visibleControl.getBoundingClientRect();
    return bounds.width > 0 && bounds.height > 0
      && ownerFacePointerReachable(visibleControl, { allowDeferred: true });
  }
  #canActivate(control, visibleControl = control) {
    return this.#reachable(control, visibleControl) && ownerFacePointerReachable(visibleControl);
  }
  show(view, { invoke, projectCollections = () => ({ collections: [], placed: new Set() }),
    supportsAction = () => true } = {}) {
    const focusState = this.#focusedState() ?? this.#pendingFocus;
    const focusedKey = focusState?.key;
    const disclosures = new Map();
    if (this.#render && typeof view.body_id === 'string' && view.body_id) {
      for (const node of this.#surface.querySelectorAll('details[data-owner-disclosure]')) {
        disclosures.set(node.dataset.ownerDisclosure, node.open);
      }
    }
    const localDetails = (subject, kind, label) => {
      const details = document.createElement('details');
      const key = JSON.stringify([view.body_id, 'details', subject, kind]);
      details.dataset.ownerDisclosure = key;
      details.open = disclosures.get(key) ?? false;
      const summary = decorate(faceNode('summary', label), { facts: 'Status', completed: 'Confirm',
        'body-menu': 'Body', inspection: 'Inspect', relationships: 'Line',
        'secondary-actions': 'Plan' }[kind]);
      summary.dataset.ownerFocus = key;
      details.append(summary);
      return details;
    };
    const drafts = new Map();
    // Temporary refresh/preparation disables controls without submitting them.
    // A dispatched or disconnected encounter starts with fresh input.
    if (!this.#dispatched && typeof view.body_id === 'string' && view.body_id) {
      for (const input of this.#surface.querySelectorAll('[data-owner-draft]')) {
        if (input.dataset.unavailable !== 'true') drafts.set(input.dataset.ownerDraft, input.value);
      }
    }
    const render = this.#render = {};
    this.#dispatched = false;
    // Host attributes cannot be set while constructing an autonomous custom element.
    if (!this.#element.hasAttribute('aria-busy')) this.busy = false;
    this.#invoke = invoke;
    this.#projectCollections = projectCollections;
    this.#supportsAction = supportsAction;
    this.#disabled = view.show_state !== 'available' || view.interactions_admitted !== true;

    this.#layoutObserver?.disconnect();
    const component = view.component;
    const expression = component?.expression?.expression;
    for (const key of ['componentLook', 'componentExpression', 'componentDensity', 'componentPalette', 'componentTypography', 'componentFallback', 'componentColumns']) delete this.#element.dataset[key];
    for (const key of ['--face-columns', '--face-gutter', '--face-text-scale']) this.#element.style.removeProperty(key);
    for (const key of [...this.#element.style]) if (key.startsWith('--look-')) this.#element.style.removeProperty(key);
    if (component?.selected_look) {
      const look = decodeVisualLook(component.selected_look.canonical_value);
      this.#element.dataset.componentLook = look.identity;
      for (const [role, value] of Object.entries(look.tokens)) this.#element.style.setProperty(`--look-${role}`, value);
    }
    if (component && expression) {
      this.#element.dataset.componentExpression = expression.identity;
      this.#element.dataset.componentDensity = expression.density;
      this.#element.dataset.componentPalette = expression.palette;
      this.#element.dataset.componentTypography = expression.typography;
      this.#element.dataset.componentFallback = component.fallback ?? '';
      this.#element.style.setProperty('--face-text-scale', String(expression.text_scale_percent / 100));
      this.#element.style.setProperty('--face-gutter', `${component.gutter}px`);
      const reflow = () => {
        const width = this.#element.getBoundingClientRect().width;
        const available = Math.max(0, width - 2 * component.gutter);
        const columns = !component.fallback && available >= component.reflow_width ? component.maximum_columns : 1;
        this.#element.style.setProperty('--face-columns', String(columns));
        this.#element.dataset.componentColumns = String(columns);
      };
      reflow();
      if (globalThis.ResizeObserver) {
        this.#layoutObserver = new ResizeObserver(reflow);
        this.#layoutObserver.observe(this.#element);
      }
    }
    const bindRegion = (node, subject) => {
      if (!component) return;
      const subjectIndex = view.subjects.findIndex(candidate => candidate.identity === subject.identity);
      const region = component.subject_regions[subjectIndex];
      if (region !== null && region !== undefined) {
        node.dataset.componentRegion = String(region);
        node.dataset.componentGroup = String(component.groups[region]);
      } else node.dataset.componentFallback = 'unmatched';
    };
    const names = new Map(view.subjects.map(subject => [subject.identity, subject.name]));
    const documentNode = faceNode('article', '', 'owner-face-document');
    documentNode.setAttribute('part', 'document');
    const { collections, placed } = this.#projectCollections(view);
    const renderedActions = new Set();
    const actionReady = action => this.#ready(view, action, render);
    const actionControl = (action, itemName) => {
      renderedActions.add(action.identity);
      const control = document.createElement('form');
      control.setAttribute('part', 'action');
      control.dataset.ownerAction = action.identity;
      if (!itemName && Array.isArray(action.arguments) && action.arguments.length) control.append(faceNode('h5', action.name));
      const inputs = [];
      const composing = new Set();
      const argumentCount = Array.isArray(action.arguments) ? action.arguments.length : 0;
      const argumentNames = new Set();
      let supported = Array.isArray(action.arguments) && argumentCount <= 64
        && Array.from(action.arguments).every(argument => {
          if (typeof argument?.name !== 'string' || !argument.name.trim() || argumentNames.has(argument.name)
            || typeof argument.value_name !== 'string' || !argument.value_name.trim()) return false;
          argumentNames.add(argument.name);
          return true;
        });
      for (const argument of supported ? action.arguments : []) {
        if (!argument || !Number.isSafeInteger(argument.maximum_bytes)
          || argument.maximum_bytes < 0 || argument.maximum_bytes > 4096
          || !Number.isSafeInteger(argument.minimum_bytes ?? 0)
          || (argument.minimum_bytes ?? 0) < 0 || (argument.minimum_bytes ?? 0) > argument.maximum_bytes) {
          supported = false;
          continue;
        }
        const label = faceNode('label', argument.value_name);
        let input;
        if (Array.isArray(argument.choices) && argument.choices.length) {
          if (argument.choices.length > 64 || new Set(argument.choices).size !== argument.choices.length
            || Array.from(argument.choices).some(choice => typeof choice !== 'string' || choice === ''
              || argumentValidity(choice, argument.maximum_bytes, argument.minimum_bytes ?? 0))) {
            supported = false;
            continue;
          }
          const escapeChoices = argument.choices.some(choice => /^\s|\s$|\s{2}|[^\S ]|[\u0000-\u001f\u007f]/u.test(choice));
          input = document.createElement('select');
          const prompt = document.createElement('option');
          prompt.value = ''; prompt.textContent = 'Choose an option';
          input.append(prompt);
          for (const choice of argument.choices) {
            const option = document.createElement('option');
            option.value = choice; option.textContent = escapeChoices ? exactChoiceLabel(choice) : choice;
            input.append(option);
          }
          input.required = true;
        } else if (Array.isArray(argument.choices) && argument.value_kind === 'value/text') {
          input = document.createElement(typeof argument.current_value === 'string' ? 'textarea' : 'input');
          if (input.tagName === 'TEXTAREA') input.rows = 4;
          else input.type = 'text';
          input.maxLength = argument.maximum_bytes;
          if (typeof argument.current_value === 'string' && !argumentValidity(argument.current_value, argument.maximum_bytes, argument.minimum_bytes ?? 0)) input.value = argument.current_value;
          input.required = (argument.minimum_bytes ?? 0) > 0;
          input.addEventListener('input', () => input.setCustomValidity(
            argumentValidity(input.value, argument.maximum_bytes, argument.minimum_bytes ?? 0)));
        } else {
          supported = false;
          continue;
        }
        input.addEventListener('compositionstart', () => composing.add(input));
        input.addEventListener('compositionend', () => composing.delete(input));
        label.setAttribute('part', 'label');
        input.setAttribute('part', 'input');
        input.setAttribute('aria-label', argument.value_name);
        input.dataset.ownerFocus = JSON.stringify([view.body_id, action.identity, action.target, 'argument', argument.name]);
        input.dataset.unavailable = String(action.availability !== 'available' || !this.#supportsAction(action));
        input.dataset.ownerDraft = JSON.stringify([view.body_id, action.identity, action.target, argument]);
        const draft = drafts.get(input.dataset.ownerDraft);
        if (draft !== undefined && input.dataset.unavailable !== 'true'
          && (argument.choices.length ? argument.choices.includes(draft)
            : encoder.encode(draft).length <= argument.maximum_bytes)) input.value = draft;
        label.append(input);
        control.append(label);
        inputs.push({ name: argument.name, input, argument });
      }
      const button = faceNode('button', action.name);
      if (itemName) button.setAttribute('aria-label', `${action.name} ${itemName}`);
      decorate(button, iconForIntent(action.intent));
      button.setAttribute('part', 'button');
      button.type = 'submit';
      button.dataset.ownerFocus = JSON.stringify([view.body_id, action.identity, action.target, 'submit']);
      button.disabled = !actionReady(action) || !supported || inputs.length !== argumentCount;
      button.dataset.unavailable = String(action.availability !== 'available' || !this.#supportsAction(action)
        || !supported || inputs.length !== argumentCount);
      control.append(button);
      if (button.disabled) control.append(faceNode('p', !this.#supportsAction(action)
        ? 'This action is unavailable in this view.' : action.explanation ??
        (supported && inputs.length === argumentCount
          ? action.availability === 'available' ? 'View only. Actions are not enabled in this view.'
            : 'This owner action is unavailable.'
          : 'This input has no supported browser form.')));
      control.addEventListener('submit', async event => {
        event.preventDefault();
        if (!this.#canActivate(button) || !this.#ready(view, action, render) || !this.#invoke
          || !supported || inputs.length !== argumentCount || composing.size) return;
        // A submit event can be synthetic, and script can change values without
        // firing input events. Recheck the admitted argument domain here.
        for (const { input, argument } of inputs) {
          if (!this.#reachable(input)) return;
          if (argument.choices.length) {
            if (!argument.choices.includes(input.value)) return;
          }
          input.setCustomValidity(argumentValidity(input.value, argument.maximum_bytes, argument.minimum_bytes ?? 0));
          if (!input.checkValidity()) return;
        }
        this.#dispatched = true;
        this.disabled = true;
        await this.#invoke({ view, action, arguments: inputs.map(({ name, input }) => ({ name, value: input.value })) });
      });
      return control;
    };
    const renderSubject = subject => {
      const node = document.createElement(subject.role === 'Body' || subject.role === 'Plot' ? 'article' : 'section');
      node.className = 'owner-face-subject';
      node.setAttribute('part', 'subject');
      node.dataset.faceRole = subject.role;
      bindRegion(node, subject);
      const roleLabel = faceNode('span', subject.semantic_role ?? subject.role, 'owner-face-role');
      roleLabel.hidden = Boolean(component?.selected_look) && !subject.semantic_role
        && ['Info', 'Collection', 'Status', 'Item'].includes(subject.role);
      node.append(roleLabel);
      const heading = decorate(faceNode('h4', subject.name), iconForRole(subject.role));
      heading.dataset.textPurpose = ['Document', 'Body', 'Host'].includes(subject.role) ? 'Title' : 'Heading';
      node.append(heading);
      for (const text of subject.text) node.append(faceNode('p', text));
      const series = ownerFaceSeries(subject.quantity_series, subject.name);
      if (series) node.append(series);
      if (subject.values?.length) {
        const values = document.createElement('dl');
        for (const value of subject.values) {
          const output = faceNode('dd', value.text, 'owner-face-value');
          output.setAttribute('part', 'value');
          values.append(faceNode('dt', value.name), output);
        }
        node.append(values);
      }
      const flags = Array.isArray(subject.flags) ? subject.flags.filter(flag =>
        typeof flag?.name === 'string' && typeof flag.value === 'boolean') : [];
      if (subject.properties.length || flags.length) {
        const details = localDetails(subject.identity, 'facts', 'Exact facts');
        const list = document.createElement('ul');
        for (const property of subject.properties) {
          const item = document.createElement('li'); item.textContent = property; list.append(item);
        }
        for (const flag of flags) list.append(faceNode('li', `${flag.name}: ${flag.value}`));
        details.append(list); node.append(details);
      }
      for (const action of view.actions.filter(action => action.target === subject.identity
        && action.disclosure === 'CurrentAction')) node.append(actionControl(action));
      placed.add(subject.identity);
      return node;
    };
    for (const { collection, open, completed, count } of collections) {
      const section = document.createElement('section');
      section.className = 'owner-face-collection';
      bindRegion(section, collection);
      section.setAttribute('part', 'collection');
      section.append(decorate(faceNode('h4', collection.name), iconForRole(collection.role)));
      for (const text of collection.text) section.append(faceNode('p', text));
      section.append(faceNode('p', count, 'owner-face-collection-count'));
      const openList = document.createElement('ol');
      openList.className = 'owner-face-items';
      openList.setAttribute('aria-label', `Things left in ${collection.name}`);
      for (const item of open) {
        const row = document.createElement('li');
        bindRegion(row, item);
        row.append(faceNode('span', item.name, 'owner-face-item-name'));
        for (const action of view.actions.filter(action => action.target === item.identity
          && actionReady(action) && action.disclosure === 'CurrentAction')) {
          row.append(actionControl(action, item.name));
        }
        openList.append(row);
      }
      if (open.length) section.append(openList);
      else section.append(decorate(faceNode('p', 'Nothing left to do.', 'owner-face-empty'), 'Confirm'));
      if (completed.length) {
        const details = localDetails(collection.identity, 'completed',
          `Show ${completed.length} completed ${completed.length === 1 ? 'item' : 'items'}`);
        details.className = 'owner-face-completed';
        const completedList = document.createElement('ol');
        completedList.className = 'owner-face-items';
        completedList.setAttribute('aria-label', `Completed items in ${collection.name}`);
        for (const item of completed) {
          const row = document.createElement('li');
          bindRegion(row, item);
          row.append(faceNode('span', item.name, 'owner-face-item-name'));
          for (const action of view.actions.filter(action => action.target === item.identity
            && actionReady(action) && action.disclosure === 'CurrentAction')) {
            row.append(actionControl(action, item.name));
          }
          completedList.append(row);
        }
        details.append(completedList); section.append(details);
      }
      for (const action of view.actions.filter(action => action.target === collection.identity
        && actionReady(action) && action.disclosure === 'CurrentAction')) {
        section.append(actionControl(action));
      }
      documentNode.append(section);
    }
    const hasApplication = collections.length > 0 || view.subjects.some(subject =>
      !['Body', 'Plot'].includes(subject.role) && subject.disclosure === 'Primary');
    const bodyMenu = localDetails(null, 'body-menu', 'Body');
    bodyMenu.dataset.bodyMenu = '';
    const choiceGroups = [];
    const inspection = localDetails(null, 'inspection', 'Inspect other Face subjects');
    for (const group of view.subjects) {
      if (group.semantic_role !== 'conduit.face/choice-group@1'
        || group.choice_multiplicity !== 'exclusive' || group.values?.length || group.unmodeled_property_count !== 0
        || group.flags?.length) continue;
      const options = view.relationships
        .filter(relation => relation.kind === 'Contains' && relation.source === group.identity)
        .map(relation => view.subjects.find(subject => subject.identity === relation.target));
      // A radio group requires exact semantic selection flags and one offered
      // zero-input action per option. Unfamiliar contracts keep the generic view.
      const offered = options.map(option => view.actions.filter(action => action.target === option?.identity));
      const selectedFlags = options.map(option => Array.isArray(option?.flags)
        ? option.flags.filter(flag => flag?.name === 'selected') : []);
      if (!options.length || new Set(options.map(option => option?.identity)).size !== options.length
        || options.some((option, index) => !option || option.text?.length || option.values?.length
          || option.semantic_role === 'conduit.face/choice-group@1' || option.choice_multiplicity != null
          || option.unmodeled_property_count !== 0 || selectedFlags[index].length !== 1 || option.flags.length !== 1
          || typeof selectedFlags[index][0].value !== 'boolean' || offered[index].length !== 1
          || !Array.isArray(offered[index][0].arguments) || offered[index][0].arguments.length !== 0)
        || selectedFlags.filter(flags => flags[0].value).length > 1) continue;
      const fieldset = document.createElement('fieldset');
      fieldset.className = 'owner-face-choice-group';
      bindRegion(fieldset, group);
      fieldset.setAttribute('part', 'choice-group');
      fieldset.append(decorate(faceNode('legend', group.name), 'Collection'));
      for (const text of group.text) fieldset.append(faceNode('p', text));
      const choices = document.createElement('div');
      choices.className = 'owner-face-choices';
      options.forEach((option, index) => {
        const action = offered[index][0];
        const label = faceNode('label', '', 'owner-face-choice');
        const input = document.createElement('input');
        label.setAttribute('part', 'choice');
        input.setAttribute('part', 'input');
        input.type = 'radio';
        input.dataset.ownerFocus = JSON.stringify([view.body_id, action.identity, action.target, 'choice']);
        input.name = group.identity;
        input.value = option.identity;
        input.checked = selectedFlags[index][0].value;
        input.disabled = !actionReady(action);
        input.dataset.unavailable = String(action.availability !== 'available' || !this.#supportsAction(action));
        label.dataset.ownerAction = action.identity;
        renderedActions.add(action.identity);
        label.append(input, faceNode('span', option.name));
        if (action.explanation) label.append(faceNode('small', action.explanation));
        input.addEventListener('change', async () => {
          if (!input.checked || !this.#canActivate(input, label) || !this.#ready(view, action, render) || !this.#invoke) return;
          // Selection remains the acknowledged Face's fact until a fresh Show.
          choices.querySelectorAll('input').forEach((control, optionIndex) => {
            control.checked = selectedFlags[optionIndex][0].value;
          });
          this.#dispatched = true;
          this.disabled = true;
          await this.#invoke({ view, action, arguments: [] });
        });
        choices.append(label);
        placed.add(option.identity);
      });
      fieldset.append(choices);
      choiceGroups.push(fieldset);
      placed.add(group.identity);
    }
    for (const subject of view.subjects) {
      if (placed.has(subject.identity)) continue;
      const management = hasApplication
        && (['Body', 'Plot'].includes(subject.role) || subject.disclosure === 'Context');
      const main = ['Primary', 'Context'].includes(subject.disclosure)
        && (!collections.length || subject.role === 'Status');
      (management ? bodyMenu : main ? documentNode : inspection).append(renderSubject(subject));
    }
    documentNode.append(...choiceGroups);
    if (bodyMenu.children.length > 1) documentNode.append(bodyMenu);
    if (inspection.children.length > 1) documentNode.append(inspection);
    if (view.relationships.length) {
      const relations = localDetails(null, 'relationships', 'How these parts relate');
      const list = document.createElement('ul');
      for (const relationship of view.relationships) {
        const item = document.createElement('li');
        item.textContent = `${names.get(relationship.source) ?? relationship.source} ${relationship.kind.toLowerCase()} ${names.get(relationship.target) ?? relationship.target}`;
        list.append(item);
      }
      relations.append(list); documentNode.append(relations);
    }
    if (view.actions.length) {
      const actions = document.createElement('section');
      actions.append(faceNode('h4', 'What you can do'));
      const secondary = localDetails(null, 'secondary-actions', 'More actions and unavailable controls');
      for (const action of view.actions) {
        if (renderedActions.has(action.identity)) continue;
        const container = actionReady(action)
          && action.disclosure === 'CurrentAction' ? actions : secondary;
        container.append(actionControl(action));
      }
      if (actions.children.length > 1) documentNode.append(actions);
      if (secondary.children.length > 1) documentNode.append(secondary);
    }
    if (component && !component.fallback) {
      // Group only consecutive rendered roots. Source grouping never moves a
      // subject past another root or changes native list/control semantics.
      const roots = [...documentNode.children];
      let run, previousGroup;
      for (const node of roots) {
        const group = node.dataset.componentGroup;
        if (group === undefined) {
          run = undefined; previousGroup = undefined;
          continue;
        }
        if (!run || group !== previousGroup) {
          run = document.createElement('div');
          run.className = 'owner-component-region-run';
          run.dataset.componentGroup = group;
          documentNode.insertBefore(run, node);
          previousGroup = group;
        }
        run.append(node);
      }
    }
    const body = hasApplication && presentedBodySubject(view.subjects);
    const heading = body && faceNode('h4', body.name);
    if (heading) {
      heading.dataset.textPurpose = 'Heading';
      heading.dataset.faceHeading = body.identity;
    }
    this.#surface.replaceChildren(...(heading ? [heading] : []), documentNode);
    this.#element.dataset.faceId = view.face_id;
    this.#element.dataset.faceRevision = view.face_revision;
    this.#element.dataset.showId = view.show_id;
    this.disabled = this.#disabled;
    if (focusedKey) {
      const current = [...this.#surface.querySelectorAll('[data-owner-focus]')]
        .find(control => control.dataset.ownerFocus === focusedKey);
      // Focus is local presentation state, never an action or permission.
      // A disabled control can lose focus to the document while a Show is
      // prepared. Carry its key, but never take focus from another control.
      const active = this.#element.ownerDocument.activeElement;
      const mayRestore = active === this.#element || active === this.#element.ownerDocument.body;
      this.#pendingFocus = undefined;
      if (mayRestore && current) {
        const visibleControl = current.matches('input[type=radio]') ? current.closest('label') : current;
        if (this.#reachable(current, visibleControl)) {
          current.focus();
          if (current.value === focusState.value && Number.isInteger(focusState.start)
            && Number.isInteger(focusState.end) && typeof current.setSelectionRange === 'function') {
            current.setSelectionRange(focusState.start, focusState.end, focusState.direction);
          }
        } else if (this.#disabled) this.#pendingFocus = focusState;
      }
    }
  }
}

// Display-only realization of the shared prepared series in an acknowledged Face view.
const seriesText = (tag, value) => {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
};
const seriesSvgNode = (tag, attributes) => {
  const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, String(value));
  return node;
};
function ownerFaceSeries(series, name) {
  if (!series) return;
  const plot = series.plot;
  if (plot && (!Array.isArray(plot.producer) || plot.producer.length !== 4
    || plot.producer.some(value => typeof value !== 'string' || value.length > 256)
    || typeof plot.source !== 'string' || plot.source.length > 256
    || !Number.isInteger(plot.source_samples) || plot.source_samples < 0 || plot.source_samples > 64
    || !Number.isInteger(plot.unavailable_samples) || plot.unavailable_samples < 0
    || !Number.isInteger(plot.omitted_points) || plot.omitted_points < 0
    || !Array.isArray(plot.points)
    || plot.points.length + plot.omitted_points + plot.unavailable_samples !== plot.source_samples)) return;
  const figure = document.createElement('figure');
  figure.className = 'owner-face-series';
  if (!series.plot) {
    figure.append(seriesText('figcaption', 'Plot unavailable; the complete reading remains below.'));
    if (series.refusal) figure.dataset.refusal = series.refusal;
    return figure;
  }
  if (!Array.isArray(plot.points) || plot.points.length > 16
    || plot.points.some(point => !Number.isInteger(point.time_millionths)
      || point.time_millionths < 0 || point.time_millionths > 1000000
      || !Number.isInteger(point.value_millionths)
      || point.value_millionths < 0 || point.value_millionths > 1000000
      || typeof point.sequence !== 'string' || !/^[0-9]{1,20}$/.test(point.sequence)
      || typeof point.boot_ms !== 'string' || !/^[0-9]{1,20}$/.test(point.boot_ms)
      || typeof point.value !== 'string' || point.value.length > 1024)) return;
  const svg = seriesSvgNode('svg', { viewBox: '0 0 1000000 1000000', preserveAspectRatio: 'none', role: 'img', 'aria-label': name });
  svg.style.width = '100%'; svg.style.height = '10rem';
  svg.style.color = 'inherit';
  svg.append(seriesSvgNode('path', { d: 'M20000 20000V980000H980000', fill: 'none', stroke: 'currentColor', 'stroke-width': 5000 }));
  for (const point of plot.points) {
    const dot = seriesSvgNode('circle', { cx: 20000 + point.time_millionths * .96,
      cy: 980000 - point.value_millionths * .96, r: 10000, fill: 'currentColor' });
    const title = seriesSvgNode('title', {});
    title.textContent = `Sequence ${point.sequence}; producer Boot ${point.boot_ms} ms; ${point.value}`;
    dot.append(title);
    svg.append(dot);
  }
  figure.append(svg);
  figure.append(seriesText('figcaption', `${plot.points.length} observation dots; ${plot.unavailable_samples} unavailable; ${plot.gap_runs} sequence gaps; ${plot.omitted_points} available points omitted from plot; ${plot.omitted_samples} samples outside this view. No interpolation.`));
  figure.append(seriesText('p', `Producer Boot ms: ${plot.first_boot_ms ?? 'unavailable'} to ${plot.last_boot_ms ?? 'unavailable'}. Value range: ${plot.minimum ?? 'unavailable'} to ${plot.maximum ?? 'unavailable'}.`));
  const details = document.createElement('details');
  details.append(seriesText('summary', 'Plot source'));
  details.append(seriesText('p', `Source ${plot.source}. Host ${plot.producer[0]}; Boot ${plot.producer[1]}; Plan ${plot.producer[2]}; Play ${plot.producer[3]}. Publication evidence: ${plot.publication_evidence ?? 'not supplied'}.`));
  if (plot.publication_reference) details.append(seriesText('p', `Exact publication reference bytes: ${JSON.stringify(plot.publication_reference)}`));
  figure.append(details);
  return figure;
}
