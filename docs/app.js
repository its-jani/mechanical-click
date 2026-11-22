/* ==========================================================================
   Mechanical Click, landing page behaviour.
   Page-local only. The scroll engine in engine/scrollcraft.js is untouched.

   One signature move runs through this file: the page listens on the same
   terms as the app. A physical keydown plays the bundled press recording, a
   keyup plays the release recording, both at the volume and with the same
   key-up and auto-repeat switches the panel exposes. Nothing is synthesised.
   ========================================================================== */
(function () {
  "use strict";

  var PACKS = {
    "cherry-mx-blue":    { name: "Cherry MX Blue",      press: "cherry-mx-blue-press.wav",    up: "cherry-mx-blue-up.wav" },
    "cherry-mx-brown":   { name: "Cherry MX Brown",     press: "cherry-mx-brown-press.wav",   up: "cherry-mx-brown-up.wav" },
    "kailh-box-jade":    { name: "Kailh Box Jade",      press: "kailh-box-jade-press.wav",    up: "kailh-box-jade-up.wav" },
    "holy-panda":        { name: "Holy Panda",          press: "holy-panda-press.wav",        up: "holy-panda-up.wav" },
    "gateron-red":       { name: "Gateron Red",         press: "gateron-red-press.wav",       up: "gateron-red-up.wav" },
    "topre-45g":         { name: "Topre 45g",           press: "topre-45g-press.wav",         up: "topre-45g-up.wav" },
    "alpine-winter":     { name: "Alpine Winter",       press: "alpine-winter-press.wav",     up: "alpine-winter-up.wav" },
    "mx-speed-silver":   { name: "MX Speed Silver",     press: "mx-speed-silver-press.wav",   up: "mx-speed-silver-up.wav" },
    "buckling-spring":   { name: "Buckling Spring",     press: "buckling-spring-press.wav",   up: "buckling-spring-up.wav" },
    "novelkeys-cream":   { name: "Novelkeys Cream",     press: "novelkeys-cream-press.wav",   up: "novelkeys-cream-up.wav" },
    "keyboard-press":    { name: "SoundFX Keyboard Press", press: "keyboard-press-press.wav", up: "keyboard-press-up.wav" },
    "keypunch":          { name: "Mintty Keypunch",     press: "keypunch-press.wav",          up: null },
    "keytyping":         { name: "Mintty Keytyping",    press: "keytyping-press.wav",         up: "keytyping-up.wav" },
    "keytyping-bright":  { name: "Keytyping Bright",    press: "keytyping-bright-press.wav",  up: "keytyping-bright-up.wav" },
    "keytyping-deep":    { name: "Keytyping Deep",      press: "keytyping-deep-press.wav",    up: "keytyping-deep-up.wav" }
  };

  var state = { pack: "cherry-mx-blue", volume: 0.85, muted: false };
  var ctx = null, master = null;
  var cache = Object.create(null);
  var held = Object.create(null);
  var keyMap = Object.create(null);

  var $ = function (sel, root) { return (root || document).querySelector(sel); };
  var $$ = function (sel, root) { return Array.prototype.slice.call((root || document).querySelectorAll(sel)); };

  var ribbon = $("[data-ribbon]");
  var select = $("[data-pack-select]");
  var volInput = $("[data-vol-input]");
  var keyupBox = $("[data-keyup]");
  var dedupeBox = $("[data-dedupe]");
  var playBtn = $("[data-play]");
  var soundToggle = $("[data-sound-toggle]");
  var copyBtn = $("[data-copy]");
  var cmdField = $("[data-cmd]");
  var statusMain = $("[data-status-main]");
  var statusHint = $("[data-status-hint]");
  var packCards = $$(".pack[data-pack]");
  var reduceQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
  var copyTimer = 0;

  /* --------------------------------------------------------------- audio */

  function audio() {
    if (ctx) {
      if (ctx.state === "suspended") ctx.resume();
      return ctx;
    }
    var AC = window.AudioContext || window.webkitAudioContext;
    if (!AC) return null;
    ctx = new AC();
    master = ctx.createGain();
    master.gain.value = state.muted ? 0 : state.volume;
    master.connect(ctx.destination);
    return ctx;
  }

  // Decoded once per sample, reused for every later strike.
  function sample(pack, which) {
    var file = PACKS[pack] && PACKS[pack][which];
    if (!file) return Promise.resolve(null);
    var key = pack + "/" + which;
    if (cache[key]) return cache[key];
    cache[key] = fetch("assets/audio/" + file)
      .then(function (res) {
        if (!res.ok) throw new Error(res.status);
        return res.arrayBuffer();
      })
      .then(function (buf) {
        var ac = audio();
        if (!ac) return null;
        return ac.decodeAudioData(buf);
      })
      .then(function (decoded) {
        if (!decoded) return null;
        return { file: file, buffer: decoded, ms: Math.round(decoded.duration * 1000) };
      })
      .catch(function () { return null; });
    return cache[key];
  }

  function play(which) {
    var pack = state.pack;
    if (state.muted || !PACKS[pack][which]) return Promise.resolve(null);
    var ac = audio();
    if (!ac) return Promise.resolve(null);
    return sample(pack, which).then(function (s) {
      if (!s || !master) return null;
      var src = ac.createBufferSource();
      src.buffer = s.buffer;
      src.connect(master);
      src.start();
      return s;
    });
  }

  function applyGain() {
    if (!ctx || !master) return;
    master.gain.setTargetAtTime(state.muted ? 0 : state.volume, ctx.currentTime, 0.012);
  }

  /* ---------------------------------------------------------- page binds */

  function bind(key, value) {
    $$('[data-bind="' + key + '"]').forEach(function (el) { el.textContent = value; });
  }

  function setStatus(main, hint) {
    if (statusMain) statusMain.textContent = main;
    if (statusHint) {
      statusHint.textContent = hint || "";
      statusHint.hidden = !hint;
    }
  }

  function pressMeta(pack) {
    return (PACKS[pack].up ? "press + release" : "press only") + ", 44.1 kHz mono";
  }

  function clearRibbon() {
    if (!ribbon) return;
    while (ribbon.firstChild) ribbon.removeChild(ribbon.firstChild);
    var empty = document.createElement("li");
    empty.className = "ribbon__empty";
    empty.setAttribute("data-ribbon-empty", "");
    empty.textContent = "No keystrokes yet";
    ribbon.appendChild(empty);
  }

  function setPack(id, audition) {
    if (!PACKS[id]) return;
    state.pack = id;
    bind("packname", PACKS[id].name);
    bind("packmeta", pressMeta(id));
    if (select) select.value = id;
    packCards.forEach(function (card) {
      card.setAttribute("aria-pressed", card.getAttribute("data-pack") === id ? "true" : "false");
    });
    clearRibbon();
    setStatus("Waiting for input", "Now using " + PACKS[id].name + ". Press a key.");
    if (audition) play("press");
  }

  /* -------------------------------------------------------------- decks */

  function indexKeys() {
    $$("[data-deck] .key[data-key]").forEach(function (el) {
      var code = el.getAttribute("data-key");
      (keyMap[code] || (keyMap[code] = [])).push(el);
    });
  }

  function paint(code, down) {
    var els = keyMap[code];
    if (!els) return;
    els.forEach(function (el) { el.classList.toggle("is-down", down); });
  }

  function labelFor(code) {
    var el = keyMap[code] && keyMap[code][0];
    var text = el ? el.textContent.trim() : code;
    return text.length > 6 ? text.slice(0, 6) : text;
  }

  function addTick(code) {
    if (!ribbon) return;
    var empty = $("[data-ribbon-empty]", ribbon);
    if (empty) empty.remove();
    var li = document.createElement("li");
    li.className = "tick";
    li.textContent = labelFor(code);
    ribbon.appendChild(li);
    while (ribbon.children.length > 9) ribbon.removeChild(ribbon.firstElementChild);
  }

  function flashPip() {
    var pip = $(".hud__cell--status .pip") || $(".hud .pip");
    if (!pip) return;
    pip.classList.remove("is-hit");
    void pip.offsetWidth;
    pip.classList.add("is-hit");
  }

  function strike(code) {
    paint(code, true);
    addTick(code);
    flashPip();
    if (state.muted) {
      setStatus(PACKS[state.pack].press, "Muted. Turn sound on to hear it.");
      return;
    }
    setStatus(PACKS[state.pack].press, "key down, decoding");
    play("press").then(function (s) {
      if (s) setStatus(s.file, "key down, " + s.ms + " ms, " + Math.round(state.volume * 100) + "% master");
    });
  }

  function lift(code) {
    paint(code, false);
    if (state.muted || !keyupBox || !keyupBox.checked) return;
    if (!PACKS[state.pack].up) {
      setStatus(PACKS[state.pack].press, "press only pack, so there is no release sample");
      return;
    }
    play("up").then(function (s) {
      if (s) setStatus(s.file, "key up, " + s.ms + " ms");
    });
  }

  /* ------------------------------------------------------------ listening */

  function inForm(target) {
    return !!(target && target.closest &&
      target.closest("input, textarea, select, button, a[href], summary, [contenteditable]"));
  }

  function deckOnScreen() {
    var decks = $$("[data-deck]");
    for (var i = 0; i < decks.length; i++) {
      var r = decks[i].getBoundingClientRect();
      if (r.bottom > innerHeight * 0.25 && r.top < innerHeight * 0.75) return true;
    }
    return false;
  }

  function peakOnScreen() {
    var peak = $(".peak");
    if (!peak) return false;
    var r = peak.getBoundingClientRect();
    return r.top < innerHeight * 0.5 && r.bottom > innerHeight * 0.5;
  }

  document.addEventListener("keydown", function (e) {
    if (e.defaultPrevented || e.isComposing) return;
    if (inForm(e.target)) return;
    if (e.metaKey || e.ctrlKey) return;
    if (!deckOnScreen()) return;
    // Space is the one key that would otherwise scroll the demo out from under
    // the reader. Only swallow it while the live panel owns the viewport, and
    // never while a control has focus. PageDown and the arrow keys still scroll.
    if (e.code === "Space" && peakOnScreen()) e.preventDefault();
    if (!e.code) return;
    if (held[e.code]) {
      if (dedupeBox && dedupeBox.checked) return;
    } else {
      held[e.code] = true;
    }
    strike(e.code);
  }, { passive: false });

  document.addEventListener("keyup", function (e) {
    if (!held[e.code]) return;
    delete held[e.code];
    lift(e.code);
  });

  window.addEventListener("blur", function () {
    Object.keys(held).forEach(function (code) { paint(code, false); });
    held = Object.create(null);
  });

  // The same strike, from a pointer. No keyboard involved, so the release is
  // timed rather than listened for.
  document.addEventListener("pointerdown", function (e) {
    var key = e.target.closest && e.target.closest("[data-deck] .key[data-key]");
    if (!key) return;
    var code = key.getAttribute("data-key");
    held[code] = true;
    strike(code);
    setTimeout(function () {
      if (!held[code]) return;
      delete held[code];
      lift(code);
    }, 130);
  });

  /* ------------------------------------------------------------- controls */

  if (select) {
    select.addEventListener("change", function () {
      setPack(select.value, false);
      play("press");
    });
  }

  packCards.forEach(function (card) {
    card.setAttribute("aria-pressed", card.getAttribute("data-pack") === state.pack ? "true" : "false");
    card.addEventListener("click", function () { setPack(card.getAttribute("data-pack"), true); });
  });

  if (volInput) {
    volInput.addEventListener("input", function () {
      state.volume = Math.min(2, Math.max(0, Number(volInput.value) / 100));
      bind("vol", String(Math.round(state.volume * 100)));
      applyGain();
    });
    volInput.addEventListener("change", function () { play("press"); });
  }

  if (soundToggle) {
    soundToggle.addEventListener("click", function () {
      state.muted = !state.muted;
      soundToggle.setAttribute("aria-pressed", state.muted ? "false" : "true");
      document.body.classList.toggle("is-muted", state.muted);
      bind("soundlabel", state.muted ? "Sound off" : "Sound on");
      applyGain();
      if (state.muted) {
        setStatus("Muted", "Press the speaker in the top bar to turn sound back on.");
      } else {
        play("press").then(function (s) {
          if (s) setStatus(s.file, "sound on, " + s.ms + " ms");
        });
      }
    });
  }

  if (playBtn) {
    playBtn.addEventListener("click", function () { strike("Space"); });
  }

  if (copyBtn && cmdField) {
    copyBtn.addEventListener("click", function () {
      var done = function () {
        copyBtn.textContent = "Copied";
        copyBtn.setAttribute("data-copied", "");
        clearTimeout(copyTimer);
        copyTimer = setTimeout(function () {
          copyBtn.textContent = "Copy";
          copyBtn.removeAttribute("data-copied");
        }, 1800);
      };
      var fallback = function () {
        cmdField.focus();
        cmdField.select();
        cmdField.setSelectionRange(0, cmdField.value.length);
        try {
          if (document.execCommand("copy")) done();
        } catch (err) {
          copyBtn.textContent = "Select all";
        }
      };
      if (navigator.clipboard && window.isSecureContext) {
        navigator.clipboard.writeText(cmdField.value).then(done, fallback);
      } else {
        fallback();
      }
    });
  }

  /* ------------------------------------------------------- hero layering */

  // One intentional viewport of parallax: the lens tilts up, the desk edge
  // drops, the grid drifts. Everything reads from --t, so the CSS owns the
  // numbers and this loop only publishes the scroll ratio.
  var hero = $(".hero");
  var lastT = -1;

  function heroFrame() {
    if (!hero) return;
    var t = Math.min(1, Math.max(0, window.scrollY / Math.max(window.innerHeight, 1)));
    if (Math.abs(t - lastT) > 0.002) {
      lastT = t;
      hero.style.setProperty("--t", t.toFixed(4));
    }
    requestAnimationFrame(heroFrame);
  }

  if (hero) {
    if (reduceQuery.matches) {
      hero.style.setProperty("--t", "0");
    } else {
      requestAnimationFrame(heroFrame);
    }
  }

  /* ------------------------------------------------------------ first run */

  indexKeys();
  setPack(state.pack, false);
  setStatus("Waiting for input", "Nothing yet. Try the space bar.");
  if (volInput) {
    volInput.value = String(Math.round(state.volume * 100));
    bind("vol", String(Math.round(state.volume * 100)));
  }

  // The live panel is a static ground: it must stay hit-testable at any scroll
  // position. Its one scroll cue is the small eyebrow label, added in markup.

  // Under reduced motion every scroll-linked position is dropped by the engine,
  // so the rail is a still frame that the reader scrolls by hand. Declare that
  // frame as an authored hold rather than letting the dead-scroll heuristic
  // grade a deliberate accessibility state.
  if (reduceQuery.matches) {
    var rail = $("[data-sc-pan]");
    if (rail) {
      rail.setAttribute("data-sc-verify-state", "rail parked, horizontal scroll by hand");
      rail.setAttribute("data-sc-verify-hold", "true");
    }
  }
  if (window.ScrollCraft && typeof window.ScrollCraft.mount === "function") {
    window.ScrollCraft.mount(document.body);
  }
})();
