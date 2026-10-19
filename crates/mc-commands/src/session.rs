//! A book opened for one front end: the registry, the store and the acting user.
//! Front ends that must not see the storage layer (the desktop UI) use this instead
//! of holding a `Store` themselves.

use std::path::Path;

use mc_core::CommodityCode;
use mc_store::Store;
use serde_json::Value;

use crate::{Actor, CommandError, CommandResult, FileReader, Registry};

/// An open book plus the registry and actor that act on it.
pub struct Session {
    registry: Registry,
    store: Store,
    actor: Actor,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("actor", &self.actor)
            .finish()
    }
}

impl Session {
    /// Create a new book file.
    pub fn create(path: &Path, name: &str, currency: &str, actor: &str) -> CommandResult<Self> {
        let code = CommodityCode::new(currency.trim())?;
        Ok(Self::wrap(Store::create(path, name, &code)?, actor))
    }

    /// Open an existing book file.
    pub fn open(path: &Path, actor: &str) -> CommandResult<Self> {
        Ok(Self::wrap(Store::open(path)?, actor))
    }

    /// A book held in memory (tests and previews).
    pub fn in_memory(name: &str, currency: &str, actor: &str) -> CommandResult<Self> {
        let code = CommodityCode::new(currency.trim())?;
        Ok(Self::wrap(Store::in_memory(name, &code)?, actor))
    }

    fn wrap(store: Store, actor: &str) -> Self {
        Self {
            registry: Registry::with_builtins(),
            store,
            actor: Actor(actor.to_owned()),
        }
    }

    /// Run a registry command as this session's actor.
    pub fn invoke(&mut self, command: &str, args: Value) -> CommandResult<Value> {
        self.registry
            .invoke(&mut self.store, &self.actor, command, args)
    }

    /// Run a command with a file reader (for commands that accept a path).
    pub fn invoke_with(
        &mut self,
        command: &str,
        args: Value,
        files: &dyn FileReader,
    ) -> CommandResult<Value> {
        self.registry
            .invoke_with(&mut self.store, &self.actor, command, args, Some(files))
    }

    /// Hold this session's write lock while `f` runs (tests of the busy path).
    pub fn hold_write_lock_for_tests(&mut self, f: impl FnOnce()) -> CommandResult<()> {
        self.store.write(|_| -> CommandResult<()> {
            f();
            Ok(())
        })
    }

    pub fn actor(&self) -> &str {
        &self.actor.0
    }
}

/// `CommandError` is `Send`, so sessions can live on a worker thread.
const _: fn() = || {
    fn assert_send<T: Send>() {}
    assert_send::<Session>();
    assert_send::<CommandError>();
};
