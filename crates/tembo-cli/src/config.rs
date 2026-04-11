use std::path::{Path, PathBuf};
use tembo_core::{TemboConfig, TemboConfigOverrides, TemboError, load_tembo_config};

#[derive(Debug, Clone, Default)]
pub(crate) struct CommandConfigOverrides {
    pub(crate) strict: Option<bool>,
    pub(crate) theme_name: Option<String>,
    pub(crate) render_theme_dir: Option<PathBuf>,
    pub(crate) render_custom_css: Option<PathBuf>,
    pub(crate) agent_provider_kind: Option<String>,
    pub(crate) agent_provider_model: Option<String>,
    pub(crate) agent_provider_base_url: Option<String>,
    pub(crate) agent_provider_api_key_env: Option<String>,
}

pub(crate) fn load_command_config(
    vault: &Path,
    overrides: CommandConfigOverrides,
) -> Result<TemboConfig, TemboError> {
    let mut config = load_tembo_config(vault)?;
    config.apply_overrides(&TemboConfigOverrides {
        strict: overrides.strict,
        theme_name: overrides.theme_name,
        render_theme_dir: overrides.render_theme_dir,
        render_custom_css: overrides.render_custom_css,
        agent_provider_kind: overrides.agent_provider_kind,
        agent_provider_model: overrides.agent_provider_model,
        agent_provider_base_url: overrides.agent_provider_base_url,
        agent_provider_api_key_env: overrides.agent_provider_api_key_env,
    });
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::{CommandConfigOverrides, load_command_config};
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    #[test]
    fn load_command_config_applies_cli_overrides_on_top_of_file_backed_defaults() {
        let vault = tempdir().expect("vault tempdir");
        fs::create_dir(vault.path().join(".tembo")).expect("create config dir");
        fs::write(
            vault.path().join(".tembo/config.toml"),
            "strict = true\n[theme]\nname = \"paper\"\n[render]\ncss = \"styles/site.css\"\n",
        )
        .expect("write config");

        let config = load_command_config(
            vault.path(),
            CommandConfigOverrides {
                strict: Some(false),
                theme_name: Some("moss".to_string()),
                render_theme_dir: Some(vault.path().join("themes/custom")),
                render_custom_css: Some(vault.path().join("override.css")),
                agent_provider_kind: Some("openai-compatible".to_string()),
                agent_provider_model: Some("gpt-test".to_string()),
                agent_provider_base_url: Some("http://localhost:11434/v1".to_string()),
                agent_provider_api_key_env: Some("TEMBO_TEST_KEY".to_string()),
            },
        )
        .expect("load command config");

        let override_path = vault.path().join("override.css");
        let theme_dir = vault.path().join("themes/custom");
        assert!(!config.strict);
        assert_eq!(config.theme.name, "moss");
        assert_eq!(
            config.render.theme_dir.as_deref(),
            Some(Path::new(&theme_dir))
        );
        assert_eq!(
            config.render.custom_css.as_deref(),
            Some(Path::new(&override_path))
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
    }
}
