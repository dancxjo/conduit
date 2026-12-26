const DATABASE_NAME = "conduit-browser-host-applications";
const DATABASE_VERSION = 2;
const STORE_NAME = "application-state";
const HOST_IDENTITY_STORE_NAME = "browser-host-identity";
const MAXIMUM_RECORDS = 64;
const MAXIMUM_KEY_BYTES = 256;
const MAXIMUM_VALUE_BYTES = 64 * 1024;
const MAXIMUM_APPLICATION_BYTES = 1024 * 1024;
const MAXIMUM_APPLICATIONS = 16;
const MAXIMUM_HOST_RECORDS = MAXIMUM_APPLICATIONS * MAXIMUM_RECORDS;
const MAXIMUM_HOST_BYTES = MAXIMUM_APPLICATIONS * MAXIMUM_APPLICATION_BYTES;
const IMPLEMENTATION_ID = "browser/indexeddb@1";
const IMPLEMENTATION_REVISION = 1;
const ARTIFACT_ID = "browser-application-storage.mjs@1";

const encoder = new TextEncoder();

export class BrowserStorageRefusal extends Error {
  constructor(code, message, cause) {
    super(message, cause ? { cause } : undefined);
    this.name = "BrowserStorageRefusal";
    this.code = code;
  }
}

function refuse(code, message, cause) {
  throw new BrowserStorageRefusal(code, message, cause);
}

function storageFailure(error, fallback = "StorageUnavailable") {
  if (error?.name === "QuotaExceededError") return new BrowserStorageRefusal("QuotaExhausted", "browser storage quota is exhausted", error);
  return new BrowserStorageRefusal(fallback, "browser durable storage is unavailable", error);
}

function requestResult(request) {
  return new Promise((resolve, reject) => {
    request.addEventListener("success", () => resolve(request.result), { once: true });
    request.addEventListener("error", () => reject(storageFailure(request.error)), { once: true });
  });
}

function transactionComplete(transaction) {
  return new Promise((resolve, reject) => {
    transaction.addEventListener("complete", resolve, { once: true });
    transaction.addEventListener("abort", () => reject(storageFailure(transaction.error)), { once: true });
    transaction.addEventListener("error", () => reject(storageFailure(transaction.error)), { once: true });
  });
}

async function openDatabase(factory) {
  let request;
  try { request = factory.open(DATABASE_NAME, DATABASE_VERSION); }
  catch (error) { throw storageFailure(error); }
  let abandoned = false;
  request.addEventListener("upgradeneeded", () => {
    if (abandoned) { request.transaction.abort(); return; }
    const database = request.result;
    if (!database.objectStoreNames.contains(STORE_NAME)) {
      const store = database.createObjectStore(STORE_NAME, { keyPath: "identity" });
      store.createIndex("application", "applicationIdentity", { unique: false });
    }
    if (!database.objectStoreNames.contains(HOST_IDENTITY_STORE_NAME)) {
      database.createObjectStore(HOST_IDENTITY_STORE_NAME, { keyPath: "identity" });
    }
  });
  return new Promise((resolve, reject) => {
    request.addEventListener("blocked", () => {
      abandoned = true;
      reject(new BrowserStorageRefusal("StorageUnavailable", "browser durable storage upgrade is blocked by another connection"));
    }, { once: true });
    request.addEventListener("success", () => {
      if (abandoned) request.result.close();
      else resolve(request.result);
    }, { once: true });
    request.addEventListener("error", () => reject(storageFailure(request.error)), { once: true });
  });
}

function exactText(value, label, maximumBytes) {
  if (typeof value !== "string" || value.length === 0 || encoder.encode(value).length > maximumBytes) {
    refuse("AdmissionBound", `${label} is outside its admitted bound`);
  }
  return value;
}

function validStoredMetadata(record) {
  const bounded = value => typeof value === "string" && value.length > 0
    && value.length <= MAXIMUM_KEY_BYTES && encoder.encode(value).length <= MAXIMUM_KEY_BYTES;
  return bounded(record.applicationIdentity) && !record.applicationIdentity.includes("\u0000")
    && Number.isSafeInteger(record.applicationVersion) && record.applicationVersion > 0
    && bounded(record.key)
    && (record.immutable === undefined || typeof record.immutable === "boolean")
    && typeof record.packageDigest === "string" && /^sha256:[0-9a-f]{64}$/.test(record.packageDigest)
    && record.identity === `${record.applicationIdentity}@${record.applicationVersion}\u0000${record.key}`;
}

function validStoredValue(record) {
  if (!Number.isSafeInteger(record.valueBytes) || record.valueBytes < 0
    || record.valueBytes > MAXIMUM_VALUE_BYTES) return false;
  if (record.encoding === "bytes") {
    return record.value instanceof ArrayBuffer && record.value.byteLength === record.valueBytes;
  }
  return (record.encoding === undefined || record.encoding === "json")
    && typeof record.value === "string" && record.value.length <= MAXIMUM_VALUE_BYTES
    && encoder.encode(record.value).length === record.valueBytes;
}

export async function openBrowserApplicationStorage(applicationIdentity, applicationVersion, packageDigest, {
  implementationRegistry = [],
  indexedDb = globalThis.indexedDB,
  storageManager = globalThis.navigator?.storage,
} = {}) {
  if (!implementationRegistry.includes(IMPLEMENTATION_ID)) {
    refuse("ImplementationNotSelected", "browser durable storage was not selected into this host profile");
  }
  if (!indexedDb || typeof indexedDb.open !== "function") {
    refuse("StorageUnavailable", "the selected browser durable-storage API is unavailable");
  }
  exactText(applicationIdentity, "application identity", MAXIMUM_KEY_BYTES);
  // The first NUL separates application/version from the caller's record key.
  // An identity containing it could alias and delete another application's key.
  if (applicationIdentity.includes("\u0000")) {
    refuse("AdmissionBound", "application identity contains the storage namespace separator");
  }
  if (!Number.isSafeInteger(applicationVersion) || applicationVersion < 1) {
    refuse("VersionInvalid", "application storage version is invalid");
  }
  if (typeof packageDigest !== "string" || !/^sha256:[0-9a-f]{64}$/.test(packageDigest)) refuse("PackageIdentityInvalid", "application package identity is invalid");
  const database = await openDatabase(indexedDb);
  const prefix = `${applicationIdentity}@${applicationVersion}\u0000`;
  let current = true;
  // Cooperate with schema upgrades/deletion in other connections. Closing does
  // not clear records; it only retires this handle and lets the requester proceed.
  database.addEventListener("versionchange", close);
  database.addEventListener("close", () => { current = false; });

  function requireCurrent() {
    if (!current) refuse("StaleApplicationGeneration", "application storage belongs to a stale package generation");
  }

  async function durability() {
    if (!storageManager || typeof storageManager.persisted !== "function") {
      return Object.freeze({ state: "EvictionStatusUnavailable", persistenceGuaranteed: false });
    }
    try {
      const persisted = await storageManager.persisted();
      return Object.freeze({ state: persisted ? "PersistenceGranted" : "EvictionPossible", persistenceGuaranteed: persisted });
    } catch (error) {
      return Object.freeze({ state: "EvictionStatusUnavailable", persistenceGuaranteed: false, detail: String(error) });
    }
  }

  async function readRecord(key) {
    requireCurrent();
    exactText(key, "application storage key", MAXIMUM_KEY_BYTES);
    const transaction = database.transaction(STORE_NAME, "readonly");
    const record = await requestResult(transaction.objectStore(STORE_NAME).get(prefix + key));
    await transactionComplete(transaction);
    if (!record) {
      const transaction = database.transaction(STORE_NAME, "readonly");
      const retained = await requestResult(transaction.objectStore(STORE_NAME).index("application").getAll(applicationIdentity, MAXIMUM_RECORDS + 1));
      await transactionComplete(transaction);
      if (retained.length > MAXIMUM_RECORDS) refuse("CorruptRecord", "application storage record bound was violated");
      if (retained.some((candidate) => candidate.key === key && candidate.applicationVersion !== applicationVersion)) {
        refuse("VersionMismatch", "retained application storage has an incompatible state version");
      }
      return null;
    }
    if (!validStoredMetadata(record) || record.key !== key
      || record.applicationIdentity !== applicationIdentity || record.applicationVersion !== applicationVersion) {
      refuse("CorruptRecord", "application storage identity changed");
    }
    return record;
  }

  async function readJsonRecord(key) {
    const record = await readRecord(key);
    if (!record) return null;
    if (record.encoding !== undefined && record.encoding !== "json") {
      refuse("ValueKindMismatch", "application storage value is not JSON");
    }
    if (!validStoredValue(record)) {
      refuse("CorruptRecord", "application storage JSON value is malformed");
    }
    return record;
  }

  async function readJson(key) {
    const record = await readJsonRecord(key);
    if (!record) return null;
    try {
      return JSON.parse(record.value);
    } catch {
      refuse("CorruptRecord", "application storage record is malformed");
    }
  }

  // Exact retained representation, not re-stringified JSON. Null is absence.
  async function readJsonGeneration(key) {
    const record = await readJsonRecord(key);
    if (!record) return null;
    try { JSON.parse(record.value); }
    catch { refuse("CorruptRecord", "application storage record is malformed"); }
    return record.value;
  }

  async function writeValue(key, encoding, value, valueBytes, immutable = false, expected) {
    requireCurrent();
    exactText(key, "application storage key", MAXIMUM_KEY_BYTES);
    const transaction = database.transaction(STORE_NAME, "readwrite");
    const store = transaction.objectStore(STORE_NAME);
    const hostRecords = await requestResult(store.getAll(null, MAXIMUM_HOST_RECORDS + 1));
    if (hostRecords.length > MAXIMUM_HOST_RECORDS) {
      transaction.abort();
      refuse("CorruptRecord", "browser Host storage record bound was violated");
    }
    if (hostRecords.some(record => !validStoredMetadata(record) || !validStoredValue(record))) {
      transaction.abort();
      refuse("CorruptRecord", "browser Host storage record identity or byte accounting is malformed");
    }
    const records = hostRecords.filter((record) => record.applicationIdentity === applicationIdentity);
    const currentIdentity = prefix + key;
    const current = records.find((record) => record.identity === currentIdentity);
    if (current && (immutable || current.immutable === true)) {
      // The read and publication share one readwrite transaction. Two publishers
      // cannot both admit the same generation, even from separate connections.
      transaction.abort();
      refuse("PublishedImmutable", "published application bytes cannot be replaced");
    }
    if (expected !== undefined) {
      if (!current && records.some(record => record.key === key)) {
        transaction.abort();
        refuse("VersionMismatch", "retained application storage has an incompatible state version");
      }
      if (current && current.encoding !== "bytes") {
        transaction.abort();
        refuse("ValueKindMismatch", "application storage value is not bytes");
      }
      const matches = expected === null ? !current : current && current.valueBytes === expected.length
        && new Uint8Array(current.value).every((byte, index) => byte === expected[index]);
      if (!matches) {
        transaction.abort();
        refuse("StaleGeneration", "retained bytes changed before publication");
      }
    }
    const nextCount = records.length + (current ? 0 : 1);
    const nextBytes = records.reduce((total, record) => total + record.valueBytes, 0)
      - (current?.valueBytes ?? 0) + valueBytes;
    if (nextCount > MAXIMUM_RECORDS || nextBytes > MAXIMUM_APPLICATION_BYTES) {
      transaction.abort();
      refuse("ApplicationCapacityExhausted", "application storage capacity is exhausted");
    }
    const applications = new Set(hostRecords.map((record) => record.applicationIdentity));
    applications.add(applicationIdentity);
    const nextHostCount = hostRecords.length + (current ? 0 : 1);
    const nextHostBytes = hostRecords.reduce((total, record) => total + record.valueBytes, 0)
      - (current?.valueBytes ?? 0) + valueBytes;
    if (applications.size > MAXIMUM_APPLICATIONS || nextHostCount > MAXIMUM_HOST_RECORDS || nextHostBytes > MAXIMUM_HOST_BYTES) {
      transaction.abort();
      refuse("HostCapacityExhausted", "browser Host storage capacity is exhausted");
    }
    store.put({
      identity: currentIdentity,
      applicationIdentity,
      applicationVersion,
      packageDigest,
      key,
      encoding,
      value,
      valueBytes,
      immutable,
    });
    await transactionComplete(transaction);
  }

  async function writeJson(key, value) {
    requireCurrent();
    exactText(key, "application storage key", MAXIMUM_KEY_BYTES);
    let encoded;
    try { encoded = JSON.stringify(value); }
    catch (error) { refuse("ValueEncoding", "application storage value is not JSON encodable", error); }
    if (typeof encoded !== "string") refuse("ValueEncoding", "application storage value is not JSON encodable");
    const valueBytes = encoder.encode(encoded).length;
    if (valueBytes > MAXIMUM_VALUE_BYTES) refuse("ValueBound", "application storage value exceeds its admitted bound");
    await writeValue(key, "json", encoded, valueBytes);
  }

  // Commit related evidence records as one crash-safe storage transition.
  // Immutable entries are idempotent only when their exact bytes already exist.
  async function writeJsonBatch(entries) {
    return writeJsonBatchChecked(entries);
  }

  // A storage realization primitive only, not permission to adopt a workset.
  // The caller owns the staged revision and ensures its semantic generation advances.
  async function compareExchangeJsonBatch(key, expected, entries) {
    exactText(key, "application storage key", MAXIMUM_KEY_BYTES);
    if (expected !== null) {
      if (typeof expected !== "string") refuse("ValueEncoding", "expected JSON generation must be exact text or null");
      if (encoder.encode(expected).length > MAXIMUM_VALUE_BYTES) refuse("ValueBound", "expected generation exceeds its admitted bound");
      try { JSON.parse(expected); }
      catch { refuse("ValueEncoding", "expected generation is not JSON"); }
    }
    return writeJsonBatchChecked(entries, { key, expected });
  }

  async function writeJsonBatchChecked(entries, comparison) {
    requireCurrent();
    if (!Array.isArray(entries) || entries.length < 1 || entries.length > MAXIMUM_RECORDS) refuse("AdmissionBound", "application storage batch is outside its admitted bound");
    const prepared = entries.map(({ key, value, immutable = false }) => {
      exactText(key, "application storage key", MAXIMUM_KEY_BYTES);
      let encoded;
      try { encoded = JSON.stringify(value); }
      catch (error) { refuse("ValueEncoding", "application storage value is not JSON encodable", error); }
      if (typeof encoded !== "string") refuse("ValueEncoding", "application storage value is not JSON encodable");
      const valueBytes = encoder.encode(encoded).length;
      if (valueBytes > MAXIMUM_VALUE_BYTES) refuse("ValueBound", "application storage value exceeds its admitted bound");
      return { key, encoded, valueBytes, immutable: immutable === true };
    });
    if (new Set(prepared.map(entry => entry.key)).size !== prepared.length) refuse("DuplicateKey", "application storage batch repeats a key");
    if (comparison && !prepared.some(entry => entry.key === comparison.key)) refuse("AdmissionBound", "compared generation must be replaced in the batch");
    const transaction = database.transaction(STORE_NAME, "readwrite");
    const store = transaction.objectStore(STORE_NAME);
    const hostRecords = await requestResult(store.getAll(null, MAXIMUM_HOST_RECORDS + 1));
    if (hostRecords.length > MAXIMUM_HOST_RECORDS) { transaction.abort(); refuse("CorruptRecord", "browser Host storage record bound was violated"); }
    if (hostRecords.some(record => !validStoredMetadata(record) || !validStoredValue(record))) {
      transaction.abort();
      refuse("CorruptRecord", "browser Host storage record identity or byte accounting is malformed");
    }
    const records = hostRecords.filter(record => record.applicationIdentity === applicationIdentity);
    const next = new Map(records.map(record => [record.identity, record]));
    // The same readwrite transaction observes and replaces the generation.
    // No read outside this transaction authorizes the following archive writes.
    if (comparison) {
      const current = next.get(prefix + comparison.key);
      if (!current && records.some(record => record.key === comparison.key)) {
        transaction.abort(); refuse("VersionMismatch", "retained application storage has an incompatible state version");
      }
      if (current && current.encoding !== undefined && current.encoding !== "json") {
        transaction.abort(); refuse("ValueKindMismatch", "application storage value is not JSON");
      }
      if (current && current.immutable === true) {
        transaction.abort(); refuse("PublishedImmutable", "published application bytes cannot be replaced");
      }
      const matches = comparison.expected === null ? !current : current?.value === comparison.expected;
      if (!matches) { transaction.abort(); refuse("StaleGeneration", "retained JSON changed before publication"); }
    }
    for (const entry of prepared) {
      const identity = prefix + entry.key;
      const current = next.get(identity);
      if (current?.immutable === true && (current.encoding !== "json" || current.value !== entry.encoded)) { transaction.abort(); refuse("PublishedImmutable", "published application bytes cannot be replaced"); }
      next.set(identity, { identity, applicationIdentity, applicationVersion, packageDigest, key: entry.key, encoding: "json", value: entry.encoded, valueBytes: entry.valueBytes, immutable: entry.immutable || current?.immutable === true });
    }
    const nextBytes = [...next.values()].reduce((total, record) => total + record.valueBytes, 0);
    const nextHostCount = hostRecords.length - records.length + next.size;
    const nextHostBytes = hostRecords.filter(record => record.applicationIdentity !== applicationIdentity).reduce((total, record) => total + record.valueBytes, 0) + nextBytes;
    if (next.size > MAXIMUM_RECORDS || nextBytes > MAXIMUM_APPLICATION_BYTES) { transaction.abort(); refuse("ApplicationCapacityExhausted", "application storage capacity is exhausted"); }
    if (nextHostCount > MAXIMUM_HOST_RECORDS || nextHostBytes > MAXIMUM_HOST_BYTES) { transaction.abort(); refuse("HostCapacityExhausted", "browser Host storage capacity is exhausted"); }
    for (const entry of prepared) store.put(next.get(prefix + entry.key));
    await transactionComplete(transaction);
  }

  async function readBytes(key) {
    const record = await readRecord(key);
    if (!record) return null;
    if (record.encoding !== "bytes") {
      refuse("ValueKindMismatch", "application storage value is not bytes");
    }
    if (!(record.value instanceof ArrayBuffer) || record.value.byteLength !== record.valueBytes
      || record.valueBytes > MAXIMUM_VALUE_BYTES) {
      refuse("CorruptRecord", "application storage byte value is malformed");
    }
    return new Uint8Array(record.value.slice(0));
  }

  async function writeBytes(key, value) {
    return storeBytes(key, value, false);
  }

  // A storage realization primitive, not Resource admission or authority.
  // The caller must supply the exact admitted generation key.
  async function publishBytes(key, value) {
    return storeBytes(key, value, true);
  }

  // Compare the entire prior generation inside the publication transaction.
  // Null means absent. An empty generation is still a committed value.
  async function compareExchangeBytes(key, expected, value) {
    if (expected !== null) {
      if (!(expected instanceof Uint8Array) || !(expected.buffer instanceof ArrayBuffer)) {
        refuse("ValueEncoding", "expected generation must be bytes or null");
      }
      if (expected.byteLength > MAXIMUM_VALUE_BYTES) refuse("ValueBound", "expected generation exceeds its admitted bound");
    }
    return storeBytes(key, value, false, expected === null ? null : new Uint8Array(expected));
  }

  async function storeBytes(key, value, immutable, expected) {
    requireCurrent();
    exactText(key, "application storage key", MAXIMUM_KEY_BYTES);
    if (!(value instanceof Uint8Array) || !(value.buffer instanceof ArrayBuffer)) {
      refuse("ValueEncoding", "application storage byte value must be a Uint8Array");
    }
    const valueBytes = value.byteLength;
    if (valueBytes > MAXIMUM_VALUE_BYTES) {
      refuse("ValueBound", "application storage value exceeds its admitted bound");
    }
    const copy = value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength);
    await writeValue(key, "bytes", copy, valueBytes, immutable, expected);
  }

  async function deleteJson(key) {
    requireCurrent();
    exactText(key, "application storage key", MAXIMUM_KEY_BYTES);
    const transaction = database.transaction(STORE_NAME, "readwrite");
    transaction.objectStore(STORE_NAME).delete(prefix + key);
    await transactionComplete(transaction);
  }

  async function clearApplication() {
    requireCurrent();
    const transaction = database.transaction(STORE_NAME, "readwrite");
    const store = transaction.objectStore(STORE_NAME);
    const records = await requestResult(store.index("application").getAll(applicationIdentity, MAXIMUM_RECORDS + 1));
    if (records.length > MAXIMUM_RECORDS) {
      transaction.abort();
      refuse("CorruptRecord", "application storage record bound was violated");
    }
    for (const record of records) store.delete(record.identity);
    await transactionComplete(transaction);
  }

  function close() {
    if (!current) return;
    current = false;
    database.close();
  }

  return Object.freeze({
    schema: "conduit.browser/application-storage@1",
    state: "Initialized",
    implementationId: IMPLEMENTATION_ID,
    implementationRevision: IMPLEMENTATION_REVISION,
    artifactId: ARTIFACT_ID,
    applicationIdentity,
    applicationVersion,
    packageDigest,
    bounds: Object.freeze({
      maximumRecords: MAXIMUM_RECORDS,
      maximumKeyBytes: MAXIMUM_KEY_BYTES,
      maximumValueBytes: MAXIMUM_VALUE_BYTES,
      maximumApplicationBytes: MAXIMUM_APPLICATION_BYTES,
      maximumApplications: MAXIMUM_APPLICATIONS,
      maximumHostRecords: MAXIMUM_HOST_RECORDS,
      maximumHostBytes: MAXIMUM_HOST_BYTES,
    }),
    durability,
    readJson,
    readJsonGeneration,
    writeJson,
    writeJsonBatch,
    compareExchangeJsonBatch,
    readBytes,
    writeBytes,
    publishBytes,
    compareExchangeBytes,
    deleteJson,
    clearApplication,
    close,
  });
}
