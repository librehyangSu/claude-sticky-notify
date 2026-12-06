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
    kind: Kind,
    help: &'static str,
}

enum Kind {
    /// One of these words.
    Choice(&'static [&'static str]),
    /// A number in this range (stored as a JSON number).
    Range(f64, f64),
    /// A whole number in this range (stored as a JSON number).
    Count(u32, u32),
    /// `auto`, or `x,y`: where the banner goes, as fractions of the screen's work area
    /// (x of the banner's center from the left, y of its top edge from the top).
    Position,
}

const KEYS: &[Key] = &[
    Key { name: "language", default: "auto", kind: Kind::Choice(&["auto", "en", "ko"]), help: "banner language; auto follows the OS language" },
    Key {
        name: "theme",
        default: "clay",
        kind: Kind::Choice(&["clay", "auto", "light", "dark"]),
        help: "banner colors; auto follows the OS light/dark mode",
    },
    Key { name: "rows", default: "3", kind: Kind::Count(1, 5), help: "sessions shown as rows; the rest are counted as +N" },
    Key { name: "opacity", default: "1", kind: Kind::Range(0.3, 1.0), help: "banner opacity, from 0.3 to 1 (fully opaque)" },
    Key {
        name: "position",
        default: "auto",
        kind: Kind::Position,
        help: "auto (top center), or x,y as fractions of the screen; drag the banner to set it",
    },
];

impl Kind {
    fn describe(&self) -> String {
        match self {
            Kind::Choice(values) => values.join(" | "),
            Kind::Range(min, max) => format!("{min} - {max}"),
            Kind::Count(min, max) => format!("{min} - {max}"),
            Kind::Position => "auto | x,y".into(),
        }
    }
}

/// A fraction 0..=1 as stored: at most three decimals, no trailing zeros.
fn fraction(v: f64) -> String {
    let s = format!("{:.3}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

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
fn resolve(cfg: Option<&Json>, key: &'static Key) -> String {
    let raw = cfg.and_then(|c| c.get(key.name)).and_then(|v| match v {
        Json::Str(s) | Json::Num(s) => Some(s.as_str()),
        _ => None,
    });
    raw.and_then(|v| validate(key, v).ok()).unwrap_or_else(|| key.default.to_string())
}

/// Checks a value for `set`; returns its normalized form.
fn validate(key: &Key, value: &str) -> Result<String, String> {
    let v = value.trim().to_ascii_lowercase();
    let invalid = || format!("invalid value for {}: {value} (expected {})", key.name, key.kind.describe());
    let number = |s: &str| s.trim().parse::<f64>().ok().filter(|n| n.is_finite());
    match key.kind {
        Kind::Choice(values) => values.contains(&v.as_str()).then_some(v).ok_or_else(invalid),
        Kind::Range(min, max) => number(&v).filter(|n| (min..=max).contains(n)).map(fraction).ok_or_else(invalid),
        Kind::Count(min, max) => v.parse::<u32>().ok().filter(|n| (min..=max).contains(n)).map(|n| n.to_string()).ok_or_else(invalid),
        Kind::Position if v == "auto" => Ok(v),
        Kind::Position => {
            let (x, y) = v.split_once(',').ok_or_else(invalid)?;
            let unit = |s: &str| number(s).filter(|n| (0.0..=1.0).contains(n));
            match (unit(x), unit(y)) {
                (Some(x), Some(y)) => Ok(format!("{},{}", fraction(x), fraction(y))),
                _ => Err(invalid()),
            }
        }
    }
}

/// The JSON a normalized value is stored as.
fn stored(key: &Key, value: &str) -> Json {
    match key.kind {
        Kind::Range(..) | Kind::Count(..) => Json::Num(value.to_string()),
        _ => Json::Str(value.to_string()),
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
    resolve(cfg.as_ref(), key)
}

/// How many sessions the banner shows as rows.
pub fn rows() -> usize {
    get("rows").parse().unwrap_or(crate::items::DEFAULT_ROWS)
}

/// Banner opacity, 0.3..=1.
pub fn opacity() -> f64 {
    get("opacity").parse().unwrap_or(1.0)
}

/// Saved banner position (fractions of the work area), or None for the default.
pub fn position() -> Option<(f64, f64)> {
    let v = get("position");
    let (x, y) = v.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

/// Remembers where the banner was dragged. A settings file that cannot be parsed is
/// left alone (the position is then just not saved).
pub fn save_position(x: f64, y: f64) {
    let Ok(path) = path() else { return };
    let Ok(key) = find("position") else { return };
    let Ok(value) = validate(key, &format!("{},{}", x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))) else { return };
    let Ok(mut cfg) = read_strict(&path) else { return };
    if let Some(v) = cfg.entry(key.name, Json::Null) {
        *v = stored(key, &value);
        let _ = write(&path, &cfg);
    }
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
                println!("    {} [{}]", key.help, key.kind.describe());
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
            *cfg.entry(key.name, Json::Null).ok_or("the config file is not a JSON object")? = stored(key, &value);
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
    fn rows_values() {
        let key = find("rows").unwrap();
        assert_eq!(validate(key, "1").unwrap(), "1");
        assert_eq!(validate(key, " 5 ").unwrap(), "5");
        for bad in ["0", "6", "2.5", "-1", "abc", ""] {
            assert!(validate(key, bad).is_err(), "{bad}");
        }
        assert_eq!(stored(key, "2"), Json::Num("2".into()));
        assert_eq!(resolve(Some(&parse(r#"{"rows": 1}"#).unwrap()), key), "1");
        assert_eq!(resolve(Some(&parse(r#"{"rows": 9}"#).unwrap()), key), "3");
    }

    #[test]
    fn opacity_values() {
        let key = find("opacity").unwrap();
        assert_eq!(validate(key, "0.8").unwrap(), "0.8");
        assert_eq!(validate(key, "1.0").unwrap(), "1");
        assert_eq!(validate(key, ".30").unwrap(), "0.3");
        for bad in ["0.2", "1.1", "abc", "NaN", "inf", ""] {
            assert!(validate(key, bad).is_err(), "{bad}");
        }
        // stored as a number, read back from a number or a string
        assert_eq!(stored(key, "0.8"), Json::Num("0.8".into()));
        assert_eq!(resolve(Some(&parse(r#"{"opacity": 0.5}"#).unwrap()), key), "0.5");
        assert_eq!(resolve(Some(&parse(r#"{"opacity": "0.5"}"#).unwrap()), key), "0.5");
        assert_eq!(resolve(Some(&parse(r#"{"opacity": 0.1}"#).unwrap()), key), "1");
    }

    #[test]
    fn position_values() {
        let key = find("position").unwrap();
        assert_eq!(validate(key, "AUTO").unwrap(), "auto");
        assert_eq!(validate(key, "0.5, 0.25").unwrap(), "0.5,0.25");
        assert_eq!(validate(key, "0.33333,0").unwrap(), "0.333,0");
        for bad in ["0.5", "1.5,0", "0,-0.1", "a,b", "0.5,0.5,0.5"] {
            assert!(validate(key, bad).is_err(), "{bad}");
        }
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
