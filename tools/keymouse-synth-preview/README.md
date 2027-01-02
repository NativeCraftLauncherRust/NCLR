# Native key/mouse synth simulator preview

This is a **standalone UIKit simulator harness**, not the game. It links the
same `ios/NCLRKeyMouseSynthView.m` and `ios/NCLRKeyMouseSynth.m` files the
launcher uses and scripts four fingers (joystick → W+D, jump → Space, attack →
mouse-left, world drag → look). The debug HUD prints the standard events the
host would feed into the engine's C ABI; pressed highlights and the joystick
thumb are painted by the native view.

Why a harness? The real game needs the Horizon static library, iOS device build
and local Minecraft assets. This lets the shell view be inspected and
regression-tested on the booted iPad simulator without touching those assets.

```sh
bash tools/keymouse-synth-preview/build-preview.sh /tmp/nclr-native-synth-preview.png
```

The script installs/launches `org.nclr.keymouse-synth-preview` on the booted
simulator and takes a screenshot after the scripted gesture is down. Evidence
screenshot: [`docs/input-synthesis/native-synth-preview.png`](../../docs/input-synthesis/native-synth-preview.png).

What it does **not** prove: that the real engine consumes the events correctly
on a device, device input latency, or menu/mode transitions. Those remain in the
device acceptance matrix in `docs/input-synthesis/goal.md`.
