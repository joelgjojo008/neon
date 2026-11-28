# NEON//BREACH — Manual QA Checklist

Things that require a live human at a graphical terminal to verify qualitatively:

1. **Windowed / Fullscreen Feel**:
   - Launch `cargo run --release`. Verify smooth 60 FPS motion on menu -> combat -> upgrade draft -> pause -> game over.
   - Resize window or toggle Settings options; confirm UI layout remains readable at 1280x720 and 1920x1080 without overlap.
2. **Game Feel & Clarity**:
   - Confirm hitstop, camera look-ahead, trauma shake, and chromatic spike feel punchy without causing visual strain (`Photosensitivity-Safe` and `Screen Shake` toggles in Settings cleanly disable flashes/shake).
   - Verify Breach Mode slow-mo (`0.15x`), scan-line vignette, cursor countdown arc, range ring, and target selection card are legible under heavy combat.
3. **Audio Mix**:
   - Listen through Main Menu -> Combat -> Boss transition to confirm adaptive 3-layer procedural music crossfades smoothly without clicks, clipping, or harsh transients, and that Master/Music/SFX sliders in Settings scale output live.
4. **Control Responsiveness**:
   - Test both mouse+WASD and trackpad (Arrow-key aim) ergonomics, weapon scroll-wheel cycling, shotgun interruptible reload (`R` then early `LMB`), and SMG Perfect Vent (`R` immediately upon overheat).
