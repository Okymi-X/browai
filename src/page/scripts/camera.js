// Gives a page a picture or a film in the place of the camera, so that a site that needs one
// can be tried. Runs in the page's own world. The page can tell by the name of the camera
// that it is not a real one, and the real one is never opened.
({ origin, type, data }) => {
  const devices = navigator.mediaDevices;
  if (!devices || location.origin !== origin) return;
  const NAME = "Simulated camera (Browai)", ID = "browai-simulated-camera";
  const PER_SECOND = 25, LARGEST = 4096;
  const { getUserMedia } = MediaDevices.prototype;
  let file;

  // What a page asks for is a value, or the best or only one it takes.
  const wish = (given) => [given?.exact ?? given?.ideal ?? given ?? undefined].flat()[0];
  const side = (given) => {
    const wanted = wish(given);
    return wanted > 0 ? Math.min(Math.round(wanted), LARGEST) : 0;
  };

  async function film() {
    const shown = document.createElement("video");
    Object.assign(shown, { muted: true, loop: true, playsInline: true });
    try {
      shown.srcObject = file;
    } catch {
      // Not every engine takes a file there.
      shown.src = URL.createObjectURL(file);
    }
    // A film only runs while it is in the page and not hidden.
    const place = document.createElement("div");
    place.style.cssText = "position:fixed;width:1px;height:1px;opacity:0;pointer-events:none";
    place.ariaHidden = "true";
    place.attachShadow({ mode: "closed" }).append(shown);
    document.documentElement.append(place);
    const end = () => {
      shown.pause();
      place.remove();
    };
    await shown.play().catch((error) => {
      end();
      throw error;
    });
    return { shown, end, width: shown.videoWidth, height: shown.videoHeight };
  }
  async function picture() {
    const shown = await createImageBitmap(file);
    return { shown, end: () => shown.close(), width: shown.width, height: shown.height };
  }

  // As large as asked for. Like a phone, it is held the way the picture is.
  function measure(asked, own) {
    let width = side(asked.width), height = side(asked.height);
    if (!width && !height) return [own.width, own.height];
    width ||= Math.round(height * own.width / own.height);
    height ||= Math.round(width * own.height / own.width);
    const isTurned = (width > height) !== (own.width > own.height);
    const isFixed = asked.width?.exact || asked.height?.exact;
    return isTurned && !isFixed ? [height, width] : [width, height];
  }

  function name(track, told, tracks) {
    const clone = track.clone.bind(track);
    tracks.push(track);
    const values = {
      label: NAME,
      getSettings: () => ({ ...told }),
      applyConstraints: async () => {},
      clone: () => name(clone(), told, tracks),
    };
    for (const [key, value] of Object.entries(values)) {
      Object.defineProperty(track, key, { value, configurable: true });
    }
    return track;
  }

  async function open(asked) {
    file ||= new Blob([Uint8Array.from(atob(data), (c) => c.charCodeAt(0))], { type });
    const own = await (type.startsWith("video/") ? film() : picture());
    const canvas = document.createElement("canvas"), pen = canvas.getContext("2d");
    const [width, height] = [canvas.width, canvas.height] = measure(asked, own);
    const scale = Math.max(width / own.width, height / own.height);
    const [across, down] = [own.width * scale, own.height * scale];
    const paint = () => pen.drawImage(own.shown, (width - across) / 2, (height - down) / 2, across, down);
    paint();
    const [track] = canvas.captureStream(PER_SECOND).getVideoTracks();
    const tracks = [];
    const beat = setInterval(() => {
      if (tracks.some(({ readyState }) => readyState === "live")) return paint();
      clearInterval(beat);
      own.end();
    }, 1000 / PER_SECOND);
    return name(track, {
      deviceId: ID, groupId: ID, facingMode: wish(asked.facingMode) ?? "user",
      width, height, aspectRatio: width / height, frameRate: PER_SECOND,
    }, tracks);
  }

  const own = {
    async getUserMedia(wishes) {
      if (!wishes?.video) return getUserMedia.call(this, wishes);
      const track = await open(wishes.video).catch((error) => {
        throw new DOMException(`The simulated camera does not work: ${error.message}`, "NotReadableError");
      });
      const sound = wishes.audio
        ? new AudioContext().createMediaStreamDestination().stream.getAudioTracks() : [];
      return new MediaStream([track, ...sound]);
    },
    async enumerateDevices() {
      const told = { deviceId: ID, groupId: ID, kind: "videoinput", label: NAME };
      // The real ones are left out, as the engine would ask the person before it names them.
      return [Object.create(MediaDeviceInfo.prototype, Object.getOwnPropertyDescriptors({
        ...told, toJSON: () => told,
      }))];
    },
  };
  for (const [key, value] of Object.entries(own)) {
    Object.defineProperty(MediaDevices.prototype, key, { value, configurable: true, writable: true, enumerable: true });
  }
}
