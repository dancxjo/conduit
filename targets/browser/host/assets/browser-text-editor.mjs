// DOM is a provisional editing surface. Every committed replacement returns
// through the admitted Host Call; only the next document acknowledges it.
export function openBrowserTextEditor(container) {
  const textarea = container.ownerDocument.createElement("textarea");
  textarea.dataset.conduitTextEditor = "";
  textarea.rows = 6;
  textarea.maxLength = 256;
  container.replaceChildren(textarea);
  const window = container.ownerDocument.defaultView;
  let snapshot = null, pending = null, composing = false, compositionBase = null, closed = false, submitted = null, cancelledComposition = false;
  const page = container.ownerDocument;
  const canRead = () => page.visibilityState !== "hidden" && page.hasFocus?.() !== false;
  let focusLost = !canRead();
  const encoder = new TextEncoder();
  function restore() { textarea.value = snapshot?.text ?? ""; }
  function commit(event) {
    if (focusLost) { restore(); return; }
    if (composing || event?.isComposing || !snapshot) return;
    if (cancelledComposition) { restore(); return; }
    if (!pending) { restore(); return; }
    if (!textarea.value.isWellFormed()) { restore(); textarea.dataset.editDisposition = "invalid-unicode"; return; }
    if (textarea.value.length > 256 || encoder.encode(textarea.value).length > 256) {
      restore(); textarea.dataset.editDisposition = "capacity-refused"; return;
    }
    const base = compositionBase ?? snapshot;
    compositionBase = null;
    if (textarea.value === base.text) return;
    const before = Array.from(base.text), after = Array.from(textarea.value);
    let start = 0, end = before.length, tail = after.length;
    while (start < end && start < tail && before[start] === after[start]) start++;
    while (end > start && tail > start && before[end - 1] === after[tail - 1]) { end--; tail--; }
    const text = encoder.encode(after.slice(start, tail).join(""));
    if (text.length > 256) { restore(); textarea.dataset.editDisposition = "capacity-refused"; return; }
    const bytes = new Uint8Array(16 + text.length), view = new DataView(bytes.buffer);
    view.setBigUint64(0, BigInt(base.revision), true);
    view.setUint32(8, start, true); view.setUint32(12, end, true); bytes.set(text, 16);
    submitted = { typed: "", revision: BigInt(base.revision) + 1n, text: textarea.value, selection: [textarea.selectionStart, textarea.selectionEnd, textarea.selectionDirection] };
    restore();
    textarea.readOnly = true;
    textarea.dataset.editDisposition = "awaiting-authority";
    const request = pending; pending = null; request.cleanup(); request.resolve(bytes);
  }
  // The authoritative textarea is read-only during publication. Keep only a
  // bounded insertion for its exact successor, never an unbounded event queue.
  function typeAhead(event) {
    if (!submitted || focusLost || event.defaultPrevented || event.isComposing ||
        event.ctrlKey || event.altKey || event.metaKey || composing) return;
    const key = event.key === "Enter" ? "\n" : event.key;
    if (!key || key.length > 2 || Array.from(key).length !== 1 || !key.isWellFormed()) return;
    event.preventDefault();
    const [start, end] = submitted.selection;
    const typed = submitted.typed + key;
    const value = submitted.text.slice(0, start) + typed + submitted.text.slice(end);
    if (encoder.encode(value).length <= 256) submitted.typed = typed;
    else textarea.dataset.editDisposition = "capacity-refused";
  }
  function compositionStart() { if (focusLost) return; cancelledComposition = false; composing = true; compositionBase = snapshot; }
  function compositionEnd() { composing = false; queueMicrotask(commit); }
  function blur() {
    if (submitted) submitted.typed = "";
    if (composing) { cancelledComposition = true; composing = false; compositionBase = null; restore(); textarea.dataset.editDisposition = "composition-cancelled"; }
  }
  function windowBlur() {
    focusLost = true; cancelledComposition = true; composing = false; compositionBase = null; submitted = null;
    restore(); textarea.readOnly = true;
    textarea.dataset.editDisposition = "focus-suspended";
  }
  function windowFocus() {
    if (closed || !canRead()) return;
    focusLost = false;
    if (pending) {
      textarea.readOnly = false;
      textarea.dataset.editDisposition = "authoritative";
    }
  }
  const beforeInput = event => { if (!focusLost && !event.isComposing && !/composition/i.test(event.inputType ?? "")) cancelledComposition = false; };
  textarea.addEventListener("keydown", typeAhead);
  textarea.addEventListener("beforeinput", beforeInput);
  textarea.addEventListener("input", commit);
  textarea.addEventListener("compositionstart", compositionStart);
  textarea.addEventListener("compositionend", compositionEnd);
  textarea.addEventListener("blur", blur);
  const visibility = () => page.visibilityState === "hidden" ? windowBlur() : windowFocus();
  page.addEventListener?.("visibilitychange", visibility);
  window.addEventListener("focus", windowFocus);
  window.addEventListener("blur", windowBlur);
  return Object.freeze({
    next(document, signal) {
      if (closed || pending || signal.aborted) return Promise.reject(new Error("editor request cancelled or overlapping"));
      if (typeof document.revision !== "string" || !/^(0|[1-9][0-9]{0,19})$/.test(document.revision) || BigInt(document.revision) > 18446744073709551615n || typeof document.text !== "string" || !document.text.isWellFormed() || document.text.length > 256 || encoder.encode(document.text).length > 256) return Promise.reject(new Error("invalid authoritative document"));
      const selection = [textarea.selectionStart, textarea.selectionEnd, textarea.selectionDirection];
      const same = textarea.value === document.text;
      textarea.value = document.text;
      if (textarea.value !== document.text) {
        restore(); textarea.readOnly = true;
        return Promise.reject(new Error("UnsupportedDocumentRepresentation"));
      }
      snapshot = Object.freeze({ revision: document.revision, text: document.text });
      const accepted = submitted?.text === document.text && submitted.revision === BigInt(document.revision);
      const typed = accepted && !focusLost ? submitted.typed : "";
      if (accepted) textarea.setSelectionRange(...submitted.selection);
      else if (same) textarea.setSelectionRange(...selection);
      submitted = null;
      textarea.setAttribute("aria-label", document.label ?? "Text editor");
      textarea.dataset.revision = String(document.revision);
      textarea.dataset.editDisposition = focusLost ? "focus-suspended" : "authoritative";
      textarea.readOnly = focusLost;
      return new Promise((resolve, reject) => {
        const abort = () => { pending = null; composing = false; compositionBase = null; restore(); textarea.readOnly = true; reject(new Error("editor request cancelled")); };
        signal.addEventListener("abort", abort, { once: true });
        pending = { resolve, reject, cleanup: () => signal.removeEventListener("abort", abort) };
        if (typed) {
          textarea.setRangeText(typed, textarea.selectionStart, textarea.selectionEnd, "end");
          commit();
        }
      });
    },
    close() {
      if (closed) return; closed = true;
      if (pending) { pending.cleanup(); pending.reject(new Error("editor closed")); pending = null; }
      textarea.removeEventListener("keydown", typeAhead);
      textarea.removeEventListener("beforeinput", beforeInput);
      textarea.removeEventListener("input", commit); textarea.removeEventListener("compositionstart", compositionStart);
      textarea.removeEventListener("compositionend", compositionEnd); textarea.removeEventListener("blur", blur);
      page.removeEventListener?.("visibilitychange", visibility);
      window.removeEventListener("focus", windowFocus);
      window.removeEventListener("blur", windowBlur);
      submitted = null; snapshot = null; compositionBase = null;
      textarea.remove();
    },
  });
}
