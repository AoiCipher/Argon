<div align="center"> 
    <h3>
        <a href="README-ID.md">🇮🇩 Dokumentasi tersedia dalam Bahasa Indonesia: README.id.md</a>
    </h3> 
    <img src="assets/logo.png" width="96" alt="Argon logo" />

# Argon

**Your Live2D model, following your face.**

Argon is a small, free app for VTubers. It opens your own Live2D model in a window and uses your webcam to track your face, so your model follows your head, eyes, brows and mouth. Our goal is to keep it light enough to run alongside your stream.

[Why Argon](#why-argon) · [Quick start](#quick-start) · [Download](#download) · [Choosing a backend](#choosing-a-backend) · [Build from source](#build-from-source) · [Docs](#documentation)

</div>

---

> **New here?** Welcome. The fastest way to get going is the [how-to guide](docs/Walktrough.md). It walks you through every step, from first launch to a moving model.

## Why Argon

A weak computer should not stand between you and a career in entertainment. Argon aims to be the friendly app that is ready to go, even on a low-end laptop: one window, a camera, and your own Live2D model.

The app is still early. The [known issues](docs/Known-Issue.md) list is honest about the rough edges. The goal is simple: make setup short, keep the app light enough to run beside your stream, and help you get on screen without buying new hardware first.

## Quick start

1. Start Argon once. It creates an `assets/` folder beside the program.
2. Put your Live2D model in its own folder under `assets/character/`. The folder needs exactly one `.model3.json` file, and the name can be anything.
3. Open the **Model** tab, click your model, and press **Render model**.
4. Open the **Camera** tab, choose your camera, and press **Start camera**. If your camera doesn't appear, press **Rescan**.

For the full walkthrough, read [How to use Argon](docs/Walktrough.md).

## Download

Download the latest release from the [releases page](https://github.com/AoiCipher/Argon/releases).

Pick the archive that matches your computer and graphics card:

| Your computer                       | Pick                                            |
| ----------------------------------- | ----------------------------------------------- |
| Windows with an NVIDIA card         | the CUDA Windows build (`cuda-windows`)         |
| Windows with AMD, Intel, or no card | the DirectML Windows build (`directml-windows`) |
| Linux with an NVIDIA card           | the CUDA Linux build (`cuda-linux`)             |
| Linux with AMD, Intel, or no card   | the CPU Linux build (`cpu-linux`)               |
| macOS on Apple Silicon              | the CoreML macOS build (`coreml-macos-aarch64`) |

macOS builds are for Apple Silicon only. There is no Intel Mac build.

If you are not sure, pick DirectML on Windows, CPU on Linux, or the CoreML build on an Apple Silicon Mac. Argon can fall back to CPU if a GPU option cannot run.

1. Download the archive and unpack it.
2. On Windows and Linux, keep the `assets/` folder next to the program. On macOS, the app bundle already contains `assets/`.
3. Run `Argon.exe` on Windows, `Argon` on Linux, or open `Argon.app` on macOS.

The release includes the face tracking files, so you don't need to download anything else to get started. It does not include a character. See [Bring your own model](#bring-your-own-model).

If there is no build for your system, build from source below.

## Choosing a backend

The download table above decides which builds are available. This setting decides which one Argon uses.

Open **App settings** and find **Face tracking runs on**.

| Choice   | What it does                                                                             | When to pick it                                     |
| -------- | ---------------------------------------------------------------------------------------- | --------------------------------------------------- |
| **Auto** | Tries the working GPU options and falls back to CPU.                                     | Start here.                                         |
| **CPU**  | Runs on your processor. Works on every computer.                                         | A GPU is missing, unsupported, or unreliable.       |
| **GPU**  | Runs on one graphics card. On Windows this can be DirectML or CUDA. On Linux it is CUDA. | You want faster tracking and the card is supported. |

On macOS, the dropdown has Auto and CPU. Auto uses CoreML when it can. The prebuilt macOS build is for Apple Silicon.

Changes apply right away. Argon runs both face models with the chosen backend and checks that it really did the work. If it could not, Argon moves to the next working option, and the line under the dropdown shows the backend that is actually running.

Start with Auto. If a GPU entry stutters or fails, choose CPU. If CPU is too slow and you have a supported card, try that card's GPU entry.

For a list of your graphics cards, run `Argon --list-gpus` in a terminal. It prints the GPU indexes and the providers each card can use.

## Build from source

You'll need [Rust](https://rustup.rs) and [Git](https://git-scm.com).

- **Windows:** install the MSVC build tools for Visual Studio.
- **Linux:** install the X11, Wayland and Vulkan development packages. The release workflow uses `libx11-dev libxcursor-dev libxinerama-dev libxi-dev libxrandr-dev libxkbcommon-dev libwayland-dev libvulkan1 mesa-vulkan-drivers`.

The first build takes a few minutes, so this is a good time for a snack.

```sh
git clone https://github.com/AoiCipher/Argon
cd Argon
cargo run
```

For a release build, use `cargo build --release`. You'll find the program in `target/release/`.

A fresh clone does not include the face tracking files. Download them into `assets/model/mediapipe/`:

- [face_detection_short_range.onnx](https://github.com/yakhyo/mediapipe-face-mesh-onnx/releases/download/weights/face_detection_short_range.onnx)
- [face_landmarker_Nx3x256x256.onnx](https://github.com/yakhyo/mediapipe-face-mesh-onnx/releases/download/weights/face_landmarker_Nx3x256x256.onnx)

## Bring your own model

Argon doesn't ship characters, because Live2D models are usually licensed by their creators. Please follow the license that came with your model, and keep the model folder where it is while Argon runs.

If you'd like to use your own face tracking model, Argon accepts any detector and landmarker pair that matches [the model specification](docs/Model-Specification.md). Put the face model folder under `assets/model/`, then choose it from the Model dropdown in App settings.

## Something not working?

Don't worry, most issues are quick to fix.

- **Your model doesn't show up:** check that its folder under `assets/character/` has exactly one `.model3.json` file. The [how-to guide](docs/Walktrough.md) shows the layout.
- **Your camera doesn't appear:** press **Rescan** in the Camera tab. The [how-to guide](docs/Walktrough.md) covers the camera steps. If it still doesn't show, please report it as a bug.
- **Tracking doesn't start:** check the face model in App settings, and see [the model specification](docs/Model-Specification.md) for what Argon accepts.
- **Tracking feels slow or a GPU fails:** try CPU or another GPU. See [Choosing a backend](#choosing-a-backend).
- **Known problems:** see [Known issues](docs/Known-Issue.md) for the list we are working through.

## Documentation

- [How to use Argon](docs/Walktrough.md): the full walkthrough, step by step.
- [Model specification](docs/Model-Specification.md): what face tracking models Argon accepts.
- [Known issues](docs/Known-Issue.md): what we know is not working yet.

## Credits

- [Ayagami](https://github.com/AyagamiDev/ayagami) loads and renders the Live2D model.
- `ort` and ONNX Runtime run the face tracking models.
- The face detection and landmark models come from [yakhyo's MediaPipe ONNX conversion](https://github.com/yakhyo/mediapipe-face-mesh-onnx).

## License

Argon is dual licensed under Apache-2.0 and MIT. See `LICENSE-APACHE` and `LICENSE-MIT`. Pick whichever works best for you.
