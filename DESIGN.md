# ObsidianDeck Design System (`DESIGN.md`)

## Direction & Craft Dials
- **Mode:** Operate (high-clarity administrative tool UI where scanability, state accuracy, and keyboard speed outrank decorative spectacle).
- **Identity:** Obsidian Industrial Ops, adapted from the low-chrome obsidian surface discipline and hairline ring depth of `style.ai.id`.
- **Dials:** `ENERGY 1` (restrained operational surface), `RHYTHM 2` (consistent shell with focused content hierarchy breaks), `MOTION 1` (fast 150-220ms state transitions, zero ambient loops).

## Design Decisions & Written Reasons (R-31)
- **Color polarity:** Dark-first obsidian (`#0E1012` / `#16191D`) paired with a complete Warm Stone light mode (`#F6F5F1` / `#FFFFFF`). Server consoles and long admin sessions sit more comfortably on low-glare obsidian, while daylight environments remain legible through a verified high-contrast light scheme.
- **One deliberate accent:** Emerald (`#10B981` in dark, `#047857` in light) reserved exclusively for primary CTAs, active navigation selection, and online states, keeping operational warnings (`#FBBF24` / `#92400E`) and crash/destructive signals (`#F87171` / `#B91C1C`) unambiguous.
- **Surface depth without border noise:** Cards and panels use 1px hairline inset rings (`box-shadow: inset 0 0 0 1px var(--ring-subtle)`) and subtle top specular highlights (`inset 0 1px 0 0 rgba(255,255,255,0.08)`) on the desktop command bar and modal dialogs, avoiding heavy borders and floating shadows everywhere.
- **Glassmorphism dose cap:** Applied solely on the desktop (`>= 1024px`) top command bar and the `Cmd+K` command palette dialog backdrop (`backdrop-filter: blur(20px) saturate(160%)`), stripped to solid fills below `1024px` to prevent mobile GPU flicker.
- **Typography:** `Plus Jakarta Sans` (weights 400 to 700, fixed rem scale, `-0.025em` heading tracking) for crisp operational labels and titles; `JetBrains Mono` with `tabular-nums` strictly for numeric telemetry, ports, container IDs, and audit/terminal output.
- **Segmented pill filters:** Pill-shaped tablists with smooth active indicator (`220ms cubic-bezier(0.22, 1, 0.36, 1)`) and inline numeric counts so server/user states scan in one glance.
- **Motion:** Transitions use `cubic-bezier(0.16, 1, 0.3, 1)` (`160ms` hover, `220ms` segmented tabs/drawers) and disable completely under `prefers-reduced-motion: reduce`.
- **Brand mark:** Geometric isometric obsidian-facet cube SVG paired with the `ObsidianDeck` wordmark, linking directly to the product name without decorative clipart.

## Verified WCAG AA+ Color Tokens

### Obsidian Dark (Default / `color-scheme: dark`)
| Token | Hex | Purpose & Verified Contrast |
|---|---|---|
| `--bg-canvas` | `#0E1012` | App canvas (`17.26:1` with `--text-primary`) |
| `--bg-surface` | `#16191D` | Cards, sidebar, table panels (`15.96:1` with `--text-primary`) |
| `--bg-elevated` | `#1D2127` | Modal dialogs, popovers, hover surfaces |
| `--text-primary` | `#F2F4F3` | Primary copy, headings, metrics |
| `--text-muted` | `#9DA7B1` | Secondary labels, timestamps (`7.22:1` on surface) |
| `--accent` | `#10B981` | Primary CTA fill (`7.17:1` with `#061910` button ink) |
| `--accent-text` | `#34D399` | Online badge & active accent text (`9.17:1` on surface) |
| `--warn-text` | `#FBBF24` | Sleeping / caution state (`10.56:1` on surface) |
| `--danger-text` | `#F87171` | Crashed / OOM / destructive state (`6.37:1` on surface) |
| `--ring-subtle` | `rgba(255, 255, 255, 0.08)` | Hairline inset card ring |
| `--ring-hover` | `rgba(255, 255, 255, 0.16)` | Interactive hover ring |

### Warm Stone Light (`color-scheme: light`)
| Token | Hex | Purpose & Verified Contrast |
|---|---|---|
| `--bg-canvas` | `#F6F5F1` | App canvas (`16.49:1` with `--text-primary`) |
| `--bg-surface` | `#FFFFFF` | Cards, panels (`17.99:1` with `--text-primary`) |
| `--bg-elevated` | `#EFEDE7` | Sidebar, secondary controls, table headers |
| `--text-primary` | `#14171A` | Primary copy, headings, metrics |
| `--text-muted` | `#525A62` | Secondary labels, timestamps (`7.01:1` on surface) |
| `--accent` | `#047857` | Primary CTA fill (`5.48:1` with `#FFFFFF` button ink) |
| `--accent-text` | `#047857` | Online badge & active accent text (`5.48:1` on surface) |
| `--warn-text` | `#92400E` | Sleeping / caution state (`7.09:1` on surface) |
| `--danger-text` | `#B91C1C` | Crashed / OOM / destructive state (`6.47:1` on surface) |
| `--ring-subtle` | `rgba(20, 23, 26, 0.09)` | Hairline inset card ring |
| `--ring-hover` | `rgba(20, 23, 26, 0.18)` | Interactive hover ring |
