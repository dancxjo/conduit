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

export function prepareDocumentSlot(storage, placement, checkedPlot) {
  if (storage?.implementationId !== "browser/indexeddb@1" || storage.state !== "Initialized"
      || typeof storage.readBytes !== "function" || typeof storage.compareExchangeBytes !== "function"
      || placement.implementation_id !== "browser/indexeddb-body-document@1"
      || placement.kind_id !== "keep/body-document" || placement.host_calls?.length !== 1
      || placement.host_calls[0].contract_id !== "conduit.host/browser-body-document@1"
      || !checkedPlot || !placement.gear_id) refuse("InvalidResourceEffect", "Body document requires its admitted durable Back");
  let expected = null;
  let sequence = 0;
  let key, slot;
  return async (effect, body, signal) => {
    const limit = effect.maximum_output_bytes;
    if (effect.schema !== "conduit.browser/body-document-effect@1" || effect.checked_plot_id !== checkedPlot
        || effect.gear_id !== placement.gear_id || effect.placement_id !== placement.placement_id
        || !body || effect.request_sequence !== sequence || !Number.isInteger(limit) || limit < 9 || limit > 264) {
      refuse("StaleResourceEffect", "document request differs from its bound slot");
    }
    let document;
    if (sequence === 0) {
      if (effect.candidate_hex !== null) refuse("InvalidResourceEffect", "document recovery must precede edits");
      slot = await digest(new TextEncoder().encode(JSON.stringify(["keep/body-document@1", body, checkedPlot, placement.gear_id, limit])));
      key = "document/" + Array.from(slot, byte => byte.toString(16).padStart(2, "0")).join("");
      expected = await storage.readBytes(key);
      if (expected === null) document = new Uint8Array(8);
      else {
        if (expected.length < 56 || expected.length > limit + 48) refuse("CorruptRecord", "invalid document record length");
        const checksum = await digest(new Uint8Array([...slot, ...expected.subarray(32)]));
        if (!checksum.every((byte, i) => byte === expected[i])) refuse("CorruptRecord", "invalid document record digest");
        document = expected.slice(48);
      }
    } else {
      const hex = effect.candidate_hex;
      if (typeof hex !== "string" || hex.length > limit * 2 || !/^(?:[0-9a-f]{2}){8,264}$/.test(hex)) {
        refuse("InvalidResourceEffect", "invalid document candidate");
      }
      document = Uint8Array.from(hex.match(/../g), pair => Number.parseInt(pair, 16));
    }
    const record = new Uint8Array(48 + document.length);
    crypto.getRandomValues(record.subarray(32, 48));
    record.set(document, 48);
    record.set(await digest(new Uint8Array([...slot, ...record.subarray(32)])));
    signal.throwIfAborted();
    await storage.compareExchangeBytes(key, expected, record);
    expected = record;
    sequence++;
    signal.throwIfAborted();
    return document;
  };
}
