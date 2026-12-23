import { prepareBrowserBodyHost } from "../../../targets/browser/host/assets/browser-body-host.mjs";
import { renderPatchbayPublication } from "../sdk/browser-sdk-patchbay.mjs";
import { presentCanvas, bindWorkspacePatchbay, checkedWorkspaceTerminal, cleanupWorkspacePlay } from "./workspace-play-owner.mjs";

export function openWorkspacePlay({ host, session, storage, source, planningLines, inputTarget, outputRoot, foregroundPlot, onState,
  faceRootFor, onApplicationEvent, onPatchbayOwnerRequest,
  onPatchbayPublication = renderPatchbayPublication,
  onTutorialPresenterRequest,
  prepareExternal = async () => null, acquireBody = prepareBrowserBodyHost }) {
  let adapter = null, external = null, proposal = null, started = null, terminal = null, transition = false;
  let playbackState = null, rendererRetired = false, activeStem = null;
  const publish = (state, detail = '', error = null) => {
    playbackState = state;
    onState({ state, detail, play: started?.play, terminal,
      proposal, refusal: error ? { code: typeof error.code === 'string' ? error.code : error.name, message: error.message } : null });
  };
  const bindPatchbay = (owner, admitted) => bindWorkspacePatchbay(owner, admitted,
    () => adapter === owner && started === admitted && !terminal && !rendererRetired
      && ['Playing', 'Idle'].includes(playbackState));
  const requireTerminal = receipt => { terminal = checkedWorkspaceTerminal(receipt, started?.play.active_play_id); };
  const stop = async () => {
    await external?.close();
    external = null;
    const closed = adapter.close();
    if (!terminal) requireTerminal(closed?.receipt);
    adapter = null;
    await session.lull(started.play);
    await activeStem?.afterLull();
    activeStem = null;
  };
  if (session.current()?.state === 'FULFILLED') {
    publish('Fulfilled', 'This body is complete. Its biography remains available for inspection.');
  } else {
    publish('Lulled', 'This body is retained. Wake it to start its plots.');
  }
  return Object.freeze({
    async wake(authorizeAudio = false, stemProvider) {
      if (adapter || transition) return;
      transition = true; terminal = null; started = null; rendererRetired = false;
      publish('Preparing', 'Checking the installed plots');
      try {
        if (typeof onPatchbayPublication !== 'function') throw new Error('canonical Patchbay requires a selected browser Face renderer');
        proposal = await session.propose(source, planningLines(), authorizeAudio);
        publish('Preparing', 'Acquiring the required capabilities');
        external = await prepareExternal(proposal);
        let patchbay = null;
        adapter = await acquireBody({ api: host.runtime, hostId: host.hostId, bootId: host.bootId, proposal,
          inputTarget, outputRoot, foregroundPlot, faceRootFor, onApplicationEvent, onPatchbayOwnerRequest,
          onPatchbayPublication: request => {
            if (!patchbay || patchbay.state !== 'playing') throw new Error('Patchbay Play is unavailable');
            return onPatchbayPublication({ ...request, play: patchbay, present: context => presentCanvas({ ...context, author: session.checkDraft }), storage });
          },
          onTutorialPresenterRequest, stemProvider, storage,
          externallyManagedPlanIds: external ? [external.planId] : [] });
        started = adapter.start(1);
        patchbay = bindPatchbay(adapter, started);
        await session.started(started);
        activeStem = stemProvider;
        await external?.updateContext?.();
        publish('Playing', 'Plots are awake');
        const running = adapter;
        const localRun = adapter.run().catch(error => {
          if (error?.code !== 'InputContinuityLost') throw error;
          if (adapter !== running || terminal) return;
          // Only the local dispatcher lost continuity. Retain its exact
          // terminal receipt until the operator retires the Body realization.
          requireTerminal(running.close()?.receipt);
          publish('Failed', `${error.message} Lull and wake the Body to acquire fresh input.`, error);
        });
        const externalRun = external?.run();
        Promise.all([localRun, externalRun]).then(([receipt, externalReceipt]) => {
          if (adapter !== running || terminal) return;
          if (external && (externalReceipt?.disposition !== 'completed' ||
              externalReceipt.active_play_id !== external.identity.active_play_id)) {
            throw new Error('The external Plot did not supply its exact terminal outcome');
          }
          if (receipt?.schema === 'conduit.browser/pending-effects@1' && receipt.disposition === 'quiescent_awaiting_input' && receipt.active_play_id === started.play.active_play_id && receipt.pending_effects === 0) {
            publish('Idle', 'Its plots are awake. Their current work has finished.');
            return;
          }
          requireTerminal(receipt);
          publish(receipt.disposition === 'completed' ? 'Completed' : receipt.disposition === 'cancelled' ? 'Cancelled' : 'Failed');
        }).catch(error => {
          if (adapter !== running || terminal) return;
          publish('Failed', error.message, error);
        });
      } catch (error) {
        const cleanup = await cleanupWorkspacePlay({ external, adapter, started, session, error, requireTerminal });
        ({ external, adapter } = cleanup);
        const { cleanupError } = cleanup;
        if (session.persistenceFailure()) {
          publish(terminal ? 'Stopped' : 'Refused', `Your body could not be saved. ${terminal ? 'Its plots have stopped. ' : ''}Reopen to recover the last saved state. ${error.message}`, error);
        } else {
          publish(adapter ? 'Failed' : 'Refused', [error.message, cleanupError?.message].filter(Boolean).join(' · '), error);
        }
      } finally { transition = false; }
    },
    async lull() {
      if (!adapter || transition) return;
      transition = true;
      try {
        await stop();
        publish('Lulled', 'Your body is retained. Its plots can wake again.');
      } catch (error) {
        publish(terminal ? 'Stopped' : 'Failed', terminal
          ? `Its plots have stopped, but your body could not be saved. Reopen to recover the last saved state. ${error.message}`
          : error.message, error);
      } finally { transition = false; }
    },
    async fulfill() {
      if (transition) return;
      transition = true;
      try {
        if (adapter) await stop();
        if (session.current().state !== 'LULLED') throw new Error('The current play has not been retired');
        await session.fulfill();
        publish('Fulfilled', 'This body is complete. Its biography remains available for inspection.');
      } catch (error) {
        publish(session.persistenceFailure() ? 'Stopped' : 'Refused', error.message, error);
        throw error;
      } finally { transition = false; }
    },
    async changeWorkset(edit, plot, expectedRevision) {
      if (transition) throw new Error('A body transition is already in progress');
      if (session.persistenceFailure()) throw session.persistenceFailure();
      transition = true;
      try {
        // The view's revision is checked again at the authoritative mutation.
        if (session.current().workload_revision !== expectedRevision) throw new Error('The installed plots changed. Reopen the chooser.');
        if (adapter) await stop();
        if (session.current().state !== 'LULLED') throw new Error('The current play has not been retired');
        await session.changeWorkset(edit, plot, source, expectedRevision);
        publish('Lulled', 'Your installed plots have been saved.');
      } catch (error) {
        publish(session.persistenceFailure() ? 'Stopped' : session.current().state === 'LULLED' ? 'Refused' : 'Failed', error.message, error);
        throw error;
      } finally { transition = false; }
    },
    evidence() { return adapter?.evidence() ?? terminal?.kernel_signs ?? null; },
    close() { rendererRetired = true; void external?.close(); external = null; return adapter?.close(); },
  });
}
