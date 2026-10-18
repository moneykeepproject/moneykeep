//! Built-in commands available in Phase 0.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::modules::{self, CORE};
use crate::{
    Command, CommandError, CommandResult, CommandSpec, Ctx, ENABLED_KEY, Registry,
    is_module_enabled,
};

pub(crate) fn register(r: &mut Registry) {
    r.register(Box::new(BookInfo));
    r.register(Box::new(AuditList));
    r.register(Box::new(ModuleList));
    r.register(Box::new(ModuleEnable));
    r.register(Box::new(ModuleDisable));
    r.register(Box::new(SettingGet));
    r.register(Box::new(SettingSet));
}

fn no_args(args: &Value) -> CommandResult<()> {
    match args {
        Value::Null => Ok(()),
        Value::Object(m) if m.is_empty() => Ok(()),
        _ => Err(CommandError::InvalidArgs(
            "this command takes no arguments".into(),
        )),
    }
}

// ---------------------------------------------------------------------------

struct BookInfo;
static BOOK_INFO: CommandSpec = CommandSpec {
    name: "book.info",
    summary: "Show the book's name, base currency and schema version",
    module: CORE,
    mutates: false,
    args: "{}",
};
impl Command for BookInfo {
    fn spec(&self) -> &CommandSpec {
        &BOOK_INFO
    }
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
        no_args(&args)?;
        Ok(serde_json::to_value(ctx.tx.info()?)?)
    }
}

// ---------------------------------------------------------------------------

struct AuditList;
static AUDIT_LIST: CommandSpec = CommandSpec {
    name: "audit.list",
    summary: "List recent audit-log entries, newest first",
    module: CORE,
    mutates: false,
    args: r#"{"limit"?: integer (default 50, max 1000)}"#,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AuditListArgs {
    #[serde(default = "default_limit")]
    limit: u32,
}
fn default_limit() -> u32 {
    50
}
impl Command for AuditList {
    fn spec(&self) -> &CommandSpec {
        &AUDIT_LIST
    }
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
        let a: AuditListArgs = parse_args(args)?;
        Ok(serde_json::to_value(
            ctx.tx.audit_entries(a.limit.min(1000))?,
        )?)
    }
}

// ---------------------------------------------------------------------------

struct ModuleList;
static MODULE_LIST: CommandSpec = CommandSpec {
    name: "module.list",
    summary: "List feature modules and whether each is enabled for this book",
    module: CORE,
    mutates: false,
    args: "{}",
};
impl Command for ModuleList {
    fn spec(&self) -> &CommandSpec {
        &MODULE_LIST
    }
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
        no_args(&args)?;
        let mut out = Vec::new();
        for m in modules::CATALOG {
            out.push(json!({
                "name": m.name,
                "description": m.description,
                "requires": m.requires,
                "enabled": is_module_enabled(ctx.tx, m.name)?,
            }));
        }
        Ok(Value::Array(out))
    }
}

// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModuleArgs {
    module: String,
}

fn known_module(name: &str) -> CommandResult<&'static modules::ModuleSpec> {
    if name == CORE {
        return Err(CommandError::Rejected(
            "the core module is always on".into(),
        ));
    }
    modules::find(name).ok_or_else(|| CommandError::InvalidArgs(format!("unknown module {name:?}")))
}

struct ModuleEnable;
static MODULE_ENABLE: CommandSpec = CommandSpec {
    name: "module.enable",
    summary: "Turn a feature module on, along with any modules it requires",
    module: CORE,
    mutates: true,
    args: r#"{"module": string}"#,
};
impl Command for ModuleEnable {
    fn spec(&self) -> &CommandSpec {
        &MODULE_ENABLE
    }
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
        let a: ModuleArgs = parse_args(args)?;
        let target = known_module(&a.module)?;
        // Requirements first (depth-first), then the module itself.
        let mut order: Vec<&'static str> = Vec::new();
        collect_requirements(target, &mut order)?;
        let mut newly_enabled = Vec::new();
        for name in &order {
            if !is_module_enabled(ctx.tx, name)? {
                ctx.tx
                    .set_setting(name, ENABLED_KEY, &Value::Bool(true), &ctx.actor.0)?;
                newly_enabled.push(*name);
            }
        }
        Ok(json!({ "enabled": order, "newly_enabled": newly_enabled }))
    }
}

fn collect_requirements(
    m: &'static modules::ModuleSpec,
    out: &mut Vec<&'static str>,
) -> CommandResult<()> {
    if out.contains(&m.name) {
        return Ok(());
    }
    for r in m.requires {
        collect_requirements(known_module(r)?, out)?;
    }
    out.push(m.name);
    Ok(())
}

struct ModuleDisable;
static MODULE_DISABLE: CommandSpec = CommandSpec {
    name: "module.disable",
    summary: "Turn a feature module off (hides it; never deletes data or settings)",
    module: CORE,
    mutates: true,
    args: r#"{"module": string}"#,
};
impl Command for ModuleDisable {
    fn spec(&self) -> &CommandSpec {
        &MODULE_DISABLE
    }
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
        let a: ModuleArgs = parse_args(args)?;
        let target = known_module(&a.module)?;
        let mut blockers = Vec::new();
        for d in modules::dependants(target.name) {
            if is_module_enabled(ctx.tx, d.name)? {
                blockers.push(d.name);
            }
        }
        if !blockers.is_empty() {
            return Err(CommandError::Rejected(format!(
                "{} is required by enabled module(s): {}; disable those first",
                target.name,
                blockers.join(", ")
            )));
        }
        ctx.tx
            .set_setting(target.name, ENABLED_KEY, &Value::Bool(false), &ctx.actor.0)?;
        Ok(json!({ "disabled": target.name }))
    }
}

// ---------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingKeyArgs {
    module: String,
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingSetArgs {
    module: String,
    key: String,
    value: Value,
}

fn check_setting_target(ctx: &Ctx<'_>, module: &str, key: &str) -> CommandResult<()> {
    if key.is_empty() || key == ENABLED_KEY {
        return Err(CommandError::InvalidArgs(
            "use module.enable / module.disable to toggle a module".into(),
        ));
    }
    if module != CORE {
        known_module(module)?;
        if !is_module_enabled(ctx.tx, module)? {
            return Err(CommandError::Rejected(format!(
                "module {module:?} is disabled; enable it to change its settings"
            )));
        }
    }
    Ok(())
}

struct SettingGet;
static SETTING_GET: CommandSpec = CommandSpec {
    name: "setting.get",
    summary: "Read one setting of a module",
    module: CORE,
    mutates: false,
    args: r#"{"module": string, "key": string}"#,
};
impl Command for SettingGet {
    fn spec(&self) -> &CommandSpec {
        &SETTING_GET
    }
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
        let a: SettingKeyArgs = parse_args(args)?;
        let value = ctx.tx.get_setting(&a.module, &a.key)?;
        Ok(json!({ "module": a.module, "key": a.key, "value": value }))
    }
}

struct SettingSet;
static SETTING_SET: CommandSpec = CommandSpec {
    name: "setting.set",
    summary: "Change one setting of an enabled module",
    module: CORE,
    mutates: true,
    args: r#"{"module": string, "key": string, "value": any JSON}"#,
};
impl Command for SettingSet {
    fn spec(&self) -> &CommandSpec {
        &SETTING_SET
    }
    fn run(&self, ctx: &Ctx<'_>, args: Value) -> CommandResult<Value> {
        let a: SettingSetArgs = parse_args(args)?;
        check_setting_target(ctx, &a.module, &a.key)?;
        ctx.tx
            .set_setting(&a.module, &a.key, &a.value, &ctx.actor.0)?;
        Ok(json!({ "module": a.module, "key": a.key, "value": a.value }))
    }
}

fn parse_args<T: serde::de::DeserializeOwned>(args: Value) -> CommandResult<T> {
    let args = if args.is_null() { json!({}) } else { args };
    Ok(serde_json::from_value(args)?)
}
