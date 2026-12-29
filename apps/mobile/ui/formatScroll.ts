export const ARROW_WIDTH = 40;

export function formatScroll(width: number, content: number, offset: number) {
  const viewport = width - 2 * ARROW_WIDTH;
  if (viewport < 52 || content <= width + 1) return null;
  const end = content - viewport;
  const page = Math.max(viewport / 2, viewport - 52);
  const x = Math.max(0, Math.min(end, offset));
  return {
    previous: x <= 1 ? null : Math.max(0, x - page),
    next: x >= end - 1 ? null : Math.min(end, x + page),
  };
}
