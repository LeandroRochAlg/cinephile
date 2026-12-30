#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod catalog;
mod companions;
#[cfg(windows)]
mod desktop;
mod downloads;
mod language;
mod library;
mod metadata;
mod player;
mod probe;
mod server;
mod settings;
mod storage;
mod subtitles;
mod updater;
#[cfg(windows)]
mod windows_tools;

use anyhow::Context;
use std::{env, fs, net::Ipv4Addr, path::PathBuf};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
  let args = env::args_os().skip(1).collect::<Vec<_>>();
  #[cfg(windows)]
  if args
    .first()
    .is_some_and(|arg| arg == "--confirm-token-reveal")
  {
    return windows_tools::confirm_elevated_process();
  }
  if args.first().is_some_and(|arg| arg == "--version") {
    println!("{}", updater::VERSION);
    return Ok(());
  }
  if args.first().is_some_and(|arg| arg == "--apply-update") {
    let target = args.get(1).context("Missing update target")?.into();
    let parent = args
      .get(2)
      .and_then(|arg| arg.to_str())
      .context("Missing updater parent process")?
      .parse()?;
    return updater::apply(target, parent, args[3..].to_vec());
  }
  let directory = env::var_os("CINEPHILE_HOME")
    .map(PathBuf::from)
    .unwrap_or_else(|| {
      env::var_os(if cfg!(windows) {
        "LOCALAPPDATA"
      } else {
        "XDG_DATA_HOME"
      })
      .map(PathBuf::from)
      .unwrap_or_else(|| {
        env::var_os("HOME")
          .map(PathBuf::from)
          .unwrap_or_default()
          .join(".local/share")
      })
      .join("Cinephile")
    });
  let port = env::var("CINEPHILE_PORT")
    .ok()
    .map(|raw| raw.parse::<u16>())
    .transpose()?
    .unwrap_or(8725);
  let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
    .await
    .with_context(|| format!("Could not listen on 127.0.0.1:{port}. Is Cinephile already open?"))?;
  let host = listener.local_addr()?.to_string();
  fs::create_dir_all(&directory)?;
  let instance = fs::OpenOptions::new()
    .read(true)
    .write(true)
    .create(true)
    .truncate(false)
    .open(directory.join("instance.lock"))?;
  instance
    .try_lock()
    .context("This Cinephile data folder is in use")?;
  let app = server::App::load(directory.clone(), &host)?;
  if let Some(dir) = args.windows(2).find(|pair| pair[0] == "--cleanup-update") {
    tokio::spawn(updater::clean_stage(PathBuf::from(&dir[1])));
  }
  app
    .startup(args.iter().any(|arg| arg == "--skip-update-check"))
    .await;
  let url = format!("http://{host}");
  println!("Cinephile {} is running at {url}", updater::VERSION);
  if !args.iter().any(|arg| arg == "--no-browser") {
    #[cfg(windows)]
    if !args.iter().any(|arg| arg == "--browser") {
      match desktop::Desktop::new(&url, &directory) {
        Ok(desktop) => return desktop.run(app, listener).await,
        Err(error) => eprintln!("Could not open the Windows window ({error:#})"),
      }
    }
    if let Err(error) = open::that_detached(&url) {
      eprintln!("Open {url} in your browser ({error})");
    }
  }
  let stop = app.shutdown_signal();
  axum::serve(listener, app.router())
    .with_graceful_shutdown(stop)
    .await?;
  Ok(())
}
