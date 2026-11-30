/* SlopSlides player. Keys, none of them with ⌘, Ctrl or Alt held:
   →/↓, Space, PageDown, Enter: next slide; ←/↑, PageUp, Backspace, Shift+Space: previous slide;
   Home/End: first/last slide; a number then Enter: that slide; B or . blanks the screen to
   black, W to white (a navigation key or a click brings the slide back); R: review marks.
   In a file of its own (not in the app's frames) also N/P for next/previous and F for full
   screen, and a strip of controls shows while the pointer moves. In the app's show the keys
   are forwarded to the app too, which has the controls (see "slop:go" below). */
(function () {
  var root = document.documentElement;
  // The runtime-css block sets this before the body renders; without it the stylesheet lists
  // the slides for viewers that run no JavaScript.
  root.setAttribute("data-slop-player", "");
  var params = new URLSearchParams(location.search);
  var embed = params.has("embed");
  var framed = window.parent !== window;
  if (params.has("static")) root.setAttribute("data-slop-static", "");
  if (embed && params.has("static")) root.setAttribute("data-slop-thumbnail", "");

  // Rendered for a still or a capture (thumbnails, PDF, video, images): nothing to operate.
  var still = params.has("static") || params.has("print");

  var deck = document.querySelector(".deck");
  var all = Array.prototype.filter.call(document.querySelectorAll(".slide"), function (el) {
    return !el.parentElement || !el.parentElement.closest(".slide");
  });
  // Hidden slides (data-hidden) are skipped by the show; the editor still embeds them.
  var slides = embed
    ? all
    : all.filter(function (el) {
        return !el.hasAttribute("data-hidden");
      });
  if (!deck || slides.length === 0) return;
  var current = -1;
  // The stage's size in slide pixels (the deck's slide size, 1920×1080 unless it names another).
  var W = deck.offsetWidth || 1920;
  var H = deck.offsetHeight || 1080;

  function fit() {
    var scale = Math.min(window.innerWidth / W, window.innerHeight / H);
    var x = (window.innerWidth - W * scale) / 2;
    var y = (window.innerHeight - H * scale) / 2;
    deck.style.transform = "translate(" + x + "px," + y + "px) scale(" + scale + ")";
  }

  function indexFor(ref) {
    if (!ref) return 0;
    // A hidden slide's id lands on the next shown slide (or the last one).
    for (var i = 0; i < all.length; i++) {
      if (all[i].id !== ref) continue;
      for (var j = i; j < all.length; j++) {
        var index = slides.indexOf(all[j]);
        if (index >= 0) return index;
      }
      return slides.length - 1;
    }
    // The editor addresses slides without an id by position, as "#2".
    var n = parseInt(ref.replace(/^#/, ""), 10);
    return isNaN(n) ? 0 : Math.min(slides.length - 1, Math.max(0, n - 1));
  }

  // The control strip's "3 / 12", once the strip is there (see `controls`).
  var count = null;
  // When the slide on screen showed, on the document's animation clock (see keepTime).
  var shownAt = null;
  var transition = null;
  function morphNames(slide, enabled) {
    var seen = Object.create(null);
    Array.prototype.forEach.call(slide.querySelectorAll("[data-morph]"), function (el) {
      var key = el.getAttribute("data-morph");
      // Invalid or duplicate names must not break the whole browser transition.
      var valid = /^[a-z][a-z0-9-]*$/.test(key) && !seen[key];
      seen[key] = true;
      el.style.viewTransitionName = enabled && valid ? "slop-" + key : "";
    });
  }

  // Presented by hand, a slide shows as it ends up. Animations timed to the narration (delayed
  // by TIMED_MS or more, as the linter takes them, see TIMED_DELAY in src-tauri/src/lint/css.rs)
  // only play out while the app plays the show ({ type: "slop:playing", playing }, or `?playing`
  // for a page loaded while it does) and in captures, which have a clock; otherwise nobody says
  // the words they wait for. So each is put on its last frame as its slide shows: what came in
  // is there, what left again is gone. Entrances run, and so do loops that carry on across
  // slides. The slide's own loops (the ones that repeat forever) run too, without waiting: when
  // one of them is timed, all of them are put where they are as the last of them starts, so
  // loops staggered by their delays (crates on a conveyor) stay apart as they are in the playing
  // show. One on an element still coming in waits for that entrance, which it would cut short,
  // and joins the others where they are by then. The editor's previews (`embed`) are left to
  // the editor, and stills and captures to what renders them.
  var TIMED_MS = 1000;
  // The longest a loop waits for its element's entrance.
  var ENTRANCE_MS = 2000;
  var playing = params.has("playing");
  // Animations the narration clock or `settle` took over (see keepTime), the ones resting on
  // their last frame, and the ones held at a moment.
  var driven = typeof WeakSet === "function" ? new WeakSet() : null;
  var ended = driven && new WeakSet();
  var held = driven && new WeakSet();
  // The ones running before any slide showed (a loop the deck starts as it loads): never a
  // slide's own, though the opening slide shows within a frame of them.
  var ambient = driven && new WeakSet();
  // Loops waiting for their element's entrance (see `settle`).
  var waiting = driven && new WeakSet();
  // What `settle` or the clock took over on the slide on screen. One that is over without
  // keeping its last frame is no longer among the document's animations, and has to be found
  // again to play once more.
  var settled = [];
  function remember(animation) {
    if (settled.indexOf(animation) < 0) settled.push(animation);
  }
  // The animations there are, with the ones remembered; not the ones cancelled since.
  function animations() {
    var list = document.getAnimations();
    settled = settled.filter(function (animation) {
      return animation.playState !== "idle";
    });
    settled.forEach(function (animation) {
      if (list.indexOf(animation) < 0) list.push(animation);
    });
    return list;
  }
  // Whether `animation` is a CSS animation the slide started as it showed, for the clock or
  // `settle` to move: not one paused on purpose by the deck's styles, running since before the
  // slide showed, or running since the deck loaded.
  function ownedBy(slide, animation) {
    var target = animation.effect && animation.effect.target;
    if (typeof animation.animationName !== "string" || !target || !slide.contains(target)) return false;
    if (animation.playState === "paused" && !ended.has(animation) && !held.has(animation)) return false;
    if (driven.has(animation)) return true;
    if (ambient.has(animation)) return false;
    var began = animation.startTime;
    return !(shownAt !== null && began !== null && began < shownAt - 50);
  }
  function now() {
    return document.timeline ? document.timeline.currentTime : null;
  }
  // Where the slide's `loops` that were put past their wait are by now: at `latest` or beyond.
  function lead(loops, latest) {
    var to = latest;
    loops.forEach(function (loop) {
      if (driven.has(loop) && loop.playState !== "idle" && loop.currentTime > to) to = loop.currentTime;
    });
    return to;
  }
  // Puts `loop` where the slide's other `loops` are once `entrance`, on the same element, is over.
  function follow(loop, entrance, loops, latest, slide) {
    if (waiting.has(loop)) return;
    waiting.add(loop);
    entrance.finished.then(
      function () {
        if (!waiting.has(loop)) return;
        waiting.delete(loop);
        if (playing || slides[current] !== slide || loop.playState === "idle") return;
        var to = lead(loops, latest);
        if (loop.currentTime >= to) return;
        loop.currentTime = to;
        driven.add(loop);
      },
      function () {
        waiting.delete(loop);
      }
    );
  }
  function settle() {
    var slide = slides[current];
    if (embed || still || playing || !slide || !driven || !document.getAnimations) return;
    var loops = [];
    // Entrances still running: not timed, and not the clock's.
    var entering = [];
    // When the last of the slide's loops starts, in ms after the slide shows.
    var latest = 0;
    animations().forEach(function (animation) {
      if (!ownedBy(slide, animation)) return;
      var timing = animation.effect.getComputedTiming();
      if (timing.endTime === Infinity) {
        loops.push(animation);
        latest = Math.max(latest, timing.delay || 0);
        return;
      }
      if (!driven.has(animation)) {
        if (!(timing.delay >= TIMED_MS)) {
          if (animation.playState === "running") entering.push(animation);
          return;
        }
        driven.add(animation);
      }
      ended.delete(animation);
      held.delete(animation);
      try {
        animation.finish();
        remember(animation);
      } catch (e) {
        // One that cannot end (a playback rate of 0) stays as it is.
      }
    });
    // The loops the clock or an earlier round already put past their wait have run on since.
    var to = lead(loops, latest);
    loops.forEach(function (animation) {
      if (latest >= TIMED_MS && !(animation.currentTime >= latest)) {
        // The entrance on its element that ends last, if any: one over soon, as entrances are,
        // not something that moves for as long as the slide shows.
        var entrance = null;
        var left = 0;
        entering.forEach(function (other) {
          if (other.effect.target !== animation.effect.target || !other.finished) return;
          var rest = other.effect.getComputedTiming().endTime - (other.currentTime || 0);
          if (rest > left && rest <= ENTRANCE_MS) {
            entrance = other;
            left = rest;
          }
        });
        if (entrance) follow(animation, entrance, loops, latest, slide);
        else {
          waiting.delete(animation);
          animation.currentTime = to;
          // Its start moved with that: the narration clock still takes it for the slide's.
          driven.add(animation);
        }
      }
      if (held.has(animation)) {
        held.delete(animation);
        animation.play();
      }
    });
  }

  function show(index) {
    index = Math.min(slides.length - 1, Math.max(0, index));
    if (index === current) return;
    var previous = current;
    current = index;
    if (transition) transition.skipTransition();
    var motion = !window.matchMedia || !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    var canMorph = previous >= 0 && !embed && !params.has("static") && motion &&
      document.startViewTransition && slides[index].querySelector("[data-morph]") &&
      slides[previous].querySelector("[data-morph]");
    function update() {
      if (current !== index) return;
      // (A preview is one slide, shown as its page loads: there the clock has them all, as ever.)
      if (previous < 0 && !embed && ambient && document.getAnimations) {
        // No slide shows yet (nor does one the file marks as shown: its animations start with
        // it below), so what runs now runs for the deck, not for a slide.
        all.forEach(function (el) {
          el.classList.remove("active");
        });
        document.getAnimations().forEach(function (animation) {
          ambient.add(animation);
        });
      }
      slides.forEach(function (el, i) {
        morphNames(el, !!canMorph && i === index);
        el.classList.toggle("active", i === index);
      });
      shownAt = now();
      // The slide before took its animations with it.
      settled = [];
      settle();
    }
    if (canMorph) {
      morphNames(slides[previous], true);
      var next = document.startViewTransition(update);
      transition = next;
      // A rejected snapshot (e.g. duplicate author CSS names) still switches the slide.
      next.ready.catch(function () {});
      next.finished.catch(function () {}).then(function () {
        if (transition !== next) return;
        transition = null;
        slides.forEach(function (el) { morphNames(el, false); });
      });
    } else update();
    if (count) count.textContent = index + 1 + " / " + slides.length;
    if (embed) return;
    var id = slides[index].id || String(index + 1);
    try {
      history.replaceState(null, "", "#" + id);
    } catch (e) {
      // Sandboxed frames and some file:// contexts refuse URL updates; navigation still works.
    }
    if (framed) window.parent.postMessage({ type: "slop:slide", id: slides[index].id || null, index: index }, "*");
  }

  // Review marks drawn in the editor (the slopslide:review block), hidden until R or ?review
  // shows them. The editor draws them itself, so embedded previews leave them out.
  var review = null;
  var reviewData = document.getElementById("slopslide-review");
  if (reviewData && !embed) {
    try {
      review = JSON.parse(reviewData.textContent);
    } catch (e) {
      review = null;
    }
  }
  var SVG = "http://www.w3.org/2000/svg";
  // Widths in screen pixels, as the editor draws them.
  var INK = { pen: { width: 4, opacity: 1 }, highlighter: { width: 28, opacity: 0.4 } };

  // SVG path data for a smooth curve through a stroke's points (fractions of the slide), as the
  // app draws it: from the first point to halfway to the next, then from halfway to halfway,
  // bent by each point between as a quadratic Bézier control point, to the last point.
  function smoothPath(points) {
    var xy = points.map(function (p) {
      return [p[0] * W, p[1] * H];
    });
    var at = function (x, y) {
      return Math.round(x * 10) / 10 + " " + Math.round(y * 10) / 10;
    };
    var halfway = function (i) {
      return at((xy[i][0] + xy[i + 1][0]) / 2, (xy[i][1] + xy[i + 1][1]) / 2);
    };
    var last = xy.length - 1;
    if (last < 2) {
      return xy
        .map(function (p, i) {
          return (i ? "L" : "M") + at(p[0], p[1]);
        })
        .join("");
    }
    var d = "M" + at(xy[0][0], xy[0][1]) + "L" + halfway(0);
    for (var i = 1; i < last; i++) {
      d += "Q" + at(xy[i][0], xy[i][1]) + " " + (i === last - 1 ? at(xy[last][0], xy[last][1]) : halfway(i));
    }
    return d;
  }

  function drawReview(slide, strokes) {
    var svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("class", "slop-review");
    svg.setAttribute("viewBox", "0 0 " + W + " " + H);
    svg.setAttribute("preserveAspectRatio", "none");
    svg.setAttribute("aria-hidden", "true");
    strokes.forEach(function (stroke) {
      var ink = stroke && INK[stroke.tool];
      var points = stroke && stroke.points;
      if (!ink || !Array.isArray(points) || points.length === 0) return;
      var d = smoothPath(points);
      // A tap never moves; a tiny step makes the round cap draw it as a dot.
      if (points.every(function (p) { return p[0] === points[0][0] && p[1] === points[0][1]; })) d += "l0.01 0";
      var path = document.createElementNS(SVG, "path");
      path.setAttribute("d", d);
      path.setAttribute("fill", "none");
      path.setAttribute("stroke", String(stroke.color));
      path.setAttribute("stroke-width", String(ink.width));
      path.setAttribute("stroke-opacity", String(ink.opacity));
      path.setAttribute("stroke-linecap", "round");
      path.setAttribute("stroke-linejoin", "round");
      path.setAttribute("vector-effect", "non-scaling-stroke");
      svg.appendChild(path);
    });
    slide.appendChild(svg);
  }

  /** Shows or hides the review marks; false when the deck has none. */
  function toggleReview(on) {
    if (!review || typeof review !== "object") return false;
    if (on) {
      all.forEach(function (slide) {
        var strokes = slide.id && review[slide.id];
        if (Array.isArray(strokes) && !slide.querySelector(":scope > .slop-review")) drawReview(slide, strokes);
      });
    }
    if (on) root.setAttribute("data-slop-review", "");
    else root.removeAttribute("data-slop-review");
    return true;
  }
  if (params.has("review")) toggleReview(true);

  // Text boxes with data-autofit="shrink" shrink their text until it fits their box. Every
  // font size in the box scales by the same factor, set inline; `original` gives back what the
  // inline font size was before, so the slide editor saves the markup without the fit.
  // Scales are tried in hundredths, down to FIT_MIN of them.
  var FIT_MIN = 20;
  var fitted = typeof Map === "function" ? new Map() : null;
  var fitScales = typeof Map === "function" ? new Map() : null;
  // The hundredths each box was last shrunk to, which is where the next search for it begins.
  var fitHints = fitted && new WeakMap();

  function overflows(el) {
    return el.scrollHeight > el.clientHeight + 1 || el.scrollWidth > el.clientWidth + 1;
  }

  function fitNodes(el) {
    return [el].concat(
      Array.prototype.filter.call(el.querySelectorAll("*"), function (node) {
        return !node.closest("svg") || node.tagName.toLowerCase() === "svg";
      }),
    );
  }

  /** Puts back the font sizes `fitText` changed in `el`. */
  function unfitText(el) {
    if (!fitted) return;
    fitNodes(el).forEach(function (node) {
      var before = fitted.get(node);
      if (!before) return;
      fitted.delete(node);
      if (before.value) node.style.setProperty("font-size", before.value, before.priority);
      else node.style.removeProperty("font-size");
      if (!node.getAttribute("style")) node.removeAttribute("style");
    });
    fitScales.delete(el);
  }

  /**
   * The most hundredths, from FIT_MIN up, at which `fits` holds, given that it does not at 100
   * and holds for everything under the answer. Every question lays the box out again, so the
   * search begins at `near`, the answer the box had last time, and steps away from it, twice as
   * far each time, until the answer lies between two steps: text that is typed into, or that is
   * fitted again once a font arrived, mostly still fits where it did, or nearly.
   */
  function searchFit(fits, near) {
    var lo = FIT_MIN;
    var hi = 100;
    if (near > lo && near < hi) {
      var grows = fits(near);
      if (grows) lo = near;
      else hi = near;
      for (var step = 1; hi - lo > step; step *= 2) {
        var probe = grows ? lo + step : hi - step;
        var fitsThere = fits(probe);
        if (fitsThere) lo = probe;
        else hi = probe;
        if (fitsThere !== grows) break;
      }
    }
    while (hi - lo > 1) {
      var mid = (lo + hi) >> 1;
      if (fits(mid)) lo = mid;
      else hi = mid;
    }
    return lo;
  }

  /** Shrinks the text of a `data-autofit="shrink"` box until it fits; false when it already does. */
  function fitText(el) {
    if (!fitted) return false;
    unfitText(el);
    if (el.getAttribute("data-autofit") !== "shrink" || (!el.clientHeight && !el.clientWidth) || !overflows(el)) {
      return false;
    }
    var nodes = fitNodes(el);
    var sizes = nodes.map(function (node) {
      return parseFloat(getComputedStyle(node).fontSize) || 0;
    });
    nodes.forEach(function (node) {
      fitted.set(node, {
        value: node.style.getPropertyValue("font-size"),
        priority: node.style.getPropertyPriority("font-size"),
      });
    });
    var scaleTo = function (k) {
      nodes.forEach(function (node, i) {
        if (sizes[i]) node.style.setProperty("font-size", Math.round(sizes[i] * k * 100) / 100 + "px", "important");
      });
    };
    // The scale last tried, so the answer is not set twice when the search ends on it.
    var set = 0;
    var best = searchFit(function (hundredths) {
      set = hundredths;
      scaleTo(hundredths / 100);
      return !overflows(el);
    }, fitHints.get(el));
    if (set !== best) scaleTo(best / 100);
    fitHints.set(el, best);
    fitScales.set(el, best / 100);
    return true;
  }

  // What has arrived since the last fit of all boxes that changes how text measures: an image or
  // a style sheet (`arrived`), or a web font (more of them loaded than `fontsFitted`).
  var arrived = false;
  var fontsFitted = 0;

  /** How many web fonts are loaded; -1 where the browser does not say. */
  function fontsLoaded() {
    if (!document.fonts || !document.fonts.forEach) return -1;
    var loaded = 0;
    document.fonts.forEach(function (face) {
      if (face.status === "loaded") loaded += 1;
    });
    return loaded;
  }

  function fitAll() {
    arrived = false;
    fontsFitted = fontsLoaded();
    // An embedded preview shows one slide and never another, so only that one is fitted.
    var within = embed ? slides[current] : document;
    Array.prototype.forEach.call(within.querySelectorAll('.slide [data-autofit="shrink"]'), fitText);
  }

  /** Fits every box again if anything arrived that the last fit did not see. */
  function refit() {
    if (arrived || fontsFitted < 0 || fontsLoaded() !== fontsFitted) fitAll();
  }

  window.slopAutofit = {
    fit: fitText,
    unfit: unfitText,
    fitAll: fitAll,
    /** What `node`'s inline font size was before a fit: { value, priority }, or null when not fitted. */
    original: function (node) {
      return (fitted && fitted.get(node)) || null;
    },
    /** How far the box `el` is shrunk (1 when it is not). */
    scale: function (el) {
      return (fitScales && fitScales.get(el)) || 1;
    },
  };

  window.addEventListener("resize", fit);
  fit();
  show(indexFor(embed ? params.get("slide") : decodeURIComponent(location.hash.slice(1))));
  // Fitted before the first paint, and again once web fonts are in and once the page has loaded,
  // if something arrived by then. An image's or a style sheet's `load` and `error` do not bubble,
  // so they are caught on the way down; the page's own `load` is no arrival.
  fitAll();
  ["load", "error"].forEach(function (type) {
    document.addEventListener(
      type,
      function (event) {
        if (event.target !== document) arrived = true;
      },
      true,
    );
  });
  window.addEventListener("load", refit);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(refit);

  function toggleFullscreen() {
    if (document.fullscreenElement) document.exitFullscreen();
    else root.requestFullscreen && root.requestFullscreen();
  }

  // The screen blanked to black or white, the slide staying where it is underneath.
  function blank(color) {
    if (root.getAttribute("data-slop-blank") === color) root.removeAttribute("data-slop-blank");
    else root.setAttribute("data-slop-blank", color);
  }
  /** Brings the slide back when the screen is blank; false when it was not. */
  function unblank() {
    if (!root.hasAttribute("data-slop-blank")) return false;
    root.removeAttribute("data-slop-blank");
    return true;
  }

  // The digits typed so far of a slide number, which Enter jumps to; forgotten after a pause.
  var typed = "";
  var typedTimer = null;
  var TYPED_MS = 3000;
  function forget() {
    typed = "";
    clearTimeout(typedTimer);
  }

  /** Where a navigation key goes: a slide index, or null when `key` is none. */
  function destination(key, shift) {
    var lower = key.length === 1 ? key.toLowerCase() : key;
    if (key === " ") return shift ? current - 1 : current + 1;
    // A file of its own also takes N and P; in the app those letters are the presenter's.
    if (!framed && lower === "n") return current + 1;
    if (!framed && lower === "p") return current - 1;
    if (shift) return null;
    if (key === "ArrowRight" || key === "ArrowDown" || key === "PageDown" || key === "Enter") return current + 1;
    if (key === "ArrowLeft" || key === "ArrowUp" || key === "PageUp" || key === "Backspace") return current - 1;
    if (key === "Home") return 0;
    if (key === "End") return slides.length - 1;
    return null;
  }

  /** Acts on a key pressed without ⌘, Ctrl or Alt; false when it is none of the player's. */
  function navigate(key, shift) {
    var lower = key.length === 1 ? key.toLowerCase() : key;
    if (/^[0-9]$/.test(key)) {
      typed = (typed + key).slice(-4);
      clearTimeout(typedTimer);
      typedTimer = setTimeout(forget, TYPED_MS);
      return true;
    }
    var number = typed;
    forget();
    if (lower === "b" || key === ".") blank("black");
    else if (lower === "w") blank("white");
    else if (lower === "f" && !framed) toggleFullscreen();
    else if (key === "Enter" && number && !shift) {
      unblank();
      show(parseInt(number, 10) - 1);
    } else {
      var to = destination(key, shift);
      if (to === null) return false;
      // On a blank screen the key only brings the slide back.
      if (!unblank()) show(to);
    }
    return true;
  }

  /** Whether a key pressed on `el` is its own: typing in a field, or Enter and Space on a control. */
  function keepsKey(el, key) {
    if (!el || !el.closest) return false;
    if (el.closest("input, textarea, select, [contenteditable]")) return true;
    return (key === "Enter" || key === " ") && !!el.closest("a[href], button, summary, video, audio");
  }

  window.addEventListener("keydown", function (event) {
    if (framed) {
      var mod = event.metaKey || event.ctrlKey;
      var message = { type: "slop:key", key: event.key, mod: mod, shift: event.shiftKey };
      if (event.altKey) message.alt = true;
      window.parent.postMessage(message, "*");
    }
    if (embed) return;
    // With a modifier the key is the browser's (find, back, reload) or the system's.
    if (event.metaKey || event.ctrlKey || event.altKey || keepsKey(event.target, event.key)) return;
    if (event.key === "r" || event.key === "R") {
      if (toggleReview(!root.hasAttribute("data-slop-review"))) event.preventDefault();
    } else if (navigate(event.key, event.shiftKey)) event.preventDefault();
  });

  // Narration playing in the app keeps the slide's timed animations with it (src/lib/slideClock.ts):
  // { type: "slop:clock", slide, at } puts each CSS animation that began as that slide showed
  // (the ones under `.slide.active`) `at` seconds in, as a video export has them, though the
  // slide may have shown long before the narration started. One that was running before (a
  // loop carrying on across slides) or is paused on purpose is left alone, and one is only
  // moved once it drifted, so nothing stutters. With `paused`, they are held at `at` instead of
  // running on from it (the timeline's playhead while it does not play), and `at: null` lets
  // the ones held so run again.
  function releaseTime() {
    if (!held || !document.getAnimations) return;
    document.getAnimations().forEach(function (animation) {
      if (!held.has(animation)) return;
      held.delete(animation);
      animation.play();
    });
  }
  function keepTime(id, at, paused) {
    var slide = slides[current];
    if (!slide || (id && slide.id !== id) || !driven || !document.getAnimations || !(at >= 0)) return;
    var ms = at * 1000;
    animations().forEach(function (animation) {
      var effect = animation.effect;
      // CSS transitions (the slide's fade) are not the slide's timeline.
      // A preview has no slide before this one to fade from, only black: it is there at once.
      if (embed && effect && effect.target === slide && animation.transitionProperty === "opacity") animation.finish();
      if (!ownedBy(slide, animation)) return;
      driven.add(animation);
      remember(animation);
      var end = effect.getComputedTiming().endTime;
      if (ms >= end) {
        // Past its end it rests on its last frame instead of starting over.
        animation.currentTime = end;
        animation.pause();
        ended.add(animation);
        return;
      }
      ended.delete(animation);
      if (paused) {
        animation.currentTime = ms;
        animation.pause();
        held.add(animation);
        return;
      }
      held.delete(animation);
      if (Math.abs((animation.currentTime || 0) - ms) > 40) animation.currentTime = ms;
      if (animation.playState === "paused") animation.play();
    });
  }
  window.addEventListener("message", function (event) {
    var data = event.data;
    if (!framed || !data || data.type !== "slop:clock") return;
    if (data.at === null) releaseTime();
    else keepTime(data.slide, Number(data.at), !!data.paused);
  });

  if (embed) return;
  // The presenter forwards keys pressed while its drawing tools have focus: { type: "slop:go",
  // key, shift }. Its controls come up when the pointer nears the bottom, and the cursor comes
  // and goes with the pointer, whose moves over the slide only this page sees: it says so, and how
  // far above the bottom the pointer is ({ type: "slop:pointer", bottom }, at most every
  // POINTER_MS, often enough for the controls to follow), and hides the cursor while the
  // presenter says the pointer rests ({ type: "slop:idle", idle }). It also says whether it
  // plays the show by itself ({ type: "slop:playing", playing }, see `settle`).
  var POINTER_MS = 50;
  var pointerTold = 0;
  window.addEventListener("message", function (event) {
    var data = event.data;
    if (!framed || !data) return;
    if (data.type === "slop:go") navigate(String(data.key), !!data.shift);
    if (data.type === "slop:playing") {
      playing = !!data.playing;
      // Stopped, the slide shows as it ends up again; playing, the narration clock has it.
      settle();
    }
    if (data.type === "slop:idle") {
      if (data.idle) root.setAttribute("data-slop-idle", "");
      else root.removeAttribute("data-slop-idle");
      // The first move after a rest is told at once, so the cursor is back at once.
      if (data.idle) pointerTold = 0;
    }
  });
  if (framed) {
    document.addEventListener("mousemove", function (event) {
      var now = Date.now();
      // Once told, the moves that follow say nothing new, also while the presenter's answer
      // that the pointer no longer rests is on its way.
      if (now - pointerTold < POINTER_MS) return;
      pointerTold = now;
      window.parent.postMessage({ type: "slop:pointer", bottom: window.innerHeight - event.clientY }, "*");
    });
  }
  window.addEventListener("hashchange", function () {
    show(indexFor(decodeURIComponent(location.hash.slice(1))));
  });
  document.addEventListener("click", function (event) {
    if (event.target.closest("a, button, input, select, textarea, video, [contenteditable], .slop-controls")) return;
    // On a blank screen the click only brings the slide back.
    if (unblank()) return;
    show(event.clientX < window.innerWidth / 4 ? current - 1 : current + 1);
  });
  var touchX = null;
  document.addEventListener("touchstart", function (event) {
    touchX = event.touches[0].clientX;
  });
  document.addEventListener("touchend", function (event) {
    if (touchX === null) return;
    var dx = event.changedTouches[0].clientX - touchX;
    if (Math.abs(dx) > 40) show(current + (dx < 0 ? 1 : -1));
    touchX = null;
  });

  // A file opened in a browser has nothing saying how to operate it: a small strip of controls
  // (previous, "3 / 12", next, full screen) at the bottom shows while the pointer moves or after
  // a touch and goes again after a pause. The app's frames have controls of their own, and a
  // still or a capture is not operated at all. Hidden, the strip takes no press and no focus
  // (runtime.css), and it is never as wide as the slide, so pressing the slide still advances.
  if (framed || still) return;
  var IDLE_MS = 2500;
  var ICONS = {
    previous: "M15 6l-6 6 6 6",
    next: "M9 6l6 6-6 6",
    fullscreen: "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5",
  };
  function control(label, icon, run) {
    var button = document.createElement("button");
    button.type = "button";
    button.setAttribute("aria-label", label);
    button.title = label;
    var svg = document.createElementNS(SVG, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("aria-hidden", "true");
    var path = document.createElementNS(SVG, "path");
    path.setAttribute("d", icon);
    svg.appendChild(path);
    button.appendChild(svg);
    // Pressed with the pointer it leaves the focus where it was, so the strip can go again.
    button.addEventListener("mousedown", function (event) {
      event.preventDefault();
    });
    button.addEventListener("click", run);
    return button;
  }
  var strip = document.createElement("div");
  strip.className = "slop-controls";
  strip.setAttribute("role", "toolbar");
  strip.setAttribute("aria-label", "Slide controls");
  strip.appendChild(
    control("Previous slide (←)", ICONS.previous, function () {
      if (!unblank()) show(current - 1);
    }),
  );
  count = document.createElement("span");
  count.className = "slop-controls-count";
  count.textContent = current + 1 + " / " + slides.length;
  strip.appendChild(count);
  strip.appendChild(
    control("Next slide (→)", ICONS.next, function () {
      if (!unblank()) show(current + 1);
    }),
  );
  if (root.requestFullscreen) strip.appendChild(control("Full screen (F)", ICONS.fullscreen, toggleFullscreen));
  document.body.appendChild(strip);

  var idle = null;
  var over = false;
  function hideControls() {
    // It stays while the pointer is on it or the keyboard is in it.
    if (over || strip.contains(document.activeElement)) return;
    root.removeAttribute("data-slop-controls");
  }
  function showControls() {
    root.setAttribute("data-slop-controls", "");
    clearTimeout(idle);
    idle = setTimeout(hideControls, IDLE_MS);
  }
  document.addEventListener("mousemove", showControls);
  document.addEventListener("touchstart", showControls);
  strip.addEventListener("mouseenter", function () {
    over = true;
  });
  strip.addEventListener("mouseleave", function () {
    over = false;
    showControls();
  });
  strip.addEventListener("focusout", showControls);
})();
