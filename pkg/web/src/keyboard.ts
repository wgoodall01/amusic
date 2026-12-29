import { useEffect, useState } from "react";

/** What a phone's keyboard leaves of the page while it's open, in pixels from the top of the page. iOS
 * doesn't make the page smaller: it puts the keyboard over it, and moves the page up behind it. */
export function useAboveKeyboard() {
  const [area, setArea] = useState<{ top: number; height: number }>();
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!viewport) return;
    const look = () => {
      const { offsetTop: top, height, scale } = viewport;
      const covered = document.documentElement.clientHeight - height;
      const open = covered > 120 && scale < 1.01; // Not just a toolbar, or a page that's zoomed in
      setArea((old) => {
        if (!open) return undefined;
        return old?.top === top && old.height === height ? old : { top, height };
      });
    };
    look();
    viewport.addEventListener("resize", look);
    viewport.addEventListener("scroll", look);
    return () => {
      viewport.removeEventListener("resize", look);
      viewport.removeEventListener("scroll", look);
    };
  }, []);
  return area;
}
