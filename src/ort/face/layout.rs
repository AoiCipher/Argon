//! Named landmark indices for the two known mesh output sizes. The base 468
//! topology is shared; 478 adds ten iris points used only by gaze.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FaceLayout {
    Mesh478,
    Mesh468,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct EyePoints {
    pub outer: usize,
    pub inner: usize,
    pub upper: usize,
    pub lower: usize,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct IrisPoints {
    pub center: usize,
    pub ring: [usize; 4],
}

pub(crate) const LEFT_EYE_OUTER: usize = 33;
pub(crate) const LEFT_EYE_INNER: usize = 133;
pub(crate) const RIGHT_EYE_OUTER: usize = 263;
pub(crate) const RIGHT_EYE_INNER: usize = 362;

/// Rigid landmarks used for head orientation. Eyelids, brows, lips and irises
/// move on their own, so they are excluded.
pub(crate) const RIGID: [usize; 8] = [
    FaceLayout::NOSE_TIP,
    FaceLayout::CHIN,
    LEFT_EYE_OUTER,
    LEFT_EYE_INNER,
    RIGHT_EYE_OUTER,
    RIGHT_EYE_INNER,
    FaceLayout::FACE_LEFT,
    FaceLayout::FACE_RIGHT,
];
pub(crate) const RIGID_COUNT: usize = RIGID.len();

impl FaceLayout {
    pub(crate) fn from_count(count: usize) -> Option<Self> {
        match count {
            478 => Some(Self::Mesh478),
            468 => Some(Self::Mesh468),
            _ => None,
        }
    }

    pub(crate) fn count(self) -> usize {
        match self {
            Self::Mesh478 => 478,
            Self::Mesh468 => 468,
        }
    }

    /// Eye on the left of the image. Its iris is the second refined group.
    pub(crate) fn image_left_eye(self) -> EyePoints {
        EyePoints {
            outer: LEFT_EYE_OUTER,
            inner: LEFT_EYE_INNER,
            upper: 159,
            lower: 145,
        }
    }

    /// Eye on the right of the image. Its iris is the first refined group.
    pub(crate) fn image_right_eye(self) -> EyePoints {
        EyePoints {
            outer: RIGHT_EYE_OUTER,
            inner: RIGHT_EYE_INNER,
            upper: 386,
            lower: 374,
        }
    }

    pub(crate) fn image_left_iris(self) -> Option<IrisPoints> {
        match self {
            Self::Mesh478 => Some(IrisPoints {
                center: 473,
                ring: [474, 475, 476, 477],
            }),
            Self::Mesh468 => None,
        }
    }

    pub(crate) fn image_right_iris(self) -> Option<IrisPoints> {
        match self {
            Self::Mesh478 => Some(IrisPoints {
                center: 468,
                ring: [469, 470, 471, 472],
            }),
            Self::Mesh468 => None,
        }
    }

    pub(crate) const BROW_LEFT: [usize; 3] = [70, 63, 105];
    pub(crate) const BROW_RIGHT: [usize; 3] = [300, 293, 334];
    pub(crate) const MOUTH_LEFT: usize = 61;
    pub(crate) const MOUTH_RIGHT: usize = 291;
    pub(crate) const MOUTH_UPPER: usize = 13;
    pub(crate) const MOUTH_LOWER: usize = 14;
    pub(crate) const NOSE_TIP: usize = 1;
    pub(crate) const CHIN: usize = 152;
    pub(crate) const FACE_LEFT: usize = 234;
    pub(crate) const FACE_RIGHT: usize = 454;
}

#[cfg(test)]
mod tests;
