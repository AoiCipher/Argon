# Argon

Argon is a small app for vtubers. It opens your own Live2D model in a window. It can also use your webcam to find a face and draw the tracking points in a preview.

## Early development

Argon is early. Some things work, some do not yet.

Works:

- Open a Live2D model from a folder and draw it in a window. For now you choose it in `settings.toml`.
- List cameras, start one, stop it, and open a small preview.
- Find a face and draw landmark dots on the camera preview.
- Choose which GPU or CPU runs the face tracking. Argon lists Auto, CPU and the GPUs it can see, then checks your choice really ran the models before it trusts it.
- Save your camera, model and backend choices in `settings.toml`.
- Move the model with face tracking: head, eyes, brows and mouth follow the camera, using the parameter names in the model's sidecar files.
- Blink, breathe and sway hair and accessories with Ayagami physics while the model is shown.
- Print a GPU list or run a headless provider check from the terminal.
- Inspect a model's parameter inventory from the terminal with `--inspect-model`.
- Print the full model inventory (expressions, pose, parameters, blink and breath targets, tracking, physics) at startup when `debug = true`.

Not yet:

- Animation playback and expression application. Motions are listed and their keyed parameters are known, but they are not played.
- The Model and Model Settings tabs say "Not available yet".
- A model picker inside the app. Setting `character.id` in `settings.toml` is the workaround for now.
- Calibrate is greyed out.
- There are no prebuilt downloads.
- No characters ship with Argon.

## Once there is a release

There is nothing to download right now. When a release is up, its [release page](https://github.com/AoiCipher/Argon/releases) will have an archive and a `SHA256SUMS.txt`. Unpack it, keep `assets/` next to the executable, and run `Argon.exe` (or `Argon` on Linux). Until then, build from source.

## Build it from source

You need [Rust](https://rustup.rs) and [Git](https://git-scm.com). On Windows, Rust additionally requires the MSVC build tools for Visual Studio 2013 or later. On Linux you also need the X11, Wayland and Vulkan development packages. The release workflow installs `libx11-dev libxcursor-dev libxinerama-dev libxi-dev libxrandr-dev libxkbcommon-dev libwayland-dev libvulkan1 mesa-vulkan-drivers`.

The first build takes a few minutes, so go grab a drink.

1. Get the source:

   ```sh
   git clone https://github.com/AoiCipher/Argon
   cd Argon
   ```

2. Download the two face tracking files into `assets/model/mediapipe/`:
   - [face_detection_short_range.onnx](https://github.com/yakhyo/mediapipe-face-mesh-onnx/releases/download/weights/face_detection_short_range.onnx)
   - [face_landmarker_Nx3x256x256.onnx](https://github.com/yakhyo/mediapipe-face-mesh-onnx/releases/download/weights/face_landmarker_Nx3x256x256.onnx)

3. Put your own Live2D model in a folder under `assets/character/`. Keep its `.model3.json`, its `.moc3` file and its textures where the model file expects them. The folder name becomes the model name in Argon.

4. Tell Argon which model to use. There is no model picker yet. The first launch writes `settings.toml` beside the executable (in `target/debug/` with `cargo run`; see step 5). Open that file and set `character.id` to the folder name from step 3:

   ```toml
   [character]
   id = "my-model"
   ```

   The folder name must not contain a path separator. Once it is picked, Argon remembers it in `settings.toml`, so you only need to set it once.

5. Run it:

   ```sh
   cargo run
   ```

   For a release build, run `cargo build --release`. The executable lands in `target/release/`.

`cargo run` reads the `assets/` folder in this project. An installed executable reads the `assets/` folder beside itself. Argon looks for one asset root that has both `character/` and `model/`; if it cannot find one, it creates those two empty folders beside the executable.

## The assets folder

Beside the executable, it looks like this:

```text
argon/
  Argon.exe
  settings.toml
  assets/
    character/
      my-model/
        my.model3.json
        my.moc3
        texture_00.png
    model/
      mediapipe/
        face_detection_short_range.onnx
        face_landmarker_Nx3x256x256.onnx
```

On Linux the executable is `Argon`. The marker file does not have to match the folder name. Use one `.model3.json` per character folder and one detector plus one landmarker `.onnx` per model folder.

## Bring your own model

Argon ships no characters. Live2D model files are usually licensed, so follow the license that came with your model. Argon reads them from the folder you put them in. Keep them there while the app runs.

## How the model is driven

Argon reads the model's `.model3.json`, its `.vtube.json` sidecar and any `*.motion3.json` files in the character folder. Sidecar parameter names are matched to the model's own parameter ids once, when the model loads, so nothing is looked up by name on every frame. Folder names with spaces or non-ASCII characters work. Missing or malformed sidecar files are warned about and ignored; the model still loads.

Argon owns the parameter values. It keeps a persistent `base` pose and rebuilds a fresh per-frame copy from it. Effects are applied in this order:

1. Face tracking writes the twelve contract inputs: brow Y (left, right), eye open (left, right), pupil X/Y (right), head angle X/Y/Z, mouth open, mouth smile and mouth X. Each input is scaled and offset using the sidecar mapping for that parameter. An input the sidecar does not describe is ignored with a warning. When tracking is inactive, a small fixed head turn keeps the preview pose visible.
2. Blink multiplies the current eye-open values, so it works even when a motion or mapping has raised them above one.
3. Breathing oscillates the `ParamBreath` parameter.
4. Ayagami physics sways the hair and accessories, using its compatibility preset.

Blink and breathing skip any parameter an active animation is keying, so they do not fight a motion. No animations are played in this build, so in practice nothing is skipped yet. VTube's physics strength, wind and dragging multipliers are read and printed but are not applied. Animations and expressions are planned for later.

## Face tracking details

Argon runs the detector and landmark mesh on the inference thread and turns the mesh into one twelve-channel frame. The mesh output decides the landmark layout: 478 points include refined iris points and drive gaze, while 468 points use the base eye points and leave pupil X/Y at rest. Any other point count disables tracking with a terminal warning.

The first usable face is the neutral reference. Later frames are measured against it and clamped to the sidecar's input ranges, so a person sitting still lands on the model's neutral pose. Eye X uses the reversed sign from the common sidecar, and the camera image is not mirrored.

The latest solved frame is published through one slot. The render thread takes it without waiting. A frame is stale once it is older than `tracking.stale_ms` (500 ms by default), so tracking blends back to the idle pose over `tracking.ramp_out_ms` (500 ms) and then stops writing parameters. A fresh frame blends in over `tracking.ramp_in_ms` (200 ms). Presence, face area, eye-to-face ratio and per-frame jumps are gated before a frame is published; the gates reject ghost faces and jitter without snapping the model.

After acquisition, the landmark mesh runs on a smoothed face box and the detector checks again every two seconds. Five mesh failures reacquire from a fresh detection. The twelve solved channels then pass through a One Euro filter with separate settings for mouth, head, gaze, eyes and brows. Fast motion raises the filter cutoff so the model follows the face without adding lag. Losing the face resets both the filter and the search box.

Models with a `.vtube.json` keep their own mappings. Models without one use twelve fixed default mappings, and `--inspect-model` prints `default-mapping: active count=12` for them. The default mappings use the common sidecar input and output ranges.

## If something does not work

Argon prints these lines in the terminal:

- No asset root: `asset: root no asset root found; tried N path(s): ...`
- No model in a character folder: `asset: character rejected path=... reason=no .model3.json marker`
- No face model files: `asset: landmarker rejected path=... reason=no .onnx files`, then `config: no valid landmarker is available; camera inference cannot start`
- Camera busy or unavailable: `camera: OpenFailed: ...`. The settings window also shows `Could not open the camera: ...` under the Start button.

If the camera stops responding, the settings window shows `Camera is not responding`.

## Configuration

Everything Argon reads at startup lives in `settings.toml` beside the executable (in `target/debug/` with `cargo run`). The file is written on first launch and rewritten only when a value actually changes. With `debug = false` Argon prints nothing during normal use.

| Key | Default | Meaning |
| --- | --- | --- |
| `version` | `1` | Schema version. Leave at 1. |
| `debug` | `false` | Keep false for a silent app. True attaches a console and prints diagnostics. |
| `[renderer] show_fps` | `false` | Show an FPS counter on the character and camera previews. |
| `[renderer] low_fps_threshold` | `40` | FPS below which the counter flashes red. |
| `[renderer] low_fps_warning` | `true` | Enable or disable the low-FPS flash. Both windows use the same setting. |
| `onnx_provider` | `"auto"` | Last provider that ran the face models. |
| `last_character`, `last_landmarker` | unset | Asset ids remembered from the last run. |
| `last_camera.index`, `last_camera.name` | unset | Camera remembered from the last run. |
| `camera_on` | `false` | Persisted camera state. |
| `[character] id` | `""` | Folder name under `assets/character/` to load. |
| `[character] model_path` | `""` | Direct path to a `.model3.json`, overriding `id`. |
| `[character] landmarker_id` | `""` | Folder name under `assets/model/`. |
| `[character] assets_root` | `""` | Override the `assets/` folder location. |
| `[camera] index` | `0` | Camera device index. |
| `[camera] width`, `[camera] height` | `640`, `480` | Requested capture size. |
| `[camera] on` | `false` | Persisted camera state. |
| `[camera] no_camera` | `false` | Run without opening a camera. |
| `[camera] no_infer` | `false` | Capture frames but skip face inference. |
| `[gpu] render` | automatic | `--list-gpus` index for the render adapter. |
| `[gpu] landmarker` | `"auto"` | `auto`, `cpu`, `cuda:<i>`, `directml:<i>` or a `--list-gpus` index. |
| `[gpu] max_texture_dim` | `8192` | Upper bound for uploaded textures. |
| `[effects] auto_blink`, `[effects] auto_breath` | `"auto"` | `off`, `auto` or `always`. See below. |
| `[tracking] min_detection_confidence` | `0.5` | Ignore detections below this score. |
| `[tracking] face_presence_acquire` | `0.6` | Score needed to acquire a face. |
| `[tracking] face_presence_lose` | `0.4` | Score below which a face is being lost. |
| `[tracking] lose_grace_ms` | `150` | How long a lost face is held before dropping it. |
| `[tracking] min_face_area`, `[tracking] max_face_area` | `0.01`, `0.9` | Accepted face box area as a share of the frame. |
| `[tracking] min_eye_face_ratio`, `[tracking] max_eye_face_ratio` | `0.35`, `0.85` | Accepted outer-eye span divided by face width. |
| `[tracking] max_head_deg_per_s` | `900` | Reject implausibly fast head turns. |
| `[tracking] max_channel_jump` | `0.6` | Reject implausibly large one-frame channel jumps. |
| `[tracking] max_rejected_frames` | `5` | Consecutive rejects before dropping the face. |
| `[tracking] stale_ms` | `500` | Age at which a frame is stale. |
| `[tracking] ramp_in_ms`, `[tracking] ramp_out_ms` | `0`, `500` | Blend times into and out of tracking. Tracking starts moving on the first frame. |
| `[tracking] roi_smoothing` | `true` | Hold the landmark search box until the face moves past the threshold, then follow it gradually. Set false to follow every frame. |
| `[tracking] roi_move_threshold` | `0.03` | Movement needed to shift the search box, as a share of the box width. |
| `[tracking.filter] preset` | `"low"` | Jitter filter strength: `off`, `low`, `medium` or `high`. Higher settings smooth more but react more slowly. |
| `[tracking.filter] head_min_cutoff`, `head_beta` | unset | Override the head filter. Lower cutoffs smooth more; beta raises the cutoff during fast motion. |
| `[tracking.filter] gaze_min_cutoff`, `gaze_beta` | unset | Override the gaze filter. |
| `[tracking.filter] mouth_min_cutoff`, `mouth_beta` | unset | Override the mouth filter. |
| `[tracking.filter] eyes_min_cutoff`, `eyes_beta` | unset | Override the eyelid filter. |
| `[tracking.filter] brows_min_cutoff`, `brows_beta` | unset | Override the brow filter. |
| `[performance] tracking_fps` | `12` | Maximum face inference rate. The camera still captures at its requested rate. |
| `[performance] render_fps` | `40` | Model redraw rate while the camera is running. |
| `[performance] idle_render_fps` | `40` | Model redraw rate while the camera is off. |
| `[performance] preview_fps` | `30` | Camera preview upload rate. Lower values save GPU work but make the preview less responsive. |
| `[debug_settings] profile` | `false` | Print average stage times every five seconds. |
| `[debug_settings] tracking_metrics` | `false` | Print a tracking summary every two seconds. |
| `[debug_settings] tracking_probe` | `false` | Print raw, solved and final Param values for mouth and gaze twice a second. |

The model starts at its own parameter defaults and the first tracked face becomes neutral. To re-centre later without closing Argon, stop and start the camera; that recaptures the next face as neutral.

The three `[debug_settings]` switches and the matching `--debug-*` flags apply only when `debug = true`. `auto_blink` and `auto_breath` accept `off`, `auto` (default) and `always`. In `auto`, an effect yields to tracking on parameters the sidecar maps from a live input channel. In `always`, it runs at full strength. In `off`, it is disabled. Unknown values warn and fall back to `auto`.

With the probe enabled, lines look like `probe: MouthOpen raw=0.123 solved=0.456 param=0.789`. Raw is the solver metric before calibration, solved is the signed tracking channel, and param is what Argon finally wrote to the mapped model parameter. This is the fastest way to see whether a mouth or gaze problem starts in the metric, the solver or the sidecar mapping.

## Command line switches

These always write to the terminal; a console is attached for them automatically. Normal app diagnostics, including errors, print only when `debug = true`. A release build started without a console stays silent unless one of these flags is used.

```sh
Argon --help
Argon --version
Argon --factory-reset
Argon --list-gpus
Argon --test-ep
Argon --inspect-model assets/character/my-model
Argon --debug-tracking
Argon --debug-metrics
Argon --tracking-jitter 10
Argon --tracking-record target/pose.rec
Argon --tracking-replay target/pose.rec assets/character/my-model
Argon --tracking-replay target/pose.rec assets/character/my-model --with-effects
```

`--factory-reset` replaces `settings.toml` with the built-in defaults, even when the old file has an unsupported version. It exits without starting the app.

`--list-gpus` prints the GPU indexes. `--test-ep` loads the two face models and reports which provider ran them. Neither needs a camera. `--inspect-model` prints a model's full inventory (expressions, pose, mappings, inputs, groups, hotkeys, motions, keyed parameters and physics settings) without starting a window, loading the GPU or needing a camera. It takes either a character folder or a path to a `.model3.json` file, and works with `debug = false`. With `debug = true`, Argon also prints the resolved tracking bindings when a model loads.

`--debug-tracking` drives the model with a repeating synthetic face instead of the camera, so the parameter pipeline can be tested without a webcam. `--debug-metrics` prints a `tracking-metrics:` line every two seconds with the active state, ramp weight, sample age, sequence, solve time in microseconds and all twelve channel values. Both need a model loaded and `debug = true`.

`--tracking-jitter <seconds>` opens the camera for that many seconds and prints a `tracking-jitter:` line every five seconds. Each line shows the raw and filtered standard deviation for mouth, head, gaze, eyes and brows. Sit still during the sample. It needs a valid landmarker and ignores `debug = false`.

`--tracking-record <file>` guides you through sixteen poses and writes raw 3D face landmarks to `file`. It needs a camera and ignores the first 1.5 seconds of each pose. The recording stores no image pixels and is never committed; keep it under `target/`. Each frame carries a timestamp, pose label, landmark layout, frame size, mirror flag and the raw landmarks.

`--tracking-replay <file> [<character folder>]` feeds a recording through the same solver, calibration and parameter bindings as the live app, with idle effects off. It prints per-pose medians for three layers: L0 raw landmark metrics, L1 solved tracking channels and L2 final `Param*` values with effects off. Each layer is checked against the pose's expected direction; L0 uses the metric's own sign so brow and pupil-y metrics are read correctly. The tool tries at most twelve iterations and stops early after three identical failures for one pose, naming the layer likely at fault. It exits non-zero on failure. Pose labels are used only for scoring, never by the solver. 468-point recordings report gaze poses as N/A because they have no iris landmarks. Add `--with-effects` to print and check an L3 column with idle effects on.

## Credits

- [Ayagami](https://github.com/AyagamiDev/ayagami) loads and renders the Live2D model.
- `ort` and ONNX Runtime run the face models.
- The face detection and landmark models come from [yakhyo's MediaPipe ONNX conversion](https://github.com/yakhyo/mediapipe-face-mesh-onnx).
- The test photo in `tests/fixtures/README` is CC0, by William Stitt.

## License

Argon is dual licensed under Apache-2.0 and MIT. See `LICENSE-APACHE` and `LICENSE-MIT`. Pick the one that works for you.
