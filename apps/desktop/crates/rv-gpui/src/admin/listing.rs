//! A list the server gives page by page, and searched as one types.

use std::future::Future;
use std::pin::Pin;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable};
use gpui_kit::*;
use rv_core::admin::{Admin, AdminError, Page};
use rv_desktop::i18n::t;

use super::{error_text, note};
use crate::form::{ButtonRow, act};
use crate::ui::Tasks;

/// How long after the last letter a search is sent.
const PAUSE: u64 = 150;

pub(super) type Reply<T> = Pin<Box<dyn Future<Output = Result<Page<T>, AdminError>> + Send>>;
/// Asks for the page after a cursor (the first one with None), of what matches a text.
pub(super) type Fetch<T> = fn(Admin, Option<String>, String) -> Reply<T>;

pub(super) struct Listing<T> {
    admin: Admin,
    fetch: Fetch<T>,
    empty: &'static str,
    query: String,
    pub(super) items: Vec<T>,
    next: Option<String>,
    loading: bool,
    error: Option<&'static str>,
    /// A new one drops a page still on its way.
    generation: u64,
}

impl<T: Send + 'static> Listing<T> {
    pub(super) fn new(admin: &Admin, empty: &'static str, fetch: Fetch<T>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut list = Listing {
                admin: admin.clone(),
                fetch,
                empty,
                query: String::new(),
                items: Vec::new(),
                next: None,
                loading: false,
                error: None,
                generation: 0,
            };
            list.reload(cx);
            list
        })
    }

    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        self.items.clear();
        self.next = None;
        self.load(cx);
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation;
        self.loading = true;
        self.error = None;
        cx.notify();
        cx.work((self.fetch)(self.admin.clone(), self.next.clone(), self.query.clone()), move |this, page, cx| {
            if this.generation != generation {
                return;
            }
            this.loading = false;
            match page {
                Ok(page) => {
                    this.items.extend(page.items);
                    this.next = page.next;
                }
                Err(error) => this.error = Some(error_text(&error)),
            }
            cx.notify();
        });
    }

    /// What stands after the items: loading, nothing, an error, the next page.
    pub(super) fn tail(&self, id: &'static str, cx: &Context<Self>) -> Vec<AnyElement> {
        if self.loading {
            return vec![note((id, 0usize), t("crypto.loading")).into_any_element()];
        }
        let mut rows = Vec::new();
        if let Some(error) = self.error {
            rows.push(note((id, 1usize), error).into_any_element());
        } else if self.items.is_empty() {
            rows.push(note((id, 2usize), t(self.empty)).into_any_element());
        }
        if self.next.is_some() {
            let more = act(cx, |this: &mut Self, _, cx| this.load(cx));
            rows.push(ButtonRow::new((id, 3usize), t("admin.load_more"), more).into_any_element());
        }
        rows
    }
}

/// The field searching a list, which follows what is typed.
pub(super) fn search<T: Send + 'static>(
    list: &Entity<Listing<T>>,
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
    let list = list.downgrade();
    cx.subscribe(&input, move |input, event: &InputEvent, cx| {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let text = input.read(cx).value().to_string();
        let (input, list) = (input.downgrade(), list.clone());
        cx.spawn(async move |cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(PAUSE)).await;
            cx.update(|cx| {
                let (Some(input), Some(list)) = (input.upgrade(), list.upgrade()) else { return };
                if input.read(cx).value() == text && list.read(cx).query != text {
                    list.update(cx, |list, cx| {
                        list.query = text;
                        list.reload(cx);
                    });
                }
            });
        })
        .detach();
    })
    .detach();
    input
}

pub(super) fn search_field(input: &Entity<InputState>) -> impl IntoElement {
    Input::new(input).large().cleanable(true).prefix(Icon::new(IconName::Search).size(px(16.)))
}
