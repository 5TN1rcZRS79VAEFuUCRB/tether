//! Asking which files to open, or where to save them. The system's dialogs do
//! that, which on Linux another program shows. Where that one is broken,
//! nothing at all came up after a click, so GTK's own dialogs step in.

// The newer ways to ask for files all go to the system's dialogs.
#![allow(deprecated)]

use std::{cell::Cell, future::Future, path::PathBuf, pin::Pin, rc::Rc, time::Duration};

use gtk::{FileChooserAction, gio, glib, prelude::*};

/// How long the system's dialog may take to come up. Once it didn't, what
/// shows it should at least be running, so there's no need to wait that long.
const PATIENCE: Duration = Duration::from_secs(5);
const LESS_PATIENCE: Duration = Duration::from_millis(1500);

thread_local!(static DIDNT_COME: Cell<bool> = const { Cell::new(false) });

type Question<T> = Pin<Box<dyn Future<Output = Result<T, glib::Error>>>>;

/// The system's dialog didn't come up.
struct NoDialog;

/// Files to open, any number of them.
pub async fn files(parent: &impl IsA<gtk::Window>, title: &str) -> Vec<gio::File> {
    let dialog = gtk::FileDialog::builder().title(title).build();
    let chosen = match ask(parent, dialog.open_multiple_future(Some(parent))).await {
        Ok(chosen) => chosen,
        Err(NoDialog) => {
            let own = own(parent, title, FileChooserAction::Open, "Open");
            own.set_select_multiple(true);
            answer(own).await
        }
    };
    chosen.map(|files| files.iter().filter_map(Result::ok).collect()).unwrap_or_default()
}

/// One file of the kind `filter` lets through.
pub async fn file(parent: &impl IsA<gtk::Window>, title: &str, filter: &gtk::FileFilter) -> Option<gio::File> {
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(filter);
    let dialog = gtk::FileDialog::builder().title(title).filters(&filters).default_filter(filter).build();
    match ask(parent, dialog.open_future(Some(parent))).await {
        Ok(chosen) => chosen,
        Err(NoDialog) => {
            let own = own(parent, title, FileChooserAction::Open, "Open");
            own.add_filter(filter);
            first(answer(own).await)
        }
    }
}

/// Where to save something, first suggested as `name`.
pub async fn place(parent: &impl IsA<gtk::Window>, title: &str, name: &str) -> Option<gio::File> {
    let dialog = gtk::FileDialog::builder().title(title).initial_name(name).build();
    match ask(parent, dialog.save_future(Some(parent))).await {
        Ok(chosen) => chosen,
        Err(NoDialog) => {
            let own = own(parent, title, FileChooserAction::Save, "Save");
            own.set_current_name(name);
            first(answer(own).await)
        }
    }
}

/// A folder to save things in.
pub async fn folder(parent: &impl IsA<gtk::Window>, title: &str, accept: &str) -> Option<gio::File> {
    let dialog = gtk::FileDialog::builder().title(title).accept_label(accept).build();
    match ask(parent, dialog.select_folder_future(Some(parent))).await {
        Ok(chosen) => chosen,
        Err(NoDialog) => first(answer(own(parent, title, FileChooserAction::SelectFolder, accept)).await),
    }
}

/// Where a file is on this computer, or what to say if it's elsewhere.
pub fn path(file: &gio::File) -> Result<PathBuf, String> {
    file.path().ok_or_else(|| {
        let name = file.basename().unwrap_or_default();
        format!("{} isn't on this computer", name.display())
    })
}

/// What's chosen in the system's dialog, `None` if it's closed again.
async fn ask<T>(parent: &impl IsA<gtk::Window>, mut question: Question<T>) -> Result<Option<T>, NoDialog> {
    // Windows shows its dialogs itself, so they always come.
    if cfg!(windows) {
        return Ok(question.await.ok());
    }

    // The person leaves this window as soon as the dialog is there. GTK doesn't
    // tell when it can't be shown: that looks as if it was closed, or there's
    // never an answer.
    let window: &gtk::Window = parent.upcast_ref();
    let left = Rc::new(Cell::new(!window.is_active()));
    let watch = window.connect_is_active_notify({
        let left = left.clone();
        move |_| left.set(true)
    });
    let patience = if DIDNT_COME.get() { LESS_PATIENCE } else { PATIENCE };
    let answer = match glib::future_with_timeout(patience, &mut question).await {
        Ok(answer) => Some(answer),
        Err(_) if left.get() => Some(question.await),
        Err(_) => None,
    };
    window.disconnect(watch);

    match answer {
        Some(Ok(chosen)) => Ok(Some(chosen)),
        Some(Err(_)) if left.get() => Ok(None),
        failed => {
            let why = failed.and_then(Result::err).map_or("no answer".into(), |error| error.to_string());
            tracing::warn!("the system's file dialog doesn't come up ({why}), so here's GTK's");
            DIDNT_COME.set(true);
            Err(NoDialog)
        }
    }
}

fn own(parent: &impl IsA<gtk::Window>, title: &str, action: FileChooserAction, accept: &str) -> gtk::FileChooserDialog {
    let buttons = [("Cancel", gtk::ResponseType::Cancel), (accept, gtk::ResponseType::Accept)];
    let dialog = gtk::FileChooserDialog::new(Some(title), Some(parent), action, &buttons);
    dialog.set_default_response(gtk::ResponseType::Accept);
    dialog
}

async fn answer(dialog: gtk::FileChooserDialog) -> Option<gio::ListModel> {
    let accepted = dialog.run_future().await == gtk::ResponseType::Accept;
    let files = accepted.then(|| dialog.files());
    dialog.close();
    files
}

fn first(files: Option<gio::ListModel>) -> Option<gio::File> {
    files?.item(0).and_downcast()
}
