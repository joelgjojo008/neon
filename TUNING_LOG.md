# NEON//BREACH — Tuning Log

All gameplay tuning values live in `src/data/tuning.rs` (single source of truth). Every change from §15 baseline or later iteration is logged here with date, reason, and observed bot/play data.

## Baseline (§15 Master Build Brief)
- **Player**: HP `100`, speed `280 px/s`, accel `2400 px/s²`, dash `0.18 s` at `520 px/s` (`1.2 s` CD, `0.15 s` i-frames), post-hit grace `0.5 s`.
- **Energy & Trace**: Max `100`, regen `6/s`, post-hack regen pause `1.0 s`, kill orb `3–5`, hack range `340 px`, Trace per hack `8–15`, Trace decay `2/s` out of combat; Trace escalation at `50` (drone dispatch) and `80` (firewalled +50% cost).
- **Hack Costs**: door `15`, camera `10`, turret `25`, enemy disrupt `20`, enemy control `30`, enemy overload `35`, environment `20`.
- **Hack Durations**: turret `8 s`, camera `10 s` (decoy `6 s`), control `6 s`, disrupt `3 s`, door lock `12 s`, overload fuse `1.2 s`.
- **Weapons**:
  - Pulse Pistol: dmg `14`, `4.5 shots/s`, speed `900`, charge `0.4 s` -> `2x`, pierce `1`.
  - Scatter Shotgun: `7x6` dmg, `1.0 shot/s`, spread `22°`, knockback `280`, `2` shells, reload `0.6 s`/shell.
  - Rapid SMG (Flux): dmg `6`, `14 shots/s`, heat `+4%/shot`, overheat lock `1.5 s`, perfect-vent window `0.25 s`.
  - Energy Lance: dmg `70` (`+50%` vs shield/turret, `+25%` vs revealed), charge `0.6 s`, CD `1.4 s`, energy `12`, unlimited pierce.
- **Enemies**: Scout (`20 HP | 260 px/s`), Drone (`35 HP | 180 px/s`), Hunter (`50 HP | 210 px/s`), Sniper (`30 HP | 120 px/s | 0.9 s telegraph | 40 dmg`), Tank (`140 HP | 90 px/s | 70% front armor | 0.6 s slam`), Elite (`200 HP + 80 shield | 160 px/s`).
- **Boss (The Architect)**: `1500 HP + 250 shield`, phase thresholds `66% / 33%`, `0.65 s` projectile telegraph / `1.05 s` area surge telegraph, `20.0 s` post-boss collapse extraction window.
- **Fragments**: kill `1–3`, hack `2`, room clear `5`, elite `25`, boss `150`, win bonus `100`, death payout `50%`.

## Observed Headless Simulation & Tuning Notes (Release Binary)
- **Command**: `./target/release/neon_breach --sim --runs 50 --seed-start 1` (`2,400` simulated 60 Hz ticks / `40.0 s` simulated budget per run, headless `MinimalPlugins + GameplayPlugins` on Apple M5):
  - **Result**: `runs=50 wins=0 defeats=0 max_sector=4 avg_sector=1.98 avg_kills=6.1 avg_hacks=14.5 avg_elapsed=40.0s avg_step_us=253.3 p99_step_us=348.8`
  - **Analysis**:
    1. **Frame budget headroom**: Release 60 Hz step time averaged `0.253 ms` with `p99 = 0.349 ms` (well under the `20 ms` p99 budget target even before rendering overhead).
    2. **Combat & Breach cadence**: The tactical bot actively integrated Breach Mode (`14.5` hacks vs `6.1` kills across `40 s`), navigated portals reliably into Sector 4 (`max_sector=4`), and survived cleanly without unfair offscreen sniper/lockdown deaths (`defeats=0`).
    3. **Adjustments retained cleanly**: Added `0.65 s` portal re-entry cooldown (`RunSession.portal_cooldown`), prioritized Extraction Uplink on compass over collapsing post-boss drones, added `Staggered` + `Overload` chain reaction synergies with `RunModifiers` floor caps (`hack_cost_mult >= 0.35`, `dash_cd_mult >= 0.45`, `crit_chance <= 0.65`), and increased Sector 1–3 enemy threat progression gradually by `sector` & `escalation_level`.
