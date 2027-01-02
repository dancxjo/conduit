import { acquireBrowserWallpaper } from "./browser-wallpaper-acquisition.mjs";

const PROFILE = "media/image-rgba8@1";
const ACCESS = "conduit.resource/image-content@1";

/** Bind the prepared image bytes to the exact references exposed by the Host. */
export async function prepareBrowserWallpaperDeck({ fetch, latestDate, signal }) {
  const prepared = await acquireBrowserWallpaper({ fetch, latestDate, signal });
  if (!prepared.photos) return Object.freeze({ reason: prepared.reason });

  const images = new Map();
  const metadata = prepared.photos.map(photo => {
    const { identity, version, width, height, pixels } = photo;
    const reference = Object.freeze({
      identity, version, width, height, bytes: pixels.length,
      contentProfile: PROFILE, accessClass: ACCESS,
    });
    images.set(identity, { reference, pixels });
    return Object.freeze({
      reference,
      title: photo.title,
      caption: "",
      attribution: photo.attribution,
      license: "License not supplied by provider",
      source: `NASA APOD/${photo.date}`,
      imageFrame: `apod/${photo.date}`,
    });
  });

  return Object.freeze({
    metadata: Object.freeze(metadata),
    copyPixels(reference, destination) {
      const image = images.get(reference?.identity);
      if (!image || !(destination instanceof Uint8ClampedArray)) return false;
      const exact = image.reference;
      if (reference.version !== exact.version || reference.width !== exact.width
          || reference.height !== exact.height || reference.bytes !== exact.bytes
          || reference.contentProfile !== exact.contentProfile || reference.accessClass !== exact.accessClass
          || destination.length !== exact.bytes) return false;
      destination.set(image.pixels);
      return true;
    },
    release() {
      images.clear();
    },
  });
}

export function manifestAmbientHome(output, effect, paintWallpaper) {
  if (typeof effect.text !== "string") throw new Error("Ambient Home clock text is unavailable");
  let wallpaper = output.querySelector(":scope > [data-ambient-home-wallpaper]");
  let clock = output.querySelector(":scope > [data-ambient-home-clock]");
  if (!wallpaper || !clock) {
    wallpaper = output.ownerDocument.createElement("div");
    wallpaper.dataset.ambientHomeWallpaper = "";
    clock = output.ownerDocument.createElement("div");
    clock.dataset.ambientHomeClock = "";
    output.replaceChildren(wallpaper, clock);
  }
  paintWallpaper(wallpaper, effect.wallpaper);
  const time = effect.local_time;
  if (typeof time !== "string") {
    clock.textContent = effect.text;
    return;
  }
  let concise = clock.querySelector("time");
  let details = clock.querySelector("[data-home-clock-details]");
  if (!concise || !details) {
    concise = output.ownerDocument.createElement("time");
    const label = output.ownerDocument.createElement("span");
    label.className = "visually-hidden";
    const digits = output.ownerDocument.createElement("span");
    digits.setAttribute("aria-hidden", "true");
    concise.append(label, digits);
    details = output.ownerDocument.createElement("span");
    details.dataset.homeClockDetails = "";
    clock.replaceChildren(concise, details);
  }
  const digits = time.slice(0, 5);
  concise.dateTime = time;
  concise.firstElementChild.textContent = `. Local time ${digits}`;
  concise.lastElementChild.textContent = digits;
  details.textContent = effect.text;
}

// Keep the disclosure control in place while the admitted photograph rotates.
function displayInstant(ticks) {
  const instant = new Date(Number(ticks));
  return Number.isFinite(instant.getTime()) ? instant.toISOString() : `${ticks} ms since the Unix epoch`;
}

export function renderPhotoCaption(label, { title, caption, attribution, license, source,
  selected_at_unix_ms, next_rotation_unix_ms }) {
  if (!label.firstElementChild) {
    const document = label.ownerDocument;
    const credit = document.createElement("span");
    const details = document.createElement("details");
    const summary = document.createElement("summary");
    summary.textContent = "Photo details";
    details.append(summary, document.createElement("p"));
    label.append(credit, details);
  }
  label.firstElementChild.textContent = [title, attribution].filter(Boolean).join(" · ");
  const times = selected_at_unix_ms !== undefined && next_rotation_unix_ms !== undefined
    ? `Selected ${displayInstant(selected_at_unix_ms)} · Next rotation ${displayInstant(next_rotation_unix_ms)}`
    : "";
  label.querySelector("p").textContent = [caption, source, license, times].filter(Boolean).join(" · ");
}

export function manifestWallpaper(output, wallpaper, deck) {
  if (wallpaper?.status === "unavailable") {
    output.textContent = `Wallpaper unavailable: ${wallpaper.reason}`;
    return;
  }
  if (wallpaper?.status !== "available") throw new Error("invalid wallpaper presentation");
  const { reference, title } = wallpaper;
  if (!Number.isInteger(reference?.width) || reference.width < 1 || reference.width > 1024
      || !Number.isInteger(reference.height) || reference.height < 1 || reference.height > 600) {
    throw new Error("wallpaper dimensions exceed the admitted display bound");
  }
  const current = output.querySelector(":scope > figure > canvas");
  const label = current?.parentElement.querySelector("figcaption") ?? output.ownerDocument.createElement("figcaption");
  if (current?.dataset.version === reference.version && current?.dataset.identity === reference.identity) {
    renderPhotoCaption(label, wallpaper);
    return;
  }
  const canvas = output.ownerDocument.createElement("canvas");
  canvas.width = reference.width;
  canvas.height = reference.height;
  canvas.style.maxWidth = "100%";
  canvas.style.height = "auto";
  canvas.dataset.version = reference.version;
  canvas.dataset.identity = reference.identity;
  canvas.setAttribute("role", "img");
  canvas.setAttribute("aria-label", title);
  const context = canvas.getContext("2d");
  if (!context) throw new Error("wallpaper canvas is unavailable");
  const pixels = context.createImageData(reference.width, reference.height);
  if (!deck?.copyPixels?.(reference, pixels.data)) {
    throw new Error("wallpaper resource differs from the admitted image");
  }
  context.putImageData(pixels, 0, 0);
  renderPhotoCaption(label, wallpaper);
  if (current) {
    current.replaceWith(canvas);
    return;
  }
  const figure = output.ownerDocument.createElement("figure");
  figure.style.margin = "0";
  figure.append(canvas, label);
  output.replaceChildren(figure);
}

export function selectHomeMaskSlots(topologies) {
  const slots = new Map();
  if (!Array.isArray(topologies)) return slots;
  for (const topology of topologies) {
    const source = topology.face?.source_placement_id;
    const stages = topology.chains?.[0]?.plan?.fragments?.[0]?.placements;
    if (typeof source !== "string" || stages?.length !== 1) continue;
    const [stage] = stages;
    if (stage.kind_id !== "face/browser-dom-mask") continue;
    slots.set(source, stage.placement_id);
  }
  return slots;
}

const currentHome = new WeakMap();

function bindInspection(root) {
  const button = root.ownerDocument.createElement("button");
  button.type = "button";
  button.dataset.homeInspection = "";
  button.addEventListener("click", () => {
    const current = currentHome.get(root);
    if (current) selectHomeContext(root, current.context === "inspection" ? current.returnContext : "inspection");
  });
  root.addEventListener("keydown", event => {
    const current = currentHome.get(root);
    if (event.key !== "Escape" || current?.context !== "inspection") return;
    event.preventDefault();
    event.stopPropagation();
    selectHomeContext(root, current.returnContext);
    button.focus();
  });
  root.addEventListener("conduit-home-context", event => {
    if ((event.detail === "room" || event.detail === "workspace") && selectHomeContext(root, event.detail)) {
      event.preventDefault();
    }
  });
  root.append(button);
  return button;
}

function selectHomeContext(root, context) {
  const current = currentHome.get(root);
  if (!current || !root.isConnected) return false;
  presentHomeShow(current.bridge, current.play, current.source, root, current.paintWallpaper, context);
  return true;
}

export function presentHomeShow(bridge, play, source, root, paintWallpaper, requestedContext) {
  if (!root?.isConnected) throw new Error("Home Mask slot is unavailable");
  const previous = currentHome.get(root);
  const context = requestedContext ?? previous?.context ?? "workspace";
  const inspection = context === "inspection";
  const returnContext = inspection && previous?.context !== "inspection" ? previous?.context : previous?.returnContext;
  const contextRequest = requestedContext === undefined ? {} :
    { context, prior_show_id: previous?.showId };
  const { value: publication } = bridge.homeFacePrepare({
    active_play_id: play.active_play_id,
    observation_sequence: source.observation_sequence,
    ...contextRequest,
  });
  const { effect } = publication;
  if (publication.active_play_id !== play.active_play_id
      || publication.body_plan_id !== play.plan_id
      || effect.placement_id !== root.dataset.placementId
      || !Number.isSafeInteger(effect.face_revision)) {
    throw new Error("Home Show differs from this Body Play or its selected Mask placement");
  }
  root.setAttribute("role", "group");
  root.setAttribute("aria-label", "Ambient Home");
  root.setAttribute("aria-live", "off");
  manifestAmbientHome(root, source, paintWallpaper);
  const button = root.querySelector(":scope > [data-home-inspection]") ?? bindInspection(root);
  button.textContent = inspection ? "Return to Home" : "Inspect Home";
  button.setAttribute("aria-expanded", String(inspection));
  const caption = root.querySelector("[data-ambient-home-wallpaper] > figure > figcaption");
  const details = caption?.querySelector("details");
  if (details) {
    details.hidden = !inspection;
    details.open = inspection;
  }
  const { value: acknowledged } = bridge.homeFaceAcknowledge({
    show_id: effect.show_id,
    manifestation_id: effect.manifestation_id,
    mask_plan_id: effect.mask_plan_id,
    active_play_id: effect.mask_play.active_play_id,
    placement_id: effect.placement_id,
    face_id: effect.face_id,
    face_revision: String(effect.face_revision),
  });
  if (acknowledged.effect.show_id !== effect.show_id
      || acknowledged.mask_show?.show?.lifecycle !== "Available") {
    throw new Error("Home Mask did not acknowledge its exact Show");
  }
  Object.assign(root.dataset, {
    faceKind: source.face_kind, activePlayId: play.active_play_id,
    observationSequence: source.observation_sequence, showId: effect.show_id,
    faceId: effect.face_id, homeContext: context,
  });
  currentHome.set(root, { bridge, play, source, paintWallpaper, context, returnContext, showId: effect.show_id });
}

export function deckBinding(readers, deck) {
  if (!readers.size) return null;
  const [placement_id, second] = readers.keys();
  return {
    placement_id,
    ...(second === undefined ? {} : { second_placement_id: second }),
    observation: JSON.stringify(deck.metadata ? { metadata: deck.metadata } : { reason: deck.reason }),
  };
}
