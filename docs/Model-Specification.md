# Argon face model specification

Here is exactly what Argon accepts for face tracking. Argon uses two ONNX
models: a detector that finds the face, and a landmarker that finds the mesh
points. If your models match the contract on this page, they will work.

Argon identifies a model by what it contains, not by its file name. A file
named `model.onnx`, `face_landmarker.onnx` or anything else works the same way.
The name is only a label, so keep whatever your export tool gave you.

## Folder layout

A simple folder is all you need. Put the two models together under
`assets/model/`:

```text
assets/model/
  my-face/
    detector.onnx
    landmarker.onnx
```

Argon scans `assets/model/` and each immediate child folder, one level deep.

- `assets/model/*.onnx` is scanned.
- `assets/model/<folder>/*.onnx` is scanned.
- `assets/model/<folder>/<sub>/*.onnx` is ignored, too deep.
- Hidden folders (a name starting with `.`) and non-`.onnx` files are ignored.
- The `.onnx` extension is matched without case sensitivity.

Each landmarker file is a separate selectable model. Every landmarker in a
folder uses the first detector in that same folder, sorted by path. A folder
with a detector but no landmarker is rejected, and a landmarker with no
detector in its folder is rejected. A child folder with no `.onnx` file is
rejected too; an empty `assets/model/` root simply has no entries. The root
`assets/model/` is also a folder, so a detector and landmarker placed directly
there work.

The bundled pair is in `assets/model/mediapipe/`:
`face_detection_short_range.onnx` (detector) and
`face_landmarker_Nx3x256x256.onnx` (landmarker).

### How Argon picks a model

Argon lists every valid landmarker as `folder / file.onnx`. The stored id uses
`folder/file.onnx`, with a forward slash on every platform.

Argon picks, in this order:

1. The `model` setting in `settings.toml`, or the older
   `character.landmarker_id` setting.
2. The last model you used.
3. The first valid entry in alphabetical order.

A saved choice that no longer exists is cleared with a warning. In the app,
choose the model from the Model dropdown in the Face tracking section of
App settings. Click Rescan after adding or replacing files, or restart Argon.

## What you can change

You do not have to match the bundled models exactly. These parts can differ:

- File and folder names. Only the depth and the `.onnx` extension matter.
- Input resolution. The detector and landmarker sizes are read from each
  model, so they can differ. A larger square input is allowed and is slower.
- Batch size. Declare 1 or a dynamic dimension. Argon always feeds one image.
- The detector score output may be `[1, A]` or `[1, A, 1]`.
- The landmarker output may be flat `[1, K*3]` or shaped `[1, K, 3]`.
- The point count: 468 or 478. 478 adds the iris points and enables gaze.
- The number of files. Multiple landmarkers in one folder are allowed, and
  each becomes a separate choice. Extra detectors after the first are ignored.
- The model architecture, opset, exporter and weights, as long as ONNX
  Runtime loads the file and the input and output contract matches.
- The execution provider. Auto, CPU, CUDA, DirectML or a GPU index can be
  selected. This does not change the model contract. Argon checks that the
  chosen provider really ran both models and falls back if it did not.

## Must match

These are the parts that have to line up. Argon reads metadata only, so it
does not run the model during the scan. All tensors must be `f32`. Input and
output names are ignored, and the order of the outputs matters. A file is a
detector when its outputs fit the detector table, and a landmarker when they
fit the landmarker table. A file that fits neither is rejected.

### Input, both models

| Item | Requirement |
| --- | --- |
| Number of inputs | Exactly one. Zero or two is rejected. |
| Element type | `f32` (32-bit float). |
| Rank and layout | Rank 4, NCHW: `[batch, channels, height, width]`. |
| Channels | Dimension 1 must be 3. NHWC is rejected. |
| Height and width | Concrete positive numbers. Zero or a dynamic dimension is rejected. |
| Resolution | Read from each model. The detector and landmarker may differ. |
| Batch | Not checked by the scanner. Argon feeds one image, so declare 1 or a dynamic dimension. A fixed batch other than 1 will not run. |
| Input name | Ignored. |
| Color order | RGB. The camera frame's alpha channel is ignored. |

### Detector

| Item | Requirement |
| --- | --- |
| Outputs | Exactly two `f32` tensors, in this order. Names are ignored. |
| Output 1 | Regressors, shape `[1, A, 16]`. The batch dimension may be 1 or dynamic. |
| Output 2 | Scores, shape `[1, A]` or `[1, A, 1]`. The batch dimension may be 1 or dynamic. |
| Anchor count `A` | `(H / 8) * (W / 8) * 2 + (H / 16) * (W / 16) * 6`, using integer division, where `H` and `W` are the model input height and width. |
| Anchor order | Stride 8 with 2 anchors per cell, then stride 16 with 6 anchors per cell, top to bottom and left to right. |
| Regressor values | 16 values per anchor. Argon reads the first 8: center x, center y, width, height, first eye x, first eye y, second eye x, second eye y. The last 8 are ignored. |
| Units | Regressor values are in detector input pixels. Argon adds the anchor center and maps the result back to the camera frame. |
| Eye points | The two eye points set the crop rotation. The angle runs from the first eye to the second eye. |
| Score | A logit. Argon takes the highest anchor, applies sigmoid, and compares it with `[tracking] min_detection_confidence` (default 0.5). There is no NMS and no multi-face pass. |
| Input preprocessing | RGB, 0 to 255, scaled to -1 to 1 with `value / 127.5 - 1`. The frame is scaled to fit the detector input and centered, with bilinear sampling. The out-of-frame margin repeats edge pixels, it is not black padding. |

### Landmarker

| Item | Requirement |
| --- | --- |
| Outputs | Exactly two `f32` tensors, in this order. Names are ignored. |
| Output 1 | Landmarks, shape `[1, K*3]` (flat, xyz interleaved) or `[1, K, 3]`. The batch dimension may be 1 or dynamic. |
| Output 2 | Presence, any non-empty shape where every dimension is 1 or dynamic. Argon reads the first value. |
| Presence score | A logit. Argon applies sigmoid. A value below 0.5 drops the frame. The threshold is fixed. |
| Coordinates | x and y are in landmarker input pixels. z uses the same scale as x. Argon maps the points back to the full camera frame. |
| Input preprocessing | RGB, 0 to 255, scaled to 0 to 1 with `value / 255`. The crop is a square with side `1.5 * max(face width, face height)`, centered on the detected face and rotated to the eye line, then resized to the landmarker input with bilinear sampling. |
| Point count | 468 or 478 at run time. Any other count appears in the model list but disables face tracking when the camera runs. |
| Topology | The MediaPipe face mesh 468 point order. 478 is the same 468 points plus 10 iris points at indices 468 to 477. |

## Tracking channels and landmark indices

Argon turns the mesh into twelve fixed inputs. These are the MediaPipe 468
mesh indices. If you are building a model, this is the table to check. A 478
model must keep the first 468 points in the same order and add the iris points
at the end.

| Contract input | Landmarks used |
| --- | --- |
| `BrowLeftY` | 70, 63, 105, measured against the left eye center from 33 and 133 |
| `BrowRightY` | 300, 293, 334, measured against the right eye center from 263 and 362 |
| `EyeOpenLeft` | 159 upper, 145 lower, scaled by the 33 to 263 eye span |
| `EyeOpenRight` | 386 upper, 374 lower, scaled by the 33 to 263 eye span |
| `EyeRightX` | Right iris center 468, ring 469 to 472, against right eye corners 263 and 362 and eyelids 386 and 374 |
| `EyeRightY` | Same iris and eye points as `EyeRightX` |
| `FaceAngleX`, `FaceAngleY`, `FaceAngleZ` | Rigid points 1, 152, 33, 133, 263, 362, 234, 454 |
| `MouthOpen` | 13 and 14, scaled by the face size from 33, 263, 234, 454, 1 and 152 |
| `MouthSmile` | 61, 291, 13, 14 |
| `MouthX` | 13 and 14, measured against 1, scaled by the same face size |

The head angles use only the rigid points. Eyelids, brows, lips and irises are
excluded because they move on their own.

Gaze needs the 478 layout. With 468 points, `EyeRightX` and `EyeRightY` stay
at rest and Argon prints the gaze warning once. The other ten inputs still
work. With 478 points, Argon reads the right iris at 468 with its ring at 469
to 472. The left iris at 473 with its ring at 474 to 477 is not read.

## What Argon rejects, and what it prints

If a file does not match, Argon says why and skips it. Diagnostics print only
when `debug = true`. Argon prints a per-file line during the scan, then an
`asset:` summary at startup.

A file that fails classification prints:

```text
model: <path> -> unusable: <file>: <reason>
```

The same file is listed at startup as:

```text
asset: landmarker rejected path=<path> reason=<file>: <reason>
```

For a file in a child folder, the scan also prints:

```text
model: rejected <path>: <file>: <reason>
```

For a child-folder rejection at the folder level the `<file>:` part is absent:

```text
model: rejected <dir>: <reason>
asset: landmarker rejected path=<dir> reason=<reason>
```

An empty child folder also prints one line before those:

```text
model: no .onnx files in <dir>
```

| Problem | Reason text |
| --- | --- |
| Not exactly one input | `expected one input, found N` |
| Input is not a tensor | `input is not a tensor` |
| Input is not `f32` | `input is not f32` |
| Rank is not 4, or the channel dimension is not 3 | `input shape <dims> is not NCHW with 3 channels` |
| Height or width is zero or dynamic | `input size <dims> has symbolic H or W` |
| Outputs do not fit either model role | `outputs [<shapes>] match neither [1,A,16]/[1,A] detector nor [1,K*3]/[1] landmarker` |
| File cannot build a session | `cannot build session: <error>` |
| File cannot load as an ONNX model | `cannot load model: <error>` |
| Folder has a detector but no landmarker | `no landmarker model in folder` |
| Folder has a landmarker but no detector | `no detector model in folder` |
| Folder has no `.onnx` file | `no .onnx files` |
| Folder cannot be read | `cannot read folder: <error>` |
| Folder name is not UTF-8 | `non-UTF-8 folder name` |
| Model file name is not UTF-8 | `non-UTF-8 model name` |
| Selected file is actually a detector | `is a detector, not a landmarker` |
| Selected file fails the final load check | `asset: landmarker id=<id> cannot be loaded: <error>` then `config: no valid landmarker is available; camera inference cannot start` |
| Point count is not 468 or 478, at run time | `tracking: unsupported landmark count <K>; face tracking disabled` |
| 468 points, so gaze is unavailable | `tracking: gaze unavailable on 468-point landmarks; eye-x/y stay at rest` |

A low detector score or a low presence score is not a rejection. It just means
that frame did not have a usable face.

## Checking a model before using it

Argon has no command that validates an ONNX file on its own.
`--inspect-model` reads a Live2D model folder, not these face model files.

To check a face model, open `settings.toml`, set `debug = true`, and start
Argon. In the app, **App settings > Advanced > Settings** shows where the file
is. Argon creates it on first launch.

At startup, a valid pair prints lines like these:

```text
model: ...\assets\model\my-face\detector.onnx -> ok (detector)
model: ...\assets\model\my-face\landmarker.onnx -> ok (landmarker)
model: found landmarker 'my-face/landmarker.onnx'
asset: landmarker valid id=my-face/landmarker.onnx path=...
asset: landmarker selected id=my-face/landmarker.onnx path=...
```

A rejected file prints `unusable` and `asset: landmarker rejected`.

Start the camera to test the full pipeline. Argon prints
`camera: landmarker id=... detect=... mesh=...` when it loads the pair. The
first tracked frame prints `tracking: landmark layout count=...` and either
the gaze warning or nothing. An unsupported point count prints the disabled
line.

Click Rescan next to the Model dropdown after adding files, or restart Argon.

## Known limits

These are the current limits. They are not a problem with your model.

- Use a square input. Non-square inputs are accepted by the scan but do not
  track correctly. See [Known-Issue.md](Known-Issue.md).
- Only the MediaPipe 468 point order is supported. 68 point, 98 point and
  other layouts do not work, even if the count is 468.
- Only one face is tracked. The detector uses the highest scoring anchor and
  there is no NMS.
- Dynamic height or width is rejected. The input size must be fixed in the
  model.
- Heatmap outputs such as `[1, K, 8, 8]` are not supported.
- Only the right iris drives gaze. The left iris points are not read.
- A detector and landmarker must be in the same folder. Argon does not pair
  them across folders.
- Nested subfolders are ignored.
- The scan checks only that the landmark output has a whole number of xyz
  points. It does not check for 468 or 478. A model with an unsupported count
  appears in the list, but face tracking is disabled when the camera runs.
- The landmarker presence threshold is fixed at 0.5. Only the detector
  threshold is configurable.
- There is no standalone ONNX validation command.

The bundled pair in `assets/model/mediapipe/` matches this specification. If
you want a working example, start there.
