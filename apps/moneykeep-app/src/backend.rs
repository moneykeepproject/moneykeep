//! The app's backend: one worker thread owns the open book, so only one command runs
//! against it at a time. Every change goes through `Registry::invoke` (via
//! `Session`) with actor `app`.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use mc_commands::Session;
use mc_ui::{Backend, UiError};
use serde_json::Value;

enum Request {
    Create {
        path: String,
        name: String,
        currency: String,
    },
    Open {
        path: String,
    },
    Close,
    Invoke {
        command: String,
        args: Value,
    },
    Stop,
}

type Reply = Result<Value, UiError>;

/// A backend whose book lives on a worker thread.
pub struct WorkerBackend {
    tx: Sender<(Request, Sender<Reply>)>,
    book: Option<String>,
    worker: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for WorkerBackend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerBackend")
            .field("book", &self.book)
            .finish()
    }
}

fn err(e: &mc_commands::CommandError) -> UiError {
    UiError::new(e.code(), e.to_string())
}

fn serve(rx: &Receiver<(Request, Sender<Reply>)>) {
    let mut session: Option<Session> = None;
    while let Ok((req, reply)) = rx.recv() {
        let out = match req {
            Request::Create {
                path,
                name,
                currency,
            } => Session::create(std::path::Path::new(&path), &name, &currency, "app")
                .map(|s| {
                    session = Some(s);
                    Value::Null
                })
                .map_err(|e| err(&e)),
            Request::Open { path } => Session::open(std::path::Path::new(&path), "app")
                .map(|s| {
                    session = Some(s);
                    Value::Null
                })
                .map_err(|e| err(&e)),
            Request::Close => {
                session = None;
                Ok(Value::Null)
            }
            Request::Invoke { command, args } => match session.as_mut() {
                Some(s) => s.invoke(&command, args).map_err(|e| err(&e)),
                None => Err(UiError::new("no_book", "No book is open.")),
            },
            Request::Stop => {
                let _ = reply.send(Ok(Value::Null));
                return;
            }
        };
        let _ = reply.send(out);
    }
}

impl WorkerBackend {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::channel::<(Request, Sender<Reply>)>();
        let worker = std::thread::Builder::new()
            .name("moneykeep-book".into())
            .spawn(move || serve(&rx))
            .ok();
        Self {
            tx,
            book: None,
            worker,
        }
    }

    fn call(&self, req: Request) -> Reply {
        let (reply_tx, reply_rx) = mpsc::channel();
        self.tx
            .send((req, reply_tx))
            .map_err(|_| UiError::new("internal", "the book worker stopped"))?;
        reply_rx
            .recv()
            .map_err(|_| UiError::new("internal", "the book worker stopped"))?
    }
}

impl Drop for WorkerBackend {
    fn drop(&mut self) {
        let _ = self.call(Request::Stop);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

fn file_stem(path: &str) -> String {
    std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_owned()
}

impl Backend for WorkerBackend {
    fn invoke(&mut self, command: &str, args: Value) -> Result<Value, UiError> {
        self.call(Request::Invoke {
            command: command.to_owned(),
            args,
        })
    }

    fn book_name(&self) -> Option<String> {
        self.book.clone()
    }

    fn create_book(&mut self, path: &str, name: &str, currency: &str) -> Result<(), UiError> {
        self.call(Request::Create {
            path: path.to_owned(),
            name: name.to_owned(),
            currency: currency.to_owned(),
        })?;
        self.book = Some(name.to_owned());
        Ok(())
    }

    fn open_book(&mut self, path: &str) -> Result<(), UiError> {
        self.call(Request::Open {
            path: path.to_owned(),
        })?;
        let name = self
            .invoke("book.info", serde_json::json!({}))
            .ok()
            .and_then(|v| v.get("name").and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_else(|| file_stem(path));
        self.book = Some(name);
        Ok(())
    }

    fn close_book(&mut self) {
        let _ = self.call(Request::Close);
        self.book = None;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use serde_json::json;

    #[test]
    fn worker_runs_commands_one_at_a_time_as_app() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("w.moneykeep");
        let mut b = WorkerBackend::start();
        assert_eq!(
            b.invoke("book.info", json!({})).unwrap_err().code,
            "no_book"
        );
        b.create_book(path.to_str().unwrap(), "Worker", "USD")
            .unwrap();
        assert_eq!(b.book_name().as_deref(), Some("Worker"));
        b.invoke("account.create", json!({"name": "Cash", "type": "asset"}))
            .unwrap();
        let log = b.invoke("history.list", json!({"limit": 1})).unwrap();
        assert_eq!(log[0]["actor"], "app");
        b.close_book();
        assert!(b.book_name().is_none());
        b.open_book(path.to_str().unwrap()).unwrap();
        assert_eq!(b.book_name().as_deref(), Some("Worker"));
        let e = b
            .open_book(dir.path().join("missing.moneykeep").to_str().unwrap())
            .unwrap_err();
        assert_eq!(
            e.code, "io",
            "app-desktop revision 4: file failures are `io`"
        );
    }
}
