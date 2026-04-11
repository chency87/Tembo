use clap::{Parser, Subcommand};
use std::path::PathBuf;

use crate::commands;

#[derive(Debug, Parser)]
#[command(
    name = "tembo",
    version,
    about = "Index Markdown, PDFs, and images into DataFusion tables"
)]
pub(crate) struct Cli {
    #[arg(long)]
    strict: bool,
    #[arg(long = "no-strict", conflicts_with = "strict")]
    no_strict: bool,
    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    New {
        path: PathBuf,
    },
    Index {
        #[arg(default_value = ".")]
        vault: PathBuf,
    },
    Render {
        #[arg(default_value = ".")]
        vault: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long)]
        theme: Option<String>,
        #[arg(long)]
        theme_dir: Option<PathBuf>,
        #[arg(long)]
        css: Option<PathBuf>,
    },
    Serve {
        #[arg(default_value = ".")]
        vault: PathBuf,
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long)]
        theme: Option<String>,
        #[arg(long)]
        theme_dir: Option<PathBuf>,
        #[arg(long)]
        css: Option<PathBuf>,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 3000)]
        port: u16,
    },
    Session {
        #[command(subcommand)]
        command: SessionCommand,
    },
    Ingest {
        #[command(subcommand)]
        command: IngestCommand,
    },
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
    Inspect {
        #[arg(default_value = ".")]
        vault: PathBuf,
        #[command(subcommand)]
        command: InspectCommand,
    },
    Query {
        #[arg(default_value = ".")]
        vault: PathBuf,
        #[arg(long)]
        sql: String,
        #[arg(long = "dataset")]
        datasets: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum SessionCommand {
    Append {
        #[arg(default_value = ".")]
        vault: PathBuf,
        #[arg(long)]
        session_id: String,
        #[arg(long)]
        speaker: String,
        #[arg(long)]
        role: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        timestamp: Option<String>,
        #[arg(long)]
        component_type: Option<String>,
        #[arg(long = "entity")]
        entities: Vec<String>,
        #[arg(long)]
        event: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum IngestCommand {
    Append {
        #[arg(default_value = ".")]
        vault: PathBuf,
        #[arg(long)]
        session_id: String,
        #[arg(long)]
        speaker: String,
        #[arg(long)]
        role: String,
        #[arg(long)]
        text: String,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        timestamp: Option<String>,
        #[arg(long)]
        component_type: Option<String>,
        #[arg(long = "entity")]
        entities: Vec<String>,
        #[arg(long)]
        event: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum AgentCommand {
    Run {
        #[command(subcommand)]
        job: AgentRunCommand,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum AgentRunCommand {
    SessionToWiki {
        #[arg(default_value = ".")]
        vault: PathBuf,
        #[arg(long)]
        provider: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        api_key_env: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum InspectCommand {
    Tables,
    Views,
    Columns {
        #[arg(long)]
        table: Option<String>,
    },
    Schema {
        name: String,
    },
}

pub(crate) fn strict_override(cli: &Cli) -> Option<bool> {
    if cli.strict {
        Some(true)
    } else if cli.no_strict {
        Some(false)
    } else {
        None
    }
}

pub(crate) async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    commands::run(cli).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use std::fs;
    use std::path::PathBuf;
    use tembo_core::{TemboConfigOverrides, load_tembo_config};

    use super::{Cli, strict_override};

    #[test]
    fn cli_allows_explicit_false_strict_override() {
        let cli = Cli::parse_from(["tembo", "--no-strict", "index", "/tmp/vault"]);

        assert_eq!(strict_override(&cli), Some(false));
    }

    #[test]
    fn cli_parses_new_command() {
        let cli = Cli::parse_from(["tembo", "new", "./vault"]);

        match cli.command {
            super::Command::New { path } => assert_eq!(path, PathBuf::from("./vault")),
            other => panic!("expected new command, got {other:?}"),
        }
    }

    #[test]
    fn cli_parses_inspect_schema_command() {
        let cli = Cli::parse_from(["tembo", "inspect", "./vault", "schema", "documents"]);

        match cli.command {
            super::Command::Inspect { vault, command } => {
                assert_eq!(vault, PathBuf::from("./vault"));
                match command {
                    super::InspectCommand::Schema { name } => assert_eq!(name, "documents"),
                    other => panic!("expected inspect schema command, got {other:?}"),
                }
            }
            other => panic!("expected inspect command, got {other:?}"),
        }
    }

    #[test]
    fn cli_parses_ingest_append_command() {
        let cli = Cli::parse_from([
            "tembo",
            "ingest",
            "append",
            "./vault",
            "--session-id",
            "demo",
            "--speaker",
            "alice",
            "--role",
            "user",
            "--text",
            "hello",
        ]);

        match cli.command {
            super::Command::Ingest { command } => match command {
                super::IngestCommand::Append {
                    vault,
                    session_id,
                    speaker,
                    role,
                    text,
                    ..
                } => {
                    assert_eq!(vault, PathBuf::from("./vault"));
                    assert_eq!(session_id, "demo");
                    assert_eq!(speaker, "alice");
                    assert_eq!(role, "user");
                    assert_eq!(text, "hello");
                }
            },
            other => panic!("expected ingest command, got {other:?}"),
        }
    }

    #[test]
    fn cli_parses_agent_run_session_to_wiki_command() {
        let cli = Cli::parse_from(["tembo", "agent", "run", "session-to-wiki", "./vault"]);

        match cli.command {
            super::Command::Agent { command } => match command {
                super::AgentCommand::Run { job } => match job {
                    super::AgentRunCommand::SessionToWiki {
                        vault,
                        provider,
                        model,
                        base_url,
                        api_key_env,
                    } => {
                        assert_eq!(vault, PathBuf::from("./vault"));
                        assert!(provider.is_none());
                        assert!(model.is_none());
                        assert!(base_url.is_none());
                        assert!(api_key_env.is_none());
                    }
                },
            },
            other => panic!("expected agent command, got {other:?}"),
        }
    }

    #[test]
    fn cli_render_flags_can_override_file_defaults() {
        let vault = tempfile::tempdir().expect("vault tempdir");
        fs::create_dir(vault.path().join(".tembo")).expect("create config dir");
        fs::write(
            vault.path().join(".tembo/config.toml"),
            "strict = true\n[theme]\nname = \"paper\"\n[render]\ncss = \"styles/site.css\"\n",
        )
        .expect("write config");

        let cli = Cli::parse_from([
            "tembo",
            "--no-strict",
            "render",
            "--output",
            "/tmp/site",
            "--theme",
            "moss",
            "--theme-dir",
            "/tmp/theme",
            "--css",
            "/tmp/override.css",
        ]);

        let mut config = load_tembo_config(vault.path()).expect("load config");
        config.apply_overrides(&TemboConfigOverrides {
            strict: strict_override(&cli),
            theme_name: Some("moss".to_string()),
            render_theme_dir: Some(PathBuf::from("/tmp/theme")),
            render_custom_css: Some(PathBuf::from("/tmp/override.css")),
            agent_provider_kind: None,
            agent_provider_model: None,
            agent_provider_base_url: None,
            agent_provider_api_key_env: None,
        });

        assert!(!config.strict);
        assert_eq!(config.theme.name, "moss");
        assert_eq!(
            config.render.theme_dir.as_deref(),
            Some(std::path::Path::new("/tmp/theme"))
        );
        assert_eq!(
            config.render.custom_css.as_deref(),
            Some(std::path::Path::new("/tmp/override.css"))
        );
    }

    #[test]
    fn cli_serve_accepts_host_port_and_render_overrides() {
        let vault = tempfile::tempdir().expect("vault tempdir");
        fs::create_dir(vault.path().join(".tembo")).expect("create config dir");
        fs::write(
            vault.path().join(".tembo/config.toml"),
            "strict = true\n[theme]\nname = \"paper\"\n[render]\ncss = \"styles/site.css\"\n",
        )
        .expect("write config");

        let cli = Cli::parse_from([
            "tembo",
            "--no-strict",
            "serve",
            "--output",
            "/tmp/site",
            "--theme",
            "moss",
            "--theme-dir",
            "/tmp/theme",
            "--css",
            "/tmp/override.css",
            "--host",
            "0.0.0.0",
            "--port",
            "4312",
        ]);

        let mut config = load_tembo_config(vault.path()).expect("load config");

        match &cli.command {
            super::Command::Serve {
                host,
                port,
                theme,
                theme_dir,
                css,
                ..
            } => {
                assert_eq!(host, "0.0.0.0");
                assert_eq!(*port, 4312);
                config.apply_overrides(&TemboConfigOverrides {
                    strict: strict_override(&cli),
                    theme_name: theme.clone(),
                    render_theme_dir: theme_dir.clone(),
                    render_custom_css: css.clone(),
                    agent_provider_kind: None,
                    agent_provider_model: None,
                    agent_provider_base_url: None,
                    agent_provider_api_key_env: None,
                });
            }
            other => panic!("expected serve command, got {other:?}"),
        }

        assert!(!config.strict);
        assert_eq!(config.theme.name, "moss");
        assert_eq!(
            config.render.theme_dir.as_deref(),
            Some(std::path::Path::new("/tmp/theme"))
        );
        assert_eq!(
            config.render.custom_css.as_deref(),
            Some(std::path::Path::new("/tmp/override.css"))
        );
    }

    #[test]
    fn cli_defaults_command_vault_to_current_directory() {
        let render = Cli::parse_from(["tembo", "render"]);
        let serve = Cli::parse_from(["tembo", "serve"]);
        let query = Cli::parse_from(["tembo", "query", "--sql", "select 1"]);

        match render.command {
            super::Command::Render { vault, output, .. } => {
                assert_eq!(vault, PathBuf::from("."));
                assert!(output.is_none());
            }
            other => panic!("expected render command, got {other:?}"),
        }

        match serve.command {
            super::Command::Serve { vault, output, .. } => {
                assert_eq!(vault, PathBuf::from("."));
                assert!(output.is_none());
            }
            other => panic!("expected serve command, got {other:?}"),
        }

        match query.command {
            super::Command::Query { vault, sql, .. } => {
                assert_eq!(vault, PathBuf::from("."));
                assert_eq!(sql, "select 1");
            }
            other => panic!("expected query command, got {other:?}"),
        }
    }

    #[test]
    fn cli_parses_session_append_command() {
        let cli = Cli::parse_from([
            "tembo",
            "session",
            "append",
            ".",
            "--session-id",
            "chat-1",
            "--speaker",
            "alice",
            "--role",
            "user",
            "--text",
            "hello",
        ]);

        match cli.command {
            super::Command::Session {
                command:
                    super::SessionCommand::Append {
                        vault,
                        session_id,
                        speaker,
                        role,
                        text,
                        ..
                    },
            } => {
                assert_eq!(vault, PathBuf::from("."));
                assert_eq!(session_id, "chat-1");
                assert_eq!(speaker, "alice");
                assert_eq!(role, "user");
                assert_eq!(text, "hello");
            }
            other => panic!("expected session append command, got {other:?}"),
        }
    }
}
