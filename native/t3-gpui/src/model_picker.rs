//! What the composer's model picker lists (web: `ModelPickerContent.tsx`, `modelPickerKeys.ts`,
//! `client-runtime/modelSearch.ts`, `modelOrdering.ts`, `providerSubProviders.ts`,
//! `providerUpdateRequiredModels.ts`). The popup itself is `model_picker_view.rs`.

use std::collections::HashSet;

use serde_json::Value;

use crate::model::Provider;

/// `modelPickerModelKey`: unambiguous even when an instance id ends like a slug starts.
pub fn model_key(instance: &str, slug: &str) -> String {
    format!("model:{}:{instance}{slug}", instance.len())
}

pub fn parse_model_key(key: &str) -> Option<(String, String)> {
    let rest = key.strip_prefix("model:")?;
    let (len, value) = rest.split_once(':')?;
    let len: usize = len.parse().ok()?;
    (len <= value.len() && value.is_char_boundary(len))
        .then(|| (value[..len].to_owned(), value[len..].to_owned()))
}

fn legacy_key(instance: &str) -> String {
    format!("legacy-models:{instance}")
}

fn sub_key(instance: &str, name: &str) -> String {
    format!("sub-provider:{}:{instance}{name}", instance.len())
}

/// `FAMILY_PREFIXES` and `VARIANT_WORDS` (`provider-core/modelShortName.ts`).
const FAMILY_PREFIXES: [&str; 6] = ["Claude ", "GPT-", "GPT ", "Gemini ", "Muse ", "Grok "];
const VARIANT_WORDS: [&str; 29] = [
    "pro",
    "flash",
    "mini",
    "max",
    "lite",
    "nano",
    "ultra",
    "plus",
    "fast",
    "turbo",
    "preview",
    "latest",
    "thinking",
    "reasoning",
    "build",
    "code",
    "image",
    "vision",
    "audio",
    "live",
    "custom",
    "tools",
    "exp",
    "experimental",
    "chat",
    "tts",
    "stt",
    "non",
    "transcribe",
];

/// The model families a driver names natively (`providerClients` `modelFamilies`).
fn native_families(driver: &str) -> &'static [&'static str] {
    match driver {
        "codex" => &["GPT-", "GPT "],
        "claudeAgent" => &["Claude "],
        "cursor" | "grok" => &["Grok "],
        "antigravity" => &["Gemini "],
        "muse" => &["Muse "],
        _ => &[],
    }
}

fn non_version_words(text: &str) -> Vec<String> {
    static PARENS: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\(.*?\)").unwrap());
    static VERSION: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^v?\d+(?:\.\d+)*[a-z]?$").unwrap());
    PARENS
        .replace_all(text, " ")
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|w| !w.is_empty() && !VERSION.is_match(w))
        .map(str::to_owned)
        .collect()
}

fn names_model(text: &str) -> bool {
    non_version_words(text)
        .iter()
        .any(|w| !VARIANT_WORDS.contains(&w.to_lowercase().as_str()))
}

/// `modelShortName`: the name without its family prefix, when what is left still names a model.
pub fn model_short_name(name: &str, driver: &str) -> Option<String> {
    static VENDOR: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^[A-Z][\w.&\- ]{0,24}: ").unwrap());
    let unprefixed = match VENDOR.find(name) {
        Some(m) if name.len() > m.end() && !name[m.end()..].starts_with(char::is_whitespace) => {
            &name[m.end()..]
        }
        _ => name,
    };
    let without_family = FAMILY_PREFIXES
        .iter()
        .find(|p| unprefixed.starts_with(*p))
        .and_then(|prefix| {
            let rest = unprefixed[prefix.len()..].trim();
            let keep = if native_families(driver).contains(prefix) {
                !non_version_words(rest).is_empty()
            } else {
                names_model(rest)
            };
            keep.then(|| {
                if rest.contains(char::is_whitespace) {
                    rest.to_owned()
                } else {
                    rest.replace('-', " ")
                }
            })
        });
    let short = without_family.or_else(|| names_model(unprefixed).then(|| unprefixed.to_owned()));
    short.filter(|s| s != name)
}

/// `stripLeadingQualifier`: "fx: Opus" under the "fx" backend reads "Opus".
fn strip_qualifier(name: &str, qualifier: Option<&str>) -> String {
    let Some(q) = qualifier.map(str::trim).filter(|q| !q.is_empty()) else {
        return name.to_owned();
    };
    let pattern = format!(r"(?iu)^{}(?:\s*[.:/-]\s*|\s+)", regex::escape(q));
    let stripped = regex::Regex::new(&pattern)
        .map(|re| re.replace(name, "").trim().to_owned())
        .unwrap_or_default();
    if stripped.is_empty() {
        name.to_owned()
    } else {
        stripped
    }
}

/// One model as the picker lists it (`ModelPickerItem`).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub instance: String,
    pub slug: String,
    pub name: String,
    pub short_name: Option<String>,
    pub sub_provider: Option<String>,
    pub aliases: Vec<String>,
    pub new: bool,
    pub legacy: bool,
    pub default: bool,
    /// A runtime-catalog model the provider no longer lists, kept while it is selected.
    pub unavailable: bool,
    pub driver: String,
    pub provider_name: String,
}

impl Item {
    pub fn key(&self) -> String {
        model_key(&self.instance, &self.slug)
    }

    /// `getDisplayModelName`.
    pub fn display_name(&self) -> String {
        strip_qualifier(&self.name, self.sub_provider.as_deref())
    }

    /// `getTriggerDisplayModelName`: the short name, without the backend's qualifier.
    pub fn trigger_name(&self) -> String {
        let short = self
            .short_name
            .clone()
            .or_else(|| model_short_name(&self.name, &self.driver));
        strip_qualifier(
            short.as_deref().unwrap_or(&self.name),
            self.sub_provider.as_deref(),
        )
    }
}

/// A provider instance as the picker sees it (`ProviderInstanceEntry` plus its model options).
#[derive(Clone, Debug)]
pub struct Instance {
    pub id: String,
    pub driver: String,
    pub name: String,
    pub enabled: bool,
    pub available: bool,
    pub status: String,
    pub message: Option<String>,
    /// `isProviderInstancePickerReady`.
    pub ready: bool,
    pub group: Option<String>,
    /// `getAppModelOptionsForInstance`: hidden models dropped, `modelOrder` first.
    pub options: Vec<Item>,
    /// (name, unavailable reason) in the provider's order.
    pub sub_providers: Vec<(String, Option<String>)>,
    /// `shouldOfferModelPickerSetup`.
    pub offer_setup: bool,
}

pub const ANTIGRAVITY_DEFAULT: &str = "antigravity-default";

impl Instance {
    /// Builds an instance from a provider and the settings' model preferences. `selected` is the
    /// composer's model when it runs on this instance, so a vanished runtime model stays listed.
    pub fn new(p: &Provider, config: &crate::model::ServerConfig, selected: Option<&str>) -> Self {
        let entry = crate::provider_icon::Entry::new(p, &config.settings);
        let item = |m: &crate::model::ProviderModel| Item {
            instance: p.instance_id.clone(),
            slug: m.slug.clone(),
            name: m.name.clone(),
            short_name: m
                .short_name
                .clone()
                .or_else(|| model_short_name(&m.name, &p.driver)),
            sub_provider: m.sub_provider.clone(),
            aliases: m.aliases.clone(),
            new: m.badge.as_deref() == Some("new"),
            legacy: m.is_legacy,
            default: m.is_default,
            unavailable: false,
            driver: p.driver.clone(),
            provider_name: entry.display_name.clone(),
        };
        let mut options: Vec<Item> = config.visible_models(p).into_iter().map(item).collect();
        let hidden: Vec<&str> =
            config.settings["providerModelPreferences"][&p.instance_id]["hiddenModels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
        // `appendUnavailableDynamicModelSelection`.
        if let Some(slug) = selected.map(str::trim).filter(|s| !s.is_empty())
            && crate::model_traits::has_runtime_model_catalog(&p.driver)
            && !matches!(
                (p.driver.as_str(), slug),
                ("antigravity", ANTIGRAVITY_DEFAULT) | ("acpRegistry", "default")
            )
            && crate::model_traits::resolve_selectable(&p.driver, slug, &p.models).is_none()
            && !hidden.contains(&slug)
            && !options.iter().any(|o| o.slug == slug)
        {
            options.push(Item {
                instance: p.instance_id.clone(),
                slug: slug.to_owned(),
                name: slug.to_owned(),
                short_name: None,
                sub_provider: None,
                aliases: Vec::new(),
                new: false,
                legacy: false,
                default: false,
                unavailable: true,
                driver: p.driver.clone(),
                provider_name: entry.display_name.clone(),
            });
        }
        let has_setup = has_provider_setup(p);
        let offer_setup = p.enabled
            && p.status != "disabled"
            && has_setup
            && (!p.picker_ready()
                || !p.installed
                || p.auth["status"] == "unauthenticated"
                || !options.iter().any(|o| !o.unavailable));
        Self {
            id: p.instance_id.clone(),
            driver: p.driver.clone(),
            name: entry.display_name,
            enabled: p.enabled,
            available: p.availability != "unavailable",
            status: p.status.clone(),
            message: p.message.clone().filter(|m| !m.trim().is_empty()),
            ready: p.picker_ready(),
            group: p.continuation["groupKey"].as_str().map(str::to_owned),
            options,
            sub_providers: p
                .sub_providers
                .iter()
                .flatten()
                .filter_map(|s| {
                    Some((
                        s["name"].as_str()?.to_owned(),
                        s["unavailableReason"].as_str().map(str::to_owned),
                    ))
                })
                .collect(),
            offer_setup,
        }
    }
}

/// `hasProviderSetup`.
pub fn has_provider_setup(p: &Provider) -> bool {
    p.driver == "antigravity" || p.setup["canAuthenticate"] == true || p.setup["canInstall"] == true
}

/// `formatProviderDriverKindLabel`: "claudeAgent" reads "Claude Agent".
fn driver_label(driver: &str) -> String {
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for c in driver.chars() {
        if c.is_ascii_uppercase() && prev.is_some_and(|p| p.is_ascii_lowercase()) {
            out.push(' ');
        }
        out.push(if c == '_' || c == '-' { ' ' } else { c });
        prev = Some(c);
    }
    out.split_whitespace()
        .map(|w| {
            let mut cs = w.chars();
            cs.next()
                .map(|f| f.to_uppercase().chain(cs).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `getProviderStatusMessage`: why a provider needs setup.
pub fn provider_status_message(p: &Provider) -> String {
    use crate::i18n::{t, tv};
    if p.auth["status"] != "unauthenticated"
        && p.compatibility_advisory["status"] == "broken"
        && let Some(message) = p.compatibility_advisory["message"].as_str()
    {
        return message.to_owned();
    }
    if let Some(message) = p.message.as_deref().filter(|m| !m.trim().is_empty()) {
        return message.to_owned();
    }
    let name = p
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map_or_else(|| driver_label(&p.driver), str::to_owned);
    if !p.installed && has_provider_setup(p) {
        return tv(
            "Open provider setup to install {provider} on this environment.",
            &[("provider", &driver_label(&p.driver))],
        );
    }
    if p.auth["status"] == "unauthenticated" {
        if has_provider_setup(p) {
            return t(if p.driver == "antigravity" {
                "Open provider setup to sign in with Google."
            } else {
                "Open provider setup to sign in."
            });
        }
        return t("Sign in via the CLI to authenticate again.");
    }
    match p.status.as_str() {
        "ready" => t("No models are available for this provider."),
        "error" => tv(
            "{provider} provider is unavailable.",
            &[("provider", &name)],
        ),
        _ => tv(
            "{provider} provider has limited availability.",
            &[("provider", &name)],
        ),
    }
}

/// `describeUnavailableInstance`: the rail tooltip of a provider that cannot be picked.
pub fn describe_unavailable(i: &Instance) -> String {
    use crate::i18n::tv;
    let label = i.name.as_str();
    if (!i.enabled && i.available) || i.status == "disabled" {
        return tv("{label}: Disabled in settings.", &[("label", label)]);
    }
    if i.status == "ready" && i.available {
        return label.to_owned();
    }
    match (&i.message, i.status.as_str()) {
        (Some(m), "error") => tv(
            "{label}: Unavailable. {message}",
            &[("label", label), ("message", m)],
        ),
        (Some(m), "warning") => tv(
            "{label}: Limited. {message}",
            &[("label", label), ("message", m)],
        ),
        (Some(m), _) => tv(
            "{label}: Not ready. {message}",
            &[("label", label), ("message", m)],
        ),
        (None, "error") => tv("{label}: Unavailable.", &[("label", label)]),
        (None, "warning") => tv("{label}: Limited.", &[("label", label)]),
        (None, _) => tv("{label}: Not ready.", &[("label", label)]),
    }
}

fn normalize(s: &str) -> String {
    s.trim().to_lowercase()
}

/// `scoreSubsequenceMatch` with `ignorePosition`.
fn subsequence(value: &[char], query: &[char]) -> Option<i64> {
    if query.is_empty() {
        return Some(0);
    }
    let (mut qi, mut first, mut prev, mut gaps) = (0, None, None::<usize>, 0i64);
    for (vi, c) in value.iter().enumerate() {
        if *c != query[qi] {
            continue;
        }
        first.get_or_insert(vi);
        if let Some(p) = prev {
            gaps += (vi - p - 1) as i64;
        }
        prev = Some(vi);
        qi += 1;
        if qi == query.len() {
            let span = (vi - first.unwrap() + 1 - query.len()) as i64;
            return Some(gaps * 3 + span);
        }
    }
    None
}

/// `scoreQueryMatch` as the model search calls it (`ignorePosition`, boundary markers).
fn score_field(field: &str, token: &str, base: i64) -> Option<i64> {
    if field.is_empty() || token.is_empty() {
        return None;
    }
    if field == token {
        return Some(base);
    }
    if field.starts_with(token) {
        return Some(base + 2);
    }
    if [" ", "-", "_", "/"]
        .iter()
        .any(|m| field.contains(&format!("{m}{token}")))
    {
        return Some(base + 4);
    }
    if field.contains(token) {
        return Some(base + 6);
    }
    if token.chars().count() >= 3 {
        let (v, q): (Vec<char>, Vec<char>) = (field.chars().collect(), token.chars().collect());
        return subsequence(&v, &q).map(|s| base + 100 + s);
    }
    None
}

/// `scoreModelPickerSearch`: lower is better; `None` when a word matches nothing.
fn score_model(item: &Item, query: &str, favorite: bool) -> Option<i64> {
    let tokens: Vec<String> = normalize(query)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    if tokens.is_empty() {
        return Some(0);
    }
    let collapse = |s: &str| {
        normalize(s)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let joined = tokens.join(" ");
    if joined == collapse(&item.name)
        || joined == collapse(item.short_name.as_deref().unwrap_or(""))
    {
        return Some(-1000);
    }
    let mut fields = vec![normalize(&item.name)];
    fields.extend(item.short_name.as_deref().map(normalize));
    fields.extend(item.sub_provider.as_deref().map(normalize));
    fields.push(normalize(&item.driver));
    fields.push(normalize(&item.provider_name));
    fields.push(normalize(
        &[
            Some(item.name.as_str()),
            item.short_name.as_deref(),
            item.sub_provider.as_deref(),
            Some(item.driver.as_str()),
            Some(item.provider_name.as_str()),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" "),
    ));
    let mut score = 0;
    for token in &tokens {
        score += fields
            .iter()
            .enumerate()
            .filter_map(|(i, f)| score_field(f, token, i as i64 * 10))
            .min()?;
    }
    Some(if favorite { score - 24 } else { score })
}

/// Which provider's models show: the favorites, or one instance.
#[derive(Clone, Debug, PartialEq)]
pub enum Tab {
    Favorites,
    Instance(String),
}

/// A started thread that cannot change provider: its driver and continuation group.
#[derive(Clone, Debug, PartialEq)]
pub struct Lock {
    pub driver: String,
    pub group: Option<String>,
}

/// A list row.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Model(Item),
    /// "Show more"/"Show less" under an instance's current models.
    Legacy {
        instance: String,
        expanded: bool,
    },
    /// A backend heading, such as one of fx's.
    Sub {
        key: String,
        name: String,
        reason: Option<String>,
        count: usize,
        expanded: bool,
    },
}

impl Row {
    pub fn key(&self) -> String {
        match self {
            Row::Model(item) => item.key(),
            Row::Legacy { instance, .. } => legacy_key(instance),
            Row::Sub { key, .. } => key.clone(),
        }
    }

    /// Rows a pointer or arrow key can land on (an unavailable backend cannot open).
    pub fn enabled(&self, disabled: &dyn Fn(&Item) -> bool) -> bool {
        match self {
            Row::Model(item) => !disabled(item),
            Row::Legacy { .. } => true,
            Row::Sub { reason, .. } => reason.is_none(),
        }
    }
}

/// The open list: its rows and the models among them.
pub struct Listing {
    pub rows: Vec<Row>,
    pub visible: Vec<Item>,
    /// The search or tab matched nothing at all.
    pub empty: bool,
}

/// What the picker knows about the composer and its providers.
pub struct Ctx<'a> {
    pub instances: &'a [Instance],
    pub active_instance: &'a str,
    /// The selected model's catalog slug ("" for Antigravity's session default).
    pub active_slug: &'a str,
    pub favorites: &'a [(String, String)],
    pub lock: Option<&'a Lock>,
    pub can_setup: bool,
}

impl Ctx<'_> {
    pub fn is_favorite(&self, instance: &str, slug: &str) -> bool {
        self.favorites
            .iter()
            .any(|(i, s)| i == instance && s == slug)
    }

    pub fn instance(&self, id: &str) -> Option<&Instance> {
        self.instances.iter().find(|i| i.id == id)
    }

    /// `matchesLockedProvider`.
    pub fn matches_lock(&self, driver: &str, group: Option<&str>) -> bool {
        let Some(lock) = self.lock else { return true };
        driver == lock.driver
            && lock
                .group
                .as_deref()
                .is_none_or(|g| group.is_some_and(|x| x == g))
    }

    fn instance_matches_lock(&self, i: &Instance) -> bool {
        self.matches_lock(&i.driver, i.group.as_deref())
    }

    fn item_matches_lock(&self, item: &Item) -> bool {
        self.instance(&item.instance)
            .is_some_and(|i| self.instance_matches_lock(i))
    }

    /// `shouldIncludeModelPickerOption`.
    fn include(&self, i: &Instance, item: &Item) -> bool {
        if i.driver == "antigravity" && item.slug == ANTIGRAVITY_DEFAULT {
            return false;
        }
        i.ready
            || (i.enabled
                && crate::model_traits::has_runtime_model_catalog(&i.driver)
                && i.id == self.active_instance
                && item.slug == self.active_slug
                && item.unavailable)
    }

    /// Every model a tab or the search can show, once each.
    pub fn flat(&self) -> Vec<Item> {
        let mut seen = HashSet::new();
        self.instances
            .iter()
            .flat_map(|i| i.options.iter().map(move |item| (i, item)))
            .filter(|(i, item)| self.include(i, item) && seen.insert(item.key()))
            .map(|(_, item)| item.clone())
            .collect()
    }

    fn active_has_selectable_unavailable(&self) -> bool {
        self.instance(self.active_instance)
            .is_some_and(|i| !i.ready && i.options.iter().any(|item| self.include(i, item)))
    }

    /// Instances the rail offers although they are not ready: the active one holding a vanished
    /// model, and those that need setup.
    pub fn selectable_unavailable(&self) -> HashSet<String> {
        let mut ids = HashSet::new();
        if self.active_has_selectable_unavailable() {
            ids.insert(self.active_instance.to_owned());
        }
        if self.can_setup {
            ids.extend(
                self.instances
                    .iter()
                    .filter(|i| i.offer_setup)
                    .map(|i| i.id.clone()),
            );
        }
        ids
    }

    /// Instances a locked thread cannot switch to.
    pub fn lock_disabled(&self) -> HashSet<String> {
        self.instances
            .iter()
            .filter(|i| self.lock.is_some() && !self.instance_matches_lock(i))
            .map(|i| i.id.clone())
            .collect()
    }

    /// The rail's providers: enabled ones, and with a lock the usable ones first.
    pub fn rail(&self) -> Vec<&Instance> {
        let (mut usable, locked): (Vec<&Instance>, Vec<&Instance>) = self
            .instances
            .iter()
            .filter(|i| i.enabled)
            .partition(|i| self.instance_matches_lock(i));
        usable.extend(locked);
        usable
    }

    /// The tab the picker opens on: Favorites when one can be picked, else the active provider.
    pub fn initial_tab(&self) -> Tab {
        let active_setup = self.can_setup
            && self
                .instance(self.active_instance)
                .is_some_and(|i| i.offer_setup);
        if self.lock.is_some() || self.active_has_selectable_unavailable() || active_setup {
            return Tab::Instance(self.active_instance.to_owned());
        }
        let pickable = self.favorites.iter().any(|(instance, slug)| {
            self.instance(instance).is_some_and(|i| {
                i.options
                    .iter()
                    .any(|item| &item.slug == slug && self.include(i, item))
            })
        });
        if pickable {
            Tab::Favorites
        } else {
            Tab::Instance(self.active_instance.to_owned())
        }
    }

    /// `adjacentModelPickerProvider`: the next tab up or down the rail, wrapping.
    pub fn adjacent(&self, tab: &Tab, forward: bool) -> Tab {
        let disabled = self.lock_disabled();
        let reachable = self.selectable_unavailable();
        let mut tabs = vec![Tab::Favorites];
        tabs.extend(
            self.rail()
                .into_iter()
                .filter(|i| !disabled.contains(&i.id) && (i.ready || reachable.contains(&i.id)))
                .map(|i| Tab::Instance(i.id.clone())),
        );
        let n = tabs.len();
        let next = match tabs.iter().position(|t| t == tab) {
            None if forward => 0,
            None => n - 1,
            Some(i) if forward => (i + 1) % n,
            Some(i) => (i + n - 1) % n,
        };
        tabs.swap_remove(next)
    }

    /// The tab's (or the search's) models in order, before sections fold any away.
    fn filtered(&self, tab: &Tab, query: &str) -> Vec<Item> {
        let flat = self.flat();
        if !query.trim().is_empty() {
            let mut ranked: Vec<(i64, bool, usize, Item)> = flat
                .into_iter()
                .filter(|m| self.lock.is_none() || self.item_matches_lock(m))
                .enumerate()
                .filter_map(|(order, m)| {
                    let favorite = self.is_favorite(&m.instance, &m.slug);
                    Some((score_model(&m, query, favorite)?, favorite, order, m))
                })
                .collect();
            ranked.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
            return ranked.into_iter().map(|r| r.3).collect();
        }
        let mut result: Vec<(usize, Item)> = flat
            .into_iter()
            .filter(|m| self.lock.is_none() || self.item_matches_lock(m))
            .filter(|m| match tab {
                Tab::Favorites => self.is_favorite(&m.instance, &m.slug),
                Tab::Instance(id) => &m.instance == id,
            })
            .enumerate()
            .collect();
        // `sortProviderModelItems`.
        let instance_rank = |m: &Item| match tab {
            Tab::Favorites => self
                .instances
                .iter()
                .position(|i| i.id == m.instance)
                .unwrap_or(usize::MAX),
            Tab::Instance(_) => usize::MAX,
        };
        result.sort_by_key(|(order, m)| {
            let favorite_first = *tab != Tab::Favorites && !self.is_favorite(&m.instance, &m.slug);
            (favorite_first, instance_rank(m), *order)
        });
        result.into_iter().map(|(_, m)| m).collect()
    }

    /// The rows the list shows for a tab or search, with legacy and backend sections.
    pub fn listing(
        &self,
        tab: &Tab,
        query: &str,
        expanded_legacy: &HashSet<String>,
        expanded_sub: &HashSet<String>,
    ) -> Listing {
        let searching = !query.trim().is_empty();
        let filtered = self.filtered(tab, query);
        let empty = filtered.is_empty();
        let instance = match tab {
            Tab::Instance(id) if !searching => Some(id.as_str()),
            _ => None,
        };
        let subs = instance
            .and_then(|id| self.instance(id))
            .filter(|i| !i.sub_providers.is_empty());
        if let (Some(id), Some(i)) = (instance, subs) {
            // `groupModelsBySubProvider`.
            let names: Vec<&str> = i.sub_providers.iter().map(|(n, _)| n.as_str()).collect();
            let ungrouped: Vec<Item> = filtered
                .iter()
                .filter(|m| {
                    !m.sub_provider
                        .as_deref()
                        .is_some_and(|s| names.contains(&s))
                })
                .cloned()
                .collect();
            let mut rows: Vec<Row> = ungrouped.iter().cloned().map(Row::Model).collect();
            let mut visible = ungrouped;
            for (name, reason) in &i.sub_providers {
                let key = sub_key(id, name);
                let models: Vec<Item> = filtered
                    .iter()
                    .filter(|m| m.sub_provider.as_deref() == Some(name))
                    .cloned()
                    .collect();
                let expanded = expanded_sub.contains(&key);
                rows.push(Row::Sub {
                    key,
                    name: name.clone(),
                    reason: reason.clone(),
                    count: models.len(),
                    expanded,
                });
                if expanded {
                    rows.extend(models.iter().cloned().map(Row::Model));
                    visible.extend(models);
                }
            }
            return Listing {
                rows,
                visible,
                empty,
            };
        }
        if let Some(id) = instance {
            let (legacy, current): (Vec<Item>, Vec<Item>) = filtered
                .iter()
                .cloned()
                .partition(|m| m.legacy && !self.is_favorite(&m.instance, &m.slug));
            if !legacy.is_empty() {
                let expanded = expanded_legacy.contains(id);
                let mut visible = current;
                if expanded {
                    visible.extend(legacy);
                }
                let mut rows: Vec<Row> = visible.iter().cloned().map(Row::Model).collect();
                // The toggle trails the list, so expanding reveals older models above it.
                rows.push(Row::Legacy {
                    instance: id.to_owned(),
                    expanded,
                });
                return Listing {
                    rows,
                    visible,
                    empty,
                };
            }
        }
        Listing {
            rows: filtered.iter().cloned().map(Row::Model).collect(),
            visible: filtered,
            empty,
        }
    }

    /// The setup notices under the list (`ModelPickerProviderNotices`).
    pub fn setup_entries(
        &self,
        tab: &Tab,
        searching: bool,
        nothing_listed: bool,
    ) -> Vec<&Instance> {
        if searching || !self.can_setup {
            return Vec::new();
        }
        self.instances
            .iter()
            .filter(|i| self.instance_matches_lock(i) && i.offer_setup)
            .filter(|i| match tab {
                Tab::Instance(id) => &i.id == id,
                Tab::Favorites => nothing_listed,
            })
            .collect()
    }

    /// Instances whose update-required notice shows: the open tab's, or every searchable one.
    pub fn notice_instances(&self, tab: &Tab, searching: bool) -> Vec<&Instance> {
        self.instances
            .iter()
            .filter(|i| {
                if searching {
                    self.instance_matches_lock(i)
                } else {
                    matches!(tab, Tab::Instance(id) if id == &i.id)
                }
            })
            .collect()
    }
}

/// A semver triple plus whether it is a prerelease, which sorts before its release.
fn semver(v: &str) -> Option<(u64, u64, u64, bool)> {
    let v = v.trim().trim_start_matches('v');
    let (core, pre) = match v.split_once('-') {
        Some((c, _)) => (c, true),
        None => (v.split('+').next().unwrap_or(v), false),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().ok());
    let major = parts.next()??;
    let minor = parts.next().flatten().unwrap_or(0);
    let patch = parts.next().flatten().unwrap_or(0);
    Some((major, minor, patch, !pre))
}

fn with_v(version: &str) -> String {
    if version.starts_with('v') {
        version.to_owned()
    } else {
        format!("v{version}")
    }
}

/// `formatConjunctionList` in English: "A", "A and B", "A, B, and C".
fn conjunction(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} {} {b}", crate::i18n::t("and")),
        [rest @ .., last] => format!("{}, {} {last}", rest.join(", "), crate::i18n::t("and")),
    }
}

fn matching_update_models<'a>(p: &'a Provider, query: &str) -> Vec<&'a Value> {
    let query = query.trim().to_lowercase();
    p.update_required_models
        .iter()
        .filter(|m| {
            query.is_empty()
                || m["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase().contains(&query))
                || m["slug"]
                    .as_str()
                    .is_some_and(|s| s.to_lowercase().contains(&query))
        })
        .collect()
}

fn highest_min_version(models: &[&Value]) -> String {
    models
        .iter()
        .filter_map(|m| m["minVersion"].as_str())
        .max_by(|a, b| semver(a).cmp(&semver(b)))
        .unwrap_or("")
        .to_owned()
}

/// The newest version this install's channel can reach, when it is below `min`.
fn channel_latest_below(p: &Provider, min: &str) -> Option<String> {
    let latest = p.version_advisory["latestVersion"].as_str()?;
    (semver(latest).is_some() && semver(min).is_some() && semver(latest) < semver(min))
        .then(|| latest.to_owned())
}

/// `providerUpdateChannelLags`: the provider's own update cannot reach what its models need.
pub fn update_channel_lags(p: &Provider, query: &str) -> bool {
    let models = matching_update_models(p, query);
    !models.is_empty() && channel_latest_below(p, &highest_min_version(&models)).is_some()
}

/// `formatProviderUpdateRequiredNotice`.
pub fn update_required_notice(p: &Provider, query: &str) -> Option<String> {
    use crate::i18n::tv;
    let models = matching_update_models(p, query);
    if models.is_empty() {
        return None;
    }
    let min = highest_min_version(&models);
    let provider_name = match p.driver.as_str() {
        "claudeAgent" => "Claude Code".to_owned(),
        "codex" => "Codex".to_owned(),
        "cursor" => "Cursor".to_owned(),
        "grok" => "Grok".to_owned(),
        "fx" => "fx".to_owned(),
        "kiro" => "Kiro".to_owned(),
        "muse" => "Muse Code".to_owned(),
        "acpRegistry" => "ACP Registry".to_owned(),
        "pi" => "Pi".to_owned(),
        "opencode" => "OpenCode".to_owned(),
        "antigravity" => "Antigravity".to_owned(),
        other => other.to_owned(),
    };
    let version = with_v(&min);
    let names = conjunction(
        &models
            .iter()
            .filter_map(|m| m["name"].as_str().map(str::to_owned))
            .collect::<Vec<_>>(),
    );
    let codex = p.driver == "codex";
    let latest = channel_latest_below(p, &min);
    let vars = |extra: &[(&'static str, String)]| {
        let mut v: Vec<(&'static str, String)> = vec![
            ("providerName", provider_name.clone()),
            ("version", version.clone()),
            ("names", names.clone()),
        ];
        v.extend(extra.iter().cloned());
        v
    };
    let fill = |text: &str, vars: Vec<(&'static str, String)>| {
        let refs: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (*k, v.as_str())).collect();
        tv(text, &refs)
    };
    Some(match latest {
        Some(latest)
            if p.driver == "claudeAgent"
                && p.version_advisory["updateCommand"] == "brew upgrade --cask claude-code" =>
        {
            fill(
                "Using {names} requires {providerName} {version} or newer, but the claude-code Homebrew cask only has {latestVersion}. Switch to the claude-code@latest cask: {command}",
                vars(&[
                    ("latestVersion", with_v(&latest)),
                    (
                        "command",
                        "brew uninstall --cask claude-code && brew install --cask claude-code@latest"
                            .into(),
                    ),
                ]),
            )
        }
        Some(latest) if codex => fill(
            "Using {names} requires the Codex CLI {version} or newer, but the newest this install can update to is {latestVersion}. Install the Codex CLI another way or wait for a newer release.",
            vars(&[("latestVersion", with_v(&latest))]),
        ),
        Some(latest) => fill(
            "Using {names} requires {providerName} {version} or newer, but the newest this install can update to is {latestVersion}. Install {providerName} another way or wait for a newer release.",
            vars(&[("latestVersion", with_v(&latest))]),
        ),
        None if codex => fill(
            "Update the Codex CLI to {version} or newer to use {names}.",
            vars(&[]),
        ),
        None => fill(
            "Update {providerName} to {version} or newer to use {names}.",
            vars(&[]),
        ),
    })
}

/// `usesChatGptSharing`: Codex signed in through a shared ChatGPT plan.
pub fn uses_chatgpt_sharing(p: &Provider) -> bool {
    p.auth["status"] == "authenticated" && p.auth["subscriptionSharing"] == true
}

pub const CHATGPT_USAGE_URL: &str = "https://chatgpt.com/#settings/Usage";

#[cfg(test)]
mod tests {
    use super::{
        Ctx, Instance, Item, Lock, Row, Tab, model_key, model_short_name, parse_model_key,
        update_required_notice,
    };
    use std::collections::HashSet;

    fn item(instance: &str, slug: &str, name: &str) -> Item {
        Item {
            instance: instance.into(),
            slug: slug.into(),
            name: name.into(),
            short_name: None,
            sub_provider: None,
            aliases: Vec::new(),
            new: false,
            legacy: false,
            default: false,
            unavailable: false,
            driver: instance.into(),
            provider_name: instance.into(),
        }
    }

    fn instance(id: &str, options: Vec<Item>) -> Instance {
        Instance {
            id: id.into(),
            driver: id.into(),
            name: id.into(),
            enabled: true,
            available: true,
            status: "ready".into(),
            message: None,
            ready: true,
            group: None,
            options,
            sub_providers: Vec::new(),
            offer_setup: false,
        }
    }

    fn ctx<'a>(instances: &'a [Instance], favorites: &'a [(String, String)]) -> Ctx<'a> {
        Ctx {
            instances,
            active_instance: "codex",
            active_slug: "gpt",
            favorites,
            lock: None,
            can_setup: true,
        }
    }

    fn slugs(rows: &[Row]) -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Row::Model(m) => m.slug.clone(),
                Row::Legacy { expanded, .. } => format!("legacy:{expanded}"),
                Row::Sub { name, .. } => format!("sub:{name}"),
            })
            .collect()
    }

    #[test]
    fn keys_round_trip() {
        let key = model_key("codex", "gpt-5");
        assert_eq!(
            parse_model_key(&key),
            Some(("codex".into(), "gpt-5".into()))
        );
        assert_eq!(parse_model_key("legacy-models:codex"), None);
    }

    #[test]
    fn short_names_drop_the_native_family() {
        assert_eq!(model_short_name("GPT-5.5", "codex"), None);
        assert_eq!(
            model_short_name("GPT-5.5 Pro", "codex").as_deref(),
            Some("5.5 Pro")
        );
        assert_eq!(
            model_short_name("Claude Opus 4.6", "claudeAgent").as_deref(),
            Some("Opus 4.6")
        );
        assert_eq!(
            model_short_name("Claude Opus 4.6", "cursor").as_deref(),
            Some("Opus 4.6")
        );
        assert_eq!(model_short_name("Gemini 3 Pro", "cursor"), None);
        assert_eq!(
            model_short_name("Anthropic: Claude Opus", "pi").as_deref(),
            Some("Opus")
        );
    }

    #[test]
    fn opens_on_favorites_and_groups_them_first() {
        let mut old = item("codex", "old", "Old");
        old.legacy = true;
        let instances = [
            instance(
                "codex",
                vec![
                    item("codex", "gpt", "GPT"),
                    item("codex", "mini", "Mini"),
                    old,
                ],
            ),
            instance("claudeAgent", vec![item("claudeAgent", "opus", "Opus")]),
        ];
        let favorites = [("codex".to_owned(), "mini".to_owned())];
        let c = ctx(&instances, &favorites);
        assert_eq!(c.initial_tab(), Tab::Favorites);
        let none = HashSet::new();
        let tab = Tab::Instance("codex".into());
        let listing = c.listing(&tab, "", &none, &none);
        assert_eq!(slugs(&listing.rows), ["mini", "gpt", "legacy:false"]);
        let expanded = HashSet::from(["codex".to_owned()]);
        let listing = c.listing(&tab, "", &expanded, &none);
        assert_eq!(slugs(&listing.rows), ["mini", "gpt", "old", "legacy:true"]);
        let fav = c.listing(&Tab::Favorites, "", &none, &none);
        assert_eq!(slugs(&fav.rows), ["mini"]);
        assert_eq!(c.adjacent(&Tab::Favorites, true), tab);
        assert_eq!(
            c.adjacent(&Tab::Favorites, false),
            Tab::Instance("claudeAgent".into())
        );
    }

    #[test]
    fn search_ranks_across_providers() {
        let instances = [
            instance(
                "codex",
                vec![item("codex", "gpt", "GPT-5"), item("codex", "o", "Omni")],
            ),
            instance("claudeAgent", vec![item("claudeAgent", "opus", "Opus")]),
        ];
        let c = ctx(&instances, &[]);
        let none = HashSet::new();
        let listing = c.listing(&Tab::Favorites, "opus", &none, &none);
        assert_eq!(slugs(&listing.rows), ["opus"]);
        let listing = c.listing(&Tab::Favorites, "claude", &none, &none);
        assert_eq!(slugs(&listing.rows), ["opus"], "matches the provider too");
        let listing = c.listing(&Tab::Favorites, "o", &none, &none);
        assert_eq!(slugs(&listing.rows)[0], "o", "exact name first");
    }

    #[test]
    fn backends_fold_their_models() {
        let mut a = item("fx", "a", "A");
        a.sub_provider = Some("Cloud".into());
        let mut i = instance("fx", vec![item("fx", "d", "Default"), a]);
        i.sub_providers = vec![
            ("Cloud".into(), None),
            ("Local".into(), Some("Signed out".into())),
        ];
        let instances = [i];
        let c = Ctx {
            active_instance: "fx",
            ..ctx(&instances, &[])
        };
        let none = HashSet::new();
        let tab = Tab::Instance("fx".into());
        assert_eq!(
            slugs(&c.listing(&tab, "", &none, &none).rows),
            ["d", "sub:Cloud", "sub:Local"]
        );
        let open = HashSet::from([super::sub_key("fx", "Cloud")]);
        assert_eq!(
            slugs(&c.listing(&tab, "", &none, &open).rows),
            ["d", "sub:Cloud", "a", "sub:Local"]
        );
    }

    #[test]
    fn a_lock_keeps_the_thread_on_its_provider() {
        let instances = [
            instance("codex", vec![item("codex", "gpt", "GPT")]),
            instance("claudeAgent", vec![item("claudeAgent", "opus", "Opus")]),
        ];
        let lock = Lock {
            driver: "claudeAgent".into(),
            group: None,
        };
        let c = Ctx {
            lock: Some(&lock),
            ..ctx(&instances, &[])
        };
        assert_eq!(c.initial_tab(), Tab::Instance("codex".into()));
        assert_eq!(c.lock_disabled(), HashSet::from(["codex".to_owned()]));
        assert_eq!(c.rail()[0].id, "claudeAgent");
        let none = HashSet::new();
        assert_eq!(
            slugs(&c.listing(&Tab::Favorites, "gpt", &none, &none).rows),
            Vec::<String>::new()
        );
    }

    #[test]
    fn update_notice_names_the_models() {
        let p: crate::model::Provider = serde_json::from_value(serde_json::json!({
            "instanceId": "codex", "driver": "codex",
            "updateRequiredModels": [
                { "slug": "a", "name": "GPT-6", "minVersion": "0.9.0" },
                { "slug": "b", "name": "GPT-6 Pro", "minVersion": "0.10.0" }],
            "versionAdvisory": { "latestVersion": "0.9.5" } }))
        .unwrap();
        let notice = update_required_notice(&p, "").unwrap();
        assert!(notice.contains("GPT-6 and GPT-6 Pro"), "{notice}");
        assert!(
            notice.contains("v0.10.0") && notice.contains("v0.9.5"),
            "{notice}"
        );
        assert!(super::update_channel_lags(&p, ""));
        assert_eq!(update_required_notice(&p, "zzz"), None);
    }
}
