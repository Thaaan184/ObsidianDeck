# ObsidianDeck Design System (`DESIGN.md`)

## Direction & Craft Dials
- **Mode:** Operate (high-clarity administrative tool UI crafted with editorial typographic discipline and tactile motion).
- **Identity:** Obsidian Industrial Ops, rooted in the true neutral OKLCH obsidian surfaces (`oklch(0.115 0.002 286)` / `#0E0E11`), specular hairline elevation rings, and expo-out Motion choreography of `style.ai.id`.
- **Dials:** `ENERGY 2` (composed dark obsidian with asymmetric editorial sign-in stage and restrained emerald focal accents), `RHYTHM 2` (clear hierarchy across display titles, telemetry strips, segmented controls, and console well), `MOTION 2` (`motion/react` `layoutId` shared-element tabs & sidebar indicator, tactile copy morphs, and smooth exponential arrivals, honoring `prefers-reduced-motion`).

## Design Decisions & Written Reasons (R-31)
- **True Neutral Obsidian OKLCH Surfaces:** Anchored on `#0E0E11` (`oklch(0.115 0.002 286)`) instead of generic blue-slate `#0f172a` so the UI has rich neutral obsidian depth with zero purple or cyan AI slop. Warm Stone Light mode (`#F7F6F2` / `#FFFFFF`) delivers matching clarity in daylight.
- **Typography & Fractional Weights:** Self-hosted `Plus Jakarta Sans Variable` enables fractional weights (`450` on compact pills, `550` on labels, `650`–`750` on display headings) paired with `-0.032em` display tracking, `text-wrap: balance`, and `JetBrains Mono` (`tabular-nums`) exclusively for telemetry, ports, IDs, and ANSI console output.
- **Specular Hairline Depth:** Cards replace heavy gray borders with 1px hairline inset rings (`box-shadow: inset 0 0 0 1px var(--ring-subtle)`) lifting cleanly on hover (`--ring-hover`), while floating command bars, segmented active pills, and modal surfaces carry a 1px top specular highlight (`inset 0 1px 0 0 rgba(255,255,255,0.09)`).
- **Atmospheric Depth Without Neon Slop:** Only the Login showcase surface uses a subtle obsidian-silk multi-radial layer and 1.5% micro-grain SVG noise (charcoal + restrained emerald edge light) to frame the product identity without cluttering operational tables or console logs.
- **Glassmorphism Dose Cap:** Applied solely to the desktop (`>= 1024px`) top command bar and the `Ctrl+K` command palette backdrop (`backdrop-filter: blur(28px) saturate(185%)`), stripped to solid fills below `1024px` to eliminate mobile GPU flicker.
- **Motion Thesis (`impeccable` Animate):**
  - *Continuity:* `motion/react` `layoutId` sliding pills for `SegmentedTabs` (`240ms`, `[0.22, 1, 0.36, 1]`) and sidebar active indicator.
  - *Feedback:* `CopyButton` morphs `Copy` -> `Check` via `AnimatePresence`; interactive cards glide `-2px` on hover; arrow cues shift `2px`–`3px`.
  - *Safety:* Root `<MotionConfig reducedMotion="user">` disables spatial motion when OS reduced motion is active while preserving opacity/state clarity.
