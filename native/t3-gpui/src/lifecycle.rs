//! Timeline rows for a thread's lifecycle (web: `V2LifecycleRow`, `TimelineV2EventRow`,
//! `TimelineSystemDivider`): subagents as rows behind their provider's avatar, runs of them as
//! one collapsible group, and handoffs, forks and interrupts as centered dividers.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::T3App;
use crate::i18n::{t, tc, tp, tv};
use crate::model::TurnItem;
use crate::provider_icon::{self, Badge, Entry, ProviderIcon, Surface};

const ACTIVE: [&str; 3] = ["pending", "running", "waiting"];

/// `STATUS_VISUALS`: a subagent status's label.
fn status_label(status: &str) -> String {
    tc(
        match status {
            "pending" => "Queued",
            "running" => "Running",
            "waiting" => "Waiting",
            "idle" => "Idle · resumable",
            "completed" => "Completed",
            "failed" => "Failed",
            _ => "Stopped",
        },
        "subagent status",
    )
}

/// `formatSubagentDisplayTitle`: no "Subagent:" prefix, and an agent path reads as its name.
pub(crate) fn display_title(title: &str) -> String {
    let title = title
        .get(..9)
        .filter(|p| p.eq_ignore_ascii_case("subagent:"))
        .map_or(title, |_| title[9..].trim_start());
    let Some(path) = title.strip_prefix("/root/") else {
        return title.to_owned();
    };
    let name = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .replace(['_'], " ");
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() {
        return title.to_owned();
    }
    name.split(' ')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `subagentCardDetail`: one line of the result or progress, without markdown links or bullets.
pub(crate) fn card_detail(detail: Option<&str>) -> Option<String> {
    static LINK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"!?\[([^\]]+)\]\((?:\\.|[^\\()]|\((?:\\.|[^\\()])*\))*\)").unwrap()
    });
    static BULLET: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?m)^[ \t]*[-*][ \t]+").unwrap());
    let detail = detail?;
    if detail.is_empty()
        || detail
            .get(..28)
            .is_some_and(|p| p.eq_ignore_ascii_case("child task ended with status"))
    {
        return None;
    }
    let text = LINK.replace_all(detail, "$1").replace('`', "");
    let text = BULLET.replace_all(&text, "");
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// `formatElapsedSeconds`.
fn elapsed_label(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    let minutes = seconds / 60;
    if minutes == 0 {
        return tv("{seconds}s", &[("seconds", &seconds.to_string())]);
    }
    let hours = minutes / 60;
    if hours == 0 {
        return tv(
            "{minutes}m {seconds}s",
            &[
                ("minutes", &minutes.to_string()),
                ("seconds", &format!("{:02}", seconds % 60)),
            ],
        );
    }
    tv(
        "{hours}h {minutes}m",
        &[
            ("hours", &hours.to_string()),
            ("minutes", &format!("{:02}", minutes % 60)),
        ],
    )
}

fn millis(value: &serde_json::Value) -> Option<i64> {
    value
        .as_str()?
        .parse::<jiff::Timestamp>()
        .ok()
        .map(|t| t.as_millisecond())
}

/// `deriveSubagentElapsedMs`: to now while it works, else to its completion.
fn elapsed_ms(status: &str, started: Option<i64>, completed: Option<i64>) -> Option<i64> {
    let end = if ACTIVE.contains(&status) {
        jiff::Timestamp::now().as_millisecond()
    } else {
        completed?
    };
    Some((end - started?).max(0))
}

/// `subagentGroupTiming`: from the first start to the last completion.
fn group_elapsed(items: &[&TurnItem]) -> Option<i64> {
    let started = items
        .iter()
        .filter_map(|i| millis(&i.raw["startedAt"]))
        .min();
    let live = items.iter().any(|i| ACTIVE.contains(&i.str("status")));
    let completed: Option<Vec<i64>> = items
        .iter()
        .map(|i| millis(&i.raw["completedAt"]))
        .collect();
    let end = completed.and_then(|c| c.into_iter().max());
    elapsed_ms(if live { "running" } else { "completed" }, started, end)
}

/// `summarizeSubagentStatuses`: "2 working · 1 done".
fn status_summary(items: &[&TurnItem]) -> String {
    let mut counts = [0usize; 5];
    for item in items {
        let slot = match item.str("status") {
            "pending" | "running" | "waiting" => 0,
            "completed" => 1,
            "failed" => 2,
            "idle" => 4,
            _ => 3,
        };
        counts[slot] += 1;
    }
    [
        "{count} working",
        "{count} done",
        "{count} failed",
        "{count} stopped",
        "{count} idle",
    ]
    .iter()
    .zip(counts)
    .filter(|(_, n)| *n > 0)
    .map(|(text, n)| tv(text, &[("count", &n.to_string())]))
    .collect::<Vec<_>>()
    .join(" · ")
}

/// A centered label between two rules (`TimelineSystemDivider`).
pub(crate) struct Divider {
    pub label: String,
    pub icon: Option<&'static str>,
    pub detail: Option<AnyElement>,
    pub separator: bool,
    pub wrap: bool,
    pub danger: bool,
    pub action: Option<(String, Box<dyn Fn(&mut Window, &mut App)>)>,
}

impl Divider {
    pub fn new(label: String) -> Self {
        Self {
            label,
            icon: None,
            detail: None,
            separator: true,
            wrap: false,
            danger: false,
            action: None,
        }
    }

    pub fn render(self, id: SharedString, cx: &App) -> AnyElement {
        let c = cx.theme().colors;
        let tone = if self.danger {
            c.danger
        } else {
            c.muted_foreground
        };
        let rule = || div().h(px(1.)).flex_1().bg(c.border.opacity(0.7));
        let label = h_flex()
            .flex_none()
            .gap(px(6.))
            .font_weight(FontWeight::MEDIUM)
            .children(self.icon.map(|i| crate::ui::icon(i).size(px(12.))))
            .child(self.label);
        let detail = self.detail.map(|d| {
            h_flex()
                .min_w_0()
                .opacity(0.7)
                .when(self.separator, |r| r.child("·\u{a0}"))
                .child(d)
        });
        let content = h_flex()
            .min_w_0()
            .gap(px(6.))
            .when(self.wrap, |r| r.flex_wrap().justify_center())
            .child(label)
            .children(detail);
        let pill = match self.action {
            Some((action, run)) => div()
                .id(id.clone())
                .min_w_0()
                .px(px(10.))
                .py_1()
                .rounded_full()
                .border_1()
                .border_color(c.border.opacity(0.7))
                .bg(c.background)
                .cursor_pointer()
                .hover(|d| d.bg(c.accent).text_color(c.foreground))
                .tooltip(move |window, cx| Tooltip::new(action.clone()).build(window, cx))
                .on_click(move |_, window, cx| run(window, cx))
                .child(content)
                .into_any_element(),
            None => div()
                .min_w_0()
                .px_2()
                .py_1()
                .rounded_full()
                .child(content.flex_wrap().justify_center())
                .into_any_element(),
        };
        h_flex()
            .min_w_0()
            .gap_2()
            .py_2()
            .text_size(px(11.))
            .text_color(tone)
            .child(rule())
            .child(pill)
            .child(rule())
            .into_any_element()
    }
}

impl T3App {
    /// Rows the web draws with `V2LifecycleRow`, or `None` for other items.
    pub(crate) fn render_lifecycle(
        &self,
        item: &TurnItem,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = SharedString::from(format!("lifecycle-{}", item.id));
        Some(match item.kind.as_str() {
            "subagent" => self.render_subagent_link(item, cx),
            "handoff" => self.render_handoff(item, cx),
            "run_interrupt_result" => {
                let mut divider = Divider::new(t("Run interrupted"));
                divider.icon = Some("circle-stop");
                divider.wrap = true;
                divider.detail = Some(
                    div()
                        .child(item.str("message").to_owned())
                        .into_any_element(),
                )
                .filter(|_| !item.str("message").is_empty());
                divider.render(id, cx)
            }
            "fork" => {
                let from_run = item.raw["source"]["type"] == "run";
                let related = if from_run {
                    item.raw["source"]["threadId"].as_str()
                } else {
                    item.raw["targetThreadId"].as_str()
                }
                .unwrap_or("")
                .to_owned();
                let mut divider = Divider::new(t(if from_run {
                    "Forked from conversation"
                } else {
                    "Conversation fork"
                }));
                divider.icon = Some("git-fork");
                let env = self.env().map(|e| e.key.clone()).unwrap_or_default();
                let app = cx.weak_entity();
                divider.action = Some((
                    t(if from_run {
                        "Open source conversation"
                    } else {
                        "Open fork"
                    }),
                    Box::new(move |_, cx| {
                        app.update(cx, |this, cx| {
                            this.select_thread(env.clone(), related.clone(), cx)
                        })
                        .ok();
                    }),
                ));
                divider.render(id, cx)
            }
            _ => return None,
        })
    }

    /// The entry a subagent's avatar shows; a task in a linked environment the server does not
    /// list here shows the fallback bot.
    fn subagent_entry(&self, item: &TurnItem) -> Option<Entry> {
        let instance = item.str("providerInstanceId");
        let config = self.config();
        if let Some(p) = config.providers.iter().find(|p| p.instance_id == instance) {
            return Some(Entry::new(p, &config.settings));
        }
        (item.raw["remoteChild"].is_null() && !item.str("driver").is_empty())
            .then(|| Entry::unknown(instance, Some(item.str("driver"))))
    }

    /// `SubagentAvatar`: the provider's logo in a ringed circle, with the status as a dot.
    fn subagent_avatar(&self, item: &TurnItem, status: Option<&str>, cx: &App) -> AnyElement {
        let c = cx.theme().colors;
        let tokens = crate::web_theme::current(cx);
        let entries = self.config().provider_entries();
        let any_badge = provider_icon::any_badge(&entries);
        let icon = match self.subagent_entry(item) {
            Some(entry) => ProviderIcon::new(&entry)
                .size(px(14.))
                .badge(entry.show_badge(&entries), Badge::Compact)
                .into_any_element(),
            None => crate::ui::icon("bot")
                .size(px(14.))
                .text_color(c.muted_foreground)
                .into_any_element(),
        };
        let dot = status.map(|status| match status {
            "pending" | "running" | "waiting" => c.info,
            "completed" => c.success,
            "failed" => c.danger,
            "idle" => c.muted_foreground.opacity(0.5),
            _ => c.muted_foreground.opacity(0.6),
        });
        div()
            .relative()
            .flex_none()
            .size(px(28.))
            .m(px(-2.))
            .p(px(2.))
            .rounded_full()
            .bg(tokens.background)
            .child(
                div()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(c.border.opacity(0.7))
                    .bg(tokens.muted)
                    .child(icon),
            )
            .children(dot.map(|color| {
                div()
                    .absolute()
                    .right(px(1.))
                    .map(|d| {
                        if any_badge {
                            d.top(px(1.))
                        } else {
                            d.bottom(px(1.))
                        }
                    })
                    .size(px(12.))
                    .rounded_full()
                    .border_2()
                    .border_color(tokens.background)
                    .bg(color)
            }))
            .into_any_element()
    }

    /// Re-renders in a second while a timer shows (shared with "Working for").
    pub(crate) fn tick_each_second(&self, cx: &mut Context<Self>) {
        if !self.working_tick.replace(true) {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                this.update(cx, |app, cx| {
                    app.working_tick.set(false);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
    }

    /// `SubagentTimelineLink`: avatar, title and latest detail, status and elapsed time; a click
    /// opens the child thread.
    pub(crate) fn render_subagent_link(
        &self,
        item: &TurnItem,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let status = item.str("status").to_owned();
        let title = display_title(match item.str("title") {
            "" => "Subagent",
            title => title,
        });
        let result = item.raw["result"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let progress = item.raw["progress"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let settled = matches!(
            status.as_str(),
            "completed" | "failed" | "cancelled" | "interrupted"
        );
        let detail = card_detail(if settled {
            result.or(progress)
        } else {
            progress.or(result)
        });
        let failed = status == "failed";
        let tone = if failed { c.danger } else { c.muted_foreground };
        let label = status_label(&status);
        let elapsed = elapsed_ms(
            &status,
            millis(&item.raw["startedAt"]),
            millis(&item.raw["completedAt"]),
        );
        if ACTIVE.contains(&status.as_str()) {
            self.tick_each_second(cx);
        }
        let child = item.raw["childThreadId"].as_str().map(str::to_owned);
        let remote = item.raw["remoteChild"]["label"].as_str().map(str::to_owned);
        let card = self.subagent_card(item, cx);
        let env = self.env().map(|e| e.key.clone()).unwrap_or_default();
        h_flex()
            .id(SharedString::from(format!("subagent-{}", item.id)))
            .w_full()
            .min_w_0()
            .gap(px(10.))
            .px_2()
            .py(px(6.))
            .rounded_md()
            .tooltip(move |window, cx| {
                let card = card.clone();
                Tooltip::element(move |_, _| card.clone().render()).build(window, cx)
            })
            .child(self.subagent_avatar(item, Some(&status), cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(c.foreground)
                                    .child(title),
                            )
                            .children(remote.map(|label| {
                                div()
                                    .flex_none()
                                    .text_xs()
                                    .text_color(c.muted_foreground)
                                    .child(tv("on {environment}", &[("environment", &label)]))
                            })),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .line_height(relative(1.625))
                            .text_color(tone)
                            .child(detail.clone().unwrap_or_else(|| label.clone())),
                    ),
            )
            .when(detail.is_some() && status != "completed", |row| {
                row.child(div().flex_none().text_xs().text_color(tone).child(label))
            })
            .children(elapsed.map(|ms| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(c.muted_foreground)
                    .child(elapsed_label(ms))
            }))
            .when_some(child, |row, child| {
                let group = SharedString::from(format!("subagent-row-{}", item.id));
                row.group(group.clone())
                    .cursor_pointer()
                    .hover(|d| d.bg(c.accent.opacity(0.2)))
                    .child(
                        div()
                            .flex_none()
                            .text_color(c.muted_foreground.opacity(0.6))
                            .group_hover(group, |s| s.text_color(c.foreground))
                            .child(crate::ui::icon("chevron-right").size(px(14.))),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_thread(env.clone(), child.clone(), cx)
                    }))
            })
            .into_any_element()
    }

    /// What the subagent hover card shows (`SubagentTooltipContent`).
    fn subagent_card(&self, item: &TurnItem, cx: &App) -> SubagentCard {
        let raw = &item.raw;
        let config = self.config();
        let entries = config.provider_entries();
        let entry = self.subagent_entry(item);
        let model = raw["executedModel"]
            .as_str()
            .or(raw["model"].as_str())
            .or(raw["modelSelection"]["model"].as_str())
            .map(str::trim)
            .filter(|m| !m.is_empty());
        let instance = item.str("providerInstanceId");
        let model_label = match model {
            Some(m) => config
                .providers
                .iter()
                .find(|p| p.instance_id == instance)
                .and_then(|p| p.models.iter().find(|o| o.slug == m))
                .map_or_else(|| m.to_owned(), |o| o.name.clone()),
            None => t("Not reported"),
        };
        let badge = entry.as_ref().is_some_and(|e| e.show_badge(&entries));
        let shell = self.env().map(|e| &e.shell);
        let thread = |id: Option<&str>| {
            let id = id?;
            shell?.threads.iter().find(|t| t.id == id)
        };
        let child = thread(raw["childThreadId"].as_str());
        let parent_worktree =
            thread(self.selected.as_deref()).and_then(|t| t.worktree_path.clone());
        let workspace = child
            .and_then(|c| c.worktree_path.clone())
            .filter(|w| Some(w) != parent_worktree.as_ref())
            .map(|w| w.rsplit('/').next().unwrap_or(&w).to_owned());
        let status = item.str("status").to_owned();
        SubagentCard {
            title: display_title(
                child
                    .map(|c| c.title.as_str())
                    .filter(|t| !t.is_empty())
                    .unwrap_or(match item.str("title") {
                        "" => "Subagent",
                        title => title,
                    }),
            ),
            model: match (&entry, badge) {
                (Some(e), true) => format!("{model_label} · {}", e.display_name),
                _ => model_label,
            },
            accent_badge: badge && entry.as_ref().is_some_and(|e| e.accent.is_some()),
            entry,
            elapsed: elapsed_ms(
                &status,
                millis(&raw["startedAt"]),
                millis(&raw["completedAt"]),
            )
            .map(elapsed_label),
            status,
            workspace,
            preview: crate::timeline::subagent_preview(
                item.str("status"),
                raw["result"].as_str(),
                raw["progress"].as_str(),
            ),
            colors: CardColors::new(cx),
        }
    }

    /// `V2SubagentGroup`: subagents one turn started, as a stack of avatars that opens to them.
    pub(crate) fn render_subagent_group(
        &self,
        id: &str,
        items: &[&TurnItem],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = cx.theme().colors;
        let key = format!("subagent-group:{id}");
        let expanded = self.expanded.contains(&key);
        let active = items.iter().any(|i| ACTIVE.contains(&i.str("status")));
        let failed = items.iter().any(|i| i.str("status") == "failed");
        if active {
            self.tick_each_second(cx);
        }
        let single = items.len() == 1;
        let avatars = h_flex()
            .flex_none()
            .children(items.iter().take(3).enumerate().map(|(i, item)| {
                div()
                    .when(i > 0, |d| d.ml(px(-6.)))
                    .child(self.subagent_avatar(item, single.then(|| item.str("status")), cx))
            }));
        let more = (items.len() > 3).then(|| {
            div()
                .ml(px(-6.))
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(c.muted)
                .text_size(px(10.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c.muted_foreground)
                .child(format!("+{}", items.len() - 3))
        });
        let summary_tone = if active {
            c.info
        } else if failed {
            c.danger
        } else {
            c.muted_foreground
        };
        let header = h_flex()
            .id(SharedString::from(key.clone()))
            .w_full()
            .min_w_0()
            .gap(px(10.))
            .py_2()
            .pr(px(13.))
            .cursor_pointer()
            .text_color(if expanded || active {
                c.foreground
            } else {
                c.muted_foreground
            })
            .when(!(expanded || active), |d| {
                d.opacity(0.55).hover(|d| d.opacity(1.))
            })
            .child(avatars.children(more))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).child(tp(
                        "{count, plural, one {{count} subagent} other {{count} subagents}}",
                        items.len(),
                        &[],
                    )))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(10.))
                            .text_color(summary_tone)
                            .child(status_summary(items)),
                    ),
            )
            .children(group_elapsed(items).map(|ms| {
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(c.muted_foreground)
                    .child(elapsed_label(ms))
            }))
            .child(
                crate::ui::icon(if expanded {
                    "chevron-up"
                } else {
                    "chevron-down"
                })
                .size(px(14.))
                .text_color(c.muted_foreground),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.expanded.remove(&key) {
                    this.expanded.insert(key.clone());
                }
                cx.notify();
            }));
        v_flex()
            .child(header)
            .when(expanded, |col| {
                col.child(
                    v_flex()
                        .mt_1()
                        .mb_1()
                        .p_1()
                        .rounded_lg()
                        .border_1()
                        .border_color(c.border.opacity(0.6))
                        .bg(crate::web_theme::current(cx).card.opacity(0.3))
                        .children(items.iter().map(|item| self.render_subagent_link(item, cx))),
                )
            })
            .into_any_element()
    }

    /// `HandoffRow`: "Context handoff", then where the context came from and went.
    fn render_handoff(&self, item: &TurnItem, cx: &mut Context<Self>) -> AnyElement {
        let (from, to) = self.thread.handoff_endpoints(&item.raw);
        let entries = self.config().provider_entries();
        let endpoint = |instance: &str, model: Option<&str>, cx: &App| {
            let entry = entries
                .iter()
                .find(|e| e.instance_id == instance)
                .cloned()
                .unwrap_or_else(|| Entry::unknown(instance, None));
            let badge = entry.show_badge(&entries);
            let model = model.map(str::trim).filter(|m| !m.is_empty());
            let label = model
                .and_then(|m| {
                    self.config()
                        .providers
                        .iter()
                        .find(|p| p.instance_id == instance)?
                        .models
                        .iter()
                        .find(|o| o.slug == m)
                        .map(|o| o.name.clone())
                })
                .or_else(|| model.map(str::to_owned))
                .unwrap_or_else(|| entry.display_name.clone());
            let tip = format!("{} · {label}", entry.display_name);
            h_flex()
                .id(SharedString::from(format!(
                    "handoff-{}-{instance}",
                    item.id
                )))
                .min_w_0()
                .gap(px(6.))
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .child(
                    ProviderIcon::new(&entry)
                        .size(px(14.))
                        .badge(badge, Badge::Compact)
                        .opacity(if badge { 0.6 } else { 1. })
                        .on(Surface::Background),
                )
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(provider_icon::text_color(&entry.driver, cx))
                        .child(label),
                )
        };
        let last = from.len().saturating_sub(1);
        let detail = h_flex()
            .min_w_0()
            .flex_wrap()
            .justify_center()
            .gap(px(6.))
            .children(from.iter().enumerate().map(|(i, (instance, model))| {
                h_flex()
                    .min_w_0()
                    .child(endpoint(instance, model.as_deref(), cx))
                    .when(i < last, |d| d.child(div().ml(px(2.)).child(",")))
            }))
            .when(!from.is_empty(), |d| {
                d.child(crate::ui::icon("arrow-right").size(px(12.)))
            })
            .child(endpoint(&to.0, to.1.as_deref(), cx));
        let mut divider = Divider::new(t("Context handoff"));
        divider.icon = Some("arrow-right-left");
        divider.separator = false;
        divider.danger = item.str("status") == "failed";
        divider.detail = Some(detail.into_any_element());
        divider.render(SharedString::from(format!("lifecycle-{}", item.id)), cx)
    }
}

impl T3App {
    /// `ProviderSubagentBar`: a provider-native subagent takes no messages, so its composer is a
    /// bar naming its model, how its work went, and the way back to the parent.
    pub(crate) fn render_subagent_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.thread.is_native_subagent() {
            return None;
        }
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        let selection = &self.thread.app_thread["modelSelection"];
        let instance = selection["instanceId"].as_str().unwrap_or("");
        let config = self.config();
        let provider = config.providers.iter().find(|p| p.instance_id == instance);
        let entries = config.provider_entries();
        let entry = provider.map(|p| Entry::new(p, &config.settings));
        let model = selection["model"].as_str().unwrap_or("");
        let label = provider
            .and_then(|p| p.models.iter().find(|m| m.slug == model))
            .map(|m| m.name.clone())
            .unwrap_or_else(|| model.to_owned());
        let status = self.thread.native_subagent_status();
        if status
            .as_ref()
            .is_some_and(|(s, _, _)| ACTIVE.contains(&s.as_str()))
        {
            self.tick_each_second(cx);
        }
        let parent = self.thread.app_thread["lineage"]["parentThreadId"]
            .as_str()
            .map(str::to_owned);
        let env = self.env().map(|e| e.key.clone()).unwrap_or_default();
        Some(
            h_flex()
                .w_full()
                .min_h(px(48.))
                .gap_3()
                .py_2()
                .pl(px(20.))
                .pr_2()
                .rounded(px(16.))
                .border_1()
                .border_color(web.composer_outline)
                .bg(web.composer)
                .text_sm()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_3()
                        .child(
                            h_flex()
                                .min_w_0()
                                .gap_2()
                                .children(entry.map(|entry| {
                                    ProviderIcon::new(&entry)
                                        .size(px(16.))
                                        .badge(entry.show_badge(&entries), Badge::Bar)
                                        .on(Surface::Composer)
                                }))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(c.foreground)
                                        .child(label),
                                ),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(c.muted_foreground)
                                .child(native_status_label(status)),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(c.muted_foreground)
                        .child(t("Runs on its own")),
                )
                .children(parent.map(|parent| {
                    Button::new("subagent-open-parent")
                        .small()
                        .ghost()
                        .icon(crate::ui::icon("arrow-up-left"))
                        .label(t("Open parent"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_thread(env.clone(), parent.clone(), cx)
                        }))
                }))
                .into_any_element(),
        )
    }
}

/// `formatProviderSubagentStatus`: "Working 1m 3s", "Completed in 12s", or the bare status.
fn native_status_label(status: Option<(String, Option<String>, Option<String>)>) -> String {
    let Some((status, started, completed)) = status else {
        return t("Starting");
    };
    let label = t(match status.as_str() {
        "idle" => "Idle",
        "pending" | "running" => "Working",
        "waiting" => "Waiting",
        "completed" => "Completed",
        "interrupted" => "Interrupted",
        "failed" => "Failed",
        _ => "Cancelled",
    });
    let live = ACTIVE.contains(&status.as_str());
    if !live && status != "completed" {
        return label;
    }
    let parse = |s: Option<String>| {
        s?.parse::<jiff::Timestamp>()
            .ok()
            .map(|t| t.as_millisecond())
    };
    let end = if live {
        Some(jiff::Timestamp::now().as_millisecond())
    } else {
        parse(completed)
    };
    let Some((start, end)) = parse(started).zip(end) else {
        return label;
    };
    let elapsed = crate::timeline::format_duration(((end - start) / 1000 * 1000).max(1000));
    let vars = [("label", label.as_str()), ("elapsed", elapsed.as_str())];
    if live {
        tv("{label} {elapsed}", &vars)
    } else {
        tv("{label} in {elapsed}", &vars)
    }
}

#[derive(Clone)]
struct CardColors {
    foreground: Hsla,
    muted: Hsla,
    info: Hsla,
    error: Hsla,
    success: Hsla,
}

impl CardColors {
    fn new(cx: &App) -> Self {
        let c = cx.theme().colors;
        let web = crate::web_theme::current(cx);
        Self {
            foreground: c.foreground,
            muted: c.muted_foreground,
            info: c.info,
            error: web.error_foreground,
            success: c.success,
        }
    }
}

/// `SubagentTooltipContent` in a `ThreadHoverCard`.
#[derive(Clone)]
struct SubagentCard {
    title: String,
    entry: Option<Entry>,
    accent_badge: bool,
    model: String,
    status: String,
    elapsed: Option<String>,
    workspace: Option<String>,
    preview: Option<String>,
    colors: CardColors,
}

impl SubagentCard {
    fn render(self) -> AnyElement {
        let c = self.colors;
        let working = matches!(
            self.status.as_str(),
            "running" | "in_progress" | "pending" | "waiting"
        );
        let failed = matches!(self.status.as_str(), "failed" | "error");
        let (icon, tone) = if working {
            ("circle-dashed", c.info)
        } else if failed {
            ("circle-x", c.error)
        } else if self.status == "completed" {
            ("check", c.success)
        } else {
            ("circle-dashed", c.muted)
        };
        let status = match self.status.as_str() {
            s @ ("idle" | "pending" | "running" | "waiting" | "completed" | "failed"
            | "cancelled" | "interrupted") => tc(s, "subagent status"),
            other => other.replace('_', " "),
        };
        let row = |icon: AnyElement, text: String| {
            h_flex()
                .min_w_0()
                .gap_2()
                .child(icon)
                .child(div().min_w_0().truncate().child(text))
        };
        let lucide = |name: &str| {
            crate::ui::icon(name)
                .size(px(12.))
                .flex_none()
                .into_any_element()
        };
        v_flex()
            .min_w_0()
            .max_w(px(320.))
            .gap_2()
            .px_1()
            .py_2()
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.foreground)
                    .child(self.title),
            )
            .child(
                v_flex()
                    .gap(px(6.))
                    .pl(px(2.))
                    .text_xs()
                    .text_color(c.muted)
                    .child(
                        row(
                            match &self.entry {
                                Some(entry) => ProviderIcon::new(entry)
                                    .size(px(12.))
                                    .opacity(0.6)
                                    .badge(self.accent_badge, Badge::Compact)
                                    .into_any_element(),
                                None => lucide("bot"),
                            },
                            self.model,
                        )
                        .text_color(c.foreground.opacity(0.75)),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .gap_4()
                            .child(
                                h_flex()
                                    .gap_1()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tone)
                                    .child(lucide(icon))
                                    .child(status),
                            )
                            .children(self.elapsed),
                    )
                    .children(self.workspace.map(|w| row(lucide("folder"), w)))
                    .children(self.preview.map(|p| row(lucide("terminal"), p))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{card_detail, display_title, elapsed_label, native_status_label};
    use crate::model::ThreadView;
    use serde_json::json;

    #[test]
    fn native_subagent_status_like_the_web() {
        assert_eq!(native_status_label(None), "Starting");
        let done = Some((
            "completed".to_owned(),
            Some("2026-01-01T00:00:00Z".to_owned()),
            Some("2026-01-01T00:00:12.400Z".to_owned()),
        ));
        assert_eq!(native_status_label(done), "Completed in 12s");
        assert_eq!(
            native_status_label(Some(("failed".into(), None, None))),
            "Failed"
        );

        let mut view = ThreadView::default();
        view.apply(&json!({"kind": "snapshot", "snapshotSequence": 1, "projection": {
            "runs": [], "attempts": [], "visibleTurnItems": [],
            "thread": {"lineage": {"relationshipToParent": "subagent"}, "creationSource": "provider"},
            "nodes": [{"id": "n", "kind": "root_turn", "runId": null, "status": "running"}]}}));
        assert!(view.is_native_subagent());
        assert_eq!(view.native_subagent_status().unwrap().0, "running");
        view.apply(
            &json!({"kind": "event", "event": {"type": "node.updated", "payload":
            {"id": "n", "kind": "root_turn", "runId": null, "status": "completed"}}}),
        );
        assert_eq!(view.native_subagent_status().unwrap().0, "completed");
    }

    #[test]
    fn titles_like_the_web() {
        assert_eq!(display_title("Subagent: Scout"), "Scout");
        assert_eq!(display_title("/root/agents/code_reviewer"), "Code Reviewer");
        assert_eq!(display_title("Plain"), "Plain");
    }

    #[test]
    fn card_details_like_the_web() {
        assert_eq!(
            card_detail(Some("- see [file](a/b.rs) `x`\n- done")).as_deref(),
            Some("see file x done")
        );
        assert_eq!(
            card_detail(Some("Child task ended with status failed")),
            None
        );
        assert_eq!(card_detail(None), None);
    }

    #[test]
    fn elapsed_like_the_web() {
        assert_eq!(elapsed_label(5_400), "5s");
        assert_eq!(elapsed_label(65_000), "1m 05s");
        assert_eq!(elapsed_label(3_660_000), "1h 01m");
    }
}
