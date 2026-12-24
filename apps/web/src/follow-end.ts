/** How far from the last row still counts as reading the end. */
export const END_SLACK = 100;

export function endGap(
  scroller: Pick<HTMLElement, "scrollHeight" | "scrollTop" | "clientHeight">,
): number {
  return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight;
}

/**
 * Keeps a timeline showing its end while rows grow after they are painted: an
 * image, a file preview or a link card loads later than its message.
 */
export function followEnd(scroller: HTMLElement, signal: AbortSignal): void {
  let top = scroller.scrollTop,
    end = endGap(scroller) <= END_SLACK;
  const look = () => {
    top = scroller.scrollTop;
    end = endGap(scroller) <= END_SLACK;
  };
  const sizes = new ResizeObserver(() => {
    // Moved since the last look (a jump, a repaint): that position decides.
    if (Math.abs(scroller.scrollTop - top) > 1) look();
    if (!end) return;
    scroller.scrollTop = scroller.scrollHeight;
    top = scroller.scrollTop;
  });
  const rows = new MutationObserver((changes) => {
    for (const change of changes) {
      for (const node of change.addedNodes)
        if (node instanceof Element) sizes.observe(node);
      for (const node of change.removedNodes)
        if (node instanceof Element) sizes.unobserve(node);
    }
  });
  scroller.addEventListener("scroll", look, { signal, passive: true });
  sizes.observe(scroller);
  for (const row of scroller.children) sizes.observe(row);
  rows.observe(scroller, { childList: true });
  signal.addEventListener("abort", () => {
    sizes.disconnect();
    rows.disconnect();
  });
}
