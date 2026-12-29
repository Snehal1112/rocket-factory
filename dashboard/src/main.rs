mod changes;
mod costs;
mod embedded_ui;
mod events;
mod gates;
mod home_mode;
mod job_cost;
mod model;
mod park;
mod paths;
mod plan;
mod server;
mod specs;
mod state;

use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let config = match server::parse_args(&args) {
        Ok(config) => config,
        Err(message) => {
            eprintln!("factory-server: {message}");
            eprintln!("usage: factory-server [--root PATH | --home DIR [--api HOST:PORT]] [--port N] [--ui classic|v1] [--draft-stale-hours N]");
            std::process::exit(2);
        }
    };
    if let Err(message) = server::check_ui(config.ui, embedded_ui::is_embedded()) {
        eprintln!("factory-server: {message}");
        std::process::exit(2);
    }
    let http = match tiny_http::Server::http(("127.0.0.1", config.port)) {
        Ok(http) => http,
        Err(error) => {
            eprintln!(
                "factory-server: cannot listen on port {}: {error}",
                config.port
            );
            std::process::exit(1);
        }
    };
    let app = Arc::new(
        match &config.home {
            Some(home) => server::App::for_home(home.clone(), config.api.clone()),
            None => server::App::for_root(&config.root),
        }
        .with_ui(config.ui)
        .with_draft_stale(config.draft_stale_secs),
    );
    match &app.mode {
        server::Mode::Root(project) => {
            if let Some(warning) = server::missing_factory_dir_warning(&config.root) {
                eprintln!("{warning}");
            }
            if let Err(error) = server::spawn_tailer(Arc::downgrade(project)) {
                eprintln!("factory-server: cannot start the event tailer: {error}");
                std::process::exit(1);
            }
            println!(
                "factory-server: http://127.0.0.1:{}/ (root {})",
                config.port,
                config.root.display()
            );
        }
        server::Mode::Home(home) => println!(
            "factory-server: http://127.0.0.1:{}/ (home {}, api {})",
            config.port,
            home.dir.display(),
            home.api
        ),
    }
    server::serve(http, app, config.port);
}
