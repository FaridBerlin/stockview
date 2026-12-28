//! Lets a program on this computer send commands to the running app, such as "open_stock".
//!
//! This is for development only, and released apps do not listen. It uses a Unix socket instead
//! of a network port, so neither other computers nor websites can reach it, and only the user who
//! runs the app may open it. The window runs the commands, see src/assistant.ts.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::Sender},
};

use serde::Serialize;
use serde_json::Value;
use tauri::{State, ipc::Channel};

#[derive(Clone, Serialize)]
pub struct Request {
    id: u64,
    /// Whatever the other program sent. The window checks it.
    request: Value,
}

#[derive(Default)]
struct Inner {
    window: Option<Channel<Request>>,
    waiting: HashMap<u64, Sender<Value>>,
}

#[derive(Clone, Default)]
pub struct Bridge(Arc<Mutex<Inner>>);

impl Bridge {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The window calls this once it is ready to run commands.
#[tauri::command]
pub fn serve_commands(bridge: State<'_, Bridge>, requests: Channel<Request>) {
    bridge.lock().window = Some(requests);
}

#[tauri::command]
pub fn answer_command(bridge: State<'_, Bridge>, id: u64, answer: Value) {
    let waiting = bridge.lock().waiting.remove(&id);
    if let Some(waiting) = waiting {
        // Fails only if the other program stopped waiting.
        let _ = waiting.send(answer);
    }
}

#[cfg(all(debug_assertions, unix))]
pub mod listener {
    use std::{
        env, fs,
        io::{self, BufRead, BufReader, Read, Write},
        os::unix::{
            fs::PermissionsExt,
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        sync::{
            atomic::{AtomicU64, Ordering},
            mpsc,
        },
        thread,
        time::Duration,
    };

    use serde_json::json;

    use super::*;

    const LONGEST_REQUEST: u64 = 64 * 1024;
    /// Longer than any request to the price source may take.
    const TIMEOUT: Duration = Duration::from_secs(60);

    impl Bridge {
        /// Passes a request to the window and waits for its answer.
        fn ask(&self, request: Value) -> Value {
            let (send, answer) = mpsc::channel();
            static LAST_ID: AtomicU64 = AtomicU64::new(0);
            let id = LAST_ID.fetch_add(1, Ordering::Relaxed);
            {
                let mut inner = self.lock();
                let sent = inner.window.as_ref().is_some_and(|w| w.send(Request { id, request }).is_ok());
                if !sent {
                    return json!({ "error": "The app is still starting. Try again in a moment." });
                }
                inner.waiting.insert(id, send);
            }
            answer.recv_timeout(TIMEOUT).unwrap_or_else(|_| {
                self.lock().waiting.remove(&id);
                json!({ "error": "The app did not answer in time." })
            })
        }

        /// One request per line, as JSON, each answered with one line.
        fn talk(&self, stream: UnixStream) -> io::Result<()> {
            let mut reader = BufReader::new(stream.try_clone()?);
            let mut stream = stream;
            loop {
                let mut line = String::new();
                if (&mut reader).take(LONGEST_REQUEST).read_line(&mut line)? == 0 {
                    return Ok(());
                }
                let answer = match serde_json::from_str(&line) {
                    Ok(request) => self.ask(request),
                    Err(error) => json!({ "error": format!("This is not valid JSON: {error}") }),
                };
                writeln!(stream, "{answer}")?;
            }
        }

        pub fn listen_at(&self, path: &Path) -> io::Result<()> {
            // A file without a listener is left over from an app that was stopped.
            if UnixStream::connect(path).is_ok() {
                return Err(io::Error::new(io::ErrorKind::AddrInUse, "another Stock View is listening"));
            }
            let _ = fs::remove_file(path);
            let listener = UnixListener::bind(path)?;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
            let bridge = self.clone();
            thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let bridge = bridge.clone();
                    thread::spawn(move || bridge.talk(stream));
                }
            });
            Ok(())
        }

        pub fn listen(&self) {
            // This folder belongs to the user and is closed to everybody else.
            let Some(folder) = env::var_os("XDG_RUNTIME_DIR") else { return };
            let path = PathBuf::from(folder).join("stock-view-dev.sock");
            match self.listen_at(&path) {
                Ok(()) => println!("Commands from this computer are accepted at {}", path.display()),
                Err(error) => eprintln!("Commands from this computer are not accepted: {error}"),
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn ask(path: &Path, line: &str) -> Value {
            let mut stream = UnixStream::connect(path).unwrap();
            writeln!(stream, "{line}").unwrap();
            let mut answer = String::new();
            BufReader::new(stream).read_line(&mut answer).unwrap();
            serde_json::from_str(&answer).unwrap()
        }

        #[test]
        fn passes_requests_to_the_window_and_answers_back() {
            let path = env::temp_dir().join(format!("stock-view-test-{}.sock", std::process::id()));
            let bridge = Bridge::default();
            bridge.listen_at(&path).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert!(bridge.listen_at(&path).is_err(), "a second app must not take over");

            assert!(ask(&path, "nonsense")["error"].as_str().unwrap().contains("not valid JSON"));
            assert!(ask(&path, "{}")["error"].as_str().unwrap().contains("still starting"));

            let answering = bridge.clone();
            bridge.lock().window = Some(Channel::new(move |_| {
                let bridge = answering.clone();
                // The window answers later, from outside this call.
                thread::spawn(move || {
                    let (_, waiting) = bridge.lock().waiting.drain().next().unwrap();
                    waiting.send(json!({ "result": 7 })).unwrap();
                });
                Ok(())
            }));
            assert_eq!(ask(&path, r#"{"command":"get_state"}"#), json!({ "result": 7 }));
            fs::remove_file(path).unwrap();
        }
    }
}
