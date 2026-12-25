//! What the settings and the administration are made of: a large dialog with
//! categories on the left and the chosen one's page on the right, and the rows
//! of those pages (switch, choice, text, number, button, expander) in groups.

use std::future::Future;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::dialog::{Cancel, DialogId};
use gpui_kit::component::input::{Enter, Input, InputState, NumberInput, Textarea, TextareaState};
use gpui_kit::component::label::Label;
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, IndexPath, Sizable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use rv_desktop::i18n::t;
use rv_desktop::on_tokio;

use crate::assets::icon;
use crate::style::{self, fs};
use crate::ui::{icon_button, tip, toast};

const MAX_SIZE: (f32, f32) = (1100., 800.);
const MIN_SIZE: (f32, f32) = (360., 360.);
/// Below this width the categories and the page share one pane.
const COLLAPSE_BELOW: f32 = 640.;
const HEADER: f32 = 46.;

pub type Run = Rc<dyn Fn(&mut Window, &mut App)>;
type Build = Box<dyn FnOnce(&Host, &mut Window, &mut App) -> AnyView>;
type FooterRun = Rc<dyn Fn(&Host, &mut Window, &mut App)>;

struct Entry {
    id: SharedString,
    icon: IconName,
    title: SharedString,
    badge: Option<SharedString>,
    build: Option<Build>,
    page: Option<AnyView>,
    scroll: ScrollHandle,
}

struct Footer {
    id: SharedString,
    icon: IconName,
    title: SharedString,
    danger: bool,
    shown: bool,
    run: FooterRun,
}

struct Subpage {
    id: PageId,
    title: SharedString,
    page: AnyView,
    scroll: ScrollHandle,
}

/// A subpage pushed over a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageId(u64);

/// The dialog being built. The first category shows unless `present` names another.
pub struct Sidebar {
    title: SharedString,
    entries: Vec<Entry>,
    footer: Vec<Footer>,
}

impl Sidebar {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Sidebar { title: title.into(), entries: Vec::new(), footer: Vec::new() }
    }

    /// A category whose page is built the first time it is shown.
    pub fn add(
        &mut self,
        id: impl Into<SharedString>,
        icon: IconName,
        title: impl Into<SharedString>,
        build: impl FnOnce(&Host, &mut Window, &mut App) -> AnyView + 'static,
    ) {
        self.entries.push(Entry {
            id: id.into(),
            icon,
            title: title.into(),
            badge: None,
            build: Some(Box::new(build)),
            page: None,
            scroll: ScrollHandle::new(),
        });
    }

    /// A button under the categories, hidden until `Host::show_footer` when not `shown`.
    pub fn footer(
        &mut self,
        id: impl Into<SharedString>,
        icon: IconName,
        title: impl Into<SharedString>,
        danger: bool,
        shown: bool,
        run: impl Fn(&Host, &mut Window, &mut App) + 'static,
    ) {
        self.footer.push(Footer { id: id.into(), icon, title: title.into(), danger, shown, run: Rc::new(run) });
    }

    pub fn present(self, select: Option<&str>, window: &mut Window, cx: &mut App) -> Host {
        let first = select.map(SharedString::new).or_else(|| self.entries.first().map(|e| e.id.clone()));
        let shell = cx.new(|cx| Shell {
            focus: cx.focus_handle(),
            focused: None,
            title: self.title,
            entries: self.entries,
            footer: self.footer,
            selected: SharedString::default(),
            stack: Vec::new(),
            pushed: 0,
            content: false,
            dialog: None,
        });
        let host = Host { shell: shell.downgrade() };
        if let Some(first) = first {
            host.select(&first, window, cx);
        }
        shell.update(cx, |shell, _| shell.content = select.is_some());
        let view = shell.clone();
        let id = window.open_dialog(cx, move |dialog, window, _| {
            let (width, height) = measure(window.viewport_size());
            dialog
                .p(px(0.))
                .w(px(width))
                .h(px(height))
                .centered()
                .close_button(false)
                .overlay_closable(true)
                .on_ok(|_, _, _| false)
                .child(view.clone())
        });
        shell.update(cx, |shell, _| shell.dialog = Some(id));
        host
    }
}

/// About 85 % of the window, between the smallest size the dialog works at and
/// the largest that stays readable.
fn measure(window: Size<Pixels>) -> (f32, f32) {
    let fit = |size: Pixels, min: f32, max: f32| (f32::from(size) * 0.85).round().clamp(min, max);
    (fit(window.width, MIN_SIZE.0, MAX_SIZE.0), fit(window.height, MIN_SIZE.1, MAX_SIZE.1))
}

fn categories_width(dialog: f32) -> f32 {
    (dialog * 0.25).clamp(220., 280.)
}

/// How wide a page of the dialog is.
pub fn page_width(window: &Window) -> f32 {
    let (width, _) = measure(window.viewport_size());
    if width < COLLAPSE_BELOW { width } else { width - categories_width(width) }
}

/// What a page may ask of the dialog holding it. It does not keep it alive.
#[derive(Clone)]
pub struct Host {
    shell: WeakEntity<Shell>,
}

impl Host {
    pub fn alive(&self) -> bool {
        self.shell.upgrade().is_some()
    }

    /// Runs `done` on the main thread with the future's answer, unless the
    /// dialog was closed meanwhile. The page that asked may be gone.
    pub fn work<F, R>(
        &self,
        future: F,
        done: impl FnOnce(R, &mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) where
        F: Future<Output = R> + Send + 'static,
        R: Send + 'static,
    {
        let host = self.clone();
        window
            .spawn(cx, async move |cx| {
                let answer = on_tokio(future).await;
                let _ = cx.update(|window, cx| {
                    if host.alive() {
                        done(answer, window, cx);
                    }
                });
            })
            .detach();
    }

    /// Runs a write, and says `failed` when it does not go through.
    pub fn save<F, R, E>(&self, future: F, failed: &'static str, window: &Window, cx: &App)
    where
        F: Future<Output = Result<R, E>> + Send + 'static,
        R: Send + 'static,
        E: Send + 'static,
    {
        self.work(
            future,
            move |done, window, cx| {
                if done.is_err() {
                    toast(t(failed), window, cx);
                }
            },
            window,
            cx,
        );
    }

    /// One file the user picks, handed over if the dialog is still there.
    pub fn pick_file(
        &self,
        prompt: &str,
        done: impl FnOnce(PathBuf, &mut Window, &mut App) + 'static,
        window: &Window,
        cx: &App,
    ) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.to_owned().into()),
        });
        let host = self.clone();
        window
            .spawn(cx, async move |cx| {
                let paths = match picked.await {
                    Ok(Ok(paths)) => paths,
                    Ok(Err(error)) => {
                        eprintln!("No file picker: {error}");
                        None
                    }
                    Err(_) => None,
                };
                let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else { return };
                let _ = cx.update(|window, cx| {
                    if host.alive() {
                        done(path, window, cx);
                    }
                });
            })
            .detach();
    }

    /// Opens a subpage over the category, with a back button.
    pub fn push(&self, title: impl Into<SharedString>, page: impl Into<AnyView>, cx: &mut App) -> PageId {
        let (title, page) = (title.into(), page.into());
        self.shell
            .update(cx, |shell, cx| {
                shell.pushed += 1;
                let id = PageId(shell.pushed);
                shell.stack.push(Subpage { id, title, page, scroll: ScrollHandle::new() });
                cx.notify();
                id
            })
            .unwrap_or(PageId(0))
    }

    pub fn pop(&self, cx: &mut App) {
        let _ = self.shell.update(cx, |shell, cx| {
            shell.stack.pop();
            cx.notify();
        });
    }

    /// Back from `page` only if it is still the one shown: an action that ends
    /// after the user moved on leaves their page alone.
    pub fn pop_if(&self, page: PageId, cx: &mut App) {
        let _ = self.shell.update(cx, |shell, cx| {
            if shell.stack.last().is_some_and(|top| top.id == page) {
                shell.stack.pop();
                cx.notify();
            }
        });
    }

    /// Shows a category, as a click on it would. Its page is built with no
    /// borrow of the dialog held: it may ask for another category.
    pub fn select(&self, id: &str, window: &mut Window, cx: &mut App) {
        let Some(shell) = self.shell.upgrade() else { return };
        let build = shell.update(cx, |shell, cx| {
            let entry = shell.entries.iter_mut().find(|e| e.id == id)?;
            shell.selected = entry.id.clone();
            shell.stack.clear();
            shell.content = true;
            cx.notify();
            entry.build.take()
        });
        if let Some(build) = build {
            let page = build(self, window, cx);
            shell.update(cx, |shell, _| {
                if let Some(entry) = shell.entries.iter_mut().find(|e| e.id == id) {
                    entry.page = Some(page);
                }
            });
        }
    }

    /// A count beside a category; `None` hides it.
    pub fn set_badge(&self, id: &str, text: Option<String>, cx: &mut App) {
        let _ = self.shell.update(cx, |shell, cx| {
            if let Some(entry) = shell.entries.iter_mut().find(|e| e.id == id) {
                entry.badge = text.map(Into::into);
                cx.notify();
            }
        });
    }

    pub fn show_footer(&self, id: &str, shown: bool, cx: &mut App) {
        let _ = self.shell.update(cx, |shell, cx| {
            if let Some(footer) = shell.footer.iter_mut().find(|f| f.id == id) {
                footer.shown = shown;
                cx.notify();
            }
        });
    }

    pub fn close(&self, window: &mut Window, cx: &mut App) {
        let id = self.shell.upgrade().and_then(|shell| shell.read(cx).dialog);
        if let Some(id) = id {
            window.close_dialog_by_id(id, cx);
        }
    }
}

pub struct Shell {
    /// Holds the keyboard when nothing on the page does, so that Escape goes back
    /// from a subpage before it closes the dialog.
    focus: FocusHandle,
    /// The subpage the keyboard was last brought to.
    focused: Option<PageId>,
    title: SharedString,
    entries: Vec<Entry>,
    footer: Vec<Footer>,
    selected: SharedString,
    stack: Vec<Subpage>,
    pushed: u64,
    /// In a narrow dialog, the page rather than the categories.
    content: bool,
    dialog: Option<DialogId>,
}

impl Shell {
    fn sidebar(&self, narrow: bool, host: &Host) -> impl IntoElement {
        let categories = self.entries.iter().map(|entry| {
            let (host, id) = (host.clone(), entry.id.clone());
            let selected = !narrow && entry.id == self.selected;
            side_row(entry.id.clone(), entry.icon, entry.title.clone(), Role::Tab)
                .aria_selected(selected)
                .when(selected, |row| row.bg(style::alpha(0xFFFFFF, 0.12)))
                .children(entry.badge.clone().map(|text| {
                    div()
                        .flex_none()
                        .px(px(7.))
                        .rounded_full()
                        .bg(rgb(style::PINK))
                        .text_color(rgb(style::INK))
                        .text_size(fs(12.))
                        .font_weight(style::BLACK)
                        .child(text)
                }))
                .on_click(move |_, window, cx| host.select(&id, window, cx))
        });
        let footer = self.footer.iter().filter(|f| f.shown).map(|footer| {
            let (host, run) = (host.clone(), footer.run.clone());
            side_row(footer.id.clone(), footer.icon, footer.title.clone(), Role::Button)
                .font_weight(style::BOLD)
                .when(footer.danger, |row| row.text_color(rgb(style::DANGER)))
                .on_click(move |_, window, cx| run(&host, window, cx))
        });
        div()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(style::SIDEBAR))
            .rounded_l(px(15.))
            .child(header(self.title.clone()).when(narrow, |bar| bar.child(close_button(host))))
            .child(
                div()
                    .id("categories")
                    .role(Role::TabList)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.))
                    .py(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(categories),
            )
            .child(div().flex_none().p(px(12.)).flex().flex_col().gap(px(2.)).children(footer))
    }

    fn page(&self, narrow: bool, host: &Host) -> impl IntoElement {
        let entry = self.entries.iter().find(|e| e.id == self.selected);
        let (title, page, scroll) = match self.stack.last() {
            Some(top) => (top.title.clone(), Some(top.page.clone()), top.scroll.clone()),
            None => match entry {
                Some(entry) => (entry.title.clone(), entry.page.clone(), entry.scroll.clone()),
                None => (self.title.clone(), None, ScrollHandle::new()),
            },
        };
        let key: SharedString = match self.stack.last() {
            Some(top) => format!("subpage-{}", top.id.0).into(),
            None => format!("page-{}", self.selected).into(),
        };
        let back = narrow || !self.stack.is_empty();
        let h = host.clone();
        div()
            .h_full()
            .flex()
            .flex_col()
            .child(
                header(title)
                    .when(back, |bar| {
                        bar.child(
                            div().absolute().left(px(10.)).top(px(9.)).child(
                                icon_button("back", IconName::ChevronLeft, t("nav.back"))
                                    .on_click(move |_, _, cx| h.back(cx)),
                            ),
                        )
                    })
                    .child(close_button(host)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id(key)
                            .role(Role::TabPanel)
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .children(page),
                    )
                    .vertical_scrollbar(&scroll),
            )
    }
}

impl Host {
    fn back(&self, cx: &mut App) {
        let _ = self.shell.update(cx, |shell, cx| {
            if shell.stack.pop().is_none() {
                shell.content = false;
            }
            cx.notify();
        });
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (width, height) = measure(window.viewport_size());
        let narrow = width < COLLAPSE_BELOW;
        let host = Host { shell: cx.entity().downgrade() };
        let back = host.clone();
        let top = self.stack.last().map(|top| top.id);
        if top != self.focused {
            self.focused = top;
            let focus = self.focus.clone();
            window.on_next_frame(move |window, cx| {
                if !focus.contains_focused(window, cx) {
                    window.focus(&focus, cx);
                }
            });
        }
        let deeper = !self.stack.is_empty() || (narrow && self.content);
        div()
            .track_focus(&self.focus)
            .on_action(move |_: &Cancel, _, cx| if deeper { back.back(cx) } else { cx.propagate() })
            .h(px(height - 2.))
            .w_full()
            .flex()
            .rounded(px(15.))
            .overflow_hidden()
            .font_family(style::SANS)
            .text_color(rgb(style::TITLE))
            .text_size(fs(14.))
            .when(!narrow || !self.content, |body| {
                body.child(
                    div()
                        .h_full()
                        .map(
                            |side| {
                                if narrow { side.w_full() } else { side.flex_none().w(px(categories_width(width))) }
                            },
                        )
                        .child(self.sidebar(narrow, &host)),
                )
            })
            .when(!narrow || self.content, |body| {
                body.child(div().h_full().flex_1().min_w_0().child(self.page(narrow, &host)))
            })
    }
}

fn header(title: SharedString) -> Div {
    div()
        .relative()
        .flex_none()
        .h(px(HEADER))
        .px(px(48.))
        .flex()
        .items_center()
        .justify_center()
        .font_weight(style::BOLD)
        .child(div().min_w_0().truncate().child(title))
}

fn close_button(host: &Host) -> impl IntoElement {
    let host = host.clone();
    div()
        .id("close")
        .role(Role::Button)
        .aria_label(t("export.close"))
        .tab_index(0)
        .absolute()
        .right(px(10.))
        .top(px(11.))
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(style::alpha(0xFFFFFF, 0.1))
        .cursor_pointer()
        .hover(|b| b.bg(style::alpha(0xFFFFFF, 0.18)))
        .focus_visible(|b| b.border_2().border_color(rgb(style::CYAN)))
        .child(icon(IconName::X).size(px(14.)))
        .on_click(move |_, window, cx| host.close(window, cx))
}

fn side_row(id: SharedString, name: IconName, title: SharedString, role: Role) -> Stateful<Div> {
    div()
        .id(id)
        .role(role)
        .aria_label(title.clone())
        .tab_index(0)
        .flex_none()
        .min_h(px(37.))
        .px(px(14.))
        .py(px(6.))
        .flex()
        .items_center()
        .gap(px(12.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|row| row.bg(style::alpha(0xFFFFFF, 0.07)))
        .focus_visible(|row| row.border_1().border_color(rgb(style::CYAN)))
        .child(icon(name).size(px(16.)))
        .child(div().flex_1().min_w_0().child(title))
}

/// The column a page's groups stand in.
pub fn page() -> Div {
    div().w_full().max_w(px(600.)).mx_auto().px(px(20.)).py(px(24.)).flex().flex_col().gap(px(26.))
}

/// Rows under a title, in one card.
#[derive(IntoElement, Default)]
pub struct Group {
    title: Option<SharedString>,
    description: Option<SharedString>,
    suffix: Option<AnyElement>,
    disabled: bool,
    rows: Vec<AnyElement>,
}

impl Group {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn titled(title: impl Into<SharedString>) -> Self {
        Group { title: Some(title.into()), ..Self::default() }
    }

    pub fn description(mut self, text: impl Into<SharedString>) -> Self {
        self.description = Some(text.into());
        self
    }

    /// At the end of the title's line: add, refresh.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }

    /// Dims the whole group; its rows are told by the page.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl ParentElement for Group {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for Group {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let headed = self.title.is_some() || self.description.is_some() || self.suffix.is_some();
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .when(self.disabled, |group| group.opacity(0.5))
            .when(headed, |group| {
                group.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .children(self.title.map(|title| div().font_weight(style::BOLD).child(title)))
                                .children(
                                    self.description
                                        .map(|text| div().text_size(fs(13.)).text_color(rgb(style::MUTED)).child(text)),
                                ),
                        )
                        .children(self.suffix),
                )
            })
            .when(!self.rows.is_empty(), |group| {
                group.child(div().rounded(px(12.)).bg(rgb(style::CARD)).overflow_hidden().flex().flex_col().children(
                    self.rows.into_iter().enumerate().map(|(at, row)| {
                        div().when(at > 0, |holder| holder.border_t_1().border_color(rgb(style::WINDOW))).child(row)
                    }),
                ))
            })
    }
}

/// A title with a line under it, things before and after it, and maybe a click.
#[derive(IntoElement)]
pub struct Row {
    id: ElementId,
    title: SharedString,
    subtitle: Option<SharedString>,
    lines: Option<usize>,
    selectable: bool,
    prefix: Option<AnyElement>,
    suffix: Vec<AnyElement>,
    disabled: bool,
    danger: bool,
    wraps: bool,
    run: Option<Run>,
}

impl Row {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Row {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            lines: None,
            selectable: false,
            prefix: None,
            suffix: Vec::new(),
            disabled: false,
            danger: false,
            wraps: false,
            run: None,
        }
    }

    pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
        self.subtitle = Some(text.into()).filter(|text: &SharedString| !text.is_empty());
        self
    }

    /// The title takes at most `lines` lines.
    pub fn title_lines(mut self, lines: usize) -> Self {
        self.lines = Some(lines);
        self
    }

    /// The line under the title can be selected and copied.
    pub fn selectable(mut self) -> Self {
        self.selectable = true;
        self
    }

    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix = Some(prefix.into_any_element());
        self
    }

    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix.push(suffix.into_any_element());
        self
    }

    /// What is at the end goes under the text when it would leave it too little room.
    pub fn wraps(mut self) -> Self {
        self.wraps = true;
        self
    }

    /// A value at the end of the row.
    pub fn value(self, text: impl Into<SharedString>) -> Self {
        self.suffix(div().text_color(rgb(style::NAME)).child(text.into()))
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn on_click(mut self, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.run = Some(Rc::new(run));
        self
    }
}

fn frame(id: ElementId) -> Stateful<Div> {
    div().id(id).w_full().min_h(px(52.)).px(px(14.)).py(px(8.)).flex().items_center().gap(px(12.))
}

fn words(title: impl IntoElement, subtitle: Option<SharedString>, selectable: bool) -> Div {
    div().flex_1().min_w_0().flex().flex_col().gap(px(2.)).child(title).children(subtitle.map(|text| {
        let line = div().text_size(fs(12.5)).text_color(rgb(style::MUTED));
        if selectable {
            line.child(Label::new(text).selectable(true).text_color(rgb(style::MUTED)))
        } else {
            line.child(text)
        }
    }))
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let label = self.title.clone();
        let title =
            div().when_some(self.lines, |title, lines| title.line_clamp(lines).text_ellipsis()).child(self.title);
        frame(self.id)
            .when(self.disabled, |row| row.opacity(0.5))
            .when(self.danger, |row| row.text_color(rgb(style::DANGER)))
            .children(self.prefix)
            .child(words(title, self.subtitle, self.selectable).when(self.wraps, |words| words.min_w(px(190.))))
            .map(|row| {
                if self.wraps {
                    let end = div().ml_auto().flex().items_center().gap(px(12.)).children(self.suffix);
                    row.flex_wrap().child(end)
                } else {
                    row.children(self.suffix)
                }
            })
            .when_some(self.run.filter(|_| !self.disabled), |row, run| {
                row.role(Role::Button)
                    .aria_label(label)
                    .tab_index(0)
                    .cursor_pointer()
                    .hover(|row| row.bg(rgb(style::RAISED)))
                    .focus_visible(|row| row.bg(rgb(style::RAISED)))
                    .on_click(move |_, window, cx| run(window, cx))
            })
    }
}

type Change = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// On or off. A click on its words flips it too.
#[derive(IntoElement)]
pub struct SwitchRow {
    id: ElementId,
    title: SharedString,
    subtitle: Option<SharedString>,
    on: bool,
    disabled: bool,
    change: Change,
}

impl SwitchRow {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        on: bool,
        change: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        SwitchRow { id: id.into(), title: title.into(), subtitle: None, on, disabled: false, change: Rc::new(change) }
    }

    pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
        self.subtitle = Some(text.into()).filter(|text: &SharedString| !text.is_empty());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for SwitchRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (on, change, again) = (self.on, self.change.clone(), self.change);
        frame(self.id)
            .when(self.disabled, |row| row.opacity(0.5))
            .child(
                words(self.title.clone(), self.subtitle, false)
                    .id("words")
                    .when(!self.disabled, |words| words.on_click(move |_, window, cx| change(&!on, window, cx))),
            )
            .child(
                Switch::new("switch")
                    .checked(on)
                    .disabled(self.disabled)
                    .accessibility_label(self.title)
                    .on_change(move |on, window, cx| again(on, window, cx)),
            )
    }
}

#[derive(Clone)]
struct Choice {
    label: SharedString,
    at: usize,
}

impl SelectItem for Choice {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &usize {
        &self.at
    }
}

type Pick = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

struct ChoiceState {
    select: Entity<SelectState<SearchableVec<Choice>>>,
    labels: Vec<SharedString>,
    shown: usize,
    pick: Pick,
    _picked: Subscription,
}

/// One of a list, for a place that is not a row. `selected` is what the page
/// holds: a choice it refuses goes back once the page is drawn again.
#[derive(IntoElement)]
pub struct Picker {
    id: ElementId,
    title: SharedString,
    labels: Vec<SharedString>,
    selected: usize,
    disabled: bool,
    search: bool,
    pick: Pick,
}

impl Picker {
    pub fn new<L: Into<SharedString>>(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        labels: impl IntoIterator<Item = L>,
        selected: usize,
        pick: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Picker {
            id: id.into(),
            title: title.into(),
            labels: labels.into_iter().map(Into::into).collect(),
            selected,
            disabled: false,
            search: false,
            pick: Rc::new(pick),
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The list can be filtered by typing.
    pub fn search(mut self) -> Self {
        self.search = true;
        self
    }
}

fn choices(labels: &[SharedString]) -> SearchableVec<Choice> {
    let all: Vec<Choice> = labels.iter().cloned().enumerate().map(|(at, label)| Choice { label, at }).collect();
    SearchableVec::new(all)
}

impl RenderOnce for Picker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (labels, selected, search) = (self.labels, self.selected, self.search);
        let row = IndexPath::default().row(selected);
        let (first, handler) = (labels.clone(), self.pick.clone());
        let state = window.use_keyed_state((self.id, "choice"), cx, move |window, cx| {
            let select = cx.new(|cx| SelectState::new(choices(&first), Some(row), window, cx).searchable(search));
            let picked = cx.subscribe_in(&select, window, |this: &mut ChoiceState, _, event, window, cx| {
                let SelectEvent::Confirm(Some(at)) = event else { return };
                if *at != this.shown {
                    this.shown = *at;
                    let (pick, at) = (this.pick.clone(), *at);
                    cx.notify();
                    window.defer(cx, move |window, cx| pick(&at, window, cx));
                }
            });
            ChoiceState { select, labels: first, shown: selected, pick: handler, _picked: picked }
        });
        state.update(cx, |state, cx| {
            state.pick = self.pick;
            let changed = state.labels != labels;
            if changed {
                state.labels = labels;
                let items = choices(&state.labels);
                state.select.update(cx, |select, cx| select.set_items(items, window, cx));
            }
            if changed || state.shown != selected {
                state.shown = selected;
                state.select.update(cx, |select, cx| select.set_selected_index(Some(row), window, cx));
            }
        });
        Select::new(&state.read(cx).select)
            .accessibility_label(self.title)
            .disabled(self.disabled)
            .appearance(false)
            .text_size(fs(14.))
            .text_right()
    }
}

/// A `Picker` at the end of a row.
#[derive(IntoElement)]
pub struct ChoiceRow {
    picker: Picker,
    subtitle: Option<SharedString>,
}

impl ChoiceRow {
    pub fn new<L: Into<SharedString>>(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        labels: impl IntoIterator<Item = L>,
        selected: usize,
        pick: impl Fn(&usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        ChoiceRow { picker: Picker::new(id, title, labels, selected, pick), subtitle: None }
    }

    pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
        self.subtitle = Some(text.into()).filter(|text: &SharedString| !text.is_empty());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.picker.disabled = disabled;
        self
    }

    pub fn search(mut self) -> Self {
        self.picker.search = true;
        self
    }
}

impl RenderOnce for ChoiceRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        frame(self.picker.id.clone())
            .when(self.picker.disabled, |row| row.opacity(0.5))
            .child(words(self.picker.title.clone(), self.subtitle, false))
            .child(div().flex_none().w(px(230.)).max_w(relative(0.55)).child(self.picker))
    }
}

/// A line of text under its caption. With `on_apply`, a button (or Enter)
/// applies what was typed once it differs from what is saved.
#[derive(IntoElement)]
pub struct TextRow {
    id: ElementId,
    title: SharedString,
    input: Entity<InputState>,
    masked: bool,
    disabled: bool,
    readonly: bool,
    hint: Option<SharedString>,
    prefix: Option<AnyElement>,
    suffix: Vec<AnyElement>,
    saved: Option<SharedString>,
    apply: Option<Run>,
}

impl TextRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, input: &Entity<InputState>) -> Self {
        TextRow {
            id: id.into(),
            title: title.into(),
            input: input.clone(),
            masked: false,
            disabled: false,
            readonly: false,
            hint: None,
            prefix: None,
            suffix: Vec::new(),
            saved: None,
            apply: None,
        }
    }

    /// The text can be copied, not changed; a tooltip says why.
    pub fn readonly(mut self, why: impl Into<SharedString>) -> Self {
        self.readonly = true;
        self.hint(why)
    }

    /// Said by a tooltip.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix = Some(prefix.into_any_element());
        self
    }

    /// A password, with a button to show it.
    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix.push(suffix.into_any_element());
        self
    }

    pub fn on_apply(mut self, saved: impl Into<SharedString>, apply: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.saved = Some(saved.into());
        self.apply = Some(Rc::new(apply));
        self
    }

    /// What Enter does in the field.
    pub fn on_enter(mut self, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.saved = None;
        self.apply = Some(Rc::new(run));
        self
    }
}

impl RenderOnce for TextRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let dirty = self.saved.as_ref().is_some_and(|saved| self.input.read(cx).value() != *saved);
        let ready = self.apply.clone().filter(|_| !self.disabled && (dirty || self.saved.is_none()));
        let input = self.input.clone();
        frame(self.id)
            .when(self.disabled, |row| row.opacity(0.5))
            .when(!self.disabled, |row| {
                row.cursor_text().on_click(move |_, window, cx| {
                    input.update(cx, |input, cx| input.focus(window, cx));
                })
            })
            .when_some(self.hint, |row, hint| row.tooltip(tip(hint)))
            .when_some(ready, |row, apply| row.on_action(move |_: &Enter, window, cx| apply(window, cx)))
            .children(self.prefix)
            .child(
                captioned(self.title.clone()).child(
                    Input::new(&self.input)
                        .appearance(false)
                        .small()
                        .text_size(fs(14.))
                        .px(px(0.))
                        .aria_label(self.title)
                        .disabled(self.disabled)
                        .readonly(self.readonly)
                        .when(self.masked, |input| input.mask_toggle()),
                ),
            )
            .when(dirty && !self.disabled, |row| {
                row.when_some(self.apply, |row, apply| {
                    row.child(
                        icon_button("apply", IconName::Check, t("settings.save"))
                            .on_click(move |_, window, cx| apply(window, cx)),
                    )
                })
            })
            .children(self.suffix)
    }
}

fn captioned(title: SharedString) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().text_size(fs(12.)).text_color(rgb(style::MUTED)).child(title))
}

/// Several lines of text under a caption.
#[derive(IntoElement)]
pub struct AreaRow {
    id: ElementId,
    title: SharedString,
    input: Entity<TextareaState>,
    disabled: bool,
    suffix: Option<AnyElement>,
}

impl AreaRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, input: &Entity<TextareaState>) -> Self {
        AreaRow { id: id.into(), title: title.into(), input: input.clone(), disabled: false, suffix: None }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix = Some(suffix.into_any_element());
        self
    }
}

impl RenderOnce for AreaRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        frame(self.id)
            .items_start()
            .when(self.disabled, |row| row.opacity(0.5))
            .child(
                // The kit gives the text ten pixels on each side.
                captioned(self.title.clone()).child(
                    div().mx(px(-10.)).child(
                        Textarea::new(&self.input)
                            .appearance(false)
                            .text_size(fs(14.))
                            .aria_label(self.title)
                            .disabled(self.disabled),
                    ),
                ),
            )
            .children(self.suffix)
    }
}

/// A whole number typed or stepped.
#[derive(IntoElement)]
pub struct NumberRow {
    id: ElementId,
    title: SharedString,
    subtitle: Option<SharedString>,
    input: Entity<InputState>,
    disabled: bool,
}

impl NumberRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, input: &Entity<InputState>) -> Self {
        NumberRow { id: id.into(), title: title.into(), subtitle: None, input: input.clone(), disabled: false }
    }

    pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
        self.subtitle = Some(text.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for NumberRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        frame(self.id)
            .when(self.disabled, |row| row.opacity(0.5))
            .child(words(self.title.clone(), self.subtitle, false))
            .child(number_field(&self.input, self.title, self.disabled).w(px(150.)))
    }
}

/// A number to type or step, for a place that is not a row.
pub fn number_field(input: &Entity<InputState>, title: impl Into<SharedString>, disabled: bool) -> Div {
    div().flex_none().child(NumberInput::new(input).accessibility_label(title).disabled(disabled))
}

/// The field of a `NumberRow`, kept within `range`.
pub fn number_input(value: i64, range: RangeInclusive<i64>, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(value.to_string())
            .min(*range.start() as f64)
            .max(*range.end() as f64)
            .step(1.)
    })
}

/// What a `NumberRow` holds, once within `range`.
pub fn number(input: &Entity<InputState>, range: RangeInclusive<i64>, cx: &App) -> Option<i64> {
    parse_number(&input.read(cx).value(), range)
}

fn parse_number(text: &str, range: RangeInclusive<i64>) -> Option<i64> {
    text.trim().parse().ok().filter(|value| range.contains(value))
}

/// A row that is one centred button.
#[derive(IntoElement)]
pub struct ButtonRow {
    id: ElementId,
    title: SharedString,
    start: Option<IconName>,
    end: Option<IconName>,
    kind: Kind,
    disabled: bool,
    run: Run,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Suggested,
    Danger,
}

impl ButtonRow {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        run: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        ButtonRow {
            id: id.into(),
            title: title.into(),
            start: None,
            end: None,
            kind: Kind::Plain,
            disabled: false,
            run: Rc::new(run),
        }
    }

    pub fn start_icon(mut self, name: IconName) -> Self {
        self.start = Some(name);
        self
    }

    pub fn end_icon(mut self, name: IconName) -> Self {
        self.end = Some(name);
        self
    }

    pub fn suggested(mut self) -> Self {
        self.kind = Kind::Suggested;
        self
    }

    pub fn danger(mut self) -> Self {
        self.kind = Kind::Danger;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for ButtonRow {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (ground, over, ink) = match self.kind {
            Kind::Plain => (None, style::RAISED, style::TITLE),
            Kind::Suggested => (Some(style::PINK), 0xFF7FB6, style::INK),
            Kind::Danger => (None, style::RAISED, style::DANGER),
        };
        let run = self.run;
        div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.title.clone())
            .w_full()
            .min_h(px(50.))
            .px(px(14.))
            .py(px(8.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .font_weight(style::BOLD)
            .text_color(rgb(ink))
            .when_some(ground, |row, ground| row.bg(rgb(ground)))
            .when(self.disabled, |row| row.opacity(0.5))
            .when(!self.disabled, |row| {
                row.tab_index(0)
                    .cursor_pointer()
                    .hover(move |row| row.bg(rgb(over)))
                    .focus_visible(move |row| row.bg(rgb(over)))
                    .on_click(move |_, window, cx| run(window, cx))
            })
            .children(self.start.map(|name| icon(name).size(px(16.))))
            .child(self.title)
            .children(self.end.map(|name| icon(name).size(px(16.))))
    }
}

/// A row that opens on more rows.
#[derive(IntoElement)]
pub struct ExpanderRow {
    id: ElementId,
    title: SharedString,
    subtitle: Option<SharedString>,
    prefix: Option<AnyElement>,
    suffix: Vec<AnyElement>,
    open: bool,
    disabled: bool,
    rows: Vec<AnyElement>,
}

impl ExpanderRow {
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        ExpanderRow {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            prefix: None,
            suffix: Vec::new(),
            open: false,
            disabled: false,
            rows: Vec::new(),
        }
    }

    pub fn subtitle(mut self, text: impl Into<SharedString>) -> Self {
        self.subtitle = Some(text.into()).filter(|text: &SharedString| !text.is_empty());
        self
    }

    /// Before the title; a click on it leaves the row as it is.
    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix = Some(prefix.into_any_element());
        self
    }

    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffix.push(suffix.into_any_element());
        self
    }

    /// Open the first time it is drawn.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl ParentElement for ExpanderRow {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.rows.extend(elements);
    }
}

impl RenderOnce for ExpanderRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let first = self.open;
        let state = window.use_keyed_state((self.id.clone(), "open"), cx, move |_, _| first);
        let opens = !self.rows.is_empty();
        let open = opens && *state.read(cx);
        let holder = |id: &'static str, content: Vec<AnyElement>| {
            div()
                .id(id)
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .on_click(|_, _, cx| cx.stop_propagation())
                .children(content)
        };
        div()
            .id(self.id)
            .w_full()
            .flex()
            .flex_col()
            .when(self.disabled, |row| row.opacity(0.5))
            .child(
                frame("header".into())
                    .aria_label(self.title.clone())
                    .when(opens, |row| {
                        row.role(Role::Button)
                            .aria_expanded(open)
                            .tab_index(0)
                            .cursor_pointer()
                            .hover(|row| row.bg(rgb(style::RAISED)))
                            .focus_visible(|row| row.bg(rgb(style::RAISED)))
                            .on_click(move |_, _, cx| {
                                state.update(cx, |open, cx| {
                                    *open = !*open;
                                    cx.notify();
                                })
                            })
                    })
                    .children(self.prefix.map(|prefix| holder("prefix", vec![prefix])))
                    .child(words(self.title, self.subtitle, false))
                    .when(!self.suffix.is_empty(), |row| row.child(holder("suffix", self.suffix)))
                    .when(opens, |row| {
                        row.child(icon(if open { IconName::ChevronUp } else { IconName::ChevronDown }).size(px(16.)))
                    }),
            )
            .when(open, |holder| {
                holder.children(
                    self.rows.into_iter().map(|row| div().border_t_1().border_color(rgb(style::WINDOW)).child(row)),
                )
            })
    }
}

/// A muted line in place of a list: loading, empty, an error.
pub fn note(id: impl Into<ElementId>, text: impl Into<SharedString>) -> impl IntoElement {
    div().text_color(rgb(style::MUTED)).child(Row::new(id, text))
}

/// A handler that updates `T`, for what hands over no event.
pub fn act<T: 'static>(
    cx: &Context<T>,
    run: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let this = cx.weak_entity();
    move |window, cx| {
        let _ = this.update(cx, |this, cx| run(this, window, cx));
    }
}

/// A flat text button at the end of a row.
pub fn flat_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id).ghost().compact().label(label).font_weight(style::BOLD)
}

/// Text to copy whole, in a fixed-width face, with its Copy button.
pub fn copyable(id: &'static str, text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .flex()
        .items_start()
        .gap(px(8.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .font_family(style::mono())
                .text_size(fs(13.))
                .child(Label::new(text.clone()).selectable(true)),
        )
        .child(copy_button(id, text))
}

/// Copies `text`, and says so.
pub fn copy_button(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Button {
    let text: SharedString = text.into();
    icon_button(id, IconName::Copy, t("actions.copy")).on_click(move |_, window, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()));
        toast(t("actions.copied"), window, cx);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_dialog_takes_most_of_the_window_within_its_bounds() {
        assert_eq!(measure(size(px(1000.), px(800.))), (850., 680.));
        assert_eq!(measure(size(px(3000.), px(2000.))), MAX_SIZE);
        assert_eq!(measure(size(px(200.), px(200.))), MIN_SIZE);
    }

    #[test]
    fn a_number_is_read_only_within_its_range() {
        assert_eq!(parse_number(" 12 ", 0..=20), Some(12));
        assert_eq!(parse_number("21", 0..=20), None);
        assert_eq!(parse_number("-1", 0..=20), None);
        assert_eq!(parse_number("x", 0..=20), None);
        assert_eq!(parse_number("", 0..=20), None);
    }
}
