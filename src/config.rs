//! `Modloader/config/multi_joint.json` - the two engine edits this mod can make.
//!
//! Both default to `true`, because they are what the mod exists for.
//! Setting both to `false` leaves the shell absolutely untouched.

use serde::{Deserialize, Serialize};

pub(crate) const PATH: &str = "Modloader/config/multi_joint.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    /// Lift the "a body already has a mounted slot of this kind" rejection, so every free slot a
    /// block has can hold its own gimballed part.
    pub multiple_joint_slots: bool,
    /// Count every attached part as connected to the power grid, so a second gimballed part (or a
    /// generator outside a ferma) is supplied even when the slot walk misses it.
    pub power_ignores_slot_path: bool,
    pub verbose_logging: bool,
    /// Keys the mod does not know (removed switch or typo), named in the log instead of ignored.
    #[serde(flatten)]
    pub unknown: std::collections::HashMap<String, serde_json::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            multiple_joint_slots: true,
            power_ignores_slot_path: true,
            verbose_logging: false,
            unknown: Default::default(),
        }
    }
}

pub(crate) fn load() -> Config {
    match std::fs::read_to_string(PATH) {
        Ok(text) => {
            let text = text.trim_start_matches('\u{feff}');
            serde_json::from_str(text).unwrap_or_else(|error| {
                log::error!("hf_multi_joint: bad {PATH}: {error}; using defaults");
                Config::default()
            })
        }
        Err(_) => {
            let config = Config::default();
            if let Ok(text) = serde_json::to_string_pretty(&config) {
                let _ = std::fs::write(PATH, text);
            }
            config
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_fixes_default_on() {
        let config = Config::default();
        assert!(config.multiple_joint_slots);
        assert!(config.power_ignores_slot_path);
        assert!(!config.verbose_logging);
        assert!(config.unknown.is_empty());
    }

    #[test]
    fn partial_json_keeps_the_other_default() {
        let config: Config =
            serde_json::from_str(r#"{ "multiple_joint_slots": false }"#).expect("parses");
        assert!(!config.multiple_joint_slots);
        assert!(config.power_ignores_slot_path);
    }

    #[test]
    fn shipped_config_parses_and_turns_both_on() {
        let config: Config =
            serde_json::from_str(include_str!("../release/Modloader/config/multi_joint.json"))
                .expect("the shipped config parses");
        assert!(config.multiple_joint_slots);
        assert!(config.power_ignores_slot_path);
        assert!(config.unknown.is_empty());
    }
}
