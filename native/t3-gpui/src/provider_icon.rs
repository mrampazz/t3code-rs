//! Provider marks as the web draws them (`ProviderInstanceIcon`, `providerInstanceDisplay.ts`,
//! `AcpRegistryIcon`): the driver's logo, an ACP registry agent's own icon, or the instance's
//! initials, with an initials badge where instances of one driver need telling apart.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, RwLock};

use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use serde_json::Value;

use crate::model::{Provider, ServerConfig};

/// `assets/providers`, written by `scripts/provider-logos.ts`.
const LOGOS: &[(&str, &[u8])] = &[
    (
        "acpRegistry-dark.svg",
        include_bytes!("../assets/providers/acpRegistry-dark.svg"),
    ),
    (
        "acpRegistry-light.svg",
        include_bytes!("../assets/providers/acpRegistry-light.svg"),
    ),
    (
        "anthropic-dark.svg",
        include_bytes!("../assets/providers/anthropic-dark.svg"),
    ),
    (
        "anthropic-light.svg",
        include_bytes!("../assets/providers/anthropic-light.svg"),
    ),
    (
        "antigravity.svg",
        include_bytes!("../assets/providers/antigravity.svg"),
    ),
    (
        "claudeAgent.svg",
        include_bytes!("../assets/providers/claudeAgent.svg"),
    ),
    (
        "codex-dark.svg",
        include_bytes!("../assets/providers/codex-dark.svg"),
    ),
    (
        "codex-light.svg",
        include_bytes!("../assets/providers/codex-light.svg"),
    ),
    (
        "cursor-dark.svg",
        include_bytes!("../assets/providers/cursor-dark.svg"),
    ),
    (
        "cursor-light.svg",
        include_bytes!("../assets/providers/cursor-light.svg"),
    ),
    (
        "fx-dark.svg",
        include_bytes!("../assets/providers/fx-dark.svg"),
    ),
    (
        "fx-light.svg",
        include_bytes!("../assets/providers/fx-light.svg"),
    ),
    (
        "grok-dark.svg",
        include_bytes!("../assets/providers/grok-dark.svg"),
    ),
    (
        "grok-light.svg",
        include_bytes!("../assets/providers/grok-light.svg"),
    ),
    ("kiro.svg", include_bytes!("../assets/providers/kiro.svg")),
    ("muse.svg", include_bytes!("../assets/providers/muse.svg")),
    (
        "ollama-dark.svg",
        include_bytes!("../assets/providers/ollama-dark.svg"),
    ),
    (
        "ollama-light.svg",
        include_bytes!("../assets/providers/ollama-light.svg"),
    ),
    (
        "openai-dark.svg",
        include_bytes!("../assets/providers/openai-dark.svg"),
    ),
    (
        "openai-light.svg",
        include_bytes!("../assets/providers/openai-light.svg"),
    ),
    (
        "opencode-dark.svg",
        include_bytes!("../assets/providers/opencode-dark.svg"),
    ),
    (
        "opencode-light.svg",
        include_bytes!("../assets/providers/opencode-light.svg"),
    ),
    (
        "openrouter-dark.svg",
        include_bytes!("../assets/providers/openrouter-dark.svg"),
    ),
    (
        "openrouter-light.svg",
        include_bytes!("../assets/providers/openrouter-light.svg"),
    ),
    (
        "pi-dark.svg",
        include_bytes!("../assets/providers/pi-dark.svg"),
    ),
    (
        "pi-light.svg",
        include_bytes!("../assets/providers/pi-light.svg"),
    ),
];

const ACP_CDN: &str = "cdn.agentclientprotocol.com";
const ACP_MAX_ICON_BYTES: usize = 512 * 1024;

/// Fetched ACP registry icons by URL; `None` marks one that failed, so it is not retried.
static ACP_ICONS: LazyLock<RwLock<HashMap<String, Option<AcpIcon>>>> =
    LazyLock::new(Default::default);
static ACP_PENDING: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(Default::default);

#[derive(Clone)]
enum AcpIcon {
    /// Served at `acp-icons/<url>` so `svg()` can tint it, as the web's color filter does.
    Svg,
    Raster(Arc<Image>),
}

/// The Lucide catalog plus the provider logos and fetched registry icons.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(name) = path.strip_prefix("providers/") {
            return Ok(LOGOS
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, bytes)| Cow::Borrowed(*bytes)));
        }
        // Filled bolts for Fast (lucide has the outline only; the web fills it with CSS).
        match path {
            "icons/zap-fill.svg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../assets/icons/zap-fill.svg"
                ))));
            }
            "icons/zap-cut.svg" => {
                return Ok(Some(Cow::Borrowed(include_bytes!(
                    "../assets/icons/zap-cut.svg"
                ))));
            }
            _ => {}
        }
        if let Some(url) = path.strip_prefix("acp-icons/") {
            return Ok(ACP_SVGS.read().unwrap().get(url).cloned().map(Cow::Owned));
        }
        gpui_kit::assets::AllAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut all = gpui_kit::assets::AllAssets.list(path)?;
        all.extend(
            LOGOS
                .iter()
                .map(|(name, _)| format!("providers/{name}"))
                .filter(|p| p.starts_with(path))
                .map(SharedString::from),
        );
        Ok(all)
    }
}

static ACP_SVGS: LazyLock<RwLock<HashMap<String, Vec<u8>>>> = LazyLock::new(Default::default);

/// The asset path of a driver's logo, or `None` for drivers the web draws as initials.
pub fn logo_path(driver: &str, dark: bool) -> Option<SharedString> {
    let themed = |name: &str| {
        format!(
            "providers/{name}-{}.svg",
            if dark { "dark" } else { "light" }
        )
    };
    Some(SharedString::from(match driver {
        "acpRegistry" | "anthropic" | "codex" | "cursor" | "fx" | "grok" | "ollama" | "openai"
        | "opencode" | "openrouter" | "pi" => themed(driver),
        "antigravity" | "claudeAgent" | "kiro" | "muse" => format!("providers/{driver}.svg"),
        _ => return None,
    }))
}

/// A driver's logo at 16px, for marks that are not an instance (`ProviderPackageIcon`).
pub fn logo(driver: &str, dark: bool) -> Option<Img> {
    logo_path(driver, dark).map(|path| img(path).size(px(16.)).flex_none())
}

/// `PROVIDER_DISPLAY_NAMES`.
pub fn driver_display_name(driver: &str) -> Option<&'static str> {
    Some(match driver {
        "antigravity" => "Antigravity",
        "codex" => "Codex",
        "claudeAgent" => "Claude",
        "cursor" => "Cursor",
        "grok" => "Grok",
        "fx" => "fx",
        "kiro" => "Kiro",
        "muse" => "Muse Code",
        "acpRegistry" => "ACP Registry",
        "pi" => "Pi",
        "opencode" => "OpenCode",
        _ => return None,
    })
}

fn humanize_slug(slug: &str) -> String {
    static HUMPS: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"([a-z])([A-Z])").unwrap());
    static SEPARATORS: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"[_-]+").unwrap());
    static WORD_START: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\b\w").unwrap());
    let spaced = HUMPS.replace_all(slug, "$1 $2");
    let spaced = SEPARATORS.replace_all(&spaced, " ");
    WORD_START
        .replace_all(spaced.trim(), |c: &regex::Captures| c[0].to_uppercase())
        .into_owned()
}

/// `resolveProviderInstanceDisplayName`.
pub fn display_name(instance_id: &str, driver: &str, display_name: Option<&str>) -> String {
    let trimmed = display_name.map(str::trim).filter(|s| !s.is_empty());
    let kind = driver_display_name(driver).map_or_else(|| humanize_slug(driver), str::to_owned);
    if let Some(name) = trimmed.filter(|n| *n != kind) {
        return name.to_owned();
    }
    if instance_id != driver {
        let humanized = humanize_slug(instance_id);
        if !humanized.is_empty() {
            return humanized;
        }
    }
    trimmed.map_or(kind, str::to_owned)
}

/// `providerInstanceInitials`: punctuation separates words, a lone camel-case word splits at its
/// humps, and one word gives its first two letters.
pub fn initials(label: &str) -> String {
    static PUNCTUATION: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"[\p{P}--['’]]+").unwrap());
    static HUMPS: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(\p{Ll})(\p{Lu})").unwrap());
    let words = |text: &str| -> Vec<String> {
        text.split_whitespace()
            .map(|w| w.trim_matches(['\'', '’']).to_owned())
            .filter(|w| !w.is_empty())
            .collect()
    };
    let mut list = words(&PUNCTUATION.replace_all(label, " "));
    if list.len() == 1 {
        list = words(&HUMPS.replace_all(&list[0], "$1 $2"));
    }
    match list.as_slice() {
        [] => String::new(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        many => many
            .iter()
            .take(2)
            .filter_map(|w| w.chars().next())
            .flat_map(char::to_uppercase)
            .collect(),
    }
}

/// `normalizeProviderAccentColor`: a `#rrggbb` color, else nothing.
pub fn normalize_accent(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    (trimmed.len() == 7
        && trimmed.starts_with('#')
        && trimmed[1..].chars().all(|c| c.is_ascii_hexdigit()))
    .then(|| trimmed.to_owned())
}

fn hex(color: &str) -> Hsla {
    rgb(u32::from_str_radix(&color[1..], 16).unwrap_or(0)).into()
}

/// `providerAccentForegroundColor`: black or white, whichever contrasts more with the accent.
pub fn accent_foreground(accent: &str) -> Hsla {
    let channel = |offset: usize| {
        let v = u8::from_str_radix(&accent[offset..offset + 2], 16).unwrap_or(0) as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
    if (luminance + 0.05) / 0.05 >= 1.05 / (luminance + 0.05) {
        black()
    } else {
        white()
    }
}

/// `officialAcpRegistryIconUrlForAgentId`.
fn acp_url_for_agent(agent: &str) -> Option<String> {
    let mut chars = agent.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c));
    valid.then(|| format!("https://{ACP_CDN}/registry/v1/latest/{agent}.svg"))
}

/// `resolveOfficialAcpRegistryIconUrl`: only https URLs on the registry's CDN load.
fn acp_url(icon: &str) -> Option<String> {
    let url = url::Url::parse(icon).ok()?;
    (url.scheme() == "https"
        && url.host_str() == Some(ACP_CDN)
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.to_string())
}

/// `ProviderInstanceEntry`'s display fields, with project-independent branding applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub instance_id: String,
    pub driver: String,
    pub display_name: String,
    pub accent: Option<String>,
    pub acp_agent_id: Option<String>,
    pub acp_icon_url: Option<String>,
    pub enabled: bool,
}

impl Entry {
    /// `deriveProviderInstanceEntries` then `applyProviderInstanceBranding`.
    pub fn new(p: &Provider, settings: &Value) -> Self {
        let mut entry = Self {
            instance_id: p.instance_id.clone(),
            driver: p.driver.clone(),
            display_name: display_name(&p.instance_id, &p.driver, p.display_name.as_deref()),
            accent: normalize_accent(p.accent_color.as_deref()),
            acp_agent_id: None,
            acp_icon_url: p.icon_url.clone().filter(|_| p.driver == "acpRegistry"),
            enabled: p.enabled,
        };
        let explicit = &settings["providerInstances"][&p.instance_id];
        if p.driver == "acpRegistry" && explicit.is_object() {
            let config = &explicit["config"];
            if config["source"] == "local" {
                entry.acp_icon_url = None;
            } else {
                let text = |key: &str| {
                    config[key]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                };
                entry.acp_agent_id = text("agentId");
                if let Some(url) = text("registryIconUrl") {
                    entry.acp_icon_url = Some(url);
                }
            }
        }
        entry
    }

    /// An instance the server no longer reports: its id read as a driver, as the web falls back.
    pub fn unknown(instance_id: &str, driver: Option<&str>) -> Self {
        let driver = driver.unwrap_or(instance_id);
        Self {
            instance_id: instance_id.to_owned(),
            driver: driver.to_owned(),
            display_name: display_name(instance_id, driver, None),
            accent: None,
            acp_agent_id: None,
            acp_icon_url: None,
            enabled: false,
        }
    }

    /// `resolveProviderInstanceAcpRegistryIconUrl`.
    fn registry_icon(&self) -> Option<String> {
        (self.driver == "acpRegistry")
            .then(|| {
                self.acp_icon_url.as_deref().and_then(acp_url).or_else(|| {
                    self.acp_agent_id
                        .as_deref()
                        .map(str::trim)
                        .and_then(acp_url_for_agent)
                })
            })
            .flatten()
    }

    /// `shouldShowInstanceBadge`: an accent, or another instance of the same driver.
    pub fn show_badge(&self, entries: &[Entry]) -> bool {
        if self.accent.is_some() {
            return true;
        }
        entries
            .iter()
            .filter(|c| c.driver == self.driver)
            // Historical threads still need to tell apart accounts that are all disabled.
            .filter(|c| !self.enabled || c.enabled)
            .filter(|c| self.driver != "acpRegistry" || c.acp_agent_id == self.acp_agent_id)
            .nth(1)
            .is_some()
    }
}

/// `hasInstanceBadge`.
pub fn any_badge(entries: &[Entry]) -> bool {
    entries.iter().any(|e| e.show_badge(entries))
}

impl ServerConfig {
    /// Every reported instance, branded by this environment's settings.
    pub fn provider_entries(&self) -> Vec<Entry> {
        self.providers
            .iter()
            .map(|p| Entry::new(p, &self.settings))
            .collect()
    }

    /// The instance's entry, or one read from its id when the server no longer reports it.
    pub fn provider_entry(&self, instance_id: &str) -> Entry {
        self.providers
            .iter()
            .find(|p| p.instance_id == instance_id)
            .map_or_else(
                || Entry::unknown(instance_id, None),
                |p| Entry::new(p, &self.settings),
            )
    }
}

/// Starts loading a registry icon once; windows redraw when it lands.
fn fetch_acp_icon(url: String, cx: &mut App) {
    if ACP_ICONS.read().unwrap().contains_key(&url)
        || !ACP_PENDING.write().unwrap().insert(url.clone())
    {
        return;
    }
    let task = crate::on_tokio({
        let url = url.clone();
        async move {
            let response = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()?
                .get(&url)
                .send()
                .await?;
            anyhow::ensure!(
                response.status().is_success(),
                "registry icon request failed"
            );
            let kind = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(';').next())
                .unwrap_or("")
                .trim()
                .to_owned();
            anyhow::ensure!(kind.starts_with("image/"), "registry icon was not an image");
            let bytes = response.bytes().await?;
            anyhow::ensure!(
                bytes.len() <= ACP_MAX_ICON_BYTES,
                "registry icon was too large"
            );
            anyhow::Ok((kind, bytes.to_vec()))
        }
    });
    cx.spawn(async move |cx| {
        let icon = match task.await {
            Ok(Ok((kind, bytes))) if kind == "image/svg+xml" => {
                ACP_SVGS.write().unwrap().insert(url.clone(), bytes);
                Some(AcpIcon::Svg)
            }
            Ok(Ok((kind, bytes))) => ImageFormat::from_mime_type(&kind)
                .map(|format| AcpIcon::Raster(Arc::new(Image::from_bytes(format, bytes)))),
            _ => None,
        };
        ACP_ICONS.write().unwrap().insert(url.clone(), icon);
        ACP_PENDING.write().unwrap().remove(&url);
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// How large the instance badge is and where it sits (`ProviderInstanceIcon`'s `size`).
#[derive(Clone, Copy, PartialEq)]
pub enum Badge {
    None,
    /// `h-3 min-w-3 text-5xs`, 3px past the corner.
    Compact,
    /// The subagent bar's `h-3 min-w-3 text-5xs`, 2px past the corner.
    Bar,
}

/// `ProviderInstanceIcon`: a logo, a registry agent's icon, or initials, plus the badge.
#[derive(IntoElement)]
pub struct ProviderIcon {
    entry: Entry,
    size: Pixels,
    badge: Badge,
    opacity: f32,
    grayscale: bool,
    surface: Surface,
}

/// The surface behind an icon, which its badge's border matches (`indicatorBackground`).
#[derive(Clone, Copy, PartialEq)]
pub enum Surface {
    Card,
    Popover,
    Composer,
    Background,
}

impl ProviderIcon {
    pub fn new(entry: &Entry) -> Self {
        Self {
            entry: entry.clone(),
            size: px(20.),
            badge: Badge::None,
            opacity: 1.,
            grayscale: false,
            surface: Surface::Card,
        }
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }

    pub fn badge(mut self, show: bool, badge: Badge) -> Self {
        self.badge = if show { badge } else { Badge::None };
        self
    }

    /// The logo's opacity; the badge stays opaque, as on the web.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn grayscale(mut self) -> Self {
        self.grayscale = true;
        self
    }

    pub fn on(mut self, surface: Surface) -> Self {
        self.surface = surface;
        self
    }
}

impl RenderOnce for ProviderIcon {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (dark, muted, card, foreground) = (
            theme.mode.is_dark(),
            theme.colors.muted_foreground,
            crate::web_theme::current(cx).card,
            theme.colors.foreground,
        );
        let size = self.size;
        let entry = &self.entry;
        let mark: AnyElement = if let Some(url) = entry.registry_icon() {
            // `AcpRegistryAgentIcon`: the agent's icon in the text color, the ACP mark until then.
            let fallback = || {
                logo_path("acpRegistry", dark)
                    .map(|p| img(p).size_full().into_any_element())
                    .unwrap_or_else(|| div().into_any_element())
            };
            let icon = ACP_ICONS.read().unwrap().get(&url).cloned();
            if icon.is_none() {
                fetch_acp_icon(url.clone(), cx);
            }
            div()
                .size(size)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .child(match icon {
                    Some(Some(AcpIcon::Svg)) => svg()
                        .path(SharedString::from(format!("acp-icons/{url}")))
                        .size_full()
                        .text_color(muted)
                        .into_any_element(),
                    Some(Some(AcpIcon::Raster(image))) => img(ImageSource::Image(image))
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    _ => fallback(),
                })
                .into_any_element()
        } else if let Some(path) = logo_path(&entry.driver, dark) {
            img(path)
                .size(size)
                .flex_none()
                .when(self.grayscale, |i| i.grayscale(true))
                .into_any_element()
        } else {
            div()
                .flex_none()
                .text_size(px(10.))
                .line_height(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(foreground)
                .child(initials(&entry.display_name))
                .into_any_element()
        };
        let tokens = crate::web_theme::current(cx);
        let ring = match self.surface {
            Surface::Card => card,
            Surface::Popover => cx.theme().colors.popover,
            Surface::Composer => tokens.composer,
            Surface::Background => tokens.background,
        };
        let accent = entry.accent.as_deref();
        div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(div().opacity(self.opacity).child(mark))
            .when(self.badge != Badge::None, |d| {
                let (height, text, inset) = match self.badge {
                    Badge::Compact => (px(12.), px(7.), px(-3.)),
                    Badge::Bar => (px(12.), px(7.), px(-2.)),
                    Badge::None => (px(0.), px(0.), px(0.)),
                };
                d.child(
                    div()
                        .absolute()
                        .right(inset)
                        .bottom(inset)
                        .h(height)
                        .min_w(height)
                        .px(px(2.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_1()
                        .border_color(ring)
                        .shadow_sm()
                        .text_size(text)
                        .line_height(text)
                        .font_weight(FontWeight::SEMIBOLD)
                        .map(|b| match accent {
                            Some(a) => b.bg(hex(a)).text_color(accent_foreground(a)),
                            None => b.bg(card).text_color(muted),
                        })
                        .child(initials(&entry.display_name)),
                )
            })
    }
}

/// `providerTextColor`: a provider name in its logo's color, or the inherited text color.
pub fn text_color(driver: &str, cx: &App) -> Hsla {
    match logo_path(driver, false) {
        Some(_) => package_fill(driver, cx.theme().mode.is_dark()),
        None => cx.theme().colors.foreground,
    }
}

/// `providerLogoColor`: a logo's single color, or `None` when it swaps per theme.
pub fn logo_color(driver: &str) -> Option<Hsla> {
    let light = package_fill(driver, false);
    (logo_path(driver, false).is_some() && light == package_fill(driver, true)).then_some(light)
}

/// A logo's `fill`, read from its generated SVG.
fn package_fill(driver: &str, dark: bool) -> Hsla {
    static FILL: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r#"<svg[^>]*\sfill="(#[0-9a-fA-F]{6})""#).unwrap());
    logo_path(driver, dark)
        .and_then(|path| {
            let name = path.strip_prefix("providers/")?.to_owned();
            let (_, bytes) = LOGOS.iter().find(|(n, _)| *n == name)?;
            let svg = std::str::from_utf8(bytes).ok()?;
            Some(hex(FILL.captures(svg)?.get(1)?.as_str()))
        })
        .unwrap_or_else(|| if dark { white() } else { black() })
}

#[cfg(test)]
mod tests {
    use super::{Entry, LOGOS, accent_foreground, display_name, initials, normalize_accent};

    #[test]
    fn bundles_every_generated_logo() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/providers");
        let mut files: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        let listed: Vec<&str> = LOGOS.iter().map(|(n, _)| *n).collect();
        assert_eq!(files, listed);
    }

    #[test]
    fn initials_like_the_web() {
        assert_eq!(initials("Codex (hub)"), "CH");
        assert_eq!(initials("Theo's Codex"), "TC");
        assert_eq!(initials("Codex 'hub'"), "CH");
        assert_eq!(initials("ClaudeProx"), "CP");
        assert_eq!(initials("ClaudeProx Work"), "CW");
        assert_eq!(initials("codex"), "CO");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn display_names_like_the_web() {
        assert_eq!(display_name("codex", "codex", None), "Codex");
        assert_eq!(display_name("codex", "codex", Some("Codex")), "Codex");
        assert_eq!(
            display_name("codex_work", "codex", Some("Codex")),
            "Codex Work"
        );
        assert_eq!(display_name("codex_work", "codex", Some(" Mine ")), "Mine");
        assert_eq!(display_name("x", "newThing", None), "X");
        assert_eq!(display_name("newThing", "newThing", None), "New Thing");
    }

    #[test]
    fn accents() {
        assert_eq!(
            normalize_accent(Some(" #12abEF ")).as_deref(),
            Some("#12abEF")
        );
        assert_eq!(normalize_accent(Some("red")), None);
        assert_eq!(accent_foreground("#ffffff"), gpui_kit::black());
        assert_eq!(accent_foreground("#000000"), gpui_kit::white());
    }

    fn entry(id: &str, driver: &str, enabled: bool) -> Entry {
        let mut e = Entry::unknown(id, Some(driver));
        e.enabled = enabled;
        e
    }

    #[test]
    fn badges_only_where_instances_share_a_driver() {
        let all = [
            entry("codex", "codex", true),
            entry("codex_work", "codex", true),
            entry("claudeAgent", "claudeAgent", true),
            entry("old", "claudeAgent", false),
        ];
        assert!(all[0].show_badge(&all));
        // A disabled sibling does not count for an enabled instance, but does for a disabled one.
        assert!(!all[2].show_badge(&all));
        assert!(all[3].show_badge(&all));
        let mut accented = entry("pi", "pi", true);
        accented.accent = Some("#ff0000".into());
        assert!(accented.show_badge(&[]));
    }
}
