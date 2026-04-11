use crate::cli::{
    AgentCommand, AgentRunCommand, Cli, Command, IngestCommand, InspectCommand, SessionCommand,
    strict_override,
};
use crate::config::{CommandConfigOverrides, load_command_config};
use crate::datasets::parse_dataset_spec;
use crate::server::serve_output_dir;
use crate::vault_template::create_vault;
use std::path::{Path, PathBuf};
use tembo_core::{
    AppendSessionMessageRequest, BuildDiagnostic, IngestAppendRequest, build_index,
    build_query_engine, build_query_engine_with_datasets, render_site_from_index,
};

pub(crate) async fn run(cli: Cli) -> Result<(), tembo_core::TemboError> {
    let strict = strict_override(&cli);

    match cli.command {
        Command::New { path } => {
            create_vault(&path)?;
            println!("created vault template at {}", path.display());
        }
        Command::Index { vault } => {
            let config = load_command_config(
                &vault,
                CommandConfigOverrides {
                    strict,
                    ..Default::default()
                },
            )?;
            let engine = build_query_engine(&vault, &config).await?;
            emit_diagnostics(&engine.index.diagnostics);
            println!(
                "indexed nodes={} edges={} assets={} added={} changed={} unchanged={} deleted={} reused={}",
                engine.index.nodes.len(),
                engine.index.edges.len(),
                engine.index.assets.len(),
                engine.index.scan_stats.added,
                engine.index.scan_stats.changed,
                engine.index.scan_stats.unchanged,
                engine.index.scan_stats.deleted,
                engine.index.scan_stats.reused
            );

            if config.strict && !engine.index.diagnostics.is_empty() {
                std::process::exit(1);
            }
        }
        Command::Render {
            vault,
            output,
            theme,
            theme_dir,
            css,
        } => {
            let output = resolve_output_dir(&vault, output);
            let config = load_command_config(
                &vault,
                CommandConfigOverrides {
                    strict,
                    theme_name: theme,
                    render_theme_dir: theme_dir,
                    render_custom_css: css,
                    ..Default::default()
                },
            )?;
            let index = build_index(&vault, &config)?;
            let site = render_site_from_index(&vault, &output, &index, &config)?;
            emit_diagnostics(&index.diagnostics);
            println!(
                "rendered pages={} assets={} diagnostics={} output={} rendered={} reused_pages={} copied_assets={} reused_assets={} deleted_outputs={}",
                site.pages.len(),
                site.asset_count,
                site.diagnostics_count,
                output.display(),
                site.render_stats.rendered_pages,
                site.render_stats.reused_pages,
                site.render_stats.copied_assets,
                site.render_stats.reused_assets,
                site.render_stats.deleted_outputs
            );

            if config.strict && !index.diagnostics.is_empty() {
                std::process::exit(1);
            }
        }
        Command::Serve {
            vault,
            output,
            theme,
            theme_dir,
            css,
            host,
            port,
        } => {
            let output = resolve_output_dir(&vault, output);
            let config = load_command_config(
                &vault,
                CommandConfigOverrides {
                    strict,
                    theme_name: theme,
                    render_theme_dir: theme_dir,
                    render_custom_css: css,
                    ..Default::default()
                },
            )?;
            let index = build_index(&vault, &config)?;
            let site = render_site_from_index(&vault, &output, &index, &config)?;
            emit_diagnostics(&index.diagnostics);
            println!(
                "rendered pages={} assets={} diagnostics={} output={} rendered={} reused_pages={} copied_assets={} reused_assets={} deleted_outputs={}",
                site.pages.len(),
                site.asset_count,
                site.diagnostics_count,
                output.display(),
                site.render_stats.rendered_pages,
                site.render_stats.reused_pages,
                site.render_stats.copied_assets,
                site.render_stats.reused_assets,
                site.render_stats.deleted_outputs
            );

            if config.strict && !index.diagnostics.is_empty() {
                std::process::exit(1);
            }

            serve_output_dir(&output, &host, port, index)?;
        }
        Command::Session { command } => match command {
            SessionCommand::Append {
                vault,
                session_id,
                speaker,
                role,
                text,
                title,
                timestamp,
                component_type,
                entities,
                event,
            } => {
                let config = load_command_config(&vault, CommandConfigOverrides::default())?;
                let request = AppendSessionMessageRequest {
                    session_id,
                    speaker,
                    role,
                    text,
                    title,
                    timestamp,
                    component_type,
                    entities,
                    event,
                };
                let result = tembo_core::append_session_message(&vault, &config, &request).await?;
                let primary_path = result
                    .written_paths
                    .last()
                    .or_else(|| result.written_paths.first())
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "<none>".to_string());
                println!(
                    "applied operation={} kind=append_session_message proposal={} status={} path={}",
                    result.operation_id,
                    result.proposal_id.as_deref().unwrap_or("<none>"),
                    result.proposal_status.as_deref().unwrap_or("<none>"),
                    primary_path
                );
            }
        },
        Command::Ingest { command } => match command {
            IngestCommand::Append {
                vault,
                session_id,
                speaker,
                role,
                text,
                title,
                timestamp,
                component_type,
                entities,
                event,
            } => {
                let config = load_command_config(&vault, CommandConfigOverrides::default())?;
                let result = tembo_core::ingest_turn(
                    &vault,
                    &config,
                    &IngestAppendRequest {
                        session_id,
                        speaker,
                        role,
                        text,
                        title,
                        timestamp,
                        component_type,
                        entities,
                        event,
                    },
                )
                .await?;
                println!("ingest_id={} turn_id={}", result.ingest_id, result.turn_id);
                println!("documents_context:\n{}", result.retrieval.documents_pretty);
                println!("messages_context:\n{}", result.retrieval.messages_pretty);
                println!("review_context:\n{}", result.retrieval.review_pretty);
                let primary_path = result
                    .update
                    .written_paths
                    .last()
                    .or_else(|| result.update.written_paths.first())
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "<none>".to_string());
                println!(
                    "materialized operation={} proposal={} status={} path={}",
                    result.update.operation_id,
                    result.update.proposal_id.as_deref().unwrap_or("<none>"),
                    result.update.proposal_status.as_deref().unwrap_or("<none>"),
                    primary_path
                );
            }
        },
        Command::Agent { command } => match command {
            AgentCommand::Run { job } => match job {
                AgentRunCommand::SessionToWiki {
                    vault,
                    provider,
                    model,
                    base_url,
                    api_key_env,
                } => {
                    let config = load_command_config(
                        &vault,
                        CommandConfigOverrides {
                            agent_provider_kind: provider,
                            agent_provider_model: model,
                            agent_provider_base_url: base_url,
                            agent_provider_api_key_env: api_key_env,
                            ..Default::default()
                        },
                    )?;
                    let run = tembo_agent::run_session_to_wiki_compaction(&vault, &config).await?;
                    println!(
                        "agent_job=session_to_wiki reviewed_candidates={} created_proposals={} skipped_candidates={}",
                        run.reviewed_candidates, run.created_proposals, run.skipped_candidates
                    );
                    if !run.proposal_ids.is_empty() {
                        println!("proposal_ids={}", run.proposal_ids.join(","));
                    }
                }
            },
        },
        Command::Inspect { vault, command } => {
            let config = load_command_config(
                &vault,
                CommandConfigOverrides {
                    strict,
                    ..Default::default()
                },
            )?;
            let engine = build_query_engine(&vault, &config).await?;
            emit_diagnostics(&engine.index.diagnostics);
            let sql = match command {
                InspectCommand::Tables => {
                    "SELECT table_name, source, description FROM tembo_tables ORDER BY table_name"
                        .to_string()
                }
                InspectCommand::Views => {
                    "SELECT view_name, description FROM tembo_views ORDER BY view_name".to_string()
                }
                InspectCommand::Columns { table } => match table {
                    Some(table) => format!(
                        "SELECT object_name, column_name, data_type, nullable, ordinal_position \
                         FROM tembo_columns WHERE object_name = '{}' ORDER BY ordinal_position",
                        escape_sql_string(&table)
                    ),
                    None => {
                        "SELECT object_name, column_name, data_type, nullable, ordinal_position \
                             FROM tembo_columns ORDER BY object_name, ordinal_position"
                            .to_string()
                    }
                },
                InspectCommand::Schema { name } => format!(
                    "SELECT table_name AS object_name, object_type, source, description, CAST(NULL AS STRING) AS sql \
                     FROM tembo_tables WHERE table_name = '{name}' \
                     UNION ALL \
                     SELECT view_name AS object_name, 'view' AS object_type, 'system' AS source, description, sql \
                     FROM tembo_views WHERE view_name = '{name}'",
                    name = escape_sql_string(&name)
                ),
            };
            let result = engine.query(&sql).await?;
            println!("{}", result.pretty);

            if config.strict && !engine.index.diagnostics.is_empty() {
                std::process::exit(1);
            }
        }
        Command::Query {
            vault,
            sql,
            datasets,
        } => {
            let config = load_command_config(
                &vault,
                CommandConfigOverrides {
                    strict,
                    ..Default::default()
                },
            )?;
            let datasets = datasets
                .iter()
                .map(|spec| parse_dataset_spec(spec))
                .collect::<Result<Vec<_>, _>>()?;
            let engine = build_query_engine_with_datasets(&vault, &config, &datasets).await?;
            emit_diagnostics(&engine.index.diagnostics);
            let result = engine.query(&sql).await?;
            println!("{}", result.pretty);

            if config.strict && !engine.index.diagnostics.is_empty() {
                std::process::exit(1);
            }
        }
    }

    Ok(())
}

fn emit_diagnostics(diagnostics: &[BuildDiagnostic]) {
    for diagnostic in diagnostics {
        eprintln!("{}", diagnostic.to_json_line());
    }
}

fn resolve_output_dir(vault: &Path, output: Option<PathBuf>) -> PathBuf {
    output.unwrap_or_else(|| vault.join(".tembo/site"))
}

fn escape_sql_string(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::resolve_output_dir;
    use std::path::{Path, PathBuf};
    use tembo_core::{AppendSessionMessageRequest, DocTypeConfig, TemboConfig};
    use tempfile::tempdir;

    #[test]
    fn defaults_output_dir_under_vault_tembo_directory() {
        assert_eq!(
            resolve_output_dir(Path::new("./vault"), None),
            PathBuf::from("./vault/.tembo/site")
        );
    }

    #[test]
    fn keeps_explicit_output_dir_when_provided() {
        assert_eq!(
            resolve_output_dir(Path::new("./vault"), Some(PathBuf::from("./site"))),
            PathBuf::from("./site")
        );
    }

    #[tokio::test]
    async fn appends_session_message_markdown() {
        let temp = tempdir().expect("tempdir");
        let config = TemboConfig::default();
        let request = AppendSessionMessageRequest {
            session_id: "demo".to_string(),
            speaker: "alice".to_string(),
            role: "user".to_string(),
            text: "hello world".to_string(),
            title: Some("Demo Session".to_string()),
            timestamp: Some("2026-04-11T10:00:00Z".to_string()),
            component_type: Some("fact".to_string()),
            entities: vec!["Alice".to_string()],
            event: Some("board dinner".to_string()),
        };
        let result = tembo_core::append_session_message(temp.path(), &config, &request)
            .await
            .expect("append");
        let path = result.written_paths.last().expect("message path");

        assert!(path.exists());
        assert!(temp.path().join("sessions/demo/index.md").exists());
        let contents = std::fs::read_to_string(path).expect("read message");
        assert!(contents.contains("session_id: demo"));
        assert!(contents.contains("speaker: alice"));
        assert!(contents.contains("board dinner"));
    }

    #[tokio::test]
    async fn append_session_message_writes_config_backed_knowledge_fields() {
        let vault = tempdir().expect("vault");
        let request = AppendSessionMessageRequest {
            session_id: "demo".to_string(),
            speaker: "Alice".to_string(),
            role: "user".to_string(),
            text: "Alice mentioned LSM-Tree.".to_string(),
            title: Some("Board Discussion".to_string()),
            timestamp: Some("2026-04-11T10:00:00Z".to_string()),
            component_type: Some("fact".to_string()),
            entities: vec!["LSM-Tree".to_string()],
            event: Some("board dinner".to_string()),
        };
        let mut config = TemboConfig::default();
        config.knowledge.default_knowledge_type = "knowledge".to_string();
        config.knowledge.doc_types.insert(
            "session_message".to_string(),
            DocTypeConfig {
                knowledge_type: Some("memory-log".to_string()),
                label: Some("Session Message".to_string()),
            },
        );

        let result = tembo_core::append_session_message(vault.path(), &config, &request)
            .await
            .expect("append session message");
        let path = result.written_paths.last().expect("message path");
        let contents = std::fs::read_to_string(path).expect("read session message");

        assert!(contents.contains("doc_type: session_message"));
        assert!(contents.contains("knowledge_type: memory-log"));
        assert!(contents.contains("events:\n  - board dinner"));
    }
}
