# How to use Argon

Welcome. This guide takes you from first launch to a model that follows your
face. It follows the tabs in the settings window, so you can take it one step
at a time.

## 1. First launch

Start Argon once. It creates an `assets/` folder beside the program, with a
`model/` folder inside it.

```text
assets/
  model/
```

The `model/` folder holds the face tracking files. If you installed from a
release, Argon includes them, so you do not need to download anything. If the
`mediapipe/` folder is missing, unpack the release again.

Argon keeps your settings in `settings.toml`. To open its folder, go to
**App settings > Advanced > Settings** and click **Open file location**.

## 2. Add your model

Put your Live2D model in its own folder under `assets/character/`:

```text
assets/
  character/
    my-model/
      my.model3.json
      my.moc3
      texture_00.png
```

Each character folder needs exactly one `.model3.json` file. The file name can
be anything, and folder names with spaces are fine.

Start Argon again, or open the **Model** tab. Your model appears as a card in
the list.

## 3. Render your model

1. Open the **Model** tab.
2. Click your model's card. The border lights up when it is selected.
3. Click **Render model**. The button is grey until you pick a card.

Tip: **Show model folder** opens `assets/character/` in your file manager.
Clicking **Render model** again on the model that is already showing turns it
off.

## 4. Start the camera

1. Open the **Camera** tab.
2. Open the camera dropdown and pick your camera.
3. Click **Start camera**.
4. Tick **Preview** if you want to see the camera image with the tracking dots.

If your camera is not in the list, click **Rescan**. If it still does not show
up, report it as a bug. We would rather hear about it.

If you want the camera to start with Argon, tick **Start camera automatically
when Argon opens**.

## Model settings

The **Model settings** tab has two sections.

**Background** lets you choose a background image or video for the model. Click
**Choose background** to pick one, **Clear background** to remove it, and
**Reset view** to put the model back in the default position.

**Expressions** lists every expression Argon finds in your model. Use the
search box to find one.

- Each expression has a key button, for example `Q (focus only)`. Click it and
  press a key to bind that expression. The key you set appears on the button.
- Click **Try** to turn the expression on. The row border lights up while it is
  on. Click **Try** again to turn it off.
- **Clear all expressions** turns off every active expression.
- **Ctrl+Shift+Delete** is the default key for the same clear action. You can
  change it with the **Set keybind** button next to **Clear all expressions**.

A bare letter or number only works while Argon has focus. On Windows, a key
with a modifier can also work as a global hotkey when another app has focus.

## App settings

The **App settings** tab has five sections.

**Face tracking**

- **Face tracking runs on**: choose **Auto**, **CPU** or a GPU. Auto is usually
  the best choice. A GPU is faster, and CPU works on every computer. Changes
  apply right away.
- **Model**: the face tracking model in use. Click **Rescan** after you add a
  new `.onnx` file under `assets/model/`.
- **Movement smoothing**: **Low** reacts fastest. Higher settings are steadier
  but react a little later.

**Performance**

- **Performance mode**: **Battery saver** uses less power, **Balanced** sits in
  the middle, and **Smooth** looks best but uses more.
- **Warn when FPS drops below**: when the FPS falls under this number, the
  counter flashes red. The default is 24.

**Effects**

- **Auto blink**: the model blinks on its own when you are not blinking, and
  when a blink is detected.
- **Blink detection**: choose how sensitive blink detection is.
- **Recenter**: re-reads your face position from the camera. Use it when the
  model is not looking straight ahead.

**Display**

- **Show FPS**: shows the frame rate on the previews.
- **Highlight low FPS**: flashes the FPS counter red when it drops too low.
- **Max texture size**: higher keeps more detail when you zoom in, but uses
  more memory. Use Low on weak PCs. This setting applies the next time the
  model loads.

**Advanced**

- **Settings** and **Assets**: open the folder where Argon keeps its settings
  and your assets.
- **Verbose logs**: turn on detailed logging. It applies the next time Argon
  starts.
- **Restore defaults**: resets all settings, saved choices and expression keys.
  Click it once, then click **Confirm restore** to finish. This cannot be
  undone.

## You're ready

Load your model, start the camera, and give it a moment to find your face. The
model should follow you. If something is off, the [known issues](Known-Issue.md)
list is the first place to look.
