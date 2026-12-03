# Argon face model spec

Argon accepts an ONNX face pipeline only if it matches this contract exactly.
Anything else is rejected at scan time with a reason in the terminal and does
not appear in the model list. Argon does not adapt to foreign architectures;
if a model does not match, convert it or skip it.

## Folder layout

Argon scans `assets/model/` and its immediate child folders, one level deep.

- `assets/model/*.onnx` — valid, scanned directly.
- `assets/model/<folder>/*.onnx` — valid, one level in.
- `assets/model/<folder>/<sub>/*.onnx` — ignored, too deep.
- Hidden folders (`.` prefix) and non-`.onnx` files are ignored.

Each folder that holds at least one detector and one landmarker becomes one
selectable entry. The file name is not used for classification, only for the
label. Every landmarker in a folder pairs with the first detector (by sorted
path) in that same folder. Older diagnosis docs that say root-level files are
skipped are outdated; `scan_dir(root, None)` runs on the root.

## Input contract (both models)

Every accepted `.onnx` must have exactly one input:

- one input tensor, no more, no less;
- element type `f32`;
- rank 4, shape `[1, 3, H, W]` (NCHW, RGB);
- `H` and `W` are concrete positive integers. Dynamic `-1` on height or width
  is rejected; the session preallocates `H*W*3` buffers at load.

Source: `src/ort/model_files.rs:16-34`.

## Detector contract

A detector has exactly two outputs, `f32`:

- `regressors`: `[1, A, 16]`
- `scores`: `[1, A]` or `[1, A, 1]` (trailing singleton allowed)

`A` must equal `(W/8)*(H/8)*2 + (W/16)*(H/16)*6` for the model's own `W`,`H`.
This is an SSD anchor grid: stride 8 with 2 anchors per cell, then stride 16
with 6 anchors per cell, row-major, matching `generate_anchors`.

`regressors` holds 16 values per anchor; Argon reads the first 8 as
`[cx, cy, w, h, rightEyeX, rightEyeY, leftEyeX, leftEyeY]`, as canvas-pixel
offsets added to the anchor center. `scores` is a logit; Argon takes the
argmax anchor and applies sigmoid (threshold from settings, default 0.5). No
NMS, no multi-face.

Input normalization: letterbox to `[-1, 1]` RGB (`raw/127.5 - 1`).

Source: `src/ort/discovery.rs:54-71`, `src/ort/landmarker.rs:32-49,329-391`.

## Landmarker contract

A landmarker has exactly two outputs, `f32`:

- `landmarks`: `[1, K*3]` (flat, xyz interleaved) or `[1, K, 3]`
- `presence`: any shape whose every dim is `1` or `-1`, e.g. `[1]`

`K` must be 468 or 478. Any other count disables tracking with a warning; it
is not silently accepted.

`presence` is a logit; Argon applies sigmoid and drops the frame below 0.5.
`landmarks` are in crop pixels: `x, y, z` where `z` shares the x scale toward
the camera. They are mapped back to full-frame through the crop affine.

Input: `[1, 3, H, W]`, RGB in `[0, 1]` (`raw/255`). The crop is a square of
side `1.5 * max(faceW, faceH)`, rotated to the detected eye line.

The landmark topology is fixed to the MediaPipe 468-point face mesh:
- 468 base points use the shared index map (`src/ort/face/layout.rs`).
- 478 adds 10 iris points, indices 468-477, used only for gaze.

Any model whose point ordering differs from the MediaPipe 468 map is not
supported, even if `K` is 468.

Source: `src/ort/discovery.rs:73-87`, `src/ort/landmarker.rs:261-322`,
`src/ort/face/layout.rs:43-108`.

## Rejection reasons (what the terminal prints)

- `outputs [...] match neither ...` — output shapes fit neither contract.
- `input shape ... is not NCHW with 3 channels` — wrong input rank/channels.
- `input is not f32` / `expected one input, found N`.
- `no detector model in folder` — landmarker present, no detector.
- `no landmarker model in folder` — detector present, no landmarker.

## Deliberately unsupported

- Heatmap-argmax models (e.g. PIPNet `[1,K,8,8]` outputs). Different
  post-processing; not planned.
- Multi-face detection, NMS, face tracking/association.
- 68/98-point layouts, non-MediaPipe index maps.
- Dynamic spatial input sizes.

Reference pairs that satisfy this: `face_detection_short_range.onnx` +
`face_landmarker_Nx3x256x256.onnx` (the `mediapipe/` folder).
