import { cn } from "cn";
import { useEffect, useImperativeHandle, useRef, type ComponentProps } from "react";

/** Scrolls along an axis, and fades out before each edge that has more past it, on any background. */
export function ScrollFade(props: ComponentProps<"div"> & { axis: "x" | "y" }) {
  const { axis, ref, className, children, ...rest } = props;
  const outer = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  useImperativeHandle(ref, () => outer.current!);
  useEffect(() => {
    const [box, contents] = [outer.current, inner.current];
    if (!box || !contents) return;
    const update = () => {
      const { scrollTop, scrollLeft, scrollHeight, scrollWidth, clientHeight, clientWidth } = box;
      // At the end, a browser may still be a fraction of a pixel away from it
      const edges = {
        top: scrollTop >= 1,
        bottom: scrollHeight - clientHeight - scrollTop > 1,
        left: scrollLeft >= 1,
        right: scrollWidth - clientWidth - scrollLeft > 1,
      };
      box.dataset.fade = Object.entries(edges)
        .filter(([, more]) => more)
        .map(([edge]) => edge)
        .join(" ");
    };
    const resize = new ResizeObserver(update);
    resize.observe(box);
    resize.observe(contents);
    box.addEventListener("scroll", update, { passive: true });
    return () => {
      resize.disconnect();
      box.removeEventListener("scroll", update);
    };
  }, []);
  return (
    <div
      ref={outer}
      className={cn(
        "relative scroll-fade",
        axis === "x" ? "overflow-x-auto overflow-y-hidden" : "overflow-x-hidden overflow-y-auto",
        className
      )}
      {...rest}
    >
      <div ref={inner} className={axis === "x" ? "w-max min-w-full" : undefined}>
        {children}
      </div>
    </div>
  );
}
