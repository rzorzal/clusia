//! `config.toml`: load (with recovery), save, and dotted-key get/set for the CLI.

use std::fs;
use std::io;
use std::path::PathBuf;

use clusia_core::{Config, Paths};

use crate::atomic::{quarantine, write_atomic};
use crate::now_unix;

/// How a state file was obtained.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded<T> {
    /// No file yet: defaults, nothing written.
    Fresh(T),
    /// Parsed and valid.
    Read(T),
    /// The file was unreadable; it was moved to `quarantined` and defaults are in use.
    Recovered {
        value: T,
        quarantined: PathBuf,
        error: String,
    },
}

impl<T> Loaded<T> {
    pub fn into_value(self) -> T {
        match self {
            Loaded::Fresh(v) | Loaded::Read(v) | Loaded::Recovered { value: v, .. } => v,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigKeyError {
    #[error("unknown config key {0:?}")]
    Unknown(String),
    #[error("invalid value for {key}: {message}")]
    Invalid { key: String, message: String },
}

pub fn load_config(paths: &Paths) -> io::Result<Loaded<Config>> {
    let path = paths.config_file();
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Ok(Loaded::Fresh(Config::default()));
        }
        Err(e) => {
            return Err(io::Error::new(
                e.kind(),
                format!("cannot read {}: {e}", path.display()),
            ));
        }
    };
    let parsed = String::from_utf8(bytes)
        .map_err(|e| format!("not valid UTF-8: {e}"))
        .and_then(|text| {
            let mut file = toml::from_str::<toml::Table>(&text).map_err(|e| e.to_string())?;
            migrate_legacy_keys(&mut file);
            let config = toml::Value::Table(file.clone())
                .try_into::<Config>()
                .map_err(|e| e.to_string())?;
            config.validate()?;
            let unknown = unknown_keys(&file, &to_table(&config));
            if !unknown.is_empty() {
                tracing::warn!("ignoring unknown config keys: {}", unknown.join(", "));
            }
            Ok(config)
        });
    match parsed {
        Ok(c) => Ok(Loaded::Read(c)),
        Err(error) => {
            let quarantined = quarantine(&path, now_unix())?;
            tracing::warn!(%error, file = %quarantined.display(), "config.toml was unreadable; using defaults");
            Ok(Loaded::Recovered {
                value: Config::default(),
                quarantined,
                error,
            })
        }
    }
}

/// Moves keys written by older versions to where they live now: `notifications.do_not_disturb`
/// became `notifications.dnd.enabled`, unless the file already has a `dnd` section.
fn migrate_legacy_keys(file: &mut toml::Table) {
    let Some(notifications) = file
        .get_mut("notifications")
        .and_then(toml::Value::as_table_mut)
    else {
        return;
    };
    let Some(legacy) = notifications.remove("do_not_disturb") else {
        return;
    };
    if let toml::Value::Boolean(enabled) = legacy
        && !notifications.contains_key("dnd")
    {
        let mut dnd = toml::Table::new();
        dnd.insert("enabled".into(), toml::Value::Boolean(enabled));
        notifications.insert("dnd".into(), toml::Value::Table(dnd));
    }
}

/// Dotted paths of keys present in `file` but absent from `known` (typos that serde would silently ignore).
pub fn unknown_keys(file: &toml::Table, known: &toml::Table) -> Vec<String> {
    fn walk(file: &toml::Table, known: &toml::Table, prefix: &str, out: &mut Vec<String>) {
        for (key, value) in file {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            match known.get(key) {
                None => out.push(path),
                Some(toml::Value::Table(known_sub)) => {
                    if let toml::Value::Table(sub) = value {
                        walk(sub, known_sub, &path, out);
                    }
                }
                Some(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(file, known, "", &mut out);
    out
}

pub fn save_config(paths: &Paths, cfg: &Config) -> io::Result<()> {
    let text = toml::to_string_pretty(cfg).map_err(io::Error::other)?;
    write_atomic(&paths.config_file(), text.as_bytes())
}

fn to_table(cfg: &Config) -> toml::Table {
    match toml::Value::try_from(cfg) {
        Ok(toml::Value::Table(t)) => t,
        other => unreachable!("Config always serializes to a TOML table, got {other:?}"),
    }
}

fn lookup<'a>(table: &'a toml::Table, key: &str) -> Option<&'a toml::Value> {
    let mut parts = key.split('.');
    let mut current = table.get(parts.next()?)?;
    for part in parts {
        current = current.as_table()?.get(part)?;
    }
    Some(current)
}

fn render(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => s.clone(),
        toml::Value::Table(t) => toml::to_string_pretty(t).unwrap_or_default(),
        other => other.to_string(),
    }
}

pub fn get_value(cfg: &Config, key: &str) -> Result<String, ConfigKeyError> {
    let table = to_table(cfg);
    lookup(&table, key)
        .map(render)
        .ok_or_else(|| ConfigKeyError::Unknown(key.to_string()))
}

fn parse_like(current: &toml::Value, raw: &str) -> toml::Value {
    if current.is_str() {
        return toml::Value::String(raw.to_string());
    }
    toml::from_str::<toml::Table>(&format!("v = {raw}"))
        .ok()
        .and_then(|mut t| t.remove("v"))
        .or_else(|| {
            // JSON is not TOML (`{"a": 1}`), and the window sends lists of records as JSON.
            serde_json::from_str::<serde_json::Value>(raw)
                .ok()
                .and_then(|json| toml::Value::try_from(json).ok())
        })
        .unwrap_or_else(|| toml::Value::String(raw.to_string()))
}

pub fn set_value(cfg: &Config, key: &str, raw: &str) -> Result<Config, ConfigKeyError> {
    let unknown = || ConfigKeyError::Unknown(key.to_string());
    let invalid = |message: String| ConfigKeyError::Invalid {
        key: key.to_string(),
        message,
    };

    let mut table = to_table(cfg);
    let (section, leaf) = key.rsplit_once('.').unwrap_or(("", key));
    let parent: &mut toml::Table = if section.is_empty() {
        &mut table
    } else {
        let mut current = &mut table;
        for part in section.split('.') {
            current = current
                .get_mut(part)
                .and_then(toml::Value::as_table_mut)
                .ok_or_else(unknown)?;
        }
        current
    };
    let existing = parent.get(leaf).ok_or_else(unknown)?;
    if existing.is_table() {
        return Err(invalid("is a section; set one of its keys instead".into()));
    }
    let value = parse_like(existing, raw);
    parent.insert(leaf.to_string(), value);

    let mut updated: Config = toml::Value::Table(table)
        .try_into()
        .map_err(|e: toml::de::Error| invalid(e.to_string()))?;
    // One program path and one name cannot serve two harnesses: a new kind starts from its own
    // default.
    if key == "harness.kind" && updated.harness.kind != cfg.harness.kind {
        updated.harness.program = None;
        updated.harness.custom_name = String::new();
    }
    updated.validate().map_err(invalid)?;
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clusia_core::config::{Dnd, EventKind, OnOpen, SoundId, Theme, Weekday};

    #[test]
    fn recent_emoji_are_set_as_a_list() {
        let c = Config::default();
        let set = set_value(&c, "composer.recent_emoji", r#"["🐢","🚀"]"#).unwrap();
        assert_eq!(set.composer.recent_emoji, ["🐢", "🚀"]);
        assert_eq!(
            get_value(&set, "composer.recent_emoji").as_deref(),
            Ok(r#"["🐢", "🚀"]"#)
        );
        let many = format!("[{}]", vec![r#""x""#; 17].join(","));
        assert!(set_value(&c, "composer.recent_emoji", &many).is_err());
    }

    fn paths() -> (tempfile::TempDir, Paths) {
        let dir = tempfile::tempdir().unwrap();
        let p = Paths::new(dir.path());
        (dir, p)
    }

    #[test]
    fn text_font_and_size_are_set_by_key() {
        let c = Config::default();
        assert_eq!(get_value(&c, "appearance.text_font").unwrap(), "Inter");
        assert_eq!(get_value(&c, "appearance.text_size").unwrap(), "medium");
        let c = set_value(&c, "appearance.text_font", "Helvetica Neue").unwrap();
        assert_eq!(c.appearance.text_font, "Helvetica Neue");
        let c = set_value(&c, "appearance.text_size", "large").unwrap();
        assert_eq!(get_value(&c, "appearance.text_size").unwrap(), "large");
        assert!(set_value(&c, "appearance.text_size", "huge").is_err());
        assert!(set_value(&c, "appearance.text_font", " ").is_err());
    }

    #[test]
    fn new_appearance_and_list_keys_round_trip() {
        let c = Config::default();
        assert_eq!(get_value(&c, "appearance.code_size").unwrap(), "13");
        let c = set_value(&c, "appearance.code_size", "16").unwrap();
        assert_eq!(c.appearance.code_size, 16);
        assert!(set_value(&c, "appearance.code_size", "15").is_err());
        let c = set_value(&c, "appearance.density", "compact").unwrap();
        assert_eq!(get_value(&c, "appearance.density").unwrap(), "compact");
        assert!(set_value(&c, "appearance.diff_view", "sideways").is_err());
        let c = set_value(&c, "lists.mine_sort", "oldest").unwrap();
        assert_eq!(get_value(&c, "lists.mine_sort").unwrap(), "oldest");
    }

    #[test]
    fn missing_file_gives_fresh_defaults_without_writing() {
        let (_d, p) = paths();
        assert_eq!(load_config(&p).unwrap(), Loaded::Fresh(Config::default()));
        assert!(!p.config_file().exists());
    }

    #[test]
    fn save_then_load_round_trips() {
        let (_d, p) = paths();
        let mut c = Config::default();
        c.github.poll_interval_secs = 120;
        save_config(&p, &c).unwrap();
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));
    }

    #[test]
    fn the_check_settings_round_trip_through_the_file() {
        let (_d, p) = paths();
        let mut c = Config::default();
        c.harness.check_security = false;
        c.harness.check_timeout_secs = 900;
        c.harness.audit_areas.push(clusia_core::AuditArea {
            id: "api".into(),
            name: "Public API".into(),
            instruction: "Breaking changes.\nRenamed items.".into(),
            enabled: false,
            builtin: false,
        });
        save_config(&p, &c).unwrap();
        let text = fs::read_to_string(p.config_file()).unwrap();
        assert!(text.contains("[[harness.audit_areas]]"), "{text}");
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));
    }

    #[test]
    fn the_revalidation_settings_round_trip_through_the_file() {
        let (_d, p) = paths();
        let mut c = Config::default();
        c.harness.revalidate = false;
        c.harness.revalidate_quiet_secs = 600;
        save_config(&p, &c).unwrap();
        let text = fs::read_to_string(p.config_file()).unwrap();
        assert!(text.contains("revalidate = false"), "{text}");
        assert!(text.contains("revalidate_quiet_secs = 600"), "{text}");
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));
    }

    #[test]
    fn the_revalidation_keys_are_read_and_set_by_name() {
        let c = Config::default();
        assert_eq!(get_value(&c, "harness.revalidate").unwrap(), "true");
        assert_eq!(
            get_value(&c, "harness.revalidate_quiet_secs").unwrap(),
            "300"
        );
        let c = set_value(&c, "harness.revalidate", "false").unwrap();
        assert!(!c.harness.revalidate);
        let c = set_value(&c, "harness.revalidate_quiet_secs", "120").unwrap();
        assert_eq!(c.harness.revalidate_quiet_secs, 120);
        assert!(set_value(&c, "harness.revalidate_quiet_secs", "59").is_err());
        assert!(set_value(&c, "harness.revalidate_quiet_secs", "3601").is_err());
    }

    #[test]
    fn faster_generation_round_trips_and_an_old_file_without_it_gets_it_on() {
        let (_d, p) = paths();
        fs::create_dir_all(p.config_file().parent().unwrap()).unwrap();
        fs::write(p.config_file(), "[harness]\nstory = false\n").unwrap();
        let Loaded::Read(old) = load_config(&p).unwrap() else {
            panic!("the old file is read");
        };
        assert!(old.harness.fast_generation && !old.harness.story);
        let c = set_value(&old, "harness.fast_generation", "false").unwrap();
        save_config(&p, &c).unwrap();
        let text = fs::read_to_string(p.config_file()).unwrap();
        assert!(text.contains("fast_generation = false"), "{text}");
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));
    }

    #[test]
    fn the_diagrams_setting_round_trips_and_is_read_and_set_by_name() {
        let (_d, p) = paths();
        let c = Config::default();
        assert_eq!(get_value(&c, "harness.diagrams").unwrap(), "false");
        let c = set_value(&c, "harness.diagrams", "true").unwrap();
        assert!(c.harness.diagrams);
        save_config(&p, &c).unwrap();
        let text = fs::read_to_string(p.config_file()).unwrap();
        assert!(text.contains("diagrams = true"), "{text}");
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));
    }

    #[test]
    fn the_check_keys_are_read_and_set_by_name() {
        let c = Config::default();
        assert_eq!(get_value(&c, "harness.check_security").unwrap(), "true");
        let c = set_value(&c, "harness.audit", "false").unwrap();
        assert!(!c.harness.audit);
        let c = set_value(&c, "harness.check_timeout_secs", "300").unwrap();
        assert_eq!(c.harness.check_timeout_secs, 300);
        assert!(set_value(&c, "harness.check_timeout_secs", "59").is_err());
        let inline = |areas: &[clusia_core::AuditArea]| -> String {
            let items: Vec<String> = areas
                .iter()
                .map(|a| {
                    format!(
                        r#"{{id="{}",name="{}",instruction="{}",enabled={},builtin={}}}"#,
                        a.id, a.name, a.instruction, a.enabled, a.builtin
                    )
                })
                .collect();
            format!("[{}]", items.join(","))
        };
        let mut areas = clusia_core::checks::default_areas();
        areas.push(clusia_core::AuditArea {
            id: "api".into(),
            name: "Public API".into(),
            instruction: "Breaking changes.".into(),
            enabled: true,
            builtin: false,
        });
        let c = set_value(&c, "harness.audit_areas", &inline(&areas)).unwrap();
        assert_eq!(c.harness.audit_areas.len(), 7);
        assert_eq!(c.harness.audit_areas[6].id, "api");
        areas[6].name = String::new();
        assert!(set_value(&c, "harness.audit_areas", &inline(&areas)).is_err());
        let mut fewer = clusia_core::checks::default_areas();
        fewer.retain(|a| a.id != "tests");
        let refused = set_value(&c, "harness.audit_areas", &inline(&fewer)).unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("built-in area tests cannot be removed"),
            "{refused}"
        );
    }

    #[test]
    fn partial_file_fills_defaults() {
        let (_d, p) = paths();
        fs::create_dir_all(p.root()).unwrap();
        fs::write(p.config_file(), "[appearance]\ntheme = \"dark\"\n").unwrap();
        let c = load_config(&p).unwrap().into_value();
        assert_eq!(c.appearance.theme, Theme::Dark);
        assert_eq!(c.github.poll_interval_secs, 60);
    }

    #[test]
    fn corrupt_file_is_quarantined() {
        let (_d, p) = paths();
        fs::create_dir_all(p.root()).unwrap();
        fs::write(p.config_file(), "[github\nhost = ").unwrap();
        match load_config(&p).unwrap() {
            Loaded::Recovered {
                value,
                quarantined,
                error,
            } => {
                assert_eq!(value, Config::default());
                assert!(
                    quarantined
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("config.toml.corrupt-")
                );
                assert!(quarantined.exists());
                assert!(!error.is_empty());
            }
            other => panic!("expected Recovered, got {other:?}"),
        }
        assert!(!p.config_file().exists());
    }

    #[test]
    fn non_utf8_file_is_quarantined() {
        let (_d, p) = paths();
        fs::create_dir_all(p.root()).unwrap();
        fs::write(
            p.config_file(),
            b"[editor]\ncustom_command = \"\xe9 {path}\"\n",
        )
        .unwrap();
        match load_config(&p).unwrap() {
            Loaded::Recovered { quarantined, .. } => {
                assert!(
                    quarantined
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("config.toml.corrupt-")
                );
            }
            other => panic!("expected Recovered, got {other:?}"),
        }
        assert!(!p.config_file().exists());
    }

    #[test]
    fn unreadable_path_error_names_the_file() {
        let (_d, p) = paths();
        fs::create_dir_all(p.config_file()).unwrap();
        let err = load_config(&p).unwrap_err();
        assert!(err.to_string().contains("config.toml"), "{err}");
    }

    #[test]
    fn unknown_keys_are_reported_with_dotted_paths() {
        let file: toml::Table =
            toml::from_str("[github]\npoll_intervall_secs = 5\nhost = \"x\"\n").unwrap();
        let known = to_table(&Config::default());
        assert_eq!(
            unknown_keys(&file, &known),
            vec!["github.poll_intervall_secs".to_string()]
        );
        assert!(unknown_keys(&known, &known).is_empty());
    }

    #[test]
    fn invalid_value_in_file_is_quarantined() {
        let (_d, p) = paths();
        fs::create_dir_all(p.root()).unwrap();
        fs::write(p.config_file(), "[github]\npoll_interval_secs = 1\n").unwrap();
        assert!(matches!(load_config(&p).unwrap(), Loaded::Recovered { .. }));
    }

    #[test]
    fn get_value_renders_scalars() {
        let c = Config::default();
        assert_eq!(get_value(&c, "github.poll_interval_secs").unwrap(), "60");
        assert_eq!(get_value(&c, "github.host").unwrap(), "github.com");
        assert_eq!(get_value(&c, "appearance.theme").unwrap(), "system");
        assert_eq!(get_value(&c, "notifications.dnd.enabled").unwrap(), "false");
        assert_eq!(get_value(&c, "notifications.dnd.from").unwrap(), "19:00");
        assert_eq!(get_value(&c, "notifications.sound").unwrap(), "leaf");
        assert_eq!(get_value(&c, "general.start_at_login").unwrap(), "true");
        assert_eq!(
            get_value(&c, "notifications.events.mentioned.sound").unwrap(),
            "true"
        );
        assert!(
            get_value(&c, "repositories.roots")
                .unwrap()
                .contains("~/Repos")
        );
        assert!(
            get_value(&c, "github")
                .unwrap()
                .contains("poll_interval_secs = 60")
        );
    }

    #[test]
    fn get_value_unknown_key() {
        let c = Config::default();
        assert_eq!(
            get_value(&c, "github.nope"),
            Err(ConfigKeyError::Unknown("github.nope".into()))
        );
        assert!(matches!(get_value(&c, ""), Err(ConfigKeyError::Unknown(_))));
    }

    #[test]
    fn set_value_parses_by_existing_type() {
        let c = Config::default();
        let c2 = set_value(&c, "github.poll_interval_secs", "120").unwrap();
        assert_eq!(c2.github.poll_interval_secs, 120);
        assert_eq!(c.github.poll_interval_secs, 60, "input is not mutated");
        assert_eq!(
            set_value(&c, "appearance.theme", "dark")
                .unwrap()
                .appearance
                .theme,
            Theme::Dark
        );
        assert_eq!(
            set_value(&c, "github.host", "123").unwrap().github.host,
            "123"
        );
        assert!(
            set_value(&c, "notifications.dnd.enabled", "true")
                .unwrap()
                .notifications
                .dnd
                .enabled
        );
        assert_eq!(
            set_value(&c, "repositories.roots", r#"["~/a"]"#)
                .unwrap()
                .repositories
                .roots,
            vec!["~/a"]
        );
    }

    #[test]
    fn the_media_toggle_is_settable_and_readable() {
        let c = Config::default();
        assert_eq!(
            get_value(&c, "media.load_external_images").unwrap(),
            "false"
        );
        let on = set_value(&c, "media.load_external_images", "true").unwrap();
        assert!(on.media.load_external_images);
        assert_eq!(
            get_value(&on, "media.load_external_images").unwrap(),
            "true"
        );
        assert!(matches!(
            set_value(&c, "media.load_external_images", "maybe"),
            Err(ConfigKeyError::Invalid { .. })
        ));
    }

    #[test]
    fn set_value_rejects_wrong_types_and_rule_violations() {
        let c = Config::default();
        assert!(matches!(
            set_value(&c, "github.poll_interval_secs", "abc"),
            Err(ConfigKeyError::Invalid { .. })
        ));
        assert!(matches!(
            set_value(&c, "github.poll_interval_secs", "5"),
            Err(ConfigKeyError::Invalid { .. })
        ));
        assert!(matches!(
            set_value(&c, "appearance.theme", "purple"),
            Err(ConfigKeyError::Invalid { .. })
        ));
        assert!(matches!(
            set_value(&c, "github", "x"),
            Err(ConfigKeyError::Invalid { .. })
        ));
        assert_eq!(
            set_value(&c, "nope.x", "1"),
            Err(ConfigKeyError::Unknown("nope.x".into()))
        );
    }

    #[test]
    fn list_preferences_round_trip_through_keys() {
        let c = Config::default();
        let c = set_value(&c, "lists.assigned_sort", "repository").unwrap();
        assert_eq!(get_value(&c, "lists.assigned_sort").unwrap(), "repository");
        let c = set_value(&c, "lists.filter", "auth refresh").unwrap();
        assert_eq!(get_value(&c, "lists.filter").unwrap(), "auth refresh");
        assert!(set_value(&c, "lists.saved_sort", "sideways").is_err());
        assert!(set_value(&c, "lists.repository", "nope").is_err());
    }

    #[test]
    fn notification_settings_are_set_leaf_by_leaf() {
        let c = Config::default();
        let c = set_value(&c, "notifications.events.checks_failed.macos", "true").unwrap();
        assert!(c.notifications.route(EventKind::ChecksFailed).macos);
        assert!(!c.notifications.route(EventKind::ChecksFailed).sound);
        let c = set_value(&c, "notifications.sound", "chime").unwrap();
        assert_eq!(c.notifications.sound, SoundId::Chime);
        assert!(set_value(&c, "notifications.sound", "bell").is_err());
        let c = set_value(&c, "notifications.dnd.from", "22:30").unwrap();
        assert_eq!(c.notifications.dnd.from.to_string(), "22:30");
        assert!(set_value(&c, "notifications.dnd.to", "25:00").is_err());
        let c = set_value(&c, "notifications.dnd.days", r#"["sat","sun"]"#).unwrap();
        assert_eq!(
            c.notifications.dnd.days.iter().copied().collect::<Vec<_>>(),
            [Weekday::Sat, Weekday::Sun]
        );
        assert!(set_value(&c, "notifications.dnd.days", r#"["funday"]"#).is_err());
        let c = set_value(&c, "notifications.follow_focus", "false").unwrap();
        assert!(!c.notifications.follow_focus);
        let c = set_value(&c, "general.start_at_login", "false").unwrap();
        assert!(!c.general.start_at_login);
        assert!(matches!(
            set_value(&c, "notifications.events.nope.tray", "true"),
            Err(ConfigKeyError::Unknown(_))
        ));
        assert!(matches!(
            set_value(&c, "notifications.events", "1"),
            Err(ConfigKeyError::Invalid { .. })
        ));
    }

    #[test]
    fn saved_notification_settings_round_trip() {
        let (_d, p) = paths();
        let mut c = Config::default();
        c.notifications.dnd.enabled = true;
        c.notifications.sound = SoundId::Drop;
        c.notifications
            .events
            .get_mut(&EventKind::Mentioned)
            .unwrap()
            .sound = false;
        save_config(&p, &c).unwrap();
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));
    }

    #[test]
    fn the_old_do_not_disturb_switch_becomes_dnd_enabled() {
        let (_d, p) = paths();
        fs::create_dir_all(p.root()).unwrap();
        fs::write(p.config_file(), "[notifications]\ndo_not_disturb = true\n").unwrap();
        let loaded = load_config(&p).unwrap();
        assert!(matches!(loaded, Loaded::Read(_)), "not a recovery");
        let n = loaded.into_value().notifications;
        assert!(n.dnd.enabled);
        assert_eq!(n.dnd.from, Dnd::default().from, "the rest keeps defaults");

        fs::write(p.config_file(), "[notifications]\ndo_not_disturb = false\n").unwrap();
        assert!(
            !load_config(&p)
                .unwrap()
                .into_value()
                .notifications
                .dnd
                .enabled
        );

        fs::write(
            p.config_file(),
            "[notifications]\ndo_not_disturb = true\n[notifications.dnd]\nfrom = \"20:00\"\n",
        )
        .unwrap();
        let n = load_config(&p).unwrap().into_value().notifications;
        assert!(!n.dnd.enabled, "an explicit dnd section wins");
        assert_eq!(n.dnd.from.to_string(), "20:00");
    }

    #[test]
    fn a_bad_time_in_the_file_is_recovered() {
        let (_d, p) = paths();
        fs::create_dir_all(p.root()).unwrap();
        fs::write(p.config_file(), "[notifications.dnd]\nfrom = \"late\"\n").unwrap();
        assert!(matches!(load_config(&p).unwrap(), Loaded::Recovered { .. }));
    }

    #[test]
    fn harness_keys_are_read_and_set_by_name() {
        let c = Config::default();
        assert_eq!(get_value(&c, "harness.kind").unwrap(), "claude-code");
        assert_eq!(get_value(&c, "harness.program").unwrap(), "");
        assert_eq!(get_value(&c, "harness.extra_args").unwrap(), "");
        assert_eq!(get_value(&c, "harness.on_open").unwrap(), "summarize");
        assert_eq!(
            get_value(&c, "harness.use_cli_permissions").unwrap(),
            "true"
        );
        assert_eq!(get_value(&c, "harness.turn_timeout_secs").unwrap(), "600");

        let c = set_value(&c, "harness.program", "/opt/bin/claude").unwrap();
        assert_eq!(c.harness.program.as_deref(), Some("/opt/bin/claude"));
        let c = set_value(&c, "harness.program", "").unwrap();
        assert_eq!(c.harness.program, None, "an empty value goes back to PATH");
        let c = set_value(&c, "harness.extra_args", "--model opus").unwrap();
        assert_eq!(c.harness.extra_args, "--model opus");
        let c = set_value(&c, "harness.on_open", "wait").unwrap();
        assert_eq!(c.harness.on_open, OnOpen::Wait);
        let c = set_value(&c, "harness.use_cli_permissions", "false").unwrap();
        assert!(!c.harness.use_cli_permissions);
        let c = set_value(&c, "harness.turn_timeout_secs", "120").unwrap();
        assert_eq!(c.harness.turn_timeout_secs, 120);
    }

    #[test]
    fn permission_keys_are_read_and_set_by_name() {
        let c = Config::default();
        assert_eq!(get_value(&c, "harness.sandbox").unwrap(), "true");
        assert_eq!(
            get_value(&c, "harness.permission_timeout_secs").unwrap(),
            "120"
        );
        let c = set_value(&c, "harness.sandbox", "false").unwrap();
        assert!(!c.harness.sandbox);
        let c = set_value(&c, "harness.permission_timeout_secs", "300").unwrap();
        assert_eq!(c.harness.permission_timeout_secs, 300);
        for (key, value) in [
            ("harness.permission_timeout_secs", "29"),
            ("harness.permission_timeout_secs", "601"),
            ("harness.permission_timeout_secs", "soon"),
            ("harness.sandbox", "maybe"),
        ] {
            assert!(
                matches!(
                    set_value(&c, key, value),
                    Err(ConfigKeyError::Invalid { .. })
                ),
                "{key}={value}"
            );
        }
    }

    #[test]
    fn harness_values_are_validated() {
        let c = Config::default();
        for (key, value) in [
            ("harness.turn_timeout_secs", "59"),
            ("harness.turn_timeout_secs", "3601"),
            ("harness.turn_timeout_secs", "soon"),
            ("harness.on_open", "sometimes"),
            ("harness.kind", "gemini"),
            ("harness.extra_args", "--x 'open"),
            ("harness.extra_args", "--dangerously-skip-permissions"),
            ("harness.use_cli_permissions", "maybe"),
        ] {
            assert!(
                matches!(
                    set_value(&c, key, value),
                    Err(ConfigKeyError::Invalid { .. })
                ),
                "{key}={value}"
            );
        }
        assert!(matches!(
            set_value(&c, "harness.nope", "1"),
            Err(ConfigKeyError::Unknown(_))
        ));
    }

    #[test]
    fn the_harness_kind_can_be_codex() {
        let c = Config::default();
        let set = set_value(&c, "harness.kind", "codex").unwrap();
        assert_eq!(set.harness.kind, clusia_core::config::HarnessKind::Codex);
        assert_eq!(get_value(&set, "harness.kind").unwrap(), "codex");
        let back = set_value(&set, "harness.kind", "claude-code").unwrap();
        assert_eq!(
            back.harness.kind,
            clusia_core::config::HarnessKind::ClaudeCode
        );
        // Extra arguments are checked against the harness in use.
        let with_flag = set_value(&c, "harness.extra_args", "--sandbox read-only").unwrap();
        assert!(matches!(
            set_value(&with_flag, "harness.kind", "codex"),
            Err(ConfigKeyError::Invalid { .. })
        ));
    }

    #[test]
    fn a_new_harness_kind_clears_the_custom_name_and_custom_to_custom_keeps_it() {
        let c = set_value(&Config::default(), "harness.kind", "custom").unwrap();
        assert_eq!(c.harness.kind, clusia_core::config::HarnessKind::Custom);
        assert_eq!(get_value(&c, "harness.custom_name").unwrap(), "");
        let c = set_value(&c, "harness.program", "/opt/bin/echo.py").unwrap();
        let c = set_value(&c, "harness.custom_name", "Echo").unwrap();
        assert_eq!(c.harness.custom_name, "Echo");
        let same = set_value(&c, "harness.kind", "custom").unwrap();
        assert_eq!(same.harness.program.as_deref(), Some("/opt/bin/echo.py"));
        assert_eq!(same.harness.custom_name, "Echo");
        let codex = set_value(&c, "harness.kind", "codex").unwrap();
        assert_eq!(codex.harness.program, None);
        assert_eq!(codex.harness.custom_name, "");
        let long = "x".repeat(41);
        assert!(matches!(
            set_value(&c, "harness.custom_name", &long),
            Err(ConfigKeyError::Invalid { .. })
        ));
    }

    #[test]
    fn a_new_harness_kind_clears_the_program_of_the_old_one() {
        let c = set_value(
            &Config::default(),
            "harness.program",
            "/opt/homebrew/bin/claude",
        )
        .unwrap();
        assert_eq!(
            c.harness.program.as_deref(),
            Some("/opt/homebrew/bin/claude")
        );
        let codex = set_value(&c, "harness.kind", "codex").unwrap();
        assert_eq!(codex.harness.program, None, "{codex:?}");
        let mine = set_value(&codex, "harness.program", "/opt/bin/codex").unwrap();
        let same = set_value(&mine, "harness.kind", "codex").unwrap();
        assert_eq!(
            same.harness.program.as_deref(),
            Some("/opt/bin/codex"),
            "the same kind keeps its program"
        );
        let back = set_value(&mine, "harness.kind", "claude-code").unwrap();
        assert_eq!(back.harness.program, None);
        // Other keys leave it alone.
        let other = set_value(&mine, "harness.on_open", "wait").unwrap();
        assert_eq!(other.harness.program.as_deref(), Some("/opt/bin/codex"));
    }

    #[test]
    fn harness_section_survives_save_and_load() {
        let (_d, p) = paths();
        let mut c = Config::default();
        c.harness.program = Some("/opt/bin/claude".into());
        c.harness.on_open = OnOpen::Wait;
        save_config(&p, &c).unwrap();
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));
        let defaults = Config::default();
        save_config(&p, &defaults).unwrap();
        let text = fs::read_to_string(p.config_file()).unwrap();
        assert!(text.contains("program = \"\""), "{text}");
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(defaults));
    }

    #[test]
    fn audit_areas_are_set_from_json_or_toml() {
        use clusia_core::checks::default_areas;
        let c = Config::default();
        let mut areas = default_areas();
        areas.push(clusia_core::checks::AuditArea {
            id: "migrations".into(),
            name: "Migrations".into(),
            instruction: "Check every migration can be undone.".into(),
            enabled: true,
            builtin: false,
        });
        let json = serde_json::to_string(&areas).unwrap();
        let set = set_value(&c, "harness.audit_areas", &json).unwrap();
        assert_eq!(set.harness.audit_areas.len(), 7);
        assert_eq!(set.harness.audit_areas[6].id, "migrations");
        let mut off = default_areas();
        off[5].enabled = false;
        let toml: Vec<String> = off
            .iter()
            .map(|a| {
                format!(
                    r#"{{id="{}",name="{}",instruction="{}",enabled={},builtin=true}}"#,
                    a.id, a.name, a.instruction, a.enabled
                )
            })
            .collect();
        let set = set_value(&c, "harness.audit_areas", &format!("[{}]", toml.join(","))).unwrap();
        assert!(!set.harness.audit_areas[5].enabled);
        let mut blank = default_areas();
        blank.push(clusia_core::checks::AuditArea {
            id: "x".into(),
            name: String::new(),
            instruction: "i".into(),
            enabled: true,
            builtin: false,
        });
        let error = set_value(
            &c,
            "harness.audit_areas",
            &serde_json::to_string(&blank).unwrap(),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("the name is empty"), "{error}");
        let without_docs = serde_json::to_string(&default_areas()[..5]).unwrap();
        assert!(
            set_value(&c, "harness.audit_areas", &without_docs).is_err(),
            "a built-in area can be switched off but not dropped"
        );
        assert!(set_value(&c, "harness.audit_areas", "not a list").is_err());
        let set = set_value(&c, "harness.check_timeout_secs", "300").unwrap();
        assert_eq!(set.harness.check_timeout_secs, 300);
        assert!(set_value(&c, "harness.check_timeout_secs", "30").is_err());
    }

    #[test]
    fn the_diff_depth_and_the_story_switch_are_read_and_set_by_name() {
        let c = Config::default();
        assert_eq!(get_value(&c, "diff.calls_depth").unwrap(), "3");
        assert_eq!(get_value(&c, "harness.story").unwrap(), "true");
        let c = set_value(&c, "diff.calls_depth", "5").unwrap();
        assert_eq!(c.diff.calls_depth, 5);
        let c = set_value(&c, "harness.story", "false").unwrap();
        assert!(!c.harness.story);
        assert_eq!(get_value(&c, "harness.fast_generation").unwrap(), "true");
        let c = set_value(&c, "harness.fast_generation", "false").unwrap();
        assert!(!c.harness.fast_generation);
        assert!(set_value(&c, "diff.calls_depth", "6").is_err());
        assert!(set_value(&c, "diff.calls_depth", "0").is_err());
        let c = set_value(&c, "appearance.diff_view", "story").unwrap();
        assert_eq!(c.appearance.diff_view, clusia_core::DiffView::Story);
    }

    #[test]
    fn the_tests_settings_round_trip_and_are_read_and_set_by_name() {
        let (_d, p) = paths();
        let mut c = Config::default();
        c.tests.runner = clusia_core::tests::RunnerChoice::Local;
        c.tests.memory_mb = 8192;
        save_config(&p, &c).unwrap();
        let text = fs::read_to_string(p.config_file()).unwrap();
        assert!(text.contains("[tests]"), "{text}");
        assert!(text.contains("runner = \"local\""), "{text}");
        assert!(text.contains("memory_mb = 8192"), "{text}");
        assert_eq!(load_config(&p).unwrap(), Loaded::Read(c));

        let c = Config::default();
        assert_eq!(get_value(&c, "tests.runner").unwrap(), "auto");
        assert_eq!(get_value(&c, "tests.cpus").unwrap(), "0");
        assert_eq!(get_value(&c, "tests.memory_mb").unwrap(), "4096");
        assert_eq!(get_value(&c, "tests.run_timeout_secs").unwrap(), "1800");
        assert_eq!(get_value(&c, "tests.parallel_runs").unwrap(), "1");
        let c = set_value(&c, "tests.runner", "container").unwrap();
        assert_eq!(c.tests.runner, clusia_core::tests::RunnerChoice::Container);
        let c = set_value(&c, "tests.parallel_runs", "3").unwrap();
        assert_eq!(c.tests.parallel_runs, 3);
        assert!(set_value(&c, "tests.runner", "podman").is_err());
        assert!(set_value(&c, "tests.memory_mb", "3").is_err());
        assert!(set_value(&c, "tests.parallel_runs", "5").is_err());
    }
}
