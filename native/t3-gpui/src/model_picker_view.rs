//! The composer's model picker (web: `ProviderModelPicker.tsx`, `ModelPickerContent.tsx`,
//! `ModelPickerSidebar.tsx`, `ModelListRow.tsx`, `ComposerModelEffort.tsx`,
//! `ComposerPermissionsSection`): a provider rail, a searchable model list, the selected model's
//! effort column, and a footer with speed and permissions. Picking a model keeps the popup open
//! and moves to its effort levels; Escape or a press outside closes it.

use std::collections::HashSet;

use gpui_kit::component::input::Input;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme, Selectable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::i18n::{t, tc, tv};
use crate::model_picker::{self, Ctx, Instance, Item, Lock, Row, Tab};
use crate::model_traits::{self, Descriptor, Traits};
use crate::provider_icon::{self, ProviderIcon};
use crate::{T3App, ui};

/// The popup's list and effort column share one height (`h-86.5`), so a model with more
/// options never resizes it.
const BODY_HEIGHT: f32 = 346.;
const LIST_WIDTH: f32 = 360.;
const EFFORT_WIDTH: f32 = 192.;
const RAIL_WIDTH: f32 = 44.;

/// Where keyboard focus sits inside the open picker.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Focus {
    Search,
    Rail(usize),
    /// An effort-column row, by index among its enabled rows.
    Effort(usize),
}

/// The open picker's state; `None` on the app while it is closed.
pub(crate) struct PickerState {
    pub tab: Tab,
    expanded_legacy: HashSet<String>,
    expanded_sub: HashSet<String>,
    highlight: Option<String>,
    pub focus: Focus,
    pub permissions_open: bool,
    permission_preview: Option<&'static str>,
    option_menu: Option<String>,
    option_highlight: Option<String>,
    list_scroll: ScrollHandle,
    effort_scroll: ScrollHandle,
}

/// What the effort column's rows do, in order (`data-effort-row`).
#[derive(Clone, Debug, PartialEq)]
enum EffortRow {
    /// A level of the reasoning select, or On/Off of a reasoning toggle.
    Level { id: String, value: Value },
    /// Another select: opens its choices beside the column.
    Menu(String),
    /// Another two-state option.
    Switch(String),
}

/// The data the picker reads, owned so a `Ctx` can borrow it.
pub(crate) struct PickerData {
    pub instances: Vec<Instance>,
    pub active_instance: String,
    pub active_slug: String,
    pub favorites: Vec<(String, String)>,
    pub lock: Option<Lock>,
    /// The active provider, with this folder's models.
    pub provider: Option<crate::model::Provider>,
    pub selection: Value,
}

impl PickerData {
    pub fn ctx(&self) -> Ctx<'_> {
        Ctx {
            instances: &self.instances,
            active_instance: &self.active_instance,
            active_slug: &self.active_slug,
            favorites: &self.favorites,
            lock: self.lock.as_ref(),
            can_setup: true,
        }
    }

    pub fn active_item(&self) -> Option<&Item> {
        self.instances
            .iter()
            .find(|i| i.id == self.active_instance)?
            .options
            .iter()
            .find(|o| o.slug == self.active_slug)
    }
}

/// `runtimeModeConfig`: (mode, label, description, icon) in the web's order.
pub(crate) const RUNTIME_MODES: [(&str, &str, &str, &str); 4] = [
    (
        "approval-required",
        "Supervised",
        "Ask before commands and file changes.",
        "lock",
    ),
    (
        "auto-accept-edits",
        "Auto-accept edits",
        "Auto-approve edits, ask before other actions.",
        "pen-line",
    ),
    (
        "auto",
        "Auto",
        "Supported providers approve routine actions; others still ask.",
        "shield-check",
    ),
    (
        "full-access",
        "Full access",
        "Allow commands and edits without prompts.",
        "shield-off",
    ),
];

pub(crate) fn runtime_mode(mode: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    RUNTIME_MODES
        .into_iter()
        .find(|(m, ..)| *m == mode)
        .unwrap_or(RUNTIME_MODES[0])
}

/// Lets a styled element open a popover; the element draws its own open state.
#[derive(IntoElement)]
pub(crate) struct Trigger(pub Stateful<Div>);

impl Selectable for Trigger {
    fn selected(self, _: bool) -> Self {
        self
    }

    fn is_selected(&self) -> bool {
        false
    }
}

impl RenderOnce for Trigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.0
    }
}

/// `Badge variant="outline" size="sm"`.
fn outline_badge(label: String, cx: &App) -> Div {
    let c = cx.theme().colors;
    div()
        .flex_none()
        .px(px(4.))
        .h(px(18.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .border_1()
        .border_color(c.border)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c.muted_foreground)
        .child(label)
}

/// `EffortGlyph`: whole-pixel bars on the text baseline, filled up to the current level.
fn effort_glyph(count: usize, filled: usize, color: Hsla, hover: Hsla) -> Div {
    const HEIGHT: f32 = 14.;
    let max_bar = HEIGHT - 2.;
    h_flex()
        .flex_none()
        .h(px(HEIGHT))
        .pb(px(2.))
        .items_end()
        .gap(px(2.))
        .children(
            model_traits::bar_heights(count, max_bar)
                .into_iter()
                .enumerate()
                .map(move |(i, h)| {
                    div()
                        .w(px(2.))
                        .h(px(h))
                        .bg(if i < filled {
                            color
                        } else {
                            color.opacity(0.4)
                        })
                        .group_hover("model-trigger", move |s| {
                            s.bg(if i < filled {
                                hover
                            } else {
                                hover.opacity(0.4)
                            })
                        })
                }),
        )
}

/// `FastBolt`: one filled bolt for Fast. Ultrafast adds an outlined echo behind it, cut away
/// by the surface color.
fn fast_bolt(ultra: bool, surface: Hsla) -> AnyElement {
    if !ultra {
        return ui::icon("zap-fill").size(px(12.)).into_any_element();
    }
    div()
        .relative()
        .flex_none()
        .w(px(15.))
        .h(px(12.))
        .child(
            div()
                .absolute()
                .left(px(3.))
                .child(ui::icon("zap").size(px(12.))),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .child(ui::icon("zap-cut").size(px(12.)).text_color(surface)),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .child(ui::icon("zap-fill").size(px(12.))),
        )
        .into_any_element()
}

impl T3App {
    /// The folder the composer works in: the thread's worktree or project, or the draft's project.
    fn picker_cwd(&self) -> Option<String> {
        self.thread_cwd().or_else(|| {
            let project = self.draft_project.as_ref()?;
            self.shell()
                .projects
                .iter()
                .find(|p| &p.id == project)
                .map(|p| p.workspace_root.clone())
        })
    }

    /// Providers with this folder's model catalog where it has one (`resolveProvidersForCwd`).
    pub(crate) fn providers_for_cwd(&self) -> Vec<crate::model::Provider> {
        let cwd = self.picker_cwd();
        self.config()
            .providers
            .iter()
            .map(|p| with_cwd_models(p, cwd.as_deref()))
            .collect()
    }

    /// One provider with this folder's catalog; cheaper than `providers_for_cwd` per render.
    pub(crate) fn provider_for_cwd(&self, instance: &str) -> Option<crate::model::Provider> {
        let p = self
            .config()
            .providers
            .iter()
            .find(|p| p.instance_id == instance)?;
        Some(with_cwd_models(p, self.picker_cwd().as_deref()))
    }

    /// The composer's selection, its provider, and the model as the picker lists it.
    fn active_model(&self) -> (Value, Option<crate::model::Provider>, Option<Item>) {
        let selection = self.current_model().unwrap_or(Value::Null);
        let instance = selection["instanceId"].as_str().unwrap_or("");
        let model = selection["model"].as_str().unwrap_or("");
        let provider = self.provider_for_cwd(instance);
        let item = provider.as_ref().and_then(|p| {
            let slug = active_slug(p, model);
            Instance::new(p, self.config(), Some(model))
                .options
                .into_iter()
                .find(|o| o.slug == slug)
        });
        (selection, provider, item)
    }

    /// `deriveLockedProvider` for the open thread, unless it can hand off to another provider.
    fn model_lock(&self) -> Option<Lock> {
        if self.draft_project.is_some() {
            return None;
        }
        let thread = self
            .selected
            .as_ref()
            .and_then(|id| self.shell().threads.iter().find(|t| &t.id == id))?;
        let started = self.thread.has_runs() || thread.latest_user_message_at.is_some();
        if !started || self.thread.supports_provider_handoff() {
            return None;
        }
        let instance = self.thread.app_thread["providerInstanceId"]
            .as_str()
            .or(thread.model_selection["instanceId"].as_str())?
            .to_owned();
        let provider = self
            .config()
            .providers
            .iter()
            .find(|p| p.instance_id == instance);
        Some(Lock {
            driver: provider.map_or(instance.clone(), |p| p.driver.clone()),
            group: provider.and_then(|p| p.continuation["groupKey"].as_str().map(str::to_owned)),
        })
    }

    /// `makeModelDisabledReason`: a started thread without handoff keeps its provider instance.
    fn model_disabled_reason(&self, instance: &str) -> Option<String> {
        if self.draft_project.is_some() || !self.thread.has_runs() {
            return None;
        }
        let thread = self
            .selected
            .as_ref()
            .and_then(|id| self.shell().threads.iter().find(|t| &t.id == id))?;
        let current = self.thread.app_thread["providerInstanceId"]
            .as_str()
            .or(thread.model_selection["instanceId"].as_str())?;
        if current == instance || self.thread.supports_provider_handoff() {
            return None;
        }
        Some(tv(
            "{reason} Start a new thread to use this model.",
            &[(
                "reason",
                &t("This thread does not support switching providers after it has started."),
            )],
        ))
    }

    pub(crate) fn picker_data(&self) -> PickerData {
        let providers = self.providers_for_cwd();
        let selection = self.current_model().unwrap_or(Value::Null);
        let active_instance = selection["instanceId"].as_str().unwrap_or("").to_owned();
        let model = selection["model"].as_str().unwrap_or("").to_owned();
        let instances: Vec<Instance> = providers
            .iter()
            .map(|p| {
                let selected = (p.instance_id == active_instance).then_some(model.as_str());
                Instance::new(p, self.config(), selected)
            })
            .collect();
        let provider = providers
            .iter()
            .find(|p| p.instance_id == active_instance)
            .cloned();
        let active_slug = provider
            .as_ref()
            .map_or(model.clone(), |p| active_slug(p, &model));
        let favorites = self.config().settings["favorites"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                Some((
                    f["provider"].as_str()?.to_owned(),
                    f["model"].as_str()?.to_owned(),
                ))
            })
            .collect();
        PickerData {
            instances,
            active_instance,
            active_slug,
            favorites,
            lock: self.model_lock(),
            provider,
            selection,
        }
    }

    /// The selected model's traits, read against the composer's prompt.
    pub(crate) fn composer_traits(&self, cx: &App) -> Option<Traits> {
        let selection = self.current_model()?;
        let provider = self.provider_for_cwd(selection["instanceId"].as_str()?)?;
        let prompt = self.composer.read(cx).value().to_string();
        let reported = self.reported_model_selection();
        Some(Traits::new(
            &provider,
            &selection,
            &prompt,
            reported.as_ref(),
        ))
    }

    /// What the provider says the thread runs, for options the user never chose.
    fn reported_model_selection(&self) -> Option<Value> {
        if self.draft_project.is_some() {
            return None;
        }
        let reported = &self.thread.app_thread["reportedModelSelection"];
        reported.is_object().then(|| reported.clone())
    }

    pub(crate) fn toggle_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            self.close_model_picker(cx);
        } else {
            self.open_model_picker(window, cx);
        }
    }

    pub(crate) fn open_model_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() || self.current_model().is_none() {
            return;
        }
        let data = self.picker_data();
        let ctx = data.ctx();
        let tab = ctx.initial_tab();
        let active = data.active_item().cloned();
        let mut expanded_legacy = HashSet::new();
        let mut expanded_sub = HashSet::new();
        if let Some(item) = &active {
            if item.legacy && !ctx.is_favorite(&item.instance, &item.slug) {
                expanded_legacy.insert(item.instance.clone());
            }
            if let Some(sub) = &item.sub_provider {
                expanded_sub.insert(format!(
                    "sub-provider:{}:{}{sub}",
                    item.instance.len(),
                    item.instance
                ));
            }
        }
        self.picker_search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.picker = Some(PickerState {
            tab,
            expanded_legacy,
            expanded_sub,
            highlight: None,
            focus: Focus::Search,
            permissions_open: false,
            permission_preview: None,
            option_menu: None,
            option_highlight: None,
            list_scroll: ScrollHandle::new(),
            effort_scroll: ScrollHandle::new(),
        });
        self.reset_picker_highlight(cx);
        self.refresh_model_catalog(cx);
        self.refresh_tab_snapshot(cx);
        cx.notify();
    }

    pub(crate) fn close_model_picker(&mut self, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            cx.notify();
        }
    }

    /// Opens the picker with its effort column focused (`composer.effort`).
    pub(crate) fn open_picker_to_effort(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_model_picker(window, cx);
        self.focus_effort(true, cx);
    }

    /// Opens the picker's permissions menu (`composer.mode` while the chip is hidden).
    pub(crate) fn open_picker_to_permissions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_model_picker(window, cx);
        if let Some(p) = self.picker.as_mut() {
            p.permissions_open = true;
        }
        cx.notify();
    }

    /// Asks the server for newly released models whenever the picker opens.
    fn refresh_model_catalog(&mut self, cx: &mut Context<Self>) {
        if !self.config().model_catalog_refresh {
            return;
        }
        let Some(client) = self.client() else { return };
        cx.spawn(async move |_, _| {
            let payload = json!({ "modelCatalogOnly": true });
            let _ =
                crate::on_tokio(
                    async move { client.call("server.refreshProviders", payload).await },
                )
                .await;
        })
        .detach();
    }

    /// Keeps the open tab's catalog fresh for this folder (`useProviderWorkspaceSnapshotRefresh`).
    fn refresh_tab_snapshot(&mut self, cx: &mut Context<Self>) {
        let Some(Tab::Instance(instance)) = self.picker.as_ref().map(|p| p.tab.clone()) else {
            return;
        };
        let Some(cwd) = self.picker_cwd() else { return };
        let known = self.config().providers.iter().any(|p| {
            p.instance_id == instance
                && p.workspace_snapshots
                    .iter()
                    .any(|s| s["cwd"] == cwd.as_str())
        });
        if !known
            && self
                .requested_snapshots
                .insert(format!("{instance}\u{0}{cwd}"))
        {
            self.fetch_workspace_snapshot(instance, cwd, cx);
        }
    }

    /// The tab's folder scan is still running (`isProviderWorkspaceSnapshotScanning`).
    fn tab_scanning(&self, tab: &Tab) -> bool {
        let (Tab::Instance(instance), Some(cwd)) = (tab, self.picker_cwd()) else {
            return false;
        };
        let snapshot = self.config().providers.iter().find_map(|p| {
            (&p.instance_id == instance)
                .then(|| {
                    p.workspace_snapshots
                        .iter()
                        .find(|s| s["cwd"] == cwd.as_str())
                })
                .flatten()
        });
        match snapshot {
            Some(s) => s["modelsPending"] == true,
            None => self
                .requested_snapshots
                .contains(&format!("{instance}\u{0}{cwd}")),
        }
    }

    fn picker_query(&self, cx: &App) -> String {
        self.picker_search.read(cx).value().to_string()
    }

    fn picker_listing(&self, data: &PickerData, cx: &App) -> model_picker::Listing {
        let p = self.picker.as_ref().expect("picker open");
        data.ctx().listing(
            &p.tab,
            &self.picker_query(cx),
            &p.expanded_legacy,
            &p.expanded_sub,
        )
    }

    /// `autoHighlight`: the first row a key can act on.
    fn reset_picker_highlight(&mut self, cx: &App) {
        if self.picker.is_none() {
            return;
        }
        let data = self.picker_data();
        let listing = self.picker_listing(&data, cx);
        let first = listing
            .rows
            .iter()
            .find(|r| r.enabled(&|m| self.model_disabled_reason(&m.instance).is_some()))
            .map(Row::key);
        if let Some(p) = self.picker.as_mut() {
            p.highlight = first;
            p.list_scroll.scroll_to_item(0);
        }
    }

    pub(crate) fn on_picker_query(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.picker.as_mut() {
            p.focus = Focus::Search;
        }
        self.reset_picker_highlight(cx);
        cx.notify();
    }

    fn select_picker_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        p.tab = tab;
        p.focus = Focus::Search;
        self.picker_search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.reset_picker_highlight(cx);
        self.refresh_tab_snapshot(cx);
        cx.notify();
    }

    fn toggle_picker_section(&mut self, row: &Row, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        match row {
            Row::Legacy { instance, .. } => {
                if !p.expanded_legacy.remove(instance) {
                    p.expanded_legacy.insert(instance.clone());
                }
            }
            Row::Sub {
                key, reason: None, ..
            } => {
                if !p.expanded_sub.remove(key) {
                    p.expanded_sub.insert(key.clone());
                }
            }
            _ => return,
        }
        p.highlight = Some(row.key());
        cx.notify();
    }

    /// A row's click or Enter: picks a model, or opens or closes a section.
    fn activate_picker_row(&mut self, row: Row, cx: &mut Context<Self>) {
        match row {
            Row::Model(item) => {
                if self.choose_model(&item.instance, &item.slug, cx) {
                    self.focus_effort(false, cx);
                }
            }
            other => self.toggle_picker_section(&other, cx),
        }
    }

    /// `onProviderModelSelect`: the composer's (or thread's) next model. False when the pick
    /// does not apply.
    fn choose_model(&mut self, instance: &str, slug: &str, cx: &mut Context<Self>) -> bool {
        if self.model_disabled_reason(instance).is_some() {
            return false;
        }
        let Some(provider) = self.provider_for_cwd(instance) else {
            return false;
        };
        let current_model = self.current_model().unwrap_or(Value::Null);
        let listed = Some(Instance::new(
            &provider,
            self.config(),
            (current_model["instanceId"] == instance)
                .then(|| current_model["model"].as_str())
                .flatten(),
        ));
        let resolved = model_traits::resolve_selectable(&provider.driver, slug, &provider.models)
            .map(str::to_owned)
            .or_else(|| {
                listed
                    .as_ref()
                    .and_then(|i| i.options.iter().find(|o| o.slug == slug))
                    .map(|o| o.slug.clone())
            });
        let Some(model) = resolved else { return false };
        if let Some(lock) = self.model_lock() {
            if provider.driver != lock.driver {
                return false;
            }
            let group = provider.continuation["groupKey"].as_str();
            if lock.group.is_some() && group.is_some() && lock.group.as_deref() != group {
                return false;
            }
        }
        let current = self.current_model().unwrap_or(Value::Null);
        if current["instanceId"] == instance && current["model"] == model.as_str() {
            // Re-picking the shown model keeps its options and saves it again.
            if self.draft_project.is_none() {
                self.apply_model_selection(current, cx);
            }
            return true;
        }
        let sticky = self.prefs["stickyModelOptions"][instance][&model].clone();
        let thread_selection = self
            .selected
            .as_ref()
            .and_then(|id| self.shell().threads.iter().find(|t| &t.id == id))
            .map(|t| t.model_selection.clone())
            .unwrap_or(Value::Null);
        let options = if sticky.as_array().is_some_and(|o| !o.is_empty()) {
            sticky
        } else if thread_selection["instanceId"] == instance
            && thread_selection["model"] == model.as_str()
        {
            thread_selection["options"].clone()
        } else {
            Value::Null
        };
        let mut next = json!({ "instanceId": instance, "model": model });
        if options.as_array().is_some_and(|o| !o.is_empty()) {
            next["options"] = options;
        }
        self.apply_model_selection(next, cx);
        true
    }

    /// Sets the draft's or thread's model selection. A thread takes another instance only with
    /// the next message, which carries the pick (`useApplyThreadModelPick`).
    fn apply_model_selection(&mut self, selection: Value, cx: &mut Context<Self>) {
        if self.draft_project.is_some() {
            self.draft_model = Some(selection);
            return cx.notify();
        }
        let Some(thread_id) = self.selected.clone() else {
            return;
        };
        let env = self.env().map(|e| e.key.clone()).unwrap_or_default();
        let key = crate::composer::draft_key(&env, Some(&thread_id), None).unwrap_or_default();
        let thread_instance = self
            .shell()
            .threads
            .iter()
            .find(|t| t.id == thread_id)
            .map(|t| t.model_selection["instanceId"].clone())
            .unwrap_or(Value::Null);
        if selection["instanceId"] != thread_instance {
            self.pending_picks.insert(key, selection);
            return cx.notify();
        }
        self.pending_picks.remove(&key);
        self.dispatch(
            json!({ "type": "thread.model-selection.set", "threadId": thread_id, "modelSelection": selection }),
            cx,
        );
        cx.notify();
    }

    /// Writes new options for the selected model (and remembers them for that model).
    pub(crate) fn set_model_options(
        &mut self,
        options: Value,
        prompt: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(current) = self.current_model() else {
            return;
        };
        let (instance, model) = (
            current["instanceId"].as_str().unwrap_or("").to_owned(),
            current["model"].as_str().unwrap_or("").to_owned(),
        );
        let mut next = json!({ "instanceId": instance, "model": model });
        if options.as_array().is_some_and(|o| !o.is_empty()) {
            next["options"] = options.clone();
        }
        if !self.prefs["stickyModelOptions"].is_object() {
            self.prefs["stickyModelOptions"] = json!({});
        }
        if !self.prefs["stickyModelOptions"][&instance].is_object() {
            self.prefs["stickyModelOptions"][&instance] = json!({});
        }
        self.prefs["stickyModelOptions"][&instance][&model] = options;
        crate::settings::save_prefs(&self.prefs);
        if let Some(prompt) = prompt
            && prompt != self.composer.read(cx).value().as_ref()
        {
            self.composer
                .update(cx, |input, cx| input.set_value(prompt, window, cx));
        }
        self.apply_model_selection(next, cx);
    }

    /// `composer.increaseEffort` / `composer.decreaseEffort`.
    pub(crate) fn step_effort(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(traits) = self.composer_traits(cx) else {
            return false;
        };
        let prompt = self.composer.read(cx).value().to_string();
        let Some((prompt, options)) = traits.reasoning_step(&prompt, forward) else {
            return false;
        };
        self.set_model_options(options, Some(prompt), window, cx);
        true
    }

    /// Sends the desired favorite state, so two clients adding one do not cancel each other.
    fn toggle_favorite(&mut self, instance: String, slug: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let favorite = !self.config().settings["favorites"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|f| f["provider"] == instance.as_str() && f["model"] == slug.as_str());
        // Shown at once; the config stream confirms it.
        if let Some(env) = self.env_mut() {
            let settings = &mut env.config.settings;
            if !settings["favorites"].is_array() {
                settings["favorites"] = json!([]);
            }
            let list = settings["favorites"].as_array_mut().unwrap();
            list.retain(|f| !(f["provider"] == instance.as_str() && f["model"] == slug.as_str()));
            if favorite {
                list.push(json!({ "provider": instance, "model": slug }));
            }
        }
        cx.notify();
        let payload = json!({ "patch": { "setModelFavorites": [
            { "provider": instance, "model": slug, "favorite": favorite }] } });
        cx.spawn(async move |this, cx| {
            let result =
                crate::on_tokio(async move { client.call("server.updateSettings", payload).await })
                    .await;
            this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(settings)) if settings.is_object() => {
                        if let Some(env) = app.env_mut() {
                            env.config.settings = settings;
                        }
                    }
                    Ok(Ok(_)) => {}
                    _ => app.error = Some(t("Favorites not saved").into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The effort column's rows in order, for keys and focus.
    fn effort_rows(&self, cx: &App) -> Vec<EffortRow> {
        let Some(traits) = self.composer_traits(cx) else {
            return Vec::new();
        };
        if traits.model_unavailable {
            return Vec::new();
        }
        let columns = model_traits::columns(&traits);
        let locked = columns.effort.is_some_and(|e| {
            traits.primary().is_some_and(|p| p.id == e.id) && traits.ultrathink_in_body
        });
        let mut rows = Vec::new();
        if let Some(effort) = columns.effort
            && !locked
        {
            if effort.is_select() {
                rows.extend(effort.selectable().into_iter().map(|c| EffortRow::Level {
                    id: effort.id.clone(),
                    value: json!(c.id),
                }));
            } else {
                rows.extend([true, false].map(|v| EffortRow::Level {
                    id: effort.id.clone(),
                    value: json!(v),
                }));
            }
        }
        rows.extend(columns.others.iter().map(|d| {
            if d.is_select() {
                EffortRow::Menu(d.id.clone())
            } else {
                EffortRow::Switch(d.id.clone())
            }
        }));
        rows
    }

    /// Moves focus to the effort column: its selected level, else its first row.
    fn focus_effort(&mut self, any: bool, cx: &mut Context<Self>) {
        let rows = self.effort_rows(cx);
        let traits = self.composer_traits(cx);
        let selected = traits.as_ref().and_then(|traits| {
            rows.iter().position(|r| match r {
                EffortRow::Level { id, value } => traits
                    .descriptors
                    .iter()
                    .find(|d| &d.id == id)
                    .is_some_and(|d| match value {
                        Value::String(s) => &traits.select_value(d) == s,
                        Value::Bool(b) => d.bool_value() == Some(*b),
                        _ => false,
                    }),
                _ => false,
            })
        });
        let first_level = rows
            .iter()
            .position(|r| matches!(r, EffortRow::Level { .. }));
        let target = selected
            .or(first_level)
            .or_else(|| (any && !rows.is_empty()).then_some(0));
        if let (Some(p), Some(i)) = (self.picker.as_mut(), target) {
            p.focus = Focus::Effort(i);
            p.effort_scroll.scroll_to_item(i);
        }
        cx.notify();
    }

    fn pick_effort_row(&mut self, row: &EffortRow, window: &mut Window, cx: &mut Context<Self>) {
        let Some(traits) = self.composer_traits(cx) else {
            return;
        };
        match row {
            EffortRow::Level { id, value } => match value {
                Value::String(v) => self.pick_select(&traits, id, v, window, cx),
                Value::Bool(b) => {
                    let options = traits.boolean_change(id, *b);
                    self.set_model_options(options, None, window, cx);
                }
                _ => {}
            },
            EffortRow::Menu(id) => {
                if let Some(p) = self.picker.as_mut() {
                    let open = p.option_menu.as_deref() != Some(id);
                    p.option_menu = open.then(|| id.clone());
                    p.option_highlight = open
                        .then(|| {
                            traits
                                .descriptors
                                .iter()
                                .find(|d| &d.id == id)
                                .map(|d| traits.select_value(d))
                        })
                        .flatten();
                }
                cx.notify();
            }
            EffortRow::Switch(id) => {
                let on = traits
                    .descriptors
                    .iter()
                    .find(|d| &d.id == id)
                    .and_then(Descriptor::bool_value)
                    == Some(true);
                let options = traits.boolean_change(id, !on);
                self.set_model_options(options, None, window, cx);
            }
        }
    }

    fn pick_select(
        &mut self,
        traits: &Traits,
        id: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if traits.select_change(id, "", value).is_none() {
            return;
        }
        let prompt = self.composer.read(cx).value().to_string();
        if let Some((prompt, options)) = traits.select_change(id, &prompt, value) {
            self.set_model_options(options, Some(prompt), window, cx);
        }
    }

    fn set_runtime_mode_from_picker(&mut self, mode: &str, cx: &mut Context<Self>) {
        if let Some(p) = self.picker.as_mut() {
            p.permissions_open = false;
            p.permission_preview = None;
        }
        self.permissions_chip_open = false;
        let (runtime, _) = self.current_modes();
        if runtime != mode {
            self.set_runtime_mode(mode, cx);
        }
        cx.notify();
    }

    /// The jump shortcut labels for the first nine pickable models (`modelJumpLabelsByKey`).
    fn jump_targets(&self, listing: &model_picker::Listing) -> Vec<Item> {
        listing
            .visible
            .iter()
            .filter(|m| self.model_disabled_reason(&m.instance).is_none())
            .take(9)
            .cloned()
            .collect()
    }

    /// Keys while the picker is open; true when the picker used the key.
    pub(crate) fn picker_key(
        &mut self,
        e: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(picker) = self.picker.as_ref() else {
            return false;
        };
        let k = &e.keystroke;
        let m = &k.modifiers;
        let plain = !(m.platform || m.control || m.alt);
        let key = k.key.as_str();
        if picker.permissions_open {
            return self.permissions_key(key, plain, true, cx);
        }
        // An option's choices beside the column.
        if let Some(menu) = picker.option_menu.clone() {
            let Some(traits) = self.composer_traits(cx) else {
                return false;
            };
            let Some(d) = traits.descriptors.iter().find(|d| d.id == menu) else {
                return false;
            };
            let choices: Vec<String> = d.selectable().iter().map(|c| c.id.clone()).collect();
            let current = picker
                .option_highlight
                .clone()
                .unwrap_or_else(|| traits.select_value(d));
            let index = choices.iter().position(|c| *c == current).unwrap_or(0);
            match key {
                "up" | "down" if plain => {
                    let next = if key == "down" {
                        (index + 1).min(choices.len().saturating_sub(1))
                    } else {
                        index.saturating_sub(1)
                    };
                    if let Some(p) = self.picker.as_mut() {
                        p.option_highlight = choices.get(next).cloned();
                    }
                    cx.notify();
                    return true;
                }
                "enter" | "space" => {
                    if let Some(p) = self.picker.as_mut() {
                        p.option_menu = None;
                    }
                    if traits.select_value(d) != current {
                        self.pick_select(&traits, &menu, &current, window, cx);
                    }
                    cx.notify();
                    return true;
                }
                "left" | "escape" => {
                    if let Some(p) = self.picker.as_mut() {
                        p.option_menu = None;
                    }
                    cx.notify();
                    return true;
                }
                _ => return false,
            }
        }
        if key == "escape" {
            self.close_model_picker(cx);
            return true;
        }
        let data = self.picker_data();
        let listing = self.picker_listing(&data, cx);
        let rail_tabs: Vec<Tab> = {
            let ctx = data.ctx();
            let disabled = ctx.lock_disabled();
            let reachable = ctx.selectable_unavailable();
            std::iter::once(Tab::Favorites)
                .chain(
                    ctx.rail()
                        .into_iter()
                        .filter(|i| {
                            !disabled.contains(&i.id) && (i.ready || reachable.contains(&i.id))
                        })
                        .map(|i| Tab::Instance(i.id.clone())),
                )
                .collect()
        };
        let searching = !self.picker_query(cx).trim().is_empty();
        let show_rail = !searching;
        match picker.focus {
            Focus::Rail(index) => match key {
                "up" | "down" if plain => {
                    let next = if key == "down" {
                        (index + 1).min(rail_tabs.len() - 1)
                    } else {
                        index.saturating_sub(1)
                    };
                    if let Some(p) = self.picker.as_mut() {
                        p.focus = Focus::Rail(next);
                    }
                    cx.notify();
                    true
                }
                "enter" | "space" => {
                    if let Some(tab) = rail_tabs.get(index).cloned() {
                        self.select_picker_tab(tab, window, cx);
                    }
                    true
                }
                "right" | "tab" if plain => {
                    if let Some(p) = self.picker.as_mut() {
                        p.focus = Focus::Search;
                    }
                    cx.notify();
                    true
                }
                _ => plain && key.chars().count() == 1,
            },
            Focus::Effort(index) => {
                let rows = self.effort_rows(cx);
                match key {
                    "up" | "down" if plain && !rows.is_empty() => {
                        let next = if key == "down" {
                            (index + 1).min(rows.len() - 1)
                        } else {
                            index.saturating_sub(1)
                        };
                        if let Some(p) = self.picker.as_mut() {
                            p.focus = Focus::Effort(next);
                            p.effort_scroll.scroll_to_item(next);
                        }
                        cx.notify();
                        true
                    }
                    "left" if plain => {
                        if let Some(p) = self.picker.as_mut() {
                            p.focus = Focus::Search;
                        }
                        cx.notify();
                        true
                    }
                    "right" if plain => {
                        if let Some(row @ EffortRow::Menu(_)) = rows.get(index).cloned() {
                            self.pick_effort_row(&row, window, cx);
                        }
                        true
                    }
                    "enter" | "space" => {
                        if let Some(row) = rows.get(index).cloned() {
                            self.pick_effort_row(&row, window, cx);
                        }
                        true
                    }
                    _ if plain && key.chars().count() == 1 => {
                        // A typed letter finds a level by its label.
                        let labels = self.effort_row_labels(&rows, cx);
                        let n = labels.len();
                        let found = (1..=n)
                            .map(|step| (index + step) % n)
                            .find(|&i| labels[i].to_lowercase().starts_with(&key.to_lowercase()));
                        if let (Some(p), Some(i)) = (self.picker.as_mut(), found) {
                            p.focus = Focus::Effort(i);
                            p.effort_scroll.scroll_to_item(i);
                        }
                        cx.notify();
                        true
                    }
                    _ => false,
                }
            }
            Focus::Search => {
                let disabled = |m: &Item| self.model_disabled_reason(&m.instance).is_some();
                let enabled: Vec<&Row> = listing
                    .rows
                    .iter()
                    .filter(|r| r.enabled(&disabled))
                    .collect();
                let current = picker
                    .highlight
                    .as_ref()
                    .and_then(|h| enabled.iter().position(|r| &r.key() == h));
                match key {
                    "up" | "down" if plain && !enabled.is_empty() => {
                        let next = match (current, key) {
                            (None, _) => 0,
                            (Some(i), "down") => (i + 1).min(enabled.len() - 1),
                            (Some(i), _) => i.saturating_sub(1),
                        };
                        let key = enabled[next].key();
                        let row_index = listing.rows.iter().position(|r| r.key() == key);
                        if let Some(p) = self.picker.as_mut() {
                            p.highlight = Some(key);
                            if let Some(i) = row_index {
                                p.list_scroll.scroll_to_item(i);
                            }
                        }
                        cx.notify();
                        true
                    }
                    "enter" => {
                        if let Some(row) = current.map(|i| enabled[i].clone()) {
                            self.activate_picker_row(row, cx);
                        }
                        true
                    }
                    "left"
                        if plain && !m.shift && show_rail && self.picker_query(cx).is_empty() =>
                    {
                        self.focus_rail(&rail_tabs, cx);
                        true
                    }
                    "tab" if m.shift && show_rail => {
                        self.focus_rail(&rail_tabs, cx);
                        true
                    }
                    "right" if plain && !m.shift && self.search_caret_at_end(cx) => {
                        // The column shows the selected model's effort, so a highlighted model is
                        // picked first.
                        let highlight = picker.highlight.clone();
                        let active =
                            model_picker::model_key(&data.active_instance, &data.active_slug);
                        let picked = match highlight
                            .as_deref()
                            .filter(|h| *h != active)
                            .and_then(model_picker::parse_model_key)
                        {
                            Some((instance, slug)) => self.choose_model(&instance, &slug, cx),
                            None => false,
                        };
                        self.focus_effort(!picked, cx);
                        true
                    }
                    _ => false,
                }
            }
        }
    }

    fn search_caret_at_end(&self, cx: &App) -> bool {
        let input = self.picker_search.read(cx);
        input.cursor() >= input.value().len()
    }

    fn focus_rail(&mut self, tabs: &[Tab], cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        let index = tabs.iter().position(|t| *t == p.tab).unwrap_or(0);
        p.focus = Focus::Rail(index);
        cx.notify();
    }

    fn effort_row_labels(&self, rows: &[EffortRow], cx: &App) -> Vec<String> {
        let traits = self.composer_traits(cx);
        rows.iter()
            .map(|r| match r {
                EffortRow::Level { id, value } => traits
                    .as_ref()
                    .and_then(|t| t.descriptors.iter().find(|d| &d.id == id))
                    .and_then(|d| match value {
                        Value::String(s) => d
                            .choices()
                            .iter()
                            .find(|c| &c.id == s)
                            .map(|c| c.label.clone()),
                        Value::Bool(true) => Some(tc("On", "option state")),
                        _ => Some(tc("Off", "option state")),
                    })
                    .unwrap_or_default(),
                EffortRow::Menu(id) | EffortRow::Switch(id) => traits
                    .as_ref()
                    .and_then(|t| t.descriptors.iter().find(|d| &d.id == id))
                    .map(|d| d.label.clone())
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// `modelPicker.previousProvider` / `nextProvider`.
    pub(crate) fn step_picker_provider(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab) = self.picker.as_ref().map(|p| p.tab.clone()) else {
            return false;
        };
        let data = self.picker_data();
        let next = data.ctx().adjacent(&tab, forward);
        self.select_picker_tab(next, window, cx);
        true
    }

    /// `modelPicker.jump.N`: picks the Nth model the list shows.
    pub(crate) fn jump_picker_model(&mut self, n: usize, cx: &mut Context<Self>) -> bool {
        if self.picker.is_none() {
            return false;
        }
        let data = self.picker_data();
        let listing = self.picker_listing(&data, cx);
        let Some(item) = self
            .jump_targets(&listing)
            .into_iter()
            .nth(n.wrapping_sub(1))
        else {
            return true;
        };
        if self.choose_model(&item.instance, &item.slug, cx) {
            self.focus_effort(false, cx);
        }
        true
    }

    /// The composer's model control: the provider logo, the model, and its effort; it opens the
    /// picker and stays filled while it is open.
    pub(crate) fn render_model_picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let open = self.picker.is_some();
        let (selection, provider, item) = self.active_model();
        let entries = self.config().provider_entries();
        let entry = entries
            .iter()
            .find(|e| selection["instanceId"] == e.instance_id.as_str())
            .cloned();
        let model = selection["model"].as_str().unwrap_or("").to_owned();
        // `retainedModelWhileProviderLocked`, else the provider's first model.
        let retained = provider
            .as_ref()
            .filter(|p| !(p.enabled && p.availability != "unavailable"))
            .filter(|p| p.driver != "opencode" && p.driver != "antigravity" && !model.is_empty());
        let item = item.or_else(|| {
            let p = provider.as_ref().filter(|p| {
                retained.is_none() && p.driver != "opencode" && p.driver != "antigravity"
            })?;
            Instance::new(p, self.config(), None)
                .options
                .into_iter()
                .next()
        });
        let label = match (&item, retained) {
            (Some(item), _) => item.trigger_name(),
            (None, Some(p)) => p
                .models
                .iter()
                .find(|m| m.slug == model)
                .map_or(model.clone(), |m| m.name.clone()),
            _ if model.is_empty() || model == model_picker::ANTIGRAVITY_DEFAULT => {
                t("Choose model")
            }
            _ => model.clone(),
        };
        let unavailable = item.as_ref().is_some_and(|i| i.unavailable);
        let traits = self.composer_traits(cx);
        let bars = self.prefs["effortDisplay"] == "bars";
        let suffix = traits
            .as_ref()
            .map(|t| model_traits::describe_effort(t, bars))
            .unwrap_or_default();
        let shortcut = crate::keybindings::shortcut_label(
            &self.keybinding_rules(),
            "modelPicker.toggle",
            cfg!(target_os = "macos"),
        );
        let tooltip = [
            Some(if unavailable {
                tv("{model} (Unavailable)", &[("model", &label)])
            } else {
                item.as_ref().map_or(label.clone(), Item::display_name)
            }),
            suffix.detail.clone(),
            shortcut,
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let muted = c.muted_foreground;
        let surface = crate::web_theme::current(cx).composer;
        let trigger = h_flex()
            .id("composer-model-picker")
            .group("model-trigger")
            .h(px(28.))
            .min_w(px(52.))
            .px_2()
            .gap(px(6.))
            .rounded_md()
            .cursor_pointer()
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .text_color(c.foreground.opacity(0.8))
            .hover(|s| s.bg(c.accent).text_color(c.foreground))
            .when(open, |b| b.bg(c.accent).text_color(c.foreground))
            .tooltip(ui::tooltip(tooltip))
            .when_some(entry, |b, entry| {
                b.child(
                    ProviderIcon::new(&entry)
                        .size(px(16.))
                        .badge(entry.show_badge(&entries), provider_icon::Badge::Bar)
                        .on(provider_icon::Surface::Composer),
                )
            })
            .child(div().min_w_0().max_w(px(224.)).truncate().child(label))
            .when(!suffix.is_empty(), |b| {
                b.child(
                    h_flex()
                        .flex_none()
                        .gap(px(6.))
                        .ml(px(-2.))
                        .text_color(if open { c.foreground } else { muted })
                        .group_hover("model-trigger", |s| s.text_color(c.foreground))
                        .when_some(suffix.word.clone(), |s, word| {
                            s.child(div().max_w(px(96.)).truncate().child(word))
                        })
                        .when_some(suffix.glyph, |s, (count, filled)| {
                            s.child(effort_glyph(
                                count,
                                filled,
                                if open { c.foreground } else { muted },
                                c.foreground,
                            ))
                        })
                        .when_some(suffix.speed, |s, speed| {
                            s.child(fast_bolt(speed == "Ultrafast", surface))
                        })
                        .when(suffix.ultracode, |s| {
                            s.child(ui::icon("workflow").size(px(12.)))
                        })
                        .when_some(suffix.context_window.clone(), |s, w| {
                            s.child(div().max_w(px(96.)).truncate().text_xs().child(w))
                        }),
                )
            })
            .when(unavailable, |b| {
                b.child(outline_badge(
                    tc("Unavailable", "badge on a model that cannot be selected"),
                    cx,
                ))
            });
        let app = cx.entity().downgrade();
        let content_app = app.clone();
        let focus = self.picker_search.read(cx).focus_handle(cx);
        Popover::new("composer-model-picker-popover")
            .anchor(Anchor::BottomRight)
            .appearance(false)
            .track_focus(&focus)
            .open(open)
            .on_open_change(move |open, window, cx| {
                let open = *open;
                app.update(cx, |this, cx| {
                    if open {
                        this.open_model_picker(window, cx);
                    } else {
                        this.close_model_picker(cx);
                    }
                })
                .ok();
            })
            .trigger(Trigger(trigger))
            .content(move |_, _, cx| {
                content_app
                    .upgrade()
                    .map(|app| app.update(cx, |this, cx| this.render_picker_popup(cx)))
                    .unwrap_or_else(|| div().into_any_element())
            })
            .into_any_element()
    }

    fn render_picker_popup(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let Some(picker) = self.picker.as_ref() else {
            return div().into_any_element();
        };
        let tab = picker.tab.clone();
        let data = self.picker_data();
        let traits = self.composer_traits(cx);
        let query = self.picker_query(cx);
        let searching = !query.trim().is_empty();
        let listing = self.picker_listing(&data, cx);
        let list = self.render_picker_list(&data, &listing, &tab, searching, cx);
        let effort = self.render_effort_column(traits.as_ref(), &data, cx);
        let footer = self.render_picker_footer(traits.as_ref(), cx);
        v_flex()
            .id("model-picker")
            .occlude()
            .bg(c.popover)
            .border_1()
            .border_color(c.border)
            .rounded_lg()
            .shadow_lg()
            .overflow_hidden()
            .child(
                h_flex()
                    .h(px(BODY_HEIGHT))
                    .items_start()
                    .child(list)
                    .child(effort),
            )
            .child(footer)
            .into_any_element()
    }

    fn render_picker_list(
        &self,
        data: &PickerData,
        listing: &model_picker::Listing,
        tab: &Tab,
        searching: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        let picker = self.picker.as_ref().expect("picker open");
        let ctx = data.ctx();
        let rail = ctx.rail();
        let show_rail = !searching && !rail.is_empty();
        let jumps: Vec<(String, String)> = self
            .jump_targets(listing)
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                crate::keybindings::shortcut_label(
                    &self.keybinding_rules(),
                    &format!("modelPicker.jump.{}", i + 1),
                    cfg!(target_os = "macos"),
                )
                .map(|label| (m.key(), label))
            })
            .collect();
        let entries = self.config().provider_entries();
        let active_key = model_picker::model_key(&data.active_instance, &data.active_slug);
        let rows: Vec<AnyElement> = listing
            .rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let highlighted =
                    picker.highlight.as_ref() == Some(&row.key()) && picker.focus == Focus::Search;
                self.render_picker_row(
                    i,
                    row,
                    highlighted,
                    &ctx,
                    &entries,
                    &active_key,
                    *tab == Tab::Favorites && !searching,
                    jumps
                        .iter()
                        .find(|(k, _)| *k == row.key())
                        .map(|(_, l)| l.clone()),
                    cx,
                )
            })
            .collect();
        let setup = ctx.setup_entries(tab, searching, listing.empty);
        let providers = self.providers_for_cwd();
        let notices: Vec<(String, String, bool)> = ctx
            .notice_instances(tab, searching)
            .into_iter()
            .filter_map(|i| {
                let p = providers.iter().find(|p| p.instance_id == i.id)?;
                let notice = model_picker::update_required_notice(p, &query_of(self, cx))?;
                Some((
                    i.id.clone(),
                    notice,
                    !model_picker::update_channel_lags(p, &query_of(self, cx)),
                ))
            })
            .collect();
        let empty_label = if *tab == Tab::Favorites && !searching {
            t("No favorites yet")
        } else if self.tab_scanning(tab) {
            t("Searching project models...")
        } else {
            t("No models found")
        };
        let chatgpt = data
            .provider
            .as_ref()
            .filter(|p| model_picker::uses_chatgpt_sharing(p))
            .is_some();
        let setup_many = setup.len() > 1;
        let setup_rows: Vec<AnyElement> = setup
            .iter()
            .map(|i| {
                let message = providers
                    .iter()
                    .find(|p| p.instance_id == i.id)
                    .map(model_picker::provider_status_message)
                    .unwrap_or_default();
                let label = if setup_many {
                    tv("Set up {provider}", &[("provider", &i.name)])
                } else {
                    t("Open provider setup")
                };
                v_flex()
                    .px_1()
                    .py(px(6.))
                    .text_xs()
                    .child(div().text_color(c.muted_foreground).child(message))
                    .child(
                        div()
                            .id(SharedString::from(format!("picker-setup-{}", i.id)))
                            .mt_1()
                            .cursor_pointer()
                            .text_color(c.primary)
                            .hover(|s| s.underline())
                            .child(label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.close_model_picker(cx);
                                this.open_provider_settings(cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect();
        h_flex()
            .w(px(LIST_WIDTH))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .when(show_rail, |b| {
                b.child(self.render_rail(&ctx, &rail, tab, cx))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(web.muted.opacity(0.4))
                    .when(show_rail, |b| {
                        b.border_l_1().border_color(web.border.opacity(0.7))
                    })
                    .child(
                        div().flex_none().px_3().pt(px(10.)).child(
                            h_flex()
                                .relative()
                                .pb(px(6.))
                                .border_b_1()
                                .border_color(web.border.opacity(0.7))
                                .child(
                                    ui::icon("search")
                                        .size(px(16.))
                                        .text_color(c.muted_foreground.opacity(0.55)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .ml_1()
                                        .h(px(26.))
                                        .text_sm()
                                        .child(Input::new(&self.picker_search).appearance(false)),
                                ),
                        ),
                    )
                    .child(
                        v_flex()
                            .id("model-picker-rows")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&picker.list_scroll)
                            .py(px(6.))
                            .pl_2()
                            .pr(px(1.))
                            .gap(px(2.))
                            .children(rows),
                    )
                    .when(listing.rows.is_empty() && setup_rows.is_empty(), |b| {
                        b.child(
                            div()
                                .flex_none()
                                .p_2()
                                .text_center()
                                .text_sm()
                                .text_color(c.muted_foreground)
                                .child(empty_label),
                        )
                    })
                    .when(!setup_rows.is_empty(), |b| {
                        b.child(
                            v_flex()
                                .id("model-picker-setup")
                                .flex_none()
                                .max_h(px(176.))
                                .overflow_y_scroll()
                                .border_t_1()
                                .border_color(web.border.opacity(0.7))
                                .p_2()
                                .children(setup_rows),
                        )
                    })
                    .children(notices.into_iter().map(|(id, notice, settings)| {
                        div()
                            .flex_none()
                            .border_t_1()
                            .border_color(web.border.opacity(0.7))
                            .px_3()
                            .py_2()
                            .text_xs()
                            .text_color(c.muted_foreground)
                            .child(notice)
                            .when(settings, |b| {
                                b.child(
                                    div()
                                        .id(SharedString::from(format!("picker-update-{id}")))
                                        .cursor_pointer()
                                        .text_color(c.primary)
                                        .hover(|s| s.underline())
                                        .child(t("Provider settings"))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.close_model_picker(cx);
                                            this.open_provider_settings(cx);
                                        })),
                                )
                            })
                    }))
                    .when(chatgpt, |b| b.child(self.render_chatgpt_sharing(cx))),
            )
            .into_any_element()
    }

    /// `ChatGptSharingControl`: Codex runs on a shared ChatGPT plan.
    fn render_chatgpt_sharing(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let dark = cx.theme().mode.is_dark();
        let notice = t(
            "Fast and Ultrafast are unavailable with this ChatGPT connection. Use an existing Codex CLI login for speed options your account supports.",
        );
        h_flex()
            .flex_none()
            .justify_between()
            .gap_4()
            .border_t_1()
            .border_color(c.border)
            .px_3()
            .py_2()
            .child(
                h_flex()
                    .id("picker-chatgpt-plan")
                    .gap_2()
                    .text_xs()
                    .text_color(c.muted_foreground)
                    .tooltip(ui::tooltip(notice))
                    .when_some(provider_icon::logo_path("codex", dark), |b, path| {
                        b.child(
                            svg()
                                .path(path)
                                .size(px(14.))
                                .text_color(c.muted_foreground),
                        )
                    })
                    .child(t("Using ChatGPT plan")),
            )
            .child(
                h_flex()
                    .id("picker-chatgpt-usage")
                    .h(px(24.))
                    .px_2()
                    .gap_1()
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .text_color(c.muted_foreground)
                    .hover(|s| s.bg(c.accent).text_color(c.foreground))
                    .child(t("Manage usage"))
                    .child(ui::icon("external-link").size(px(14.)))
                    .on_click(|_, _, cx| cx.open_url(model_picker::CHATGPT_USAGE_URL)),
            )
            .into_any_element()
    }

    fn render_rail(
        &self,
        ctx: &Ctx<'_>,
        rail: &[&Instance],
        tab: &Tab,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        let picker = self.picker.as_ref().expect("picker open");
        let disabled = ctx.lock_disabled();
        let reachable = ctx.selectable_unavailable();
        let entries = self.config().provider_entries();
        let mut focus_tabs = vec![Tab::Favorites];
        focus_tabs.extend(
            rail.iter()
                .filter(|i| !disabled.contains(&i.id) && (i.ready || reachable.contains(&i.id)))
                .map(|i| Tab::Instance(i.id.clone())),
        );
        let focused = match picker.focus {
            Focus::Rail(i) => focus_tabs.get(i).cloned(),
            _ => None,
        };
        let button = |id: SharedString, selected: bool, is_focused: bool, blocked: bool| {
            div()
                .id(id)
                .relative()
                .w_full()
                .h(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .when(!blocked, |b| {
                    b.cursor_pointer()
                        .hover(|s| s.bg(c.foreground.opacity(0.1)))
                })
                .when(blocked, |b| b.opacity(0.5).cursor_not_allowed())
                .when(is_focused, |b| b.bg(c.foreground.opacity(0.1)))
                .when(selected, |b| {
                    b.child(
                        div()
                            .absolute()
                            .right_0()
                            .top(px(8.))
                            .w(px(3.))
                            .h(px(20.))
                            .rounded_full()
                            .bg(web.primary),
                    )
                })
        };
        let favorites = button(
            "picker-rail-favorites".into(),
            *tab == Tab::Favorites,
            focused == Some(Tab::Favorites),
            false,
        )
        .tooltip(ui::tooltip(t("Favorites")))
        .child(ui::icon("star-fill").size(px(20.)).text_color(c.foreground))
        .on_click(
            cx.listener(|this, _, window, cx| this.select_picker_tab(Tab::Favorites, window, cx)),
        );
        let items: Vec<AnyElement> = rail
            .iter()
            .map(|i| {
                let blocked_by_lock = disabled.contains(&i.id);
                let unavailable = !i.ready;
                let blocked = (unavailable && !reachable.contains(&i.id)) || blocked_by_lock;
                let tooltip = if unavailable {
                    model_picker::describe_unavailable(i)
                } else if blocked_by_lock {
                    tv(
                        "{provider} is unavailable in this thread. Start a new thread to switch providers.",
                        &[("provider", &i.name)],
                    )
                } else {
                    i.name.clone()
                };
                let this_tab = Tab::Instance(i.id.clone());
                let entry = entries
                    .iter()
                    .find(|e| e.instance_id == i.id)
                    .cloned()
                    .unwrap_or_else(|| provider_icon::Entry::unknown(&i.id, Some(&i.driver)));
                let badge = entry.show_badge(&entries);
                let selected = *tab == this_tab;
                button(
                    SharedString::from(format!("picker-rail-{}", i.id)),
                    selected,
                    focused.as_ref() == Some(&this_tab),
                    blocked,
                )
                .tooltip(ui::tooltip(tooltip))
                .child(
                    ProviderIcon::new(&entry)
                        .size(px(20.))
                        .badge(badge, provider_icon::Badge::Compact)
                        .on(provider_icon::Surface::Popover),
                )
                .when(!blocked, |b| {
                    b.on_click(cx.listener(move |this, _, window, cx| {
                        this.select_picker_tab(this_tab.clone(), window, cx)
                    }))
                })
                .into_any_element()
            })
            .collect();
        v_flex()
            .id("model-picker-rail")
            .w(px(RAIL_WIDTH))
            .h_full()
            .flex_none()
            .overflow_y_scroll()
            .bg(web.muted.opacity(0.3))
            .p_1()
            .gap_1()
            .child(favorites)
            .child(div().h_px().flex_none().bg(web.border.opacity(0.7)))
            .children(items)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_picker_row(
        &self,
        index: usize,
        row: &Row,
        highlighted: bool,
        ctx: &Ctx<'_>,
        entries: &[provider_icon::Entry],
        active_key: &str,
        star_on_hover: bool,
        jump: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        let id = SharedString::from(format!("picker-row-{index}"));
        let base = h_flex()
            .id(id)
            .group("picker-row")
            .w_full()
            .min_h(px(32.))
            .px_2()
            .py_1()
            .gap_2()
            .rounded(px(4.))
            .text_sm();
        let activate = {
            let row = row.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.activate_picker_row(row.clone(), cx);
            })
        };
        match row {
            Row::Legacy { expanded, .. } => base
                .cursor_pointer()
                .hover(|s| s.bg(c.foreground.opacity(0.09)))
                .when(highlighted, |b| b.bg(c.foreground.opacity(0.09)))
                .child(
                    div()
                        .text_color(if highlighted {
                            c.foreground
                        } else {
                            c.muted_foreground
                        })
                        .child(if *expanded {
                            tc("Show less", "collapses the list of older models")
                        } else {
                            tc("Show more", "expands the list of older models")
                        }),
                )
                .on_click(activate)
                .into_any_element(),
            Row::Sub {
                name,
                reason,
                count,
                expanded,
                ..
            } => {
                let unavailable = reason.is_some();
                base.when(!unavailable, |b| {
                    b.cursor_pointer()
                        .hover(|s| s.bg(c.foreground.opacity(0.09)))
                        .on_click(activate)
                })
                .when(unavailable, |b| b.opacity(0.64).cursor_not_allowed())
                .when(highlighted, |b| b.bg(c.foreground.opacity(0.09)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().min_w_0().truncate().child(name.clone()))
                                .when(unavailable, |b| {
                                    b.child(outline_badge(
                                        tc("Unavailable", "backend cannot be used right now"),
                                        cx,
                                    ))
                                }),
                        )
                        .child(div().mt_1().text_xs().text_color(c.muted_foreground).child(
                            reason.clone().unwrap_or_else(|| {
                                crate::i18n::tp(
                                    "{count, plural, one {{count} model} other {{count} models}}",
                                    *count,
                                    &[],
                                )
                            }),
                        )),
                )
                .when(!unavailable, |b| {
                    b.child(
                        ui::icon("chevron-right")
                            .size(px(16.))
                            .text_color(c.muted_foreground)
                            .when(*expanded, |i| i.rotate(percentage(0.25))),
                    )
                })
                .into_any_element()
            }
            Row::Model(item) => {
                let disabled = self.model_disabled_reason(&item.instance);
                let favorite = ctx.is_favorite(&item.instance, &item.slug);
                let selected = item.key() == active_key;
                let entry = entries
                    .iter()
                    .find(|e| e.instance_id == item.instance)
                    .cloned()
                    .unwrap_or_else(|| {
                        provider_icon::Entry::unknown(&item.instance, Some(&item.driver))
                    });
                let badge = entry.show_badge(entries);
                let name = item.display_name();
                let star_label = if favorite {
                    t("Remove from favorites")
                } else {
                    t("Add to favorites")
                };
                let (instance, slug) = (item.instance.clone(), item.slug.clone());
                let star_hidden = !favorite || star_on_hover;
                let new_fg = if cx.theme().mode.is_dark() {
                    web.info_foreground
                } else {
                    web.primary
                };
                base.when(disabled.is_none(), |b| {
                    b.cursor_pointer()
                        .hover(|s| s.bg(c.foreground.opacity(0.09)))
                        .on_click(activate)
                })
                .when(disabled.is_some(), |b| b.opacity(0.64).cursor_not_allowed())
                .when(highlighted, |b| b.bg(c.foreground.opacity(0.09)))
                .when_some(disabled.clone(), |b, reason| b.tooltip(ui::tooltip(reason)))
                .child(
                    ProviderIcon::new(&entry)
                        .size(px(16.))
                        .badge(badge, provider_icon::Badge::Bar)
                        .on(provider_icon::Surface::Popover),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .child(div().min_w_0().truncate().child(name))
                        .when(selected, |b| {
                            b.child(ui::icon("check").size(px(14.)).flex_none())
                        })
                        .when_some(item.sub_provider.clone(), |b, sub| {
                            b.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(c.muted_foreground.opacity(0.7))
                                    .child(sub),
                            )
                        })
                        .when(item.new, |b| {
                            b.child(
                                div()
                                    .flex_none()
                                    .px(px(2.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .border_1()
                                    .border_color(web.primary.opacity(0.35))
                                    .bg(web.primary.opacity(0.15))
                                    .text_size(px(10.))
                                    .line_height(px(10.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(new_fg)
                                    .child(
                                        tc("New", "badge on a newly added model").to_uppercase(),
                                    ),
                            )
                        })
                        .when(item.unavailable, |b| {
                            b.child(outline_badge(
                                tc("Unavailable", "badge on a model that cannot be selected"),
                                cx,
                            ))
                        }),
                )
                .child(
                    h_flex()
                        .flex_none()
                        .gap(px(6.))
                        .child(
                            div()
                                .id(SharedString::from(format!("picker-star-{index}")))
                                .size(px(24.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_md()
                                .text_color(c.muted_foreground)
                                .when(disabled.is_none(), |b| {
                                    b.cursor_pointer()
                                        .hover(|s| s.bg(c.accent).text_color(c.foreground))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.toggle_favorite(
                                                instance.clone(),
                                                slug.clone(),
                                                cx,
                                            );
                                        }))
                                })
                                .tooltip(ui::tooltip(star_label))
                                .child(
                                    div()
                                        .when(star_hidden && !highlighted, |b| {
                                            b.invisible().group_hover("picker-row", |s| s.visible())
                                        })
                                        .child(
                                            ui::icon(if favorite { "star-fill" } else { "star" })
                                                .size(px(12.))
                                                .when(favorite, |i| i.text_color(c.warning)),
                                        ),
                                ),
                        )
                        .when_some(jump, |b, label| b.child(kbd(&label, cx))),
                )
                .into_any_element()
            }
        }
    }

    fn render_effort_column(
        &self,
        traits: Option<&Traits>,
        data: &PickerData,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        let picker = self.picker.as_ref().expect("picker open");
        let columns = traits.map(model_traits::columns);
        let heading = columns
            .as_ref()
            .and_then(|cl| cl.effort.map(|e| e.label.clone()))
            .unwrap_or_else(|| {
                if columns.as_ref().is_some_and(|cl| !cl.others.is_empty()) {
                    tc("Options", "heading for model options")
                } else {
                    tc("Effort", "heading for reasoning effort levels")
                }
            });
        let model_label = data
            .active_item()
            .map(Item::trigger_name)
            .unwrap_or_else(|| data.selection["model"].as_str().unwrap_or("").to_owned());
        let focus_index = match picker.focus {
            Focus::Effort(i) => Some(i),
            _ => None,
        };
        let body: Vec<AnyElement> = match (traits, &columns) {
            (Some(traits), Some(columns)) => {
                self.render_effort_rows(traits, columns, focus_index, cx)
            }
            _ => vec![no_effort(cx)],
        };
        v_flex()
            .w(px(EFFORT_WIDTH))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_color(web.border.opacity(0.7))
            .bg(web.muted.opacity(0.4))
            .child(
                div().flex_none().px_3().pt(px(10.)).child(
                    h_flex()
                        .h(px(33.))
                        .gap_2()
                        .pb(px(6.))
                        .border_b_1()
                        .border_color(web.border.opacity(0.7))
                        .text_sm()
                        .child(div().text_color(c.muted_foreground).child(heading))
                        .child(
                            div()
                                .ml_auto()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(c.muted_foreground)
                                .child(model_label),
                        ),
                ),
            )
            .child(
                v_flex()
                    .id("model-picker-effort")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&picker.effort_scroll)
                    .px_2()
                    .pt(px(10.))
                    .pb(px(6.))
                    .gap(px(2.))
                    .children(body),
            )
            .into_any_element()
    }

    fn render_effort_rows(
        &self,
        traits: &Traits,
        columns: &model_traits::Columns<'_>,
        focus: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        if traits.model_unavailable {
            return traits
                .descriptors
                .iter()
                .filter_map(|d| {
                    let value = traits.label_of(d)?;
                    Some(
                        v_flex()
                            .child(
                                div()
                                    .px_2()
                                    .pt(px(6.))
                                    .pb_1()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c.muted_foreground)
                                    .child(d.label.clone()),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .pb(px(6.))
                                    .text_xs()
                                    .text_color(c.muted_foreground.opacity(0.8))
                                    .child(value),
                            )
                            .into_any_element(),
                    )
                })
                .collect();
        }
        if columns.effort.is_none() && columns.others.is_empty() {
            return vec![no_effort(cx)];
        }
        let rows = self.effort_rows(cx);
        let row_index = |r: &EffortRow| rows.iter().position(|x| x == r);
        let locked = columns.effort.is_some_and(|e| {
            traits.primary().is_some_and(|p| p.id == e.id) && traits.ultrathink_in_body
        });
        let mut out: Vec<AnyElement> = Vec::new();
        let row_base = |id: SharedString, focused: bool| {
            h_flex()
                .id(id)
                .h(px(32.))
                .w_full()
                .flex_none()
                .gap_2()
                .px_2()
                .rounded(px(4.))
                .text_sm()
                .text_color(c.foreground)
                .cursor_pointer()
                .hover(|s| s.bg(c.foreground.opacity(0.09)))
                .when(focused, |b| b.bg(c.foreground.opacity(0.09)))
        };
        if let Some(effort) = columns.effort {
            if locked {
                out.push(
                    div()
                        .px_2()
                        .pb(px(6.))
                        .text_xs()
                        .text_color(c.muted_foreground.opacity(0.8))
                        .child(t(
                            "Your prompt contains \"ultrathink\" in the text. Remove it to change this option.",
                        ))
                        .into_any_element(),
                );
            }
            let choices: Vec<(Value, String, Option<String>, bool)> = if effort.is_select() {
                effort
                    .selectable()
                    .into_iter()
                    .map(|ch| {
                        (
                            json!(ch.id),
                            ch.label.clone(),
                            ch.description.clone(),
                            ch.is_default,
                        )
                    })
                    .collect()
            } else {
                vec![
                    (json!(true), tc("On", "option state"), None, false),
                    (json!(false), tc("Off", "option state"), None, false),
                ]
            };
            let value = traits.select_value(effort);
            for (choice, label, description, is_default) in choices {
                let selected = match &choice {
                    Value::String(s) => *s == value,
                    Value::Bool(b) => effort.bool_value().unwrap_or(false) == *b,
                    _ => false,
                };
                let row = EffortRow::Level {
                    id: effort.id.clone(),
                    value: choice.clone(),
                };
                let focused = row_index(&row).is_some_and(|i| Some(i) == focus);
                let key = format!("effort-{}-{}", effort.id, choice);
                out.push(
                    row_base(SharedString::from(key), focused)
                        .when(locked, |b| b.opacity(0.64).cursor_not_allowed())
                        .when_some(description, |b, d| b.tooltip(ui::tooltip(d)))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .map(|b| {
                            if selected {
                                b.child(ui::icon("check").size(px(14.)))
                            } else if is_default {
                                b.child(
                                    div()
                                        .text_xs()
                                        .text_color(c.muted_foreground.opacity(0.7))
                                        .child(tc("Default", "marks the default option")),
                                )
                            } else {
                                b
                            }
                        })
                        .when(!locked, |b| {
                            b.on_click(cx.listener(move |this, _, window, cx| {
                                this.pick_effort_row(&row, window, cx);
                                let index = this.effort_rows(cx).iter().position(|r| *r == row);
                                if let (Some(p), Some(i)) = (this.picker.as_mut(), index) {
                                    p.focus = Focus::Effort(i);
                                }
                            }))
                        })
                        .into_any_element(),
                );
            }
        }
        if !columns.others.is_empty() {
            let mut group = v_flex().gap(px(2.)).when(columns.effort.is_some(), |b| {
                b.mt_1()
                    .pt_1()
                    .border_t_1()
                    .border_color(web.border.opacity(0.7))
            });
            for d in &columns.others {
                let row = if d.is_select() {
                    EffortRow::Menu(d.id.clone())
                } else {
                    EffortRow::Switch(d.id.clone())
                };
                let focused = row_index(&row).is_some_and(|i| Some(i) == focus);
                group = group.child(self.render_option_row(d, traits, row, focused, cx));
            }
            out.push(group.into_any_element());
        }
        out
    }

    /// `OptionMenuRow` / `OptionSwitchRow`: an option's name over its value.
    fn render_option_row(
        &self,
        d: &Descriptor,
        traits: &Traits,
        row: EffortRow,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let picker = self.picker.as_ref().expect("picker open");
        let text = |label: String, value: String| {
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .text_xs()
                        .text_color(c.muted_foreground)
                        .child(label),
                )
                .child(div().truncate().child(value))
        };
        let base = h_flex()
            .id(SharedString::from(format!("effort-option-{}", d.id)))
            .w_full()
            .py_1()
            .px_2()
            .gap_2()
            .rounded(px(4.))
            .text_sm()
            .cursor_pointer()
            .hover(|s| s.bg(c.foreground.opacity(0.09)))
            .when(focused, |b| b.bg(c.foreground.opacity(0.09)));
        if !d.is_select() {
            let on = d.bool_value() == Some(true);
            let value = if on {
                tc("On", "option state")
            } else {
                tc("Off", "option state")
            };
            return base
                .child(text(d.label.clone(), value))
                .child(
                    Switch::new(SharedString::from(format!("effort-switch-{}", d.id)))
                        .checked(on)
                        .color(c.primary),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.pick_effort_row(&row, window, cx)),
                )
                .into_any_element();
        }
        let open = picker.option_menu.as_deref() == Some(d.id.as_str());
        let value = traits.select_value(d);
        let current = d
            .selectable()
            .iter()
            .find(|ch| ch.id == value)
            .map(|ch| ch.label.clone())
            .unwrap_or_default();
        let highlight = picker.option_highlight.clone();
        let choices: Vec<(String, String, Option<String>, bool)> = d
            .selectable()
            .into_iter()
            .map(|ch| {
                (
                    ch.id.clone(),
                    ch.label.clone(),
                    ch.description.clone(),
                    ch.is_default,
                )
            })
            .collect();
        let id = d.id.clone();
        let menu_id = d.id.clone();
        let menu_row = row.clone();
        let app = cx.entity().downgrade();
        let choices_app = app.clone();
        let trigger = base
            .when(open, |b| b.bg(c.foreground.opacity(0.09)))
            .child(text(d.label.clone(), current))
            .child(
                ui::icon("chevron-right")
                    .size(px(14.))
                    .text_color(c.muted_foreground),
            );
        Popover::new(SharedString::from(format!("effort-menu-{}", d.id)))
            .anchor(Anchor::LeftCenter)
            .open(open)
            .on_open_change(move |is_open, window, cx| {
                let is_open = *is_open;
                app.update(cx, |this, cx| {
                    let showing = this
                        .picker
                        .as_ref()
                        .is_some_and(|p| p.option_menu.as_deref() == Some(id.as_str()));
                    if is_open != showing {
                        this.pick_effort_row(&menu_row, window, cx);
                    }
                })
                .ok();
            })
            .trigger(Trigger(trigger))
            .content(move |_, _, cx| {
                let c = cx.theme().colors;
                v_flex().max_w(px(288.)).p_1().children(choices.iter().map(
                    |(choice, label, description, is_default)| {
                        let checked = *choice == value;
                        let highlighted = highlight.as_deref() == Some(choice.as_str());
                        let (app, menu, choice_id) =
                            (choices_app.clone(), menu_id.clone(), choice.clone());
                        h_flex()
                            .id(SharedString::from(format!(
                                "effort-choice-{menu_id}-{choice}"
                            )))
                            .cursor_pointer()
                            .hover(|s| s.bg(c.accent))
                            .on_click(move |_, window, cx| {
                                app.update(cx, |this, cx| {
                                    if let Some(p) = this.picker.as_mut() {
                                        p.option_menu = None;
                                    }
                                    if let Some(traits) = this.composer_traits(cx) {
                                        this.pick_select(&traits, &menu, &choice_id, window, cx);
                                    }
                                    cx.notify();
                                })
                                .ok();
                            })
                            .px_2()
                            .py(px(6.))
                            .gap_3()
                            .rounded(px(4.))
                            .text_sm()
                            .when(highlighted, |b| b.bg(c.accent))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(label.clone()))
                                    .when_some(description.clone(), |b, d| {
                                        b.child(
                                            div()
                                                .text_xs()
                                                .text_color(c.muted_foreground)
                                                .line_clamp(2)
                                                .child(d),
                                        )
                                    }),
                            )
                            .when(*is_default, |b| {
                                b.child(
                                    div()
                                        .text_xs()
                                        .text_color(c.muted_foreground.opacity(0.7))
                                        .child(tc("Default", "marks the default option")),
                                )
                            })
                            .when(checked, |b| b.child(ui::icon("check").size(px(14.))))
                    },
                ))
            })
            .into_any_element()
    }

    fn render_picker_footer(&self, traits: Option<&Traits>, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        let segment = |id: SharedString, checked: bool| {
            h_flex()
                .id(id)
                .h(px(24.))
                .px_2()
                .gap_1()
                .justify_center()
                .rounded_md()
                .cursor_pointer()
                .text_xs()
                .text_color(c.muted_foreground)
                .hover(|s| s.text_color(c.foreground))
                .when(checked, |b| {
                    b.bg(web.input.opacity(0.72)).text_color(c.foreground)
                })
        };
        let group = || h_flex().rounded_lg().bg(web.input.opacity(0.4)).p(px(2.));
        let mut speed: Option<AnyElement> = None;
        let mut ultracode: Option<AnyElement> = None;
        if let Some(traits) = traits.filter(|t| !t.model_unavailable) {
            let columns = model_traits::columns(traits);
            if let Some(select) = columns.speed_select {
                let value = traits.select_value(select);
                let id = select.id.clone();
                speed = Some(
                    group()
                        .children(select.selectable().into_iter().map(|ch| {
                            let (id, choice) = (id.clone(), ch.id.clone());
                            segment(
                                SharedString::from(format!("picker-speed-{}", ch.id)),
                                ch.id == value,
                            )
                            .when(ch.label == "Fast" || ch.label == "Ultrafast", |b| {
                                b.child(fast_bolt(ch.label == "Ultrafast", web.composer))
                            })
                            .child(ch.label.clone())
                            .when_some(ch.description.clone(), |b, d| b.tooltip(ui::tooltip(d)))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if let Some(traits) = this.composer_traits(cx) {
                                        this.pick_select(&traits, &id, &choice, window, cx);
                                    }
                                },
                            ))
                        }))
                        .into_any_element(),
                );
            } else if let Some(toggle) = columns.fast_toggle {
                let on = toggle.bool_value() == Some(true);
                let id = toggle.id.clone();
                speed = Some(
                    group()
                        .children([false, true].map(|value| {
                            let id = id.clone();
                            segment(
                                SharedString::from(format!("picker-fast-{value}")),
                                on == value,
                            )
                            .when(value, |b| b.child(fast_bolt(false, web.composer)))
                            .child(if value {
                                tc("Fast", "response speed")
                            } else {
                                tc("Standard", "response speed")
                            })
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if let Some(traits) = this.composer_traits(cx) {
                                        let options = traits.boolean_change(&id, value);
                                        this.set_model_options(options, None, window, cx);
                                    }
                                },
                            ))
                        }))
                        .into_any_element(),
                );
            }
            if let Some(toggle) = columns.ultracode_toggle {
                let on = toggle.bool_value() == Some(true);
                let id = toggle.id.clone();
                ultracode = Some(
                    group()
                        .child(
                            segment("picker-ultracode".into(), on)
                                .child(ui::icon("workflow").size(px(12.)))
                                .child(toggle.label.clone())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if let Some(traits) = this.composer_traits(cx) {
                                        let options = traits.boolean_change(&id, !on);
                                        this.set_model_options(options, None, window, cx);
                                    }
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
        h_flex()
            .flex_wrap()
            .gap_2()
            .border_t_1()
            .border_color(web.border.opacity(0.7))
            .bg(web.muted.opacity(0.4))
            .px_3()
            .py_2()
            .children(speed)
            .children(ultracode)
            .child(div().ml_auto().child(self.render_permissions_menu(cx)))
            .into_any_element()
    }

    /// `PermissionsMenu`: the footer names the mode and nests the choice in a menu.
    fn render_permissions_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let c = cx.theme().colors;
        let (runtime, _) = self.current_modes();
        let (_, label, _, icon) = runtime_mode(&runtime);
        let open = self.picker.as_ref().is_some_and(|p| p.permissions_open);
        let app = cx.entity().downgrade();
        let trigger = h_flex()
            .id("picker-permissions")
            .h(px(28.))
            .px_2()
            .gap(px(6.))
            .rounded_md()
            .cursor_pointer()
            .text_xs()
            .text_color(c.muted_foreground)
            .hover(|s| s.bg(c.foreground.opacity(0.09)).text_color(c.foreground))
            .when(open, |b| {
                b.bg(c.foreground.opacity(0.09)).text_color(c.foreground)
            })
            .child(ui::icon(icon).size(px(14.)))
            .child(t(label))
            .child(ui::icon("chevron-up").size(px(12.)));
        let content_app = app.clone();
        Popover::new("picker-permissions-menu")
            .anchor(Anchor::BottomRight)
            .open(open)
            .on_open_change(move |open, _, cx| {
                let open = *open;
                app.update(cx, |this, cx| {
                    if let Some(p) = this.picker.as_mut() {
                        p.permissions_open = open;
                        p.permission_preview = None;
                    }
                    cx.notify();
                })
                .ok();
            })
            .trigger(Trigger(trigger))
            .content(move |_, _, cx| {
                content_app
                    .upgrade()
                    .map(|app| {
                        app.update(cx, |this, cx| {
                            let preview = this.picker.as_ref().and_then(|p| p.permission_preview);
                            this.render_permissions_section(preview, true, cx)
                        })
                    })
                    .unwrap_or_else(|| div().into_any_element())
            })
            .into_any_element()
    }

    /// `ComposerPermissionsSection`: the modes as one segmented row, with the shown mode named
    /// below. Hover previews a mode before a pick.
    pub(crate) fn render_permissions_section(
        &mut self,
        preview: Option<&'static str>,
        in_picker: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        let (runtime, _) = self.current_modes();
        let modes = self.supported_runtime_modes();
        let shown_mode = preview.unwrap_or_else(|| runtime_mode(&runtime).0);
        let (_, label, description, _) = runtime_mode(shown_mode);
        let description = self
            .runtime_mode_denial(shown_mode)
            .unwrap_or_else(|| t(description));
        let previewing = shown_mode != runtime;
        v_flex()
            .w(px(288.))
            .px_2()
            .py(px(6.))
            .gap(px(6.))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.muted_foreground)
                    .child(t("Permissions")),
            )
            .child(
                h_flex()
                    .rounded_lg()
                    .bg(web.input.opacity(0.4))
                    .p(px(2.))
                    .children(modes.into_iter().map(|(mode, _)| {
                        let (mode, mode_label, _, icon) = runtime_mode(mode);
                        let checked = mode == runtime;
                        let hovered = preview == Some(mode);
                        let denied = self.runtime_mode_denial(mode).is_some();
                        h_flex()
                            .id(SharedString::from(format!("permission-{mode}")))
                            .flex_1()
                            .h(px(24.))
                            .justify_center()
                            .rounded_md()
                            .when(!denied, |b| b.cursor_pointer())
                            .when(denied, |b| b.opacity(0.4).cursor_not_allowed())
                            .text_color(c.muted_foreground)
                            .when(checked, |b| {
                                b.bg(web.input.opacity(0.72)).text_color(c.foreground)
                            })
                            .when(hovered && !checked, |b| {
                                b.bg(c.accent).text_color(c.foreground)
                            })
                            .tooltip(ui::tooltip(t(mode_label)))
                            .on_hover(cx.listener(move |this, hovering: &bool, _, cx| {
                                this.preview_permission(in_picker, hovering.then_some(mode), cx)
                            }))
                            .child(ui::icon(icon).size(px(14.)))
                            .when(!denied, |b| {
                                b.on_click(cx.listener(move |this, _, _, cx| {
                                    this.set_runtime_mode_from_picker(mode, cx)
                                }))
                            })
                    })),
            )
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_sm()
                            .text_color(if previewing {
                                c.muted_foreground
                            } else {
                                c.foreground
                            })
                            .child(t(label)),
                    )
                    .child(
                        div()
                            .min_h(px(32.))
                            .text_xs()
                            .line_height(px(16.))
                            .text_color(c.muted_foreground)
                            .child(description),
                    ),
            )
            .into_any_element()
    }

    /// `runtimeModeDenial`: why an organization's ceiling rules out `mode`.
    pub(crate) fn runtime_mode_denial(&self, mode: &str) -> Option<String> {
        let policy = &self.config().managed_policy;
        let ceiling = policy["limits"]["maxRuntimeMode"].as_str()?;
        let rank = |m: &str| RUNTIME_MODES.iter().position(|(x, ..)| *x == m);
        (rank(mode)? > rank(ceiling)?).then(|| {
            tv(
                "{organization} limits threads to {mode}.",
                &[
                    (
                        "organization",
                        policy["organization"].as_str().unwrap_or(""),
                    ),
                    ("mode", &t(runtime_mode(ceiling).1)),
                ],
            )
        })
    }

    /// Left and Right move along the permissions row, Enter picks; for the picker's menu or
    /// the chip's.
    pub(crate) fn permissions_key(
        &mut self,
        key: &str,
        plain: bool,
        in_picker: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let modes: Vec<&'static str> = self
            .supported_runtime_modes()
            .into_iter()
            .map(|(m, _)| runtime_mode(m).0)
            .filter(|m| self.runtime_mode_denial(m).is_none())
            .collect();
        let (runtime, _) = self.current_modes();
        let preview = if in_picker {
            self.picker.as_ref().and_then(|p| p.permission_preview)
        } else {
            self.permission_chip_preview
        };
        let shown = preview.unwrap_or_else(|| runtime_mode(&runtime).0);
        let index = modes.iter().position(|m| *m == shown);
        match key {
            "left" | "right" if plain && !modes.is_empty() => {
                let next = match (index, key) {
                    (None, _) => 0,
                    (Some(i), "right") => (i + 1).min(modes.len() - 1),
                    (Some(i), _) => i.saturating_sub(1),
                };
                self.preview_permission(in_picker, Some(modes[next]), cx);
                true
            }
            "enter" | "space" => {
                if index.is_some() {
                    self.set_runtime_mode_from_picker(shown, cx);
                }
                true
            }
            "escape" => {
                if let Some(p) = self.picker.as_mut().filter(|_| in_picker) {
                    p.permissions_open = false;
                    p.permission_preview = None;
                } else {
                    self.permissions_chip_open = false;
                    self.permission_chip_preview = None;
                }
                cx.notify();
                true
            }
            _ => false,
        }
    }

    fn preview_permission(
        &mut self,
        in_picker: bool,
        mode: Option<&'static str>,
        cx: &mut Context<Self>,
    ) {
        if in_picker {
            if let Some(p) = self.picker.as_mut() {
                p.permission_preview = mode;
            }
        } else {
            self.permission_chip_preview = mode;
        }
        cx.notify();
    }

    /// Settings › Providers, where a provider is set up.
    fn open_provider_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_page = crate::settings::SettingsPage::Providers;
        if !self.settings_open {
            self.toggle_settings(cx);
        }
        cx.notify();
    }
}

/// A provider with `cwd`'s model catalog where the folder has one (`resolveProvidersForCwd`).
fn with_cwd_models(p: &crate::model::Provider, cwd: Option<&str>) -> crate::model::Provider {
    let mut p = p.clone();
    let models = cwd
        .and_then(|cwd| p.workspace_snapshots.iter().find(|s| s["cwd"] == cwd))
        .map(|s| s["models"].clone())
        .filter(Value::is_array);
    if let Some(models) = models
        && let Ok(models) = serde_json::from_value(models)
    {
        p.models = models;
    }
    p
}

/// `resolveModelPickerSelectedModel`: Antigravity's session default shows its real model.
fn active_slug(p: &crate::model::Provider, model: &str) -> String {
    if p.driver != "antigravity" || model != model_picker::ANTIGRAVITY_DEFAULT {
        return model.to_owned();
    }
    let available = || {
        p.models
            .iter()
            .filter(|m| m.slug != model_picker::ANTIGRAVITY_DEFAULT)
    };
    available()
        .find(|m| {
            m.aliases
                .iter()
                .any(|a| a == model_picker::ANTIGRAVITY_DEFAULT)
        })
        .or_else(|| available().find(|m| m.is_default))
        .map(|m| m.slug.clone())
        .unwrap_or_default()
}

fn query_of(app: &T3App, cx: &App) -> String {
    app.picker_search.read(cx).value().to_string()
}

fn no_effort(cx: &App) -> AnyElement {
    div()
        .h(px(32.))
        .flex()
        .items_center()
        .px_2()
        .text_sm()
        .text_color(cx.theme().colors.muted_foreground)
        .child(t("No effort levels"))
        .into_any_element()
}

/// A hint key (web: `Kbd`).
fn kbd(key: &str, cx: &App) -> Div {
    let c = cx.theme().colors;
    div()
        .h(px(20.))
        .min_w(px(20.))
        .px_1()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(c.foreground.opacity(0.07))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(c.muted_foreground)
        .child(key.to_owned())
}
