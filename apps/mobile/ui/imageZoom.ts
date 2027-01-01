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

export type ScreenZoom = { scale: number; x: number; y: number };

export function zoomScreen(width: number, height: number, aspect: number, start: ScreenZoom,
  factor: number, anchorX = 0, anchorY = 0, moveX = 0, moveY = 0): ScreenZoom {
  'worklet';
  const scale = Math.max(1, Math.min(12, start.scale * factor));
  const ratio = scale / start.scale;
  return { scale, ...imageOffset(width, height, aspect, scale,
    anchorX + moveX + (start.x - anchorX) * ratio,
    anchorY + moveY + (start.y - anchorY) * ratio) };
}
