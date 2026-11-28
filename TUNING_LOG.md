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
- **Boss (The Architect)**: `1500 HP`, phase thresholds `66% / 33%`.
- **Fragments**: kill `1–3`, hack `2`, room clear `5`, elite `25`, boss `150`, win bonus `100`, death payout `50%`.
