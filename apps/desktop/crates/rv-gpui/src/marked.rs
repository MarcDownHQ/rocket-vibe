//! The room's pinned messages and the ones I starred, a tab each; a click on
//! one goes to it in the room.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::WindowExt;
use gpui_kit::*;
use rv_core::provider::Chat;
use rv_core::store::MessageRow;
use rv_desktop::i18n::t;

use crate::panels::{self, Hit};
use crate::ui::{self, Tasks};

enum Page {
    Loading,
    Rows(Vec<(String, Hit)>),
    Failed,
}

struct Marked {
    chat: Chat,
    /// Pinned, then starred where the server has stars.
    pages: Vec<Page>,
    tab: usize,
    scroll: [ScrollHandle; 2],
    go: panels::Go,
}

pub fn open(
    chat: Chat,
    rid: &str,
    go: impl Fn(&str, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let stars = chat.legacy().is_none_or(|session| session.provider_actions(rid).stars);
    let view = cx.new(|cx| {
        let pages = [false, true][..1 + usize::from(stars)]
            .iter()
            .map(|starred| {
                let (asked, rid, starred) = (chat.clone(), rid.to_owned(), *starred);
                cx.work(async move { asked.marked(&rid, starred).await }, move |this: &mut Marked, rows, cx| {
                    this.pages[usize::from(starred)] = match rows {
                        Ok(rows) => Page::Rows(rows.iter().map(|row| (row.id.clone(), this.hit(row))).collect()),
                        Err(_) => Page::Failed,
                    };
                    cx.notify();
                });
                Page::Loading
            })
            .collect();
        Marked { chat, pages, tab: 0, scroll: Default::default(), go: Rc::new(go) }
    });
    ui::dialog(t("marked.title"), 440., view, window, cx);
}

impl Marked {
    fn hit(&self, row: &MessageRow) -> Hit {
        let me = &self.chat.info().username;
        let mut bodies = panels::words(row, row.md.as_deref(), me, Some(&self.chat));
        if bodies.is_empty() {
            let attachment = rv_core::markdown::escape(t("marked.attachment"));
            bodies = crate::rich::bodies(&[rv_core::markdown::Block::Paragraph(attachment)], &|_| false);
        }
        Hit {
            id: format!("marked-{}", row.id).into(),
            place: None,
            head: row.author.clone().unwrap_or_default().into(),
            aside: None,
            date: panels::date(row.ts),
            bodies,
            unread: false,
        }
    }
}

impl Render for Marked {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut names = vec![("pinned", Some(IconName::Pin), t("marked.pinned").into())];
        if self.pages.len() > 1 {
            names.push(("starred", Some(IconName::Star), t("marked.starred").into()));
        }
        let this = cx.weak_entity();
        let tabs = panels::tabs(names, self.tab, move |tab, _, cx| {
            let _ = this.update(cx, |this, cx| {
                this.tab = tab;
                cx.notify();
            });
        });
        let content = match &self.pages[self.tab] {
            Page::Loading => panels::loading().into_any_element(),
            Page::Failed => panels::blank(IconName::TriangleAlert, t("info.failed")).into_any_element(),
            Page::Rows(rows) if rows.is_empty() && self.tab == 0 => {
                panels::blank(IconName::Pin, t("marked.no_pinned")).into_any_element()
            }
            Page::Rows(rows) if rows.is_empty() => {
                panels::blank(IconName::Star, t("marked.no_starred")).into_any_element()
            }
            Page::Rows(rows) => {
                let rows: Vec<_> = rows
                    .iter()
                    .map(|(id, hit)| {
                        let (id, go) = (id.clone(), self.go.clone());
                        let open = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            window.close_dialog(cx);
                            go(&id, window, cx);
                        };
                        hit.draw(Some(&self.chat), open, window, cx)
                    })
                    .collect();
                panels::scroll("marked-rows", &self.scroll[self.tab], panels::boxed().p(px(4.)).children(rows))
                    .into_any_element()
            }
        };
        panels::column(490.).child(tabs).child(content)
    }
}
