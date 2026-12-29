//! Workflows (RFC 0004, `docs/protocol/WORKFLOWS.md`): my workflows, each a
//! trigger and steps acting through one of my bots, with a simple editor
//! (no canvas), its run history, and a webhook URL shown once, in a dialog,
//! and never kept.

mod editor;
mod model;

use rv_core::native::Error;
use rv_core::native::bots::Bot;
use rv_core::native::workflows::{self, Workflow};
use rv_desktop::i18n::tf;

use super::*;
use crate::assets::icon;
use crate::form::{ButtonRow, Row, note};
use crate::ui::icon_button;
use crate::widgets;

fn error_text(error: &Error) -> &'static str {
    t(workflows::failure_key(error))
}

/// My workflows, then "Create a workflow" when I may.
struct Workflows {
    host: Host,
    session: Arc<NativeSession>,
    /// The security category has a recent sign-in to offer.
    security: bool,
    /// None while they load.
    mine: Option<Result<Vec<Workflow>, &'static str>>,
    can_create: bool,
    /// My bots that work: the editor's bot picker.
    bots: Vec<Bot>,
}

pub(super) fn page(
    host: &Host,
    session: Arc<NativeSession>,
    security: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let host = host.clone();
    let page = cx.new(|_| Workflows { host, session, security, mine: None, can_create: false, bots: Vec::new() });
    page.update(cx, |page, cx| page.reload(window, cx));
    page.into()
}

/// The commands the composer offers in the room shown follow the workflows.
fn commands_changed(session: &Arc<NativeSession>, cx: &mut App) {
    let Some(chat) = crate::window::chat(cx) else { return };
    chat.update(cx, |chat, cx| {
        let shown = chat.chat.as_ref().and_then(|chat| chat.native()).is_some_and(|shown| Arc::ptr_eq(shown, session));
        let Some(rid) = chat.current.as_ref().map(|room| room.rid.clone()).filter(|_| shown) else { return };
        chat.composer.update(cx, |composer, cx| composer.load_native_commands(session, &rid, cx));
        if let Some(thread) = &chat.thread {
            let composer = thread.read(cx).composer.clone();
            composer.update(cx, |composer, cx| composer.load_native_commands(session, &rid, cx));
        }
    });
}

impl Workflows {
    /// Reads my workflows, my bots and whether I may create a workflow again.
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mine = None;
        cx.notify();
        let s = self.session.clone();
        let this = cx.weak_entity();
        self.host.work(
            async move {
                let mine = s.workflows().await;
                let can = s.can_create_workflow().await.unwrap_or(false);
                let bots = s.bots().await.unwrap_or_default();
                (mine, can, bots)
            },
            move |(mine, can, bots), _, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.mine = Some(mine.map_err(|error| error_text(&error)));
                    this.can_create = can;
                    this.bots = bots.into_iter().filter(|bot| !bot.disabled).collect();
                    cx.notify();
                });
            },
            window,
            cx,
        );
    }

    fn row(&self, workflow: &Workflow, cx: &Context<Self>) -> Row {
        let room = |id: &str| self.session.workflow_room_label(id);
        let summary = workflows::trigger_summary(&workflow.trigger, &room);
        let run = workflow.last_run.as_ref().map_or_else(
            || t("workflows.never_run").to_owned(),
            |run| tf("workflows.last_run", &[("run", &workflows::run_text(run))]),
        );
        let state = if workflow.enabled {
            widgets::badge(t("workflows.on"), "workflow-on")
        } else {
            widgets::badge(t("workflows.off"), "deactivated")
        };
        let shown = workflow.clone();
        Row::new(SharedString::from(workflow.id.clone()), workflow.name.clone())
            .subtitle(format!("{summary}\n{run}"))
            .suffix(state)
            .suffix(icon(IconName::ChevronRight).size(px(16.)))
            .on_click(act(cx, move |this, window, cx| this.edit(Some(shown.clone()), window, cx)))
    }
}

impl Render for Workflows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows: Vec<AnyElement> = match &self.mine {
            None => vec![note("loading", t("workflows.loading")).into_any_element()],
            Some(Err(why)) => vec![note("error", *why).into_any_element()],
            Some(Ok(mine)) if mine.is_empty() => vec![note("empty", t("workflows.empty")).into_any_element()],
            Some(Ok(mine)) => mine.iter().map(|workflow| self.row(workflow, cx).into_any_element()).collect(),
        };
        let last = self.mine.is_some().then(|| {
            if !self.can_create {
                note("closed", t("workflows.closed")).into_any_element()
            } else if self.bots.is_empty() {
                note("no-bot", t("workflows.no_bot")).into_any_element()
            } else {
                let create = act(cx, |this, window, cx| this.edit(None, window, cx));
                ButtonRow::new("create", t("workflows.create"), create).start_icon(IconName::Plus).into_any_element()
            }
        });
        form::page().child(
            Group::titled(t("workflows.title"))
                .description(t("workflows.intro"))
                .suffix(
                    icon_button("refresh", IconName::RefreshCw, t("security.refresh"))
                        .on_click(cx.listener(|this, _, window, cx| this.reload(window, cx))),
                )
                .children(rows)
                .children(last),
        )
    }
}
