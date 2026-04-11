mod cli;
mod commands;
mod config;
mod datasets;
mod server;
mod vault_template;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    cli::run().await
}
