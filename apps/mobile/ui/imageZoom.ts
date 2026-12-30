export function imageOffset(width: number, height: number, aspect: number, scale: number, x: number, y: number) {
  'worklet';
  const fittedWidth = aspect > 0 ? Math.min(width, height * aspect) : width;
  const fittedHeight = aspect > 0 ? Math.min(height, width / aspect) : height;
  const limitX = Math.max(0, (fittedWidth * scale - width) / 2);
  const limitY = Math.max(0, (fittedHeight * scale - height) / 2);
  return {
    x: limitX > 0 ? Math.max(-limitX, Math.min(limitX, x)) : 0,
    y: limitY > 0 ? Math.max(-limitY, Math.min(limitY, y)) : 0,
  };
}
