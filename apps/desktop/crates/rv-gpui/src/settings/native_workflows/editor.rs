//! The editor of one workflow: its name and bot, its trigger, its steps, then
//! what to do with it and its last runs.

use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState, TextareaState};
use gpui_kit::component::{Disableable, Sizable};
use gpui_kit::prelude::FluentBuilder;
use rv_core::native::workflows::{
    Draft, Every, FormField, FormFieldKind, FormRecipient, HttpHeader, HttpMethod, RoomChoice, Step, TRIGGER_ROOM,
    Trigger, User, WaitUnit, WorkflowRun,
};
use rv_desktop::on_tokio;

use super::model::{Model, Part, Slot, takes_several};
use super::*;
use crate::admin::date_time;
use crate::form::{AreaRow, ExpanderRow, NumberRow, PageId, SwitchRow, TextRow};
use crate::settings::native_bots::show_secret;
use crate::style::{self, fs, readable};
use crate::ui::{self, MenuItem, Pressable, confirm, toast};

const EVERY: [Every; 3] = [Every::Hour, Every::Day, Every::Week];
const METHODS: [HttpMethod; 5] =
    [HttpMethod::Get, HttpMethod::Post, HttpMethod::Put, HttpMethod::Patch, HttpMethod::Delete];
const RECIPIENTS: [FormRecipient; 2] = [FormRecipient::TriggerUser, FormRecipient::Anyone];
const FIELD_KINDS: [FormFieldKind; 5] =
    [FormFieldKind::Text, FormFieldKind::LongText, FormFieldKind::Number, FormFieldKind::Choice, FormFieldKind::Person];

fn field_kind_key(kind: FormFieldKind) -> &'static str {
    match kind {
        FormFieldKind::Text => "workflows.field.text",
        FormFieldKind::LongText => "workflows.field.long_text",
        FormFieldKind::Number => "workflows.field.number",
        FormFieldKind::Choice => "workflows.field.choice",
        FormFieldKind::Person => "workflows.field.person",
    }
}

fn at<T: PartialEq>(values: &[T], value: &T, other: usize) -> usize {
    values.iter().position(|v| v == value).unwrap_or(other)
}

#[derive(Clone)]
enum Typed {
    Line(Entity<InputState>),
    Area(Entity<TextareaState>),
}

struct Field {
    typed: Typed,
    _events: Subscription,
}

struct Editor {
    list: Entity<Workflows>,
    host: Host,
    session: Arc<NativeSession>,
    /// None until the workflow is created.
    id: Option<String>,
    /// The name it was opened with: the page's title, and what a deletion asks about.
    name: String,
    next_fire: Option<String>,
    /// The revision a save is sent at; a Disable moves it.
    revision: String,
    has_webhook: bool,
    can_disable: bool,
    model: Model,
    /// The definition as last saved (None: not created yet), against which
    /// unsaved changes are told and the saved trigger read.
    saved: Option<Draft>,
    bots: Vec<(String, String)>,
    rooms: Vec<RoomChoice>,
    /// Everyone a person field may list, read as the editor opens.
    people: Vec<User>,
    fields: HashMap<Slot, Field>,
    /// The template field chosen last in each step, where a variable goes.
    chosen: HashMap<usize, Part>,
    /// None while they load.
    runs: Option<Result<Vec<WorkflowRun>, &'static str>>,
    saving: bool,
    testing: bool,
    disabling: bool,
    deleting: bool,
    making: bool,
    page: Option<PageId>,
}

impl Workflows {
    /// Opens the editor of `workflow`, or of a new one.
    pub fn edit(&self, workflow: Option<Workflow>, window: &mut Window, cx: &mut Context<Self>) {
        let mut bots: Vec<(String, String)> = self
            .bots
            .iter()
            .map(|b| (b.user.id.clone(), format!("{} (@{})", b.user.display_name, b.user.username)))
            .collect();
        let draft = match &workflow {
            Some(workflow) => Draft::of(workflow),
            None => Draft::new(bots.first().map_or("", |(id, _)| id)),
        };
        if let Some(workflow) = &workflow
            && !bots.iter().any(|(id, _)| *id == workflow.bot.id)
        {
            bots.push((workflow.bot.id.clone(), format!("@{}", workflow.bot.username)));
        }
        let title = workflow.as_ref().map_or_else(|| t("workflows.new").to_owned(), |w| w.name.clone());
        let editor = Editor {
            list: cx.entity(),
            host: self.host.clone(),
            id: workflow.as_ref().map(|w| w.id.clone()),
            name: workflow.as_ref().map(|w| w.name.clone()).unwrap_or_default(),
            next_fire: workflow.as_ref().and_then(|w| w.next_fire_at.clone()),
            revision: workflow.as_ref().map(|w| w.revision.clone()).unwrap_or_default(),
            has_webhook: workflow.as_ref().is_some_and(|w| w.has_webhook),
            can_disable: workflow.as_ref().is_some_and(|w| w.enabled),
            saved: workflow.as_ref().map(Draft::of),
            model: Model::new(draft),
            bots,
            rooms: self.session.workflow_rooms(),
            people: Vec::new(),
            fields: HashMap::default(),
            chosen: HashMap::default(),
            runs: None,
            saving: false,
            testing: false,
            disabling: false,
            deleting: false,
            making: false,
            page: None,
            session: self.session.clone(),
        };
        let editor = cx.new(|_| editor);
        let page = self.host.push(title, editor.clone(), cx);
        editor.update(cx, |editor, cx| {
            editor.page = Some(page);
            editor.sync(window, cx);
            editor.load_runs(window, cx);
            editor.load_people(window, cx);
        });
    }
}

/// The rooms to pick from: none yet, "the trigger's room" when it may be one,
/// then my plaintext rooms, and the current choice even when I do not see it.
fn room_options(
    rooms: &[RoomChoice],
    current: &str,
    trigger_room: bool,
    label: impl Fn(&str) -> String,
) -> Vec<(String, String)> {
    let mut options = Vec::new();
    if current.is_empty() {
        options.push((String::new(), t("workflows.room_none").to_owned()));
    }
    if trigger_room {
        options.push((TRIGGER_ROOM.to_owned(), t("workflows.room_trigger").to_owned()));
    }
    options.extend(rooms.iter().map(|room| (room.id.clone(), room.label.clone())));
    if !current.is_empty() && !options.iter().any(|(id, _)| id == current) {
        options.push((current.to_owned(), label(current)));
    }
    options
}

impl Editor {
    /// A text field for every text the draft holds, and none for the others.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let slots = self.model.slots();
        self.fields.retain(|slot, _| slots.contains(slot));
        for slot in slots {
            if !self.fields.contains_key(&slot) {
                let field = self.field(slot, window, cx);
                self.fields.insert(slot, field);
            }
        }
        cx.notify();
    }

    /// The steps moved: their fields are filled again from the draft.
    fn rebuild_steps(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fields.retain(|slot, _| !matches!(slot, Slot::Step(..)));
        self.chosen.clear();
        self.sync(window, cx);
    }

    fn field(&self, slot: Slot, window: &mut Window, cx: &mut Context<Self>) -> Field {
        let text = self.model.read(slot).unwrap_or_default();
        let range = match slot {
            Slot::Hour => Some(23.),
            Slot::Minute => Some(59.),
            Slot::Step(_, Part::Wait) => Some(workflows::WAIT_SECONDS as f64),
            _ => None,
        };
        if matches!(slot, Slot::Step(_, Part::Text | Part::Body)) {
            let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 12).default_value(text));
            let _events = cx.subscribe(&input, move |this, input, event: &InputEvent, cx| {
                let text = input.read(cx).value();
                this.typed(slot, &text, event, cx);
            });
            return Field { typed: Typed::Area(input), _events };
        }
        let input = cx.new(|cx| {
            let input = InputState::new(window, cx).default_value(text);
            let input = match slot {
                Slot::Step(_, Part::HeaderName(_)) => input.placeholder(t("workflows.header_name")),
                Slot::Step(_, Part::HeaderValue(_)) => input.placeholder(t("workflows.header_value")),
                _ => input,
            };
            match range {
                Some(last) => input.min(if matches!(slot, Slot::Step(..)) { 1. } else { 0. }).max(last).step(1.),
                None => input,
            }
        });
        let _events = cx.subscribe(&input, move |this, input, event: &InputEvent, cx| {
            let text = input.read(cx).value();
            this.typed(slot, &text, event, cx);
        });
        Field { typed: Typed::Line(input), _events }
    }

    fn typed(&mut self, slot: Slot, text: &str, event: &InputEvent, cx: &mut Context<Self>) {
        match (event, slot) {
            (InputEvent::Change, _) => {
                self.model.write(slot, text);
                cx.notify();
            }
            (InputEvent::Focus, Slot::Step(index, part)) if part.template() => {
                self.chosen.insert(index, part);
            }
            _ => {}
        }
    }

    fn line(&self, slot: Slot) -> Option<&Entity<InputState>> {
        match &self.fields.get(&slot)?.typed {
            Typed::Line(input) => Some(input),
            Typed::Area(_) => None,
        }
    }

    fn area(&self, slot: Slot) -> Option<&Entity<TextareaState>> {
        match &self.fields.get(&slot)?.typed {
            Typed::Area(input) => Some(input),
            Typed::Line(_) => None,
        }
    }

    /// Writes a variable where the step's last chosen template field has its cursor.
    fn insert(&mut self, index: usize, variable: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(part) = self.chosen.get(&index).copied().or_else(|| self.model.template(index)) else { return };
        let slot = Slot::Step(index, part);
        let text = workflows::placeholder(variable);
        let Some(field) = self.fields.get(&slot) else { return };
        let value = match field.typed.clone() {
            Typed::Line(input) => input.update(cx, |input, cx| {
                input.insert(text, window, cx);
                input.focus(window, cx);
                input.value()
            }),
            Typed::Area(input) => input.update(cx, |input, cx| {
                input.insert(text, window, cx);
                input.focus(window, cx);
                input.value()
            }),
        };
        self.model.write(slot, &value);
        cx.notify();
    }

    fn load_people(&self, window: &Window, cx: &mut Context<Self>) {
        let (s, this) = (self.session.clone(), cx.weak_entity());
        self.host.work(
            async move { s.workflow_people().await },
            move |people, _, cx| {
                let Ok(people) = people else { return };
                let _ = this.update(cx, |this, cx| {
                    this.people = people;
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn load_runs(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone() else { return };
        self.runs = None;
        cx.notify();
        let (s, this) = (self.session.clone(), cx.weak_entity());
        self.host.work(
            async move { s.workflow_runs(&id).await },
            move |runs, _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.runs = Some(runs.map_err(|error| error_text(&error)));
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    /// Creates the workflow, or saves it at the revision it was read at. A
    /// conflict reads it again and reopens it; a success reopens it as saved.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.saving, true) {
            return;
        }
        cx.notify();
        let (s, draft, id, revision) =
            (self.session.clone(), self.model.draft.clone(), self.id.clone(), self.revision.clone());
        let said = t(if id.is_some() { "workflows.saved" } else { "workflows.created" });
        let (this, list, host, page) = (cx.weak_entity(), self.list.clone(), self.host.clone(), self.page);
        let session = self.session.clone();
        self.host.work(
            async move {
                let saved = match &id {
                    Some(id) => s.update_workflow(id, &revision, &draft).await,
                    None => s.create_workflow(&draft).await,
                };
                match (saved, id) {
                    (Err(error), Some(id)) if error.code() == "revision_conflict" => {
                        let fresh = s.workflow(&id).await.ok();
                        (Err(error), fresh)
                    }
                    (result, _) => (result, None),
                }
            },
            move |(result, fresh), window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.saving = false;
                    cx.notify();
                });
                let done = result.is_ok();
                let shown = match result {
                    Ok(workflow) => {
                        commands_changed(&session, cx);
                        toast(said, window, cx);
                        Some(workflow)
                    }
                    Err(error) => {
                        toast(error_text(&error), window, cx);
                        fresh
                    }
                };
                let Some(workflow) = shown else { return };
                if let Some(page) = page {
                    host.pop_if(page, cx);
                }
                list.update(cx, |list, cx| {
                    if done {
                        list.reload(window, cx);
                    }
                    list.edit(Some(workflow), window, cx);
                });
            },
            window,
            cx,
        );
    }

    fn test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone().filter(|_| !self.testing) else { return };
        self.testing = true;
        cx.notify();
        let (s, this) = (self.session.clone(), cx.weak_entity());
        self.host.work(
            async move { s.test_workflow(&id).await },
            move |tested, window, cx| {
                let said = tested.as_ref().map_or_else(error_text, |_| t("workflows.tested"));
                toast(said, window, cx);
                let _ = this.update(cx, |this, cx| {
                    this.testing = false;
                    cx.notify();
                    if tested.is_ok() {
                        this.load_runs(window, cx);
                    }
                });
            },
            window,
            cx,
        );
    }

    fn disable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone().filter(|_| !self.disabling) else { return };
        self.disabling = true;
        cx.notify();
        let (s, session, this, list) =
            (self.session.clone(), self.session.clone(), cx.weak_entity(), self.list.clone());
        self.host.work(
            async move { s.disable_workflow(&id).await },
            move |done, window, cx| {
                let said = done.as_ref().map_or_else(error_text, |_| t("workflows.disabled"));
                let ok = done.is_ok();
                let _ = this.update(cx, |this, cx| {
                    this.disabling = false;
                    if let Ok(workflow) = done {
                        this.revision.clone_from(&workflow.revision);
                        this.saved = Some(Draft::of(&workflow));
                        this.model.draft.enabled = false;
                        this.can_disable = false;
                    }
                    cx.notify();
                });
                toast(said, window, cx);
                if ok {
                    commands_changed(&session, cx);
                    list.update(cx, |list, cx| list.reload(window, cx));
                }
            },
            window,
            cx,
        );
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let heading = tf("workflows.delete_confirm", &[("name", &self.name)]);
        let run = act(cx, Self::delete);
        confirm(heading, t("workflows.delete_body"), t("workflows.delete"), true, run, window, cx);
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone().filter(|_| !self.deleting) else { return };
        self.deleting = true;
        cx.notify();
        let (s, session, this) = (self.session.clone(), self.session.clone(), cx.weak_entity());
        let (host, page, list) = (self.host.clone(), self.page, self.list.clone());
        self.host.work(
            async move { s.delete_workflow(&id).await },
            move |done, window, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.deleting = false;
                    cx.notify();
                });
                match done {
                    Ok(()) => {
                        commands_changed(&session, cx);
                        if let Some(page) = page {
                            host.pop_if(page, cx);
                        }
                        list.update(cx, |list, cx| list.reload(window, cx));
                    }
                    Err(error) => toast(error_text(&error), window, cx),
                }
            },
            window,
            cx,
        );
    }

    /// A new URL kills the one in use: asks first.
    fn ask_webhook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_webhook {
            return self.make_webhook(window, cx);
        }
        let run = act(cx, Self::make_webhook);
        let (title, body) = (t("workflows.webhook_replace"), t("workflows.webhook_replace_body"));
        confirm(title, body, t("workflows.webhook_regenerate"), true, run, window, cx);
    }

    /// Not through the dialog: the server made the secret, which it never shows
    /// again, so it is shown even when the settings closed meanwhile.
    fn make_webhook(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone().filter(|_| !self.making) else { return };
        self.making = true;
        cx.notify();
        let (s, session, host, this) =
            (self.session.clone(), self.session.clone(), self.host.clone(), cx.weak_entity());
        window
            .spawn(cx, async move |cx| {
                let made = on_tokio(async move { s.workflow_webhook(&id).await }).await;
                let _ = cx.update(|window, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.making = false;
                        this.has_webhook |= made.is_ok();
                        cx.notify();
                    });
                    match made {
                        Ok(url) if host.alive() || !session.is_closed() => {
                            show_secret(
                                t("workflows.webhook_title"),
                                t("workflows.webhook_once"),
                                url,
                                None,
                                window,
                                cx,
                            );
                        }
                        Err(error) if host.alive() => toast(error_text(&error), window, cx),
                        _ => {}
                    }
                });
            })
            .detach();
    }

    fn general(&self, cx: &Context<Self>) -> Group {
        let draft = &self.model.draft;
        let pick = cx.listener(|this, at: &usize, _, cx| {
            if let Some((id, _)) = this.bots.get(*at) {
                this.model.draft.bot_id.clone_from(id);
            }
            cx.notify();
        });
        let enable = cx.listener(|this, on: &bool, _, cx| {
            this.model.draft.enabled = *on;
            cx.notify();
        });
        let selected = self.bots.iter().position(|(id, _)| *id == draft.bot_id).unwrap_or(0);
        let group = Group::new()
            .children(self.text("name", "workflows.name", Slot::Name))
            .children(self.text("description", "workflows.description", Slot::Description))
            .child(ChoiceRow::new(
                "bot",
                t("workflows.bot"),
                self.bots.iter().map(|(_, name)| name.clone()),
                selected,
                pick,
            ))
            .child(SwitchRow::new("enabled", t("workflows.enabled"), draft.enabled, enable));
        match &self.next_fire {
            Some(at) => group.description(tf("workflows.next_fire", &[("at", &date_time(at))])),
            None => group,
        }
    }

    fn text(&self, id: &'static str, title: &str, slot: Slot) -> Option<TextRow> {
        Some(TextRow::new(id, t(title), self.line(slot)?))
    }

    fn number(&self, id: &'static str, title: &str, slot: Slot) -> Option<NumberRow> {
        Some(NumberRow::new(id, t(title), self.line(slot)?))
    }

    /// The room of a step, or of the trigger.
    fn room(&self, step: Option<usize>, cx: &Context<Self>) -> ChoiceRow {
        let trigger_room = step.is_some() && workflows::has_room(&self.model.draft.trigger);
        let current = self.model.room(step).unwrap_or_default();
        let options = room_options(&self.rooms, current, trigger_room, |id| self.session.workflow_room_label(id));
        let selected = options.iter().position(|(id, _)| id == current).unwrap_or(0);
        let (ids, labels): (Vec<String>, Vec<String>) = options.into_iter().unzip();
        let pick = cx.listener(move |this, at: &usize, _, cx| {
            if let Some(id) = ids.get(*at) {
                this.model.set_room(step, id.clone());
            }
            cx.notify();
        });
        ChoiceRow::new("room", t("workflows.room"), labels, selected, pick).subtitle(t("workflows.room_hint"))
    }

    fn trigger(&self, cx: &Context<Self>) -> Group {
        let trigger = &self.model.draft.trigger;
        let kinds = workflows::TRIGGER_KINDS;
        let pick = cx.listener(move |this, at: &usize, window, cx| {
            let next = kinds.get(*at).and_then(|kind| workflows::new_trigger(kind, &this.model.draft.trigger));
            if let Some(next) = next {
                this.model.draft.trigger = next;
                // What "the trigger's room" and the variables mean moved with it.
                this.rebuild_steps(window, cx);
            }
        });
        let group = Group::titled(t("workflows.trigger")).child(ChoiceRow::new(
            "trigger",
            t("workflows.trigger_kind"),
            kinds.map(|kind| t(&format!("workflows.trigger_kind.{kind}"))),
            at(&kinds, &workflows::trigger_kind(trigger), 0),
            pick,
        ));
        match trigger {
            Trigger::Command { .. } => group
                .children(self.text("command", "workflows.command_name", Slot::Command).map(|row| row.prefix("/")))
                .child(note("hint", t("workflows.command_hint"))),
            Trigger::Schedule { every, days, .. } => self.schedule(group, *every, days, cx),
            Trigger::MemberJoined { .. } => group.child(self.room(None, cx)),
            Trigger::ReactionAdded { .. } => group
                .child(self.room(None, cx))
                .children(self.text("emoji", "workflows.emoji", Slot::Emoji).map(|row| row.prefix(":").suffix(":")))
                .child(note("hint", t("workflows.emoji_hint"))),
            Trigger::MessagePosted { .. } => group
                .child(self.room(None, cx))
                .children(self.text("contains", "workflows.contains", Slot::Contains))
                .child(note("hint", t("workflows.contains_hint"))),
            Trigger::Webhook {} => self.webhook(group, cx),
        }
    }

    fn schedule(&self, group: Group, every: Every, days: &[u8], cx: &Context<Self>) -> Group {
        let names = [t("workflows.every.hour"), t("workflows.every.day"), t("workflows.every.week")];
        let repeat = cx.listener(|this, at: &usize, _, cx| {
            if let (Some(chosen), Trigger::Schedule { every, .. }) = (EVERY.get(*at), &mut this.model.draft.trigger) {
                *every = *chosen;
            }
            cx.notify();
        });
        let toggles = (1..=7u8).map(|day| {
            let on = days.contains(&day);
            let button = Button::new(("day", usize::from(day))).small().label(t(workflows::day_key(day))).toggled(on);
            (if on { button.primary() } else { button }).on_click(cx.listener(move |this, _, _, cx| {
                this.model.set_day(day, !on);
                cx.notify();
            }))
        });
        let week = Row::new("days", t("workflows.days")).suffix(div().flex().flex_wrap().gap(px(4.)).children(toggles));
        group
            .child(ChoiceRow::new("every", t("workflows.every"), names, at(&EVERY, &every, 1), repeat))
            .children((every != Every::Hour).then(|| self.number("hour", "workflows.time", Slot::Hour)).flatten())
            .children(self.number("minute", "workflows.minute", Slot::Minute))
            .children((every == Every::Week).then_some(week))
            .children(
                self.text("timezone", "workflows.timezone", Slot::Timezone)
                    .map(|row| row.hint(t("workflows.timezone_hint"))),
            )
            .child(self.room(None, cx))
    }

    /// A webhook has no settings; its URL is made on demand, and only for a
    /// workflow saved with a webhook trigger.
    fn webhook(&self, group: Group, cx: &Context<Self>) -> Group {
        let saved = self.saved.as_ref().is_some_and(|draft| matches!(draft.trigger, Trigger::Webhook {}));
        if self.id.is_none() || !saved {
            return group.child(note("save-first", t("workflows.webhook_save_first")));
        }
        let label = if self.has_webhook { "workflows.webhook_regenerate" } else { "workflows.webhook_generate" };
        let host = self.host.clone();
        let verify = self.list.read(cx).security.then(|| {
            ButtonRow::new("verify", t("security.verify"), move |window, cx| host.select(SECURITY.0, window, cx))
        });
        group
            .children(self.has_webhook.then(|| note("exists", t("workflows.webhook_exists"))))
            .child(ButtonRow::new("generate", t(label), act(cx, Self::ask_webhook)).disabled(self.making))
            .children(verify)
    }

    /// One step: its kind, its controls (variables, move, remove), then its
    /// own settings.
    fn step(&self, index: usize, step: &Step, cx: &Context<Self>) -> Stateful<Div> {
        let count = self.model.draft.steps.len();
        let title = format!(
            "{} · {}",
            tf("workflows.step_number", &[("n", &(index + 1).to_string())]),
            t(workflows::step_kind_key(step))
        );
        let variables = self.model.template(index).is_some().then(|| {
            icon_button("variables", IconName::Braces, t("workflows.variables")).on_click(cx.listener(
                move |this, event: &ClickEvent, window, cx| this.variables(index, event.position(), window, cx),
            ))
        });
        let swap = |id: &'static str, name, key: &str, other: Option<usize>| {
            icon_button(id, name, t(key)).disabled(other.is_none()).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(other) = other {
                    this.model.swap_steps(index, other);
                    this.rebuild_steps(window, cx);
                }
            }))
        };
        let remove = icon_button("remove", IconName::Trash, t("workflows.step_remove")).on_click(cx.listener(
            move |_, _, window, cx| {
                let run = act(cx, move |this: &mut Self, window, cx| {
                    this.model.remove_step(index);
                    this.rebuild_steps(window, cx);
                });
                let heading = tf("workflows.step_remove_confirm", &[("n", &(index + 1).to_string())]);
                let (body, action) = (t("workflows.step_remove_body"), t("workflows.step_remove"));
                confirm(heading, body, action, true, run, window, cx);
            },
        ));
        let controls = div()
            .flex_none()
            .flex()
            .gap(px(2.))
            .children(variables)
            .child(swap("up", IconName::ArrowUp, "workflows.move_up", index.checked_sub(1)))
            .child(swap(
                "down",
                IconName::ArrowDown,
                "workflows.move_down",
                Some(index + 1).filter(|next| *next < count),
            ))
            .child(remove);
        let group = Group::titled(title).suffix(controls);
        let group = match step {
            Step::Message { in_thread, .. } => self.message(group, index, *in_thread, cx),
            Step::Wait { .. } => self.wait(group, index, cx),
            Step::Http { method, headers, continue_on_error, .. } => {
                self.http(group, index, *method, headers, *continue_on_error, cx)
            }
            Step::Form { recipient, fields, .. } => self.form(group, index, *recipient, fields, cx),
        };
        div().id(("step", index)).child(group)
    }

    /// "Keep the result as": a name later steps read; empty keeps nothing (a
    /// form always keeps its answers).
    fn save_as(&self, index: usize) -> Option<TextRow> {
        let row = self.text("save-as", "workflows.save_as", Slot::Step(index, Part::SaveAs))?;
        Some(row.hint(t("workflows.save_as_hint")))
    }

    fn message(&self, group: Group, index: usize, in_thread: bool, cx: &Context<Self>) -> Group {
        // Only a reaction or a message has a thread to answer in.
        let thread = workflows::has_thread(&self.model.draft.trigger).then(|| {
            let answer = self.switch_step(index, cx, |step, on| {
                if let Step::Message { in_thread, .. } = step {
                    *in_thread = on;
                }
            });
            SwitchRow::new("in-thread", t("workflows.in_thread"), in_thread, answer)
        });
        group
            .child(self.room(Some(index), cx))
            .children(
                self.area(Slot::Step(index, Part::Text)).map(|input| AreaRow::new("text", t("workflows.text"), input)),
            )
            .children(thread)
            .children(self.save_as(index))
    }

    fn switch_step(
        &self,
        index: usize,
        cx: &Context<Self>,
        change: fn(&mut Step, bool),
    ) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        cx.listener(move |this, on: &bool, _, cx| {
            if let Some(step) = this.model.draft.steps.get_mut(index) {
                change(step, *on);
            }
            cx.notify();
        })
    }

    fn wait(&self, group: Group, index: usize, cx: &Context<Self>) -> Group {
        let pick = cx.listener(move |this, at: &usize, _, cx| {
            this.model.set_unit(index, WaitUnit::ALL.get(*at).copied().unwrap_or(WaitUnit::Seconds));
            cx.notify();
        });
        group.children(self.number("wait", "workflows.wait_for", Slot::Step(index, Part::Wait))).child(ChoiceRow::new(
            "unit",
            t("workflows.unit"),
            WaitUnit::ALL.map(|unit| t(unit.key())),
            at(&WaitUnit::ALL, &self.model.unit(index), 0),
            pick,
        ))
    }

    fn http(
        &self,
        group: Group,
        index: usize,
        method: HttpMethod,
        headers: &[HttpHeader],
        continue_on_error: bool,
        cx: &Context<Self>,
    ) -> Group {
        let pick = cx.listener(move |this, at: &usize, _, cx| {
            if let (Some(chosen), Some(Step::Http { method, .. })) =
                (METHODS.get(*at), this.model.draft.steps.get_mut(index))
            {
                *method = *chosen;
            }
            cx.notify();
        });
        let keep_going = self.switch_step(index, cx, |step, on| {
            if let Step::Http { continue_on_error, .. } = step {
                *continue_on_error = on;
            }
        });
        let add = (headers.len() < workflows::HTTP_HEADERS).then(|| {
            let add = act(cx, move |this, window, cx| {
                this.model.add_header(index);
                this.sync(window, cx);
            });
            ButtonRow::new("add", t("workflows.header_add"), add)
        });
        group
            .child(ChoiceRow::new(
                "method",
                t("workflows.method"),
                METHODS.map(|method| method.as_str()),
                at(&METHODS, &method, 0),
                pick,
            ))
            .children(self.text("url", "workflows.url", Slot::Step(index, Part::Url)))
            .child(
                ExpanderRow::new("headers", t("workflows.headers"))
                    .subtitle(headers.len().to_string())
                    .children((0..headers.len()).filter_map(|at| self.header(index, at, cx)))
                    .children(add),
            )
            .children(
                self.area(Slot::Step(index, Part::Body)).map(|input| AreaRow::new("body", t("workflows.body"), input)),
            )
            .children(self.save_as(index))
            .child(SwitchRow::new("continue", t("workflows.continue_on_error"), continue_on_error, keep_going))
    }

    fn header(&self, index: usize, position: usize, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let name = self.line(Slot::Step(index, Part::HeaderName(position)))?;
        let value = self.line(Slot::Step(index, Part::HeaderValue(position)))?;
        let remove = cx.listener(move |this, _: &ClickEvent, window, cx| {
            this.model.remove_header(index, position);
            this.rebuild_steps(window, cx);
        });
        Some(
            div()
                .id(("header", position))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(14.))
                .py(px(6.))
                .child(div().flex_1().child(Input::new(name).aria_label(t("workflows.header_name"))))
                .child(div().flex_1().child(Input::new(value).aria_label(t("workflows.header_value"))))
                .child(icon_button("remove", IconName::Minus, t("workflows.header_remove")).on_click(remove)),
        )
    }

    fn form(
        &self,
        group: Group,
        index: usize,
        recipient: FormRecipient,
        fields: &[FormField],
        cx: &Context<Self>,
    ) -> Group {
        let pick = cx.listener(move |this, at: &usize, _, cx| {
            if let (Some(chosen), Some(Step::Form { recipient, .. })) =
                (RECIPIENTS.get(*at), this.model.draft.steps.get_mut(index))
            {
                *recipient = *chosen;
            }
            cx.notify();
        });
        let add = (fields.len() < workflows::FORM_FIELDS).then(|| {
            let add = act(cx, move |this, window, cx| {
                this.model.add_field(index);
                this.sync(window, cx);
            });
            ButtonRow::new("add", t("workflows.field_add"), add)
        });
        let names = [t("workflows.recipient.trigger_user"), t("workflows.recipient.anyone")];
        group
            .child(self.room(Some(index), cx))
            .child(ChoiceRow::new("recipient", t("workflows.recipient"), names, at(&RECIPIENTS, &recipient, 1), pick))
            .children(self.text("title", "workflows.form_title", Slot::Step(index, Part::Title)))
            .children(fields.iter().enumerate().map(|(position, field)| self.form_field(index, position, field, cx)))
            .children(add)
            .children(self.save_as(index))
    }

    /// One field of a form: its label (its id follows it while the field is
    /// new), its kind, its options for a choice, whether it is required.
    fn form_field(&self, index: usize, position: usize, field: &FormField, cx: &Context<Self>) -> ExpanderRow {
        let label = Some(field.label.clone()).filter(|label| !label.trim().is_empty());
        let label = label.unwrap_or_else(|| t("workflows.field_label").to_owned());
        let pick = cx.listener(move |this, at: &usize, _, cx| {
            if let Some(kind) = FIELD_KINDS.get(*at) {
                this.model.set_kind(index, position, *kind);
            }
            cx.notify();
        });
        let switch = |change: fn(&mut FormField, bool)| {
            cx.listener(move |this, on: &bool, _, cx| {
                this.model.edit_field(index, position, |field| change(field, *on));
                cx.notify();
            })
        };
        let several = takes_several(field.kind).then(|| {
            let change = switch(|field, on| field.multiple = on);
            SwitchRow::new("multiple", t("workflows.field_multiple"), field.multiple, change)
        });
        let options = (field.kind == FormFieldKind::Choice)
            .then(|| self.text("options", "workflows.field_options", Slot::Step(index, Part::Options(position))))
            .flatten();
        let remove = act(cx, move |this, window, cx| {
            this.model.remove_field(index, position);
            this.rebuild_steps(window, cx);
        });
        let row = ExpanderRow::new(("field", position), label)
            .subtitle(tf("workflows.field_id", &[("id", &field.id)]))
            .children(self.text("label", "workflows.field_label", Slot::Step(index, Part::Label(position))))
            .child(ChoiceRow::new(
                "kind",
                t("workflows.field_kind"),
                FIELD_KINDS.map(|kind| t(field_kind_key(kind))),
                at(&FIELD_KINDS, &field.kind, 0),
                pick,
            ))
            .children(options)
            .children(several);
        let row = if field.kind == FormFieldKind::Person {
            row.children(self.people_rows(index, position, &field.people, cx))
        } else {
            row
        };
        row.child(SwitchRow::new(
            "required",
            t("workflows.field_required"),
            field.required,
            switch(|field, on| field.required = on),
        ))
        .child(ButtonRow::new("remove", t("workflows.field_remove"), remove).danger())
    }

    /// A person field: any member of the room, or these people (removable
    /// rows, then "Add a person" with a search over everyone but bots).
    fn people_rows(&self, index: usize, position: usize, chosen: &[String], cx: &Context<Self>) -> Vec<AnyElement> {
        let listed = self.model.listed(index, position);
        let mode = cx.listener(move |this, at: &usize, _, cx| {
            this.model.set_listed(index, position, *at == 1);
            cx.notify();
        });
        let names = [t("workflows.people_any"), t("workflows.people_these")];
        let mode = ChoiceRow::new("people", t("workflows.field.person"), names, usize::from(listed), mode);
        let mut rows = vec![mode.into_any_element()];
        for id in chosen {
            let user = self.people.iter().find(|user| user.id == *id);
            let person = id.clone();
            let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.model.remove_person(index, position, &person);
                cx.notify();
            });
            let row = Row::new(
                SharedString::from(format!("person-{id}")),
                user.map_or_else(|| id.clone(), workflows::person_name),
            )
            .subtitle(user.map_or_else(String::new, |user| format!("@{}", user.username)))
            .suffix(icon_button("remove", IconName::Minus, t("workflows.people_remove")).on_click(remove));
            rows.push(row.into_any_element());
        }
        if listed {
            let add = cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.pick_person(index, position, event.position(), window, cx);
            });
            rows.push(
                Row::new("add-person", t("workflows.people_add"))
                    .suffix(icon_button("pick", IconName::Plus, t("workflows.people_add")).on_click(add))
                    .into_any_element(),
            );
        }
        rows
    }

    fn pick_person(
        &mut self,
        index: usize,
        position: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Step::Form { fields, .. }) = self.model.draft.steps.get(index) else { return };
        let taken = fields.get(position).map(|field| field.people.as_slice()).unwrap_or_default();
        let people = self
            .people
            .iter()
            .filter(|user| !taken.contains(&user.id))
            .map(|user| (user.id.clone(), format!("{} (@{})", workflows::person_name(user), user.username).into()))
            .collect();
        let this = cx.weak_entity();
        let pick = move |id: &str, window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                if !this.model.add_person(index, position, id) {
                    toast(t("workflows.people_limit"), window, cx);
                }
                cx.notify();
            });
        };
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("workflows.people_search")));
        let picker = cx.new(|cx| {
            cx.observe(&search, |_, _, cx| cx.notify()).detach();
            People { search: search.clone(), people, pick: Rc::new(pick) }
        });
        ui::popover(at, Anchor::TopRight, picker, window, cx);
        search.update(cx, |search, cx| search.focus(window, cx));
    }

    /// The variables a step may use.
    fn variables(&mut self, index: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let names = workflows::variables(&self.model.draft.trigger, &self.model.draft.steps, index);
        let items: Vec<MenuItem> = names
            .into_iter()
            .map(|name| {
                let label = workflows::placeholder(&name);
                let run = act(cx, move |this: &mut Self, window, cx| this.insert(index, &name, window, cx));
                MenuItem::plain(label, run)
            })
            .collect();
        let build = move |_: &mut Window, _: &mut App| {
            let hint = |key| div().p(px(10.)).text_size(fs(12.)).text_color(rgb(style::MUTED)).child(readable(t(key)));
            div()
                .w(px(280.))
                .child(hint("workflows.variables_hint"))
                .when(items.is_empty(), |menu| menu.child(hint("workflows.no_variables")))
                .child(
                    div()
                        .id("variables")
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .font_family(style::mono())
                        .child(ui::menu_rows(&items)),
                )
                .into_any_element()
        };
        ui::popup(at, Anchor::TopRight, build, window, cx);
    }

    fn add_step(&self, cx: &Context<Self>) -> Group {
        let kinds = workflows::STEP_KINDS.map(|kind| {
            Button::new(kind).label(t(&format!("workflows.step.{kind}"))).on_click(cx.listener(
                move |this, _, window, cx| {
                    if this.model.add_step(kind) {
                        this.rebuild_steps(window, cx);
                    } else {
                        toast(t("workflows.error_steps"), window, cx);
                    }
                },
            ))
        });
        Group::new().child(
            Row::new("add-step", t("workflows.add_step"))
                .suffix(div().flex().flex_wrap().justify_end().gap(px(6.)).children(kinds)),
        )
    }

    /// Save, and for a saved workflow Test and Disable.
    fn actions(&self, cx: &Context<Self>) -> Group {
        let command = self.saved.as_ref().is_some_and(|draft| matches!(draft.trigger, Trigger::Command { .. }));
        let group = Group::new()
            .child(ButtonRow::new("save", t("workflows.save"), act(cx, Self::save)).suggested().disabled(self.saving));
        if self.id.is_none() {
            return group;
        }
        let group = if command {
            // A command runs where it is typed: the server cannot test it.
            group.child(note("test", t("workflows.error_test_command")))
        } else {
            // Test runs what is saved: not while the draft has unsaved changes.
            let changed = self.saved.as_ref() != Some(&self.model.draft);
            let test = ButtonRow::new("test", t("workflows.test"), act(cx, Self::test));
            group.child(test.disabled(changed || self.testing))
        };
        group.children(self.can_disable.then(|| {
            ButtonRow::new("disable", t("workflows.disable"), act(cx, Self::disable)).disabled(self.disabling)
        }))
    }

    /// The last runs of a saved workflow, newest first.
    fn runs(&self, cx: &Context<Self>) -> Group {
        let refresh = icon_button("refresh", IconName::RefreshCw, t("security.refresh"))
            .on_click(cx.listener(|this, _, window, cx| this.load_runs(window, cx)));
        let group = Group::titled(t("workflows.runs")).suffix(refresh);
        match &self.runs {
            None => group.child(note("loading", t("workflows.runs_loading"))),
            Some(Err(why)) => group.child(note("error", *why)),
            Some(Ok(runs)) if runs.is_empty() => group.child(note("empty", t("workflows.no_runs"))),
            Some(Ok(runs)) => group.children(runs.iter().map(|run| {
                Row::new(SharedString::from(run.id.clone()), workflows::run_text(run))
                    .subtitle(date_time(&run.created_at))
                    .title_lines(3)
            })),
        }
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let steps = &self.model.draft.steps;
        let empty = steps.is_empty().then(|| Group::titled(t("workflows.steps")).description(t("workflows.no_steps")));
        let saved = self.id.is_some().then(|| {
            let delete = ButtonRow::new("delete", t("workflows.delete"), act(cx, Self::ask_delete)).danger();
            [self.runs(cx), Group::new().child(delete.disabled(self.deleting))]
        });
        form::page()
            .child(self.general(cx))
            .child(self.trigger(cx))
            .children(empty)
            .children(steps.iter().enumerate().map(|(index, step)| self.step(index, step, cx)))
            .child(self.add_step(cx))
            .child(self.actions(cx))
            .children(saved.into_iter().flatten())
    }
}

type PickPerson = Rc<dyn Fn(&str, &mut Window, &mut App)>;

/// The people to add to a field, filtered by what is typed.
struct People {
    search: Entity<InputState>,
    /// Each with its id and "Name (@username)".
    people: Vec<(String, SharedString)>,
    pick: PickPerson,
}

fn matches(shown: &str, query: &str) -> bool {
    shown.to_lowercase().contains(&query.trim().to_lowercase())
}

impl Render for People {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.search.read(cx).value();
        let rows = self.people.iter().filter(|(_, shown)| matches(shown, &query)).map(|(id, shown)| {
            let (id, pick) = (id.clone(), self.pick.clone());
            div()
                .id(SharedString::from(id.clone()))
                .pressable(Role::Button)
                .aria_label(shown.clone())
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .text_size(fs(14.))
                .cursor_pointer()
                .hover(|row| row.bg(rgb(style::BORDER)))
                .on_click(move |_, window, cx| {
                    ui::close_popup(window, cx);
                    pick(&id, window, cx);
                })
                .child(readable(shown.clone()))
        });
        div()
            .w(px(300.))
            .p(px(6.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(Input::new(&self.search).aria_label(t("workflows.people_search")))
            .child(div().id("people").max_h(px(320.)).overflow_y_scroll().flex().flex_col().children(rows))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn rooms() -> Vec<RoomChoice> {
        ["a", "b"].map(|id| RoomChoice { id: id.into(), label: format!("# {id}") }).into()
    }

    fn ids(current: &str, trigger: bool) -> Vec<String> {
        room_options(&rooms(), current, trigger, |id| format!("? {id}")).into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn a_room_not_chosen_yet_is_offered_only_until_one_is() {
        assert_eq!(ids("", true), ["", TRIGGER_ROOM, "a", "b"]);
        assert_eq!(ids("a", false), ["a", "b"]);
    }

    #[test]
    fn a_room_i_do_not_see_stays_the_one_chosen() {
        assert_eq!(room_options(&rooms(), "gone", false, |id| format!("? {id}"))[2].1, "? gone");
        assert_eq!(ids(TRIGGER_ROOM, false).last().map(String::as_str), Some(TRIGGER_ROOM));
    }

    #[test]
    fn people_are_found_by_name_or_username_in_any_case() {
        assert!(matches("Béa Martin (@bea)", " BÉA "));
        assert!(matches("Béa Martin (@bea)", "@bea"));
        assert!(matches("Béa Martin (@bea)", ""));
        assert!(!matches("Béa Martin (@bea)", "carl"));
    }
}
