//! Which app a shared window belongs to, so a window share carries only
//! that app's sound (and not, say, another chat app's notification sounds).
//!
//! Wayland itself never says which process drew a window, so this asks the
//! desktop: Mango and Sway both tell, by their own command-line tools. On
//! other desktops nothing is known, and the share hears every app except
//! Tether, as a screen share does.

use std::time::Duration;

/// Whose sound a window share carries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    /// The process that owns the window; its child processes count too
    /// (browsers play sound from a child).
    pub pid: Option<u32>,
    /// The window's app id, which some apps also give their sound
    /// (application.icon-name, or the Flatpak id).
    pub app_id: Option<String>,
}

const ASK_WITHIN: Duration = Duration::from_secs(2);

/// The app owning the window with this foreign-toplevel `id` and `title`.
pub async fn of_window(id: &str, title: &str) -> Option<App> {
    let app = if std::env::var_os("MANGO_INSTANCE_SIGNATURE").is_some() {
        from_mango(&ask("mmsg", &["get", "all-clients"]).await?, id)
    } else if std::env::var_os("SWAYSOCK").is_some() {
        from_sway(&ask("swaymsg", &["-t", "get_tree", "-r"]).await?, title)
    } else {
        None
    }?;
    // An X11 app's window says only "Xwayland": its app id still helps.
    let pid = app.pid.filter(|pid| !is_xwayland(*pid));
    let app = App { pid, ..app };
    (app.pid.is_some() || app.app_id.is_some()).then_some(app)
}

async fn ask(program: &str, args: &[&str]) -> Option<serde_json::Value> {
    let run = tokio::process::Command::new(program).args(args).kill_on_drop(true).output();
    let output = match tokio::time::timeout(ASK_WITHIN, run).await {
        Ok(Ok(output)) if output.status.success() => output,
        Ok(Ok(output)) => {
            tracing::info!(program, status = ?output.status, "couldn't ask the desktop whose window it is");
            return None;
        }
        Ok(Err(error)) => {
            tracing::info!(program, "couldn't ask the desktop whose window it is: {error}");
            return None;
        }
        Err(_) => {
            tracing::info!(program, "the desktop didn't say whose window it is");
            return None;
        }
    };
    serde_json::from_slice(&output.stdout).ok()
}

/// `mmsg get all-clients`: every window, with its foreign-toplevel id.
fn from_mango(clients: &serde_json::Value, id: &str) -> Option<App> {
    let window = clients["clients"].as_array()?.iter().find(|client| client["foreign_toplevel_id"] == id)?;
    Some(App {
        pid: window["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()).filter(|pid| *pid > 0),
        app_id: window["appid"].as_str().filter(|id| !id.is_empty()).map(str::to_owned),
    })
}

/// `swaymsg -t get_tree`: Sway has no foreign-toplevel ids, so the window
/// is found by its title (the one the picker showed).
fn from_sway(tree: &serde_json::Value, title: &str) -> Option<App> {
    let mut found = Vec::new();
    let mut waiting = vec![tree];
    while let Some(node) = waiting.pop() {
        if node["pid"].is_u64() && node["name"] == title {
            found.push(node);
        }
        for key in ["nodes", "floating_nodes"] {
            waiting.extend(node[key].as_array().into_iter().flatten());
        }
    }
    // Two windows with the same title: can't tell which.
    let [window] = found[..] else { return None };
    let app_id = window["app_id"].as_str().or_else(|| window["window_properties"]["class"].as_str());
    Some(App {
        pid: window["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()).filter(|pid| *pid > 0),
        app_id: app_id.filter(|id| !id.is_empty()).map(str::to_owned),
    })
}

fn is_xwayland(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|name| name.trim() == "Xwayland")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn mango_window_by_its_id() {
        let clients = json!({ "clients": [
            { "pid": 70087, "foreign_toplevel_id": "ac55", "appid": "xyz._3500000.Tether" },
            { "pid": 83073, "foreign_toplevel_id": "506e", "appid": "brave-browser" },
        ]});
        assert_eq!(from_mango(&clients, "506e"), Some(App { pid: Some(83073), app_id: Some("brave-browser".into()) }));
        assert_eq!(from_mango(&clients, "gone"), None);
    }

    #[test]
    fn sway_window_by_its_title() {
        let tree = json!({ "nodes": [{ "nodes": [
            { "pid": 10, "name": "Notes", "app_id": "foot" },
            { "pid": 20, "name": "The Matrix - Brave", "app_id": null,
              "window_properties": { "class": "Brave-browser" } },
        ]}], "floating_nodes": [] });
        assert_eq!(
            from_sway(&tree, "The Matrix - Brave"),
            Some(App { pid: Some(20), app_id: Some("Brave-browser".into()) })
        );
        // The same title twice is no answer.
        let twice = json!({ "nodes": [{ "pid": 1, "name": "x" }, { "pid": 2, "name": "x" }] });
        assert_eq!(from_sway(&twice, "x"), None);
    }
}
