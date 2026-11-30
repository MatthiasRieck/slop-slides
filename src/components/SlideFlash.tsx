import { cn } from "../lib/utils";

/** The highlight over a slide shown to the user for a moment (see `showSlide`); `className` places its edges. */
export function SlideFlash({ className }: { className: string }) {
  return (
    <span
      aria-hidden
      data-testid="slide-flash"
      className={cn(
        "pointer-events-none absolute z-10 animate-pulse ring-4 ring-primary motion-reduce:animate-none",
        className,
      )}
    />
  );
}
