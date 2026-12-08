use logger::{
    application::{DesktopSession, SessionOptions},
    core::SessionId,
};
use slint::ComponentHandle;
use std::{error::Error, path::PathBuf};

mod band;
mod ui_adapter;
slint::include_modules!();

fn default_database(demo: bool, cqp: bool) -> Result<PathBuf, Box<dyn Error>> {
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
    }
    .ok_or("Can't find the app data folder. Use --database PATH.")?;
    Ok(base.join("logger").join(if cqp {
        "demo-cqp-v3.sqlite"
    } else if demo {
        "demo-v3.sqlite"
    } else {
        "logger-v3.sqlite"
    }))
}
fn main() -> Result<(), Box<dyn Error>> {
    let started = std::time::Instant::now();
    let trace_startup = std::env::var_os("LOGGER_TRACE_STARTUP").is_some();
    let startup_stage = |stage: &str| {
        if trace_startup {
            eprintln!("Startup {stage}: {:.3}s", started.elapsed().as_secs_f64());
        }
    };
    let mut args = std::env::args_os().skip(1);
    let mut database = None;
    let mut restore = None;
    let mut park_import = None;
    let mut options = SessionOptions::default();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--database") => {
                database = Some(PathBuf::from(
                    args.next().ok_or("--database requires a path.")?,
                ))
            }
            Some("--import-pota-parks") => {
                park_import = Some(PathBuf::from(
                    args.next()
                        .ok_or("--import-pota-parks requires a CSV path.")?,
                ));
            }
            Some("--restore-from") => {
                restore = Some(PathBuf::from(
                    args.next()
                        .ok_or("--restore-from requires a backup path.")?,
                ))
            }
            Some("--session") => {
                options.session_id = Some(SessionId::from_uuid(
                    args.next()
                        .ok_or("--session requires an ID.")?
                        .to_str()
                        .ok_or("Invalid log ID for --session.")?
                        .parse()?,
                ))
            }
            Some("--demo") => options.demo = true,
            Some("--demo-cqp") => {
                options.demo = true;
                options.demo_contest = Some(logger::contest::Contest::Cqp);
            }
            Some("--help" | "-h") => {
                println!("Usage: beavers [--database PATH] [--session UUID] [--demo | --demo-cqp] [--restore-from BACKUP] [--import-pota-parks CSV]\nReopens your last log. Demo logs are saved separately.\nCreate a general, Field Day, CQP or POTA log. Import the extended POTA CSV for offline park selection.");
                return Ok(());
            }
            _ => return Err(format!("Unknown argument: {}", arg.to_string_lossy()).into()),
        }
    }
    if restore.is_some() && database.is_none() {
        return Err("Use --database with a new destination path when restoring a backup.".into());
    }
    let database = match database {
        Some(path) => path,
        None => default_database(
            options.demo,
            options.demo_contest == Some(logger::contest::Contest::Cqp),
        )?,
    };
    if let Some(path) = park_import {
        if restore.is_some() {
            return Err("Import parks and restore a log in separate commands.".into());
        }
        let version = logger::parks::CatalogStore::beside(&database).import_file(&path)?;
        println!(
            "Imported {} parks from {} at {}",
            version.records, version.source, version.imported_at
        );
        return Ok(());
    }
    if let Some(backup) = restore {
        logger::core::LoggingCore::restore_backup(backup, &database)
            .map_err(|error| format!("Couldn't restore the backup.\nDetails: {error}"))?;
    }
    eprintln!("Opening log: {}", database.display());
    let session = DesktopSession::open(&database, options)
        .map_err(|error| format!("This log couldn't be opened.\nDetails: {error}"))?;
    startup_stage("database ready");
    let setup = session.config.is_none()
        && session.contacts.is_empty()
        && session.definition.station.is_empty()
        && session.entry().callsign.is_empty();
    // The application ID requires an initialized platform, before creating windows.
    slint::BackendSelector::new().select()?;
    #[cfg(target_os = "linux")]
    slint::set_xdg_app_id("org.beavers.Beavers")?;
    startup_stage("platform ready");
    let (ui, _operator, _runtime) = ui_adapter::create_app(session)?;
    ui.set_setup_visible(setup);
    startup_stage("UI created");
    if trace_startup {
        let mut first_frame = true;
        let _ = ui.window().set_rendering_notifier(move |state, _| {
            if first_frame && matches!(state, slint::RenderingState::AfterRendering) {
                first_frame = false;
                eprintln!(
                    "Startup first frame: {:.3}s",
                    started.elapsed().as_secs_f64()
                );
            }
        });
    }
    ui.run()?;
    Ok(())
}

#[cfg(test)]
use slint::{Model, VecModel};
#[cfg(test)]
use std::rc::Rc;
#[cfg(test)]
use ui_adapter::phonetics;
#[cfg(test)]
fn create_app() -> Result<(AppWindow, OperatorWindow, ui_adapter::AppRuntime), Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("logger-ui-{}", uuid::Uuid::new_v4()));
    let session = DesktopSession::open(
        &dir.join("log.sqlite"),
        SessionOptions {
            demo: true,
            ..Default::default()
        },
    )?;
    let (ui, op, mut runtime) = ui_adapter::create_test_app(session)?;
    runtime.cleanup = Some(dir);
    Ok((ui, op, runtime))
}
#[cfg(test)]
mod tests;
