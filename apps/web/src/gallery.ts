export const GALLERY_SHOWN = 4;
export const GALLERY_WIDTH = 360;
export const GALLERY_GAP = 4;

export interface GalleryTile {
  image: number;
  column: number;
  row: number;
  rowSpan: number;
  more: number;
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface GalleryLayout {
  tiles: GalleryTile[];
  height: number;
}

export function gallery(
  count: number,
  width = GALLERY_WIDTH,
  gap = GALLERY_GAP,
): GalleryLayout | undefined {
  if (count < 2) return undefined;
  const cell = Math.floor((width - gap) / 2);
  const row = count === 2 ? cell : Math.round(cell * 0.75);
  const places: [number, number, number][] =
    count === 2
      ? [
          [0, 0, 1],
          [1, 0, 1],
        ]
      : count === 3
        ? [
            [0, 0, 2],
            [1, 0, 1],
            [1, 1, 1],
          ]
        : [
            [0, 0, 1],
            [1, 0, 1],
            [0, 1, 1],
            [1, 1, 1],
          ];
  const more = Math.max(0, count - GALLERY_SHOWN);
  const tiles = places.map(([column, at, rowSpan], image) => ({
    image,
    column,
    row: at,
    rowSpan,
    more: image === GALLERY_SHOWN - 1 ? more : 0,
    x: column * (cell + gap),
    y: at * (row + gap),
    width: cell,
    height: row * rowSpan + gap * (rowSpan - 1),
  }));
  const rows = count === 2 ? 1 : 2;
  return { tiles, height: row * rows + gap * (rows - 1) };
}

export function splitGallery<T>(
  items: readonly T[],
  joins: (item: T) => boolean,
): { gallery: T[]; others: T[] } {
  const members = items.filter(joins);
  return members.length < 2
    ? { gallery: [], others: [...items] }
    : { gallery: members, others: items.filter((item) => !joins(item)) };
}
