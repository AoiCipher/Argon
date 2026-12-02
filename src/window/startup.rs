use std::error::Error;

use crate::settings::LastCamera;
use crate::ui::DeviceList;

pub(super) fn startup_model_path(
    path: Option<&str>,
    exists: bool,
) -> Result<Option<&str>, Box<dyn Error>> {
    let Some(path) = path.filter(|path| !path.is_empty()) else {
        return Ok(None);
    };
    if !exists {
        return Err(format!("model '{path}' not found").into());
    }
    Ok(Some(path))
}

/// Dropdown position of the camera saved in settings.toml, if it is still in
/// the indexed list and its name still matches. Name evidence prevents picking
/// a different camera that merely reused the same index.
pub(super) fn preselect_saved(saved: &LastCamera, devices: &DeviceList) -> Option<usize> {
    let index = saved.index?;
    let name_ok = saved
        .name
        .as_ref()
        .is_none_or(|name| devices.name_of(index).as_deref() == Some(name.as_str()));
    if name_ok {
        devices.position(index)
    } else {
        None
    }
}

pub(super) fn selected_device_index(devices: &DeviceList, position: Option<usize>) -> Option<u32> {
    position.and_then(|position| devices.indexes.get(position).copied())
}
