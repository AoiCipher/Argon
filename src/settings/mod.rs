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
pub(crate) use store::{migrate_settings_if_needed, settings_path_with, settings_path_with_env};

#[cfg(test)]
pub(crate) use store::{
    CameraSettings, CharacterSettings, DebugSettings, GpuSettings, RenderSettings, TrackingSettings,
};

#[cfg(test)]
mod tests;
