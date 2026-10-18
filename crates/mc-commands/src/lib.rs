//! MoneyKeep command registry.
//!
//! Every user-visible action is a [`Command`]. The GUI, CLI, JSON control channel and
//! MCP server all go through [`Registry::invoke`], so they behave identically:
//! module gating, argument validation and audit logging happen here, once.

mod builtin;
pub mod modules;

use mc_store::{Store, StoreError, WriteTx};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error("unknown command {0:?}")]
    UnknownCommand(String),

    #[error("command {command:?} needs module {module:?}, which is disabled for this book")]
    ModuleDisabled { command: String, module: String },

    #[error("invalid arguments: {0}")]
    InvalidArgs(String),

    #[error("{0}")]
    Rejected(String),

    #[error(transparent)]
    Store(#[from] StoreError),
}

impl CommandError {
    /// Stable machine-readable code for CLI/MCP clients.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownCommand(_) => "unknown_command",
            Self::ModuleDisabled { .. } => "module_disabled",
            Self::InvalidArgs(_) => "invalid_args",
            Self::Rejected(_) => "rejected",
            Self::Store(_) => "store_error",
        }
    }
}

impl From<serde_json::Error> for CommandError {
    fn from(e: serde_json::Error) -> Self {
        Self::InvalidArgs(e.to_string())
    }
}

pub type CommandResult<T> = Result<T, CommandError>;

/// Static description of a command, used for help text, menus and MCP tool listings.
#[derive(Debug, Clone, Serialize)]
pub struct CommandSpec {
    /// Dotted name, e.g. `module.enable`.
    pub name: &'static str,
    pub summary: &'static str,
    /// Module the command belongs to; `core` commands are always available.
    pub module: &'static str,
    /// Whether the command changes the book (and is therefore audit-logged).
    pub mutates: bool,
    /// Human-readable description of the JSON arguments.
    pub args: &'static str,
}

/// Who is acting, recorded in the audit log.
#[derive(Debug, Clone)]
pub struct Actor(pub String);

/// Context a command runs in.
#[derive(Debug)]
pub struct Ctx<'a> {
    pub tx: &'a WriteTx<'a>,
    pub actor: &'a Actor,
}

pub trait Command: Send + Sync {
    fn spec(&self) -> &CommandSpec;
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value>;
}

/// The set of available commands.
pub struct Registry {
    commands: Vec<Box<dyn Command>>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("commands", &self.commands.len())
            .finish()
    }
}

impl Registry {
    /// Registry with all built-in commands.
    pub fn with_builtins() -> Self {
        let mut r = Self {
            commands: Vec::new(),
        };
        builtin::register(&mut r);
        r
    }

    pub fn register(&mut self, command: Box<dyn Command>) {
        self.commands.push(command);
    }

    /// All command specs, sorted by name.
    pub fn specs(&self) -> Vec<&CommandSpec> {
        let mut specs: Vec<_> = self.commands.iter().map(|c| c.spec()).collect();
        specs.sort_by_key(|s| s.name);
        specs
    }

    /// Command specs available in this book (disabled modules filtered out).
    pub fn available_specs(&self, store: &Store) -> CommandResult<Vec<&CommandSpec>> {
        let mut out = Vec::new();
        for spec in self.specs() {
            if is_module_enabled_store(store, spec.module)? {
                out.push(spec);
            }
        }
        Ok(out)
    }

    /// Run a command by name. Mutating commands and their audit entry commit together.
    pub fn invoke(
        &self,
        store: &mut Store,
        actor: &Actor,
        name: &str,
        args: Value,
    ) -> CommandResult<Value> {
        let command = self
            .commands
            .iter()
            .find(|c| c.spec().name == name)
            .ok_or_else(|| CommandError::UnknownCommand(name.to_owned()))?;
        let spec = command.spec();

        store.write(|tx| {
            if !is_module_enabled(tx, spec.module)? {
                return Err(CommandError::ModuleDisabled {
                    command: spec.name.to_owned(),
                    module: spec.module.to_owned(),
                });
            }
            let ctx = Ctx { tx, actor };
            let result = command.run(&ctx, args.clone())?;
            if spec.mutates {
                tx.append_audit(&actor.0, spec.name, &args, &result)?;
            }
            Ok(result)
        })
    }
}

pub(crate) const ENABLED_KEY: &str = "enabled";

pub(crate) fn is_module_enabled(tx: &WriteTx<'_>, module: &str) -> CommandResult<bool> {
    if module == modules::CORE {
        return Ok(true);
    }
    Ok(tx.get_setting(module, ENABLED_KEY)? == Some(Value::Bool(true)))
}

fn is_module_enabled_store(store: &Store, module: &str) -> CommandResult<bool> {
    if module == modules::CORE {
        return Ok(true);
    }
    Ok(store.get_setting(module, ENABLED_KEY)? == Some(Value::Bool(true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_core::CommodityCode;
    use serde_json::json;

    fn setup() -> (Registry, Store, Actor) {
        let store = Store::in_memory("Test", &CommodityCode::new("USD").unwrap()).unwrap();
        (Registry::with_builtins(), store, Actor("test".into()))
    }

    #[test]
    fn command_names_are_unique() {
        let r = Registry::with_builtins();
        let mut names: Vec<_> = r.specs().iter().map(|s| s.name).collect();
        let len = names.len();
        names.dedup();
        assert_eq!(names.len(), len);
    }

    #[test]
    fn unknown_command_is_an_error() {
        let (r, mut s, a) = setup();
        let err = r.invoke(&mut s, &a, "nope", json!({})).unwrap_err();
        assert_eq!(err.code(), "unknown_command");
    }

    #[test]
    fn book_info_reads_without_audit() {
        let (r, mut s, a) = setup();
        let info = r.invoke(&mut s, &a, "book.info", json!({})).unwrap();
        assert_eq!(info["name"], "Test");
        assert!(s.audit_entries(10).unwrap().is_empty());
    }

    #[test]
    fn enable_module_is_audited() {
        let (r, mut s, a) = setup();
        r.invoke(&mut s, &a, "module.enable", json!({"module": "estimates"}))
            .unwrap();
        let log = s.audit_entries(10).unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].command, "module.enable");
        assert_eq!(log[0].actor, "test");
    }

    #[test]
    fn enabling_a_module_enables_its_requirements() {
        let (r, mut s, a) = setup();
        let out = r
            .invoke(
                &mut s,
                &a,
                "module.enable",
                json!({"module": "progress-invoicing"}),
            )
            .unwrap();
        assert_eq!(out["enabled"], json!(["estimates", "progress-invoicing"]));
        assert_eq!(
            s.get_setting("estimates", ENABLED_KEY).unwrap(),
            Some(json!(true))
        );
    }

    #[test]
    fn cannot_disable_a_module_another_enabled_module_requires() {
        let (r, mut s, a) = setup();
        r.invoke(
            &mut s,
            &a,
            "module.enable",
            json!({"module": "progress-invoicing"}),
        )
        .unwrap();
        let err = r
            .invoke(&mut s, &a, "module.disable", json!({"module": "estimates"}))
            .unwrap_err();
        assert_eq!(err.code(), "rejected");
        // Nothing changed, nothing logged for the failed attempt.
        assert_eq!(s.audit_entries(10).unwrap().len(), 1);
    }

    #[test]
    fn settings_require_an_enabled_module() {
        let (r, mut s, a) = setup();
        let args = json!({"module": "estimates", "key": "valid_days", "value": 30});
        let err = r
            .invoke(&mut s, &a, "setting.set", args.clone())
            .unwrap_err();
        assert_eq!(err.code(), "rejected");

        r.invoke(&mut s, &a, "module.enable", json!({"module": "estimates"}))
            .unwrap();
        r.invoke(&mut s, &a, "setting.set", args).unwrap();
        let got = r
            .invoke(
                &mut s,
                &a,
                "setting.get",
                json!({"module": "estimates", "key": "valid_days"}),
            )
            .unwrap();
        assert_eq!(got["value"], json!(30));
    }

    #[test]
    fn disabling_hides_but_keeps_settings() {
        let (r, mut s, a) = setup();
        r.invoke(&mut s, &a, "module.enable", json!({"module": "estimates"}))
            .unwrap();
        r.invoke(
            &mut s,
            &a,
            "setting.set",
            json!({"module": "estimates", "key": "valid_days", "value": 45}),
        )
        .unwrap();
        r.invoke(&mut s, &a, "module.disable", json!({"module": "estimates"}))
            .unwrap();
        assert_eq!(
            s.get_setting("estimates", "valid_days").unwrap(),
            Some(json!(45))
        );
    }

    #[test]
    fn bad_args_are_rejected() {
        let (r, mut s, a) = setup();
        let err = r
            .invoke(&mut s, &a, "module.enable", json!({"modul": "estimates"}))
            .unwrap_err();
        assert_eq!(err.code(), "invalid_args");
    }
}
