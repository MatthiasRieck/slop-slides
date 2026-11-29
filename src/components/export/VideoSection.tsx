import { useEffect, useState } from "react";

import { Item, ItemContent, ItemDescription, ItemFooter, ItemSeparator, ItemTitle } from "@/components/ui/item";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";

import { formatDuration } from "../../lib/narrationAudio";
import { pixelsOf } from "../../lib/slideSize";
import { layoutTimeline, spokenSeconds } from "../../lib/timeline";
import { plural } from "../../lib/utils";
import {
  FRAME_RATES,
  loadVideoOptions,
  MAX_PAUSE,
  MAX_SECONDS,
  MIN_SECONDS,
  pauseProblem,
  saveVideoOptions,
  secondsProblem,
  VIDEO_RESOLUTIONS,
  type VideoOptions,
  type VideoQuality,
  type VideoResolution,
  videoPixels,
} from "../../lib/video";
import { canSpeakWith, deckProvider, useNarration } from "../../narrationStore";
import { LabeledField, NumberField } from "../fields";
import { useDeckAudio } from "../narration/useDeckAudio";
import { type Choice, ChoiceItem, ExportPane, type SectionProps, SelectItem, SwitchItem } from "./parts";
import { SlidesBlock, useChosenSlides } from "./SlidesBlock";

/** What each height is called; the slides' own size is the first. */
const RESOLUTION_NAMES: Record<VideoResolution, string> = {
  0: "Slide size",
  720: "720p",
  1080: "1080p",
  1440: "1440p",
  2160: "4K",
};

const QUALITIES: Choice<VideoQuality>[] = [
  ["draft", "Draft — fastest"],
  ["standard", "Standard"],
  ["high", "High — slowest"],
];

/**
 * Exporting a video: how long each slide is shown, the frame rate, whether animations play or
 * each slide is a still, whether the narration is spoken (each slide then staying until its
 * narration and the pauses around it end), how large the picture is and how much the encoder
 * spends on it, and which slides. The choice is remembered as it is made, each time it is one
 * the backend takes: the timeline under the slide and the show's Play lay the deck out with the
 * same times (see `TimingSettings`, which sets them there).
 */
export function VideoSection({ deck, options: kept, onOptions, pick, onPick }: SectionProps<"video">) {
  const chosen = useChosenSlides(deck, "video", pick, kept.hidden);
  const { slides } = chosen;
  const [initial] = useState(loadVideoOptions);
  const [seconds, setSeconds] = useState(String(initial.secondsPerSlide));
  const [fps, setFps] = useState(initial.fps);
  const [animate, setAnimate] = useState(initial.animate);
  const [narration, setNarration] = useState(initial.narration);
  const [before, setBefore] = useState(String(initial.pauseBefore));
  const [after, setAfter] = useState(String(initial.pauseAfter));
  const [resolution, setResolution] = useState(initial.resolution);
  const [quality, setQuality] = useState(initial.quality);
  const audio = useDeckAudio(deck.id);
  const speech = useNarration((s) => s.speech);
  useEffect(() => {
    void useNarration.getState().loadSpeech();
  }, []);

  const narrated = slides.filter((s) => (s.narration ?? "").trim() !== "" || audio[s.id]?.recorded);
  const pending = narrated.filter((s) => audio[s.id]?.state !== "ready");
  const speaks = narration && narrated.length > 0;
  const provider = speech ? deckProvider(deck, speech) : undefined;
  const canSpeak = canSpeakWith(speech, provider);
  const problem =
    chosen.problem ??
    secondsProblem(seconds) ??
    (speaks ? (pauseProblem(before) ?? pauseProblem(after)) : null) ??
    (speaks && pending.length > 0 && speech && !canSpeak
      ? `Add your ${provider?.name ?? "narration service's"} API key in the Narration tab, or leave the narration out.`
      : null);

  const options = (): VideoOptions => ({
    secondsPerSlide: Number(seconds),
    fps,
    animate,
    narration,
    pauseBefore: Number(before),
    pauseAfter: Number(after),
    resolution,
    quality,
  });
  // Saved as it is set, not only when exporting: each time once it is one that can be used.
  const usable = secondsProblem(seconds) === null && pauseProblem(before) === null && pauseProblem(after) === null;
  // biome-ignore lint/correctness/useExhaustiveDependencies: `options` reads the fields listed.
  useEffect(() => {
    if (!usable) return;
    const next = options();
    const saved = loadVideoOptions();
    if ((Object.keys(next) as (keyof VideoOptions)[]).some((key) => next[key] !== saved[key])) saveVideoOptions(next);
  }, [usable, seconds, fps, animate, narration, before, after, resolution, quality]);

  const timed = narration ? slides.filter((s) => s.duration != null).length : 0;
  const estimated = speaks && pending.length > 0;
  const length = formatDuration(layoutTimeline(slides, spokenSeconds(slides, audio), options()).end);
  const canvas = pixelsOf(deck);
  const sized = (height: VideoResolution) => {
    const { width, height: high } = videoPixels(canvas, height);
    return `${width} × ${high} px`;
  };
  const secondsLabel = speaks ? "Seconds per slide without narration" : "Seconds per slide";

  return (
    <ExportPane
      kind="video"
      deck={deck}
      description="An MP4 that plays the slides one after another, with their animations and narration."
      problem={problem}
      summary={`${chosen.summary} · ${estimated ? "about " : ""}${length} long · ${sized(resolution)}, ${fps} fps`}
      plan={() => ({ kind: "video", options: options(), slides: chosen.exported })}
    >
      <Item>
        <ItemContent>
          <ItemTitle role="heading" aria-level={4}>
            Timing
          </ItemTitle>
          <ItemDescription className="line-clamp-none text-xs">
            How long each slide is on screen, and how many frames a second the video has.
          </ItemDescription>
        </ItemContent>
        <ItemFooter className="items-end justify-start gap-3">
          <div className="flex w-56">
            <NumberField
              label={secondsLabel}
              min={MIN_SECONDS}
              max={MAX_SECONDS}
              value={seconds}
              invalid={secondsProblem(seconds) !== null}
              onChange={setSeconds}
            />
          </div>
          <LabeledField label="Frame rate" className="w-auto flex-none">
            {(id) => (
              <NativeSelect id={id} size="sm" value={fps} onChange={(event) => setFps(Number(event.target.value))}>
                {FRAME_RATES.map((rate) => (
                  <NativeSelectOption key={rate} value={rate}>
                    {rate} fps
                  </NativeSelectOption>
                ))}
              </NativeSelect>
            )}
          </LabeledField>
        </ItemFooter>
      </Item>
      <ItemSeparator className="my-0" />
      <SwitchItem
        title="Play animations"
        description="Entrances, slide fades and morphs, as when presenting. Off, each slide is a still of its final frame."
        checked={animate}
        onChange={setAnimate}
      />
      <ItemSeparator className="my-0" />
      <SwitchItem
        title="Speak narration"
        description={
          narrated.length === 0
            ? "None of these slides has narration."
            : `${timed > 0 ? "Slides timed on the narration timeline keep to it; the others stay until their narration ends." : "Each slide stays until its narration ends."}${pending.length > 0 ? ` ${plural(pending.length, "slide is", "slides are")} spoken first.` : ""}`
        }
        checked={narration}
        onChange={setNarration}
      />
      {speaks && (
        <Item className="pt-0">
          <ItemFooter className="justify-start gap-3">
            <div className="flex w-56 gap-3">
              <NumberField
                label="Pause before (s)"
                aria-label="Pause before narration"
                min={0}
                max={MAX_PAUSE}
                value={before}
                invalid={pauseProblem(before) !== null}
                onChange={setBefore}
              />
              <NumberField
                label="Pause after (s)"
                aria-label="Pause after narration"
                min={0}
                max={MAX_PAUSE}
                value={after}
                invalid={pauseProblem(after) !== null}
                onChange={setAfter}
              />
            </div>
          </ItemFooter>
        </Item>
      )}
      <ItemSeparator className="my-0" />
      <SelectItem
        title="Resolution"
        description="The video's height; its width follows the slides' shape. Never larger than 4K."
        value={resolution}
        options={VIDEO_RESOLUTIONS.map((height) => [height, `${RESOLUTION_NAMES[height]} (${sized(height)})`] as const)}
        onChange={setResolution}
      />
      <ItemSeparator className="my-0" />
      <ChoiceItem
        title="Quality"
        description="A sharper picture takes longer to encode and makes a larger file."
        value={quality}
        choices={QUALITIES}
        onChange={setQuality}
      />
      <ItemSeparator className="my-0" />
      <SlidesBlock
        deck={deck}
        kind="video"
        pick={pick}
        onPick={onPick}
        hidden={kept.hidden}
        onHidden={(hidden) => onOptions({ hidden })}
        problem={chosen.problem}
      />
    </ExportPane>
  );
}
