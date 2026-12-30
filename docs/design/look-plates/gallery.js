/* Collet Look-Plates Studio Controller
 * Manages live Sanzo Wada palette switching, instrument/study routing,
 * state toggles, side-by-side overview, magnified cell-window crops, and 1x1 grid overlay.
 */

(function () {
  const G = window.COLLET_PLATES.gauge;
  const S = window.COLLET_PLATES.seam;
  const R = window.COLLET_PLATES.stride;

  const CATALOG = {
    gauge: {
      label: 'gauge',
      subtitle: 'System & Grove Observatory',
      studies: [
        {
          id: 'g1',
          code: 'G1',
          title: 'Broadsheet Instrument',
          surface: 'G1 / Broadsheet Telemetry (Wada 263)',
          headline: 'Calm telemetry, zero htop noise.',
          rationale:
            'Replaces the legacy wall of bracketed [████░░░░] bars with a 2-folio surface horizon: a 1-line verdict ("alder-dev holds 5 of 8 active cores"), stacked proportional usr/sys/io and groves/apps/cache bars, an 8-core musical equalizer, inline 4-cell load bars in the process ledger, and Strop’s #2F4149 + copper ▌ selection rail. Copper is reserved strictly for selection, hot load (≥80%), and keycaps.',
          contract:
            'Pure <code>CellGrid</code> (120×31): <code>planes.surface</code> recessed horizon + hairline <code>─</code>/<code>│</code> dividers + 8-level <code>█▉▊▋▌▍▎▏</code> &amp; <code>▁▂▃▄▅▆▇█</code> glyphs + Strop whole-chord keycap rail.',
          variants: [
            { id: 'concept', label: 'Concept (v0.2)', draw: () => G.drawGaugeG1('default'), source: 'Study G1 · Broadsheet Instrument' },
            { id: 'v010', label: 'Actual v0.1.0', draw: () => G.drawGaugeV010(), source: 'Actual v0.1.0 (crates/collet-proc/src/view.rs)' },
            { id: 'signal', label: 'Signal Bar (k)', draw: () => G.drawGaugeG1('signal'), source: 'Study G1 · Safe pidfd Signal Bar' },
          ],
          crops: [
            {
              label: 'Actual v0.1.0 · ASCII bars & ▶ marker',
              draw: () => G.drawGaugeV010(),
              rect: [0, 1, 46, 6],
            },
            {
              label: 'Study G1 · Stacked Wada horizon & ▌ rail',
              draw: () => G.drawGaugeG1('default'),
              rect: [0, 2, 46, 6],
              highlight: true,
            },
          ],
        },
        {
          id: 'g2',
          code: 'G2',
          title: 'Split Atelier & Dossier',
          surface: 'G2 / Process Tree + Docked Dossier',
          headline: 'Inspect without losing the tree.',
          rationale:
            'Built for 16–64 core workstations: collapses top telemetry into a 2-row high-core sparkline ribbon, keeps the F5 genealogy tree visible on the left, and docks a live Process Dossier on the right surface plane—complete with a 60s CPU history sparkline, cgroup v2 path, PSS/RSS/Swap fractional bars, open FDs, and a safe pidfd signal dock.',
          contract:
            'Pure <code>CellGrid</code> (120×31): vertical hairline <code>│</code> split at col 73 (collapses to bottom drawer below 104 cols); <code>pidfd</code> start_ticks prevents PID-reuse race signals.',
          variants: [
            { id: 'default', label: 'Tree + Dossier', draw: () => G.drawGaugeG2('default'), source: 'Study G2 · F5 Tree + Docked Dossier' },
            { id: 'signal', label: 'pidfd Armed (k)', draw: () => G.drawGaugeG2('signal'), source: 'Study G2 · pidfd SIGTERM Preview' },
          ],
          crops: [
            {
              label: 'F5 Genealogy · ▌ selection on rustc',
              draw: () => G.drawGaugeG2('default'),
              rect: [0, 10, 52, 5],
            },
            {
              label: 'Docked Dossier · 60s sparkline & PSS/RSS',
              draw: () => G.drawGaugeG2('default'),
              rect: [74, 17, 45, 5],
              highlight: true,
            },
          ],
        },
        {
          id: 'g3',
          code: 'G3',
          title: 'Groves, Ports & --summary',
          surface: 'G3 / Grove Folio · F6 Sockets · --summary',
          headline: 'Groves as first-class citizens.',
          rationale:
            'A Podman grove is never a black box: G3a rolls every grove up into a collapsible surface folio with its live memory/core budget bar (4.6/8G · 5/6c) and indented member tree. G3b (F6 Ports) flags wildcard binds cleanly in Cinnamon warn while mapping socket inodes to pidfd owners. G3c (--summary) renders a crisp 6-line specimen sheet directly in scrollback.',
          contract:
            'Pure <code>CellGrid</code> + <code>SGR 39/49</code> inline emitter for <code>--summary</code>. Zero floats: every bar uses integer basis-point arithmetic verified in Lean 4.',
          variants: [
            { id: 'groves', label: 'Grove Folio (G)', draw: () => G.drawGaugeG3Groves(), source: 'Study G3a · Grove Observatory (G)' },
            { id: 'ports', label: 'F6 Listening Ports', draw: () => G.drawGaugeG3Ports(), source: 'Study G3b · Listening Sockets (F6)' },
            { id: 'summary', label: '--summary (6-line)', draw: () => G.drawGaugeG3Summary(), source: 'Study G3c · Inline 6-line --summary' },
          ],
          crops: [
            {
              label: 'Grove Rollup · Budget bar & member tree',
              draw: () => G.drawGaugeG3Groves(),
              rect: [0, 7, 56, 5],
              highlight: true,
            },
            {
              label: 'F6 Ports · Wildcard warn & grove tag',
              draw: () => G.drawGaugeG3Ports(),
              rect: [0, 4, 56, 5],
            },
          ],
        },
      ],
    },
    seam: {
      label: 'seam',
      subtitle: 'Diff, Pager, Hex & Data Sink',
      studies: [
        {
          id: 's1',
          code: 'S1',
          title: 'Wada Folio Split',
          surface: 'S1 / Press Split Diff & Grouped File Rail',
          headline: 'Quiet ink, surgical intraline.',
          rationale:
            'Groups changed files under a shared directory heading on the left surface rail (zero repeated prefixes) with a balanced add/del bar. In the split pane, Wada Plate 263 keeps types in cool Turquoise (#B5DECC) and keywords in Slate Blue (#A9C3CF) so copper stays exclusively on the active hunk rail ▌. Empty paired rows use a whisper-quiet · margin instead of loud ░░░ walls.',
          contract:
            'Pure <code>CellGrid</code> (120×31): invariant center hairline <code>│</code> divider with grapheme-safe <code>›</code> clipping, WCAG ≥4.5:1 syntax clamping over diff washes.',
          variants: [
            { id: 'split', label: 'Split Diff', draw: () => S.drawSeamS1('default'), source: 'Study S1 · Press Split Diff' },
            { id: 'sidebar', label: 'File Rail Focused (Tab)', draw: () => S.drawSeamS1('sidebar'), source: 'Study S1 · File Rail Focused' },
          ],
          crops: [
            {
              label: 'Left File Rail · Directory grouping & ▌ active',
              draw: () => S.drawSeamS1('default'),
              rect: [0, 2, 29, 7],
            },
            {
              label: 'Split Intraline · Turquoise types, calm wash',
              draw: () => S.drawSeamS1('default'),
              rect: [29, 2, 56, 6],
              highlight: true,
            },
          ],
        },
        {
          id: 's2',
          code: 'S2',
          title: 'Unified & --pick-hunk',
          surface: 'S2 / Editorial Review Sheet (--pick-hunk)',
          headline: 'Curate patches hunk by hunk.',
          rationale:
            'Full-width unified review with top-rail hunk progress dots (● ● ○), explicit per-hunk checkboxes (● copper staged / ○ faint skipped), dual line-number gutters, vertical change rails ┃, and centered typographic context bands (··· 42 unchanged lines · z to expand ···). Toggle Search Active to inspect Wada flash/pair match highlighting.',
          contract:
            'Pure <code>CellGrid</code> (120×31): O(log B + H) virtual block lookup, zero full-file layout, deterministic patch emission to stdout on Enter.',
          variants: [
            { id: 'pick', label: '--pick-hunk Review', draw: () => S.drawSeamS2('default'), source: 'Study S2 · Unified Multi-Hunk Review' },
            { id: 'search', label: 'Search Hits (/frac)', draw: () => S.drawSeamS2('search'), source: 'Study S2 · Live Search Match Highlight' },
          ],
          crops: [
            {
              label: 'Marked Hunk Header & Collapsed Context',
              draw: () => S.drawSeamS2('default'),
              rect: [0, 2, 62, 5],
              highlight: true,
            },
            {
              label: 'Live Search · Flash active hit vs pair hits',
              draw: () => S.drawSeamS2('search'),
              rect: [12, 4, 54, 6],
            },
          ],
        },
        {
          id: 's3',
          code: 'S3',
          title: 'Universal Sink (Hex / JSON / Table)',
          surface: 'S3 / Hex · JsonStream Tree · Auto-Table',
          headline: 'One sink for bytes, trees, and tables.',
          rationale:
            'Three universal non-diff sinks rendered with the same Sanzo Wada restraint: S3a (--hex) silences 0x00 bytes to faint, collapses contiguous zero-runs, and docks a live byte-decode strip; S3b folds streaming gauge --jsonl trees with JSONPath breadcrumbs; S3c turns hyperfine and duckdb JSON into inline non-alt-screen specimen tables with relative fractional bars.',
          contract:
            'Pure <code>CellGrid</code> + <code>render_inline</code> (SGR 39/49 ground inheritance). O(1) hex row bijection (<code>offset = row * 16</code>) proved in Lean 4.',
          variants: [
            { id: 'hex', label: 'seam --hex', draw: () => S.drawSeamS3Hex(), source: 'Study S3a · Columnar Hex Inspector' },
            { id: 'json', label: 'gauge --jsonl | seam', draw: () => S.drawSeamS3Json(), source: 'Study S3b · Streaming JSONL Tree' },
            { id: 'table', label: 'hyperfine / duckdb --inline', draw: () => S.drawSeamS3Table(), source: 'Study S3c · Inline Auto-Table Sink' },
          ],
          crops: [
            {
              label: 'seam --hex · 0x00 silencing & collapsed zero-run',
              draw: () => S.drawSeamS3Hex(),
              rect: [0, 3, 66, 6],
              highlight: true,
            },
            {
              label: 'hyperfine --inline · Winning 1.00× & frac bars',
              draw: () => S.drawSeamS3Table(),
              rect: [58, 4, 56, 5],
            },
          ],
        },
      ],
    },
    stride: {
      label: 'stride',
      subtitle: 'Prompt, 2D Vi Editor & Drawers',
      studies: [
        {
          id: 'r1',
          code: 'R1',
          title: 'Wada Kiln Stamp + Stage C',
          surface: 'R1 / Hanko Kiln Stamp · 2D Vi · Tab & Ctrl-R Drawers',
          headline: 'A Japanese hanko stamp for every turn.',
          rationale:
            'Anchors every prompt turn with a crisp copper kiln stamp ( TAREK )—which flips cleanly to cinnabar ( 127 ) on non-zero exit—paired with a 3-tone repo path, quiet git marks, a raised gripsack chip, and right-aligned duration · clock. Stage C adds an inline Tab completion card, true 2D multiline Vi editing across a ┆ gutter (no Bash PS2 > lock-in), and a non-alt-screen Ctrl-R history drawer.',
          contract:
            '100% Readline <code>\\x01...\\x02</code> framed prompt + <code>SurfaceMode::InlineDrawer</code> preserving scrollback. Law I guarantees exit codes survive down to 16 cols.',
          variants: [
            { id: 'tab', label: 'INSERT + Tab Popup', draw: () => R.drawStrideR1InsertTab(), source: 'Study R1a · Kiln Stamp + Inline Tab Completion' },
            { id: 'normal', label: 'NORMAL (2D ┆ Gutter)', draw: () => R.drawStrideR1Normal2D(), source: 'Study R1b · Vi NORMAL 2D Multiline Editing' },
            { id: 'visual', label: 'VISUAL + Error 127', draw: () => R.drawStrideR1VisualErr(), source: 'Study R1c · Vi VISUAL + Cinnabar 127 Stamp' },
            { id: 'drawer', label: 'Ctrl-R History Drawer', draw: () => R.drawStrideR1Drawer(), source: 'Study R1d · Inline Fuzzy History Drawer' },
          ],
          crops: [
            {
              label: 'Kiln Stamp + 3-Tone Repo Path + Chips',
              draw: () => R.drawStrideR1InsertTab(),
              rect: [0, 3, 62, 3],
              highlight: true,
            },
            {
              label: '2D Multiline · NOR ◂ + ┆ gutter + block caret',
              draw: () => R.drawStrideR1Normal2D(),
              rect: [0, 3, 56, 4],
            },
          ],
        },
        {
          id: 'r2',
          code: 'R2',
          title: 'Minimal Hairline vs Stamp',
          surface: 'R2 / Unstamped Hairline Alternative',
          headline: 'Compare stamped weight against whisper restraint.',
          rationale:
            'Removes the solid kiln stamp entirely and lets a subtle full-width ─ hairline rule with an embedded right-aligned timestamp separate every command turn. Flip to Side-by-Side to compare R1 (Wada Kiln Stamp) directly above R2 (Minimal Hairline) across identical success, error 127, and Vi Normal turns.',
          contract:
            'Single config toggle (<code>prompt.stamp = "TAREK"</code> vs <code>prompt.style = "hairline"</code>) sharing the exact same priority-ordered Law I budget solver.',
          variants: [
            { id: 'compare', label: 'Compare R1 vs R2', draw: () => R.drawStrideR2Compare(), source: 'Study R2b · Kiln Stamp (R1) vs Minimal Hairline (R2)' },
            { id: 'minimal', label: 'Minimal Hairline Only', draw: () => R.drawStrideR2Minimal(), source: 'Study R2a · Minimal Hairline Prompt' },
          ],
          crops: [
            {
              label: 'Option A · Wada Kiln Stamp (error 127)',
              draw: () => R.drawStrideR2Compare(),
              rect: [0, 6, 54, 3],
            },
            {
              label: 'Option B · Minimal Hairline (error ✗ 127)',
              draw: () => R.drawStrideR2Compare(),
              rect: [0, 19, 54, 3],
              highlight: true,
            },
          ],
        },
      ],
    },
  };

  // App state
  let currentPaletteId = 'strop-copper';
  let currentInstrument = 'gauge';
  let currentStudyByInst = { gauge: 'g1', seam: 's1', stride: 'r1' };
  let currentVariantByStudy = { g1: 'concept', g2: 'default', g3: 'groves', s1: 'split', s2: 'pick', s3: 'hex', r1: 'tab', r2: 'compare' };
  let overviewMode = false;
  let enlarged = false;
  let showGrid = false;

  const $ = id => document.getElementById(id);

  function getPalette() {
    return window.COLLET_PALETTES[currentPaletteId];
  }

  function applyStudioPalette() {
    const pal = getPalette();
    document.documentElement.dataset.studio = pal.studioMode;
    document.documentElement.dataset.palette = pal.id;
    $('wada-ref').textContent = pal.wadaRef;

    const strip = $('token-strip');
    strip.replaceChildren();
    const tokens = [
      ['ground', pal.ground],
      ['surface', pal.surface],
      ['selection', pal.selection],
      ['focus', pal.focus],
      ['ok', pal.ok],
      ['info', pal.info],
      ['warn', pal.warn],
      ['danger', pal.danger],
    ];
    for (const [name, hex] of tokens) {
      const chip = document.createElement('span');
      chip.className = 'token-chip';
      const dot = document.createElement('span');
      dot.className = 'token-dot';
      dot.style.background = hex;
      chip.append(dot, document.createTextNode(`${name} ${hex}`));
      strip.append(chip);
    }
  }

  function renderCrop(container, grid, [col, row, cols, rows], palette) {
    const svg = grid.toSvg(palette, { showGrid });
    const cellW = parseFloat(svg.dataset.cellw);
    const cellH = parseFloat(svg.dataset.cellh);
    const padX = parseFloat(svg.dataset.padx);
    const padY = parseFloat(svg.dataset.pady);
    const fullW = parseFloat(svg.getAttribute('width'));

    const cropW = cols * cellW;
    const cropH = rows * cellH;
    container.style.aspectRatio = `${cropW} / ${cropH}`;
    svg.style.width = `${(fullW / cropW) * 100}%`;
    svg.style.left = `${(-(padX + col * cellW) / cropW) * 100}%`;
    svg.style.top = `${(-(padY + row * cellH) / cropH) * 100}%`;
    svg.setAttribute('aria-hidden', 'true');
    container.replaceChildren(svg);
  }

  function renderFocusedStudy() {
    const pal = getPalette();
    const inst = CATALOG[currentInstrument];
    const studyId = currentStudyByInst[currentInstrument];
    const study = inst.studies.find(s => s.id === studyId) || inst.studies[0];
    const varId = currentVariantByStudy[study.id] || study.variants[0].id;
    const variant = study.variants.find(v => v.id === varId) || study.variants[0];

    // Variant toggle switch
    const varSwitch = $('variant-switch');
    varSwitch.replaceChildren();
    for (const v of study.variants) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.textContent = v.label;
      btn.setAttribute('aria-pressed', String(v.id === variant.id));
      btn.addEventListener('click', () => {
        currentVariantByStudy[study.id] = v.id;
        renderActiveView();
      });
      varSwitch.append(btn);
    }

    // Main terminal cell-grid SVG
    const grid = variant.draw();
    const svg = grid.toSvg(pal, { showGrid, label: variant.source });
    const stage = $('plate-stage-frame');
    stage.classList.toggle('enlarged', enlarged);
    stage.replaceChildren(svg);

    $('plate-source').textContent = variant.source;
    $('plate-dims').textContent = `${grid.cols} × ${grid.rows} cells · ${pal.name}`;

    // Aside notes
    $('aside-kicker').textContent = study.surface;
    $('aside-headline').textContent = study.headline;
    $('aside-rationale').textContent = study.rationale;
    $('aside-contract').innerHTML = `<strong>CellGrid contract:</strong> ${study.contract}`;

    // Magnified cell crops
    const cropBox = $('aside-crops');
    cropBox.replaceChildren();
    for (const c of study.crops) {
      const fig = document.createElement('figure');
      fig.className = 'crop-card' + (c.highlight ? ' highlight' : '');
      const cap = document.createElement('figcaption');
      cap.textContent = c.label;
      const win = document.createElement('div');
      win.className = 'crop-window';
      renderCrop(win, c.draw(), c.rect, pal);
      fig.append(cap, win);
      cropBox.append(fig);
    }
  }

  function renderOverview() {
    const pal = getPalette();
    const inst = CATALOG[currentInstrument];
    const gridBox = $('overview-grid');
    gridBox.replaceChildren();

    const cards = [];
    if (currentInstrument === 'gauge') {
      cards.push(
        { code: 'v0.1.0', title: 'Actual v0.1.0 Baseline (view.rs)', desc: 'Current shipped renderer with ASCII [████░░░░] bars, flat ground meters, and unstyled footer.', draw: () => G.drawGaugeV010(), studyId: 'g1', varId: 'v010' },
        { code: 'G1', title: 'Study G1 — Broadsheet Instrument', desc: '2-folio Wada horizon, stacked usr/sys/io & memory bars, 8-core equalizer, ▌ selection rail.', draw: () => G.drawGaugeG1('default'), studyId: 'g1', varId: 'concept' },
        { code: 'G2', title: 'Study G2 — Split Atelier & Process Dossier', desc: 'F5 genealogy tree + docked right-hand Dossier with 60s sparkline, PSS/RSS, and pidfd dock.', draw: () => G.drawGaugeG2('default'), studyId: 'g2', varId: 'default' },
        { code: 'G3a', title: 'Study G3a — Grove Observatory (G)', desc: 'Collapsible Podman grove folios with live memory/core budget bars and member trees.', draw: () => G.drawGaugeG3Groves(), studyId: 'g3', varId: 'groves' },
        { code: 'G3b', title: 'Study G3b — F6 Listening Ports', desc: 'Wildcard bind warnings, grove attribution, and inode-to-pidfd owner resolution.', draw: () => G.drawGaugeG3Ports(), studyId: 'g3', varId: 'ports' },
        { code: 'G3c', title: 'Study G3c — gauge --summary (6-line)', desc: 'Non-alt-screen inline 6-line specimen readout with stacked mini-bars.', draw: () => G.drawGaugeG3Summary(), studyId: 'g3', varId: 'summary' },
      );
    } else if (currentInstrument === 'seam') {
      cards.push(
        { code: 'S1', title: 'Study S1 — Wada Folio Split', desc: 'Grouped left file rail + balanced split diff with Turquoise types and calm diff washes.', draw: () => S.drawSeamS1('default'), studyId: 's1', varId: 'split' },
        { code: 'S2', title: 'Study S2 — Unified + --pick-hunk', desc: 'Staged hunk checkboxes (●/○), collapsed context bands, and flash/pair search hits.', draw: () => S.drawSeamS2('default'), studyId: 's2', varId: 'pick' },
        { code: 'S3a', title: 'Study S3a — seam --hex', desc: 'Faint 0x00 silencing, collapsed zero-runs, and docked live byte-decode strip.', draw: () => S.drawSeamS3Hex(), studyId: 's3', varId: 'hex' },
        { code: 'S3b', title: 'Study S3b — gauge --jsonl | seam', desc: 'Streaming JsonStream tree folding with JSONPath breadcrumb and collapsed previews.', draw: () => S.drawSeamS3Json(), studyId: 's3', varId: 'json' },
        { code: 'S3c', title: 'Study S3c — hyperfine & duckdb --inline', desc: 'Inline auto-tables with copper headers, hairline dividers, and relative speed bars.', draw: () => S.drawSeamS3Table(), studyId: 's3', varId: 'table', fullSpan: true },
      );
    } else if (currentInstrument === 'stride') {
      cards.push(
        { code: 'R1a', title: 'Study R1a — Wada Kiln Stamp + Tab Popup', desc: 'Copper TAREK hanko stamp, 3-tone repo path, ghost suffix, and rounded Tab completion card.', draw: () => R.drawStrideR1InsertTab(), studyId: 'r1', varId: 'tab' },
        { code: 'R1b', title: 'Study R1b — NORMAL (NOR ◂) 2D Multiline', desc: 'Contiguous 2D multiline buffer across ┆ gutter with solid block caret and mode grammar.', draw: () => R.drawStrideR1Normal2D(), studyId: 'r1', varId: 'normal' },
        { code: 'R1c', title: 'Study R1c — VISUAL + Cinnabar 127 Error', desc: 'Cinnabar error kiln stamp, Slate visual selection, and Law I narrow 48-col proof.', draw: () => R.drawStrideR1VisualErr(), studyId: 'r1', varId: 'visual' },
        { code: 'R1d', title: 'Study R1d — Ctrl-R History Inline Drawer', desc: 'Non-alt-screen fuzzy drawer with copper match spans, scope badges, and Strop keycaps.', draw: () => R.drawStrideR1Drawer(), studyId: 'r1', varId: 'drawer' },
        { code: 'R2', title: 'Study R2 — Kiln Stamp vs Minimal Hairline', desc: 'Direct stacked comparison of stamped hanko weight against whisper-quiet hairline rules.', draw: () => R.drawStrideR2Compare(), studyId: 'r2', varId: 'compare', fullSpan: true },
      );
    }

    for (const c of cards) {
      const card = document.createElement('article');
      card.className = 'overview-card' + (c.fullSpan ? ' full-span' : '');

      const head = document.createElement('div');
      head.className = 'overview-head';
      const h3 = document.createElement('h3');
      h3.textContent = c.title;
      const meta = document.createElement('span');
      meta.className = 'meta';
      const grid = c.draw();
      meta.textContent = `${c.code} · ${grid.cols}×${grid.rows}`;
      head.append(h3, meta);

      const body = document.createElement('div');
      body.className = 'overview-body';
      body.append(grid.toSvg(pal, { showGrid, label: c.title }));

      const foot = document.createElement('div');
      foot.className = 'overview-foot';
      const p = document.createElement('span');
      p.textContent = c.desc;
      const openBtn = document.createElement('button');
      openBtn.type = 'button';
      openBtn.className = 'tool-btn';
      openBtn.textContent = 'Inspect ↗';
      openBtn.addEventListener('click', () => {
        currentStudyByInst[currentInstrument] = c.studyId;
        currentVariantByStudy[c.studyId] = c.varId;
        overviewMode = false;
        renderActiveView();
      });
      foot.append(p, openBtn);

      card.append(head, body, foot);
      gridBox.append(card);
    }
  }

  function renderStudyTabs() {
    const inst = CATALOG[currentInstrument];
    const bar = $('study-tabs');
    bar.replaceChildren();
    if (!inst) return;
    const activeId = currentStudyByInst[currentInstrument];
    for (const st of inst.studies) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'study-btn';
      btn.setAttribute('aria-pressed', String(!overviewMode && st.id === activeId));
      const code = document.createElement('span');
      code.className = 'code';
      code.textContent = st.code;
      btn.append(code, document.createTextNode(` ${st.title}`));
      btn.addEventListener('click', () => {
        currentStudyByInst[currentInstrument] = st.id;
        overviewMode = false;
        renderActiveView();
      });
      bar.append(btn);
    }
  }

  function renderActiveView() {
    const isDiag = currentInstrument === 'diagnosis';
    $('study-controls').classList.toggle('hidden', isDiag);
    $('focused-workspace').classList.toggle('hidden', isDiag || overviewMode);
    $('overview-grid').classList.toggle('hidden', isDiag || !overviewMode);
    $('diagnosis-section').classList.toggle('hidden', !(isDiag || currentInstrument === 'gauge'));

    $('btn-overview').setAttribute('aria-pressed', String(overviewMode));
    $('btn-grid').setAttribute('aria-pressed', String(showGrid));
    $('btn-enlarge').setAttribute('aria-pressed', String(enlarged));
    $('btn-enlarge').textContent = enlarged ? 'Fit Width' : 'Enlarge 1.3×';

    for (const btn of document.querySelectorAll('[data-instrument]')) {
      btn.setAttribute('aria-pressed', String(btn.dataset.instrument === currentInstrument));
    }
    for (const btn of document.querySelectorAll('[data-palette-btn]')) {
      btn.setAttribute('aria-pressed', String(btn.dataset.paletteBtn === currentPaletteId));
    }

    if (!isDiag) {
      renderStudyTabs();
      if (overviewMode) {
        renderOverview();
      } else {
        renderFocusedStudy();
      }
    }
  }

  function init() {
    // Wire palette switcher
    for (const btn of document.querySelectorAll('[data-palette-btn]')) {
      btn.addEventListener('click', () => {
        currentPaletteId = btn.dataset.paletteBtn;
        applyStudioPalette();
        renderActiveView();
      });
    }

    // Wire instrument tabs
    for (const btn of document.querySelectorAll('[data-instrument]')) {
      btn.addEventListener('click', () => {
        currentInstrument = btn.dataset.instrument;
        renderActiveView();
      });
    }

    $('btn-overview').addEventListener('click', () => {
      overviewMode = !overviewMode;
      renderActiveView();
    });

    $('btn-grid').addEventListener('click', () => {
      showGrid = !showGrid;
      renderActiveView();
    });

    $('btn-enlarge').addEventListener('click', () => {
      enlarged = !enlarged;
      renderActiveView();
    });

    // Keyboard shortcuts
    document.addEventListener('keydown', ev => {
      if (ev.target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(ev.target.tagName)) return;
      if (ev.metaKey || ev.ctrlKey || ev.altKey) return;
      if (ev.key === '1') { currentInstrument = 'gauge'; renderActiveView(); }
      else if (ev.key === '2') { currentInstrument = 'seam'; renderActiveView(); }
      else if (ev.key === '3') { currentInstrument = 'stride'; renderActiveView(); }
      else if (ev.key === '4') { currentInstrument = 'diagnosis'; renderActiveView(); }
      else if (ev.key === 'g') { showGrid = !showGrid; renderActiveView(); }
      else if (ev.key === 'z') { enlarged = !enlarged; renderActiveView(); }
      else if (ev.key === 'o' && currentInstrument !== 'diagnosis') { overviewMode = !overviewMode; renderActiveView(); }
    });

    applyStudioPalette();
    renderActiveView();
  }

  init();
})();
