import { prepareWorkspaceStemProvider } from "./workspace-host-configuration.mjs";
import { bindBrowserRuntimeBridge } from "../../../targets/browser/host/assets/browser-runtime-bridge.mjs";

const encoder = new TextEncoder();

export function openWorkspaceSession({ host, storage }) {
  const { hostId, bootId, profile } = host;
  const bridge = bindBrowserRuntimeBridge(host.runtime, { context: "workspace session runtime" });
  const advertisement = host.membership.advertisement();
  let sequence = 0;
  let write = Promise.resolve();
  let persistenceFailure = null;
  let workspace = null, generation = null, observed = false;
  const request = (action, fields = {}, binary = false) => {
    const { status, outputBytes: output, outputJson: result } = bridge.workspaceRequest({ action, ...fields }, { binary });
    if (!output) throw new Error(status < 0 ? `Workspace refused (${status})` : "Workspace output is unavailable");
    if (status >= 0 && binary) return output;
    if (!result) throw new Error("Workspace output is unavailable");
    if (status < 0) throw Object.assign(new Error(result.message ?? 'Workspace refused'), { code: result.code, refusal: result });
    if (result.schema === 'conduit.workspace/body@1') workspace = result;
    return result;
  };
  const here = { host_id: hostId, boot_id: bootId };
  const call = result => {
    if (result.status < 0) throw new Error(result.outputJson?.message ?? `Body operation refused (${result.status})`);
    return result.outputJson;
  };
  const nextSequence = () => {
    if (sequence >= Number.MAX_SAFE_INTEGER - 2) throw new Error('Body event sequence exhausted');
    return ++sequence;
  };
  const attachHere = () => {
    const parts = [hostId, bootId].map(value => encoder.encode(value));
    const at = nextSequence(); nextSequence();
    return call(bridge.crecheAttachHere(parts[0], parts[1], BigInt(at)));
  };
  const archiveKey = ({ ordinal, digest }) => `body-history/${ordinal}-${digest.map(b => b.toString(16).padStart(2, '0')).join('')}`;
  // Serialize mutation, CAS and archive ACK.
  const enqueue = operation => {
    const result = write.then(() => {
      if (persistenceFailure) throw persistenceFailure;
      return operation();
    });
    write = result.then(() => {}, () => {});
    return result;
  };
  const settled = async () => {
    await write;
    if (persistenceFailure) throw persistenceFailure;
  };
  const persist = async () => {
    try {
      const snapshot = workspace ? request('Durable') : call(bridge.crecheDurableSnapshot());
      if (!snapshot) return;
      const archives = snapshot.pending_archives ?? [];
      if (profile === 'ephemeral') {
        if (archives.length) throw new Error('Ephemeral Host has no durable archive backing');
        return;
      }
      observed = true;
      await storage.compareExchangeJsonBatch('body-session', generation, [
        ...archives.map(segment => ({ key: archiveKey(segment), value: segment, immutable: true })),
        { key: 'body-session', value: snapshot },
      ]);
      generation = JSON.stringify(snapshot);
      if (archives.length) request('AcknowledgeArchives', { head_digest: archives.at(-1).digest });
    } catch (error) {
      persistenceFailure ??= error;
      throw error;
    }
  };
  const save = () => enqueue(persist);
  const mutate = operation => enqueue(async () => {
    const result = operation();
    await persist();
    return result;
  });
  const retain = (action, fields) => mutate(() => request(action, fields));
  return Object.freeze({
    nextSequence,
    nextMembershipSequence() { const next = nextSequence(); nextSequence(); return next; },
    current() {
      if (!workspace) return call(bridge.crecheCurrent());
      const { evidence, realization } = request('Current');
      const part = evidence.membership.parts.find(part => part.current?.host_id === hostId && part.current?.boot_id === bootId);
      const state = evidence.body.state?.Fulfilled
        ? 'FULFILLED' : evidence.body.state === 'Lulled' ? 'LULLED' : 'AWAKE';
      return { body_id: evidence.body_id, friendly_name: evidence.friendly_name,
        state,
        initial_plots: evidence.body.workset.plots, workload_revision: evidence.body.workload_revision,
        here_part_id: part?.part_id, host_id: part?.current?.host_id, boot_id: part?.current?.boot_id,
        wake_id: realization?.wake.wake_id, plan_id: realization?.plan.plan_id,
        active_play_id: realization?.play?.active_play_id };
    },
    attachHere,
    checkDraft(draft) { return request("PatchbayDraft", { draft }); },
    selectPlot(plot) { return retain('SelectPlot', { plot }); },
    libraryView(source, query, revision, joinedLines = []) { return request('LibraryView', { ...here, source, query, revision, joined_lines: joinedLines }, true); },
    tutorialView(revision, playback) { return request('TutorialView', { revision, playback }, true); },
    tutorialPresenterRequest(request_identity, face_revision, playback) {
      return request('TutorialPresenterInput', { request_identity, face_revision, playback }, true);
    },
    presentTutorialMask(revision, playback) {
      return request('PresentTutorialMask', { ...here, revision, playback });
    },
    acknowledgeTutorialMask(acknowledgement) {
      return request('AcknowledgeTutorialMask', { acknowledgement });
    },
    interactWithTutorialMask(interaction) {
      return request('InteractWithTutorialMask', { interaction });
    },
    tutorialMaskObservation() { return request('TutorialMaskObservation'); },
    tutorialMaskJourney() { return request('TutorialMaskJourney'); },
    beginTutorialMaskJourney() { return request('BeginTutorialMaskJourney'); },
    prepareTutorialMaskAlternate() { return request('PrepareTutorialMaskAlternate'); },
    prepareTutorialMaskReplacement() { return request('PrepareTutorialMaskReplacement'); },
    prepareTutorialMaskRestored() { return request('PrepareTutorialMaskRestored'); },
    invitationView(fields) { return request('InvitationView', fields, true); },
    invitationQr(transfer_uri) { return request('InvitationQr', { transfer_uri }); },
    changeWorkset(edit, plot, source, expected_revision) {
      return retain('ChangeWorkset', { ...here, edit, plot, source, expected_revision });
    },
    async prepareStem(selection, distribution, signal) {
      await settled();
      return prepareWorkspaceStemProvider({ request, here, selection, distribution, signal });
    },
    foreground: () => workspace ? request('Current').foreground : null,
    arrive() { return mutate(() => { if (!workspace) request('Arrive', { advertisement }); }); },
    evidence: () => workspace ? request('Current') : null,
    conversationContext: () => request('ConversationContext'),
    propose(source, joinedLines = [], browserAudioAuthority = false) {
      return mutate(() => {
        const proposal = request('Propose', { ...here, source, joined_lines: joinedLines, browser_audio_authority: browserAudioAuthority });
        request('Current');
        return proposal;
      });
    },
    started(start) { return retain('Started', { ...here, play: start.play, wake_at_start: start.wake_at_start }); },
    lull(play) { return retain('Lull', { ...here, terminated_play: play ?? null }); },
    failed(rejections) { return retain('Failed', { ...here, rejections }); },
    fulfill(attribution = `operator/${hostId}`) {
      return retain('Fulfill', { ...here, attribution, authority_grant_id: `grant/${hostId}/workspace-fulfill` });
    },
    save,
    settled,
    persistenceFailure: () => persistenceFailure,
    inspectInvitation(claim, now = Date.now()) { return request('InspectInvitation', { claim, now_millis: now }); },
    createInvitation(secret, nonce, now = Date.now(), expires = now + 10 * 60_000) {
      return retain('CreateInvitation', { ...here, secret: Array.from(secret), nonce: Array.from(nonce), now_millis: now, expires_at_millis: expires });
    },
    prepareBrowserSpore(selection, imageContentDigest, secret, nonce, now = Date.now(), expires = now + 10 * 60_000) {
      return retain('PrepareBrowserSpore', {
        ...here, secret: Array.from(secret), nonce: Array.from(nonce), now_millis: now, expires_at_millis: expires,
        image_content_digest: imageContentDigest, selection,
      });
    },
    preparePhysicalSpore(targetId, imageContentDigest, reviewedImage, secret, nonce, now = Date.now(), expires = now + 10 * 60_000) {
      return retain('PreparePhysicalSpore', {
        ...here, secret: Array.from(secret), nonce: Array.from(nonce), now_millis: now, expires_at_millis: expires,
        target_id: targetId, image_content_digest: imageContentDigest ?? null,
        reviewed_image: reviewedImage ? Array.from(reviewedImage) : null,
      });
    },
    admitInvitation(advertisement, proof, now = Date.now()) {
      return mutate(() => {
        const receipt = request('AdmitInvitation', { ...here, advertisement, proof, now_millis: now });
        workspace = receipt.body;
        return receipt;
      });
    },
    hostLost(hostId, bootId) {
      return retain('HostLost', { ...here, lost_host_id: hostId, lost_boot_id: bootId });
    },
    openAdmitted(durable) {
      return mutate(() => {
        if (workspace) throw new Error('Close the current body before joining another body');
        request('OpenAdmitted', { evidence: durable.evidence, admission: durable.admission, advertisement, ...here });
        if (durable.foreground) request('SelectPlot', { plot: durable.foreground });
        return workspace;
      });
    },
    restore() { return enqueue(async () => { try {
      if (profile === 'ephemeral') return null;
      if (observed) throw new Error('Retained generation already read');
      observed = true;
      generation = await storage.readJsonGeneration('body-session');
      if (generation === null) return null;
      const snapshot = JSON.parse(generation);
      if (snapshot.schema === 'conduit.workspace/body@1') {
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
        const resumeWake = snapshot.evidence?.body?.state !== 'Lulled'
          && !snapshot.evidence?.body?.state?.Fulfilled;
        request('Restore', { evidence: snapshot.evidence, admission: snapshot.admission ?? null, advertisement, ...here });
        if (snapshot.foreground) request('SelectPlot', { plot: snapshot.foreground });
        await persist();
        return { body: workspace, resume_wake: resumeWake };
      }
      const bytes = encoder.encode(generation);
      const receipt = call(bridge.crecheRestoreDurable(bytes));
      const sequences = [receipt.birth_sequence, ...(snapshot.biography?.records ?? []).map(record => record.sequence)];
      if (sequences.some(value => !Number.isSafeInteger(value) || value < 0)) throw new Error('Retained body sequence is invalid');
      sequence = Math.max(...sequences);
      if (receipt.here_part_id) {
        const restored = attachHere();
        if (restored.host_id !== hostId || restored.boot_id !== bootId) throw new Error('Body membership did not reconcile to this host and Boot');
        await persist();
        return { body: restored, resume_wake: false };
      }
      return { body: receipt, resume_wake: false };
    } catch (error) { persistenceFailure ??= error; throw error; } }); },
  });
}
