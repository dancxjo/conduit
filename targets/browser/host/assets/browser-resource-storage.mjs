import { BrowserStorageRefusal } from "./browser-application-storage.mjs";

// Matches the runtime's bounded snapshot record envelope, including metadata.
export const MAXIMUM_RESOURCE_RECORD_BYTES = 4780;
const scopeFields = ["host_id", "boot_id", "active_play_id", "placement_id", "request_sequence"];
function refuse(code, message) { throw new BrowserStorageRefusal(code, message); }

/** Execute one kernel-issued effect under the caller's exact pending scope.
 * The Rust runtime owns Resource/authority admission and record validation.
 * This adapter only transfers opaque bytes through the selected storage API.
 */
export async function executeResourceStorageEffect(storage, effect, pendingScope) {
  if (effect?.schema !== "conduit.browser/resource-effect@1") {
    refuse("InvalidResourceEffect", "unsupported Resource effect schema");
  }
  for (const field of scopeFields) {
    const value = pendingScope?.[field];
    const valid = field === "request_sequence"
      ? Number.isSafeInteger(value) && value >= 0 && value <= 0xffffffff
      : typeof value === "string" && value.length > 0 && value.length <= 256;
    if (!valid || effect[field] !== value) refuse("StaleResourceEffect", "Resource effect differs from the exact pending request");
  }
  if (typeof effect.key !== "string" || !/^resource\/[0-9a-f]{64}$/.test(effect.key)) {
    refuse("InvalidResourceEffect", "Resource effect has an invalid bounded storage key");
  }
  if (effect.effect_kind === "resource-publish") {
    const record = effect.record;
    if (!Array.isArray(record) || record.length === 0 || record.length > MAXIMUM_RESOURCE_RECORD_BYTES
      || !Array.from(record).every((byte) => Number.isInteger(byte) && byte >= 0 && byte <= 255)) {
      refuse("ResourceRecordBound", "Resource publication record is outside its byte contract");
    }
    if (typeof storage?.publishBytes !== "function") {
      refuse("ImplementationNotSelected", "immutable byte publication is not installed");
    }
    await storage.publishBytes(effect.key, new Uint8Array(record));
    return Object.freeze({ status: "completed", record: null });
  }
  if (effect.effect_kind === "resource-read") {
    if (effect.record !== null) {
      refuse("InvalidResourceEffect", "Resource read has the wrong input");
    }
    if (typeof storage?.readBytes !== "function") {
      refuse("ImplementationNotSelected", "byte reading is not installed");
    }
    const record = await storage.readBytes(effect.key);
    if (record === null) refuse("ResourceMissing", "the exact Resource generation is absent");
    if (!(record instanceof Uint8Array) || record.length === 0 || record.length > MAXIMUM_RESOURCE_RECORD_BYTES) {
      refuse("ResourceRecordBound", "stored Resource record exceeds the admitted envelope");
    }
    return Object.freeze({ status: "completed", record });
  }
  refuse("InvalidResourceEffect", "unknown Resource storage operation");
}

// A fresh writer nonce fences the previous Play even when recovery preserves
// the exact revision. The digest covers the stable slot and the whole record.
async function digest(bytes) {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}

// One runtime owns one active Boot. A replacement Play claims its cell
// with a fresh writer token. No volatile value is sent to IndexedDB.
const residences = new WeakMap();
function volatileWriter({ api, hostId, bootId, wakeId }, duration, plot, gear) {
  if (!api || !["boot", "wake"].includes(duration)
      || ![hostId, bootId, wakeId].every(id => typeof id === "string" && id.length && id.length <= 256)) {
    refuse("InvalidResourceEffect", "missing KEEP scope");
  }
  const writer = {};
  return (body, sequence, limit, value) => {
    let residence = residences.get(api);
    if (sequence === 0) {
      if (!residence || residence.hostId !== hostId || residence.bootId !== bootId) {
        residence = { hostId, bootId, cells: new Map() };
        residences.set(api, residence);
      }
      for (const [key, cell] of residence.cells) {
        if (cell.body === body && cell.wake && cell.wake !== wakeId) residence.cells.delete(key);
      }
    }
    const key = JSON.stringify([body, duration, plot, gear, limit]);
    const cells = residence.cells;
    let cell = cells.get(key);
    if (sequence === 0) {
      if (!cell) {
        if (cells.size >= 4) refuse("QuotaExhausted", "volatile KEEP slots exhausted");
        cell = { body, wake: duration === "wake" ? wakeId : null, bytes: new Uint8Array(limit) };
        cells.set(key, cell);
      } else {
        value = cell.bytes.slice(0, cell.length);
      }
      cell.writer = writer;
    } else if (cell?.writer !== writer) {
      refuse("StaleGeneration", "retired KEEP writer");
    }
    cell.bytes.set(value);
    cell.length = value.length;
    return value;
  };
}

export function prepareStateSlot(storage, placement, checkedPlot, scope) {
  const volatile = placement.implementation_id === "browser/volatile-state@1";
  const duration = placement.configuration?.find(entry => entry.key === "retained-duration")?.value?.Text;
  if ((!volatile && (storage?.implementationId !== "browser/indexeddb@1" || storage.state !== "Initialized"
      || typeof storage.readBytes !== "function" || typeof storage.compareExchangeBytes !== "function"
      || placement.implementation_id !== "browser/indexeddb-body-state@1" || (duration && duration !== "body")))
      || placement.kind_id !== "state/value" || placement.host_calls?.length !== 1
      || placement.host_calls[0].contract_id !== "conduit.host/browser-body-state@1"
      || !checkedPlot || !placement.gear_id) refuse("InvalidResourceEffect", "KEEP requires its admitted Back");
  const write = volatile ? volatileWriter(scope ?? {}, duration, checkedPlot, placement.gear_id) : null;
  let expected = null;
  let sequence = 0;
  let key, slot, owner, capacity;
  return async (effect, body, signal) => {
    const limit = effect.maximum_output_bytes;
    if (effect.schema !== "conduit.browser/body-state-effect@1" || effect.checked_plot_id !== checkedPlot
        || effect.gear_id !== placement.gear_id || effect.placement_id !== placement.placement_id
        || !body || effect.request_sequence !== sequence || !Number.isInteger(limit) || limit < 1 || limit > 4096
        || (sequence !== 0 && (owner !== body || capacity !== limit))) {
      refuse("StaleResourceEffect", "KEEP request differs from its bound slot");
    }
    const hex = effect.candidate_hex;
    if (typeof hex !== "string" || hex.length > limit * 2 || hex.length % 2 || /[^0-9a-f]/.test(hex)) {
      refuse("InvalidResourceEffect", "invalid KEEP value");
    }
    let value = Uint8Array.from(hex.match(/../g) ?? [], pair => Number.parseInt(pair, 16));
    if (write) {
      signal.throwIfAborted();
      const result = write(body, sequence, limit, value);
      owner = body;
      capacity = limit;
      sequence++;
      return result;
    }
    // Reserve the entire application-accounted envelope before first Current.
    // The browser may still evict the database or deny physical storage.
    const header = 52;
    if (sequence === 0) {
      owner = body;
      capacity = limit;
      slot = await digest(new TextEncoder().encode(JSON.stringify(["state/value@1", body, checkedPlot, placement.gear_id, limit])));
      key = "keep/" + Array.from(slot, byte => byte.toString(16).padStart(2, "0")).join("");
      expected = await storage.readBytes(key);
      if (expected !== null) {
        if (expected.length !== header + limit) refuse("CorruptRecord", "invalid KEEP envelope");
        const checksum = await digest(new Uint8Array([...slot, ...expected.subarray(32)]));
        const length = new DataView(expected.buffer, expected.byteOffset).getUint32(48, true);
        if (length > limit || !checksum.every((byte, i) => byte === expected[i])) refuse("CorruptRecord", "invalid KEEP generation");
        value = expected.slice(header, header + length);
      }
    }
    const record = new Uint8Array(header + limit);
    crypto.getRandomValues(record.subarray(32, 48));
    new DataView(record.buffer).setUint32(48, value.length, true);
    record.set(value, header);
    record.set(await digest(new Uint8Array([...slot, ...record.subarray(32)])));
    // Cancellation may prevent dispatch. Once dispatched, the transaction
    // decides the outcome. A late abort cannot undo a committed generation.
    signal.throwIfAborted();
    await storage.compareExchangeBytes(key, expected, record);
    expected = record;
    sequence++;
    return value;
  };
}
