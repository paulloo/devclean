# Design System: DevClean — High-Tech Precision Disk Governance Cockpit

## 1. Visual Theme & Atmosphere
A razor-sharp, ultra-minimalist, high-tech engineering cockpit built for AI-native developers. The atmosphere blends the tactile precision of Teenage Engineering hardware instruments with the dark-mode clarity of Linear and Vercel: calm obsidian surfaces, hairline 1px structural grids, luminous tabular telemetry, and zero decorative noise.

- **Density:** Precision Cockpit Balanced (6.5/10) — dense enough to surface multi-drive capacity, lossless migration pipelines, and L1/L2/L3 risk tiers at a glance, yet airy enough that every interactive control has generous breathing room.
- **Variance:** Offset Asymmetric (6/10) — asymmetric split command header (live drive telemetry on the left, single high-impact action pod on the right), never symmetrical 3-column generic card grids.
- **Motion:** Fluid Precision (6/10) — spring-damped transitions, subtle live pulse dot on active telemetry, and animated SVG disk arc/flow connectors.

## 2. Color Palette & Roles
Strict single-accent dark neutral system. Zero pure black (`#000000`), zero purple/blue AI neon, zero outer neon glow shadows.

- **Obsidian Canvas** (`#0B0D10`) — Primary application background surface.
- **Graphite Surface** (`#12161C`) — Elevated panels, sidebar rail, and interactive list containers.
- **Slate Panel** (`#181D25`) — Hover states, active segmented controls, and subtle recessed wells.
- **Hairline Grid** (`rgba(255, 255, 255, 0.08)`) — Crisp 1px structural borders and dividers.
- **Hairline Active** (`rgba(255, 255, 255, 0.16)`) — Focused borders and interactive card hover edges.
- **Crisp Titanium** (`#F4F6F8`) — Primary display headlines, metric readouts, and active labels.
- **Cool Ash** (`#8B95A5`) — Secondary descriptions, path hints, and inactive navigation items.
- **Dim Steel** (`#555F70`) — Tertiary metadata, timestamps, and disabled states.
- **Precision Emerald** (`#10B981`, hover `#059669`, subtle fill `rgba(16, 185, 129, 0.12)`) — Single primary accent for primary CTAs, active NTFS Junction links, L1 safe indicators, and reclaimed space readouts.
- **Thermal Amber** (`#D97706`, subtle fill `rgba(217, 119, 6, 0.12)`) — Semantic status only: L2 review items, process-locked warnings, and drives above 75% capacity.
- **Signal Crimson** (`#DC2626`, subtle fill `rgba(220, 38, 38, 0.12)`) — Semantic status only: system drive (C:) critical >88% capacity alert and irreversible Purge confirmation.

## 3. Typography Rules
- **Display & Headings:** `Space Grotesk`, `PingFang SC`, `Microsoft YaHei UI`, sans-serif — tight letter-spacing (`-0.025em`), medium-to-semibold weights (`500`–`600`), hierarchy driven by contrast and weight rather than oversized text.
- **Body & UI Labels:** `Plus Jakarta Sans`, `PingFang SC`, `Microsoft YaHei UI`, sans-serif — clean 13px–14px UI labels, relaxed line-height (`1.5`), max 60ch for any explanatory copy.
- **Telemetry & Code:** `JetBrains Mono`, `Cascadia Code`, ui-monospace, monospace — mandatory for ALL byte counts (`48.2 GB`), percentages (`89.4%`), drive letters (`C:`, `D:`), filesystem paths, NTFS Junction arrows, and SHA-256 manifest hashes, always with `font-variant-numeric: tabular-nums`.
- **Banned:** `Inter`, generic serif fonts, decorative display scripts.

## 4. Component Stylings
- **Primary & Secondary Buttons:** Crisp 8px (`0.5rem`) corner radius, flat solid fill (`#10B981` with `#06130E` dark ink text for highest legibility) for the single primary CTA per view; hairline ghost (`1px solid rgba(255,255,255,0.12)`) for secondary actions. Tactile `translateY(1px)` press feedback on `:active`. Zero outer neon glow.
- **Drive Telemetry Strip:** High-tech horizontal segmented capacity bar showing real `C:` and secondary drives (`D:`, `E:`) side-by-side, with animated fill transitions, exact free/total monospace figures, and clear `SYS` / `TARGET` pills.
- **Lossless Migration Pipeline Cards:** Structured horizontal rows separated by 1px hairline dividers (`border-top`) rather than heavy nested cards. Each row visualizes: `[Category Dot] Asset Name & Size (Mono)` → `[C:\... ──[NTFS Junction]──▶ D:\DevClean-Migrated\...]` → `[One-Click Migrate / Rollback Button]`. Locked items show inline amber process badges (e.g. `Cursor.exe 运行中`) instead of hidden tooltips.
- **Interactive Space Lens:** Segmented proportional horizontal allocation bar with click-to-filter categories (`AI Models`, `Packages`, `Artifacts`, `IDE`, `System`), giving instant visual comprehension without cluttered treemaps.
- **Modals & Confirmation Drawers:** Minimalist dark glass backdrop (`rgba(11, 13, 16, 0.76)` + `backdrop-filter: blur(12px)`), 12px radius (`0.75rem`), hairline border, concise consequence summary, and clear reversible vs. irreversible distinction.
- **Loading States:** Sleek dark shimmer skeletons matching row geometry and thin top telemetry scan progress bar — never generic spinning circles.

## 5. Layout Principles
- **App Shell:** Fixed slim left navigation rail (`208px` desktop, collapsible) + fluid main telemetry viewport (`max-width: 1280px` centered inside scroll container).
- **Minimalist Information Architecture (5 Views Only):**
  1. `空间中枢` (Command Hub: Real C:/D: drive telemetry + reclaimable & migratable split + interactive space bar + quick actions)
  2. `无损搬家` (Lossless Migration Studio: Target drive selector + AI/Dev heavy asset list + live copy/junction progress + one-click rollback)
  3. `极速清理` (Smart Clean: L1/L2/L3 grouped candidates + one-click L1 clean + instant "Reclaim Space" bar)
  4. `项目与环境` (Projects, Orphan Git Worktrees & WSL2/Docker read-only telemetry)
  5. `审计与回滚` (Quarantine batches, Migration manifests with SHA-256 verification, and Settings drawer)
- **CSS Grid First:** Clean 12-column and asymmetric 2-column CSS Grid layouts (`1.4fr 1fr`). Zero overlapping elements; every data point occupies its own spatial zone.

## 6. Motion & Interaction
- **Easing:** Spring-inspired deceleration `cubic-bezier(0.22, 1, 0.36, 1)` (`180ms` micro, `320ms` panel).
- **Hardware-Accelerated Only:** Animate exclusively `transform` and `opacity` (plus SVG `stroke-dashoffset` for telemetry arcs).
- **Perpetual Micro-Interactions:** Subtle breathing status indicator dot (8px) on active scan/migration pipelines; smooth animated progress rail during live file transfer.
- **Interaction-First:** Zero multi-step wizards where one click suffices. Every primary action is reachable in 1 click from the viewport, with reversible safety built into the backend.

## 7. Anti-Patterns (Banned)
- No emojis anywhere in UI chrome (use crisp 1.5px stroke monochrome SVG icons).
- No `Inter` font.
- No pure black (`#000000`) or bright white glaring cards.
- No purple/blue AI neon gradients or glowing box-shadows.
- No generic 3-column equal marketing cards.
- No fabricated metrics or fake percentages — every number is bound directly to real Tauri IPC responses.
- No verbose paragraph explanations inside primary views — keep copy telegraphic and high-signal.
