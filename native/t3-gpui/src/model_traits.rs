//! A model's options (effort, speed, agent modes…) and the values a selection gives them (web:
//! `@t3tools/shared/model`, `client-runtime/modelTraits.ts`, `TraitsPicker.tsx`,
//! `ComposerModelEffort.tsx`, `EffortGlyph.tsx`).

use serde_json::{Value, json};

use crate::model::{Provider, ProviderModel};

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Select {
        options: Vec<Choice>,
        current: Option<String>,
        prompt_injected: Vec<String>,
        reasoning_role: bool,
    },
    Boolean {
        current: Option<bool>,
    },
}

/// `ProviderOptionDescriptor`.
#[derive(Clone, Debug, PartialEq)]
pub struct Descriptor {
    pub id: String,
    pub label: String,
    pub kind: Kind,
}

/// `REASONING_EFFORT_OPTION_IDS` plus `thinking`.
const REASONING_IDS: [&str; 8] = [
    "reasoningEffort",
    "effort",
    "reasoning",
    "variant",
    "reasoning_effort",
    "thinking_level",
    "thought_level",
    "thinking",
];

/// The variant choice that sends no variant (`DEFAULT_VARIANT_CHOICE_ID`).
const DEFAULT_VARIANT: &str = "t3:default";

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(str::to_owned))
        .collect()
}

impl Descriptor {
    pub fn parse(v: &Value) -> Option<Self> {
        let kind = match v["type"].as_str()? {
            "select" => Kind::Select {
                options: v["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|o| {
                        Some(Choice {
                            id: o["id"].as_str()?.to_owned(),
                            label: o["label"].as_str()?.to_owned(),
                            description: o["description"].as_str().map(str::to_owned),
                            is_default: o["isDefault"] == true,
                        })
                    })
                    .collect(),
                current: v["currentValue"].as_str().map(str::to_owned),
                prompt_injected: strings(&v["promptInjectedValues"]),
                reasoning_role: v["role"] == "reasoning",
            },
            "boolean" => Kind::Boolean {
                current: v["currentValue"].as_bool(),
            },
            _ => return None,
        };
        Some(Self {
            id: v["id"].as_str()?.to_owned(),
            label: v["label"].as_str()?.to_owned(),
            kind,
        })
    }

    pub fn is_select(&self) -> bool {
        matches!(self.kind, Kind::Select { .. })
    }

    pub fn choices(&self) -> &[Choice] {
        match &self.kind {
            Kind::Select { options, .. } => options,
            Kind::Boolean { .. } => &[],
        }
    }

    fn prompt_injected(&self) -> &[String] {
        match &self.kind {
            Kind::Select {
                prompt_injected, ..
            } => prompt_injected,
            Kind::Boolean { .. } => &[],
        }
    }

    pub fn bool_value(&self) -> Option<bool> {
        match self.kind {
            Kind::Boolean { current } => current,
            Kind::Select { .. } => None,
        }
    }

    /// `isReasoningControl`.
    pub fn is_reasoning(&self) -> bool {
        matches!(
            self.kind,
            Kind::Select {
                reasoning_role: true,
                ..
            }
        ) || REASONING_IDS.contains(&self.id.as_str())
    }

    /// `selectableProviderOptionChoices`: prompt-injected levels such as Ultrathink still work
    /// when typed, but pickers do not offer them.
    pub fn selectable(&self) -> Vec<&Choice> {
        let injected = self.prompt_injected();
        self.choices()
            .iter()
            .filter(|c| !injected.contains(&c.id))
            .collect()
    }
}

/// A selection's raw value for an option id; `options` is the array form or the legacy object.
fn raw(options: &Value, id: &str) -> Option<Value> {
    match options {
        Value::Array(list) => list
            .iter()
            .find(|o| o["id"] == id)
            .map(|o| o["value"].clone()),
        Value::Object(map) => map.get(id).cloned(),
        _ => None,
    }
    .filter(|v| v.is_string() || v.is_boolean())
}

/// `resolveDescriptorChoiceValue`.
fn resolve_choice(d: &Descriptor, raw: Option<&str>) -> Option<String> {
    let Kind::Select {
        options,
        current,
        prompt_injected,
        ..
    } = &d.kind
    else {
        return None;
    };
    let default = || options.iter().find(|o| o.is_default).map(|o| o.id.clone());
    let fallback = || current.clone().or_else(default);
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback();
    };
    let listed = options.iter().any(|o| o.id == value);
    if options.is_empty() {
        Some(value.to_owned())
    } else if prompt_injected.iter().any(|p| p == value) && listed {
        default()
    } else if listed {
        Some(value.to_owned())
    } else {
        fallback()
    }
}

fn with_current(mut d: Descriptor, raw: Option<&Value>) -> Descriptor {
    let resolved = match (&d.kind, raw) {
        (Kind::Boolean { .. }, Some(Value::Bool(b))) => {
            d.kind = Kind::Boolean { current: Some(*b) };
            return d;
        }
        (Kind::Boolean { .. }, _) => return d,
        (Kind::Select { current, .. }, Some(Value::String(s))) => {
            let _ = current;
            resolve_choice(&d, Some(s))
        }
        (Kind::Select { current, .. }, _) => resolve_choice(&d, current.clone().as_deref()),
    };
    if let Kind::Select { current, .. } = &mut d.kind {
        *current = resolved;
    }
    d
}

/// `withLegacyUltracodeEffort`: Ultracode was a Claude effort level that ran at xhigh.
fn with_legacy_ultracode(descriptors: &[Descriptor], selections: &Value) -> Value {
    let ultracode_toggle = descriptors
        .iter()
        .any(|d| d.id == "ultracode" && matches!(d.kind, Kind::Boolean { .. }));
    if raw(selections, "effort") != Some(json!("ultracode")) || !ultracode_toggle {
        return selections.clone();
    }
    let mut list: Vec<Value> = match selections {
        Value::Array(list) => list.clone(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| json!({ "id": k, "value": v }))
            .collect(),
        _ => Vec::new(),
    };
    for s in &mut list {
        if s["id"] == "effort" && s["value"] == "ultracode" {
            s["value"] = json!("xhigh");
        }
    }
    if raw(selections, "ultracode").is_none() {
        list.push(json!({ "id": "ultracode", "value": true }));
    }
    Value::Array(list)
}

/// `getProviderOptionDescriptors`: the model's options with the selection's values.
pub fn descriptors(option_descriptors: &Value, selections: &Value) -> Vec<Descriptor> {
    let base: Vec<Descriptor> = option_descriptors
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Descriptor::parse)
        .collect();
    let selections = with_legacy_ultracode(&base, selections);
    base.into_iter()
        .map(|d| {
            let own = match &d.kind {
                Kind::Boolean { current } => current.map(Value::Bool),
                Kind::Select { current, .. } => current.clone().map(Value::String),
            };
            let value = raw(&selections, &d.id).or(own);
            with_current(d, value.as_ref())
        })
        .collect()
}

/// `getReportedOptionValue`: what the provider says it runs, when the user never chose it.
fn reported_value(id: &str, selection: Option<&Value>, reported: Option<&Value>) -> Option<Value> {
    let (selection, reported) = (selection?, reported?);
    if selection["instanceId"] != reported["instanceId"]
        || selection["model"] != reported["model"]
        || raw(&selection["options"], id).is_some()
    {
        return None;
    }
    raw(&reported["options"], id)
}

/// `getProviderOptionCurrentValue`.
pub fn current_value(
    d: &Descriptor,
    selection: Option<&Value>,
    reported: Option<&Value>,
) -> Option<Value> {
    let explicit = selection.is_some_and(|s| raw(&s["options"], &d.id).is_some());
    if let Some(v) = reported_value(&d.id, selection, reported) {
        return Some(v);
    }
    if d.id == "variant" && selection.is_some() && !explicit {
        return d
            .choices()
            .iter()
            .any(|c| c.id == DEFAULT_VARIANT)
            .then(|| json!(DEFAULT_VARIANT));
    }
    match &d.kind {
        Kind::Boolean { current } => current.map(Value::Bool),
        Kind::Select {
            options, current, ..
        } => current
            .clone()
            .or_else(|| options.iter().find(|o| o.is_default).map(|o| o.id.clone()))
            .map(Value::String),
    }
}

/// `getDescriptorStringValue`.
pub fn string_value(
    d: &Descriptor,
    selection: Option<&Value>,
    reported: Option<&Value>,
) -> Option<String> {
    current_value(d, selection, reported).and_then(|v| v.as_str().map(str::to_owned))
}

/// `getProviderOptionCurrentLabel`.
pub fn current_label(
    d: &Descriptor,
    selection: Option<&Value>,
    reported: Option<&Value>,
) -> Option<String> {
    if let Kind::Boolean { current } = d.kind {
        return current.map(|on| if on { "On" } else { "Off" }.to_owned());
    }
    let value = current_value(d, selection, reported);
    d.choices()
        .iter()
        .find(|c| Some(json!(c.id)) == value)
        .map(|c| c.label.clone())
        .or_else(|| {
            if reported_value(&d.id, selection, reported) == Some(json!("default")) {
                Some("Default".into())
            } else if d.id == "variant" {
                Some("Unknown".into())
            } else {
                None
            }
        })
}

/// `buildProviderOptionSelectionsFromDescriptors`: `None` when nothing has a value.
pub fn build_selections(descriptors: &[Descriptor]) -> Option<Vec<Value>> {
    let out: Vec<Value> = descriptors
        .iter()
        .filter_map(|d| current_value(d, None, None).map(|v| json!({ "id": d.id, "value": v })))
        .collect();
    (!out.is_empty()).then_some(out)
}

/// `replaceDescriptorCurrentValue`.
fn replace(descriptors: &[Descriptor], id: &str, value: &Value) -> Vec<Descriptor> {
    descriptors
        .iter()
        .cloned()
        .map(|mut d| {
            if d.id == id {
                match (&mut d.kind, value) {
                    (Kind::Boolean { current }, Value::Bool(b)) => *current = Some(*b),
                    (Kind::Select { current, .. }, Value::String(s)) => *current = Some(s.clone()),
                    _ => {}
                }
            }
            d
        })
        .collect()
}

/// `isClaudeUltrathinkPrompt`.
pub fn is_ultrathink_prompt(text: &str) -> bool {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\bultrathink\b").unwrap());
    RE.is_match(text)
}

fn strip_ultrathink_prefix(prompt: &str) -> String {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)^Ultrathink:\s*").unwrap());
    RE.replace(prompt, "").into_owned()
}

/// `readPromptUltrathink`: where the prompt says "ultrathink".
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PromptUltrathink {
    None,
    Prefix,
    Body,
}

pub fn read_prompt_ultrathink(prompt: &str) -> PromptUltrathink {
    if !is_ultrathink_prompt(prompt) {
        PromptUltrathink::None
    } else if is_ultrathink_prompt(&strip_ultrathink_prefix(prompt)) {
        PromptUltrathink::Body
    } else {
        PromptUltrathink::Prefix
    }
}

/// `RUNTIME_MODEL_CATALOG_DRIVERS`: drivers that discover models at runtime.
pub fn has_runtime_model_catalog(driver: &str) -> bool {
    matches!(
        driver,
        "opencode" | "antigravity" | "cursor" | "pi" | "acpRegistry"
    )
}

/// `DEFAULT_MODEL_BY_PROVIDER` for the drivers whose default follows the session.
fn runtime_default_alias(driver: &str, model: &str) -> bool {
    matches!(
        (driver, model),
        ("antigravity", "antigravity-default") | ("acpRegistry", "default")
    )
}

/// `keepsUnavailableModelOptions`.
pub fn keeps_unavailable_model_options(driver: &str, model: &str) -> bool {
    driver != "antigravity"
        && !runtime_default_alias(driver, model)
        && has_runtime_model_catalog(driver)
}

/// `MODEL_SLUG_ALIASES_BY_PROVIDER` + `normalizeModelSlug`.
pub fn normalize_slug(model: &str, driver: &str) -> String {
    let trimmed = model.trim();
    let aliased = match driver {
        "codex" => match trimmed {
            "gpt-5-codex" | "5.4" => Some("gpt-5.4"),
            "5.3" | "gpt-5.3" => Some("gpt-5.3-codex"),
            "5.3-spark" | "gpt-5.3-spark" => Some("gpt-5.3-codex-spark"),
            _ => None,
        },
        "cursor" => match trimmed {
            "composer" => Some("composer-2"),
            "composer-1.5" | "composer-1" => Some("composer-1.5"),
            "opus-4.6-thinking" | "opus-4.6" => Some("claude-opus-4-6"),
            "sonnet-4.6-thinking" | "sonnet-4.6" => Some("claude-sonnet-4-6"),
            "opus-4.5-thinking" | "opus-4.5" => Some("claude-opus-4-5"),
            _ => None,
        },
        _ => None,
    };
    aliased.unwrap_or(trimmed).to_owned()
}

/// `resolveSelectableModel`: a slug, name or alias to the catalog's slug.
pub fn resolve_selectable<'a>(
    driver: &str,
    value: &str,
    models: &'a [ProviderModel],
) -> Option<&'a str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    models
        .iter()
        .find(|m| m.slug == trimmed)
        .or_else(|| models.iter().find(|m| m.name.to_lowercase() == lower))
        .or_else(|| {
            models
                .iter()
                .find(|m| m.aliases.iter().any(|a| a.to_lowercase() == lower))
        })
        .or_else(|| {
            let normalized = normalize_slug(trimmed, driver);
            models.iter().find(|m| m.slug == normalized)
        })
        .map(|m| m.slug.as_str())
}

/// `getProviderModelCapabilities` without the plan agent (`withoutPlanAgentOption`): the
/// composer offers plan mode on its own toggle.
fn option_descriptors(models: &[ProviderModel], model: &str, driver: &str) -> Value {
    let slug = resolve_selectable(driver, model, models);
    let caps = models
        .iter()
        .find(|m| Some(m.slug.as_str()) == slug)
        .map(|m| m.capabilities["optionDescriptors"].clone())
        .unwrap_or(Value::Null);
    let list = caps
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| {
            if d["type"] != "select" || d["id"] != "agent" {
                return Some(d.clone());
            }
            let options: Vec<Value> = d["options"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|o| o["id"] != "plan")
                .cloned()
                .collect();
            if options.is_empty() {
                return None;
            }
            let mut d = d.clone();
            let keeps = d["currentValue"]
                .as_str()
                .is_some_and(|c| options.iter().any(|o| o["id"] == c));
            if !keeps {
                let current = options
                    .iter()
                    .find(|o| o["isDefault"] == true)
                    .or(options.first())
                    .map(|o| o["id"].clone())
                    .unwrap_or(Value::Null);
                d["currentValue"] = current;
            }
            d["options"] = Value::Array(options);
            Some(d)
        })
        .collect();
    Value::Array(list)
}

/// `withImplicitFastModeDefault`: Fast stays off until the user turns it on.
fn with_implicit_fast_mode(caps: &Value, options: &Value) -> Value {
    if raw(options, "fastMode").is_some() {
        return options.clone();
    }
    let has_toggle = caps
        .as_array()
        .into_iter()
        .flatten()
        .any(|d| d["type"] == "boolean" && d["id"] == "fastMode");
    if !has_toggle {
        return options.clone();
    }
    let mut list = options.as_array().cloned().unwrap_or_default();
    list.push(json!({ "id": "fastMode", "value": false }));
    Value::Array(list)
}

/// `SAVED_OPTION_LABELS`, else the id split into words.
fn saved_option_label(id: &str) -> String {
    match id {
        "agent" => crate::i18n::t("Agent"),
        "effort" => crate::i18n::t("Effort"),
        "reasoningEffort" => crate::i18n::t("Reasoning effort"),
        "variant" => crate::i18n::t("Reasoning"),
        _ => {
            let mut out = String::new();
            let mut prev: Option<char> = None;
            for c in id.chars() {
                if c.is_ascii_uppercase()
                    && prev.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit())
                {
                    out.push(' ');
                }
                out.push(c);
                prev = Some(c);
            }
            let mut chars = out.chars();
            chars
                .next()
                .map(|f| f.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        }
    }
}

/// `buildUnavailableModelOptionDescriptors`: a model gone from the catalog keeps showing what it
/// was set to.
fn unavailable_descriptors(options: &Value) -> Vec<Descriptor> {
    options
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| !(o["id"] == "agent" && o["value"] == "plan"))
        .filter_map(|o| {
            let id = o["id"].as_str()?.to_owned();
            let label = saved_option_label(&id);
            let kind = match &o["value"] {
                Value::Bool(b) => Kind::Boolean { current: Some(*b) },
                Value::String(s) => Kind::Select {
                    options: vec![Choice {
                        id: s.clone(),
                        label: s.clone(),
                        description: None,
                        is_default: false,
                    }],
                    current: Some(s.clone()),
                    prompt_injected: Vec::new(),
                    reasoning_role: false,
                },
                _ => return None,
            };
            Some(Descriptor { id, label, kind })
        })
        .collect()
}

/// The selected model's traits with their shown values (`useTraitsSelection`).
#[derive(Clone, Debug)]
pub struct Traits {
    pub descriptors: Vec<Descriptor>,
    /// `{instanceId, model, options}`: what the composer would send.
    pub selection: Value,
    pub reported: Option<Value>,
    pub ultrathink_controlled: bool,
    pub ultrathink_in_body: bool,
    pub model_unavailable: bool,
}

impl Traits {
    /// `resolveComposerTraitsInput` + `getTraitsSectionVisibility` for a model selection.
    pub fn new(
        provider: &Provider,
        selection: &Value,
        prompt: &str,
        reported: Option<&Value>,
    ) -> Self {
        let model = selection["model"].as_str().unwrap_or("");
        let caps = option_descriptors(&provider.models, model, &provider.driver);
        let options = with_implicit_fast_mode(&caps, &selection["options"]);
        let model_unavailable = keeps_unavailable_model_options(&provider.driver, model)
            && !provider
                .models
                .iter()
                .any(|m| m.slug == normalize_slug(model, &provider.driver));
        let descriptors = if model_unavailable {
            unavailable_descriptors(&options)
        } else {
            descriptors(&caps, &options)
        };
        let ultrathink = read_prompt_ultrathink(prompt);
        let ultrathink_controlled = ultrathink != PromptUltrathink::None
            && descriptors
                .iter()
                .find(|d| d.is_select())
                .is_some_and(|d| !d.prompt_injected().is_empty());
        let mut selection = json!({ "instanceId": selection["instanceId"], "model": model });
        if options.as_array().is_some_and(|o| !o.is_empty()) {
            selection["options"] = options;
        }
        Self {
            descriptors,
            selection,
            reported: reported.cloned(),
            ultrathink_controlled,
            ultrathink_in_body: ultrathink_controlled && ultrathink == PromptUltrathink::Body,
            model_unavailable,
        }
    }

    pub fn primary(&self) -> Option<&Descriptor> {
        self.descriptors.iter().find(|d| d.is_select())
    }

    fn find(&self, id: &str) -> Option<&Descriptor> {
        self.descriptors.iter().find(|d| d.id == id)
    }

    pub fn context_window(&self) -> Option<&Descriptor> {
        self.descriptors
            .iter()
            .find(|d| d.is_select() && d.id == "contextWindow")
    }

    /// `hasAnyControls`.
    pub fn has_any_controls(&self) -> bool {
        let has = |id: &str, select: bool| {
            self.descriptors
                .iter()
                .any(|d| d.id == id && d.is_select() == select)
        };
        self.primary().is_some()
            || has("thinking", false)
            || has("fastMode", false)
            || has("agent", true)
            || (self.model_unavailable && !self.descriptors.is_empty())
    }

    fn is_primary(&self, d: &Descriptor) -> bool {
        self.primary().is_some_and(|p| p.id == d.id)
    }

    /// The option a select shows, where an Ultrathink prompt owns the primary select.
    pub fn select_value(&self, d: &Descriptor) -> String {
        if self.ultrathink_controlled && self.is_primary(d) {
            return "ultrathink".into();
        }
        string_value(d, Some(&self.selection), self.reported.as_ref()).unwrap_or_default()
    }

    pub fn label_of(&self, d: &Descriptor) -> Option<String> {
        current_label(d, Some(&self.selection), self.reported.as_ref())
    }

    /// `getTraitSelectChange`: the prompt and options after picking `value`, or `None` when the
    /// pick cannot apply.
    pub fn select_change(&self, id: &str, prompt: &str, value: &str) -> Option<(String, Value)> {
        let d = self.find(id)?;
        if value.is_empty() || d.prompt_injected().iter().any(|p| p == value) {
            return None;
        }
        let primary = self.is_primary(d);
        if primary && self.ultrathink_in_body {
            return None;
        }
        let prompt = if primary && self.ultrathink_controlled {
            strip_ultrathink_prefix(prompt)
        } else {
            prompt.to_owned()
        };
        let options = build_selections(&replace(&self.descriptors, id, &json!(value)));
        Some((prompt, options.map(Value::Array).unwrap_or(Value::Null)))
    }

    /// The options after turning a two-state option on or off.
    pub fn boolean_change(&self, id: &str, value: bool) -> Value {
        build_selections(&replace(&self.descriptors, id, &json!(value)))
            .map(Value::Array)
            .unwrap_or(Value::Null)
    }

    /// `getReasoningTraitStep`: the next (or previous) reasoning level's prompt and options.
    pub fn reasoning_step(&self, prompt: &str, forward: bool) -> Option<(String, Value)> {
        if self.model_unavailable || self.ultrathink_in_body {
            return None;
        }
        let d = self
            .descriptors
            .iter()
            .find(|d| d.is_select() && d.is_reasoning())?;
        let choices: Vec<&str> = d.selectable().iter().map(|c| c.id.as_str()).collect();
        if choices.len() < 2 {
            return None;
        }
        let current = if self.is_primary(d) && self.ultrathink_controlled {
            Some("ultrathink".to_owned())
        } else {
            string_value(d, Some(&self.selection), self.reported.as_ref())
        };
        let mut ordered: Vec<&str> = d.choices().iter().map(|c| c.id.as_str()).collect();
        if !forward {
            ordered.reverse();
        }
        let position = [current, string_value(d, None, None)]
            .iter()
            .flatten()
            .find_map(|v| ordered.iter().position(|o| o == v));
        let start = position.map_or(0, |p| p + 1);
        let wrap = position.unwrap_or(0);
        let next = ordered[start..]
            .iter()
            .chain(&ordered[..wrap])
            .find(|o| choices.contains(o))?;
        let (prompt, options) = self.select_change(&d.id.clone(), prompt, next)?;
        (!options.is_null()).then_some((prompt, options))
    }
}

/// `buildTraitsTriggerDisplay`: the summary label, the speed ("Fast"/"Ultrafast") and Ultracode.
pub struct TriggerDisplay {
    pub label: String,
    pub speed: Option<&'static str>,
    pub ultracode: bool,
}

pub fn trigger_display(traits: &Traits) -> TriggerDisplay {
    let primary_id = traits.primary().map(|d| d.id.clone());
    let mut fast_fallback: Option<String> = None;
    let mut speed: Option<&'static str> = None;
    let mut reasoning_index: Option<usize> = None;
    let mut ultracode = false;
    let mut labels: Vec<String> = Vec::new();
    for d in &traits.descriptors {
        if d.id == "fastMode" && !d.is_select() {
            speed = (d.bool_value() == Some(true)).then_some("Fast");
            fast_fallback = Some(speed.map_or_else(|| crate::i18n::t("Normal"), str::to_owned));
            continue;
        }
        if d.id == "ultracode" && !d.is_select() {
            if d.bool_value() == Some(true) {
                ultracode = true;
                labels.push(d.label.clone());
            }
            continue;
        }
        if d.id == "serviceTier" && d.is_select() {
            let current = string_value(d, None, None);
            let tier = |label: &str| d.choices().iter().find(|c| c.label == label);
            let (fast, ultra) = (tier("Fast"), tier("Ultrafast"));
            let is = |c: Option<&Choice>| c.is_some_and(|c| Some(&c.id) == current.as_ref());
            if ((fast.is_some() || ultra.is_some()) && current.as_deref() == Some("default"))
                || is(fast)
                || is(ultra)
            {
                speed = if is(ultra) {
                    Some("Ultrafast")
                } else if is(fast) {
                    Some("Fast")
                } else {
                    None
                };
                fast_fallback = Some(
                    d.choices()
                        .iter()
                        .find(|c| Some(&c.id) == current.as_ref())
                        .map_or_else(|| crate::i18n::t("Normal"), |c| c.label.clone()),
                );
                continue;
            }
        }
        let label = if traits.ultrathink_controlled && Some(&d.id) == primary_id.as_ref() {
            Some("Ultrathink".to_owned())
        } else if let Some(on) = d.bool_value() {
            Some(crate::i18n::tv(
                if on { "{label} On" } else { "{label} Off" },
                &[("label", &d.label)],
            ))
        } else if d.is_select() {
            traits
                .label_of(d)
                .or_else(|| (d.id == "thinking").then(|| d.label.clone()))
        } else {
            None
        };
        if let Some(label) = label.filter(|l| !l.is_empty()) {
            if reasoning_index.is_none() && d.is_select() && d.is_reasoning() {
                reasoning_index = Some(labels.len());
            }
            labels.push(label);
        }
    }
    if labels.is_empty()
        && let Some(label) = fast_fallback
    {
        return TriggerDisplay {
            label,
            speed,
            ultracode,
        };
    }
    if let Some(s) = speed {
        match reasoning_index {
            Some(i) => labels[i] = format!("{} {s}", labels[i]),
            None => labels.push(s.to_owned()),
        }
    }
    TriggerDisplay {
        label: labels.join(" · "),
        speed,
        ultracode,
    }
}

/// `splitSpeed` + `columnControls`: the effort column's reasoning control, its other options,
/// and the footer's speed and Ultracode controls.
pub struct Columns<'a> {
    pub effort: Option<&'a Descriptor>,
    pub others: Vec<&'a Descriptor>,
    pub speed_select: Option<&'a Descriptor>,
    pub fast_toggle: Option<&'a Descriptor>,
    pub ultracode_toggle: Option<&'a Descriptor>,
}

pub fn columns(traits: &Traits) -> Columns<'_> {
    let selects = traits.descriptors.iter().filter(|d| d.is_select());
    let toggles = traits.descriptors.iter().filter(|d| !d.is_select());
    let speed_select = selects.clone().find(|d| d.id == "serviceTier");
    let fast_toggle = toggles.clone().find(|d| d.id == "fastMode");
    let ultracode_toggle = toggles.clone().find(|d| d.id == "ultracode");
    let controls: Vec<&Descriptor> = selects
        .filter(|d| d.id != "serviceTier")
        .chain(toggles.filter(|d| d.id != "fastMode" && d.id != "ultracode"))
        .collect();
    let effort = controls.iter().copied().find(|d| d.is_reasoning());
    let others = controls
        .into_iter()
        .filter(|d| Some(d.id.as_str()) != effort.map(|e| e.id.as_str()))
        .collect();
    Columns {
        effort,
        others,
        speed_select,
        fast_toggle,
        ultracode_toggle,
    }
}

/// `resolveEffortGlyph`: one bar per ordinary level, filled up to the current one.
#[derive(Clone, Debug, PartialEq)]
pub struct Glyph {
    pub count: usize,
    pub filled: usize,
    /// Max, Default, Ultra, prompt-injected and workflow levels keep their names.
    pub special: Option<String>,
    pub label: String,
}

const NAMED_LEVELS: [&str; 4] = ["ultracode", "max", "default", "ultra"];
const MAX_BARS: usize = 7;

pub fn effort_glyph(d: &Descriptor, current: Option<&str>) -> Option<Glyph> {
    let special =
        |id: &str| d.prompt_injected().iter().any(|p| p == id) || NAMED_LEVELS.contains(&id);
    let levels: Vec<&Choice> = d.choices().iter().filter(|c| !special(&c.id)).collect();
    let current = current?;
    if levels.len() < 2 || levels.len() > MAX_BARS {
        return None;
    }
    let starts_at_off = matches!(levels[0].id.as_str(), "off" | "none");
    let count = if starts_at_off {
        levels.len() - 1
    } else {
        levels.len()
    };
    if special(current) {
        let label = d
            .choices()
            .iter()
            .find(|c| c.id == current)
            .map_or_else(|| current.to_owned(), |c| c.label.clone());
        return Some(Glyph {
            count,
            filled: count,
            special: Some(label.clone()),
            label,
        });
    }
    let index = levels.iter().position(|c| c.id == current)?;
    Some(Glyph {
        count,
        filled: if starts_at_off { index } else { index + 1 },
        special: None,
        label: levels[index].label.clone(),
    })
}

/// `effortBarHeights`: whole-pixel bars rising by one step to `max_bar`.
pub fn bar_heights(count: usize, max_bar: f32) -> Vec<f32> {
    let step = (max_bar / 2. / (count.max(2) - 1) as f32).round().max(1.);
    (0..count)
        .map(|i| max_bar - (count - 1 - i) as f32 * step)
        .collect()
}

/// What the model trigger shows after the model name (`describeComposerEffort`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffortSuffix {
    pub word: Option<String>,
    pub glyph: Option<(usize, usize)>,
    pub speed: Option<&'static str>,
    pub ultracode: bool,
    pub context_window: Option<String>,
    /// The tooltip's detail: every trait in one line.
    pub detail: Option<String>,
}

impl EffortSuffix {
    pub fn is_empty(&self) -> bool {
        self.word.is_none()
            && self.glyph.is_none()
            && self.speed.is_none()
            && !self.ultracode
            && self.context_window.is_none()
    }
}

pub fn describe_effort(traits: &Traits, bars: bool) -> EffortSuffix {
    if !traits.has_any_controls() {
        return EffortSuffix::default();
    }
    let display = trigger_display(traits);
    let reasoning = columns(traits).effort;
    let ultrathink = traits.ultrathink_controlled
        && reasoning.is_some_and(|r| traits.primary().is_some_and(|p| p.id == r.id));
    let glyph = reasoning.filter(|r| r.is_select()).and_then(|r| {
        let current = if ultrathink {
            Some("ultrathink".to_owned())
        } else {
            string_value(r, Some(&traits.selection), traits.reported.as_ref())
        };
        effort_glyph(r, current.as_deref())
    });
    let word = match (&glyph, reasoning) {
        (Some(g), _) => g
            .special
            .clone()
            .or_else(|| (!bars).then(|| g.label.clone())),
        (None, None) => None,
        (None, Some(r)) => match r.bool_value() {
            Some(on) => Some(crate::i18n::tv(
                if on { "{option} On" } else { "{option} Off" },
                &[("option", &r.label)],
            )),
            None if !r.is_select() => {
                Some(crate::i18n::tv("{option} Off", &[("option", &r.label)]))
            }
            None if ultrathink => Some("Ultrathink".into()),
            None => traits
                .label_of(r)
                .or_else(|| (r.id == "thinking").then(|| r.label.clone())),
        },
    };
    let context_window = traits.context_window().and_then(|d| traits.label_of(d));
    EffortSuffix {
        glyph: glyph
            .as_ref()
            .filter(|_| word.is_none())
            .map(|g| (g.count, g.filled)),
        word,
        speed: display.speed,
        ultracode: display.ultracode,
        context_window,
        detail: (!display.label.is_empty()).then_some(display.label),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PromptUltrathink, Traits, bar_heights, columns, describe_effort, descriptors, effort_glyph,
        read_prompt_ultrathink, trigger_display,
    };
    use serde_json::{Value, json};

    fn effort() -> Value {
        json!({ "id": "effort", "label": "Effort", "type": "select",
            "promptInjectedValues": ["ultrathink"],
            "options": [
                { "id": "low", "label": "Low" },
                { "id": "medium", "label": "Medium" },
                { "id": "high", "label": "High", "isDefault": true },
                { "id": "max", "label": "Max" },
                { "id": "ultrathink", "label": "Ultrathink" }] })
    }

    fn provider(descriptors: Value) -> crate::model::Provider {
        serde_json::from_value(json!({
            "instanceId": "claudeAgent", "driver": "claudeAgent", "enabled": true,
            "status": "ready", "models": [{ "slug": "opus", "name": "Opus", "isCustom": false,
                "capabilities": { "optionDescriptors": descriptors } }] }))
        .unwrap()
    }

    fn traits(descriptors: Value, options: Value, prompt: &str) -> Traits {
        let selection = json!({ "instanceId": "claudeAgent", "model": "opus", "options": options });
        Traits::new(&provider(descriptors), &selection, prompt, None)
    }

    #[test]
    fn selections_set_values_and_fall_back_to_the_default() {
        let list = json!([effort()]);
        let d = descriptors(&list, &json!([{ "id": "effort", "value": "low" }]));
        assert_eq!(
            super::string_value(&d[0], None, None).as_deref(),
            Some("low")
        );
        let d = descriptors(&list, &json!([{ "id": "effort", "value": "bogus" }]));
        assert_eq!(
            super::string_value(&d[0], None, None).as_deref(),
            Some("high")
        );
        let d = descriptors(&list, &json!([{ "id": "effort", "value": "ultrathink" }]));
        assert_eq!(
            super::string_value(&d[0], None, None).as_deref(),
            Some("high"),
            "a typed-only level is not a stored choice"
        );
        let d = descriptors(&list, &json!({ "effort": "medium" }));
        assert_eq!(
            super::string_value(&d[0], None, None).as_deref(),
            Some("medium")
        );
    }

    #[test]
    fn legacy_ultracode_effort_becomes_the_toggle() {
        let list =
            json!([effort(), { "id": "ultracode", "label": "Ultracode", "type": "boolean" }]);
        let d = descriptors(&list, &json!([{ "id": "effort", "value": "ultracode" }]));
        assert_eq!(d[1].bool_value(), Some(true));
    }

    #[test]
    fn ultrathink_in_the_prompt_owns_the_effort() {
        assert_eq!(read_prompt_ultrathink("plain"), PromptUltrathink::None);
        assert_eq!(
            read_prompt_ultrathink("Ultrathink:\nfix"),
            PromptUltrathink::Prefix
        );
        assert_eq!(
            read_prompt_ultrathink("please ultrathink"),
            PromptUltrathink::Body
        );
        let t = traits(json!([effort()]), json!([]), "Ultrathink: go");
        assert_eq!(t.select_value(t.primary().unwrap()), "ultrathink");
        let (prompt, options) = t.select_change("effort", "Ultrathink: go", "low").unwrap();
        assert_eq!(prompt, "go");
        assert_eq!(options, json!([{ "id": "effort", "value": "low" }]));
        let body = traits(json!([effort()]), json!([]), "ultrathink about it");
        assert!(
            body.select_change("effort", "ultrathink about it", "low")
                .is_none()
        );
        assert_eq!(trigger_display(&body).label, "Ultrathink");
    }

    #[test]
    fn trigger_joins_traits_and_marks_speed() {
        let fast = json!({ "id": "fastMode", "label": "Fast", "type": "boolean" });
        let t = traits(
            json!([effort(), fast]),
            json!([{ "id": "fastMode", "value": true }]),
            "",
        );
        let display = trigger_display(&t);
        assert_eq!(display.label, "High Fast");
        assert_eq!(display.speed, Some("Fast"));
        let off = traits(json!([effort(), fast]), json!([]), "");
        assert_eq!(
            off.selection["options"],
            json!([{ "id": "fastMode", "value": false }]),
            "Fast is off until chosen"
        );
        assert_eq!(trigger_display(&off).label, "High");
    }

    #[test]
    fn glyph_counts_ordinary_levels() {
        let d = descriptors(&json!([effort()]), &Value::Null).remove(0);
        let g = effort_glyph(&d, Some("medium")).unwrap();
        assert_eq!((g.count, g.filled, g.special), (3, 2, None));
        let max = effort_glyph(&d, Some("max")).unwrap();
        assert_eq!((max.filled, max.special.as_deref()), (3, Some("Max")));
        assert_eq!(bar_heights(3, 12.), vec![6., 9., 12.]);
        assert_eq!(bar_heights(1, 12.), vec![12.]);
        let suffix = describe_effort(&traits(json!([effort()]), json!([]), ""), true);
        assert_eq!((suffix.word, suffix.glyph), (None, Some((3, 3))));
        let suffix = describe_effort(&traits(json!([effort()]), json!([]), ""), false);
        assert_eq!(suffix.word.as_deref(), Some("High"));
    }

    #[test]
    fn steps_through_reasoning_levels() {
        let t = traits(
            json!([effort()]),
            json!([{ "id": "effort", "value": "max" }]),
            "",
        );
        let (_, next) = t.reasoning_step("", true).unwrap();
        assert_eq!(
            next,
            json!([{ "id": "effort", "value": "low" }]),
            "wraps past Ultrathink"
        );
        let (_, prev) = t.reasoning_step("", false).unwrap();
        assert_eq!(prev, json!([{ "id": "effort", "value": "high" }]));
    }

    #[test]
    fn columns_split_speed_from_levels() {
        let agent = json!({ "id": "agent", "label": "Agent", "type": "select",
            "options": [{ "id": "build", "label": "Build" }, { "id": "plan", "label": "Plan" }] });
        let tier = json!({ "id": "serviceTier", "label": "Speed", "type": "select",
            "options": [{ "id": "default", "label": "Standard" }, { "id": "fast", "label": "Fast" }] });
        let t = traits(json!([agent, effort(), tier]), json!([]), "");
        let c = columns(&t);
        assert_eq!(c.effort.unwrap().id, "effort");
        let others: Vec<&str> = c.others.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(others, ["agent"]);
        assert_eq!(c.speed_select.unwrap().id, "serviceTier");
        assert_eq!(
            c.others[0].choices().len(),
            1,
            "plan mode has its own toggle"
        );
    }

    #[test]
    fn unavailable_runtime_models_keep_their_saved_options() {
        let p: crate::model::Provider = serde_json::from_value(json!({
            "instanceId": "oc", "driver": "opencode", "enabled": true, "status": "ready",
            "models": [] }))
        .unwrap();
        let selection = json!({ "instanceId": "oc", "model": "gone",
            "options": [{ "id": "reasoningEffort", "value": "high" }] });
        let t = Traits::new(&p, &selection, "", None);
        assert!(t.model_unavailable && t.has_any_controls());
        assert_eq!(t.descriptors[0].label, "Reasoning effort");
    }
}
