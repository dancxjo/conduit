import { presentDraftSettings, presentQuantityEntry, quantityLayout } from "../sdk/browser-sdk-patchbay.mjs";
import { checkedPatchbayFaceArguments, checkedDraftPlacement, bareMapping, quantityCord, bindQuantityCords } from "../sdk/browser-sdk-face-actions.mjs";

// Retain no Face/Show or graph truth. Every operation rereads the admitted
// owner; current() fences the captured adapter and started Play.
export function bindWorkspacePatchbay(owner, admitted, current) {
  const requireCurrent = () => {
    if (!current()) throw new Error('Patchbay Play is unavailable');
  };
  const checked = observation => {
    requireCurrent();
    if (observation?.schema !== 'conduit.browser/patchbay-observation@1'
      || observation.mask_show !== null || observation.interaction_admitted !== false
      || observation.active_play_id !== admitted.play.active_play_id
      || observation.body_plan_id !== admitted.play.plan_id
      || observation.face?.basis?.body_id !== admitted.play.body_id
      || observation.publication?.view?.body_id !== admitted.play.body_id) {
      throw new Error('Patchbay observation differs from this Body Play');
    }
    return observation;
  };
  const observation = () => { requireCurrent(); return checked(owner.patchbayObservation()); };
  return Object.freeze({
    get state() { return current() ? 'playing' : 'retired'; },
    patchbayObservation: observation,
    acknowledgePatchbayFace(message) {
      requireCurrent();
      return checked(owner.acknowledgePatchbayFace(message));
    },
    refreshPatchbayFace(message) {
      requireCurrent();
      return checked(owner.refreshPatchbayFace(message));
    },
    async submitPatchbayFaceAction({ view, actionId, target, arguments: arguments_ = [], sequence }) {
      const available = observation().publication?.view;
      if (!Number.isSafeInteger(sequence) || sequence < 1) throw new RangeError('Face action sequence is invalid');
      const argumentsChecked = checkedPatchbayFaceArguments(available, view, actionId, target, arguments_);
      const revision = Number(available.face_revision);
      if (!Number.isSafeInteger(revision) || String(revision) !== String(available.face_revision)) {
        throw new Error('Patchbay Face revision cannot be represented exactly');
      }
      return checked(await owner.submitPatchbayInteraction({ show_id: available.show_id,
        face_id: available.face_id, face_revision: revision, action_id: actionId, target,
        arguments: argumentsChecked, sequence }));
    },
  });
}

export function checkedWorkspaceTerminal(receipt, activePlayId) {
  if (receipt?.schema !== 'conduit.tour/manifestation-receipt@3' ||
      receipt.active_play_id !== activePlayId ||
      !['completed', 'cancelled', 'failed'].includes(receipt.disposition) ||
      typeof receipt.terminal_sign_id !== 'string' || !receipt.terminal_sign_id) {
    throw new Error('The host has not supplied the terminal receipt for this play');
  }
  return receipt;
}

export async function cleanupWorkspacePlay({ external, adapter, started, session, error, requireTerminal }) {
  let cleanupError = null;
  try {
    await external?.close();
    external = null;
    const closed = adapter?.close();
    if (started) {
      requireTerminal(closed?.receipt);
      adapter = null;
      await session.lull(started.play);
    } else if (session.evidence()?.realization && error?.refusal?.rejections?.length) {
      adapter = null;
      await session.failed(error.refusal.rejections);
    } else if (session.evidence()?.realization && (!closed || closed.startOutcome === 'refused-before-play' || closed.startOutcome === 'not-attempted')) {
      adapter = null;
      await session.lull(null);
    }
  } catch (failure) { cleanupError = failure; }
  return { external, adapter, cleanupError };
}
// Workspace Mask. Only the acknowledged publication supplies graph and action identity.
const sessions = new WeakMap();
const svg = 'http://www.w3.org/2000/svg';
const clamp = n => Math.max(.15, Math.min(2, n));
function title(subject) {
  return subject.role === 'Plot' ? subject.text[0] || subject.name : subject.name;
}
function element(tag, parent, text, className) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  parent.append(node);
  return node;
}
function button(parent, label, click) {
  const node = element('button', parent, label);
  node.type = 'button';
  node.onclick = click;
  return node;
}

// Inline Plots have provenance paths but no separate actionable Face subject.
// Group those paths for navigation only. Keep the original endpoint identities.
function compositionIndex(view, subjects, fact, selected) {
  const contents = new Map(), links = new Map(), edges = [];
  for (const {kind,source,target} of view.relationships) {
    const index = kind === 'Contains' ? contents : kind === 'Connects' ? links : null;
    if (!index || !subjects.has(target)) continue;
    if (!index.has(source)) index.set(source, new Set());
    index.get(source).add(subjects.get(target));
  }
  const children = (id,role) => [...(contents.get(id) ?? [])].filter(s => s.role === role);
  for (const cord of [...subjects.values()].filter(s => s.role === 'Cord')) {
    const endpoint = key => {
      const id = fact(cord,key);
      const matches = [...(links.get(cord.identity) ?? [])]
        .filter(p => p.role === 'Port' && id && fact(p,'semantic-id') === id);
      return matches.length === 1 ? matches[0] : null;
    };
    edges.push({cord, source:endpoint('source-port'), sink:endpoint('sink-port')});
  }
  const groups = new Map();
  for (const gear of children(selected?.identity, 'Gear')) {
    const path = fact(gear,'plot-path')?.split(' / ');
    if (!path || path.length < 2 || path.some(part => !part) || fact(gear,'recursive-parent')) continue;
    let parent = selected.identity;
    for (let i = 1; i < path.length; ++i) {
      const prefix = path.slice(0,i+1);
      const identity = JSON.stringify([selected.identity, ...prefix]);
      if (!groups.has(identity)) {
        const group = { identity, role:'Inline Plot', name:path[i], properties:['Plot path · ' + prefix.join(' / ')], ports:new Set() };
        groups.set(identity,group);
        subjects.set(identity,group);
        contents.get(parent).add(group);
        contents.set(identity,new Set());
      }
      const group = groups.get(identity);
      for (const port of children(gear.identity,'Port')) group.ports.add(port);
      if (i === path.length-1 && fact(gear,'source-plot')) group.source = fact(gear,'source-plot');
      parent = identity;
    }
    contents.get(selected.identity).delete(gear);
    contents.get(parent).add(gear);
  }
  for (const group of groups.values()) {
    if (group.source) group.properties.push('Source Plot · ' + group.source);
    for (const {source,sink} of edges) {
      if (!source || !sink || group.ports.has(source) === group.ports.has(sink)) continue;
      contents.get(group.identity).add(group.ports.has(source) ? source : sink);
    }
  }
  return { edges, children:(id,role) => role === 'Gear'
    ? [...(contents.get(id) ?? [])].filter(s => s.role === 'Gear' || groups.has(s.identity))
    : children(id,role) };
}

export function patchbayComposition(view, face) {
  if (!face || face.identity !== view.face_id || String(face.revision) !== String(view.face_revision)) return null;
  const facts = new Map();
  for (const {subject, name, value} of face.properties ?? []) {
    if (!facts.has(subject)) facts.set(subject, new Map());
    facts.get(subject).set(name, value.Identity ?? value.Text ?? value.Flag);
  }
  const fact = (s, key) => facts.get(s?.identity)?.get(key);
  const subjects = new Map(view.subjects.map(s => [s.identity, s]));
  const body = view.subjects.find(s => s.role === 'Body' && fact(s, 'body-id') === view.body_id);
  const residents = view.subjects.filter(s => s.role === 'Plot' && fact(s, 'workload-membership') === 'resident');
  const selected = residents.find(s => s.flags?.some(f => f.name === 'patchbay-selected' && f.value));
  const {children,edges} = compositionIndex(view, subjects, fact, selected);
  function currentPath(path) {
    if (!selected || path[0] !== selected.identity) return [];
    for (let i = 1; i < path.length; ++i) {
      if (!children(path[i-1], 'Gear').some(s => s.identity === path[i])) return path.slice(0,i);
    }
    return path;
  }
  return {subjects, body, residents, selected, children, edges, fact, currentPath};
}

export async function presentCanvas(context) {
  const { root, component, view, storage, signal, status } = context;
  let session = sessions.get(root);
  if (!session || session.body !== view.body_id || session.signal !== signal) {
    session = { body: view.body_id, signal, path: [], layouts: [], linear: false };
    sessions.set(root, session);
    try {
      const saved = await storage.readJson('patchbay-layouts');
      if (saved?.body === view.body_id && Array.isArray(saved.layouts)) session.layouts = saved.layouts;
    } catch { status.textContent = 'Saved layout unavailable.'; }
  }
  if (signal.aborted || sessions.get(root) !== session || component.getAttribute('data-face-id') !== view.face_id) return;
  const board = root.querySelector('.pb-board') ?? element('section', root, '', 'pb-board');
  board.setAttribute('aria-label', 'Patchbay workbench');
  board.replaceChildren();
  const graph = patchbayComposition(view, context.observation.publication.observation?.face);
  if (!graph) {
    component.hidden = false;
    board.remove();
    status.textContent = 'The graph does not match the current Face.';
    return;
  }
  const {body, residents, selected} = graph;
  const draft = session.draft && draftComposition(session.draft);
  const {subjects, children, edges, fact} = draft || graph;
  board.onkeydown = null;
  board.removeAttribute('data-wiring');
  if (session.request) {
    if (selected?.identity === session.request) session.path = [session.request];
    else status.textContent = 'The requested Plot is no longer selected.';
    session.request = null;
  }
  session.path = graph.currentPath(session.path);
  const toolbar = element('div', board, '', 'pb-tools');
  const toggle = button(toolbar, session.linear ? 'Canvas' : 'Linear view', () => {
    session.linear = !session.linear;
    redraw();
  });
  const redraw = () => presentCanvas(context);
  component.hidden = !session.linear;
  if (session.linear) return;
  if (!body) { element('p', board, 'Body facts unavailable.'); return; }
  const path = draft ? [body, draft.owner] : [body, ...session.path.map(id => subjects.get(id))];
  const owner = path.at(-1);
  const home = owner === body;
  const cards = home ? residents : children(owner.identity, 'Gear');
  const boundary = owner.ports ? [] : children(owner.identity, 'Port');
  const key = draft ? 'draft/making' : JSON.stringify(session.path);
  let layout = session.layouts.find(item => item?.key === key);
  if (!layout || ![layout.x, layout.y, layout.scale].every(Number.isFinite) || !Array.isArray(layout.positions)) {
    layout = { key, x: 24, y: 24, scale: 1, positions: [] };
  }
  layout.scale = clamp(layout.scale);
  session.layouts = [layout, ...session.layouts.filter(item => item?.key !== key)].slice(0, 16);
  function save() {
    storage.writeJson('patchbay-layouts', { body: view.body_id, layouts: session.layouts })
      .catch(() => { status.textContent = 'Layout could not be saved.'; });
  }
  for (const [index, subject] of path.entries()) {
    const crumb = button(toolbar, draft && index === 1 ? 'Draft · making' : title(subject), () => {
      if (draft && index === 0) {
        session.working = session.draft;
        session.draft = null;
        status.textContent = '';
      }
      session.path = session.path.slice(0, index);
      redraw();
    });
    crumb.className = 'pb-crumb';
    if (subject === owner) crumb.setAttribute('aria-current', 'page');
  }
  element('span', toolbar, home ? (fact(body, 'lifecycle-state') ?? 'unknown') + ' · ' + cards.length + ' Plots'
    : cards.length + (cards.length === 1 ? ' item' : ' items'));
  toolbar.append(toggle);
  const area = element('div', board, '', 'pb-area');
  area.tabIndex = 0;
  area.setAttribute('aria-label', 'Composition. Drag to pan or use arrow keys.');
  const scene = element('div', area, '', 'pb-scene');
  const wires = document.createElementNS(svg, 'svg');
  scene.append(wires);
  const inspector = element('aside', board, '', 'pb-inspector');
  const editor = context.author && (home || draft)
    ? draftControls({context, session, board, toolbar, area, redraw, inspector}) : null;
  if (draft) toggle.remove();
  const nodes = new Map();
  const ports = new Map();
  const cords = [];
  function inspect(s) {
    layout.selected = s.identity;
    inspector.hidden = false;
    inspector.replaceChildren();
    button(inspector, 'Close', () => { inspector.hidden = true; area.focus(); });
    element('strong', inspector, s.role + ' · ' + title(s));
    element('code', inspector, s.identity);
    for (const value of s.properties) element('div', inspector, value);
    if (draft) {
      element('div', inspector, 'Checked draft · not installed');
      if (s.role === 'Cord') button(inspector, 'Remove Cord', () => editor.apply({kind:'Disconnect',cord:fact(s,'semantic-id')}));
      if (s.role === 'Gear') {
        button(inspector, 'Duplicate Gear', () => editor.apply({kind:'Duplicate',gear:fact(s,'semantic-id')}));
        button(inspector, 'Remove Gear', () => editor.apply({kind:'Remove',gear:fact(s,'semantic-id')}));
      }
    } else {
      element('div', inspector, 'Body Plan · ' + context.observation.body_plan_id);
      element('div', inspector, 'Play · ' + context.observation.active_play_id);
    }
    if (s.role === 'Plot' && !children(s.identity, 'Port').length)
      element('p', inspector, 'No boundary Ports exposed in this Face.');
    if (s.role === 'Gear' && !children(s.identity, 'Gear').length)
      element('p', inspector, 'No internal composition exposed.');
    for (const node of scene.querySelectorAll('[data-subject]'))
      node.classList.toggle('pb-selected', node.dataset.subject === s.identity);
    save();
  }
  function transform() {
    scene.style.transform = 'translate(' + layout.x + 'px,' + layout.y + 'px) scale(' + layout.scale + ')';
    zoom.textContent = Math.round(layout.scale * 100) + '%';
  }
  function magnify(factor, x = area.clientWidth/2, y = area.clientHeight/2) {
    const next = clamp(layout.scale * factor);
    layout.x = x + (layout.x - x) * next/layout.scale;
    layout.y = y + (layout.y - y) * next/layout.scale;
    layout.scale = next;
    transform(); save();
  }
  function fit(items) {
    if (!items.length) return;
    const left = Math.min(...items.map(n => n.offsetLeft));
    const top = Math.min(...items.map(n => n.offsetTop));
    const width = Math.max(...items.map(n => n.offsetLeft + n.offsetWidth)) - left;
    const height = Math.max(...items.map(n => n.offsetTop + n.offsetHeight)) - top;
    layout.scale = clamp(Math.min(1.25, (area.clientWidth-24)/(width+64), (area.clientHeight-24)/(height+64)));
    layout.x = (area.clientWidth-width*layout.scale)/2-left*layout.scale;
    layout.y = (area.clientHeight-height*layout.scale)/2-top*layout.scale;
    transform(); save();
  }
  const tools = element('div', board, '', 'pb-rail');
  button(tools, '−', () => magnify(.8)).ariaLabel = 'Zoom out';
  const zoom = element('span', tools);
  button(tools, '+', () => magnify(1.25)).ariaLabel = 'Zoom in';
  button(tools, 'Fit all', () => fit([...nodes.values()]));
  button(tools, 'Fit selection', () => {
    const target = nodes.get(layout.selected) ?? ports.get(layout.selected)?.closest('article');
    const cord = cords.find(c => c.path.dataset.subject === layout.selected);
    if (target) fit([target]);
    else if (cord) fit([cord.start.closest('article'), cord.end.closest('article')]);
    else fit([...nodes.values()]);
  });
  button(tools, 'Arrange', () => { layout.positions = []; save(); redraw(); });
  button(tools, 'Facts', () => inspect(subjects.get(layout.selected) ?? owner));
  function connect() {
    const origin = scene.getBoundingClientRect();
    const rowBottom = new Map();
    for (const node of nodes.values()) {
      const row = node.offsetTop;
      rowBottom.set(row, Math.max(rowBottom.get(row) ?? -Infinity, row + node.offsetHeight));
    }
    for (const {start, end, path} of cords) {
      const a = start.getBoundingClientRect(), b = end.getBoundingClientRect();
      const x = (a.right-origin.left)/layout.scale, y = (a.top+a.height/2-origin.top)/layout.scale;
      const u = (b.left-origin.left)/layout.scale, v = (b.top+b.height/2-origin.top)/layout.scale;
      const from = start.closest('article'), to = end.closest('article');
      if (u > x && u-x <= 110) {
        const bend = (u-x)*.7;
        path.setAttribute('d', `M${x} ${y} C${x+bend} ${y} ${u-bend} ${v} ${u} ${v}`);
        continue;
      }
      // Follow the gap between rows, keeping outward turns clear of card edges.
      const row = Math.max(from.offsetTop, to.offsetTop);
      const lane = from.offsetTop === to.offsetTop ? rowBottom.get(row) + 18 : row - 18;
      const aTurn = Math.sign(lane-y)*12, bTurn = Math.sign(lane-v)*12;
      const side = Math.sign(u-x-48)*12;
      path.setAttribute('d', [
        `M${x} ${y} q24 0 24 ${aTurn} V${lane-aTurn} q0 ${aTurn} ${side} ${aTurn}`,
        `H${u-24-side} q${side} 0 ${side} ${-bTurn} V${v+bTurn} q0 ${-bTurn} 24 ${-bTurn}`,
      ].join(' '));
    }
  }
  function move(node, x, y) {
    node.style.left = x + 'px'; node.style.top = y + 'px';
    layout.positions = [[node.dataset.subject,x,y], ...layout.positions.filter(p => p?.[0] !== node.dataset.subject)];
    connect();
  }
  const visible = boundary.length ? [owner, ...cards] : draft ? quantityLayout(cards) : cards;
  const columns = Math.max(1, Math.floor((area.clientWidth-24)/300));
  let row = 0, bottom = 0;
  for (const [i,s] of visible.entries()) {
    const node = element('article', scene);
    nodes.set(s.identity, node);
    node.dataset.subject = s.identity;
    const position = layout.positions.find(p => p?.[0] === s.identity && Number.isFinite(p[1]) && Number.isFinite(p[2]));
    if (i % columns === 0) row = bottom;
    node.style.left = (position?.[1] ?? i%columns*300) + 'px';
    node.style.top = (position?.[2] ?? row) + 'px';
    element('small', node, s === owner ? 'Boundary' : fact(s,'checked-back-id') ? 'Plot Back' : s.role);
    const label = s.fixed?.line ? 'Quantity' : s.role === 'Gear' ? fact(s,'semantic-id')?.split('/').at(-1) : null;
    const name = button(node, label || title(s), () => inspect(s));
    name.title = title(s);
    name.className = 'pb-name';
    element('small', node, home ? (fact(s,'observed-plot-state') ?? 'unknown') + ' · ' + fact(s,'checked-plot-id')?.slice(0,10)
      : s.fixed?.line ? 'Exact literal' : s.source ?? fact(s,'kind-id') ?? fact(s,'back-source'));
    if (draft) {
      const gear = fact(s,'semantic-id');
      const settings = session.draft.settings.filter(item => item.gear === gear);
      let parent = node;
      if (s.fixed || s.trigger) {
        if (s.fixed) {
          const {value,unit} = s.fixed;
          button(node,value + ' ' + unit, () => editor.quantity({gear,...s.fixed})).className = 'pb-amount';
        }
        parent = document.createElement('div');
        if (settings.length) button(node,'Gear settings', () => { editor.panel(title(s)); inspector.append(parent); });
      }
      presentDraftSettings(parent, settings, editor.apply);
    }
    for (const p of children(s.identity, 'Port')) {
      const label = p.name.length > 44 ? p.name.slice(0,32) + '…' : p.name;
      const port = button(node, label, () => inspect(p));
      port.title = p.name;
      port.dataset.subject = p.identity;
      port.className = 'pb-port ' + fact(p,'direction');
      if (editor && draft) {
        port.dataset.valueKind = fact(p,'value-kind');
        port.dataset.temporal = fact(p,'temporal');
        editor.bind(port, fact(p,'semantic-id'));
      }
      ports.set(p.identity, port);
    }
    if (s !== owner && (home || children(s.identity,'Gear').length || fact(s,'checked-back-id'))) {
      const action = view.actions.find(a => a.intent === 'patchbay/select-plot@1' && a.target === s.identity);
      const open = button(node, 'Open', async () => {
        if (component.getAttribute('aria-busy') === 'true' || signal.aborted) return;
        layout.selected = s.identity; save();
        if (!home || selected === s) { session.path.push(s.identity); redraw(); return; }
        session.request = s.identity;
        await context.invoke({view, action, arguments: []});
        session.request = null;
      });
      open.ariaLabel = 'Open ' + title(s);
      open.disabled = home && selected !== s && (!view.interactions_admitted || action?.availability !== 'available');
      if (open.disabled) element('small', node, action?.explanation || 'Inspection unavailable');
      node.ondblclick = event => { if (!event.target.closest('.pb-port')) open.click(); };
    }
    bottom = Math.max(bottom, row + node.offsetHeight + 38);
  }
  const kinds = [...new Set(edges.map(({cord}) => fact(cord,'value-kind')))].sort();
  for (const {cord,source,sink} of edges) {
    const start = ports.get(source?.identity);
    const end = ports.get(sink?.identity);
    if (start && start.closest('article') === end?.closest('article') &&
        subjects.get(start.closest('article').dataset.subject)?.ports) continue;
    if (!start || !end) continue;
    const path = document.createElementNS(svg,'path');
    path.dataset.subject = cord.identity;
    const valueKind = fact(cord,'value-kind');
    if (valueKind) {
      const index = kinds.indexOf(valueKind);
      path.dataset.tone = String(index % 4);
      start.dataset.tone = end.dataset.tone = path.dataset.tone;
    }
    path.setAttribute('tabindex','0');
    path.setAttribute('role','button');
    path.setAttribute('aria-label','Cord ' + start.textContent + ' to ' + end.textContent);
    path.onclick = () => inspect(cord);
    path.onkeydown = e => { if (e.key === 'Enter' || e.key === ' ') inspect(cord); };
    wires.append(path);
    cords.push({start,end,path});
  }
  const unresolved = edges.filter(({source,sink}) => !source || !sink).length;
  if (unresolved) element(tools, 'span', unresolved + ' Cords lack exact endpoints');
  if (!visible.length) element('p', scene, draft ? 'Add a Gear to start this Plot.' : 'No ' + (home ? 'resident Plots' : 'internal Gears') + ' exposed. Creation unavailable here.');
  if (layout.selected && !scene.querySelector('[data-subject="' + CSS.escape(layout.selected) + '"]')) delete layout.selected;
  inspector.hidden = true;
  transform(); connect();
  if (layout.selected) {
    for (const n of scene.querySelectorAll('[data-subject]')) n.classList.toggle('pb-selected', n.dataset.subject === layout.selected);
  }
  area.onwheel = event => {
    event.preventDefault();
    const rect = area.getBoundingClientRect();
    magnify(event.deltaY > 0 ? .9 : 1/.9, event.clientX-rect.left, event.clientY-rect.top);
  };
  area.onpointerdown = event => {
    if (event.button || event.target.closest('button,path,input,label') || !event.isPrimary) return;
    const node = event.target.closest('article');
    const x = event.clientX, y = event.clientY;
    const left = node ? node.offsetLeft : layout.x, top = node ? node.offsetTop : layout.y;
    if (node) node.setPointerCapture(event.pointerId);
    else area.setPointerCapture(event.pointerId);
    area.onpointermove = e => {
      if (node) move(node, left+(e.clientX-x)/layout.scale, top+(e.clientY-y)/layout.scale);
      else { layout.x = left+e.clientX-x; layout.y = top+e.clientY-y; transform(); }
    };
    area.onlostpointercapture = () => { area.onpointermove = null; save(); };
  };
  area.onkeydown = e => {
    const delta = {ArrowUp:[0,-24],ArrowDown:[0,24],ArrowLeft:[-24,0],ArrowRight:[24,0]}[e.key];
    if (!delta) return;
    e.preventDefault();
    const node = e.target.closest('article');
    if (node && e.shiftKey) move(node,node.offsetLeft+delta[0],node.offsetTop+delta[1]);
    else { layout.x -= delta[0]; layout.y -= delta[1]; transform(); }
    save();
  };
}

// A draft is checked Source in Workspace storage. Its graph is always reprojected
// by the runtime, never patched optimistically or attached to the current Play.
function draftComposition(draft) {
  const subjects = new Map(draft.subjects.map(s => [s.identity, {...s, properties:[], text:[]}]));
  const facts = new Map();
  for (const {subject, name, value} of draft.properties) {
    if (!facts.has(subject)) facts.set(subject, new Map());
    const scalar = Object.values(value)[0];
    facts.get(subject).set(name, scalar);
    subjects.get(subject)?.properties.push(name + ': ' + scalar);
  }
  const fact = (s, key) => facts.get(s?.identity)?.get(key);
  const owner = subjects.get('plot/' + draft.checked_plot_id);
  const index = compositionIndex(draft,subjects,fact,owner);
  const parents = new Map();
  for (const gear of index.children(owner.identity,'Gear')) {
    for (const port of index.children(gear.identity,'Port')) parents.set(port,gear);
    if (fact(gear,'kind-id') !== 'math/map-quantity') continue;
    const settings = draft.settings.filter(item => item.gear === fact(gear,'semantic-id'));
    const get = key => settings.find(item => item.key === key)?.value;
    const value = get('target-minimum');
    if (value && value === get('target-maximum')) gear.fixed = {value,unit:get('unit')};
  }
  bindQuantityCords(draft.source,index.edges,parents,fact);
  for (const {source,sink} of index.edges) {
    const literal = parents.get(source), result = parents.get(sink);
    if (result?.fixed && fact(literal,'kind-id') === 'scalar/literal') {
      literal.trigger = true;
      if (result.fixed.line) result.after = literal;
    }
  }
  return {subjects, fact, owner, ...index};
}

function draftControls({context, session, board, toolbar, area, redraw, inspector}) {
  const {author, view, storage, status, signal} = context;
  const key = 'patchbay-draft/' + view.body_id;
  const draft = session.draft;
  const current = () => !signal.aborted && board.isConnected && session.draft === draft && area.isConnected;
  const refuse = error => {
    status.textContent = error.code === 'IncompatiblePorts'
      ? 'Incompatible Ports · ' + error.message : (error.code ?? 'Draft refused') + ' · ' + error.message;
  };
  const check = (source, revision, edit) => {
    const next = author({body_id:view.body_id, source, revision, edit});
    if (next.schema !== 'conduit.workspace/checked-draft@1') throw new Error('Unknown draft projection');
    return next;
  };
  if (!draft) {
    button(toolbar, session.working ? 'Resume draft' : 'Make a Plot', async () => {
      if (session.working) { session.draft = session.working; session.working = null; redraw(); return; }
      try {
        const saved = await storage.readJson(key);
        if (!current()) return;
        const checked = check(saved?.source ?? 'plot making {\n}\n', saved?.revision ?? 0);
        if (saved && saved.checked_plot_id !== checked.checked_plot_id) throw new Error('Saved Source identity mismatch');
        session.draft = checked;
        session.undo = []; session.redo = [];
        session.saved = saved?.source;
        session.path = [];
        status.textContent = '';
        redraw();
      } catch (error) { refuse(error); }
    });
    return;
  }
  function edit(from, operation) {
    return check(from.source, from.revision, {
      source_document_id:from.source_document_id,
      checked_plot_id:from.checked_plot_id, expanded_plot_id:from.expanded_plot_id, operation,
    });
  }
  function apply(operation, history) {
    if (!current()) return;
    try {
      const next = edit(draft, history ? {kind:'Replace',source:session[history].at(-1)} : operation);
      if (history) session[history].pop();
      else session.redo = [];
      const stack = history === 'undo' ? session.redo : session.undo;
      stack.push(draft.source);
      if (stack.length > 24) stack.shift();
      session.draft = next;
      status.textContent = '';
      redraw();
    } catch (error) { refuse(error); }
  }
  function panel(label) {
    inspector.hidden = false;
    inspector.replaceChildren();
    button(inspector,'Close', () => { inspector.hidden = true; area.focus(); });
    element('strong',inspector,label);
  }
  button(toolbar,'Add Quantity', () => quantity());
  function quantity(target) {
    panel(target ? 'Edit Quantity' : 'Add Quantity');
    presentQuantityEntry(inspector, target, (value,unit,label) => {
      if (!current()) return;
      // Publish one final checked edit.
      let next = draft;
      let source;
      const decimal = !target && value.includes('.');
      const step = op => { next = edit(next,op); };
      function place(kind_id, data_label) {
        const prior = next;
        step({kind:'Place',kind_id,data_label});
        if (kind_id === 'math/map-quantity') step(bareMapping(prior,next));
        const {gear,port} = checkedDraftPlacement(prior,draftComposition(next),kind_id);
        if (source) {
          const sink = port('receiving');
          if (decimal && kind_id === 'structured-info/wrap-quantity') {
            if (!next.source.endsWith('}\n')) throw new Error('Expected a direct Plot');
            const line = quantityCord(source,sink,value,unit);
            step({kind:'Replace',source:next.source.slice(0,-2) + line + '\n}\n'});
          } else step({kind:'Connect',source,sink});
        }
        if (kind_id !== 'face/quantity') source = port('outgoing');
        return gear;
      }
      try {
        if (!target) place('scalar/literal');
        if (target?.line) {
          const line = quantityCord(target.from,target.to,value,unit);
          step({kind:'Replace',source:next.source.replace('\n' + target.line + '\n','\n' + line + '\n')});
        } else if (!decimal) {
          const gear = target?.gear ?? place('math/map-quantity');
          const changes = {'target-minimum':value,'target-maximum':value,unit};
          const before = next.settings;
          for (const [key,value] of Object.entries(changes)) step({kind:'Configure',gear,key,value});
          if (before.some((s,i) => {
            const after = next.settings[i];
            const expected = s.gear === gear ? changes[s.key] ?? s.value : s.value;
            return after?.gear !== s.gear || after.key !== s.key || after.value !== expected;
          })) throw new Error('Use a whole number without leading zeros.');
        }
        if (label || decimal) place('structured-info/wrap-quantity');
        if (label) place('face/quantity',label);
        apply({kind:'Replace',source:next.source});
      } catch (error) { refuse(error); }
    });
  }
  button(toolbar, 'Add Gear', () => {
    panel('Gear palette');
    const search = element('input',inspector);
    search.type = 'search';
    search.placeholder = 'Find a Gear';
    search.setAttribute('aria-label','Find a Gear');
    const choices = element('div',inspector,'','pb-choices');
    const filter = () => {
      choices.replaceChildren();
      const query = search.value.toLowerCase().trim();
      for (const entry of draft.palette.filter(e => [e.id,e.name,e.summary,...(e.tags ?? [])].join(' ').toLowerCase().includes(query))) {
        const place = button(choices,entry.name, () => {
          if (!entry.requires_data_label) { apply({kind:'Place', kind_id:entry.id}); return; }
          panel(entry.name);
          const label = element('label', inspector, 'Data name');
          const input = element('input', label);
          input.setAttribute('aria-label', 'Data name');
          input.maxLength = 32768;
          const submit = button(inspector, 'Place Gear', () => apply({
            kind:'Place', kind_id:entry.id, data_label:input.value,
          }));
          input.onkeydown = event => {
            if (event.key === 'Enter') { event.preventDefault(); submit.click(); }
          };
          input.focus();
        });
        place.dataset.kind = entry.id;
        place.title = entry.summary;
        element('small',place,entry.id);
      }
      if (!choices.childElementCount) element('p',choices,'No matching Gear');
    };
    search.oninput = filter;
    filter(); search.focus();
  });
  button(toolbar,'Undo', () => apply(null,'undo')).disabled = !session.undo.length;
  button(toolbar,'Redo', () => apply(null,'redo')).disabled = !session.redo.length;
  button(toolbar,'Source', () => {
    panel('Checked Source · revision ' + draft.revision);
    element('code',inspector,'Checked Plot · ' + draft.checked_plot_id);
    element('pre',inspector,draft.source);
  });
  const save = button(toolbar,'Save draft', async () => {
    save.disabled = true;
    try {
      await storage.writeJson(key,{source:draft.source,revision:draft.revision,checked_plot_id:draft.checked_plot_id});
      session.saved = draft.source;
      if (current()) status.textContent = 'Draft saved in this Workspace.';
    } catch (error) { save.disabled = false; refuse(error); }
  });
  save.disabled = session.saved === draft.source;
  let pending;
  function cancel() {
    for (const target of area.querySelectorAll('[data-match]')) delete target.dataset.match;
    pending?.classList.remove('pb-origin');
    pending = null;
    board.removeAttribute('data-wiring');
  }
  function preview(port) {
    for (const target of area.querySelectorAll('.receiving')) {
      target.dataset.match = target.dataset.valueKind === port.dataset.valueKind
        && target.dataset.temporal === port.dataset.temporal ? 'candidate' : 'different';
    }
  }
  function choose(port) {
    if (!pending) {
      if (!port.classList.contains('outgoing')) {
        status.textContent = 'Start a Cord at an output Port.'; return;
      }
      pending = port;
      preview(port);
      port.classList.add('pb-origin');
      board.dataset.wiring = '';
      status.textContent = 'Choose an input Port. Escape cancels.';
      return;
    }
    const source = pending.dataset.port;
    cancel();
    if (!port.classList.contains('receiving')) {
      status.textContent = 'A Cord must end at an input Port.'; return;
    }
    apply({kind:'Connect',source,sink:port.dataset.port});
  }
  board.onkeydown = event => {
    if (event.key === 'Escape') {
      cancel(); inspector.hidden = true; status.textContent = ''; area.focus();
    }
  };
  function bind(port,identity) {
    port.dataset.port = identity;
    let dragged = false;
    port.onclick = event => { if (!dragged || !event.detail) choose(port); };
    if (!port.classList.contains('outgoing')) return;
    port.onpointerdown = event => {
      if (!event.isPrimary || event.button) return;
      dragged = false;
      preview(port);
      port.setPointerCapture(event.pointerId);
      const ghost = document.createElementNS(svg,'svg');
      ghost.classList.add('pb-preview');
      const line = document.createElementNS(svg,'path');
      ghost.append(line); board.append(ghost);
      let hover;
      const clear = () => {
        hover?.classList.remove('pb-target');
        ghost.remove();
        if (!pending) for (const target of area.querySelectorAll('[data-match]')) delete target.dataset.match;
        port.onpointermove = port.onpointerup = port.onlostpointercapture = null;
      };
      port.onlostpointercapture = clear;
      port.onpointermove = e => {
        const box = board.getBoundingClientRect();
        const x = event.clientX-box.left, y = event.clientY-box.top;
        const u = e.clientX-box.left, v = e.clientY-box.top;
        line.setAttribute('d',`M${x} ${y} C${x+64} ${y} ${u-64} ${v} ${u} ${v}`);
        hover?.classList.remove('pb-target');
        hover = document.elementFromPoint(e.clientX,e.clientY)?.closest('[data-port]');
        hover?.classList.add('pb-target');
      };
      port.onpointerup = e => {
        const target = document.elementFromPoint(e.clientX,e.clientY)?.closest('[data-port]');
        clear();
        if (!target && Math.hypot(e.clientX-event.clientX, e.clientY-event.clientY) > 5) {
          dragged = true; cancel(); status.textContent = 'Cord cancelled.';
        }
        if (target && target !== port && area.contains(target)) {
          dragged = true;
          cancel(); choose(port); choose(target);
        }
      };
    };
  }
  return {bind, apply, quantity, panel};
}
