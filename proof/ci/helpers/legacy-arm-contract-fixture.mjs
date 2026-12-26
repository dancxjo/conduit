// Existing synthetic fixtures predate the marker. Only their authenticated
// immutable object API shape is mocked; activation tests exercise real trees.
export function legacyArmContractMetadata(endpoint, fixture) {
  const commit = /\/git\/commits\/([a-f0-9]{40})$/.exec(endpoint);
  if (commit) {
    let tree = commit[1]; // Deliberately synthetic oversized-manifest controls.
    try { tree = fixture.git('rev-parse', `${commit[1]}^{tree}`); } catch {}
    return { sha: commit[1], tree: { sha: tree } };
  }
  const tree = /\/git\/trees\/([a-f0-9]{40})$/.exec(endpoint);
  if (tree) {
    let entries = [];
    try {
      entries = fixture.git('ls-tree', tree[1]).split('\n').filter(Boolean).map(row => {
        const match = /^([0-9]+) (\w+) ([a-f0-9]{40})\t(.+)$/.exec(row);
        if (!match) throw new Error('fixture tree parse');
        return { mode: match[1], type: match[2], sha: match[3], path: match[4] };
      });
    } catch {} // Only intentionally synthetic oversized-manifest controls.
    return { sha: tree[1], truncated: false, tree: entries };
  }
}
