  // ---- Cropping an image (see "Cropping" in 00-header.js): the whole picture shows under a frame
  // that says what is kept, and a cropped image is a frame of its own around the picture.

  // The attributes that stay with the picture; the others are the element's, so its frame has them.
  var PICTURE_ATTRS = /^(src|srcset|sizes|alt|width|height|loading|decoding|crossorigin|referrerpolicy|fetchpriority)$/i;
  // What an element looks like and where it sits, which it keeps as it turns into a frame and back.
  var CROP_LOOK = [
    "box-sizing", "position", "left", "top", "width", "height", "margin-top", "margin-right", "margin-bottom", "margin-left",
    "grid-row-start", "grid-row-end", "grid-column-start", "grid-column-end", "align-self", "justify-self",
    "border-top-style", "border-right-style", "border-bottom-style", "border-left-style",
    "border-top-width", "border-right-width", "border-bottom-width", "border-left-width",
    "border-top-color", "border-right-color", "border-bottom-color", "border-left-color",
    "border-top-left-radius", "border-top-right-radius", "border-bottom-right-radius", "border-bottom-left-radius",
    "background-color", "box-shadow", "filter", "clip-path", "opacity", "mix-blend-mode", "z-index",
    "transform", "translate", "rotate", "scale",
  ];
  // What the deck's rules for images would draw a second time on the picture in a frame.
  var PICTURE_PLAIN = {
    "margin-top": "0px", "margin-right": "0px", "margin-bottom": "0px", "margin-left": "0px",
    "padding-top": "0px", "padding-right": "0px", "padding-bottom": "0px", "padding-left": "0px",
    "border-top-width": "0px", "border-right-width": "0px", "border-bottom-width": "0px", "border-left-width": "0px",
    "border-top-left-radius": "0px", "border-top-right-radius": "0px", "border-bottom-right-radius": "0px",
    "border-bottom-left-radius": "0px", "min-width": "0px", "min-height": "0px", "max-height": "none", "box-shadow": "none",
    filter: "none", "clip-path": "none", opacity: "1", "mix-blend-mode": "normal", transform: "none", translate: "none",
    rotate: "none", scale: "none",
  };
  // The least a crop leaves of an image, in slide pixels, and how far the zoom slider goes.
  var MIN_CROP = 16;
  var MAX_CROP_ZOOM = 4;
  var CROP_RATIOS = [["1:1", 1], ["4:3", 4 / 3], ["3:2", 3 / 2], ["16:9", 16 / 9], ["3:4", 3 / 4], ["2:3", 2 / 3], ["9:16", 9 / 16]];

  style.textContent +=
    "[data-slop-cropping] { opacity: 0 !important; }" +
    "[data-slop-crop] { position: fixed; z-index: 2147483647; width: 0; height: 0; }" +
    "[data-slop-crop][hidden], [data-slop-crop-bar][hidden] { display: none; }" +
    "[data-slop-crop] > * { position: absolute; box-sizing: border-box; touch-action: none; cursor: move; }" +
    "[data-slop-crop] img { position: absolute; display: block; margin: 0 !important; padding: 0 !important; border: 0 !important;" +
    " border-radius: 0 !important; min-width: 0 !important; min-height: 0 !important; max-width: none !important; max-height: none !important;" +
    " box-shadow: none !important; filter: none !important; transform: none !important; object-fit: fill !important; pointer-events: none; }" +
    "[data-slop-crop] > [data-crop-rest] { background: var(--slop-canvas); outline: 1px solid var(--slop-accent); }" +
    "[data-slop-crop] > [data-crop-rest] > img { opacity: 0.4 !important; }" +
    "[data-slop-crop] > [data-crop-kept] { overflow: hidden; }" +
    "[data-slop-crop] > [data-crop-frame] { pointer-events: none; outline: 2px solid var(--slop-accent); }" +
    // Lines at the thirds while the crop is being dragged.
    "[data-slop-crop][data-dragging] > [data-crop-frame]::before, [data-slop-crop][data-dragging] > [data-crop-frame]::after {" +
    " content: ''; position: absolute; opacity: 0.8; border: 0 solid var(--slop-handle); }" +
    "[data-slop-crop] > [data-crop-frame]::before { inset: 0 33.33%; border-width: 0 1px !important; }" +
    "[data-slop-crop] > [data-crop-frame]::after { inset: 33.33% 0; border-width: 1px 0 !important; }" +
    // Brackets at the corners and bars on the sides, each with room around it to grab.
    "[data-slop-crop] > [data-crop-dir] { width: 32px; height: 32px; margin: -16px 0 0 -16px;" +
    " transform: scale(var(--crop-scale, 1)); }" +
    "[data-slop-crop] > [data-crop-dir]::before { content: ''; position: absolute; box-sizing: border-box; inset: 10px;" +
    " background: var(--slop-handle); border: 2px solid var(--slop-accent); border-radius: 3px; box-shadow: 0 1px 3px var(--slop-scrim); }" +
    "[data-slop-crop] > [data-crop-dir][data-axis=x]::before { inset: 4px 11px; }" +
    "[data-slop-crop] > [data-crop-dir][data-axis=y]::before { inset: 11px 4px; }" +
    "[data-slop-crop][data-narrow] > [data-axis=y], [data-slop-crop][data-flat] > [data-axis=x] { display: none; }" +
    "[data-slop-crop-bar] { position: fixed; z-index: 2147483647; display: flex; align-items: center; gap: 8px; padding: 6px 8px;" +
    " transform: scale(var(--crop-scale, 1)); transform-origin: 0 0;" +
    " border-radius: 10px; background: var(--slop-overlay); color: var(--slop-overlay-foreground); font: 500 12px/16px system-ui, sans-serif;" +
    " white-space: nowrap; box-shadow: 0 2px 10px var(--slop-scrim); outline: 1px solid color-mix(in srgb, var(--slop-overlay-foreground) 20%, transparent); }" +
    "[data-slop-crop-bar], [data-slop-crop-bar] * { box-sizing: border-box; cursor: default; letter-spacing: normal; text-transform: none; }" +
    "[data-slop-crop-bar] label { display: flex; align-items: center; gap: 6px; }" +
    "[data-slop-crop-bar] select, [data-slop-crop-bar] button { height: 24px; margin: 0; padding: 0 8px; border: 0; border-radius: 6px;" +
    " font: inherit; color: inherit; background: color-mix(in srgb, var(--slop-overlay-foreground) 12%, transparent); }" +
    "[data-slop-crop-bar] button:hover { background: color-mix(in srgb, var(--slop-overlay-foreground) 22%, transparent); }" +
    "[data-slop-crop-bar] button[data-crop-do=done] { background: var(--slop-accent); color: var(--slop-handle); }" +
    "[data-slop-crop-bar] input { width: 110px; height: 16px; margin: 0; accent-color: var(--slop-accent); }" +
    "[data-slop-crop-bar] :focus-visible { outline: 2px solid var(--slop-accent); outline-offset: 1px; }";

  var cropUi = document.createElement("div");
  cropUi.setAttribute("data-slop-crop", "");
  cropUi.hidden = true;
  cropUi.innerHTML =
    '<div data-crop-rest><img alt=""></div><div data-crop-kept><img alt=""></div><div data-crop-frame></div>' +
    [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]]
      .map(function (d) {
        var axis = d[0] === 0 ? ' data-axis="y"' : d[1] === 0 ? ' data-axis="x"' : "";
        return '<div data-crop-dir="' + d[0] + " " + d[1] + '"' + axis + ' title="Crop (Shift keeps the proportions)"></div>';
      })
      .join("");
  document.body.appendChild(cropUi);

  var cropBar = document.createElement("div");
  cropBar.setAttribute("data-slop-crop-bar", "");
  cropBar.setAttribute("role", "toolbar");
  cropBar.setAttribute("aria-label", "Crop");
  cropBar.hidden = true;
  cropBar.innerHTML =
    '<select aria-label="Proportions" title="Proportions of the crop"><option value="">Free</option><option value="original">Original</option>' +
    CROP_RATIOS.map(function (r) {
      return '<option value="' + r[1] + '">' + r[0] + "</option>";
    }).join("") +
    '</select><label>Zoom<input type="range" min="100" step="1" aria-label="Zoom" title="Zoom the picture in its frame"></label>' +
    '<button type="button" data-crop-do="reset" title="Show the whole picture">Reset</button>' +
    '<button type="button" data-crop-do="cancel" title="Leave the image as it was (Escape)">Cancel</button>' +
    '<button type="button" data-crop-do="done" title="Crop (Enter)">Done</button>';
  document.body.appendChild(cropBar);

  /** The <img> that `el` shows: itself, or the picture in the frame of a cropped image. Null for anything else. */
  function pictureOf(el) {
    if (!el || !el.tagName) return null;
    if (/^img$/i.test(el.tagName)) return el;
    var only = el.hasAttribute(CROP_ATTR) ? el.firstElementChild : null;
    return only && /^img$/i.test(only.tagName) ? only : null;
  }

  /** Where the picture's box sits in its frame, as shares of the frame: { x, y, w, h }. */
  function pictureBox(frame, img) {
    var share = function (prop, measured, whole) {
      var inline = /^(-?[\d.]+)(%|px)?$/.exec(img.style[prop] || "");
      if (inline && inline[2] === "%") return parseFloat(inline[1]) / 100;
      return whole > 0 ? measured / whole : /^(left|top)$/.test(prop) ? 0 : 1;
    };
    return {
      x: share("left", img.offsetLeft, frame.clientWidth),
      y: share("top", img.offsetTop, frame.clientHeight),
      w: share("width", img.offsetWidth, frame.clientWidth),
      h: share("height", img.offsetHeight, frame.clientHeight),
    };
  }

  /** Whether the cropped image `el` shows a part picked in crop mode, not what its fit makes of the frame. */
  function hasCrop(el) {
    var img = pictureOf(el);
    if (!img || img === el) return false;
    var box = pictureBox(el, img);
    return !(Math.abs(box.x) < 0.001 && Math.abs(box.y) < 0.001 && Math.abs(box.w - 1) < 0.001 && Math.abs(box.h - 1) < 0.001);
  }

  /** Has the picture of the cropped image `el` fill its frame by its fit again, the crop gone; the frame stays. */
  function fillFrame(el) {
    var img = pictureOf(el);
    if (!img || img === el) return;
    img.style.left = img.style.top = "0%";
    img.style.width = img.style.height = "100%";
    img.style.setProperty("object-fit", "cover");
    img.style.removeProperty("object-position");
  }

  /** Where the whole picture of `img` lies when its fit and position put it in `box`. */
  function fittedPicture(box, img) {
    var computed = getComputedStyle(img);
    var fit = computed.getPropertyValue("object-fit") || "fill";
    var nw = img.naturalWidth;
    var nh = img.naturalHeight;
    if (!(nw > 0) || !(nh > 0) || fit === "fill") return { x: box.x, y: box.y, w: box.w, h: box.h };
    var inside = Math.min(box.w / nw, box.h / nh);
    var k = fit === "cover" ? Math.max(box.w / nw, box.h / nh) : fit === "contain" ? inside : fit === "none" ? 1 : Math.min(1, inside);
    var at = (computed.getPropertyValue("object-position") || "50% 50%").split(/\s+/);
    var place = function (value, room) {
      var n = parseFloat(value);
      if (!isFinite(n)) return room / 2;
      return /px$/.test(value) ? n : (room * n) / 100;
    };
    var w = nw * k;
    var h = nh * k;
    return { x: box.x + place(at[0], box.w - w), y: box.y + place(at[1] || "50%", box.h - h), w: w, h: h };
  }

  /** How thick `el`'s border is on each side, with its padding when it is a picture without a frame. */
  function cropEdges(el) {
    var computed = getComputedStyle(el);
    var bare = pictureOf(el) === el;
    var side = function (name) {
      return (parseFloat(computed["border" + name + "Width"]) || 0) + (bare ? parseFloat(computed["padding" + name]) || 0 : 0);
    };
    return { left: side("Left"), top: side("Top"), right: side("Right"), bottom: side("Bottom") };
  }

  // The crop under way, until it is applied or cancelled: the image `el`, its size and turn, and in
  // slide pixels from the top left of its box, before any turn or scale, the `frame` of what is
  // kept and where the whole `picture` lies. `start` is how both were, `ratio` the proportions
  // picked for the frame, `drag` the pointer's doing.
  var crop = null;
  // How much larger than its own pixels the handles and the bar are laid, so they keep their size in
  // the app, which shows this window scaled down; it says by how much (see sizeCropTools).
  var cropScale = 1;

  /** The app shows this window `shown` times its size: the handles and the bar make up for it. */
  function sizeCropTools(shown) {
    cropScale = shown > 0 && shown < 1 ? Math.min(6, 1 / shown) : 1;
    [cropUi, cropBar].forEach(function (node) {
      node.style.setProperty("--crop-scale", String(cropScale));
    });
    layCrop();
  }

  /** Puts the image `el` in crop mode. */
  function startCrop(el) {
    var img = pictureOf(el);
    if (crop || !img || isLocked(el) || !slide.contains(el)) return;
    finishEditing();
    saveNudges();
    if (tool !== "select") useTool("select", true);
    var size = sizeOf(el);
    var edges = cropEdges(el);
    var frame = { x: edges.left, y: edges.top, w: size.w - edges.left - edges.right, h: size.h - edges.top - edges.bottom };
    if (!(frame.w > 0) || !(frame.h > 0)) return;
    var within = img === el ? { x: 0, y: 0, w: 1, h: 1 } : pictureBox(el, img);
    var box = { x: frame.x + within.x * frame.w, y: frame.y + within.y * frame.h, w: within.w * frame.w, h: within.h * frame.h };
    var picture = fittedPicture(box, img);
    // A picture that does not fill its box is cropped from where it ends.
    var kept = {
      x: Math.max(frame.x, picture.x),
      y: Math.max(frame.y, picture.y),
    };
    kept.w = Math.min(frame.x + frame.w, picture.x + picture.w) - kept.x;
    kept.h = Math.min(frame.y + frame.h, picture.y + picture.h) - kept.y;
    if (!(kept.w > 0) || !(kept.h > 0)) return;
    select(el);
    var flips = el.style.transform || "";
    crop = {
      el: el,
      size: size,
      scale: scaleOf(el),
      angle: angleOf(el),
      flip: { x: /scaleX\(-1\)/.test(flips) ? -1 : 1, y: /scaleY\(-1\)/.test(flips) ? -1 : 1 },
      frame: kept,
      picture: picture,
      start: { frame: kept, picture: picture },
      ratio: null,
      drag: null,
    };
    dropHover();
    var src = img.currentSrc || img.src;
    Array.prototype.forEach.call(cropUi.querySelectorAll("img"), function (shown) {
      shown.src = src;
    });
    cropBar.querySelector("select").value = "";
    el.setAttribute("data-slop-cropping", "");
    // The keys come here, wherever crop mode was started from.
    window.focus();
    placeHandles();
    tellCrop();
  }

  function tellCrop() {
    window.parent.postMessage({ type: "slop:edit-crop", slide: slide.id, on: !!crop }, "*");
  }

  /** Whether two boxes are the same to within half a slide pixel. */
  function sameBox(a, b) {
    return ["x", "y", "w", "h"].every(function (key) {
      return Math.abs(a[key] - b[key]) < 0.5;
    });
  }

  /** Ends crop mode, cropping the image to the frame or, without `apply`, leaving it as it was. */
  function finishCrop(apply) {
    if (!crop) return;
    var was = crop;
    crop = null;
    cropUi.hidden = cropBar.hidden = true;
    mark(cropUi, "data-dragging", false);
    was.el.removeAttribute("data-slop-cropping");
    var changed = apply && slide.contains(was.el) && !(sameBox(was.frame, was.start.frame) && sameBox(was.picture, was.start.picture));
    if (changed) {
      var el = cropTo(was);
      if (el !== was.el) select(el);
    }
    placeHandles();
    report();
    tellCrop();
    if (changed) commit();
  }

  /** Gives `el` the styles in `look` inline where it does not have them already. */
  function matchLook(el, look) {
    Object.keys(look).forEach(function (prop) {
      var now = getComputedStyle(el).getPropertyValue(prop);
      if (look[prop] && now !== look[prop]) el.style.setProperty(prop, look[prop]);
    });
  }

  function lookFrom(el) {
    var computed = getComputedStyle(el);
    var look = {};
    CROP_LOOK.forEach(function (prop) {
      look[prop] = computed.getPropertyValue(prop);
    });
    return look;
  }

  /** Moves the attributes of `from` that are not the picture's (its id, classes, styles, marks) to `to`. */
  function handOver(from, to) {
    Array.prototype.slice.call(from.attributes).forEach(function (attr) {
      if (PICTURE_ATTRS.test(attr.name) || attr.name === CROP_ATTR) return;
      to.setAttribute(attr.name, attr.value);
      from.removeAttribute(attr.name);
    });
  }

  /** Puts a frame around the picture `img`, which takes its place and looks as it did; returns the frame. */
  function frameImage(img) {
    var look = lookFrom(img);
    var el = document.createElement("div");
    img.parentElement.insertBefore(el, img);
    el.appendChild(img);
    handOver(img, el);
    el.setAttribute(CROP_ATTR, "");
    el.style.removeProperty("object-fit");
    el.style.removeProperty("object-position");
    matchLook(el, look);
    el.style.padding = "0px";
    el.style.overflow = "hidden";
    img.style.position = "absolute";
    img.style.maxWidth = "none";
    Object.keys(PICTURE_PLAIN).forEach(function (prop) {
      var now = getComputedStyle(img).getPropertyValue(prop);
      if (now && now !== PICTURE_PLAIN[prop] && !(prop.indexOf("min-") === 0 && now === "auto")) {
        img.style.setProperty(prop, PICTURE_PLAIN[prop]);
      }
    });
    return el;
  }

  /** Takes the frame `el` from around its picture, which takes the frame's place and look; returns the picture. */
  function unframeImage(el) {
    var look = lookFrom(el);
    var img = pictureOf(el);
    el.parentElement.insertBefore(img, el);
    img.removeAttribute("style");
    handOver(el, img);
    el.parentElement.removeChild(el);
    img.style.removeProperty("overflow");
    img.style.removeProperty("padding");
    matchLook(img, look);
    return img;
  }

  /** Crops the image of `state` (a finished crop) to its frame; returns the element, which may be a new one. */
  function cropTo(state) {
    var el = state.el;
    var frame = state.frame;
    var picture = state.picture;
    var k = zoom();
    var offset = offsetOf(el);
    var measured = el.getBoundingClientRect().width > 0;
    var center = centerOf(el);
    // How far the middle of the element goes, on the slide.
    var shift = turn(
      (frame.x + frame.w / 2 - state.size.w / 2) * state.scale.x * state.flip.x,
      (frame.y + frame.h / 2 - state.size.h / 2) * state.scale.y * state.flip.y,
      state.angle,
    );
    reserveLayout(el, k);
    var img = pictureOf(el);
    var undistorted = !img.naturalWidth || !img.naturalHeight ||
      Math.abs((picture.w * img.naturalHeight) / (picture.h * img.naturalWidth) - 1) < 0.01;
    if (sameBox(frame, picture)) {
      // All of it shows: a plain image again.
      if (img !== el) el = unframeImage(el);
      el.style.removeProperty("object-fit");
      el.style.removeProperty("object-position");
      if (!undistorted) el.style.setProperty("object-fit", "fill");
    } else {
      if (img === el) el = frameImage(img);
      var share = function (n, whole) {
        return Math.round((n / whole) * 100000) / 1000 + "%";
      };
      img.style.left = share(picture.x - frame.x, frame.w);
      img.style.top = share(picture.y - frame.y, frame.h);
      img.style.width = share(picture.w, frame.w);
      img.style.height = share(picture.h, frame.h);
      img.style.setProperty("object-fit", undistorted ? "cover" : "fill");
      img.style.removeProperty("object-position");
    }
    var edges = cropEdges(el);
    var w = frame.w + edges.left + edges.right;
    var h = frame.h + edges.top + edges.bottom;
    resizeTo(
      { el: el, size: state.size, scale: state.scale, offset: offset, zoom: k },
      (state.scale.x * w) / state.size.w,
      (state.scale.y * h) / state.size.h,
      shift,
    );
    // An element held by its right or bottom edge grows the other way: it goes where it should be.
    if (measured) {
      var now = centerOf(el);
      var dx = center.x / k + shift.x - now.x / k;
      var dy = center.y / k + shift.y - now.y / k;
      if (Math.abs(dx) > 1 || Math.abs(dy) > 1) moveBy(el, dx, dy);
    }
    return el;
  }

  /** Lays the picture, the frame and its handles over the image being cropped, turned and flipped with it. */
  function layCrop() {
    cropUi.hidden = cropBar.hidden = !crop;
    if (!crop) return;
    var k = zoom();
    var center = centerOf(crop.el);
    var kx = k * crop.scale.x;
    var ky = k * crop.scale.y;
    cropUi.style.left = center.x + "px";
    cropUi.style.top = center.y + "px";
    cropUi.style.transform = "rotate(" + crop.angle + "deg) scale(" + crop.flip.x + ", " + crop.flip.y + ")";
    var shown = function (box) {
      return { x: (box.x - crop.size.w / 2) * kx, y: (box.y - crop.size.h / 2) * ky, w: box.w * kx, h: box.h * ky };
    };
    var put = function (node, at) {
      node.style.left = at.x + "px";
      node.style.top = at.y + "px";
      node.style.width = at.w + "px";
      node.style.height = at.h + "px";
    };
    var frame = shown(crop.frame);
    var picture = shown(crop.picture);
    var rest = cropUi.children[0];
    var kept = cropUi.children[1];
    put(rest, picture);
    put(rest.firstChild, { x: 0, y: 0, w: picture.w, h: picture.h });
    put(kept, frame);
    put(kept.firstChild, { x: picture.x - frame.x, y: picture.y - frame.y, w: picture.w, h: picture.h });
    put(cropUi.children[2], frame);
    // A mirrored or turned corner pulls along the other diagonal.
    var turned = crop.flip.x * crop.flip.y < 0;
    Array.prototype.forEach.call(cropUi.querySelectorAll("[data-crop-dir]"), function (handle) {
      var d = handle.getAttribute("data-crop-dir").split(" ").map(Number);
      handle.style.left = frame.x + ((d[0] + 1) / 2) * frame.w + "px";
      handle.style.top = frame.y + ((d[1] + 1) / 2) * frame.h + "px";
      var angle = (d[0] === 0 ? 90 : d[1] === 0 ? 0 : d[0] === d[1] ? 45 : 135) * (turned && d[0] && d[1] ? -1 : 1) + crop.angle;
      handle.style.cursor = ["ew", "nwse", "ns", "nesw"][((Math.round(angle / 45) % 4) + 4) % 4] + "-resize";
    });
    mark(cropUi, "data-narrow", frame.w < 64 * cropScale);
    mark(cropUi, "data-flat", frame.h < 64 * cropScale);
    placeCropBar(center, frame);
    var zoomed = cropZoom();
    var slider = cropBar.querySelector("input");
    slider.max = String(Math.ceil(Math.max(MAX_CROP_ZOOM, zoomed) * 100));
    slider.value = String(Math.round(zoomed * 100));
  }

  /**
   * Puts the bar under the frame, or as near to that as the window has room. Not under the whole
   * picture: that grows as it is zoomed, and would pull the slider away from under the pointer.
   */
  function placeCropBar(center, frame) {
    var left = Infinity;
    var right = -Infinity;
    var bottom = -Infinity;
    [[0, 0], [1, 0], [0, 1], [1, 1]].forEach(function (corner) {
      var at = turn(
        (frame.x + corner[0] * frame.w) * crop.flip.x,
        (frame.y + corner[1] * frame.h) * crop.flip.y,
        crop.angle,
      );
      left = Math.min(left, center.x + at.x);
      right = Math.max(right, center.x + at.x);
      bottom = Math.max(bottom, center.y + at.y);
    });
    var w = (cropBar.offsetWidth || 0) * cropScale;
    var h = (cropBar.offsetHeight || 0) * cropScale;
    var fit = function (at, room) {
      return Math.max(8, Math.min(at, room - 8));
    };
    cropBar.style.left = Math.round(fit((left + right) / 2 - w / 2, window.innerWidth - w)) + "px";
    cropBar.style.top = Math.round(fit(bottom + 20 * cropScale, window.innerHeight - h)) + "px";
  }

  function clampTo(n, min, max) {
    return Math.min(Math.max(n, min), Math.max(min, max));
  }

  /** The whole picture at `at`, kept where it still fills the frame. */
  function heldPicture(at) {
    var frame = crop.frame;
    return {
      x: clampTo(at.x, frame.x + frame.w - at.w, frame.x),
      y: clampTo(at.y, frame.y + frame.h - at.h, frame.y),
      w: at.w,
      h: at.h,
    };
  }

  /** Moves the picture (dx, dy) slide pixels under its frame. */
  function panCrop(from, dx, dy) {
    crop.picture = heldPicture({ x: from.x + dx, y: from.y + dy, w: from.w, h: from.h });
  }

  /**
   * The frame `from` with its handle in direction `d` pulled (dx, dy), inside the `picture`. With a
   * `ratio` (width by height) it keeps those proportions, from the opposite corner or side.
   */
  function pulledFrame(from, picture, d, dx, dy, ratio) {
    var left = from.x;
    var top = from.y;
    var right = from.x + from.w;
    var bottom = from.y + from.h;
    var minW = Math.min(MIN_CROP, from.w);
    var minH = Math.min(MIN_CROP, from.h);
    if (d.x < 0) left = clampTo(left + dx, picture.x, right - minW);
    if (d.x > 0) right = clampTo(right + dx, left + minW, picture.x + picture.w);
    if (d.y < 0) top = clampTo(top + dy, picture.y, bottom - minH);
    if (d.y > 0) bottom = clampTo(bottom + dy, top + minH, picture.y + picture.h);
    if (!ratio) return { x: left, y: top, w: right - left, h: bottom - top };
    // How far it can go each way from the side that stays put, or from the middle.
    var room = function (dir, low, high, start, end) {
      var middle = (low + high) / 2;
      return dir < 0 ? high - start : dir > 0 ? end - low : 2 * Math.min(middle - start, end - middle);
    };
    var roomW = room(d.x, left, right, picture.x, picture.x + picture.w);
    var roomH = room(d.y, top, bottom, picture.y, picture.y + picture.h);
    var wanted = !d.x ? (bottom - top) * ratio : !d.y ? right - left : Math.max(right - left, (bottom - top) * ratio);
    var w = Math.min(Math.max(wanted, minW, minH * ratio), roomW, roomH * ratio);
    var h = w / ratio;
    return {
      x: d.x < 0 ? right - w : d.x > 0 ? left : (left + right - w) / 2,
      y: d.y < 0 ? bottom - h : d.y > 0 ? top : (top + bottom - h) / 2,
      w: w,
      h: h,
    };
  }

  /** Follows the pointer with the frame's side or corner, or the picture under it. */
  function dragCrop(event) {
    var drag = crop.drag;
    var pulled = turn(event.clientX - drag.x, event.clientY - drag.y, -crop.angle);
    var dx = (pulled.x * crop.flip.x) / (drag.zoom * crop.scale.x);
    var dy = (pulled.y * crop.flip.y) / (drag.zoom * crop.scale.y);
    if (!drag.dir) panCrop(drag.picture, dx, dy);
    else {
      var ratio = crop.ratio || (event.shiftKey ? drag.frame.w / drag.frame.h : null);
      crop.frame = pulledFrame(drag.frame, crop.picture, drag.dir, dx, dy, ratio);
    }
    layCrop();
  }

  /** Gives the frame the proportions picked in the bar, about as large as it was and where it was. */
  function setCropRatio(value) {
    var frame = crop.frame;
    var picture = crop.picture;
    // The proportions are those on the slide, where a stretched image is as wide as its scale makes it.
    crop.ratio = value === "original" ? picture.w / picture.h : value ? (Number(value) * crop.scale.y) / crop.scale.x : null;
    if (crop.ratio) {
      var w = Math.min(Math.sqrt(frame.w * frame.h * crop.ratio), picture.w, picture.h * crop.ratio);
      var h = w / crop.ratio;
      crop.frame = {
        x: clampTo(frame.x + (frame.w - w) / 2, picture.x, picture.x + picture.w - w),
        y: clampTo(frame.y + (frame.h - h) / 2, picture.y, picture.y + picture.h - h),
        w: w,
        h: h,
      };
    }
    layCrop();
  }

  /** How far the picture is zoomed in: 1 where it just fills the frame. */
  function cropZoom() {
    return 1 / Math.max(crop.frame.w / crop.picture.w, crop.frame.h / crop.picture.h);
  }

  /** Zooms the picture to `to` times what fills the frame, around the frame's middle. */
  function zoomCrop(to) {
    var by = Math.max(1, to) / cropZoom();
    var frame = crop.frame;
    var picture = crop.picture;
    var cx = frame.x + frame.w / 2;
    var cy = frame.y + frame.h / 2;
    crop.picture = heldPicture({ x: cx - (cx - picture.x) * by, y: cy - (cy - picture.y) * by, w: picture.w * by, h: picture.h * by });
    layCrop();
  }

  /**
   * The whole picture shows again: where it was when this crop began with all of it, else at the
   * size it has now, or zoomed in, as large as the slide has room for.
   */
  function resetCrop() {
    crop.ratio = null;
    cropBar.querySelector("select").value = "";
    var picture = crop.start.picture;
    if (!sameBox(crop.start.frame, picture)) {
      var now = crop.picture;
      var frame = crop.frame;
      var by = Math.min(1, slideWidth() / (now.w * crop.scale.x), slideHeight() / (now.h * crop.scale.y));
      var cx = frame.x + frame.w / 2;
      var cy = frame.y + frame.h / 2;
      picture = { x: cx - (cx - now.x) * by, y: cy - (cy - now.y) * by, w: now.w * by, h: now.h * by };
    }
    crop.picture = picture;
    crop.frame = { x: picture.x, y: picture.y, w: picture.w, h: picture.h };
    layCrop();
  }

  /**
   * Keys while cropping: Enter crops, Escape leaves the image as it was, and the arrow keys move
   * the picture. ⌘Z takes the crop back as Escape does; any other shortcut crops first and goes
   * on. Nothing else reaches the slide. True when the key was one of crop mode's.
   */
  function cropKey(event) {
    if (event.metaKey || event.ctrlKey) {
      if (/^(Meta|Control|Shift|Alt)$/.test(event.key) || /^[-+=0_]$/.test(event.key)) return false;
      if (String(event.key).toLowerCase() !== "z") {
        finishCrop(true);
        return false;
      }
      event.preventDefault();
      finishCrop(false);
      return true;
    }
    var field = cropBar.contains(event.target);
    var step = event.shiftKey ? 10 : 1;
    var pan = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[event.key];
    if (event.key === "Escape") finishCrop(false);
    // A button of the bar takes Enter itself, and its fields the arrow keys.
    else if (event.key === "Enter" && !(field && /^button$/i.test(event.target.tagName))) finishCrop(true);
    else if (pan && !field) {
      var by = turn(pan[0], pan[1], -crop.angle);
      panCrop(crop.picture, (by.x * crop.flip.x) / crop.scale.x, (by.y * crop.flip.y) / crop.scale.y);
      layCrop();
    } else return true;
    event.preventDefault();
    return true;
  }

  cropUi.addEventListener("pointerdown", function (event) {
    if (event.button !== 0 || !crop) return;
    event.preventDefault();
    event.stopPropagation();
    var dir = event.target.getAttribute("data-crop-dir");
    var d = dir ? dir.split(" ").map(Number) : null;
    crop.drag = { dir: d && { x: d[0], y: d[1] }, x: event.clientX, y: event.clientY, frame: crop.frame, picture: crop.picture, zoom: zoom() };
    mark(cropUi, "data-dragging", true);
    // The keys are the picture's again, not those of a field in the bar.
    if (cropBar.contains(document.activeElement)) document.activeElement.blur();
    if (event.target.setPointerCapture) {
      try {
        event.target.setPointerCapture(event.pointerId);
      } catch (e) {
        // Synthetic events have no active pointer to capture.
      }
    }
  });
  // The second click of the double-click that started the crop lands here too.
  [cropUi, cropBar].forEach(function (node) {
    node.addEventListener("dblclick", function (event) {
      event.stopPropagation();
    });
  });
  cropBar.addEventListener("pointerdown", function (event) {
    if (event.button === 0) event.stopPropagation();
  });
  // A click on a button leaves the focus alone, so Enter still crops rather than pressing it again.
  cropBar.addEventListener("mousedown", function (event) {
    if (event.target.closest("button")) event.preventDefault();
  });
  cropBar.querySelector("select").addEventListener("change", function (event) {
    if (crop) setCropRatio(event.target.value);
  });
  cropBar.querySelector("input").addEventListener("input", function (event) {
    if (crop) zoomCrop(Number(event.target.value) / 100);
  });
  cropBar.addEventListener("click", function (event) {
    var what = event.target.getAttribute && event.target.getAttribute("data-crop-do");
    if (what === "reset" && crop) resetCrop();
    else if (what) finishCrop(what === "done");
  });

  // The window changes size with the app's: how large it shows may have changed too.
  window.addEventListener("resize", function () {
    if (crop) tellCrop();
  });

  /** The app's messages end a crop, keeping it, but for those that only set how the editor works. */
  window.addEventListener("message", function (event) {
    var type = event.source === window.parent && event.data ? String(event.data.type) : "";
    if (crop && /^slop:edit-/.test(type) && type !== "slop:edit-crop" && !SETTINGS.test(type)) finishCrop(true);
  }, true);
