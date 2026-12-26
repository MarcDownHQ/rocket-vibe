//! The settings' page of translations: the service, its address and key, the
//! rooms translated by themselves, and the account's own actions.

use std::collections::BTreeMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, IndexPath};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_core::session::SessionInfo;
use rv_core::translation::{CustomAction, Settings, account};
use rv_desktop::experimental;
use rv_desktop::i18n::t;

use crate::rows::note;
use crate::style::{self, fs, readable};
use crate::translation::{Book, book, button, service, stops};

const SERVICES: [&str; 5] = ["off", "libre", "google", "openai", "experimental"];

/// The page, empty until the account's choices are read.
pub fn page(info: &SessionInfo, window: &mut Window, cx: &mut App) -> AnyView {
    let (owner, book) = (account(info), book(cx));
    let page = cx.new(|cx| {
        cx.observe(&book, |_, _, cx| cx.notify()).detach();
        Page {
            book: book.clone(),
            owner: owner.clone(),
            service: None,
            adding: false,
            action: ActionForm::new(window, cx),
        }
    });
    let (window, shown) = (window.window_handle(), page.downgrade());
    book.update(cx, |book, cx| {
        book.load(owner, cx, move |_, settings, cx| {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    shown.update(cx, |page, cx| {
                        page.service = Some(ServiceForm::new(settings, window, cx));
                        cx.notify();
                    })
                });
            });
        });
    });
    page.into()
}

struct Page {
    book: Entity<Book>,
    owner: String,
    service: Option<ServiceForm>,
    adding: bool,
    action: ActionForm,
}

struct ServiceForm {
    /// The choices as they were when the page opened, or last saved.
    known: Settings,
    provider: usize,
    providers: Entity<SelectState<Vec<SharedString>>>,
    target: Entity<InputState>,
    endpoint: Entity<InputState>,
    model: Entity<InputState>,
    key: Entity<InputState>,
    rules: BTreeMap<String, String>,
    saving: bool,
    said: Option<&'static str>,
}

/// The rooms' rules follow a service: they do not outlive a change of it.
fn chosen(mut next: Settings, known: &Settings) -> Settings {
    if next.provider == "off" {
        return Settings::default();
    }
    let service = |s: &Settings| (s.provider.clone(), s.endpoint.clone(), s.model.clone(), s.key.clone());
    if service(&next) != service(known) {
        next.rules.clear();
    }
    next
}

impl ServiceForm {
    fn new(known: Settings, window: &mut Window, cx: &mut Context<Page>) -> Self {
        let provider = SERVICES.iter().position(|id| *id == known.provider).unwrap_or(0);
        let offered = if experimental::enabled() { SERVICES.len() } else { SERVICES.len() - 1 };
        let names: Vec<SharedString> = SERVICES[..offered].iter().map(|id| service(id).into()).collect();
        let providers = cx.new(|cx| SelectState::new(names, Some(IndexPath::new(provider)), window, cx));
        cx.subscribe_in(
            &providers,
            window,
            |page: &mut Page, providers, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                let Some(form) = &mut page.service else { return };
                form.provider = providers.read(cx).selected_index(cx).map_or(0, |at| at.row);
                form.key.update(cx, |key, cx| key.set_value("", window, cx));
                form.endpoint.update(cx, |endpoint, cx| endpoint.set_value("", window, cx));
                cx.notify();
            },
        )
        .detach();
        let mut line = |value: &str| cx.new(|cx| InputState::new(window, cx).default_value(value.to_owned()));
        let (target, endpoint) = (line(&known.target), line(&known.endpoint));
        let (model, key) = (line(&known.model), line(&known.key));
        key.update(cx, |key, cx| key.set_masked(true, window, cx));
        forgets_key(&endpoint, &key, window, cx);
        let rules = known.rules.clone();
        ServiceForm { known, provider, providers, target, endpoint, model, key, rules, saving: false, said: None }
    }

    fn draw(&self, cx: &mut Context<Page>) -> Div {
        let id = SERVICES[self.provider];
        let rules = self.rules.iter().map(|(room, source)| {
            let label = format!("{} · {source} · {room}", t("tr.stop"));
            let room = room.clone();
            button(SharedString::from(room.clone()), label).on_click(cx.listener(move |page, _, _, cx| {
                if let Some(form) = &mut page.service {
                    form.rules.remove(&room);
                }
                cx.notify();
            }))
        });
        let rules: Vec<Button> = rules.collect();
        group(
            t("tr.name"),
            t("tr.consent"),
            foot(
                Button::new("save-service")
                    .primary()
                    .label(t("tr.save"))
                    .loading(self.saving)
                    .disabled(self.saving)
                    .on_click(cx.listener(|page, _, _, cx| page.save_service(cx))),
                self.said,
            ),
        )
        .child(Select::new(&self.providers).accessibility_label(t("tr.name")))
        .when(id != "off", |group| group.child(field("tr.target", &self.target)))
        .when(matches!(id, "libre" | "openai"), |group| group.child(field("tr.url", &self.endpoint)))
        .when(id == "openai", |group| group.child(field("tr.model", &self.model)))
        .when(matches!(id, "libre" | "google" | "openai"), |group| group.child(field("tr.key", &self.key)))
        .when(id == "experimental", |group| group.child(note(t("tr.experimental"))))
        .child(div().flex().flex_col().items_start().children(rules))
    }
}

struct ActionForm {
    prompt: bool,
    name: Entity<InputState>,
    endpoint: Entity<InputState>,
    model: Entity<InputState>,
    instruction: Entity<InputState>,
    key: Entity<InputState>,
    adding: bool,
    said: Option<&'static str>,
}

impl ActionForm {
    fn new(window: &mut Window, cx: &mut Context<Page>) -> Self {
        let mut line = || cx.new(|cx| InputState::new(window, cx));
        let (name, endpoint, model, instruction, key) = (line(), line(), line(), line(), line());
        key.update(cx, |key, cx| key.set_masked(true, window, cx));
        forgets_key(&endpoint, &key, window, cx);
        ActionForm { prompt: false, name, endpoint, model, instruction, key, adding: false, said: None }
    }

    fn draw(&self, cx: &mut Context<Page>) -> Div {
        let switch = Switch::new("prompt").checked(self.prompt).label(t("tr.prompt")).on_click(cx.listener(
            |page, on: &bool, window, cx| {
                page.action.prompt = *on;
                page.action.endpoint.update(cx, |endpoint, cx| endpoint.set_value("", window, cx));
                cx.notify();
            },
        ));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(field("tr.actionName", &self.name))
            .child(switch)
            .child(field(if self.prompt { "tr.url" } else { "tr.address" }, &self.endpoint))
            .when(self.prompt, |form| form.child(field("tr.model", &self.model)))
            .child(field("tr.instruction", &self.instruction))
            .child(field("tr.key", &self.key))
            .when(!self.prompt, |form| form.child(note(t("tr.httpHint"))))
            .child(foot(
                Button::new("add-action")
                    .primary()
                    .label(t("tr.add"))
                    .loading(self.adding)
                    .disabled(self.adding)
                    .on_click(cx.listener(|page, _, window, cx| page.add_action(window, cx))),
                self.said,
            ))
    }
}

/// A key belongs to one address: another address does not get it.
fn forgets_key(endpoint: &Entity<InputState>, key: &Entity<InputState>, window: &mut Window, cx: &mut Context<Page>) {
    let (key, mut before) = (key.clone(), endpoint.read(cx).value());
    cx.subscribe_in(endpoint, window, move |_, endpoint, event: &InputEvent, window, cx| {
        let now = endpoint.read(cx).value();
        if matches!(event, InputEvent::Change) && now != before {
            before = now;
            key.update(cx, |key, cx| key.set_value("", window, cx));
        }
    })
    .detach();
}

fn group(title: &'static str, words: &'static str, controls: impl IntoElement) -> Div {
    div().flex().flex_col().gap(px(10.)).child(
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(fs(15.))
                            .font_weight(style::BLACK)
                            .text_color(rgb(style::TITLE))
                            .child(readable(title)),
                    )
                    .child(controls),
            )
            .child(note(words)),
    )
}

fn field(label: &'static str, input: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div().text_size(fs(12.5)).font_weight(style::BOLD).text_color(rgb(style::MUTED)).child(readable(t(label))),
        )
        .child(Input::new(input).aria_label(t(label)))
}

fn foot(button: Button, said: Option<&'static str>) -> Div {
    div().flex().items_center().gap(px(10.)).child(button).children(said.map(|said| note(t(said))))
}

impl Page {
    fn save_service(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.service else { return };
        let read = |input: &Entity<InputState>| input.read(cx).value().to_string();
        let next = Settings {
            provider: SERVICES[form.provider].into(),
            target: read(&form.target),
            endpoint: read(&form.endpoint),
            model: read(&form.model),
            key: read(&form.key),
            rules: form.rules.clone(),
            actions: BTreeMap::new(),
        };
        let next = chosen(next, &form.known);
        (form.saving, form.said) = (true, None);
        let kept = next.clone();
        let edit = move |settings: &mut Settings| {
            *settings = Settings { actions: std::mem::take(&mut settings.actions), ..next };
            true
        };
        let page = cx.weak_entity();
        let told = move |saved: bool, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                let Some(form) = &mut page.service else { return };
                form.saving = false;
                form.said = Some(if saved { "tr.saved" } else { "tr.failed" });
                if saved {
                    form.rules = kept.rules.clone();
                    form.known = kept;
                }
                cx.notify();
            });
        };
        let owner = self.owner.clone();
        self.book.clone().update(cx, |book, cx| book.change(owner, cx, edit, told));
        cx.notify();
    }

    fn add_action(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = &mut self.action;
        let read = |input: &Entity<InputState>| input.read(cx).value().to_string();
        let action = CustomAction {
            prompt: form.prompt,
            endpoint: read(&form.endpoint).trim().to_owned(),
            key: read(&form.key),
            model: read(&form.model),
            instruction: read(&form.instruction),
            rules: BTreeMap::new(),
        };
        let name = read(&form.name).trim().to_owned();
        let known = self.book.read(cx).settings(&self.owner).is_some_and(|s| s.actions.contains_key(&name));
        if !action.valid() || name.is_empty() || known {
            form.said = Some("tr.actionError");
            return cx.notify();
        }
        (form.adding, form.said) = (true, None);
        let edit = move |settings: &mut Settings| {
            // Another window may have added the same name meanwhile.
            let free = !settings.actions.contains_key(&name);
            if free {
                settings.actions.insert(name, action);
            }
            free
        };
        let (page, window) = (cx.weak_entity(), window.window_handle());
        let told = move |saved: bool, cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| {
                page.update(cx, |page, cx| {
                    let form = &mut page.action;
                    form.adding = false;
                    form.said = Some(if saved { "tr.saved" } else { "tr.actionFailed" });
                    if saved {
                        for input in [&form.name, &form.endpoint, &form.model, &form.instruction, &form.key] {
                            input.update(cx, |input, cx| input.set_value("", window, cx));
                        }
                    }
                    cx.notify();
                })
            });
        };
        let owner = self.owner.clone();
        self.book.clone().update(cx, |book, cx| book.change(owner, cx, edit, told));
        cx.notify();
    }

    /// The account's own actions, with the rooms where they run by themselves.
    fn actions(&self, cx: &App) -> Vec<AnyElement> {
        let Some(settings) = self.book.read(cx).settings(&self.owner) else { return Vec::new() };
        let action = |(name, action): (&String, &CustomAction)| {
            let rooms = action.rules.iter().map(|(room, filter)| {
                let stop = stops(&self.owner, name, Some(room));
                let filter = (!filter.is_empty()).then(|| note(format!("· {filter}")));
                div().flex().items_center().gap(px(4.)).child(stop).children(filter)
            });
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(2.))
                .child(note(format!("{name} · {}", action.endpoint)))
                .children(rooms)
                .child(stops(&self.owner, name, None))
                .into_any_element()
        };
        settings.actions.iter().map(action).collect()
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let service = self.service.as_ref().map(|form| form.draw(cx));
        let actions = self.actions(cx);
        let toggle = button("toggle-action", t(if self.adding { "tr.cancel" } else { "tr.add" })).on_click(
            cx.listener(|page, _, _, cx| {
                page.adding = !page.adding;
                cx.notify();
            }),
        );
        let form = self.adding.then(|| self.action.draw(cx));
        crate::form::page().children(service).child(
            group(t("tr.custom"), t("tr.actionConsent"), toggle).id("custom-actions").children(actions).children(form),
        )
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn rules_do_not_follow_to_another_service() {
        let mut known =
            Settings { provider: "libre".into(), endpoint: "https://a.example".into(), ..Default::default() };
        known.rules.insert("r".into(), "fr".into());
        let german = Settings { target: "de".into(), ..known.clone() };
        assert_eq!(chosen(german, &known).rules.len(), 1);
        let moved = Settings { endpoint: "https://b.example".into(), ..known.clone() };
        assert!(chosen(moved, &known).rules.is_empty());
        let off = Settings { provider: "off".into(), ..known.clone() };
        assert!(chosen(off, &known) == Settings::default());
    }
}
