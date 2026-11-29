import { useId } from "react";

import { Item, ItemActions, ItemContent, ItemDescription, ItemSeparator, ItemTitle } from "@/components/ui/item";
import { Slider } from "@/components/ui/slider";

import type { ImageFormat } from "../../lib/api";
import { IMAGE_SCALES, type ImageScale, imagePixels, MAX_IMAGE_QUALITY, MIN_IMAGE_QUALITY } from "../../lib/export";
import { pixelsOf } from "../../lib/slideSize";
import { plural } from "../../lib/utils";
import { type Choice, ChoiceItem, ExportPane, type SectionProps, SelectItem } from "./parts";
import { SlidesBlock, useChosenSlides } from "./SlidesBlock";

const FORMATS: Choice<ImageFormat>[] = [
  ["png", "PNG"],
  ["jpeg", "JPEG"],
];
const FORMAT_NAMES: Record<ImageFormat, string> = { png: "PNG", jpeg: "JPEG" };

/**
 * Exporting an image per slide into a new folder: PNG or JPEG (and how good a JPEG), how large
 * they are next to the slides' own size, and which slides.
 */
export function ImagesSection({ deck, options, onOptions, pick, onPick }: SectionProps<"images">) {
  const chosen = useChosenSlides(deck, "images", pick, options.hidden);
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
      deck={deck}
      description="One image per slide, in a new folder named after the deck."
      problem={chosen.problem}
      summary={`${chosen.summary} · ${plural(count, `${FORMAT_NAMES[options.format]} image`)} of ${sized(options.scale)}`}
      plan={() => ({
        kind: "images",
        options: { slides: chosen.exported, format: options.format, quality: options.quality, scale: options.scale },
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
        description={`The slides are ${canvas.width} × ${canvas.height} px; larger images stay sharp on dense screens and in print.`}
        value={options.scale}
        options={IMAGE_SCALES.map((scale) => [scale, `${scale}× (${sized(scale)})`] as const)}
        onChange={(scale) => onOptions({ scale })}
      />
      <ItemSeparator className="my-0" />
      <SlidesBlock
        deck={deck}
        kind="images"
        pick={pick}
        onPick={onPick}
        hidden={options.hidden}
        onHidden={(hidden) => onOptions({ hidden })}
        problem={chosen.problem}
      />
    </ExportPane>
  );
}
