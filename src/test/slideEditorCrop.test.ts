// @vitest-environment node
/** Cropping an image in the slide editor (src-tauri/assets/editor/67-crop.js). */
import { describe, expect, it } from "vitest";
import OVERFLOW from "../../src-tauri/assets/overflow.js?raw";
import { openDeck } from "./deckDom";
import { editorPage } from "./slideEditorPage";

const PHOTO = `<img id="photo" class="hero" src="assets/a.png" alt="A cat" data-hero="cat" style="position: absolute; left: 100px; top: 50px; width: 400px; height: 200px">`;
const deck = (body: string, css = "") =>
  `<!DOCTYPE html><html><head><style>${css}</style></head><body><main class="deck"><section class="slide" id="intro">${body}<p id="note">Note</p></section></main></body></html>`;

type Page = ReturnType<typeof editorPage>;

/** A slide with a photo of `natural` pixels (the size it shows at, without). */
function page(body = PHOTO, { css = "", natural = [400, 200] as [number, number] } = {}) {
  const e = editorPage({ markup: deck(body, css) });
  for (const img of e.doc.querySelectorAll("#intro img")) {
    Object.defineProperty(img, "naturalWidth", { value: natural[0], configurable: true });
    Object.defineProperty(img, "naturalHeight", { value: natural[1], configurable: true });
  }
  return e;
}
const ui = (e: Page) => e.$("[data-slop-crop]");
const bar = (e: Page) => e.$("[data-slop-crop-bar]");
const cropping = (e: Page) => !ui(e).hidden;
const handle = (e: Page, dir: string) => e.$(`[data-crop-dir="${dir}"]`);
const press = (e: Page, what: string) => e.$(`[data-crop-do=${what}]`).click();
const photo = (e: Page) => e.$("#photo");
const picture = (e: Page) => e.$("#photo > img") as HTMLImageElement;
const placed = (img: HTMLElement) => [img.style.left, img.style.top, img.style.width, img.style.height];
const told = (e: Page) => e.messages<{ on: boolean }>("slop:edit-crop").map((m) => m.on);
const selection = (e: Page) =>
  e.messages<{ selection: Record<string, unknown> }>("slop:edit-selection").at(-1)!.selection;
/** The frame as the overlay shows it, in slide pixels: the image's middle is at 0, 0. */
const frame = (e: Page) => {
  const { left, top, width, height } = e.$("[data-crop-frame]").style;
  return [left, top, width, height].map((v) => Math.round(Number.parseFloat(v)));
};
const start = (e: Page) => {
  e.fromParent({ type: "slop:edit-select", path: [0] });
  e.fromParent({ type: "slop:edit-crop", on: true });
};
const pick = (e: Page, ratio: string) => {
  const list = bar(e).querySelector("select")!;
  list.value = ratio;
  list.dispatchEvent(new e.window.Event("change", { bubbles: true }));
};
const zoom = (e: Page, percent: number) => {
  const slider = bar(e).querySelector("input")!;
  slider.value = String(percent);
  slider.dispatchEvent(new e.window.Event("input", { bubbles: true }));
};

describe("cropping an image", () => {
  it("starts on a double-click, on Enter and when the app asks, and only for images", () => {
    const e = page();
    e.click(photo(e));
    expect(cropping(e)).toBe(false);
    e.click(photo(e));
    expect(cropping(e)).toBe(true);
    expect(told(e)).toEqual([true]);
    // The handles for resizing are away meanwhile.
    expect(e.$("[data-slop-ui]").style.display).toBe("none");
    e.key("Escape");
    expect(cropping(e)).toBe(false);
    expect(e.$("[data-slop-ui]").style.display).toBe("");
    e.key("Enter");
    expect(cropping(e)).toBe(true);
    e.key("Escape");
    e.down(e.$("#note"));
    e.up(e.$("#note"));
    e.fromParent({ type: "slop:edit-crop", on: true });
    expect(cropping(e)).toBe(false);
    expect(e.commits()).toEqual([]);
  });

  it("leaves a locked image alone", () => {
    const e = page(PHOTO.replace("<img", "<img data-lock"));
    start(e);
    expect(cropping(e)).toBe(false);
  });

  it("puts a frame around the part that is kept, with everything the image had", () => {
    const e = page();
    start(e);
    e.drag(handle(e, "-1 -1"), 100, 50);
    expect(e.commits()).toEqual([]);
    expect(photo(e).tagName).toBe("IMG");
    press(e, "done");
    const el = photo(e);
    expect(el.tagName).toBe("DIV");
    expect(el.className).toBe("hero");
    expect(el.dataset.hero).toBe("cat");
    expect(el.hasAttribute("data-crop")).toBe(true);
    expect(el.style).toMatchObject({ width: "300px", height: "150px", overflow: "hidden", left: "100px", top: "50px" });
    // What is kept stays where it was on the slide.
    expect(el.style.translate).toBe("100px 50px");
    expect([...picture(e).attributes].map((a) => a.name).sort()).toEqual(["alt", "src", "style"]);
    expect(placed(picture(e))).toEqual(["-33.333%", "-33.333%", "133.333%", "133.333%"]);
    expect(e.selected()).toEqual([el]);
    expect(e.commits()).toHaveLength(1);
    expect(e.commits()[0]!.select).toEqual([0]);
    expect(e.commits()[0]!.markup).not.toMatch(/data-slop/);
    expect(told(e)).toEqual([true, false]);
  });

  it("is picked, described and moved whole once cropped", () => {
    const e = page();
    start(e);
    e.drag(handle(e, "1 0"), -100, 0);
    e.key("Enter");
    e.click(e.$("#note"));
    e.down(picture(e));
    expect(e.selected()).toEqual([photo(e)]);
    e.move(picture(e), 140, 100);
    e.up(picture(e));
    expect(photo(e).style.translate).toBe("40px 0px");
    expect(selection(e)).toMatchObject({ kind: "media", image: true, text: false, alt: "A cat", flippable: true });
    expect(selection(e)).toMatchObject({ fit: null, fitPosition: null });
  });

  it("never pulls the frame past the picture, or smaller than can be picked", () => {
    const e = page();
    start(e);
    expect(frame(e)).toEqual([-200, -100, 400, 200]);
    e.drag(handle(e, "1 1"), 500, 500);
    expect(frame(e)).toEqual([-200, -100, 400, 200]);
    e.drag(handle(e, "1 1"), -900, -900);
    expect(frame(e)).toEqual([-200, -100, 16, 16]);
  });

  it("keeps the proportions with Shift and with the ones picked", () => {
    const e = page();
    start(e);
    e.drag(handle(e, "1 1"), -100, 0, { shiftKey: true });
    // The corner that went less far decides.
    expect(frame(e)).toEqual([-200, -100, 400, 200]);
    e.drag(handle(e, "1 0"), -100, 0, { shiftKey: true });
    expect(frame(e)).toEqual([-200, -75, 300, 150]);
    press(e, "reset");
    pick(e, "1");
    expect(frame(e)).toEqual([-100, -100, 200, 200]);
    e.drag(handle(e, "-1 0"), 60, 0);
    expect(frame(e)).toEqual([-40, -70, 140, 140]);
    pick(e, "original");
    const [, , w, h] = frame(e);
    expect(w! / h!).toBeCloseTo(2, 1);
  });

  it("moves the picture under its frame, which it always fills", () => {
    const e = page();
    start(e);
    e.drag(handle(e, "1 0"), -200, 0);
    e.drag(e.$("[data-crop-kept]"), -50, 30);
    e.key("ArrowLeft", { shiftKey: true });
    e.key("ArrowLeft");
    press(e, "done");
    expect(placed(picture(e))).toEqual(["-30.5%", "0%", "200%", "100%"]);
    start(e);
    e.drag(e.$("[data-crop-rest]"), -900, 0);
    e.key("Enter");
    expect(placed(picture(e))).toEqual(["-100%", "0%", "200%", "100%"]);
  });

  it("zooms the picture around the middle of its frame", () => {
    const e = page();
    start(e);
    zoom(e, 200);
    e.key("Enter");
    expect(photo(e).style).toMatchObject({ width: "400px", height: "200px" });
    expect(placed(picture(e))).toEqual(["-50%", "-50%", "200%", "200%"]);
  });

  it("keeps its bar with the frame, not with the picture growing as it is zoomed", () => {
    const e = page();
    start(e);
    const at = (): [string, string] => [bar(e).style.left, bar(e).style.top];
    const before = at();
    zoom(e, 300);
    expect(at()).toEqual(before);
    // It does follow the frame.
    e.drag(handle(e, "0 1"), 0, -100);
    expect(Number.parseFloat(at()[1])).toBe(Number.parseFloat(before[1]) - 100);
  });

  it("is cropped anew from the whole picture, and a plain image again when all of it shows", () => {
    const e = page();
    start(e);
    e.drag(handle(e, "-1 0"), 100, 0);
    e.key("Enter");
    expect(photo(e).tagName).toBe("DIV");
    e.fromParent({ type: "slop:edit-edit-text" });
    expect(cropping(e)).toBe(true);
    expect(frame(e)).toEqual([-150, -100, 300, 200]);
    press(e, "reset");
    press(e, "done");
    const el = photo(e);
    expect(el.tagName).toBe("IMG");
    expect(el.hasAttribute("data-crop")).toBe(false);
    expect(el.getAttribute("src")).toBe("assets/a.png");
    expect(el.className).toBe("hero");
    expect(el.style).toMatchObject({ width: "400px", height: "200px", overflow: "" });
    expect(el.style.translate).toBe("");
    expect(e.selected()).toEqual([el]);
    expect(e.$("#intro").children).toHaveLength(2);
  });

  it("starts from what the image's fit and position show", () => {
    const e = page(PHOTO.replace("height: 200px", "height: 200px; object-fit: cover; object-position: 50% 0%"), {
      natural: [100, 100],
    });
    start(e);
    const rest = e.$("[data-crop-rest]").style;
    expect([rest.left, rest.top, rest.width, rest.height]).toEqual(["-200px", "-100px", "400px", "400px"]);
    e.key("ArrowUp", { shiftKey: true });
    e.key("Enter");
    expect(placed(picture(e))).toEqual(["0%", "-5%", "100%", "200%"]);
    expect(photo(e).style.getPropertyValue("object-fit")).toBe("");
  });

  it("starts from where the picture ends when it does not fill its box", () => {
    const e = page(PHOTO.replace("height: 200px", "height: 200px; object-fit: contain"), { natural: [100, 100] });
    start(e);
    expect(frame(e)).toEqual([-100, -100, 200, 200]);
    // Looking is no change.
    e.key("Enter");
    expect(e.commits()).toEqual([]);
    expect(photo(e).getAttribute("style")).toContain("contain");
  });

  it("follows the pointer on a turned and mirrored image", () => {
    const e = page(PHOTO.replace("height: 200px", "height: 200px; rotate: 90deg; transform: scaleX(-1)"));
    start(e);
    // Its left side shows on the right, and turned by 90 degrees, at the bottom.
    e.drag(handle(e, "-1 0"), 0, -100);
    expect(frame(e)).toEqual([-100, -100, 300, 200]);
    e.key("Enter");
    expect(photo(e).style).toMatchObject({ width: "300px", rotate: "90deg", transform: "scaleX(-1)" });
    expect(placed(picture(e))[0]).toBe("-33.333%");
  });

  it("leaves a slot behind when the image was in the layout", () => {
    const e = page('<img id="photo" src="assets/a.png" alt="" style="width: 400px; height: 200px">');
    start(e);
    e.drag(handle(e, "0 1"), 0, -50);
    e.key("Enter");
    expect(photo(e).style.position).toBe("absolute");
    const slot = photo(e).nextElementSibling!;
    expect(slot.hasAttribute("data-resize-placeholder")).toBe(true);
    expect(slot.hasAttribute("id")).toBe(false);
    expect(slot.hasAttribute("data-slop-cropping")).toBe(false);
  });

  it("draws the deck's styles for images once, on the frame", () => {
    const e = page(PHOTO, { css: "#intro img { opacity: 0.5; border-top-left-radius: 20px; }" });
    start(e);
    e.drag(handle(e, "0 1"), 0, -50);
    e.key("Enter");
    expect(photo(e).style.opacity).toBe("0.5");
    expect(picture(e).style.opacity).toBe("1");
    expect(photo(e).style.getPropertyValue("border-top-left-radius")).toBe("20px");
  });

  it("keeps the crop when something else is pressed or asked for, and not on Escape, Cancel or undo", () => {
    for (const keep of [
      (e: Page) => e.down(e.$("#note")),
      (e: Page) => e.fromParent({ type: "slop:edit-finish" }),
      (e: Page) => e.fromParent({ type: "slop:edit-crop", on: false }),
      (e: Page) => e.key("c", { metaKey: true }),
    ]) {
      const e = page();
      start(e);
      e.drag(handle(e, "0 1"), 0, -50);
      keep(e);
      expect(cropping(e)).toBe(false);
      expect(photo(e).tagName).toBe("DIV");
      expect(e.commits()).toHaveLength(1);
    }
    for (const drop of [
      (e: Page) => e.key("Escape"),
      (e: Page) => press(e, "cancel"),
      (e: Page) => e.key("z", { metaKey: true }),
    ]) {
      const e = page();
      start(e);
      e.drag(handle(e, "0 1"), 0, -50);
      drop(e);
      expect(cropping(e)).toBe(false);
      expect(photo(e).outerHTML).not.toMatch(/data-crop|data-slop-cropping/);
      expect(e.commits()).toEqual([]);
      // Neither goes on to the app, which would undo the change before.
      expect(e.keys()).toEqual([]);
    }
  });

  it("goes on while the app only sets how the editor works", () => {
    const e = page();
    start(e);
    e.fromParent({ type: "slop:edit-snap", on: false });
    e.fromParent({ type: "slop:edit-crop-scale", scale: 0.5 });
    expect(cropping(e)).toBe(true);
    expect(bar(e).style.getPropertyValue("--crop-scale")).toBe("2");
    // Delete does not take the image off the slide meanwhile.
    e.key("Delete");
    expect(cropping(e)).toBe(true);
    expect(photo(e)).toBeTruthy();
  });

  it("keeps the crop as the frame is resized, and fills the frame when a fit or another file is picked", () => {
    const e = page();
    start(e);
    e.drag(handle(e, "-1 0"), 100, 0);
    e.key("Enter");
    const crop = placed(picture(e));
    e.fromParent({ type: "slop:edit-geometry", w: 600, h: 400 });
    expect(photo(e).style).toMatchObject({ width: "600px", height: "400px" });
    expect(placed(picture(e))).toEqual(crop);
    e.fromParent({ type: "slop:edit-style", style: { fit: "contain", alt: "A dog", radius: 8 } });
    expect(placed(picture(e))).toEqual(["0%", "0%", "100%", "100%"]);
    expect(picture(e).style.getPropertyValue("object-fit")).toBe("contain");
    expect(picture(e).alt).toBe("A dog");
    expect(photo(e).hasAttribute("alt")).toBe(false);
    expect(photo(e).style.getPropertyValue("border-radius")).toBe("8px");
    expect(selection(e)).toMatchObject({ fit: "contain", alt: "A dog" });
    start(e);
    zoom(e, 200);
    e.key("Enter");
    e.fromParent({ type: "slop:edit-replace-image", src: "assets/b.png" });
    expect(picture(e).getAttribute("src")).toBe("assets/b.png");
    expect(placed(picture(e))).toEqual(["0%", "0%", "100%", "100%"]);
    expect(picture(e).style.getPropertyValue("object-fit")).toBe("cover");
  });

  it("lists a cropped image as the image it is", async () => {
    const e = page();
    start(e);
    e.drag(handle(e, "-1 0"), 100, 0);
    e.key("Enter");
    await e.frame();
    const layers = e.messages<{ layers: { name: string }[] }>("slop:edit-layers").at(-1)!.layers;
    expect(layers.map((layer) => layer.name)).toEqual(["Image: A cat", "Paragraph: Note"]);
  });
});

describe("what overflows", () => {
  const find = (attrs: string) => {
    const window = openDeck(deck(`<div id="frame" ${attrs} style="overflow: hidden"><img src="assets/a.png"></div>`), {
      scripts: [OVERFLOW],
      setup(window) {
        const box = (x: number, y: number, w: number, h: number) =>
          ({ left: x, top: y, right: x + w, bottom: y + h, width: w, height: h }) as DOMRect;
        window.Element.prototype.getBoundingClientRect = function (this: Element) {
          if (this.matches("section")) return box(0, 0, 1920, 1080);
          return this.matches("img") ? box(-500, 0, 2000, 400) : box(100, 100, 400, 200);
        };
        const size = (name: string, of: (el: Element) => number) =>
          Object.defineProperty(window.HTMLElement.prototype, name, {
            configurable: true,
            get(this: Element) {
              return of(this);
            },
          });
        size("offsetWidth", () => 1920);
        for (const side of ["scrollWidth", "clientWidth"]) {
          Object.defineProperty(window.Element.prototype, side, {
            configurable: true,
            get: () => (side === "scrollWidth" ? 2000 : 400),
          });
        }
      },
    });
    const api = (window as unknown as { __slopOverflow: { find: (el: Element) => { el: Element }[] } }).__slopOverflow;
    return api.find(window.document.querySelector("section")!).length;
  };

  it("leaves out what a crop cuts off", () => {
    expect(find("")).toBeGreaterThan(0);
    expect(find("data-crop")).toBe(0);
  });
});
