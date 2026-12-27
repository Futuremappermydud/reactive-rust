# Headset Proof Results (Milestone 1)

- **Date:** 27 December 2026
- **Device:** Steam Frame (Valve Lepton 14 Android container, `ro.product.model = Lepton`, 72 Hz)
- **Game & mods:** Beat Saber `1.47.0_38915`, Scotland2 0.2.0, BSML 0.7.1, Flamingo, plus `FrozenAlex/bs-mcp` + `GraphicsTweaks` for automated menu/gameplay control

## Checklist ("Done when")

| Check | Result | Evidence from logcat |
|---|---|---|
| BSML mod menu button calls into Rust and opens the view | **Passed** | `Loaded mod ... with: 0`, all 5 `Proof:` buttons appeared in `MenuButtonsViewController`, `Proof: open` built and presented the view (`view built`) with title and interactable `BackButton` |
| Pointer events logged (`Enter`, `Exit`, `Down`, `Up`, `Click`, `InitializePotentialDrag`, `Scroll`) | **Passed** | Both `execute` and `table` logged every event with matching coordinates: e.g. `OnPointerEnter via execute: pointer -1 local (-19.1, 8.8) ...`, `OnPointerDown`, `OnPointerUp`, `OnPointerClick`, `OnScroll ... scroll (0.99, -0.16)`, `OnPointerExit` |
| Frame hook doesn't miss a frame in menu, song, or pause | **Passed** | Menu: `frames scene=MainMenu calls=361 skipped=0 repeated=0 us=4.0`; gameplay & pause (`$100 Bills`): `frames scene=GameCore calls=360 skipped=0 repeated=0 us=3.5`–`4.4` |
| Survives 20 open/close rounds and 1 soft restart | **Passed** | `round 1 of 20: opened and closed` through `round 20 of 20: opened and closed` with zero `game error` and no duplicate `view built`; after `Proof: restart`, `Proof: open` logged a second `view built` and closed cleanly via `BackButton` |
| Intentional panic inside BSML callback is logged and game survives | **Passed** | `panic: panicked at 'on purpose', src/lib.rs:43:13` / `Proof: panic: panicked`; game stayed alive in `MainFlowCoordinator` at 72 Hz |
| Game-call timings measured (3rd warmed-up run) | **Passed** | See table below |

## Timings (3rd warmed-up `Proof: measure` run)

| Operation | First | Median | Per call |
|---|---|---|---|
| 1,000 position writes (`set_anchoredPosition`) | 0.054 ms | **0.053 ms** | 0.053 µs |
| 1,000 color writes (`set_color`) | 0.085 ms | **0.083 ms** | 0.083 µs |
| 1,000 text measurements (`GetPreferredValues`) | 3.108 ms | **3.371 ms** | 3.37 µs |
| 100 new labels (`CurvedTextMeshPro` + destroy) | 12.662 ms | **4.244 ms** | 42.4 µs |
| Frame hook overhead (menu, idle) | — | **3.7–5.0 µs** | — |
| Frame hook overhead (gameplay & pause) | — | **3.5–4.4 µs** | — |

- `repeated` was `0` across menu, gameplay, and pause windows.
- Position and color writes are >250× faster than the 15 ms / 1,000 budget from section 5.12 (50 animated properties take ~0.004 ms of il2cpp call time).

## Input decision

- **Chosen mechanism: Way 1 (`EventTrigger.Execute` hook via Flamingo).** `Execute` is 244 bytes long, installed cleanly, and delivered every pointer event with zero overhead on non-UI objects.
- **Proven fallback: Way 2 (method-table replacement).** Scanning `0..vtable_count` replaced both the interface slots (`4..14`) and the class's own slots (`21..35`) and received identical events, so we have a pure-Rust fallback ready if a future game update ever shrinks `Execute`.
- **Coordinates:** `InverseTransformPoint(worldPosition)` (`local`) matches the 40 × 20 box bounds accurately (e.g. `(-19.1, 8.8)` near top-left). `screenPosition` in Unity's VR pointer raycast is in world-like meters (`(-0.6, 1.5)`), so Milestone 5 should use `local`.

## Surprises & findings for Milestones 5 and 6

1. **Back button requires `ScreenSystem.SetBackButton(true, true)`:** Calling `FlowCoordinator.set_showBackButton(true)` after `PresentViewController` only updates the `_showBackButton` backing field — the back button stays hidden until `flow._screenSystem.SetBackButton(true, true)` is called (and `set_showBackButton(false)` before `DismissViewController`).
2. **`Execute` fires for non-pointer events with null `BaseEventData`:** Right after `OnPointerClick`, Unity dispatches non-pointer events (like `Select`) where `BaseEventData` can be null, and `quest_hook`'s `Gc::cast::<PointerEventData>()` returns `Ok(Gc::null())`. Always filter `EventTriggerType` to pointer events and check `event.is_null()` before dereferencing.
3. **`MenuTransitionsHelper` is not a `UnityEngine.Object` in 1.47.0:** It is a plain Zenject-injected `Il2CppObject`, so `Resources::FindObjectsOfTypeAll` returns null and `Object::FindObjectOfType` throws. Access it via `MainFlowCoordinator._menuTransitionsHelper`.
4. **Harmless Scotland2 warning on late-only Rust mods:** Because `libreactive_proof.so` links `libbsml.so` and exports only `setup` + `late_load` (not `load`), Scotland2 logs a benign warning that `dlsym("load")` resolved into `libbsml.so`, then calls `late_load` normally.
