import { Slider as SliderPrimitive } from "@base-ui/react/slider";
import { cn } from "cn";
import { useEffect, useState, type ReactNode } from "react";

function Slider({
  className,
  defaultValue,
  value,
  min = 0,
  max = 100,
  "aria-label": label,
  inside,
  ...props
}: SliderPrimitive.Root.Props & {
  /** What to show in the bar. Then it's thick, and has no handle, but can still be dragged. */
  inside?: ReactNode;
}) {
  // It glides to a new value, unless it's dragged there, or has only just appeared
  const [glides, setGlides] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setGlides(true), 100);
    return () => clearTimeout(timer);
  }, []);
  const _values = [value ?? defaultValue ?? min].flat();

  return (
    <SliderPrimitive.Root
      className={cn("data-horizontal:w-full data-vertical:h-full", className)}
      data-slot="slider"
      defaultValue={defaultValue}
      value={value}
      min={min}
      max={max}
      thumbAlignment={inside ? "center" : "edge"}
      {...props}
    >
      <SliderPrimitive.Control className="group/slider relative flex min-h-9 w-full touch-none items-center select-none data-disabled:opacity-50 data-vertical:h-full data-vertical:min-h-40 data-vertical:w-auto data-vertical:flex-col">
        <SliderPrimitive.Track
          data-slot="slider-track"
          className={cn(
            "relative grow overflow-hidden rounded-2xl bg-input/90 select-none data-horizontal:h-1.5 data-horizontal:w-full data-vertical:h-full data-vertical:w-1",
            inside &&
              "@container rounded-full ring-ring/30 group-has-focus-visible/slider:ring-4 data-horizontal:h-4"
          )}
        >
          {inside && <div className="absolute inset-0">{inside}</div>}
          <SliderPrimitive.Indicator
            data-slot="slider-range"
            className={cn(
              "bg-primary select-none data-horizontal:h-full data-vertical:w-full",
              inside && "overflow-hidden",
              glides && "transition-[width] duration-150 data-dragging:transition-none"
            )}
          >
            {/* The same again in another color, of which the filled part shows only what it covers */}
            {inside && (
              <div
                aria-hidden
                className="absolute inset-y-0 left-0 w-[100cqw] text-primary-foreground"
              >
                {inside}
              </div>
            )}
          </SliderPrimitive.Indicator>
        </SliderPrimitive.Track>
        {Array.from({ length: _values.length }, (_, index) => (
          <SliderPrimitive.Thumb
            data-slot="slider-thumb"
            key={index}
            aria-label={label}
            className={cn(
              "block size-5 shrink-0 rounded-2xl bg-white shadow-md ring-1 ring-black/10 transition-[color,box-shadow] duration-150 select-none not-dark:bg-clip-padding hover:ring-4 hover:ring-ring/30 focus-visible:ring-4 focus-visible:ring-ring/30 focus-visible:outline-hidden disabled:pointer-events-none disabled:opacity-50",
              glides && "not-data-dragging:transition-[color,box-shadow,inset-inline-start]",
              inside && "w-px opacity-0"
            )}
          />
        ))}
      </SliderPrimitive.Control>
    </SliderPrimitive.Root>
  );
}

export { Slider };
