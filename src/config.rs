//! User settings stored in `<claude dir>/claude-sticky-notify.json`.
//!
//! The banner never fails because of this file: a missing, unreadable or invalid file
//! (or an invalid value) falls back to the default. `config set` is strict instead:
//! it rejects unknown keys and values, and refuses to overwrite a file it cannot parse.

use crate::json::Json;
use std::fs;
use std::path::{Path, PathBuf};

struct Key {
    name: &'static str,
    default: &'static str,
    values: &'static [&'static str],
    help: &'static str,
}

const KEYS: &[Key] = &[Key { name: "language", default: "auto", values: &["auto", "en", "ko"], help: "banner language; auto follows the OS language" }];

const USAGE: &str = "usage: claude-sticky-notify config [list | get <key> | set <key> <value> | reset [key] | path]";

pub fn path() -> Result<PathBuf, String> {
    Ok(crate::install::claude_dir()?.join("claude-sticky-notify.json"))
}

fn find(name: &str) -> Result<&'static Key, String> {
    KEYS.iter().find(|k| k.name == name).ok_or_else(|| {
        let known: Vec<&str> = KEYS.iter().map(|k| k.name).collect();
        format!("unknown key: {name} (known keys: {})", known.join(", "))
    })
}

/// The value the banner uses: the stored one if it is valid, otherwise the default.
fn resolve<'a>(cfg: Option<&'a Json>, key: &'static Key) -> &'a str {
    cfg.and_then(|c| c.get(key.name))
        .and_then(Json::as_str)
        .filter(|v| key.values.contains(v))
        .unwrap_or(key.default)
}

/// Checks a value for `set`; returns its normalized form.
fn validate(key: &Key, value: &str) -> Result<String, String> {
    let v = value.trim().to_ascii_lowercase();
    if key.values.contains(&v.as_str()) {
        Ok(v)
    } else {
        Err(format!("invalid value for {}: {value} (expected one of: {})", key.name, key.values.join(", ")))
    }
}

fn parse(text: &str) -> Result<Json, String> {
    match Json::parse(text)? {
        cfg @ Json::Obj(_) => Ok(cfg),
        _ => Err("not a JSON object".into()),
    }
}

/// Lenient read for the banner: any problem means "no settings".
fn read_lenient(path: &Path) -> Option<Json> {
    fs::read_to_string(path).ok().and_then(|t| parse(&t).ok())
}

/// Strict read for editing: a file that exists but cannot be parsed is an error.
fn read_strict(path: &Path) -> Result<Json, String> {
    if !path.exists() {
        return Ok(Json::Obj(Vec::new()));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    parse(&text).map_err(|e| {
        format!("failed to parse {}: {e}\nFix the file or run `claude-sticky-notify config reset`.", path.display())
    })
}

fn write(path: &Path, cfg: &Json) -> Result<(), String> {
    if matches!(cfg, Json::Obj(o) if o.is_empty()) {
        return remove(path);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("failed to create {}: {e}", dir.display()))?;
    }
    crate::install::save_json(path, cfg)
}

pub fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("failed to delete {}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// Current value of a setting, for the banner. Never fails.
pub fn get(name: &str) -> String {
    let Ok(key) = find(name) else { return String::new() };
    let cfg = path().ok().and_then(|p| read_lenient(&p));
    resolve(cfg.as_ref(), key).to_string()
}

/// `claude-sticky-notify config ...`
pub fn cli(args: &[String]) -> Result<(), String> {
    let path = path()?;
    let arg = |i: usize| args.get(i).map(String::as_str);
    match arg(0).unwrap_or("list") {
        "list" => {
            let cfg = read_lenient(&path);
            for key in KEYS {
                let value = resolve(cfg.as_ref(), key);
                let note = if value == key.default { " (default)" } else { "" };
                println!("{} = {value}{note}", key.name);
                println!("    {} [{}]", key.help, key.values.join(" | "));
            }
            println!("file: {}", path.display());
        }
        "path" => println!("{}", path.display()),
        "get" => {
            let key = find(arg(1).ok_or(USAGE)?)?;
            println!("{}", resolve(read_lenient(&path).as_ref(), key));
        }
        "set" => {
            let (Some(name), Some(value)) = (arg(1), arg(2)) else { return Err(USAGE.into()) };
            let key = find(name)?;
            let value = validate(key, value)?;
            let mut cfg = read_strict(&path)?;
            *cfg.entry(key.name, Json::Null).ok_or("the config file is not a JSON object")? = Json::Str(value.clone());
            write(&path, &cfg)?;
            println!("{} = {value}", key.name);
        }
        "reset" => match arg(1) {
            Some(name) => {
                let key = find(name)?;
                let mut cfg = read_strict(&path)?;
                cfg.remove(key.name);
                write(&path, &cfg)?;
                println!("{} = {} (default)", key.name, key.default);
            }
            None => {
                remove(&path)?;
                println!("all settings reset to defaults");
            }
        },
        other => return Err(format!("unknown config command: {other}\n{USAGE}")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language() -> &'static Key {
        find("language").unwrap()
    }

    #[test]
    fn missing_or_invalid_falls_back_to_default() {
        assert_eq!(resolve(None, language()), "auto");
        assert!(parse("{ not json").is_err());
        assert!(parse("[]").is_err());
        let cfg = parse(r#"{"language": "fr"}"#).unwrap();
        assert_eq!(resolve(Some(&cfg), language()), "auto");
        let cfg = parse(r#"{"language": 1}"#).unwrap();
        assert_eq!(resolve(Some(&cfg), language()), "auto");
    }

    #[test]
    fn valid_value_is_used() {
        let cfg = parse(r#"{"language": "ko", "future_key": true}"#).unwrap();
        assert_eq!(resolve(Some(&cfg), language()), "ko");
    }

    #[test]
    fn validation() {
        assert_eq!(validate(language(), " EN ").unwrap(), "en");
        assert!(validate(language(), "fr").is_err());
        assert!(find("colour").is_err());
    }

    #[test]
    fn set_reset_and_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("csn-config-test-{}", std::process::id()));
        let path = dir.join("claude-sticky-notify.json");
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(read_strict(&path).unwrap(), Json::Obj(vec![]));
        let mut cfg = read_strict(&path).unwrap();
        *cfg.entry("language", Json::Null).unwrap() = Json::str("en");
        write(&path, &cfg).unwrap();
        assert_eq!(resolve(read_lenient(&path).as_ref(), language()), "en");

        // removing the last key deletes the file
        let mut cfg = read_strict(&path).unwrap();
        cfg.remove("language");
        write(&path, &cfg).unwrap();
        assert!(!path.exists());

        // a broken file is never overwritten by `set`
        fs::write(&path, "{ broken").unwrap();
        assert!(read_strict(&path).is_err());
        assert_eq!(read_lenient(&path), None);

        let _ = fs::remove_dir_all(&dir);
    }
}
