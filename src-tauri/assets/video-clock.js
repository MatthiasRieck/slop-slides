/* SlopSlides video export: the clock a deck's own scripts run on (src-tauri/src/video.rs). The
   app runs it in the hidden window that records a deck, before any of the page's scripts; it
   never becomes part of a deck.

   A hidden window paints no frames, so `requestAnimationFrame` never fires there, and timers
   run about once a second: a script that draws each frame (a canvas, a 3D scene) would stand
   still, or jump a few times a second. Here the video gives the frames. Until the recording
   starts, frame callbacks run off a timer, so the page can set itself up. From then on the
   helper (video.js) runs them once for each frame of the video, and `performance.now()`, the
   callbacks' timestamp and `Date.now()` tell the video's time, so a script draws each frame's
   exact moment however long capturing it takes.

   Only these follow the video: timers (`setTimeout`, `setInterval`) and `new Date()` keep the
   real time, and a frame inside the page (an iframe) keeps its own clocks. The video's time
   stands still within a frame, as it does on screen. */
(function () {
  // WebView2 may run this again when a signal navigation is canceled; keep the callbacks.
  if (window.__slopVideoClock) return;

  var nativeNow = window.performance && performance.now;
  var nativeDate = Date.now;
  var realNow = function () {
    return nativeNow ? nativeNow.call(performance) : nativeDate();
  };

  /** Frame callbacks waiting for the next frame, as { id, fn }; a canceled one has no fn. */
  var queue = [];
  /** Those of the frame being run, which a callback may still cancel. */
  var running = [];
  var nextId = 1;
  /** Whether the video's clock has taken over, and what the real clocks said when it did. */
  var started = false;
  var base = 0;
  var epoch = 0;
  /** The video's time, in milliseconds. */
  var clock = 0;
  /** The timer that runs frames until the recording starts. */
  var pump = null;

  function now() {
    return started ? base + clock : realNow();
  }

  /** Runs the callbacks waiting for this frame; those they ask for wait for the next one. */
  function flush() {
    running = queue;
    queue = [];
    var stamp = now();
    running.forEach(function (entry) {
      if (!entry.fn) return;
      try {
        entry.fn(stamp);
      } catch (e) {
        // As a browser does: one failing callback does not stop the others.
        if (window.console) console.error(e);
      }
    });
    running = [];
  }

  window.requestAnimationFrame = function (fn) {
    var id = nextId++;
    queue.push({ id: id, fn: fn });
    if (!started && pump === null) {
      pump = setTimeout(function () {
        pump = null;
        if (!started) flush();
      }, 16);
    }
    return id;
  };

  window.cancelAnimationFrame = function (id) {
    running.concat(queue).forEach(function (entry) {
      if (entry.id === id) entry.fn = null;
    });
  };

  try {
    if (nativeNow) performance.now = now;
    Date.now = function () {
      return started ? Math.round(epoch + clock) : nativeDate();
    };
  } catch (e) {
    // A clock that cannot be replaced keeps the real time; frames still come from the video.
  }

  window.__slopVideoClock = {
    /** Starts the video's clock at 0; frames now come from `run` only. */
    start: function () {
      base = realNow();
      epoch = nativeDate();
      clock = 0;
      // A frame the timer still owes is left to `run`.
      started = true;
    },

    /** Moves the clock to video time `at` without running a frame: what the page does next
     *  (showing the next slide) happens then. */
    set: function (at) {
      clock = at;
    },

    /** Runs the frame at video time `at`; answers whether a script waits for another frame. */
    run: function (at) {
      clock = at;
      flush();
      return queue.some(function (entry) {
        return !!entry.fn;
      });
    },
  };
})();
