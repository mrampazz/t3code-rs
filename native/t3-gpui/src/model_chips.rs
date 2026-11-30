//! `model:<instance>/<slug>` mentions in chat text draw as the web's model chips
//! (`ModelMentionChip`, `collectComposerModelMentions`): the provider's logo and the model's
//! name in the logo's hue; a click shows the model, its provider and the mention as written.
//! Mentions are found only in prose, never in code or link text, and become `t3-model:` links
//! the plugin draws, since a markdown plugin can only replace whole nodes.

use std::borrow::Cow;

use gpui_kit::component::popover::Popover;
use gpui_kit::component::text::{MarkdownNode, MarkdownParseContext, MarkdownPlugin};
use gpui_kit::component::{ActiveTheme, Selectable, v_flex};
use gpui_kit::*;

use crate::T3App;

const NODE: &str = "model-mention";
const SCHEME: &str = "t3-model:";

/// One mention: byte range in the text, instance and model.
#[derive(Debug, PartialEq)]
struct Mention {
    start: usize,
    end: usize,
    instance: String,
    model: String,
}

/// `trimModelSlug`: sentence punctuation and unbalanced closing brackets belong to the prose.
fn trim_slug(slug: &str) -> &str {
    let count = |c: char| slug.matches(c).count() as isize;
    let mut excess = [
        (')', count(')') - count('(')),
        (']', count(']') - count('[')),
    ];
    let mut end = slug.len();
    while let Some(last) = slug[..end].chars().next_back() {
        if ".;:!?".contains(last) {
            end -= 1;
            continue;
        }
        let Some((_, left)) = excess.iter_mut().find(|(c, _)| *c == last) else {
            break;
        };
        if *left <= 0 {
            break;
        }
        *left -= 1;
        end -= 1;
    }
    &slug[..end]
}

/// `collectComposerModelMentions` over one run of prose.
fn mentions(text: &str) -> Vec<Mention> {
    let mut out = vec![];
    for (start, _) in text.match_indices("model:") {
        // `(?<![^\s,(["'])`: only at the start or after space or opening punctuation.
        if text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| !(c.is_whitespace() || ",([\"'".contains(c)))
        {
            continue;
        }
        let rest = &text[start + "model:".len()..];
        let instance_len = rest
            .char_indices()
            .find(|&(i, c)| {
                !(if i == 0 {
                    c.is_ascii_alphabetic()
                } else {
                    c.is_ascii_alphanumeric() || c == '_' || c == '-'
                })
            })
            .map_or(rest.len(), |(i, _)| i);
        if instance_len == 0 || !rest[instance_len..].starts_with('/') {
            continue;
        }
        let slug_start = instance_len + 1;
        let raw = &rest[slug_start..];
        let raw = &raw[..raw
            .find(|c: char| c.is_whitespace() || ",\"'".contains(c))
            .unwrap_or(raw.len())];
        let model = trim_slug(raw);
        if model.is_empty() {
            continue;
        }
        out.push(Mention {
            start,
            end: start + "model:".len() + slug_start + model.len(),
            instance: rest[..instance_len].to_owned(),
            model: model.to_owned(),
        });
    }
    out
}

/// Byte ranges of the prose in `markdown`: text outside code, links and HTML.
fn prose_ranges(markdown: &str) -> Vec<(usize, usize)> {
    use markdown::mdast::Node;
    fn walk(node: &Node, out: &mut Vec<(usize, usize)>) {
        match node {
            Node::Text(_) => {
                if let Some(p) = node.position() {
                    out.push((p.start.offset, p.end.offset));
                }
            }
            Node::Link(_) | Node::LinkReference(_) | Node::InlineCode(_) | Node::Code(_) => {}
            _ => {
                for child in node.children().into_iter().flatten() {
                    walk(child, out);
                }
            }
        }
    }
    let mut out = vec![];
    if let Ok(root) = markdown::to_mdast(markdown, &markdown::ParseOptions::gfm()) {
        walk(&root, &mut out);
    }
    out
}

/// The markdown with each prose mention turned into a `t3-model:` link for the plugin.
pub fn link_mentions(markdown: &str) -> Cow<'_, str> {
    if !markdown.contains("model:") {
        return Cow::Borrowed(markdown);
    }
    let mut found: Vec<Mention> = vec![];
    for (from, to) in prose_ranges(markdown) {
        found.extend(mentions(&markdown[from..to]).into_iter().map(|m| Mention {
            start: m.start + from,
            end: m.end + from,
            ..m
        }));
    }
    if found.is_empty() {
        return Cow::Borrowed(markdown);
    }
    let mut out = String::with_capacity(markdown.len() + found.len() * 24);
    let mut cursor = 0;
    for m in found {
        let source = &markdown[m.start..m.end];
        out.push_str(&markdown[cursor..m.start]);
        out.push_str(&format!(
            "[{}](<{SCHEME}{}/{}>)",
            source.replace('[', "\\[").replace(']', "\\]"),
            m.instance,
            m.model
        ));
        cursor = m.end;
    }
    out.push_str(&markdown[cursor..]);
    Cow::Owned(out)
}

/// (instance, model, the mention as written)
struct ModelLink(String, String, String);

pub struct ModelChips(pub WeakEntity<T3App>);

impl MarkdownPlugin for ModelChips {
    fn name(&self) -> &str {
        NODE
    }

    fn parse(
        &self,
        node: &markdown::mdast::Node,
        _: &MarkdownParseContext<'_>,
    ) -> Option<MarkdownNode> {
        let markdown::mdast::Node::Link(link) = node else {
            return None;
        };
        let (instance, model) = link.url.strip_prefix(SCHEME)?.split_once('/')?;
        let source = format!("model:{instance}/{model}");
        Some(
            MarkdownNode::new(
                NODE,
                ModelLink(instance.to_owned(), model.to_owned(), source.clone()),
            )
            .text(source.clone())
            .markdown(source),
        )
    }

    fn render(&self, node: &MarkdownNode, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(ModelLink(instance, model, source)) = node.data::<ModelLink>() else {
            return div().into_any_element();
        };
        let resolved = self.0.upgrade().and_then(|app| {
            let config = app.read(cx).config();
            let provider = config
                .providers
                .iter()
                .find(|p| &p.instance_id == instance)?;
            let option = provider.models.iter().find(|m| &m.slug == model)?;
            Some((
                crate::provider_icon::Entry::new(provider, &config.settings),
                option.name.clone(),
            ))
        });
        // An unknown model stays the text it was written as.
        let Some((entry, label)) = resolved else {
            return div().child(source.clone()).into_any_element();
        };
        let ink = crate::provider_icon::logo_color(&entry.driver)
            .map(|logo| model_accent(logo, cx))
            .unwrap_or(cx.theme().colors.foreground);
        let chip = ChipTrigger(crate::ui::context_chip(
            SharedString::from(format!("model-chip-{source}")),
            ink,
            crate::provider_icon::ProviderIcon::new(&entry).size(px(16.)),
            label.clone(),
        ));
        let (provider, source) = (entry.display_name.clone(), source.clone());
        Popover::new(SharedString::from(format!("model-chip-popover-{source}")))
            .trigger(chip)
            .content(move |_, _, cx| {
                let muted = cx.theme().colors.muted_foreground;
                v_flex()
                    .p_2()
                    .gap_1()
                    .text_sm()
                    .child(div().font_weight(FontWeight::MEDIUM).child(label.clone()))
                    .child(div().text_color(muted).child(provider.clone()))
                    .child(
                        div()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(muted)
                            .child(source.clone()),
                    )
            })
            .into_any_element()
    }
}

/// Lets a chip open a popover; it shows no selected state.
#[derive(IntoElement)]
struct ChipTrigger(Stateful<Div>);

impl Selectable for ChipTrigger {
    fn selected(self, _: bool) -> Self {
        self
    }

    fn is_selected(&self) -> bool {
        false
    }
}

impl RenderOnce for ChipTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.0
    }
}

/// `contextChipAccentWithHueOf("model", logo)`: the model chip's lightness, solved per theme for
/// contrast, with the logo's chroma and hue.
fn model_accent(logo: Hsla, cx: &App) -> Hsla {
    let base: Hsla = rgb(if cx.theme().mode.is_dark() {
        0x928a07
    } else {
        0x726b00
    })
    .into();
    let (l, _, _) = oklch(base);
    let (_, c, h) = oklch(logo);
    from_oklch(l, c, h)
}

fn oklch(color: Hsla) -> (f32, f32, f32) {
    let c = Rgba::from(color);
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let (r, g, b) = (lin(c.r), lin(c.g), lin(c.b));
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let ok_l = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (ok_l, a.hypot(bb), bb.atan2(a))
}

fn from_oklch(l: f32, c: f32, h: f32) -> Hsla {
    let (a, b) = (c * h.cos(), c * h.sin());
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let gamma = |v: f32| {
        let v = v.clamp(0., 1.);
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        }
    };
    Rgba {
        r: gamma(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        g: gamma(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_),
        b: gamma(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
        a: 1.,
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::{link_mentions, mentions, trim_slug};

    #[test]
    fn finds_mentions_like_the_web() {
        let found = mentions("use model:codex/gpt-5.5, then (model:pi/a/b).");
        let got: Vec<(&str, &str)> = found
            .iter()
            .map(|m| (m.instance.as_str(), m.model.as_str()))
            .collect();
        assert_eq!(got, [("codex", "gpt-5.5"), ("pi", "a/b")]);
        assert!(mentions("remodel:codex/x").is_empty());
        assert!(mentions("model:9x/y").is_empty());
        assert_eq!(trim_slug("GPT-6.1-Sol[1m]."), "GPT-6.1-Sol[1m]");
        assert_eq!(trim_slug("foo(bar))"), "foo(bar)");
    }

    #[test]
    fn links_only_prose() {
        assert_eq!(
            link_mentions("ask model:codex/gpt-5 now"),
            "ask [model:codex/gpt-5](<t3-model:codex/gpt-5>) now"
        );
        assert_eq!(link_mentions("`model:codex/gpt-5`"), "`model:codex/gpt-5`");
        assert_eq!(
            link_mentions("[model:codex/x](https://e.com)"),
            "[model:codex/x](https://e.com)"
        );
        assert_eq!(link_mentions("no mention"), "no mention");
    }
}
