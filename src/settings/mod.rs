mod file;
mod keybinds;
mod startup;
mod store;

pub(crate) use file::SessionFile;
pub(crate) use keybinds::{Keybind, KeybindStore, key_id};
pub(crate) use startup::{StartupDecision, startup_decision};
pub(crate) use store::{
    FilterSettings, LastCamera, Settings, SettingsStore, factory_reset, load_at_startup,
    settings_path,
};

#[cfg(test)]
pub(crate) use store::{
    copy_if_missing, legacy_settings_path, migrate_if_needed, migrate_once, migrate_settings,
    migrate_settings_file, migrate_settings_if_needed, settings_dir, settings_dir_for,
    settings_path_for, settings_path_for_env, settings_path_on, settings_path_with,
    settings_path_with_env,
};

#[cfg(test)]
pub(crate) use store::{
    CameraSettings, CharacterSettings, DebugSettings, GpuSettings, TrackingSettings,
};

#[cfg(test)]
mod tests;
