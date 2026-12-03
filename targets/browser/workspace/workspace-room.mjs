// Local browser display of the already acquired Face slots. The Body continues
// to own their values, exact placement, updates and retirement.
export function bindRoomDisplay(root) {
  const dialog = root.querySelector('.room-display');
  const enter = root.querySelector('[data-enter-room]');
  const outputs = root.querySelector('[data-plot-output]');
  const photoFrame = dialog.querySelector('[data-room-photo]');
  const clockFrame = dialog.querySelector('[data-room-clock]');
  let photoSlot, clockSlot;
  const borrowed = [];

  function display(slot, frame) {
    const place = root.ownerDocument.createComment('workspace output');
    slot.before(place);
    borrowed.push({ slot, place, hidden: slot.hidden });
    slot.hidden = false;
    frame.append(slot);
  }

  function findSlot(partitions, kind) {
    const ids = partitions.flatMap(({ plan }) => plan.fragments.flatMap(fragment =>
      fragment.placements.filter(item => item.kind_id === kind).map(item => item.placement_id)));
    const local = Array.from(outputs.children).filter(output => ids.includes(output.dataset.placementId));
    return local.length === 1 ? local[0] : null;
  }

  function restore() {
    for (const { slot, place, hidden } of borrowed.splice(0)) {
      if (slot.isConnected) {
        slot.hidden = hidden;
        place.replaceWith(slot);
      } else {
        place.remove();
      }
    }
    clockFrame.replaceChildren();
  }

  enter.addEventListener('click', () => {
    if (enter.hidden || !photoSlot?.isConnected || photoSlot.parentElement !== outputs) return;
    dialog.showModal();
    display(photoSlot, photoFrame);
    if (clockSlot?.parentElement === outputs) {
      display(clockSlot, clockFrame);
    } else {
      clockFrame.textContent = 'A single local clock is unavailable for this display.';
    }
  });
  dialog.querySelector('[data-exit-room]').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', () => { if (!dialog.open) restore(); });

  return {
    update(partition, plan) {
      if (dialog.open && partition && photoSlot?.isConnected &&
          partition.plan.fragments.some(fragment => fragment.placements.some(
            placement => placement.placement_id === photoSlot.dataset.placementId))) return;
      if (dialog.open) {
        dialog.close();
        restore();
      }
      photoSlot = partition && findSlot([partition], 'face/ambient-wallpaper-observation');
      clockSlot = photoSlot && findSlot(plan.plots, 'face/ambient-clock-weather');
      enter.hidden = !photoSlot;
    },
  };
}
