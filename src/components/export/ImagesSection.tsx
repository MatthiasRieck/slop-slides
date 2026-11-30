import { useId } from "react";

import { Item, ItemActions, ItemContent, ItemDescription, ItemSeparator, ItemTitle } from "@/components/ui/item";
import { Slider } from "@/components/ui/slider";

import type { ImageFormat } from "../../lib/api";
import {
  IMAGE_SCALES,
  type ImageScale,
  imagePixels,
  imageSizeHint,
  MAX_IMAGE_QUALITY,
  MIN_IMAGE_QUALITY,
} from "../../lib/export";
import { pixelsOf } from "../../lib/slideSize";
import { isMac, plural } from "../../lib/utils";
import { type Choice, ChoiceItem, ExportPane, type SectionProps, SelectItem } from "./parts";
import { useChosenSlides } from "./SlideSelector";

const FORMATS: Choice<ImageFormat>[] = [
  ["png", "PNG"],
  ["jpeg", "JPEG"],
];
const FORMAT_NAMES: Record<ImageFormat, string> = { png: "PNG", jpeg: "JPEG" };

/**
 * Exporting an image per slide chosen into a new folder: PNG or JPEG (and how good a JPEG), and
 * how large they are next to the slides' own size (which is more detail only on macOS, see
 * `imageSizeHint`).
 */
export function ImagesSection({ deck, options, onOptions }: SectionProps<"images">) {
  const chosen = useChosenSlides(deck);
  const id = useId();
  const canvas = pixelsOf(deck);
  const sized = (scale: ImageScale) => {
    const { width, height } = imagePixels(canvas, scale);
    return `${width} × ${height} px`;
  };
  const count = chosen.slides.length;
  return (
    <ExportPane
      kind="images"
      description="One image per slide, in a new folder named after the deck."
      problem={chosen.problem}
      summary={`${plural(count, "slide")} · ${plural(count, `${FORMAT_NAMES[options.format]} image`)} of ${sized(options.scale)}`}
      plan={() => ({
        kind: "images",
        options: { format: options.format, quality: options.quality, scale: options.scale },
      })}
    >
      <ChoiceItem
        title="Format"
        description="PNG keeps every pixel as it is; JPEG makes smaller files."
        value={options.format}
        choices={FORMATS}
        onChange={(format) => onOptions({ format })}
      />
      {options.format === "jpeg" && (
        <>
          <ItemSeparator className="my-0" />
          <Item>
            <ItemContent>
              <ItemTitle id={id} role="heading" aria-level={4}>
                JPEG quality
              </ItemTitle>
              <ItemDescription className="line-clamp-none text-xs">
                Higher looks better and makes larger files.
              </ItemDescription>
            </ItemContent>
            <ItemActions className="w-52 gap-3">
              <Slider
                aria-labelledby={id}
                min={MIN_IMAGE_QUALITY}
                max={MAX_IMAGE_QUALITY}
                value={options.quality}
                onValueChange={(next) => {
                  const quality = Array.isArray(next) ? next[0] : next;
                  if (quality !== undefined) onOptions({ quality: Math.round(quality) });
                }}
                className="min-w-0 flex-1"
              />
              <span data-testid="jpeg-quality" className="w-7 text-right text-xs tabular-nums text-muted-foreground">
                {options.quality}
              </span>
            </ItemActions>
          </Item>
        </>
      )}
      <ItemSeparator className="my-0" />
      <SelectItem
        title="Size"
        description={`The slides are ${canvas.width} × ${canvas.height} px. ${imageSizeHint(isMac)}`}
        value={options.scale}
        options={IMAGE_SCALES.map((scale) => [scale, `${scale}× (${sized(scale)})`] as const)}
        onChange={(scale) => onOptions({ scale })}
      />
    </ExportPane>
  );
}
