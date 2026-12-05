# Known issues

Here are the things we know are rough. None of them are a reason to give up,
and where we have a workaround, it is below. Items marked unverified were
reported but not reproduced here.

## 1. Non-square face model inputs

**What happens:** Argon accepts a detector or landmarker with a non-square
input when it scans the models, but face tracking does not work correctly with
it. The code reads the input height and width as `(dims[2], dims[3])` and
treats the same pair as `(width, height)`, so the values are swapped when the
input tensor and detector anchors are built.

**How to reproduce:** Use a custom detector or landmarker whose input height
and width are not equal, then start the camera.

**What to do for now:** Use a square input. If your model was exported with a
non-square input, export it again with a square input, or use the bundled
`assets/model/mediapipe/` pair.

**Fixed yet?** No. The code still swaps the dimensions.

**Where in the code:** `src/ort/model_files.rs` (`input_hw`),
`src/ort/discovery.rs` (`classify`), `src/ort/landmarker.rs`
(`Landmarker::new`, `detect_face`, `run_mesh`, `generate_anchors`).

## 2. Eyes do not blink completely shut

**What happens:** The model does not close its eyes completely when blinking.

**How to reproduce:** Use a model with visible eyelids and blink fully in
front of the camera. Watch the eyes at the bottom of the blink.

**What to do for now:** Try `[effects] auto_blink = "always"` so blink runs at
full strength. We have not confirmed that this fixes it.

**Fixed yet?** No.

## 3. Mouth shapes a, i, u, e, o are missing

**What happens:** The mouth shapes a, i, u, e, o are not available yet.

**How to reproduce:** Look for a mouth shape control, or try to trigger one.
There is no control for these shapes yet.

**What to do for now:** No workaround for now. The feature is not implemented.

**Fixed yet?** No, not implemented.

## 4. Mouth tracking is too sensitive

**What happens:** Small mouth movements produce large changes in the model.

**How to reproduce:** Open the camera and move your mouth slightly. Watch the
mouth parameter that the sidecar maps.

**What to do for now:** Try a higher Movement smoothing setting, or lower the
mouth filter cutoff with `[tracking.filter] mouth_min_cutoff`. We have not
confirmed that this fixes it.

**Fixed yet?** No.

## 5. Maximum zoom stops too early

**What happens:** The maximum zoom stops a few pixels before the expected
point. The model head reaches the zoom limit too soon.

**How to reproduce:** Zoom in to the maximum, then drag the model down and
watch where the head stops.

**What to do for now:** Keep zoom slightly below the maximum. No confirmed fix.

**Fixed yet?** No.

## 6. Rendering glitches at the window edges

**What happens:** The render glitches at the left, right, top and bottom edges.
A solid background such as green hides or fixes it for now.

**How to reproduce:** Show the model and look at the window edges, especially
with a transparent or image background.

**What to do for now:** Use a solid background color, for example green.

**Fixed yet?** No.

## 7. Background picker is slow or hides folders on Windows

**What happens:** When you choose an image or video as the background, some
folders on Windows do not appear, or take a very long time to appear as if the
folder is still loading. A Downloads folder was affected in the report. We do
not know why yet.

**How to reproduce:** On Windows, open the background picker and browse to the
affected folder. The folder may stay missing or load for a long time.

**What to do for now:** Copy the background file to a folder that the picker
shows, then choose it there.

**Fixed yet?** No. Cause unverified.

## 8. Video backgrounds run on the CPU

**What happens:** A video background plays on the CPU and makes Argon
unusable. The report is about 50% CPU on Windows 10 with CUDA. We have not
confirmed the cause. It may be that CUDA is not used when the ONNX models
load, or that the character is rendered on the CPU instead of the GPU.

**How to reproduce:** On Windows 10 with a CUDA GPU, set a video as the
background and play it. Watch CPU and GPU use.

**What to do for now:** Use an image or solid background for now. Check the GPU
choices with `--list-gpus` and the `[gpu] render` and `[gpu] landmarker`
settings. We have not confirmed that this fixes the CPU load.

**Fixed yet?** No. Cause unverified.

## 9. Background contrast is too low

**What happens:** Background images look low contrast or washed out.

**How to reproduce:** Load a background image and compare it with the same
image in an image viewer.

**What to do for now:** Raise the contrast of the image before loading it.

**Fixed yet?** No.

## 10. Background does not follow model zoom correctly

**What happens:** The background follows the model zoom only at some zoom
levels, and the background zooms less than the model.

**How to reproduce:** Load a background image, zoom the model to different
levels, and compare the background scale with the model scale.

**What to do for now:** No confirmed workaround. Use a plain background if the
mismatch distracts you.

**Fixed yet?** No.

## 11. Model looks blurry at maximum zoom out

**What happens:** At maximum zoom out, the model looks slightly blurry.

**How to reproduce:** Load a model and zoom out to the maximum.

**What to do for now:** Keep zoom slightly above the maximum. No confirmed fix.

**Fixed yet?** No.

## 12. Model tab rescans the landmarker every time it opens

**What happens:** Every time the Model tab opens, Argon rescans the model
folder. The scan loads each `.onnx` file into an ONNX session just to classify
it, so the model list is rebuilt even when no file changed. With `debug = true`
the scan prints the landmarker list each time. Switching from App settings back
to the Model tab scans and logs again, even though the folder is unchanged and
the existing list would have been fine. Navigating in and out of the tab
repeats the work every time.

**How to reproduce:** Run Argon with `debug = true`, open App settings, then
open the Model tab. The landmarker list is printed again on each visit to the
tab, even though nothing on disk changed.

**What to do for now:** Ignore the repeated log lines; the scan does not change
the result. Use the Rescan button when you actually add or remove model files.

**Fixed yet?** No. The scan is not cached, and tab entry always calls it.

**Where in the code:** `src/window/manager.rs` (`refresh_models`),
`src/window/ui_bridge.rs` (`SelectTab`, `RescanModels`),
`src/window/handler.rs` (startup call), `src/ort/discovery.rs` (`scan`,
`classify_path`).

If you find a new issue, a clear report helps. Include your OS, your GPU, and
what you were doing when it happened. That makes it much easier to track down.
