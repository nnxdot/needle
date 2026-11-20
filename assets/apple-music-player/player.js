// Needle's Apple Music player page. The contract with the host is PROTOCOL.md (same folder).
// Plain JavaScript, no framework, no build step. The page never plays anything by itself.
'use strict';

(function () {
  const MUSICKIT_SRC = 'https://js-cdn.music.apple.com/musickit/v3/musickit.js';

  // ---------------------------------------------------------------------------------------
  // The adapter: the ONLY part that differs between engines. It finds the host's channel.
  //   WebView2:        window.chrome.webview.postMessage(string), 'message' events back
  //   WKWebView:       window.webkit.messageHandlers.needle.postMessage(string)
  //   Android WebView: an injected object window.NeedleHost with postMessage(string)
  // Every host may also call window.needleReceive(message) to send a message to the page.
  // ---------------------------------------------------------------------------------------
  function findHost() {
    const w = window;
    if (w.chrome && w.chrome.webview && typeof w.chrome.webview.postMessage === 'function') {
      const wv = w.chrome.webview;
      return {
        name: 'webview2',
        send: (s) => wv.postMessage(s),
        listen: (f) => wv.addEventListener('message', (e) => f(e.data)),
      };
    }
    if (w.webkit && w.webkit.messageHandlers && w.webkit.messageHandlers.needle) {
      const h = w.webkit.messageHandlers.needle;
      return { name: 'wkwebview', send: (s) => h.postMessage(s), listen: null };
    }
    if (w.NeedleHost && typeof w.NeedleHost.postMessage === 'function') {
      const h = w.NeedleHost;
      return { name: 'android', send: (s) => h.postMessage(s), listen: null };
    }
    return { name: 'none', send: () => {}, listen: null };
  }

  const host = findHost();
  const send = (type, fields) => {
    try {
      host.send(JSON.stringify(Object.assign({ type }, fields || {})));
    } catch (_) {
      // The host is gone. Nothing to tell.
    }
  };

  // ---------------------------------------------------------------------------------------
  // Error words. Apple's MKError reasons -> the protocol's codes, plus one plain sentence.
  // ---------------------------------------------------------------------------------------
  const PLAIN = {
    'not-signed-in': 'Sign in to Apple Music to play this song.',
    'no-plan': 'This Apple Music account has no plan that plays full songs.',
    'not-in-catalogue': 'This song is not in the Apple Music catalogue for this country.',
    'protection-failed': 'The copy protection for Apple Music did not work on this device.',
    'network': 'Apple Music cannot be reached. Check the network.',
    'token-refused': 'Apple Music did not accept Needle\'s key.',
    'unknown': 'Apple Music could not play this song.',
  };

  const REASONS = {
    AUTHORIZATION_ERROR: 'not-signed-in',
    ACCESS_DENIED: 'not-signed-in',
    SUBSCRIPTION_ERROR: 'no-plan',
    STREAM_UPSELL: 'no-plan',
    CONTENT_UNAVAILABLE: 'not-in-catalogue',
    NOT_FOUND: 'not-in-catalogue',
    GEO_BLOCK: 'not-in-catalogue',
    MEDIA_LICENSE: 'protection-failed',
    MEDIA_KEY: 'protection-failed',
    MEDIA_SESSION: 'protection-failed',
    MEDIA_CERTIFICATE: 'protection-failed',
    WIDEVINE_CDM_EXPIRED: 'protection-failed',
    PLAYREADY_CBC_ENCRYPTION_ERROR: 'protection-failed',
    OUTPUT_RESTRICTED: 'protection-failed',
    NETWORK_ERROR: 'network',
    SERVICE_UNAVAILABLE: 'network',
    SERVER_ERROR: 'network',
    BUFFER_STALLED_ERROR: 'network',
    CONFIGURATION_ERROR: 'token-refused',
    UNAUTHORIZED_ERROR: 'token-refused',
    TOKEN_EXPIRED: 'token-refused',
  };

  // Reasons that have no code of their own: they go out as 'unknown' with a better sentence.
  const UNKNOWN_PLAIN = {
    DEVICE_LIMIT: 'Apple Music is playing on too many devices.',
    CONTENT_RESTRICTED: 'This song is blocked by this account\'s content settings.',
    AGE_GATE: 'This song is blocked by this account\'s age setting.',
    CONTENT_UNSUPPORTED: 'This song cannot play here.',
  };

  function reasonOf(e) {
    if (!e) return 'UNKNOWN_ERROR';
    if (e.error && e.error !== e) return reasonOf(e.error);
    return String(e.errorCode || e.reason || e.name || 'UNKNOWN_ERROR');
  }

  function describe(e) {
    const detail = reasonOf(e);
    const code = REASONS[detail] || 'unknown';
    const plain = code === 'unknown' && UNKNOWN_PLAIN[detail] ? UNKNOWN_PLAIN[detail] : PLAIN[code];
    return { code, plain, detail };
  }

  function sendError(code, plain, detail) {
    const fields = { code, plain: plain || PLAIN[code] || PLAIN.unknown };
    if (detail) fields.detail = detail;
    send('error', fields);
  }

  // ---------------------------------------------------------------------------------------
  // Which key system (copy protection) MusicKit chose. Plain EME, the same on every engine:
  // MusicKit asks requestMediaKeySystemAccess while it configures and keeps the first one
  // that works; createMediaKeys runs on that one when a protected song starts.
  // ---------------------------------------------------------------------------------------
  const eme = { lastGranted: null, used: null };
  (function watchEme() {
    const nav = navigator;
    if (typeof nav.requestMediaKeySystemAccess === 'function') {
      const orig = nav.requestMediaKeySystemAccess.bind(nav);
      nav.requestMediaKeySystemAccess = (ks, cfg) =>
        orig(ks, cfg).then((a) => {
          eme.lastGranted = a.keySystem;
          return a;
        });
    }
    if (window.MediaKeySystemAccess && MediaKeySystemAccess.prototype.createMediaKeys) {
      const origCreate = MediaKeySystemAccess.prototype.createMediaKeys;
      MediaKeySystemAccess.prototype.createMediaKeys = function () {
        eme.used = this.keySystem;
        return origCreate.apply(this, arguments);
      };
    }
  })();

  // The system's media keys and lock screen belong to Needle, not to this page. MusicKit
  // registers play/pause handlers there; make every one of them do nothing, so a media key
  // can never start the page by itself.
  (function quietMediaSession() {
    const ms = navigator.mediaSession;
    if (!ms || typeof ms.setActionHandler !== 'function') return;
    const orig = ms.setActionHandler.bind(ms);
    ms.setActionHandler = (action) => {
      try {
        orig(action, () => {});
      } catch (_) {
        // An action this engine does not know.
      }
    };
  })();

  // ---------------------------------------------------------------------------------------
  // State.
  // ---------------------------------------------------------------------------------------
  let music = null;          // the MusicKit instance after configure
  let configuring = null;    // the promise of a running configure
  let authed = false;        // the last authorization the host was told about
  let currentId = null;      // the loaded song id, or null when nothing is loaded
  let loadSeq = 0;           // makes an older load's late answers harmless
  let pendingStartAt = 0;    // seconds to seek to on the first play after a load
  let lastState = null;      // the last state sent for currentId
  let failedCode = null;     // set when the loaded song failed; play repeats the error
  let ticker = null;         // the time timer, only while playing

  function sendState(state, reason) {
    if (currentId === null) return;
    if (state === lastState && !reason) return;
    lastState = state;
    const fields = { state, id: currentId };
    if (reason) fields.reason = reason;
    if (state === 'playing' && music) fields.preview = !music.isAuthorized || !!music.previewOnly;
    send('state', fields);
  }

  function fail(err) {
    failedCode = err.code;
    sendError(err.code, err.plain, err.detail);
    sendState('failed', err.code);
    stopTicker();
  }

  function sendTime() {
    if (!music || currentId === null) return;
    const position = Number(music.currentPlaybackTime) || 0;
    const duration = Number(music.currentPlaybackDuration) || 0;
    send('time', { position, duration });
  }

  function startTicker() {
    if (ticker !== null) return;
    sendTime();
    ticker = setInterval(sendTime, 250);
  }

  function stopTicker() {
    if (ticker !== null) clearInterval(ticker);
    ticker = null;
  }

  function setAuthed(now) {
    if (now === authed) return;
    authed = now;
    if (now) {
      send('authorized', { userToken: music.musicUserToken || '', storefront: music.storefrontId || '' });
    } else {
      send('signedOut');
    }
  }

  // ---------------------------------------------------------------------------------------
  // Apple's script, from Apple's server.
  // ---------------------------------------------------------------------------------------
  function loadMusicKit() {
    if (window.MusicKit && typeof window.MusicKit.configure === 'function') return Promise.resolve();
    return new Promise((resolve, reject) => {
      let done = false;
      const finish = (ok) => {
        if (done) return;
        done = true;
        ok ? resolve() : reject({ errorCode: 'NETWORK_ERROR' });
      };
      document.addEventListener('musickitloaded', () => finish(true), { once: true });
      const s = document.createElement('script');
      s.src = MUSICKIT_SRC;
      s.async = true;
      s.onload = () => {
        // v3 fires 'musickitloaded'; if it already happened, MusicKit is there.
        if (window.MusicKit && typeof window.MusicKit.configure === 'function') finish(true);
      };
      s.onerror = () => finish(false);
      document.head.appendChild(s);
    });
  }

  function mapPlaybackState(n) {
    const S = window.MusicKit && MusicKit.PlaybackStates;
    if (!S) return null;
    switch (n) {
      case S.playing: return 'playing';
      case S.paused: return 'paused';
      case S.loading:
      case S.waiting:
      case S.stalled: return 'loading';
      case S.ended:
      case S.completed: return 'ended';
      default: return null; // none, stopped, seeking: nothing to tell
    }
  }

  function hookEvents() {
    const E = MusicKit.Events || {};
    music.addEventListener(E.playbackStateDidChange || 'playbackStateDidChange', (ev) => {
      if (currentId === null) return;
      const state = mapPlaybackState(ev && typeof ev.state === 'number' ? ev.state : music.playbackState);
      if (!state) return;
      if (state !== 'playing') stopTicker();
      if (state === 'ended') {
        // One song only. Never go on to anything else.
        try { music.stop(); } catch (_) { /* already stopped */ }
      }
      sendState(state);
      if (state === 'playing') startTicker();
    });
    music.addEventListener(E.mediaPlaybackError || 'mediaPlaybackError', (ev) => {
      if (currentId === null) return;
      fail(describe(ev));
    });
    music.addEventListener(E.authorizationStatusDidChange || 'authorizationStatusDidChange', () => {
      setAuthed(!!music.isAuthorized);
    });
  }

  // ---------------------------------------------------------------------------------------
  // Host -> page messages.
  // ---------------------------------------------------------------------------------------
  async function configure(m) {
    if (music) {
      if (m.userToken) music.musicUserToken = m.userToken;
      sendReady();
      setAuthed(!!music.isAuthorized);
      return;
    }
    if (configuring) return configuring;
    configuring = (async () => {
      try {
        await loadMusicKit();
      } catch (e) {
        sendError('network', PLAIN.network, 'SCRIPT_LOAD');
        return;
      }
      try {
        const options = {
          developerToken: String(m.developerToken || ''),
          app: { name: String(m.appName || 'Needle'), build: String(m.appBuild || '0') },
        };
        if (m.storefront) options.storefrontId = String(m.storefront);
        music = await MusicKit.configure(options);
      } catch (e) {
        const d = describe(e);
        sendError(d.code === 'unknown' ? 'token-refused' : d.code, null, d.detail);
        return;
      }
      // Never continue with Apple's autoplay radio after a song.
      try { music.autoplayEnabled = false; } catch (_) { /* older script */ }
      if (m.userToken) {
        try { music.musicUserToken = String(m.userToken); } catch (_) { /* refused */ }
      }
      hookEvents();
      authed = false;
      sendReady();
      // Signed in from the start (a kept token, or Apple's own kept sign-in): hand it over.
      setAuthed(!!music.isAuthorized);
    })().finally(() => { configuring = null; });
    return configuring;
  }

  function sendReady() {
    send('ready', {
      authorized: !!music.isAuthorized,
      storefront: music.storefrontId || '',
      keySystem: eme.used || eme.lastGranted || '',
      musicKitVersion: String(MusicKit.version || ''),
      host: host.name,
    });
  }

  async function authorize() {
    try {
      const token = await music.authorize();
      if (token || music.isAuthorized) {
        setAuthed(true);
      } else {
        sendError('not-signed-in', 'Sign-in did not finish.');
      }
    } catch (e) {
      const d = describe(e);
      sendError(d.code === 'unknown' ? 'not-signed-in' : d.code, 'Sign-in did not finish.', d.detail);
    }
  }

  async function unauthorize() {
    try { await music.unauthorize(); } catch (_) { /* signed out anyway */ }
    setAuthed(false);
  }

  async function load(m) {
    stopTicker();
    try { music.stop(); } catch (_) { /* nothing was playing */ }
    const seq = ++loadSeq;
    currentId = String(m.id || '');
    lastState = null;
    failedCode = null;
    pendingStartAt = Number(m.startAt) > 0 ? Number(m.startAt) : 0;
    if (!currentId) {
      currentId = null;
      sendError('unknown', 'No song was given.');
      return;
    }
    sendState('loading');
    if (!music.isAuthorized && !m.allowPreview) {
      fail({ code: 'not-signed-in', plain: PLAIN['not-signed-in'] });
      return;
    }
    try {
      // MusicKit tells a library id (i.xxxx) from a catalogue id by its form.
      await music.setQueue({ song: currentId, startPlaying: false });
    } catch (e) {
      if (seq === loadSeq) fail(describe(e));
      return;
    }
    if (seq !== loadSeq) return;
    const q = music.queue;
    const count = q ? (typeof q.length === 'number' ? q.length : (q.items ? q.items.length : 0)) : 0;
    if (count === 0) {
      fail({ code: 'not-in-catalogue', plain: PLAIN['not-in-catalogue'] });
      return;
    }
    sendState('paused');
  }

  async function play() {
    if (currentId === null) {
      sendError('unknown', 'Nothing is loaded.');
      return;
    }
    if (failedCode) {
      sendError(failedCode, PLAIN[failedCode]);
      return;
    }
    const seq = loadSeq;
    try {
      await music.play();
      if (seq !== loadSeq) {
        // A stop or another load came while Apple was starting: make sure it stays quiet.
        try { music.stop(); } catch (_) { /* already stopped */ }
        return;
      }
      if (pendingStartAt > 0) {
        const t = pendingStartAt;
        pendingStartAt = 0;
        await music.seekToTime(t);
      }
    } catch (e) {
      if (seq === loadSeq) fail(describe(e));
    }
  }

  function pause() {
    if (currentId === null) return;
    try { music.pause(); } catch (_) { /* not playing */ }
  }

  async function seek(m) {
    if (currentId === null) return;
    const s = Math.max(0, Number(m.seconds) || 0);
    try {
      await music.seekToTime(s);
      if (ticker !== null) sendTime();
    } catch (e) {
      sendError('unknown', 'Apple Music could not jump to that time.', reasonOf(e));
    }
  }

  function volume(m) {
    const v = Math.min(1, Math.max(0, Number(m.value)));
    if (Number.isNaN(v)) return;
    try { music.volume = v; } catch (_) { /* not ready */ }
  }

  async function stop() {
    stopTicker();
    currentId = null;
    lastState = null;
    failedCode = null;
    pendingStartAt = 0;
    loadSeq++;
    if (!music) return;
    try { await music.stop(); } catch (_) { /* already stopped */ }
    try {
      if (typeof music.clearQueue === 'function') await music.clearQueue();
    } catch (_) { /* nothing queued */ }
  }

  const NEEDS_MUSIC = { authorize, unauthorize, load, play, pause, seek, volume, stop };

  function parse(raw) {
    let m = raw;
    if (typeof raw === 'string') {
      try { m = JSON.parse(raw); } catch (_) { return null; }
    }
    return m && typeof m.type === 'string' ? m : null;
  }

  async function receive(m) {
    if (m.type === 'configure') {
      await configure(m);
      return;
    }
    const f = NEEDS_MUSIC[m.type];
    if (!f) {
      sendError('unknown', 'The player got a message it does not know.', m.type);
      return;
    }
    if (!music) {
      if (m.type !== 'stop') sendError('unknown', 'The player is not configured yet.', m.type);
      return;
    }
    if (m.type === 'authorize') {
      // Sign-in can take minutes; the other messages must not wait for it.
      authorize();
      return;
    }
    await f(m);
  }

  // One message at a time, in the order they came (a play waits for the load before it).
  // Stop and pause never wait: they act at once, even while a load or a play is running.
  let chain = Promise.resolve();
  function enqueue(raw) {
    const m = parse(raw);
    if (!m) return;
    if (m.type === 'stop' || m.type === 'pause') {
      receive(m).catch(() => {});
      return;
    }
    chain = chain.then(() => receive(m)).catch(() => {});
  }

  window.needleReceive = (message) => { enqueue(message); };
  if (host.listen) host.listen((data) => { enqueue(data); });
})();
