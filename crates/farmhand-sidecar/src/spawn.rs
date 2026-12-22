// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Starting programs (#66). In Croft the sidecar does not start `claude` itself: it asks the host
//! (`process.spawn`), which finds the program by its bare name, gives it a cleaned environment,
//! starts it in a folder the user allowed (`cwdPath`) and sends its output back as
//! `process.output` and `process.exit`. [`Spawner::Host`] does that; [`Spawner::Direct`] starts the
//! program with `std::process`, for tests and for the fake `claude`.
//!
//! The chat runner is plain threads, so a started program looks the same either way: a reader for
//! its output, a writer for its input (dropping the writer closes the input), and a [`Control`]
//! to kill it and to ask whether it ended.

use std::collections::HashMap;
use std::future::Future;
use std::io::{self, Read, Write};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use farmhand_core::process::ProcessSpec;
use serde_json::{Value, json};
use srctool_sprout::Client;
use tokio::runtime::Handle;

/// How long one call to the host may take before it counts as failed.
const CALL_LIMIT: Duration = Duration::from_secs(10);
/// Programs that ended or started before anyone asked for them, kept at most this many.
const EARLY_LIMIT: usize = 256;

/// What a started program can be asked.
pub trait Control: Send + Sync {
    /// Ends it at once.
    fn kill(&self);
    /// `Some(code)` once it has ended (`None` inside: ended by a signal), `None` while it runs.
    fn try_wait(&self) -> Option<Option<i32>>;
}

/// A started program.
pub struct Spawned {
    /// Dropping it closes the program's input.
    pub stdin: Option<Box<dyn Write + Send>>,
    pub stdout: Option<Box<dyn Read + Send>>,
    pub stderr: Option<Box<dyn Read + Send>>,
    pub control: Arc<dyn Control>,
}

impl Spawned {
    /// Whether it is still running.
    pub fn alive(&self) -> bool {
        self.control.try_wait().is_none()
    }

    /// Waits until it ended and returns its exit code.
    pub fn wait(&self) -> Option<i32> {
        wait(&*self.control)
    }
}

/// Waits for a program to end without holding anything it needs, so a stop can still kill it.
pub fn wait(control: &dyn Control) -> Option<i32> {
    loop {
        if let Some(code) = control.try_wait() {
            return code;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// How programs are started.
#[derive(Clone, Default)]
pub enum Spawner {
    /// With `std::process`, by the path in the spec.
    #[default]
    Direct,
    /// Through Croft's process API, by bare name.
    Host(HostSpawner),
}

impl std::fmt::Debug for Spawner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Spawner::Direct => "Spawner::Direct",
            Spawner::Host(_) => "Spawner::Host",
        })
    }
}

impl Spawner {
    pub fn spawn(&self, spec: &ProcessSpec) -> io::Result<Spawned> {
        match self {
            Spawner::Direct => direct(spec),
            Spawner::Host(host) => host.spawn(spec),
        }
    }

    /// Starts a program, reads what it prints and waits for it to end. For short commands such as
    /// `claude --version`; a program that is not found is an `io::ErrorKind::NotFound` error.
    pub fn output(&self, spec: &ProcessSpec) -> io::Result<String> {
        let mut spec = spec.clone();
        spec.piped = true;
        let mut process = self.spawn(&spec)?;
        drop(process.stdin.take());
        let mut text = String::new();
        if let Some(mut out) = process.stdout.take() {
            let mut bytes = Vec::new();
            out.read_to_end(&mut bytes)?;
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
        let code = process.wait();
        // `claude auth status` prints its answer and exits with 1 when signed out, so what was
        // printed counts; only silence together with a failure is an error.
        if code == Some(0) || !text.trim().is_empty() {
            Ok(text)
        } else {
            Err(io::Error::other(format!("exited with {code:?}")))
        }
    }

    pub fn is_host(&self) -> bool {
        matches!(self, Spawner::Host(_))
    }
}

// ---- Direct -------------------------------------------------------------------------------

struct DirectControl(Mutex<Child>);

impl Control for DirectControl {
    fn kill(&self) {
        let _ = lock(&self.0).kill();
    }

    fn try_wait(&self) -> Option<Option<i32>> {
        match lock(&self.0).try_wait() {
            Ok(Some(status)) => Some(status.code()),
            Ok(None) => None,
            Err(_) => Some(None),
        }
    }
}

fn direct(spec: &ProcessSpec) -> io::Result<Spawned> {
    let mut child = spec.to_command().spawn()?;
    let stdin = child
        .stdin
        .take()
        .map(|pipe| Box::new(pipe) as Box<dyn Write + Send>);
    let stdout = child
        .stdout
        .take()
        .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>);
    let stderr = child
        .stderr
        .take()
        .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>);
    Ok(Spawned {
        stdin,
        stdout,
        stderr,
        control: Arc::new(DirectControl(Mutex::new(child))),
    })
}

// ---- Host ---------------------------------------------------------------------------------

/// What the host told a started program, in the order it arrived.
enum Msg {
    Out(Vec<u8>),
    Err(Vec<u8>),
    Exit(Option<i32>),
}

/// How a program ended: `None` while it runs.
#[derive(Default)]
struct ExitState(Mutex<Option<Option<i32>>>);

struct Live {
    out: Option<Sender<Vec<u8>>>,
    err: Option<Sender<Vec<u8>>>,
    exit: Arc<ExitState>,
}

enum Slot {
    /// Messages that came before anyone asked for the program (the host may send the first output
    /// before its answer to `process.spawn` has been read).
    Early(Vec<Msg>),
    Live(Live),
}

/// Routes `process.output` and `process.exit` to the program they belong to. The notifications
/// arrive in order and are handled in order, so a program's output is never reordered.
#[derive(Default)]
pub struct Hub {
    slots: Mutex<HashMap<String, Slot>>,
}

/// What `Hub::register` hands back: the output and error readers asked for, and the exit state.
type Registered = (
    Option<Receiver<Vec<u8>>>,
    Option<Receiver<Vec<u8>>>,
    Arc<ExitState>,
);

impl Hub {
    fn feed(&self, id: &str, msg: Msg) {
        let mut slots = lock(&self.slots);
        match slots.get_mut(id) {
            Some(Slot::Live(live)) => {
                if deliver(live, msg) {
                    slots.remove(id);
                }
            }
            Some(Slot::Early(list)) => list.push(msg),
            None => {
                if slots.len() < EARLY_LIMIT {
                    slots.insert(id.to_owned(), Slot::Early(vec![msg]));
                }
            }
        }
    }

    /// `process.output { processId, stream, data, encoding }`
    pub fn output(&self, params: &Value) {
        let Some(id) = params.get("processId").and_then(Value::as_str) else {
            return;
        };
        let data = params.get("data").and_then(Value::as_str).unwrap_or("");
        let bytes = match params.get("encoding").and_then(Value::as_str) {
            Some("utf8") => data.as_bytes().to_vec(),
            _ => STANDARD.decode(data).unwrap_or_default(),
        };
        let msg = if params.get("stream").and_then(Value::as_str) == Some("stderr") {
            Msg::Err(bytes)
        } else {
            Msg::Out(bytes)
        };
        self.feed(id, msg);
    }

    /// `process.exit { processId, code?, signal? }`
    pub fn exit(&self, params: &Value) {
        let Some(id) = params.get("processId").and_then(Value::as_str) else {
            return;
        };
        let code = params
            .get("code")
            .and_then(Value::as_i64)
            .and_then(|c| i32::try_from(c).ok());
        self.feed(id, Msg::Exit(code));
    }

    /// Takes over a program: what it sent already is delivered first.
    fn register(&self, id: &str, want: (bool, bool)) -> Registered {
        let (out_tx, out_rx) = channel();
        let (err_tx, err_rx) = channel();
        let exit = Arc::new(ExitState::default());
        let mut live = Live {
            out: want.0.then_some(out_tx),
            err: want.1.then_some(err_tx),
            exit: exit.clone(),
        };
        let mut slots = lock(&self.slots);
        let mut ended = false;
        if let Some(Slot::Early(list)) = slots.remove(id) {
            for msg in list {
                ended |= deliver(&mut live, msg);
            }
        }
        if !ended {
            slots.insert(id.to_owned(), Slot::Live(live));
        }
        (want.0.then_some(out_rx), want.1.then_some(err_rx), exit)
    }
}

/// Hands one message on. Returns whether the program ended (its pipes are closed then).
fn deliver(live: &mut Live, msg: Msg) -> bool {
    match msg {
        Msg::Out(bytes) => {
            if let Some(tx) = &live.out
                && tx.send(bytes).is_err()
            {
                live.out = None;
            }
            false
        }
        Msg::Err(bytes) => {
            if let Some(tx) = &live.err
                && tx.send(bytes).is_err()
            {
                live.err = None;
            }
            false
        }
        Msg::Exit(code) => {
            *lock(&live.exit.0) = Some(code);
            live.out = None;
            live.err = None;
            true
        }
    }
}

/// A program's output, as the bytes the host sent.
struct PipeReader {
    rx: Receiver<Vec<u8>>,
    chunk: Vec<u8>,
    at: usize,
}

impl Read for PipeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at >= self.chunk.len() {
            match self.rx.recv() {
                Ok(next) => {
                    self.chunk = next;
                    self.at = 0;
                }
                // The program ended and everything it sent has been read.
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.chunk.len() - self.at);
        buf[..n].copy_from_slice(&self.chunk[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

fn reader(rx: Option<Receiver<Vec<u8>>>) -> Option<Box<dyn Read + Send>> {
    rx.map(|rx| {
        Box::new(PipeReader {
            rx,
            chunk: Vec::new(),
            at: 0,
        }) as Box<dyn Read + Send>
    })
}

/// The link to Croft: the connection, and the runtime that waits for its answers.
#[derive(Clone)]
struct Link {
    client: Client,
    pool: Handle,
    /// Set when the sidecar is ending: Croft stops what a sprout started when its sidecar is gone,
    /// so nothing is asked of it any more (it would wait for answers that no longer come).
    detached: Arc<AtomicBool>,
}

impl Link {
    /// Calls a method of the host from a thread that is not the connection's own.
    fn call(&self, method: &str, params: Value) -> io::Result<Value> {
        if self.detached.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "the sidecar is ending",
            ));
        }
        let client = self.client.clone();
        let method = method.to_owned();
        let work = async move {
            match tokio::time::timeout(CALL_LIMIT, client.call::<_, Value>(&method, &params)).await
            {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(error)) => Err(rpc_error(&error)),
                Err(_) => Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Croft did not answer in time",
                )),
            }
        };
        block(&self.pool, work)
    }
}

/// Waits for a future on `pool` from a plain thread, or from one of the pool's own workers
/// (a handler), which hands its place to another worker meanwhile.
fn block<T: Send>(pool: &Handle, work: impl Future<Output = T> + Send) -> T {
    use tokio::runtime::RuntimeFlavor;
    match Handle::try_current() {
        Ok(here) if here.runtime_flavor() == RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| pool.block_on(work))
        }
        // On a runtime that can't hand its place on, wait on a thread of its own.
        Ok(_) => std::thread::scope(|scope| {
            scope
                .spawn(|| pool.block_on(work))
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
        }),
        Err(_) => pool.block_on(work),
    }
}

fn rpc_error(error: &srctool_sprout::RpcError) -> io::Error {
    let code = error.error_data().and_then(|d| d.code).unwrap_or_default();
    let kind = if code.ends_with("-notFound") {
        io::ErrorKind::NotFound
    } else if code.ends_with("-denied") {
        io::ErrorKind::PermissionDenied
    } else {
        io::ErrorKind::Other
    };
    io::Error::new(kind, error.message.clone())
}

/// Starts programs through Croft. Cheap to clone; every clone shares one connection.
#[derive(Clone)]
pub struct HostSpawner {
    pool: Handle,
    link: Arc<OnceLock<Link>>,
    hub: Arc<Hub>,
    detached: Arc<AtomicBool>,
}

impl HostSpawner {
    /// `pool` is the runtime that waits for the host's answers; it must not be the one that reads
    /// the host's messages.
    pub fn new(pool: Handle) -> HostSpawner {
        HostSpawner {
            pool,
            link: Arc::new(OnceLock::new()),
            hub: Arc::default(),
            detached: Arc::default(),
        }
    }

    /// Remembers the connection (the first handler that runs has it).
    pub fn attach(&self, client: &Client) {
        let _ = self.link.set(Link {
            client: client.clone(),
            pool: self.pool.clone(),
            detached: self.detached.clone(),
        });
    }

    /// The sidecar is ending: from now on nothing is sent to Croft, which stops the programs
    /// this sprout started by itself.
    pub fn detach(&self) {
        self.detached.store(true, Ordering::Relaxed);
    }

    pub fn hub(&self) -> Arc<Hub> {
        self.hub.clone()
    }

    fn spawn(&self, spec: &ProcessSpec) -> io::Result<Spawned> {
        let link = self.link.get().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotConnected, "not connected to Croft yet")
        })?;
        // Croft cleans the environment, so a variable that is not set is not there; only what the
        // spec sets goes over. No credential, no copy of the user's environment.
        let env: serde_json::Map<String, Value> = spec
            .env
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        let mut params = json!({
            "command": spec.bare_name(),
            "args": spec.args,
            "env": env,
        });
        if let Some(dir) = &spec.cwd {
            params["cwdPath"] = Value::String(dir.to_string_lossy().into_owned());
        }
        let answer = link.call("process.spawn", params)?;
        let id = answer
            .get("processId")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("Croft's answer has no processId"))?
            .to_owned();
        let (out, err, exit) = self.hub.register(&id, (spec.piped, spec.piped));
        let control = Arc::new(HostControl {
            id: id.clone(),
            link: link.clone(),
            exit,
        });
        let mut stdin = Some(Box::new(HostStdin {
            id: id.clone(),
            link: link.clone(),
            pending: Vec::new(),
        }) as Box<dyn Write + Send>);
        if !spec.piped {
            // A program nobody talks to gets no input, as with a null stdin.
            drop(stdin.take());
        }
        Ok(Spawned {
            stdin,
            stdout: reader(out),
            stderr: reader(err),
            control,
        })
    }
}

struct HostControl {
    id: String,
    link: Link,
    exit: Arc<ExitState>,
}

impl Control for HostControl {
    fn kill(&self) {
        if self.try_wait().is_none() {
            let _ = self.link.call(
                "process.kill",
                json!({"processId": self.id, "signal": "kill"}),
            );
        }
    }

    fn try_wait(&self) -> Option<Option<i32>> {
        *lock(&self.exit.0)
    }
}

/// A program's input: lines are collected and sent when flushed; dropping it closes the input.
struct HostStdin {
    id: String,
    link: Link,
    pending: Vec<u8>,
}

impl Write for HostStdin {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let data = std::mem::take(&mut self.pending);
        self.link
            .call(
                "process.write",
                json!({
                    "processId": self.id,
                    "data": STANDARD.encode(&data),
                    "encoding": "base64",
                }),
            )
            .map(|_| ())
            // The program ended or closed its input: the same as a broken pipe.
            .map_err(|e| io::Error::new(io::ErrorKind::BrokenPipe, e))
    }
}

impl Drop for HostStdin {
    fn drop(&mut self) {
        let _ = self.flush();
        let _ = self
            .link
            .call("process.closeStdin", json!({"processId": self.id}));
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(id: &str, text: &str) -> Value {
        json!({"processId": id, "stream": "stdout", "data": STANDARD.encode(text), "encoding": "base64"})
    }

    fn read_all(mut reader: Box<dyn Read + Send>) -> String {
        let mut text = String::new();
        reader.read_to_string(&mut text).expect("read");
        text
    }

    #[test]
    fn m4_66_output_arrives_in_order_and_ends_with_the_exit() {
        let hub = Hub::default();
        let (o, _e, exit) = hub.register("pr1", (true, true));
        for part in ["{\"a\":", "1}\n", "{\"b\":2}\n"] {
            hub.output(&out("pr1", part));
        }
        assert_eq!(*lock(&exit.0), None, "still running");
        hub.exit(&json!({"processId": "pr1", "code": 3}));
        assert_eq!(
            read_all(reader(o).expect("reader")),
            "{\"a\":1}\n{\"b\":2}\n"
        );
        assert_eq!(*lock(&exit.0), Some(Some(3)));
    }

    #[test]
    fn m4_66_what_came_before_the_answer_to_spawn_is_not_lost() {
        let hub = Hub::default();
        hub.output(&out("pr7", "first\n"));
        hub.exit(&json!({"processId": "pr7", "code": 0}));
        let (o, _e, exit) = hub.register("pr7", (true, true));
        assert_eq!(read_all(reader(o).expect("reader")), "first\n");
        assert_eq!(*lock(&exit.0), Some(Some(0)));
        assert!(lock(&hub.slots).is_empty(), "an ended program is forgotten");
    }

    #[test]
    fn m4_66_a_program_killed_by_a_signal_ends_without_a_code() {
        let hub = Hub::default();
        let (_o, _e, exit) = hub.register("pr2", (false, false));
        hub.exit(&json!({"processId": "pr2", "signal": "SIGKILL"}));
        assert_eq!(*lock(&exit.0), Some(None));
    }

    #[test]
    fn m4_66_output_nobody_asked_for_does_not_pile_up() {
        let hub = Hub::default();
        for n in 0..(EARLY_LIMIT + 50) {
            hub.output(&out(&format!("x{n}"), "stray"));
        }
        assert!(lock(&hub.slots).len() <= EARLY_LIMIT);
    }

    #[test]
    fn m4_66_a_direct_start_reads_what_the_program_prints_and_its_exit_code() {
        if cfg!(windows) {
            return;
        }
        let spec = ProcessSpec::new("sh", &["-c", "echo hello; exit 4"]);
        let text = Spawner::Direct.output(&spec).expect("output");
        assert_eq!(text, "hello\n");
        let mut silent = ProcessSpec::new("sh", &["-c", "exit 4"]);
        silent.piped = true;
        assert!(Spawner::Direct.output(&silent).is_err());
    }
}
