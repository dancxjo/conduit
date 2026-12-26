// Cooperative local host ownership. A new Boot may reconcile the prior local
// Boot only after acquiring this lock; another live page is not an offline Host.
export async function acquireBrowserBodyContinuity(identity = 'conduit.application/creche-host-state@1/body-session') {
  if (typeof identity !== 'string' || identity.length === 0 || new TextEncoder().encode(identity).length > 512) throw new TypeError('Invalid Body continuity lock identity');
  if (!globalThis.navigator?.locks?.request) throw new Error('This host cannot acquire durable body ownership');
  let release;
  let completed;
  const closed = new Promise(resolve => { release = resolve; });
  await new Promise((resolve, reject) => {
    completed = navigator.locks.request(identity, { ifAvailable: true }, async lock => {
      if (!lock) { reject(new Error('This body is open in another window. Return there or close it before opening here.')); return; }
      resolve();
      await closed;
    }).catch(reject);
  });
  // The browser releases the lock if this document or process is destroyed.
  // Do not release on pagehide: an existing document can return from bfcache.
  return Object.freeze({ async close() { release(); await completed; } });
}

// Retained generation custody, independent of any Body lifecycle permission.
// The caller owns serialization/fencing and acknowledges archives only after
// this existing storage transaction commits. Never refresh an expected
// generation just before publishing: that would erase competing custody.
const archiveKey = ({ ordinal, digest }) => `body-history/${ordinal}-${digest.map(b => b.toString(16).padStart(2, '0')).join('')}`;

export function openBrowserBodyGeneration(storage, key) {
  let generation = null, observed = false;
  return Object.freeze({
    async read() {
      if (observed) throw new Error('Retained generation already read');
      observed = true;
      generation = await storage.readJsonGeneration(key);
      return generation;
    },
    async publish(snapshot, archives) {
      observed = true;
      await storage.compareExchangeJsonBatch(key, generation, [
        ...archives.map(segment => ({ key: archiveKey(segment), value: segment, immutable: true })),
        { key, value: snapshot },
      ]);
      generation = JSON.stringify(snapshot);
    },
  });
}

// Verify the exact retained archive tail before asking Rust to restore it.
export async function requireCommittedBodyArchives(storage, snapshot) {
  const missing = () => new Error('Retained archive is not durably committed');
  const archives = snapshot.pending_archives ?? [], head = snapshot.evidence.compaction;
  if (!Array.isArray(archives) || archives.length > 8) throw new Error('Retained archive list is invalid');
  const tail = archives.at(-1);
  if (tail && (tail.ordinal !== head?.sealed_segments ||
    JSON.stringify(tail.digest) !== JSON.stringify(head.archive_head_digest))) throw missing();
  for (const segment of archives) {
    if (segment?.body_id !== snapshot.evidence.body_id ||
      !Number.isSafeInteger(segment.ordinal) || segment.ordinal < 1 ||
      !Array.isArray(segment.digest) || segment.digest.length !== 32 ||
      segment.digest.some(b => !Number.isInteger(b) || b < 0 || b > 255) ||
      JSON.stringify(await storage.readJson(archiveKey(segment))) !== JSON.stringify(segment)) {
      throw missing();
    }
  }
}
