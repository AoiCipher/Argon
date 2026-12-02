use ort::session::Session;
use ort::value::{TensorElementType, ValueType};

#[cfg(test)]
pub(crate) fn fixture_message(message: String) -> bool {
    crate::diag!("SKIPPED: {message}");
    false
}

#[cfg(test)]
pub(crate) fn fixture_present(path: &std::path::Path) -> bool {
    path.is_file() || fixture_message(format!("{} missing", path.display()))
}

/// A single concrete f32 NCHW RGB input; H and W must be known at load time.
pub(super) fn input_hw(session: &Session) -> Result<(u32, u32), String> {
    let inputs = session.inputs();
    if inputs.len() != 1 {
        return Err(format!("expected one input, found {}", inputs.len()));
    }
    let ValueType::Tensor { ty, shape, .. } = inputs[0].dtype() else {
        return Err("input is not a tensor".into());
    };
    if *ty != TensorElementType::Float32 {
        return Err("input is not f32".into());
    }
    let dims: Vec<i64> = shape.iter().copied().collect();
    if dims.len() != 4 || dims[1] != 3 {
        return Err(format!("input shape {dims:?} is not NCHW with 3 channels"));
    }
    if dims[2] <= 0 || dims[3] <= 0 {
        return Err(format!("input size {dims:?} has symbolic H or W"));
    }
    Ok((dims[2] as u32, dims[3] as u32))
}
