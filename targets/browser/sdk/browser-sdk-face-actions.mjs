// The DOM supplies text values; the checked Face supplies names, contracts,
// availability and the exact current action. WASM validates the bytes again.
const encoder = new TextEncoder();

// Adapter admission retains the same finite refusal vocabulary as Face.
const refuse = (code, message) => {
  const error = new Error(message);
  error.code = code;
  throw error;
};

// This ingress realizes only the resident Patchbay command Fore. Body lifecycle
// and other contributors' actions retain their own admitted return routes.
export function checkedPatchbayFaceArguments(acknowledged, view, actionId, target, supplied) {
  const checked = checkedAcknowledgedOwnerFaceArguments(acknowledged, view, actionId, target, supplied);
  const action = acknowledged.actions.find(candidate => candidate.identity === actionId);
  if (!['patchbay/select-plot@1', 'patchbay/edit-subject@1', 'patchbay/change-masks@1'].includes(action.intent)) {
    refuse('UnsupportedAction', 'This action has no resident Patchbay return route.');
  }
  // FaceInteraction arguments cross the canonical ABI as UTF-8 byte sequences.
  return checked.map(({ name, value }) => ({ name,
    value_kind: action.arguments.find(argument => argument.name === name).value_kind,
    value: Array.from(encoder.encode(value)) }));
}

export function checkedAcknowledgedOwnerFaceArguments(acknowledged, view, actionId, target, supplied) {
  if (acknowledged?.show_state !== 'available' || acknowledged.interactions_admitted !== true
    || view?.show_state !== 'available' || view.interactions_admitted !== true
    || ['body_id', 'show_id', 'face_id', 'face_revision'].some(key => view[key] !== acknowledged[key])) {
    refuse('StaleShow', 'Current acknowledged owner Show is required for interaction.');
  }
  // Caller-owned view objects cannot replace the acknowledged input contract.
  return checkedOwnerFaceArguments(acknowledged, actionId, target, supplied);
}

export function checkedOwnerFaceArguments(view, actionId, target, supplied) {
  const action = view?.actions?.find(candidate => candidate.identity === actionId);
  if (!action || action.target !== target || action.availability !== 'available'
    || !Array.isArray(action.arguments) || action.arguments.length > 64
    || !Array.isArray(supplied) || supplied.length !== action.arguments.length) {
    refuse(!action ? 'UnknownAction' : action.target !== target ? 'WrongTarget'
      : action.availability !== 'available' ? (action.availability === 'refused' ? 'RefusedAction' : 'UnavailableAction')
        : Array.isArray(supplied) && supplied.length <= 64 && new Set(supplied.map(argument => argument?.name)).size !== supplied.length ? 'DuplicateArgument'
        : Array.isArray(supplied) && supplied.length < (action.arguments?.length ?? 0) ? 'MissingArgument' : 'UnknownArgument',
    'Choose one currently available Face action and its declared inputs.');
  }
  const declarations = new Map();
  for (const declaration of action.arguments) {
    if (typeof declaration?.name !== 'string' || !declaration.name.trim() || declarations.has(declaration.name)) {
      refuse('InvalidFace', 'Face action input declaration is missing or duplicated.');
    }
    declarations.set(declaration.name, declaration);
  }
  const names = new Set();
  // Array.map skips holes, which would let an absent argument count as supplied.
  for (let index = 0; index < supplied.length; index++) {
    if (!Object.hasOwn(supplied, index)) refuse('MissingArgument', 'Face action input is missing.');
  }
  return supplied.map(argument => {
    if (typeof argument?.name !== 'string' || names.has(argument.name)) {
      refuse(typeof argument?.name !== 'string' ? 'UnknownArgument' : 'DuplicateArgument',
        'Face action input is missing or duplicated.');
    }
    names.add(argument.name);
    const declaration = declarations.get(argument.name);
    if (typeof argument.value === 'string' && !argument.value.isWellFormed()) {
      refuse('MalformedEncoding', 'Face action input must be valid Unicode text.');
    }
    const byteLength = typeof argument.value === 'string' ? encoder.encode(argument.value).length : 0;
    if (!declaration || typeof argument.value !== 'string'
      || !Number.isSafeInteger(declaration.maximum_bytes)
      || declaration.maximum_bytes < 0 || declaration.maximum_bytes > 4096
      || byteLength > declaration.maximum_bytes) {
      refuse(!declaration ? 'UnknownArgument' : typeof argument.value !== 'string' ? 'WrongValueKind' : 'OversizeValue',
        'Face action input differs from its declared bound.');
    }
    const minimum = declaration.minimum_bytes ?? 0;
    if (!Number.isSafeInteger(minimum) || minimum < 0 || minimum > declaration.maximum_bytes) {
      refuse('InvalidFace', 'Face action input has inconsistent byte bounds.');
    }
    const choices = declaration.choices;
    if (!Array.isArray(choices) || choices.length > 64
      || byteLength < minimum
      || new Set(choices).size !== choices.length
      || Array.from(choices).some(choice => {
        if (typeof choice !== 'string' || choice === '' || !choice.isWellFormed()) return true;
        const length = encoder.encode(choice).length;
        return length < minimum || length > declaration.maximum_bytes;
      })
      || (choices.length ? !choices.includes(argument.value)
        : declaration.value_kind !== 'value/text')) {
      refuse('ViolatedConstraint', 'This Face action input has no supported browser text form.');
    }
    return { name: argument.name, value: argument.value };
  });
}

// Resolve an edit against the checker's fresh projection, never a guessed Gear suffix.
export function checkedDraftPlacement(before, {subjects,children,fact}, kind) {
  const known = new Set(before.subjects.map(s => s.identity));
  const added = [...subjects.values()].filter(s => !known.has(s.identity) && fact(s,'kind-id') === kind);
  if (added.length !== 1) throw new Error('Expected one new ' + kind);
  const [gear] = added;
  function port(direction) {
    const ports = children(gear.identity,'Port').filter(p => fact(p,'direction') === direction);
    const id = fact(ports[0],'semantic-id');
    if (!id || ports.length !== 1) throw new Error('Expected one ' + direction + ' Port');
    return id;
  }
  return {gear:fact(gear,'semantic-id'),port};
}

// Named overrides disambiguate repeated defaults.
export function bareMapping(prior, next) {
  const source = next.source.replace(/(math\/map-quantity)\([^()\n]*\)\n}\n$/, '$1\n}\n');
  if (source === next.source || !source.startsWith(prior.source.slice(0,-2))) throw new Error('Expected a direct mapping');
  return {kind:'Replace',source};
}

// Only one numeral and one unit token may enter Source. Resolution, range,
// physical meaning and acceptance belong to the normal checked draft.
export function quantityCord(source, sink, value, unit) {
  const from = /^port\/making\/(literal(?:-\d+)?)\/output\/value$/.exec(source);
  const to = /^port\/making\/(wrap-quantity(?:-\d+)?)\/input\/in$/.exec(sink);
  if (!from || !to || !/^\d+(?:\.\d+)?$/.test(value) || !/^[\p{L}°%‰]+$/u.test(unit)) {
    refuse('InvalidQuantity','Enter a nonnegative decimal and a single unit symbol.');
  }
  return '    ' + from[1] + '.value >> (' + value + unit + ') >> ' + to[1] + '.in';
}

// Recover only our exact spelling with BOTH links to the same checked expression.
export function bindQuantityCords(text, edges, parents, fact) {
  const via = new Map();
  for (const {source,sink} of edges) {
    for (const [port,other] of [[source,sink],[sink,source]]) {
      const gear = parents.get(other);
      if (fact(gear,'kind-id')?.startsWith('conduitese/pure-expression/')) {
        const id = fact(port,'semantic-id');
        via.set(id,via.has(id) ? null : gear);
      }
    }
  }
  for (const [line,a,value,unit,b] of text.matchAll(/^    (literal(?:-\d+)?)\.value >> \((\d+(?:\.\d+)?)([\p{L}°%‰]+)\) >> (wrap-quantity(?:-\d+)?)\.in$/gmu)) {
    const from = 'port/making/' + a + '/output/value';
    const to = 'port/making/' + b + '/input/in';
    const expr = via.get(from);
    if (expr && expr === via.get(to)) expr.fixed = {line,value,unit,from,to};
  }
}
