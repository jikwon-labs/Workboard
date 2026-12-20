// What the web app asks the browser for that Rust can't reach by itself:
// huddles (LiveKit's browser client, loaded when the first huddle starts)
// and the camera. crates/wb-voice-web calls these; the rules they follow
// (who is listed, what is said when a call ends, picture sizes) are those of
// crates/wb-voice, so a huddle is the same from a browser as from the Mac.
(() => {
  "use strict";

  const TOPIC = "workboard-huddle";
  const OTHER_DEVICE = "You joined this huddle on another device.";
  const SCREEN = "#screen";
  const CAMERA_WIDTH = 1280;
  const CAMERA_FPS = 15;
  const SCREEN_WIDTH = 1920;
  const SCREEN_FPS = 10;

  let loading = null;
  // LiveKit's client, fetched once
  function livekit() {
    if (globalThis.LivekitClient) return Promise.resolve(globalThis.LivekitClient);
    if (!loading) {
      loading = new Promise((yes, no) => {
        const s = document.createElement("script");
        s.src = new URL("livekit-client.umd.js", document.baseURI).href;
        s.onload = () => yes(globalThis.LivekitClient);
        s.onerror = () => {
          loading = null;
          no(new Error("the call's code didn't load"));
        };
        document.head.appendChild(s);
      });
    }
    return loading;
  }

  function said(e) {
    return (e && (e.message || e.name)) || String(e);
  }

  // "SERVER_SHUTDOWN" as the Mac app says it: "ServerShutdown"
  function camel(name) {
    return String(name)
      .toLowerCase()
      .split("_")
      .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
      .join("");
  }

  // A video track's pictures: the newest one, drawn no wider than asked.
  class Watch {
    // owner: whose `wake` is called when there is a new picture
    constructor(attach, owner) {
      this.el = document.createElement("video");
      this.el.muted = true;
      this.el.playsInline = true;
      this.el.autoplay = true;
      this.fresh = false;
      this.width = 640;
      this.stopped = false;
      this.owner = owner;
      attach(this.el);
      this.el.play().catch(() => {});
      const next = () => {
        if (this.stopped) return;
        this.fresh = true;
        this.owner.wake();
        this.wait(next);
      };
      this.wait(next);
    }

    wait(next) {
      if (this.el.requestVideoFrameCallback) {
        this.el.requestVideoFrameCallback(next);
      } else {
        this.timer = setTimeout(next, 1000 / CAMERA_FPS);
      }
    }

    // [width, height, rgba] of a picture not yet taken, or null
    take(canvas) {
      if (!this.fresh) return null;
      this.fresh = false;
      const vw = this.el.videoWidth;
      const vh = this.el.videoHeight;
      if (!vw || !vh) return null;
      const w = Math.max(2, Math.min(vw, Math.round(this.width)));
      const h = Math.max(2, Math.round((vh * w) / vw));
      if (canvas.width !== w) canvas.width = w;
      if (canvas.height !== h) canvas.height = h;
      const cx = canvas.getContext("2d", { willReadFrequently: true });
      cx.drawImage(this.el, 0, 0, w, h);
      const data = cx.getImageData(0, 0, w, h).data;
      return [w, h, new Uint8Array(data.buffer, data.byteOffset, data.byteLength)];
    }

    stop() {
      this.stopped = true;
      clearTimeout(this.timer);
      this.el.srcObject = null;
    }
  }

  class Huddle {
    // tone: 0 for the microphone, else a tone of that many Hz in its place
    constructor(url, token, tone, wake) {
      this.wake = wake;
      this.out = [];
      this.left = false;
      this.muted = false;
      this.deaf = false;
      this.hand = false;
      this.hands = new Map();
      this.speaking = [];
      this.watches = new Map();
      this.gone = [];
      this.views = {};
      this.asked = new Map();
      this.cameraName = null;
      this.camera = null;
      this.screen = null;
      this.lastPeople = "";
      this.canvas = document.createElement("canvas");
      this.busy = Promise.resolve();
      this.sounds = new Set();
      this.run(url, token, tone)
        .catch((e) => "The call ended: " + said(e))
        .then((why) => this.end(why));
    }

    emit(e) {
      this.out.push(e);
      this.wake();
    }

    // let go of everything the call holds (the microphone's light goes
    // out); safe to do twice
    letGo() {
      clearInterval(this.tick);
      for (const w of this.watches.values()) w.stop();
      this.watches.clear();
      if (this.toneStop) this.toneStop();
      if (this.mic) this.mic.stop();
      if (this.camera) this.camera.stop();
      if (this.screen) this.screen.stop();
      for (const el of this.sounds) el.remove();
      this.sounds.clear();
      const room = this.room;
      if (room) room.disconnect().catch(() => {});
    }

    end(why) {
      this.letGo();
      if (this.ended) return;
      this.ended = true;
      this.emit({ t: "left", why: this.left ? null : why });
    }

    async run(url, token, tone) {
      let LK;
      try {
        LK = await livekit();
      } catch (e) {
        return "Couldn't join the call: " + said(e);
      }
      this.LK = LK;
      // the microphone first: a call without one doesn't start
      try {
        if (tone > 0) {
          const ac = new AudioContext();
          const osc = ac.createOscillator();
          osc.frequency.value = tone;
          const gain = ac.createGain();
          gain.gain.value = 0.2;
          const dest = ac.createMediaStreamDestination();
          osc.connect(gain).connect(dest);
          osc.start();
          this.toneStop = () => ac.close().catch(() => {});
          this.mic = new LK.LocalAudioTrack(dest.stream.getAudioTracks()[0], undefined, true);
        } else {
          this.mic = await LK.createLocalAudioTrack({
            echoCancellation: true,
            noiseSuppression: true,
            autoGainControl: true,
          });
        }
      } catch (e) {
        return "Couldn't use the microphone: " + said(e);
      }
      if (this.left) return null;
      // which layer of each video comes is asked for by how large it is
      // drawn (setViewSizes); layers no one watches aren't encoded
      const room = new LK.Room({ adaptiveStream: false, dynacast: true });
      this.room = room;
      this.listen(room, LK);
      try {
        await room.connect(url, token);
      } catch (e) {
        return "Couldn't join the call: " + said(e);
      }
      if (this.left) return null;
      try {
        await room.localParticipant.publishTrack(this.mic, {
          source: LK.Track.Source.Microphone,
          name: "microphone",
        });
      } catch (e) {
        return "Couldn't send your audio: " + said(e);
      }
      if (this.left) return null;
      if (this.muted) await this.mic.mute();
      room.startAudio().catch(() => {});
      const info = room.roomInfo;
      let started = info ? Number(info.creationTimeMs || 0) : 0;
      if (!started && info) started = Number(info.creationTime || 0) * 1000;
      this.emit({ t: "joined", started: started > 0 ? started : null });
      this.tone = tone > 0;
      await this.devices();
      this.people();
      this.tick = setInterval(() => this.people(), 200);
      return new Promise((done) => {
        this.done = done;
        if (this.ending !== undefined) done(this.ending);
      });
    }

    finish(why) {
      this.ending = why;
      if (this.done) this.done(why);
    }

    listen(room, LK) {
      const E = LK.RoomEvent;
      room.on(E.Disconnected, (reason) => {
        if (reason === LK.DisconnectReason.DUPLICATE_IDENTITY) {
          this.finish(OTHER_DEVICE);
        } else if (reason === undefined || reason === null) {
          this.finish("The call ended.");
        } else {
          this.finish(
            "Disconnected from the call (" + camel(LK.DisconnectReason[reason] || reason) + ").",
          );
        }
      });
      room.on(E.ActiveSpeakersChanged, (speakers) => {
        this.speaking = speakers.map((p) => p.identity);
      });
      room.on(E.TrackSubscribed, (track, publication, participant) => {
        if (track.kind === LK.Track.Kind.Audio) {
          // someone who joins while you don't hear the others stays unheard
          if (this.deaf) {
            publication.setSubscribed(false);
          } else {
            const el = track.attach();
            el.style.display = "none";
            document.body.appendChild(el);
            this.sounds.add(el);
            if (this.speaker && el.setSinkId) el.setSinkId(this.speaker).catch(() => {});
          }
          return;
        }
        const key = this.key(participant.identity, publication.source);
        this.unwatch(key);
        this.watch(key, (el) => track.attach(el));
        this.asked.delete(key);
        this.askLayers();
      });
      const lost = (publication, participant, track) => {
        if (track && track.kind === LK.Track.Kind.Audio) {
          for (const el of track.detach()) {
            el.remove();
            this.sounds.delete(el);
          }
        }
        if (publication.kind !== LK.Track.Kind.Video) return;
        const still = [...participant.trackPublications.values()].some(
          (t) =>
            t !== publication &&
            t.kind === LK.Track.Kind.Video &&
            t.source === publication.source &&
            t.isSubscribed,
        );
        if (!still) {
          const key = this.key(participant.identity, publication.source);
          this.unwatch(key);
          this.asked.delete(key);
        }
      };
      room.on(E.TrackUnsubscribed, (track, publication, participant) =>
        lost(publication, participant, track),
      );
      room.on(E.TrackUnpublished, (publication, participant) => lost(publication, participant));
      room.on(E.TrackPublished, (publication) => {
        if (this.deaf && publication.kind === LK.Track.Kind.Audio) {
          publication.setSubscribed(false);
        }
      });
      room.on(E.DataReceived, (payload, participant, _kind, topic) => {
        if (topic !== TOPIC || !participant) return;
        let text;
        try {
          text = new TextDecoder("utf-8", { fatal: true }).decode(payload);
        } catch (_) {
          return;
        }
        const at = text.indexOf(":");
        if (at < 0) return;
        const what = text.slice(0, at);
        const rest = text.slice(at + 1);
        if (what === "hand" && (rest === "1" || rest === "0")) {
          this.hands.set(participant.identity, rest === "1");
        } else if (what === "react" && rest && [...rest].length <= 8) {
          this.emit({ t: "reaction", identity: participant.identity, emoji: rest });
        }
      });
      // someone new hears from you that your hand is up
      room.on(E.ParticipantConnected, (p) => {
        if (this.hand) this.signal("hand:1", [p.identity]);
      });
      room.on(E.ParticipantDisconnected, (p) => {
        this.hands.delete(p.identity);
        this.unwatch(p.identity);
        this.unwatch(p.identity + SCREEN);
      });
      room.on(E.MediaDevicesChanged, () => {
        cameras();
      });
    }

    key(identity, source) {
      return source === this.LK.Track.Source.ScreenShare ? identity + SCREEN : identity;
    }

    watch(key, attach) {
      const w = new Watch(attach, this);
      if (this.views[key]) w.width = this.views[key];
      this.watches.set(key, w);
    }

    unwatch(key) {
      const w = this.watches.get(key);
      if (!w) return;
      w.stop();
      this.watches.delete(key);
      this.gone.push(key);
      this.wake();
    }

    signal(text, to) {
      if (!this.room) return;
      this.room.localParticipant
        .publishData(new TextEncoder().encode(text), {
          reliable: true,
          topic: TOPIC,
          destinationIdentities: to || [],
        })
        .catch(() => {});
    }

    people() {
      const room = this.room;
      if (!room || this.ended) return;
      const LK = this.LK;
      const S = LK.Track.Source;
      const me = room.localParticipant;
      const list = [
        {
          identity: me.identity,
          name: me.name || "",
          me: true,
          speaking: this.speaking.includes(me.identity),
          muted: this.mic ? this.mic.isMuted : true,
          camera: !!this.camera,
          screen: !!this.screen,
          hand: this.hand,
        },
      ];
      const others = [...room.remoteParticipants.values()].sort((a, b) =>
        a.identity < b.identity ? -1 : a.identity > b.identity ? 1 : 0,
      );
      for (const p of others) {
        const pubs = [...p.trackPublications.values()];
        const mics = pubs.filter((t) => t.source === S.Microphone);
        list.push({
          identity: p.identity,
          name: p.name || "",
          me: false,
          speaking: this.speaking.includes(p.identity),
          muted: mics.length === 0 || mics.every((t) => t.isMuted),
          camera: pubs.some((t) => t.source === S.Camera && !t.isMuted),
          screen: pubs.some((t) => t.source === S.ScreenShare && !t.isMuted),
          hand: this.hands.get(p.identity) || false,
        });
      }
      const now = JSON.stringify(list);
      if (now !== this.lastPeople) {
        this.lastPeople = now;
        this.emit({ t: "people", people: list });
      }
    }

    // the layer of each received video that fits how large it is drawn
    askLayers() {
      const room = this.room;
      if (!room) return;
      const Q = this.LK.VideoQuality;
      for (const p of room.remoteParticipants.values()) {
        for (const publication of p.trackPublications.values()) {
          if (
            publication.kind !== this.LK.Track.Kind.Video ||
            !publication.isSubscribed ||
            !publication.simulcasted
          ) {
            continue;
          }
          const key = this.key(p.identity, publication.source);
          const px = this.views[key] || 0;
          const want = px <= 360 ? Q.LOW : px <= 800 ? Q.MEDIUM : Q.HIGH;
          if (this.asked.get(key) !== want) {
            publication.setVideoQuality(want);
            this.asked.set(key, want);
          }
        }
      }
    }

    async devices() {
      if (this.tone) {
        this.emit({
          t: "devices",
          mics: [{ id: "test-mic", name: "Test microphone" }],
          speakers: [{ id: "test-speakers", name: "Test speakers" }],
        });
        return;
      }
      const list = async (kind) => {
        try {
          const found = await this.LK.Room.getLocalDevices(kind, false);
          return found
            .filter((d) => d.deviceId)
            .map((d) => ({ id: d.deviceId, name: d.label || d.deviceId }));
        } catch (_) {
          return [];
        }
      };
      const mics = await list("audioinput");
      const speakers = await list("audiooutput");
      this.emit({ t: "devices", mics, speakers });
      cameras();
    }

    // one thing at a time, in the order asked
    then(f) {
      this.busy = this.busy.then(() => (this.ended ? undefined : f())).catch(() => {});
    }

    setMuted(muted) {
      this.muted = muted;
      this.then(async () => {
        if (!this.mic || !this.room || this.room.state !== "connected") return;
        if (muted) await this.mic.mute();
        else await this.mic.unmute();
        this.people();
      });
    }

    setDeafened(deaf) {
      this.deaf = deaf;
      const room = this.room;
      if (!room) return;
      for (const p of room.remoteParticipants.values()) {
        for (const publication of p.trackPublications.values()) {
          if (publication.kind === this.LK.Track.Kind.Audio) publication.setSubscribed(!deaf);
        }
      }
    }

    raiseHand(up) {
      this.hand = up;
      this.signal("hand:" + (up ? 1 : 0));
    }

    react(emoji) {
      this.signal("react:" + emoji);
      this.emit({ t: "reaction", identity: "", emoji });
    }

    listDevices() {
      this.then(() => this.devices());
    }

    useMic(id) {
      this.then(async () => {
        try {
          await this.room.switchActiveDevice("audioinput", id);
        } catch (e) {
          this.emit({ t: "deviceTrouble", why: "Couldn't switch the microphone: " + said(e) });
        }
      });
    }

    useSpeaker(id) {
      this.speaker = id;
      this.then(async () => {
        try {
          await this.room.switchActiveDevice("audiooutput", id);
        } catch (e) {
          this.emit({ t: "deviceTrouble", why: "Couldn't switch the speaker: " + said(e) });
        }
      });
    }

    setCamera(on) {
      this.then(async () => {
        const LK = this.LK;
        if (!this.room) return;
        if (!on) {
          const track = this.camera;
          this.camera = null;
          if (track) {
            await this.room.localParticipant.unpublishTrack(track).catch(() => {});
            track.stop();
            this.unwatch("");
          }
          return;
        }
        if (this.camera) return;
        let track;
        try {
          track = await LK.createLocalVideoTrack({
            deviceId: await cameraId(this.cameraName),
            resolution: {
              width: CAMERA_WIDTH,
              height: (CAMERA_WIDTH * 9) / 16,
              frameRate: CAMERA_FPS,
            },
          });
        } catch (e) {
          this.emit({ t: "trouble", why: cameraTrouble(e) });
          return;
        }
        try {
          await this.room.localParticipant.publishTrack(track, {
            source: LK.Track.Source.Camera,
            name: "camera",
            simulcast: true,
            videoEncoding: { maxBitrate: 1500000, maxFramerate: CAMERA_FPS },
            videoSimulcastLayers: [
              new LK.VideoPreset(320, 180, 150000, 15),
              new LK.VideoPreset(640, 360, 500000, 15),
            ],
            // a face: give up some sharpness and some smoothness alike
            degradationPreference: "balanced",
          });
        } catch (e) {
          track.stop();
          this.emit({ t: "trouble", why: "Couldn't send your video: " + said(e) });
          return;
        }
        this.camera = track;
        this.watch("", (el) => track.attach(el));
        cameras();
      });
    }

    useCamera(name) {
      this.cameraName = name || null;
      this.then(async () => {
        if (!this.camera) return;
        try {
          const id = await cameraId(this.cameraName);
          if (id) await this.camera.setDeviceId(id);
        } catch (e) {
          this.emit({ t: "deviceTrouble", why: cameraTrouble(e) });
        }
      });
    }

    async stopScreen() {
      const track = this.screen;
      this.screen = null;
      if (track) {
        await this.room.localParticipant.unpublishTrack(track).catch(() => {});
        track.stop();
      }
      this.unwatch(SCREEN);
    }

    shareScreen(on) {
      this.then(async () => {
        const LK = this.LK;
        if (!this.room) return;
        await this.stopScreen();
        if (!on) return;
        let track;
        try {
          const tracks = await LK.createLocalScreenTracks({
            audio: false,
            resolution: {
              width: SCREEN_WIDTH,
              height: (SCREEN_WIDTH * 9) / 16,
              frameRate: SCREEN_FPS,
            },
          });
          track = tracks.find((t) => t.kind === LK.Track.Kind.Video);
          if (!track) throw new Error("no picture");
        } catch (e) {
          // the browser's own chooser was closed without a choice
          if (e && (e.name === "NotAllowedError" || e.name === "AbortError")) {
            this.emit({ t: "screenEnded", kind: null });
          } else {
            this.emit({ t: "screenEnded", kind: "failed", why: said(e) });
          }
          return;
        }
        try {
          await this.room.localParticipant.publishTrack(track, {
            source: LK.Track.Source.ScreenShare,
            name: "screen",
            simulcast: true,
            screenShareEncoding: { maxBitrate: 2500000, maxFramerate: SCREEN_FPS },
            screenShareSimulcastLayers: [new LK.VideoPreset(960, 540, 400000, 5)],
            // text on a screen: keep it sharp, drop frames instead
            degradationPreference: "maintain-resolution",
          });
        } catch (e) {
          track.stop();
          this.emit({
            t: "screenEnded",
            kind: "failed",
            why: "Couldn't send your screen: " + said(e),
          });
          return;
        }
        this.screen = track;
        this.watch(SCREEN, (el) => track.attach(el));
        // stopped from the browser's own "Stop sharing"
        track.mediaStreamTrack.addEventListener("ended", () => {
          if (this.screen !== track) return;
          this.then(async () => {
            if (this.screen !== track) return;
            await this.stopScreen();
            this.emit({ t: "screenEnded", kind: null });
          });
        });
      });
    }

    // how wide (physical pixels) each picture is drawn, by picture key
    setViewSizes(json) {
      try {
        this.views = JSON.parse(json) || {};
      } catch (_) {
        this.views = {};
      }
      for (const [key, w] of this.watches) {
        if (this.views[key]) w.width = this.views[key];
      }
      this.askLayers();
    }

    // what happened since the last call, as JSON
    takeEvents() {
      const out = this.out;
      this.out = [];
      return JSON.stringify(out);
    }

    // pictures that changed: [key, width, height, rgba], or [key] for
    // someone whose video stopped
    takeFrames() {
      const out = [];
      for (const key of this.gone) {
        if (!this.watches.has(key)) out.push([key]);
      }
      this.gone = [];
      for (const [key, w] of this.watches) {
        const got = w.take(this.canvas);
        if (got) out.push([key, got[0], got[1], got[2]]);
      }
      return out;
    }

    leave() {
      this.left = true;
      this.finish(null);
      if (!this.room) this.end(null);
    }

    // the app let go of the call: leave, and tell it nothing more
    drop() {
      this.wake = () => {};
      this.leave();
      this.letGo();
    }
  }

  // the cameras, by name: asked for in the background, answered from here
  let cameraList = [];
  function cameras() {
    if (!navigator.mediaDevices || !navigator.mediaDevices.enumerateDevices) return;
    navigator.mediaDevices
      .enumerateDevices()
      .then((all) => {
        cameraList = all.filter((d) => d.kind === "videoinput" && d.label);
      })
      .catch(() => {});
  }

  async function cameraId(name) {
    if (!name) return undefined;
    const found = cameraList.find((d) => d.label === name);
    return found ? found.deviceId : undefined;
  }

  function cameraTrouble(e) {
    const name = e && e.name;
    if (name === "NotAllowedError" || name === "SecurityError") {
      return "The browser isn't allowed to use the camera. Allow it for this page in the browser's settings.";
    }
    if (name === "NotFoundError" || name === "OverconstrainedError") {
      return "No camera found on this computer.";
    }
    if (name === "NotReadableError" || name === "AbortError") {
      return "Couldn't open the camera (another app may be using it).";
    }
    return "Couldn't open the camera: " + said(e);
  }

  // The camera on its own, outside a call (a photo for a message).
  class Preview {
    constructor(width, wake) {
      this.wake = wake;
      this.width = width;
      this.canvas = document.createElement("canvas");
      this.trouble = null;
      this.finished = false;
      this.stoppedByApp = false;
      if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) {
        this.fail({ name: "NotFoundError" });
        return;
      }
      navigator.mediaDevices
        .getUserMedia({
          video: { width: { ideal: CAMERA_WIDTH }, height: { ideal: (CAMERA_WIDTH * 9) / 16 } },
        })
        .then((stream) => {
          if (this.stoppedByApp) {
            for (const t of stream.getTracks()) t.stop();
            return;
          }
          this.stream = stream;
          this.watch = new Watch((el) => {
            el.srcObject = stream;
          }, this);
          this.watch.width = width;
          const track = stream.getVideoTracks()[0];
          if (track) {
            track.addEventListener("ended", () => {
              this.finished = true;
              this.wake();
            });
          }
          cameras();
        })
        .catch((e) => this.fail(e));
    }

    fail(e) {
      this.trouble = cameraTrouble(e);
      this.finished = true;
      this.wake();
    }

    // a message when the camera can't be used, once
    takeTrouble() {
      const t = this.trouble;
      this.trouble = null;
      return t;
    }

    // [width, height, rgba] when there is a new picture
    takeFrame() {
      if (!this.watch) return null;
      const got = this.watch.take(this.canvas);
      return got || null;
    }

    isFinished() {
      return this.finished;
    }

    stop() {
      this.stoppedByApp = true;
      this.wake = () => {};
      if (this.watch) this.watch.stop();
      if (this.stream) for (const t of this.stream.getTracks()) t.stop();
    }
  }

  cameras();

  globalThis.WbMedia = {
    huddle: (url, token, tone, wake) => new Huddle(url, token, tone, wake),
    preview: (width, wake) => new Preview(width, wake),
    cameraNames: () => cameraList.map((d) => d.label),
  };
})();
