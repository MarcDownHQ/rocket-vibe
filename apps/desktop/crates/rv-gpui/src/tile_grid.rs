//! The people of a call: tiles that share all the room the grid has, as large
//! as they can be at 16:9, the last row centred. Never scrolls; a tile never
//! gets less than an avatar needs (the grid then clips).

use gpui_kit::*;
use rv_desktop::voice::{TILE_GAP, arrange};

const LEAST: f32 = 112.;

/// Draws one tile in the size it is given.
pub type Tile = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

pub struct TileGrid(Vec<Tile>);

pub fn tile_grid(tiles: Vec<Tile>) -> TileGrid {
    TileGrid(tiles)
}

impl Element for TileGrid {
    type RequestLayoutState = ();
    type PrepaintState = Vec<AnyElement>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let places = places(self.0.len(), f32::from(bounds.size.width) as i32, f32::from(bounds.size.height) as i32);
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            std::mem::take(&mut self.0)
                .into_iter()
                .zip(places)
                .map(|(tile, (left, top, width, height))| {
                    let room = size(px((width as f32).max(LEAST)), px((height as f32).max(LEAST)));
                    let mut tile = div().w(room.width).h(room.height).child(tile(window, cx)).into_any_element();
                    let at = bounds.origin + point(px(left as f32), px(top as f32));
                    tile.prepaint_as_root(at, room.map(AvailableSpace::Definite), window, cx);
                    tile
                })
                .collect()
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        tiles: &mut Vec<AnyElement>,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for tile in tiles {
                tile.paint(window, cx);
            }
        });
    }
}

/// Each tile's left, top, width and height.
fn places(count: usize, width: i32, height: i32) -> Vec<(i32, i32, i32, i32)> {
    let (columns, w, h) = arrange(count, width, height);
    let rows = count.div_ceil(columns);
    let top = ((height - (rows as i32 * (h + TILE_GAP) - TILE_GAP)) / 2).max(0);
    (0..count)
        .map(|index| {
            let (row, column) = (index / columns, index % columns);
            let in_row = if row + 1 == rows { count - row * columns } else { columns } as i32;
            let left = (width - (in_row * (w + TILE_GAP) - TILE_GAP)) / 2;
            (left + column as i32 * (w + TILE_GAP), top + row as i32 * (h + TILE_GAP), w, h)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::places;

    #[test]
    fn the_last_row_is_centred() {
        let tiles = places(3, 1600, 900);
        let (first, last) = (tiles[0], tiles[2]);
        assert_eq!(first.1, tiles[1].1);
        assert!(last.1 > first.1);
        assert!(((last.0 + last.2 / 2) - 800).abs() <= 1);
        assert!(places(0, 100, 100).is_empty());
    }
}
