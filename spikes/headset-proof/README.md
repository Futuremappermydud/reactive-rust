Throwaway mod for milestone 1. Plan: `docs/superpowers/plans/2026-12-27-headset-proof.md`

Requires Beat Saber 1.47.0 with BSML 0.7.1 installed (`libbsml.so` is linked dynamically).

```sh
export ANDROID_NDK_HOME="$HOME/Library/Android/sdk/ndk/27.3.13750724"
cargo ndk -t arm64-v8a -p 29 build --release
adb push target/aarch64-linux-android/release/libreactive_proof.so /sdcard/ModData/com.beatgames.beatsaber/Modloader/mods/
adb shell am force-stop com.beatgames.beatsaber && adb logcat -c
adb shell am start com.beatgames.beatsaber/com.unity3d.player.UnityPlayerGameActivity
adb logcat -v time | tee proof.log | grep reactive_proof
```

Keep the headset awake while it's on a desk, and undo that afterwards:

```sh
adb shell am broadcast -a com.oculus.vrpowermanager.prox_close
adb shell am broadcast -a com.oculus.vrpowermanager.automation_disable
```

After a crash:

```sh
adb logcat -b crash -d | $ANDROID_NDK_HOME/ndk-stack -sym target/aarch64-linux-android/release
```
