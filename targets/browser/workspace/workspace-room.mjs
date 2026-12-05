// Local browser display of the already acquired Face slots. The Body continues
// to own their values, exact placement, updates and retirement.
export function bindRoomDisplay(root) {
  const dialog = root.querySelector('.room-display');
  const enter = root.querySelector('[data-enter-room]');
  const exit = dialog.querySelector('[data-exit-room]');
  const heading = root.querySelector('#surface-title');
  const outputs = root.querySelector('[data-plot-output]');
  const photoFrame = dialog.querySelector('[data-room-photo]');
  const clockFrame = dialog.querySelector('[data-room-clock]');
  let photoSlot, clockSlot;
  const borrowed = [];

  function display(slot, frame) {
    const place = root.ownerDocument.createComment('workspace output');
    slot.before(place);
    borrowed.push({ slot, frame, place, hidden: slot.hidden });
    slot.hidden = false;
    frame.append(slot);
  }

  function findSlot(partitions, kind) {
    const ids = partitions.flatMap(({ plan }) => plan.fragments.flatMap(fragment =>
      fragment.placements.filter(item => item.kind_id === kind).map(item => item.placement_id)));
    const local = [
      ...outputs.children,
      ...borrowed.map(({ slot }) => slot).filter(slot => slot.isConnected),
    ].filter(output => ids.includes(output.dataset.placementId));
    return local.length === 1 ? local[0] : null;
  }

  function restoreSlot(index) {
    const [{ slot, place, hidden }] = borrowed.splice(index, 1);
    if (slot.isConnected && place.isConnected) {
      slot.hidden = hidden;
      place.replaceWith(slot);
    } else {
      slot.remove();
      place.remove();
    }
  }

  function showClock(slot) {
    const current = borrowed.findIndex(({ frame }) => frame === clockFrame);
    if (current !== -1 && borrowed[current].slot === slot) return;
    if (current !== -1) restoreSlot(current);
    clockFrame.replaceChildren();
    if (slot?.parentElement === outputs) {
      display(slot, clockFrame);
    } else {
      clockFrame.textContent = 'A single local clock is unavailable for this display.';
    }
    if (!dialog.contains(root.ownerDocument.activeElement)) exit.focus();
  }

  function restore() {
    while (borrowed.length) restoreSlot(borrowed.length - 1);
    clockFrame.replaceChildren();
  }

  enter.addEventListener('click', () => {
    if (enter.hidden || !photoSlot?.isConnected || photoSlot.parentElement !== outputs) return;
    dialog.showModal();
    display(photoSlot, photoFrame);
    showClock(clockSlot);
  });
  function closeRoom() {
    dialog.close();
    restore();
  }

  exit.addEventListener('click', closeRoom);
  dialog.addEventListener('cancel', event => {
    event.preventDefault();
    closeRoom();
  });
  dialog.addEventListener('close', () => { if (!dialog.open) restore(); });

  return {
    update(partition, plan) {
      const nextPhoto = partition && findSlot([partition], 'face/ambient-wallpaper-observation');
      const nextClock = nextPhoto && findSlot(plan.plots, 'face/ambient-clock-weather');
      if (dialog.open && nextPhoto && nextPhoto === photoSlot) {
        showClock(nextClock);
      } else if (dialog.open) {
        closeRoom();
        if (!nextPhoto) heading.focus();
      }
      photoSlot = nextPhoto;
      clockSlot = nextClock;
      enter.hidden = !photoSlot;
    },
  };
}
