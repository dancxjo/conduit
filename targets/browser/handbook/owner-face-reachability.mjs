import { ownerFacePointerReachable } from "./owner-face-pointer.mjs";

// A conservative admission check for this generic native-control renderer.
// This does not certify arbitrary CSS or another renderer's accessibility tree.
const fail = action => {
  const error = new Error(`No reachable named browser control for Face action ${action.identity}.`);
  error.code = 'RendererActionInaccessible';
  throw error;
};
const normalizedName = value => typeof value === 'string' ? value.replace(/\s+/gu, ' ').trim() : '';
const nativeLabelName = control => [...control.labels].map(label => {
  const text = label.cloneNode(true);
  for (const input of text.querySelectorAll('input,select,textarea')) input.remove();
  return text.textContent;
}).join(' ');
const composedParent = node => node.assignedSlot ?? node.parentElement ?? node.getRootNode().host;
function visiblePath(node, transparentNativeInput = false) {
  let closedDisclosure = false;
  for (let ancestor = node; ancestor; ancestor = composedParent(ancestor)) {
    const style = getComputedStyle(ancestor);
    if (ancestor.hidden || ancestor.inert || ancestor.getAttribute('aria-hidden') === 'true'
      || style.display === 'none' || style.visibility !== 'visible'
      || (Number(style.opacity) === 0 && !(transparentNativeInput && ancestor === node))
      || style.clipPath !== 'none' || style.clip !== 'auto') return false;
    if (ancestor instanceof HTMLDetailsElement && !ancestor.open && ancestor !== node
      && !ancestor.querySelector(':scope > summary')?.contains(node)) {
      const summary = ancestor.querySelector(':scope > summary');
      if (!summary?.textContent.trim() || !visiblePath(summary)) return false;
      closedDisclosure = true;
    }
    // A closed native disclosure is a truthful reachable keyboard path. It
    // hides descendants without making their own boxes currently meaningful.
    if (!closedDisclosure && !(ancestor instanceof HTMLDetailsElement)) {
      const rect = ancestor.getBoundingClientRect();
      const target = node.getBoundingClientRect();
      if (['hidden', 'clip'].includes(style.overflowX) || ['hidden', 'clip'].includes(style.overflowY)) {
        if (target.width && target.height && (target.left < rect.left || target.right > rect.right
          || target.top < rect.top || target.bottom > rect.bottom)) return false;
      }
      if (!rect.width || !rect.height) {
        const enclosing = ancestor.closest('details:not([open])');
        if (!enclosing) return false;
      }
    }
  }
  return true;
}
export function assertOwnerFaceReachability(element, view) {
  const disabled = view.show_state !== 'available' || view.interactions_admitted !== true;
  const certifiedControl = (control, sourceName) => {
    const expected = normalizedName(sourceName);
    const label = control.getAttribute('aria-label');
    return (label === null || (expected && normalizedName(label) === expected))
      && control.tabIndex === 0 && !control.hasAttribute('role')
      && !control.hasAttribute('aria-labelledby') && control.getAttribute('aria-disabled') !== 'true'
      && control.matches(':disabled') === disabled;
  };
  const visibleControl = control => control.matches('input[type=radio]')
    ? visiblePath(control, true) && [...control.labels].some(label => visiblePath(label)
      && ownerFacePointerReachable(label, { allowDeferred: true }))
    : visiblePath(control) && ownerFacePointerReachable(control, { allowDeferred: true });
  for (const action of view.actions.filter(action => action.availability === 'available')) {
    const regions = [...element.shadowRoot.querySelectorAll('[data-owner-action]')]
      .filter(region => region.dataset.ownerAction === action.identity);
    const reachable = regions.some(region => {
      const controls = [...region.querySelectorAll('button,input,select,textarea')];
      const activator = controls.find(control => control.matches('button,input[type=radio]'));
      if (!activator) return false;
      const subject = view.subjects.find(subject => subject.identity === action.target);
      const button = activator.matches('button');
      // A collection button shows the verb beside the item. Its accessible
      // name must include both, while each visible caption matches its source.
      let itemLabel;
      if (button && region.closest('.owner-face-items')) {
        const item = region.closest('li')?.querySelector(':scope > .owner-face-item-name');
        if (subject?.role !== 'Item' || !normalizedName(subject.name) || !item || !visiblePath(item)
          || normalizedName(item.textContent) !== normalizedName(subject.name)
          || !activator.hasAttribute('aria-label')) return false;
        itemLabel = `${action.name} ${subject.name}`;
      }
      const expectedName = button ? action.name : subject ? `${subject.name}${action.explanation ?? ''}` : undefined;
      const actualName = button ? activator.textContent : nativeLabelName(activator);
      if (!normalizedName(expectedName) || normalizedName(actualName) !== normalizedName(expectedName)) return false;
      const inputs = controls.filter(control => control !== activator);
      if (inputs.length !== action.arguments.length) return false;
      return controls.every(control => certifiedControl(control, control === activator ? itemLabel
        : action.arguments[inputs.indexOf(control)]?.value_name) && control.dataset.unavailable !== 'true'
        && visibleControl(control)
        && (control === activator || (control.labels.length > 0
          && [...control.labels].every(label => visiblePath(label))
          && normalizedName(nativeLabelName(control)) === normalizedName(action.arguments[inputs.indexOf(control)]?.value_name))));
    });
    if (!reachable) fail(action);
  }
}
