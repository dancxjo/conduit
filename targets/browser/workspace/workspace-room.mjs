import { homeMaskSlot, standaloneRoomSlot } from "./workspace-surface.mjs";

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
  let photoSlot, clockSlot, homeSlot;
  const homeReadiness = new MutationObserver(() => { enter.disabled = !homeSlot?.dataset.showId; });
  const borrowed = [];

  function display(slot, frame) {
    const place = root.ownerDocument.createComment('workspace output');
    slot.before(place);
    borrowed.push({ slot, frame, place, hidden: slot.hidden });
    slot.hidden = false;
    frame.append(slot);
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
    clockFrame.hidden = false;
  }

  function selectHomeContext(slot, context) {
    return !slot.dispatchEvent(new CustomEvent("conduit-home-context", { cancelable: true, detail: context }));
  }

  enter.addEventListener('click', () => {
    if (enter.hidden || enter.disabled || !photoSlot?.isConnected || photoSlot.parentElement !== outputs) return;
    if (homeSlot && !selectHomeContext(homeSlot, "room")) return;
    dialog.showModal();
    display(photoSlot, photoFrame);
    if (homeSlot) clockFrame.hidden = true;
    else showClock(clockSlot);
  });
  function closeRoom(returnToWorkspace = true) {
    if (returnToWorkspace && homeSlot) selectHomeContext(homeSlot, "workspace");
    dialog.close();
    restore();
  }

  exit.addEventListener('click', () => closeRoom());
  dialog.addEventListener('cancel', event => {
    event.preventDefault();
    closeRoom();
  });
  dialog.addEventListener('close', () => { if (!dialog.open) restore(); });

  return {
    update(partition, plan) {
      const slots = [...outputs.children, ...borrowed.map(item => item.slot)];
      const nextHome = partition && homeMaskSlot(partition, plan, slots);
      const nextPhoto = nextHome || (partition && standaloneRoomSlot([partition], 'face/ambient-wallpaper-observation', slots));
      const nextClock = nextPhoto && !nextHome && standaloneRoomSlot(plan.plots, 'face/ambient-clock-weather', slots);
      if (dialog.open && nextPhoto && nextPhoto === photoSlot) {
        if (!nextHome) showClock(nextClock);
      } else if (dialog.open) {
        closeRoom(false);
        if (!nextPhoto) heading.focus();
      }
      if (homeSlot !== nextHome) {
        homeReadiness.disconnect();
        if (nextHome) homeReadiness.observe(nextHome, { attributes: true, attributeFilter: ['data-show-id'] });
      }
      homeSlot = nextHome;
      enter.disabled = Boolean(homeSlot && !homeSlot.dataset.showId);
      photoSlot = nextPhoto;
      clockSlot = nextClock;
      enter.hidden = !photoSlot;
    },
  };
}
