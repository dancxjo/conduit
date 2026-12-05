// Choose interaction affordances from the exact foreground partition when planned.
export function configureWorkspaceInput(input, plot, partition, unavailableReason, maskPlacements = []) {
  const placements = partition?.plan.fragments.flatMap(fragment => fragment.placements) ?? [];
  const kinds = new Set(partition ? placements.map(placement => placement.kind_id) : plot?.required_kinds ?? []);
  const keyboard = kinds.has('input/keyboard'), pointer = kinds.has('input/pointer-source'), button = kinds.has('input/button');
  const acceptsInput = keyboard || pointer || button;
  const theremin = plot?.name === 'phone-two-axis-controller' || plot?.entry === 'phone-two-axis-controller';
  input.toggleAttribute('data-pocket-theremin', theremin);
  const hasOutput = [...placements, ...maskPlacements].some(placement => placement.resources.some(resource => resource.class_id === 'conduit.resource/face-slot@1'));
  input.hidden = !plot || (!acceptsInput && !hasOutput);
  input.dataset.acceptsInput = String(acceptsInput);
  input.setAttribute('role', keyboard ? 'textbox' : 'group');
  if (keyboard) input.setAttribute('aria-multiline', 'true');
  else input.removeAttribute('aria-multiline');
  input.setAttribute('aria-label', `${acceptsInput ? 'Interact with' : 'Output of'} ${plot?.title ?? 'your plot'}`);
  input.tabIndex = input.disabled || !acceptsInput ? -1 : 0;
  const prompt = input.querySelector('.input-prompt');
  prompt.hidden = input.disabled || !acceptsInput;
  prompt.textContent = theremin ? 'Touch and glide.' : pointer ? 'Choose a position here.' : button ? 'Press here.' : 'Type to begin.';
  if (input.disabled) return unavailableReason || 'This plot is not accepting input.';
  if (kinds.has('text/submit-lines')) return 'Type a message. Press Enter to send.';
  if (keyboard) return 'Type something. Your plot is listening.';
  if (theremin) return 'Glide left ↔ right for pitch. Move up toward the volume loop to mute; move down for a fuller voice.';
  if (pointer) return 'Click a horizontal position to choose a pitch.';
  if (button) return 'Press and release here. Your plot is listening.';
  if (kinds.has('face/ambient-wallpaper-observation')) return 'Current photograph on this browser Host.';
  if (partition && !maskPlacements.length && kinds.has('face/resident-ambient-home')) {
    return 'Room Display is unavailable in this Play. To select it, Lull and Wake with Ambient Home selected.';
  }
  if (partition && !maskPlacements.length && kinds.has('patchbay/accept-interaction')) {
    return 'The interactive Patchbay is unavailable in this Play. To select it, Lull and Wake with Patchbay selected.';
  }
  if (kinds.has('sound/startup-chime')) return 'This plot makes a short sound when eligible. Its playback outcome is in lifecycle evidence.';
  return plot ? 'Watch this plot take shape.' : 'Your body is retained without running plots.';
}


export function homeMaskSlot(partition, plan, slots) {
  const source = partition.plan.fragments.flatMap(fragment => fragment.placements)
    .find(placement => placement.kind_id === 'face/resident-ambient-home');
  if (!source) return null;
  const topology = plan.mask_topologies?.find(item =>
    item.face?.plot?.checked_plot_id === partition.plot.checked_plot_id
    && item.face.source_placement_id === source.placement_id);
  const placements = topology?.chains[0]?.stage_placement_ids;
  if (placements?.length !== 1) return null;
  return slots.find(slot => slot.isConnected && slot.dataset.placementId === placements[0]) ?? null;
}


export function standaloneRoomSlot(partitions, kind, slots) {
  const ids = partitions.flatMap(({ plan }) => plan.fragments.flatMap(fragment =>
    fragment.placements.filter(item => item.kind_id === kind).map(item => item.placement_id)));
  const local = slots.filter(output => output.isConnected && ids.includes(output.dataset.placementId));
  return local.length === 1 ? local[0] : null;
}
