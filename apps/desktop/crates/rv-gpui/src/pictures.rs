//! The pictures attached to a message, one by one or in a gallery, each in
//! room kept for it, so that nothing moves when it loads.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::media::{ImageAttachment, display_size, gallery, image_attachments, split_gallery};
use rv_desktop::i18n::t;

use crate::markdown_view::BODY;
use crate::media::{self, Provider};
use crate::rich::Rich;
use crate::rows::RowCx;
use crate::style::{self, fs, readable};
use crate::ui::Pressable;
use crate::ui::tip;
use crate::viewer;

const GALLERY_WIDTH: i32 = 360;
const GALLERY_GAP: i32 = 4;

/// The sizes of pictures whose message does not say them, once seen: such a
/// picture loaded again keeps its room.
#[derive(Default)]
struct Sizes(HashMap<String, (i64, i64)>);

impl Global for Sizes {}

pub struct Pictures {
    gallery: Vec<ImageAttachment>,
    others: Vec<(ImageAttachment, Option<Rc<Rich>>)>,
}

impl Pictures {
    /// `captions`: a picture's description is shown under it.
    pub fn of(attachments: Option<&str>, captions: bool) -> Self {
        let (gallery, others) = split_gallery(image_attachments(attachments));
        let others = others
            .into_iter()
            .map(|image| {
                let caption = image.description.as_deref().filter(|_| captions);
                let caption = caption.map(|text| Rc::new(Rich::plain(text)));
                (image, caption)
            })
            .collect();
        Pictures { gallery, others }
    }

    /// Its texts in the order they are drawn.
    pub fn texts(&self) -> impl Iterator<Item = Rc<Rich>> + '_ {
        self.others.iter().filter_map(|(_, caption)| caption.clone())
    }

    pub fn draw(&self, provider: &Provider, cx_: &RowCx, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if !self.gallery.is_empty() {
            out.push(tiles(provider, &self.gallery, window, cx));
        }
        for (image, caption) in &self.others {
            out.push(picture(provider, image, window, cx));
            if let Some(caption) = caption {
                out.push(cx_.texts.text(caption, BODY, window, cx));
            }
        }
        out
    }
}

/// What gives a picture's room its height, from the width it really has. The
/// layout's own `aspect_ratio` keeps the height of the full width there.
struct Proportions(Size<Pixels>);

/// `most`, or its proportions in less width.
fn within(most: Size<Pixels>, width: Option<Pixels>) -> Size<Pixels> {
    let width = width.unwrap_or(most.width).min(most.width).max(px(0.));
    size(width, most.height * (width / most.width.max(px(1.))))
}

impl Element for Proportions {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let most = self.0;
        let layout = window.request_measured_layout(Style::default(), move |known, available, _, _| {
            let offered = match available.width {
                AvailableSpace::Definite(width) => Some(width),
                _ => None,
            };
            within(most, known.width.or(offered))
        });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// Room for a picture: `width` by `height`, smaller at the same proportions in
/// a narrow window. What it shows is laid over it (`absolute`).
pub fn room(id: impl Into<ElementId>, width: f32, height: f32) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(px(width))
        .max_w_full()
        .overflow_hidden()
        .rounded(px(10.))
        .child(Proportions(size(px(width), px(height))))
}

/// Fills its room, cut to it.
pub fn filling(picture: Arc<RenderImage>) -> AnyElement {
    img(picture)
        .id("picture")
        .absolute()
        .inset_0()
        .size_full()
        .rounded(px(10.))
        .object_fit(ObjectFit::Cover)
        .into_any_element()
}

/// The picture at `path` in its room, as links and quotes show theirs.
pub fn remote(
    provider: &Provider,
    path: &str,
    width: f32,
    height: f32,
    window: &Window,
    cx: &mut App,
) -> Stateful<Div> {
    let picture = media::image(provider, path, window, cx);
    room(SharedString::from(path.to_owned()), width, height).bg(rgb(0x0D0B1A)).children(picture.map(filling))
}

fn shown_size(image: &ImageAttachment, picture: Option<&Arc<RenderImage>>, cx: &mut App) -> (i32, i32) {
    let mut real = (image.width, image.height);
    if image.width.is_none() {
        let sizes = &mut cx.default_global::<Sizes>().0;
        if let Some(picture) = picture {
            let size = picture.size(0);
            sizes.insert(image.source.clone(), (size.width.0.into(), size.height.0.into()));
        }
        real = sizes.get(&image.source).map_or(real, |(width, height)| (Some(*width), Some(*height)));
    }
    display_size(real.0, real.1, 120, 360, 300)
}

/// A picture known by its address only.
pub fn alone(source: String) -> ImageAttachment {
    ImageAttachment {
        source,
        link: None,
        width: None,
        height: None,
        title: None,
        description: None,
        alt: None,
        upload: false,
    }
}

pub fn title(image: &ImageAttachment) -> String {
    image.alt.clone().or_else(|| image.title.clone()).unwrap_or_else(|| t("message.image").to_owned())
}

pub fn picture(provider: &Provider, image: &ImageAttachment, window: &mut Window, cx: &mut App) -> AnyElement {
    let picture = media::image(provider, &image.source, window, cx);
    let (width, height) = shown_size(image, picture.as_ref(), cx);
    let (opened, from) = (image.clone(), provider.clone());
    let frame = room(SharedString::from(image.source.clone()), width as f32, height as f32)
        .pressable(Role::Button)
        .aria_label(title(image))
        .bg(rgb(style::CARD))
        .cursor_pointer()
        .children(picture.map(filling))
        .when_some(image.alt.clone(), |frame, alt| frame.tooltip(tip(alt)))
        .on_click(move |_, window, cx| viewer::open(from.clone(), vec![opened.clone()], 0, window, cx));
    let Some(link) = image.link.clone() else { return frame.mt(px(4.)).into_any_element() };
    let shown = image.title.clone().unwrap_or_else(|| link.clone());
    div()
        .mt(px(4.))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .id("title")
                .max_w_full()
                .truncate()
                .text_size(fs(13.))
                .line_height(fs(18.))
                .font_weight(style::BOLD)
                .text_color(rgb(style::PINK))
                .underline()
                .child(readable(shown.clone()))
                .when(!link.starts_with("rv-file:"), |title| {
                    title
                        .pressable(Role::Link)
                        .aria_label(shown)
                        .cursor_pointer()
                        .on_click(move |_, window, cx| crate::links::open(&link, window, cx))
                }),
        )
        .child(frame)
        .into_any_element()
}

/// Several pictures side by side, each opening the viewer that goes through all of them.
fn tiles(provider: &Provider, images: &[ImageAttachment], window: &mut Window, cx: &mut App) -> AnyElement {
    let Some((tiles, height)) = gallery(images.len(), GALLERY_WIDTH, GALLERY_GAP) else {
        return div().into_any_element();
    };
    let (across, down) = (GALLERY_WIDTH as f32, height as f32);
    let tiles: Vec<AnyElement> = tiles
        .into_iter()
        .map(|tile| {
            let image = &images[tile.image];
            let picture = media::image(provider, &image.source, window, cx);
            let (from, all, at) = (provider.clone(), images.to_vec(), tile.image);
            div()
                .id(("tile", tile.image))
                .pressable(Role::Button)
                .aria_label(title(image))
                .absolute()
                .left(relative(tile.x as f32 / across))
                .top(relative(tile.y as f32 / down))
                .w(relative(tile.width as f32 / across))
                .h(relative(tile.height as f32 / down))
                .rounded(px(10.))
                .overflow_hidden()
                .bg(rgb(style::CARD))
                .cursor_pointer()
                .children(picture.map(filling))
                .when(tile.more > 0, |frame| {
                    frame.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(10.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(style::alpha(0x0D0B1A, 0.62))
                            .text_size(px(26.))
                            .font_weight(style::BLACK)
                            .text_color(white())
                            .child(readable(format!("+{}", tile.more))),
                    )
                })
                .when_some(image.alt.clone(), |frame, alt| frame.tooltip(tip(alt)))
                .on_click(move |_, window, cx| viewer::open(from.clone(), all.clone(), at, window, cx))
                .into_any_element()
        })
        .collect();
    room("gallery", across, down).rounded_none().mt(px(4.)).children(tiles).into_any_element()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_picture_keeps_its_proportions_in_less_width_and_never_grows() {
        let most = size(px(360.), px(180.));
        assert_eq!(within(most, None), most);
        assert_eq!(within(most, Some(px(800.))), most);
        assert_eq!(within(most, Some(px(240.))), size(px(240.), px(120.)));
        assert_eq!(within(most, Some(px(0.))).height, px(0.));
    }
}
