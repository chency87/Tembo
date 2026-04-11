use crate::{Result, TemboError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use toml::Value as TomlValue;

const CONFIG_DIR_NAME: &str = ".tembo";
const CONFIG_FILE_NAME: &str = "config.toml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum RenderTheme {
    #[default]
    Paper,
    Midnight,
    Moss,
    Quartz,
}

pub struct RenderThemeData {
    pub slug: &'static str,
    pub name: &'static str,
    pub stylesheet: &'static str,
}

impl RenderTheme {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "default" | "paper" => Some(Self::Paper),
            "midnight" => Some(Self::Midnight),
            "moss" => Some(Self::Moss),
            "quartz" => Some(Self::Quartz),
            _ => None,
        }
    }

    pub fn all_themes() -> Vec<Self> {
        vec![Self::Paper, Self::Midnight, Self::Moss, Self::Quartz]
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SiteConfig {
    pub title: String,
    pub base_url: String,
    pub language: String,
}

impl Default for SiteConfig {
    fn default() -> Self {
        Self {
            title: "Tembo".to_string(),
            base_url: "/".to_string(),
            language: "en".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ThemeConfig {
    pub name: String,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            name: "default".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeTypeConfig {
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocTypeConfig {
    pub knowledge_type: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct KnowledgeConfig {
    pub default_knowledge_type: String,
    pub types: BTreeMap<String, KnowledgeTypeConfig>,
    pub doc_types: BTreeMap<String, DocTypeConfig>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentProviderConfig {
    pub kind: String,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub api_key_env: Option<String>,
    pub system_prompt: String,
}

impl Default for AgentProviderConfig {
    fn default() -> Self {
        Self {
            kind: "deterministic".to_string(),
            model: None,
            base_url: None,
            api_key_env: None,
            system_prompt: "You refine fragmented session evidence into concise, reviewable draft knowledge proposals.".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct AgentConfig {
    pub provider: AgentProviderConfig,
}

impl Default for KnowledgeConfig {
    fn default() -> Self {
        let mut types = BTreeMap::new();
        types.insert(
            "wiki".to_string(),
            KnowledgeTypeConfig {
                label: Some("Wiki Knowledge".to_string()),
            },
        );
        types.insert(
            "memory".to_string(),
            KnowledgeTypeConfig {
                label: Some("User Memory".to_string()),
            },
        );
        types.insert(
            "derived".to_string(),
            KnowledgeTypeConfig {
                label: Some("Derived Knowledge".to_string()),
            },
        );

        let mut doc_types = BTreeMap::new();
        doc_types.insert(
            "note".to_string(),
            DocTypeConfig {
                knowledge_type: Some("wiki".to_string()),
                label: Some("Note".to_string()),
            },
        );
        doc_types.insert(
            "index".to_string(),
            DocTypeConfig {
                knowledge_type: Some("wiki".to_string()),
                label: Some("Index".to_string()),
            },
        );
        doc_types.insert(
            "session".to_string(),
            DocTypeConfig {
                knowledge_type: Some("memory".to_string()),
                label: Some("Session".to_string()),
            },
        );
        doc_types.insert(
            "session_message".to_string(),
            DocTypeConfig {
                knowledge_type: Some("memory".to_string()),
                label: Some("Session Message".to_string()),
            },
        );

        Self {
            default_knowledge_type: "wiki".to_string(),
            types,
            doc_types,
        }
    }
}

impl KnowledgeConfig {
    pub fn knowledge_type_for_doc_type(&self, doc_type: &str) -> Option<&str> {
        self.doc_types
            .get(doc_type)
            .and_then(|config| config.knowledge_type.as_deref())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HighlightConfig {
    pub theme: String,
    pub css_classes: bool,
    pub line_numbers: bool,
}

impl Default for HighlightConfig {
    fn default() -> Self {
        Self {
            theme: "base16-ocean.dark".to_string(),
            css_classes: false,
            line_numbers: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MarkupConfig {
    pub tables: bool,
    pub footnotes: bool,
    pub strikethrough: bool,
    pub task_lists: bool,
    pub heading_attrs: bool,
    pub highlight: HighlightConfig,
}

impl Default for MarkupConfig {
    fn default() -> Self {
        Self {
            tables: true,
            footnotes: true,
            strikethrough: true,
            task_lists: true,
            heading_attrs: true,
            highlight: HighlightConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RenderStylesConfig {
    pub theme_dir: Option<PathBuf>,
    pub custom_css: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TemboConfig {
    pub strict: bool,
    pub site: SiteConfig,
    pub theme: ThemeConfig,
    pub knowledge: KnowledgeConfig,
    pub agent: AgentConfig,
    pub params: BTreeMap<String, TomlValue>,
    pub markup: MarkupConfig,
    pub render: RenderStylesConfig,
}

#[derive(Debug, Clone, Default)]
pub struct TemboConfigOverrides {
    pub strict: Option<bool>,
    pub theme_name: Option<String>,
    pub render_theme_dir: Option<PathBuf>,
    pub render_custom_css: Option<PathBuf>,
    pub agent_provider_kind: Option<String>,
    pub agent_provider_model: Option<String>,
    pub agent_provider_base_url: Option<String>,
    pub agent_provider_api_key_env: Option<String>,
}

impl TemboConfig {
    pub fn apply_overrides(&mut self, overrides: &TemboConfigOverrides) {
        if let Some(strict) = overrides.strict {
            self.strict = strict;
        }
        if let Some(theme_name) = overrides.theme_name.as_ref() {
            self.theme.name = theme_name.clone();
        }
        if let Some(theme_dir) = overrides.render_theme_dir.as_ref() {
            self.render.theme_dir = Some(theme_dir.clone());
        }
        if let Some(custom_css) = overrides.render_custom_css.as_ref() {
            self.render.custom_css = Some(custom_css.clone());
        }
        if let Some(kind) = overrides.agent_provider_kind.as_ref() {
            self.agent.provider.kind = kind.clone();
        }
        if let Some(model) = overrides.agent_provider_model.as_ref() {
            self.agent.provider.model = Some(model.clone());
        }
        if let Some(base_url) = overrides.agent_provider_base_url.as_ref() {
            self.agent.provider.base_url = Some(base_url.clone());
        }
        if let Some(api_key_env) = overrides.agent_provider_api_key_env.as_ref() {
            self.agent.provider.api_key_env = Some(api_key_env.clone());
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct TemboConfigFile {
    strict: Option<bool>,
    site: Option<SiteConfigFile>,
    theme: Option<ThemeConfigFile>,
    knowledge: Option<KnowledgeConfigFile>,
    agent: Option<AgentConfigFile>,
    params: Option<BTreeMap<String, TomlValue>>,
    markup: Option<MarkupConfigFile>,
    render: Option<RenderStylesConfigFile>,
}

#[derive(Debug, Deserialize, Default)]
struct SiteConfigFile {
    title: Option<String>,
    base_url: Option<String>,
    language: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct ThemeConfigFile {
    name: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct KnowledgeConfigFile {
    default_knowledge_type: Option<String>,
    types: Option<BTreeMap<String, KnowledgeTypeConfigFile>>,
    doc_types: Option<BTreeMap<String, DocTypeConfigFile>>,
}

#[derive(Debug, Deserialize, Default)]
struct KnowledgeTypeConfigFile {
    label: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct DocTypeConfigFile {
    knowledge_type: Option<String>,
    label: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct AgentConfigFile {
    provider: Option<AgentProviderConfigFile>,
}

#[derive(Debug, Deserialize, Default)]
struct AgentProviderConfigFile {
    kind: Option<String>,
    model: Option<String>,
    base_url: Option<String>,
    api_key_env: Option<String>,
    system_prompt: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct MarkupConfigFile {
    tables: Option<bool>,
    footnotes: Option<bool>,
    strikethrough: Option<bool>,
    task_lists: Option<bool>,
    heading_attrs: Option<bool>,
    highlight: Option<HighlightConfigFile>,
}

#[derive(Debug, Deserialize, Default)]
struct HighlightConfigFile {
    theme: Option<String>,
    css_classes: Option<bool>,
    line_numbers: Option<bool>,
}

#[derive(Debug, Deserialize, Default)]
struct RenderStylesConfigFile {
    theme_dir: Option<PathBuf>,
    css: Option<PathBuf>,
}

pub fn load_tembo_config(root: &Path) -> Result<TemboConfig> {
    let home_dir = std::env::var_os("HOME").map(PathBuf::from);
    load_tembo_config_with_home(root, home_dir.as_deref())
}

fn load_tembo_config_with_home(root: &Path, home_dir: Option<&Path>) -> Result<TemboConfig> {
    let mut config = TemboConfig::default();

    if let Some(global_config_path) = global_config_path(home_dir) {
        let global_base = global_config_path
            .parent()
            .expect("global config file has a parent directory");
        apply_optional_config_file(&mut config, &global_config_path, global_base)?;
    }

    let vault_config_path = vault_config_path(root);
    apply_optional_config_file(&mut config, &vault_config_path, root)?;

    Ok(config)
}

fn read_optional_config_file(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn resolve_config_path(root: &Path, path: PathBuf) -> PathBuf {
    if path.is_relative() {
        root.join(path)
    } else {
        path
    }
}

fn apply_optional_config_file(
    config: &mut TemboConfig,
    path: &Path,
    path_root: &Path,
) -> Result<()> {
    let Some(contents) = read_optional_config_file(path)? else {
        return Ok(());
    };

    let parsed = toml::from_str::<TemboConfigFile>(&contents).map_err(|error| {
        TemboError::InvalidConfig {
            path: path.display().to_string(),
            message: error.to_string(),
        }
    })?;

    if let Some(strict) = parsed.strict {
        config.strict = strict;
    }

    if let Some(site) = parsed.site {
        if let Some(title) = site.title {
            config.site.title = title;
        }
        if let Some(base_url) = site.base_url {
            config.site.base_url = base_url;
        }
        if let Some(language) = site.language {
            config.site.language = language;
        }
    }

    if let Some(theme) = parsed.theme
        && let Some(name) = theme.name
    {
        config.theme.name = name;
    }

    if let Some(knowledge) = parsed.knowledge {
        if let Some(default_knowledge_type) = knowledge.default_knowledge_type {
            config.knowledge.default_knowledge_type = default_knowledge_type;
        }
        if let Some(types) = knowledge.types {
            for (name, type_config) in types {
                config.knowledge.types.insert(
                    name,
                    KnowledgeTypeConfig {
                        label: type_config.label,
                    },
                );
            }
        }
        if let Some(doc_types) = knowledge.doc_types {
            for (name, doc_type_config) in doc_types {
                config.knowledge.doc_types.insert(
                    name,
                    DocTypeConfig {
                        knowledge_type: doc_type_config.knowledge_type,
                        label: doc_type_config.label,
                    },
                );
            }
        }
    }

    if let Some(agent) = parsed.agent
        && let Some(provider) = agent.provider
    {
        if let Some(kind) = provider.kind {
            config.agent.provider.kind = kind;
        }
        if let Some(model) = provider.model {
            config.agent.provider.model = Some(model);
        }
        if let Some(base_url) = provider.base_url {
            config.agent.provider.base_url = Some(base_url);
        }
        if let Some(api_key_env) = provider.api_key_env {
            config.agent.provider.api_key_env = Some(api_key_env);
        }
        if let Some(system_prompt) = provider.system_prompt {
            config.agent.provider.system_prompt = system_prompt;
        }
    }

    if let Some(params) = parsed.params {
        for (key, value) in params {
            config.params.insert(key, value);
        }
    }

    if let Some(markup) = parsed.markup {
        if let Some(tables) = markup.tables {
            config.markup.tables = tables;
        }
        if let Some(footnotes) = markup.footnotes {
            config.markup.footnotes = footnotes;
        }
        if let Some(strikethrough) = markup.strikethrough {
            config.markup.strikethrough = strikethrough;
        }
        if let Some(task_lists) = markup.task_lists {
            config.markup.task_lists = task_lists;
        }
        if let Some(heading_attrs) = markup.heading_attrs {
            config.markup.heading_attrs = heading_attrs;
        }
        if let Some(highlight) = markup.highlight {
            if let Some(theme) = highlight.theme {
                config.markup.highlight.theme = theme;
            }
            if let Some(css_classes) = highlight.css_classes {
                config.markup.highlight.css_classes = css_classes;
            }
            if let Some(line_numbers) = highlight.line_numbers {
                config.markup.highlight.line_numbers = line_numbers;
            }
        }
    }

    if let Some(render) = parsed.render {
        if let Some(theme_dir) = render.theme_dir {
            config.render.theme_dir = Some(resolve_config_path(path_root, theme_dir));
        }
        if let Some(css) = render.css {
            config.render.custom_css = Some(resolve_config_path(path_root, css));
        }
    }

    Ok(())
}

fn global_config_path(home_dir: Option<&Path>) -> Option<PathBuf> {
    home_dir.map(|home| home.join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME))
}

fn vault_config_path(root: &Path) -> PathBuf {
    root.join(CONFIG_DIR_NAME).join(CONFIG_FILE_NAME)
}

#[cfg(test)]
mod tests {
    use super::{TemboConfigOverrides, TomlValue, load_tembo_config, load_tembo_config_with_home};
    use tempfile::tempdir;

    #[test]
    fn load_tembo_config_returns_defaults_when_file_is_missing() {
        let vault = tempdir().expect("vault tempdir");

        let config = load_tembo_config(vault.path()).expect("load config");

        assert!(!config.strict);
        assert_eq!(config.site.title, "Tembo");
        assert_eq!(config.theme.name, "default");
        assert_eq!(config.knowledge.default_knowledge_type, "wiki");
        assert_eq!(config.agent.provider.kind, "deterministic");
        assert_eq!(
            config
                .knowledge
                .knowledge_type_for_doc_type("session_message"),
            Some("memory")
        );
        assert!(config.render.theme_dir.is_none());
        assert!(config.render.custom_css.is_none());
        assert!(config.params.is_empty());
        assert!(config.markup.tables);
    }

    #[test]
    fn load_tembo_config_reads_vault_file_and_resolves_relative_paths_from_vault_root() {
        let vault = tempdir().expect("vault tempdir");
        std::fs::create_dir(vault.path().join(".tembo")).expect("create config dir");
        std::fs::write(
            vault.path().join(".tembo/config.toml"),
            "strict = true\n[site]\ntitle = \"Docs\"\n[theme]\nname = \"garden\"\n[knowledge]\ndefault_knowledge_type = \"research\"\n[knowledge.types.research]\nlabel = \"Research\"\n[knowledge.doc_types.research_note]\nknowledge_type = \"research\"\n[agent.provider]\nkind = \"openai-compatible\"\nmodel = \"gpt-test\"\nbase_url = \"http://localhost:11434/v1\"\napi_key_env = \"TEMBO_TEST_KEY\"\n[params]\naccent = \"#123\"\n[markup]\ntables = false\n[markup.highlight]\nline_numbers = true\n[render]\ntheme_dir = \"themes/nocturne\"\ncss = \"styles/site.css\"\n",
        )
        .expect("write config");

        let config = load_tembo_config(vault.path()).expect("load config");

        assert!(config.strict);
        assert_eq!(config.site.title, "Docs");
        assert_eq!(config.theme.name, "garden");
        assert_eq!(config.knowledge.default_knowledge_type, "research");
        assert_eq!(
            config
                .knowledge
                .knowledge_type_for_doc_type("research_note"),
            Some("research")
        );
        assert_eq!(
            config.params.get("accent").and_then(TomlValue::as_str),
            Some("#123")
        );
        assert_eq!(config.agent.provider.kind, "openai-compatible");
        assert_eq!(config.agent.provider.model.as_deref(), Some("gpt-test"));
        assert_eq!(
            config.agent.provider.base_url.as_deref(),
            Some("http://localhost:11434/v1")
        );
        assert_eq!(
            config.agent.provider.api_key_env.as_deref(),
            Some("TEMBO_TEST_KEY")
        );
        assert!(!config.markup.tables);
        assert!(config.markup.highlight.line_numbers);
        assert_eq!(
            config.render.theme_dir.as_deref(),
            Some(vault.path().join("themes/nocturne").as_path())
        );
        assert_eq!(
            config.render.custom_css.as_deref(),
            Some(vault.path().join("styles/site.css").as_path())
        );
    }

    #[test]
    fn load_tembo_config_merges_global_then_vault_config() {
        let vault = tempdir().expect("vault tempdir");
        let home = tempdir().expect("home tempdir");
        std::fs::create_dir(home.path().join(".tembo")).expect("create global config dir");
        std::fs::write(
            home.path().join(".tembo/config.toml"),
            "strict = true\n[site]\ntitle = \"Global\"\n[theme]\nname = \"global-theme\"\n[params]\naccent = \"#aaa\"\n[render]\ntheme_dir = \"themes/global\"\ncss = \"global.css\"\n",
        )
        .expect("write global config");
        std::fs::create_dir(vault.path().join(".tembo")).expect("create vault config dir");
        std::fs::write(
            vault.path().join(".tembo/config.toml"),
            "strict = false\n[site]\ntitle = \"Vault\"\n[theme]\nname = \"vault-theme\"\n[params]\naccent = \"#bbb\"\n",
        )
        .expect("write config");

        let config =
            load_tembo_config_with_home(vault.path(), Some(home.path())).expect("load config");

        assert!(!config.strict);
        assert_eq!(config.site.title, "Vault");
        assert_eq!(config.theme.name, "vault-theme");
        assert_eq!(
            config.params.get("accent").and_then(TomlValue::as_str),
            Some("#bbb")
        );
        assert_eq!(
            config.render.theme_dir.as_deref(),
            Some(home.path().join(".tembo/themes/global").as_path())
        );
        assert_eq!(
            config.render.custom_css.as_deref(),
            Some(home.path().join(".tembo/global.css").as_path())
        );
    }

    #[test]
    fn load_tembo_config_resolves_global_relative_css_path_from_global_config_dir() {
        let vault = tempdir().expect("vault tempdir");
        let home = tempdir().expect("home tempdir");
        std::fs::create_dir(home.path().join(".tembo")).expect("create global config dir");
        std::fs::write(
            home.path().join(".tembo/config.toml"),
            "[render]\ntheme_dir = \"themes/site\"\ncss = \"styles/site.css\"\n",
        )
        .expect("write global config");

        let config =
            load_tembo_config_with_home(vault.path(), Some(home.path())).expect("load config");

        assert_eq!(
            config.render.theme_dir.as_deref(),
            Some(home.path().join(".tembo/themes/site").as_path())
        );
        assert_eq!(
            config.render.custom_css.as_deref(),
            Some(home.path().join(".tembo/styles/site.css").as_path())
        );
    }

    #[test]
    fn apply_overrides_replaces_loaded_values() {
        let vault = tempdir().expect("vault tempdir");
        std::fs::create_dir(vault.path().join(".tembo")).expect("create config dir");
        std::fs::write(
            vault.path().join(".tembo/config.toml"),
            "strict = true\n[theme]\nname = \"paper\"\n[render]\ncss = \"styles/site.css\"\n",
        )
        .expect("write config");

        let mut config = load_tembo_config(vault.path()).expect("load config");
        config.apply_overrides(&TemboConfigOverrides {
            strict: Some(false),
            theme_name: Some("moss".to_string()),
            render_theme_dir: Some(vault.path().join("themes/custom")),
            render_custom_css: Some(vault.path().join("override.css")),
            agent_provider_kind: Some("openai-compatible".to_string()),
            agent_provider_model: Some("gpt-test".to_string()),
            agent_provider_base_url: Some("http://localhost:11434/v1".to_string()),
            agent_provider_api_key_env: Some("TEMBO_TEST_KEY".to_string()),
        });

        assert!(!config.strict);
        assert_eq!(config.theme.name, "moss");
        assert_eq!(
            config.render.theme_dir.as_deref(),
            Some(vault.path().join("themes/custom").as_path())
        );
        assert_eq!(
            config.render.custom_css.as_deref(),
            Some(vault.path().join("override.css").as_path())
        );
        assert_eq!(config.agent.provider.kind, "openai-compatible");
        assert_eq!(config.agent.provider.model.as_deref(), Some("gpt-test"));
    }
}
