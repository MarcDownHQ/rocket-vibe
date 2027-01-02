use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use rv_core::teams_call::{TransferTarget, WindowCall};
use rv_core::voice::VoiceController;
use rv_desktop::i18n::t;

use crate::panels;
use crate::style::readable;
use crate::ui::Tasks;

pub(super) struct Picker {
    call: WindowCall,
    voice: VoiceController,
    peer: String,
    field: Entity<InputState>,
    generation: u64,
    results: Vec<TransferTarget>,
    message: Option<&'static str>,
    selected: Option<TransferTarget>,
    scroll: ScrollHandle,
}

impl Picker {
    pub(super) fn new(
        call: WindowCall,
        voice: VoiceController,
        peer: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = panels::field(t("call.transfer_search"), window, cx);
        cx.subscribe(&field, |this, field, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = field.read(cx).value().trim().to_owned();
                this.search(query, cx);
            }
        })
        .detach();
        Self {
            call,
            voice,
            peer,
            field,
            generation: 0,
            results: Vec::new(),
            message: None,
            selected: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn search(&mut self, query: String, cx: &mut Context<Self>) {
        self.generation += 1;
        self.results.clear();
        self.message = (!query.is_empty()).then_some("social.searching");
        cx.notify();
        if query.is_empty() {
            return;
        }
        let generation = self.generation;
        cx.later(300, move |this, cx| {
            let snapshot = this.voice.snapshot();
            if this.generation != generation || snapshot.transfer_peer() != Some(&this.peer) {
                return;
            }
            let call = this.call.clone();
            cx.work(async move { call.transfer_targets(&snapshot, &query).await.ok() }, move |this, results, cx| {
                if this.generation != generation {
                    return;
                }
                this.message = match &results {
                    None => Some("spotlight.failed"),
                    Some(rows) if rows.is_empty() => Some("spotlight.none"),
                    _ => None,
                };
                this.results = results.unwrap_or_default();
                this.scroll.scroll_to_item(0);
                cx.notify();
            });
        });
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let column = div().flex_1().min_h_0().flex().flex_col().gap(px(12.));
        if let Some(target) = &self.selected {
            return column
                .justify_center()
                .child(div().text_center().child(readable(target.confirmation.clone())))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.))
                        .child(Button::new("change-transfer").label(t("call.transfer_change")).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.selected = None;
                                cx.notify();
                            },
                        )))
                        .child(Button::new("confirm-transfer").primary().label(t("call.transfer")).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(target) = this.selected.take() {
                                    this.voice.confirm_transfer(&this.peer, target.id, target.name);
                                    cx.notify();
                                }
                            }),
                        )),
                );
        }
        let rows = self.results.iter().enumerate().map(|(index, target)| {
            let target = target.clone();
            Button::new(("transfer-person", index)).w_full().label(target.label.clone()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.selected = Some(target.clone());
                    cx.notify();
                },
            ))
        });
        column
            .child(panels::search_box(&self.field, t("call.transfer_search")))
            .children(self.message.map(|key| panels::sub(t(key))))
            .child(panels::scroll("transfer-results", &self.scroll, div().flex().flex_col().gap(px(6.)).children(rows)))
    }
}
