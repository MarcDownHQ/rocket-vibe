//! The small WebKitGTK process (`rocket-vibe-web`, crate `rv-web`) that shows
//! web pages for an interface without a web view, on Linux: the players of
//! other sites. This is what the two sides say to each other, and the app's side.
//!
//! One JSON object per line, UTF-8. The app writes `Order`s on the helper's
//! standard input, the first one right after starting it; the helper writes
//! `Event`s on its standard output. Nothing goes on the command line, which
//! other processes can read. The helper ends when its window is closed, on
//! `Order::Close`, or when its input ends: it never outlives the app.
//!
//! Another kind of page (a sign-in) is one more `Order` that opens it, one
//! module in `rv-web` that builds it, and the `Event`s it answers with. An
//! order or an event the other side does not know is skipped, so new ones do
//! not break an older helper.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Order {
    /// Plays a video of `provider` (`YouTube`, `Dailymotion`, `Vimeo`), in
    /// place of the one playing if any.
    Play { provider: String, id: String, title: String },
    /// Closes the window.
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "kebab-case")]
pub enum Event {
    /// The window's page finished loading.
    Loaded { url: String },
    /// A link followed out of the page: the app opens it in the browser.
    Browse { url: String },
    /// Nothing could be shown.
    Failed { reason: String },
    /// The window closed; always the last event.
    Closed,
}

/// A running helper. Dropping it closes its window.
#[derive(Clone)]
pub struct Helper(UnboundedSender<Order>);

impl Helper {
    /// Whether the helper was still there to hear it.
    pub fn send(&self, order: Order) -> bool {
        self.0.send(order).is_ok()
    }
}

/// Reads one line, None for one this side does not know.
pub fn read<T: for<'a> Deserialize<'a>>(line: &str) -> Option<T> {
    serde_json::from_str(line.trim()).ok()
}

pub fn write<T: Serialize>(message: &T) -> String {
    let mut line = serde_json::to_string(message).unwrap_or_default();
    line.push('\n');
    line
}

/// The helper's program: `RV_WEB_HELPER`, else beside the app, else in the path.
fn program() -> Option<PathBuf> {
    const NAME: &str = "rocket-vibe-web";
    if let Some(chosen) = std::env::var_os("RV_WEB_HELPER") {
        return Some(chosen.into());
    }
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(NAME)));
    beside.filter(|path| path.is_file()).or_else(|| glib::find_program_in_path(NAME))
}

/// Starts the helper with its first order. None when it is not installed or
/// does not start: the page then opens in the browser instead.
pub fn start(order: Order) -> Option<(Helper, UnboundedReceiver<Event>)> {
    start_at(&program()?, order)
}

fn start_at(program: &Path, order: Order) -> Option<(Helper, UnboundedReceiver<Event>)> {
    let _runtime = crate::runtime().enter();
    let mut command = tokio::process::Command::new(program);
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit()).kill_on_drop(true);
    // WebKitGTK's DMA-BUF renderer paints nothing on NVIDIA's driver. A value the user set wins.
    if Path::new("/proc/driver/nvidia/version").exists() {
        for (name, value) in [("WEBKIT_DISABLE_DMABUF_RENDERER", "1"), ("GSK_RENDERER", "cairo")] {
            if std::env::var_os(name).is_none() {
                command.env(name, value);
            }
        }
    }
    let mut child = command.spawn().map_err(|error| eprintln!("The web helper did not start: {error}")).ok()?;
    let (mut input, output) = (child.stdin.take()?, child.stdout.take()?);
    let (orders, mut asked) = unbounded_channel::<Order>();
    let (told, events) = unbounded_channel::<Event>();
    let _ = orders.send(order);
    crate::runtime().spawn(async move {
        let mut lines = BufReader::new(output).lines();
        loop {
            tokio::select! {
                order = asked.recv() => {
                    let Some(order) = order else { break };
                    if input.write_all(write(&order).as_bytes()).await.is_err() {
                        break;
                    }
                }
                line = lines.next_line() => {
                    let Ok(Some(line)) = line else { break };
                    match read(&line) {
                        Some(Event::Closed) => break,
                        Some(event) => { let _ = told.send(event); }
                        None => {}
                    }
                }
            }
        }
        asked.close();
        drop(input);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await;
        let _ = child.kill().await;
        let _ = told.send(Event::Closed);
    });
    Some((Helper(orders), events))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_one_line_and_an_unknown_one_is_skipped() {
        let order = Order::Play { provider: "YouTube".into(), id: "x".into(), title: "a\nb \"c\"".into() };
        let line = write(&order);
        assert_eq!(line.matches('\n').count(), 1);
        assert_eq!(read(&line), Some(order));
        assert_eq!(write(&Event::Closed), "{\"event\":\"closed\"}\n");
        assert_eq!(read::<Order>("{\"do\":\"something-new\"}"), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_helper_hears_its_orders_and_its_end_is_told() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rv-web-helper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("helper");
        std::fs::write(
            &script,
            "#!/bin/sh\nread a\nread b\necho noise\necho '{\"event\":\"browse\",\"url\":\"https://x.y/\"}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700)).unwrap();
        let (helper, mut events) = start_at(&script, Order::Close).unwrap();
        assert!(helper.send(Order::Close));
        let (first, last) = crate::runtime().block_on(async { (events.recv().await, events.recv().await) });
        assert_eq!(first, Some(Event::Browse { url: "https://x.y/".into() }));
        assert_eq!(last, Some(Event::Closed));
        assert!(!helper.send(Order::Close));
        assert!(start_at(&dir.join("absent"), Order::Close).is_none());
        let _ = std::fs::remove_dir_all(dir);
    }
}
