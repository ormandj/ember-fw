#let cargo = toml("../Cargo.toml")
#let fw_ver = cargo.workspace.package.version

// -----------------------------------------------------------------------------
// Design System & Color Tokens
// -----------------------------------------------------------------------------
#let c_obsidian = rgb("#111827")
#let c_slate_dark = rgb("#1e293b")
#let c_body = rgb("#334155")
#let c_muted = rgb("#64748b")
#let c_hairline = rgb("#e2e8f0")
#let c_border = rgb("#cbd5e1")
#let c_surface = rgb("#f8fafc")

#let c_ember = rgb("#d9480f")
#let c_ember_soft = rgb("#fff4ed")
#let c_ember_border = rgb("#fdba74")

#let c_amber = rgb("#d97706")
#let c_amber_bg = rgb("#fffbeb")
#let c_amber_bd = rgb("#fcd34d")

#let c_turbo = rgb("#ea580c")
#let c_turbo_bg = rgb("#fff7ed")
#let c_turbo_bd = rgb("#fb923c")

#let c_red = rgb("#dc2626")
#let c_red_bg = rgb("#fef2f2")
#let c_red_bd = rgb("#fca5a5")

#let c_rose = rgb("#be123c")
#let c_rose_bg = rgb("#fff1f2")
#let c_rose_bd = rgb("#fda4af")

#let c_cyan = rgb("#0891b2")
#let c_cyan_bg = rgb("#ecfeff")
#let c_cyan_bd = rgb("#67e8f9")

#let c_blue = rgb("#2563eb")
#let c_blue_bg = rgb("#eff6ff")
#let c_blue_bd = rgb("#93c5fd")

#let c_green = rgb("#16a34a")
#let c_green_bg = rgb("#f0fdf4")
#let c_green_bd = rgb("#86efac")

#let c_magenta = rgb("#9333ea")

#set document(
  title: "Ember Flashlight User Manual (v" + fw_ver + ")",
  author: "Ember Firmware Project",
)

#set page(
  paper: "us-letter",
  margin: (top: 0.52in, bottom: 0.52in, left: 0.55in, right: 0.55in),
  header: context {
    let p = counter(page).get().first()
    if p > 1 {
      set text(size: 8pt, fill: c_muted, stretch: 100%)
      let tag = if p <= 3 [Everyday User Guide] else [Technical Reference & Safety Engineering]
      grid(
        columns: (1fr, auto),
        align: (left + horizon, right + horizon),
        [#text(weight: "bold", fill: c_obsidian)[Ember] #text(fill: c_muted)[ · Flashlight User Manual]],
        [#tag #text(fill: c_border)[ · ] #text(font: ("PT Mono", "DejaVu Sans Mono"), size: 7.2pt)[v#fw_ver]],
      )
      v(2.5pt)
      line(length: 100%, stroke: 0.5pt + c_hairline)
    }
  },
  footer: context {
    set text(size: 8pt, fill: c_muted, stretch: 100%)
    line(length: 100%, stroke: 0.5pt + c_hairline)
    v(2.5pt)
    grid(
      columns: (1fr, auto),
      [Ember Open Flashlight Firmware · #text(font: ("PT Mono", "DejaVu Sans Mono"), size: 7.2pt)[lume-x1-attiny1616 (HWID 1001)] · MIT OR Apache-2.0],
      [Page #counter(page).display("1 of 1", both: true)],
    )
  },
)

#set text(
  font: ("PT Sans", "Libertinus Serif"),
  stretch: 100%,
  size: 9pt,
  fill: c_body,
)
#set par(leading: 0.52em, spacing: 0.55em)
#show raw: set text(font: ("PT Mono", "DejaVu Sans Mono"), size: 8pt, fill: c_slate_dark)

#show heading.where(level: 1): it => {
  v(1pt)
  block(below: 3.5pt, breakable: false)[
    #grid(
      columns: (auto, 1fr),
      gutter: 7pt,
      align: horizon,
      box(width: 4pt, height: 9.5pt, fill: c_ember, radius: 1.5pt),
      text(size: 11.8pt, weight: "bold", fill: c_obsidian, top-edge: "cap-height", bottom-edge: "baseline", it.body),
    )
    #v(0.5pt)
    #line(length: 100%, stroke: 0.75pt + c_hairline)
  ]
}

#show heading.where(level: 2): it => {
  v(3pt)
  text(size: 9.8pt, weight: "bold", fill: c_obsidian, it.body)
  v(1pt)
}

// -----------------------------------------------------------------------------
// UI & Editorial Components
// -----------------------------------------------------------------------------
#let keycap(label, bg: rgb("#f1f5f9"), fg: c_obsidian, bd: c_border, size: 7.4pt) = box(
  fill: bg,
  stroke: 0.65pt + bd,
  radius: 2.8pt,
  inset: (x: 4pt, y: 2pt),
  baseline: -0.5pt,
  text(
    font: ("PT Mono", "DejaVu Sans Mono"),
    size: size,
    weight: "bold",
    fill: fg,
    top-edge: "cap-height",
    bottom-edge: "baseline",
    label,
  ),
)

#let swatch(c, name) = [
  #box(width: 7pt, height: 7pt, fill: c, stroke: 0.5pt + rgb("#334155"), radius: 1.8pt, baseline: 0.5pt)#h(4.5pt)#name
]

#let callout(bg, border, title, body) = block(
  fill: bg,
  stroke: (left: 3pt + border, rest: 0.5pt + c_hairline),
  radius: 4pt,
  inset: (x: 9pt, y: 7pt),
  width: 100%,
  breakable: false,
)[
  #text(size: 8.8pt, weight: "bold", fill: border, title)
  #v(1.5pt)
  #text(size: 8.5pt, fill: c_body, body)
]

#let info_card(title, accent: c_ember, bg: white, bd: c_hairline, h: auto, inset_y: 6pt, text_size: 8.1pt, body) = block(
  fill: bg,
  stroke: 0.6pt + bd,
  radius: 4pt,
  clip: true,
  inset: 0pt,
  width: 100%,
  height: h,
  breakable: false,
)[
  #rect(width: 100%, height: 2.2pt, fill: accent)
  #pad(x: 8pt, top: inset_y - 1pt, bottom: inset_y)[
    #text(size: 8.6pt, weight: "bold", fill: c_obsidian, title)
    #v(2pt)
    #text(size: text_size, fill: c_body, body)
  ]
]

// Geometric vector beam/ember mark
#let ember_mark(sz: 26pt) = box(width: sz, height: sz)[
  #place(dx: 0pt, dy: 0pt, rect(width: sz, height: sz, radius: 6pt, fill: c_ember))
  // Stylized flashlight beam + flame core
  #place(
    dx: sz * 0.22,
    dy: sz * 0.22,
    polygon(
      fill: rgb("#fff7ed"),
      (sz * 0.28, 0pt),
      (sz * 0.56, sz * 0.34),
      (sz * 0.28, sz * 0.56),
      (0pt, sz * 0.34),
    ),
  )
  #place(
    dx: sz * 0.38,
    dy: sz * 0.42,
    circle(radius: sz * 0.12, fill: c_ember),
  )
]

// -----------------------------------------------------------------------------
// Vector Flowchart Primitives (Pure Offline Typst 0.15.1)
// -----------------------------------------------------------------------------
#let fc_zone(x, y, w, h, fill, stroke_c, title, title_bg, pill_inside: false) = {
  place(
    dx: x,
    dy: y,
    rect(width: w, height: h, radius: 7pt, fill: fill, stroke: 0.9pt + stroke_c),
  )
  let py = if pill_inside { y + 5.5pt } else { y - 6.5pt }
  place(
    dx: x + 10pt,
    dy: py,
    box(
      fill: title_bg,
      radius: 3.5pt,
      inset: (x: 6pt, y: 2.8pt),
    )[
      #text(size: 6.8pt, weight: "bold", tracking: 0.4pt, fill: white, top-edge: "cap-height", bottom-edge: "baseline", title)
    ],
  )
}

#let fc_node(x, y, w, h, fill: white, stroke_c: c_border, accent: none, title, subtitle, title_color: c_obsidian, sub_color: c_muted) = {
  place(
    dx: x,
    dy: y,
    box(width: w, height: h, radius: 5.5pt, fill: fill, stroke: 1.1pt + stroke_c, clip: true)[
      #if accent != none {
        place(dx: 0pt, dy: 0pt, rect(width: w, height: 3.5pt, fill: accent))
      }
      #let top_off = if accent != none { 3.5pt } else { 0pt }
      #place(
        dx: 4pt,
        dy: top_off,
        box(width: w - 8pt, height: h - top_off)[
          #align(center + horizon)[
            #text(size: 8.4pt, weight: "bold", fill: title_color, title)
            #if subtitle != none [
              #v(-2pt)
              #text(size: 7.1pt, fill: sub_color, subtitle)
            ]
          ]
        ],
      )
    ],
  )
}

#let fc_arrow_head(tip, prev, color, sz: 4.5pt) = {
  let dx = tip.at(0) - prev.at(0)
  let dy = tip.at(1) - prev.at(1)
  let len = calc.sqrt(calc.pow(dx / 1pt, 2) + calc.pow(dy / 1pt, 2))
  if len > 0.01 {
    let ux = (dx / 1pt) / len
    let uy = (dy / 1pt) / len
    let px = -uy
    let py = ux
    let b1 = (tip.at(0) - sz * ux + (sz * 0.58) * px, tip.at(1) - sz * uy + (sz * 0.58) * py)
    let b2 = (tip.at(0) - sz * ux - (sz * 0.58) * px, tip.at(1) - sz * uy - (sz * 0.58) * py)
    place(dx: 0pt, dy: 0pt, polygon(fill: color, tip, b1, b2))
  }
}

#let fc_arrow(pts, color, width: 1.3pt, dashed: false, both: false) = {
  let stroke_style = if dashed {
    (paint: color, thickness: width, cap: "round", join: "round", dash: (3pt, 2.5pt))
  } else {
    (paint: color, thickness: width, cap: "round", join: "round")
  }
  place(
    dx: 0pt,
    dy: 0pt,
    curve(
      stroke: stroke_style,
      curve.move(pts.first()),
      ..pts.slice(1).map(p => curve.line(p)),
    ),
  )
  let n = pts.len()
  fc_arrow_head(pts.at(n - 1), pts.at(n - 2), color)
  if both {
    fc_arrow_head(pts.at(0), pts.at(1), color)
  }
}

#let fc_pill(x, cy, w: auto, h: 13pt, content, bg: white, bd: c_border) = {
  place(
    dx: x,
    dy: cy - h / 2,
    box(width: w, height: h, fill: bg, stroke: 0.6pt + bd, radius: 3.5pt, inset: (x: 4pt, y: 0pt))[
      #align(center + horizon, content)
    ],
  )
}

// =============================================================================
// PAGE 1: COVER, BUTTON LEGEND & MASTER UI FLOWCHART
// =============================================================================
#block(
  fill: c_obsidian,
  radius: 6pt,
  inset: (x: 14pt, y: 9pt),
  width: 100%,
)[
  #grid(
    columns: (auto, 1fr, auto),
    gutter: 11pt,
    align: (left + horizon, left + horizon, right + horizon),
    ember_mark(sz: 27pt),
    [
      #text(size: 16pt, weight: "bold", fill: white)[Ember Flashlight User Manual]
      #v(1pt)
      #text(size: 8.6pt, fill: rgb("#cbd5e1"))[
        Everyday Controls, Auxiliary LEDs & Safety Guide
      ]
    ],
    box(
      fill: c_ember,
      radius: 4pt,
      inset: (x: 8pt, y: 4.5pt),
    )[
      #text(font: ("PT Mono", "DejaVu Sans Mono"), size: 8.5pt, weight: "bold", fill: white, top-edge: "cap-height", bottom-edge: "baseline")[v#fw_ver]
    ],
  )
]

= Basic Use --- Using Ember as a Normal Flashlight

#text(size: 8.4pt, fill: c_body)[
  You only need five gestures for everyday use. #keycap("C") = click (tap and release); #keycap("H") = hold on the final press.
]
#v(3pt)
#grid(
  columns: (1fr, 1fr, 1fr, 1fr, 1fr),
  gutter: 6pt,
  info_card([#keycap("1C") #h(2pt) On / Off], accent: c_obsidian, bg: c_surface, bd: c_border, h: 66pt, inset_y: 5pt, text_size: 7.4pt)[
    Turns on at your last level. Click again to turn off.
  ],
  info_card([#keycap("1H") #h(2pt) Brighter], accent: c_amber, bg: c_amber_bg, bd: c_amber_bd, h: 66pt, inset_y: 5pt, text_size: 7.4pt)[
    Hold while on to ramp up. Hold from off for moonlight.
  ],
  info_card([#keycap("2H") #h(2pt) Dimmer], accent: c_slate_dark, bg: c_surface, bd: c_border, h: 66pt, inset_y: 5pt, text_size: 7.4pt)[
    Tap once, then hold while on to ramp down.
  ],
  info_card([#keycap("2C") #h(2pt) Turbo], accent: c_turbo, bg: c_turbo_bg, bd: c_turbo_bd, h: 66pt, inset_y: 5pt, text_size: 7.4pt)[
    Full 40 W maximum. Double-click again to return.
  ],
  info_card([#keycap("4C") #h(2pt) Lockout], accent: c_red, bg: c_red_bg, bd: c_red_bd, h: 66pt, inset_y: 5pt, text_size: 7.4pt)[
    Locks for pocket carry (red). Four clicks unlock (green).
  ],
)

= Complete Control Map

// Showpiece Vector Flowchart: 532pt x 474pt
#box(width: 532pt, height: 474pt)[
  // ---------------------------------------------------------------------------
  // 1. Background Zones
  // ---------------------------------------------------------------------------
  #fc_zone(0pt, 12pt, 142pt, 214pt, c_red_bg, c_red_bd, "LOCKOUT", c_red)
  #fc_zone(384pt, 12pt, 148pt, 228pt, c_amber_bg, c_amber_bd, "EVERYDAY LIGHT", c_amber)

  #fc_zone(0pt, 278pt, 166pt, 194pt, c_cyan_bg, c_cyan_bd, "AUXILIARY LEDS", c_cyan, pill_inside: true)
  #fc_zone(183pt, 278pt, 166pt, 194pt, c_blue_bg, c_blue_bd, "DIAGNOSTICS", c_blue, pill_inside: true)
  #fc_zone(366pt, 278pt, 166pt, 194pt, c_rose_bg, c_rose_bd, "EMERGENCY SOS", c_rose, pill_inside: true)

  // ---------------------------------------------------------------------------
  // 2. Top Band Nodes (Lockout, Off Hub, On, Turbo)
  // ---------------------------------------------------------------------------
  // LOCKOUT
  #fc_node(
    11pt, 32pt, 120pt, 54pt,
    accent: c_red,
    "LOCKOUT",
    [Safe in pocket · other\ clicks are ignored],
  )
  // MOMENTARY MOON
  #fc_node(
    11pt, 130pt, 120pt, 46pt,
    fill: c_amber_bg,
    stroke_c: c_amber_bd,
    "MOMENTARY MOON",
    [Ultra-low output while held],
  )
  // Pocket lock helper badge
  #fc_pill(
    11pt, 198pt, w: 120pt, h: 16pt,
    bg: white, bd: c_red_bd,
    text(size: 7pt, fill: c_red)[#keycap("4C", bg: c_red_bg, fg: c_red, bd: c_red_bd, size: 6.6pt) locks from *any* mode],
  )

  // OFF HUB (Center Anchor)
  #place(
    dx: 206pt,
    dy: 32pt,
    box(width: 120pt, height: 78pt, radius: 6.5pt, fill: c_obsidian, stroke: 1.5pt + c_ember)[
      #align(center + horizon)[
        #text(size: 11pt, weight: "bold", fill: white)[OFF]
        #v(-2pt)
        #text(size: 7.4pt, fill: rgb("#cbd5e1"))[Standby · battery indicator]
        #v(4pt)
        #for (i, col) in (c_red, c_amber, c_green, c_cyan, c_blue).enumerate() {
          box(inset: (x: 2.5pt))[#circle(radius: 3.1pt, fill: col, stroke: 0.4pt + rgb("#94a3b8"))]
        }
      ]
    ],
  )

  // ON (Everyday Light)
  #place(
    dx: 396pt,
    dy: 30pt,
    box(width: 124pt, height: 104pt, radius: 5.5pt, fill: white, stroke: 1.1pt + c_amber, clip: true)[
      #place(dx: 0pt, dy: 0pt, rect(width: 124pt, height: 3.5pt, fill: c_amber))
      #place(
        dx: 6pt,
        dy: 8pt,
        box(width: 112pt)[
          #align(center)[
            #text(size: 9.2pt, weight: "bold", fill: c_obsidian)[ON]
            #v(-2pt)
            #text(size: 7pt, fill: c_muted)[Remembers brightness]
          ]
          #v(2pt)
          #line(length: 100%, stroke: 0.5pt + c_hairline)
          #v(3pt)
          #set text(size: 6.9pt, fill: c_body)
          #stack(
            spacing: 4.5pt,
            [#keycap("1H", bg: c_amber_bg, fg: c_amber, bd: c_amber_bd, size: 6.4pt)#h(4pt)*Brighter* (always up)],
            [#keycap("2H", bg: c_amber_bg, fg: c_amber, bd: c_amber_bd, size: 6.4pt)#h(4pt)*Dimmer* (always down)],
            [#keycap("3C", bg: c_amber_bg, fg: c_amber, bd: c_amber_bd, size: 6.4pt)#h(4pt)Smooth ↔ 5-step],
          )
        ],
      )
    ],
  )

  // TURBO
  #fc_node(
    396pt, 176pt, 124pt, 52pt,
    fill: c_turbo_bg,
    stroke_c: c_turbo,
    accent: c_turbo,
    "TURBO",
    [Full 40 W maximum output\ (does not overwrite memory)],
    title_color: c_turbo,
  )

  // ---------------------------------------------------------------------------
  // 3. Upper Band Arrows & Labels (Zero Crossings)
  // ---------------------------------------------------------------------------
  // LOCKOUT <-> MOMENTARY MOON
  #fc_arrow(((48pt, 86pt), (48pt, 130pt)), c_amber)
  #fc_pill(29pt, 108pt, w: 38pt, h: 13pt, bg: c_amber_bg, bd: c_amber_bd, text(size: 6.7pt, weight: "bold", fill: c_amber)[1H hold])

  #fc_arrow(((94pt, 130pt), (94pt, 86pt)), c_slate_dark)
  #fc_pill(73pt, 108pt, w: 42pt, h: 13pt, bg: white, bd: c_border, text(size: 6.7pt, weight: "bold", fill: c_slate_dark)[Release])

  // OFF -> LOCKOUT (4C red flash)
  #fc_arrow(((206pt, 50pt), (131pt, 50pt)), c_red)
  #fc_pill(141pt, 50pt, w: 56pt, h: 13pt, bg: white, bd: c_red_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_red)[4C] #text(size: 6.5pt, fill: c_body)[red flash]
  ]

  // LOCKOUT -> OFF (4C green flash)
  #fc_arrow(((131pt, 82pt), (206pt, 82pt)), c_green)
  #fc_pill(134pt, 82pt, w: 69pt, h: 13pt, bg: white, bd: c_green_bd)[
    #text(size: 6.5pt, weight: "bold", fill: c_green)[4C] #text(size: 6.1pt, fill: c_body)[green (no beam)]
  ]

  // OFF -> ON (1C Last / 1H Moon->Up)
  #fc_arrow(((326pt, 50pt), (396pt, 50pt)), c_amber)
  #fc_pill(329pt, 50pt, w: 64pt, h: 22pt, bg: white, bd: c_amber_bd)[
    #text(size: 6.4pt, fill: c_obsidian)[#text(weight: "bold", fill: c_amber)[1C] last level\ #text(weight: "bold", fill: c_amber)[1H] moon → up]
  ]

  // ON -> OFF (1C saves)
  #fc_arrow(((396pt, 94pt), (326pt, 94pt)), c_slate_dark)
  #fc_pill(334pt, 94pt, w: 54pt, h: 13pt, bg: white, bd: c_border)[
    #text(size: 6.7pt, weight: "bold", fill: c_obsidian)[1C] #text(size: 6.5pt, fill: c_body)[off (saves)]
  ]

  // ON <-> TURBO (2C toggle) and TURBO -> ON (2H dim down)
  #fc_arrow(((430pt, 134pt), (430pt, 176pt)), c_turbo, both: true)
  #fc_pill(403pt, 155pt, w: 54pt, h: 13pt, bg: white, bd: c_turbo_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_turbo)[2C] #text(size: 6.5pt, fill: c_body)[toggle]
  ]

  #fc_arrow(((492pt, 176pt), (492pt, 134pt)), c_amber)
  #fc_pill(467pt, 155pt, w: 50pt, h: 13pt, bg: white, bd: c_amber_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_amber)[2H] #text(size: 6.5pt, fill: c_body)[dim]
  ]

  // OFF -> TURBO (2C direct turbo, inner L-bracket)
  #fc_arrow(((314pt, 110pt), (314pt, 184pt), (396pt, 184pt)), c_turbo)
  #fc_pill(324pt, 184pt, w: 62pt, h: 13pt, bg: white, bd: c_turbo_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_turbo)[2C] #text(size: 6.4pt, fill: c_body)[direct turbo]
  ]

  // TURBO -> OFF (1C off, outer L-bracket — zero crossing!)
  #fc_arrow(((396pt, 210pt), (296pt, 210pt), (296pt, 110pt)), c_slate_dark)
  #fc_pill(312pt, 210pt, w: 76pt, h: 13pt, bg: white, bd: c_border)[
    #text(size: 6.7pt, weight: "bold", fill: c_obsidian)[1C] #text(size: 6.3pt, fill: c_body)[off (keeps level)]
  ]

  // ---------------------------------------------------------------------------
  // 4. Lower Band Trunks from OFF & EVERYDAY LIGHT (Zero Crossings)
  // ---------------------------------------------------------------------------
  // OFF -> AUXILIARY LEDS (6C)
  #fc_arrow(((222pt, 110pt), (222pt, 248pt), (83pt, 248pt), (83pt, 278pt)), c_cyan)
  #fc_pill(104pt, 248pt, w: 74pt, h: 13pt, bg: white, bd: c_cyan_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_cyan)[6C] #text(size: 6.5pt, fill: c_body)[cyan flash]
  ]

  // OFF -> DIAGNOSTICS (3C straight down)
  #fc_arrow(((248pt, 110pt), (248pt, 278pt)), c_blue)
  #fc_pill(224pt, 192pt, w: 48pt, h: 13pt, bg: white, bd: c_blue_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_blue)[3C] #text(size: 6.5pt, fill: c_body)[check]
  ]

  // OFF -> EMERGENCY SOS (5C)
  #fc_arrow(((282pt, 110pt), (282pt, 254pt), (412pt, 254pt), (412pt, 278pt)), c_rose)
  #fc_pill(316pt, 254pt, w: 68pt, h: 13pt, bg: white, bd: c_rose_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_rose)[5C] #text(size: 6.5pt, fill: c_body)[from off]
  ]

  // EVERYDAY LIGHT (On/Turbo) -> EMERGENCY SOS (5C)
  #fc_arrow(((488pt, 240pt), (488pt, 278pt)), c_rose)
  #fc_pill(444pt, 259pt, w: 88pt, h: 13pt, bg: white, bd: c_rose_bd)[
    #text(size: 6.7pt, weight: "bold", fill: c_rose)[5C] #text(size: 6.3pt, fill: c_body)[from on or turbo]
  ]

  // ---------------------------------------------------------------------------
  // 5. Lower Band Internal Flows
  // ---------------------------------------------------------------------------
  // AUXILIARY LEDS (6C)
  #place(
    dx: 10pt, dy: 297pt,
    box(width: 146pt)[#align(center, text(size: 7pt, fill: c_muted)[Configure standby indicator LEDs])],
  )
  #fc_node(
    11pt, 312pt, 144pt, 52pt,
    stroke_c: c_cyan_bd,
    [#keycap("2C", bg: c_cyan_bg, fg: c_cyan, bd: c_cyan_bd, size: 6.8pt) Brightness],
    [Off → Low → High\ *(updates immediately)*],
  )
  #fc_node(
    11pt, 372pt, 144pt, 60pt,
    stroke_c: c_cyan_bd,
    [#keycap("3C", bg: c_cyan_bg, fg: c_cyan, bd: c_cyan_bd, size: 6.8pt) Mode or Color],
    [Battery → 7 colors → rainbow\ *(1.5 s bright preview)*],
  )
  #fc_pill(
    11pt, 450pt, w: 144pt, h: 16pt, bg: white, bd: c_cyan_bd,
    text(size: 7pt, fill: c_obsidian)[#text(weight: "bold", fill: c_cyan)[↑] #keycap("1C", size: 6.6pt) / #keycap("1H", size: 6.6pt) Exit *(auto-saves)*],
  )

  // DIAGNOSTICS (3C) — 2x2 Circular Loop
  #place(
    dx: 190pt, dy: 297pt,
    box(width: 152pt)[#align(center, text(size: 7pt, fill: c_muted)[Blinks out readings · #text(weight: "bold", fill: c_blue)[2C] for next])],
  )
  #fc_node(192pt, 314pt, 65pt, 43pt, stroke_c: c_blue_bd, "1. Battery", "Volts (e.g. 4.0)")
  #fc_node(275pt, 314pt, 65pt, 43pt, stroke_c: c_blue_bd, "2. Temp", "Degrees (°C)")
  #fc_node(275pt, 385pt, 65pt, 43pt, stroke_c: c_blue_bd, "3. Version", [Firmware #fw_ver])
  #fc_node(192pt, 385pt, 65pt, 43pt, stroke_c: c_blue_bd, "4. Model ID", "Code 1001")

  // Loop arrows (clockwise)
  #fc_arrow(((257pt, 335pt), (275pt, 335pt)), c_blue, width: 1.1pt)
  #fc_arrow(((307pt, 357pt), (307pt, 385pt)), c_blue, width: 1.1pt)
  #fc_arrow(((275pt, 406pt), (257pt, 406pt)), c_blue, width: 1.1pt)
  #fc_arrow(((224pt, 385pt), (224pt, 357pt)), c_blue, width: 1.1pt)
  #fc_pill(256pt, 371pt, w: 20pt, h: 13pt, bg: white, bd: c_blue_bd, text(size: 6.5pt, weight: "bold", fill: c_blue)[2C])

  #fc_pill(
    194pt, 450pt, w: 144pt, h: 16pt, bg: white, bd: c_blue_bd,
    text(size: 7pt, fill: c_obsidian)[#text(weight: "bold", fill: c_blue)[↑] #keycap("1C", size: 6.6pt) / #keycap("1H", size: 6.6pt) Exit],
  )

  // EMERGENCY SOS (5C)
  #place(
    dx: 374pt, dy: 297pt,
    box(width: 150pt)[#align(center, text(size: 7pt, fill: c_muted)[*· · · — — — · · ·* + low red aux])],
  )
  #fc_node(
    377pt, 312pt, 144pt, 47pt,
    stroke_c: c_rose_bd,
    "Endurance SOS",
    [Default · balanced output\ *30+ hours* per battery],
  )
  #fc_arrow(((449pt, 359pt), (449pt, 384pt)), c_rose, both: true)
  #fc_pill(416pt, 371.5pt, w: 66pt, h: 13pt, bg: white, bd: c_rose_bd, text(size: 6.7pt, fill: c_obsidian)[#text(weight: "bold", fill: c_rose)[2C] switch])

  #fc_node(
    377pt, 384pt, 144pt, 47pt,
    fill: rgb("#ffe4e6"),
    stroke_c: c_rose,
    "High-Visibility SOS",
    [High output (\~1,120 lm)\ *4–5 hours* · faster repeat],
    title_color: c_rose,
  )
  #fc_pill(
    377pt, 450pt, w: 144pt, h: 16pt, bg: white, bd: c_rose_bd,
    text(size: 7pt, fill: c_obsidian)[#text(weight: "bold", fill: c_rose)[↑] #keycap("1C", size: 6.6pt) / #keycap("1H", size: 6.6pt) Exit],
  )
]

// =============================================================================
// PAGE 2: CHEAT SHEET, BRIGHTNESS CURVE & GLOWING LIGHTS
// =============================================================================
#pagebreak()

= 1. Quick Reference

#table(
  columns: (auto, 1fr, 1fr, 1fr),
  align: left + horizon,
  inset: (x: 6.5pt, y: 2.9pt),
  stroke: (x: none, y: 0.5pt + c_hairline),
  fill: (x, y) => if y == 0 { c_obsidian } else if calc.odd(y) { white } else { c_surface },
  table.header(
    text(fill: white, weight: "bold", size: 8.2pt)[Gesture],
    text(fill: white, weight: "bold", size: 8.2pt)[From Off],
    text(fill: white, weight: "bold", size: 8.2pt)[While On],
    text(fill: white, weight: "bold", size: 8.2pt)[In Lockout],
  ),
  keycap("1C"),
  [Turn *on* at your last saved brightness],
  [Save brightness and turn *off*],
  text(fill: c_muted)[---],

  keycap("1H"),
  [*Moonlight* (ultra-low); keep holding to ramp *up*],
  [Ramp *brighter* (always up)],
  [*Momentary moonlight* (while held)],

  keycap("2C"),
  [Jump directly to *Turbo* (full 40 W)],
  [Toggle between *Turbo* and normal *on*],
  text(fill: c_muted)[---],

  keycap("2H"),
  text(fill: c_muted)[---],
  [Ramp *dimmer* (works from Turbo too)],
  text(fill: c_muted)[---],

  keycap("3C"),
  [*Diagnostics* (blinks battery and info)],
  [Toggle *smooth* (1 blink) ↔ *5-step* (2 blinks)],
  text(fill: c_muted)[---],

  keycap("4C"),
  [*Lock* the light (0.5 s red flash)],
  [Save brightness and *lock* (0.5 s red flash)],
  [*Unlock* to standby (0.5 s green flash, no beam)],

  keycap("5C"),
  [Start emergency *SOS* beacon],
  [Save brightness and start *SOS* beacon],
  text(fill: c_muted)[---],

  keycap("6C"),
  [*Aux LED setup* (0.5 s cyan flash)],
  text(fill: c_muted)[---],
  text(fill: c_muted)[---],
)
#v(-3pt)
#text(size: 7.5pt, fill: c_muted)[
  *In lockout:* All dashes (---) are ignored to prevent accidental activation. #h(4pt)
  *In sub-modes:* #keycap("1C") / #keycap("1H") exits to off · #keycap("4C") locks.
]

= 2. Brightness & Ramping

// Custom Vector Brightness Curve Diagram: 532pt x 78pt
#block(
  fill: c_surface,
  stroke: 0.6pt + c_hairline,
  radius: 5pt,
  inset: 0pt,
  width: 532pt,
  height: 78pt,
)[
  #place(dx: 12pt, dy: 5pt, text(size: 7.6pt, weight: "bold", fill: c_obsidian)[Smooth vs. 5-Step Ramping & Turbo])
  #place(dx: 298pt, dy: 5pt, text(size: 7.2pt, fill: c_muted)[#keycap("3C") while on toggles smooth ↔ 5-step])

  // Baseline axis
  #place(dx: 28pt, dy: 60pt, line(length: 476pt, stroke: 0.8pt + c_border))

  // Smooth curve from Moonlight (38, 57) up to Ceiling (405, 23)
  #place(
    dx: 0pt, dy: 0pt,
    curve(
      stroke: (paint: c_amber, thickness: 2pt, cap: "round"),
      curve.move((38pt, 57pt)),
      curve.cubic((165pt, 56pt), (285pt, 47pt), (405pt, 24pt)),
    ),
  )

  // Dashed jump to Turbo
  #place(
    dx: 0pt, dy: 0pt,
    curve(
      stroke: (paint: c_turbo, thickness: 1.3pt, dash: (2.5pt, 2.5pt)),
      curve.move((405pt, 24pt)),
      curve.line((465pt, 14pt)),
    ),
  )

  // Moonlight dot
  #place(dx: 34pt, dy: 53pt, circle(radius: 3.8pt, fill: white, stroke: 1.5pt + c_slate_dark))
  #place(dx: 14pt, dy: 64pt, text(size: 6.6pt, weight: "bold", fill: c_slate_dark)[Moonlight])

  // 5 Stepped dots along the curve
  #for (i, pt) in ((128pt, 53pt), (206pt, 48pt), (278pt, 41pt), (344pt, 33pt), (405pt, 24pt)).enumerate() {
    place(dx: pt.at(0) - 3.8pt, dy: pt.at(1) - 3.8pt, circle(radius: 3.8pt, fill: c_amber, stroke: 1.1pt + white))
    let lbl = if i == 4 [Step 5 (ceiling)] else [Step #(i + 1)]
    place(dx: pt.at(0) - 20pt, dy: 64pt, box(width: 48pt)[#align(center, text(size: 6.5pt, fill: c_body)[#lbl])])
  }

  // Turbo Peak dot
  #place(dx: 461pt, dy: 9.5pt, circle(radius: 4.5pt, fill: c_turbo, stroke: 1.3pt + white))
  #place(dx: 438pt, dy: 21pt, box(width: 58pt)[#align(center, text(size: 6.8pt, weight: "bold", fill: c_turbo)[TURBO (2C)\ 40 W max])])

  // Directional hold arrows
  #fc_arrow(((225pt, 20pt), (340pt, 20pt)), c_amber, width: 1.1pt)
  #fc_pill(242pt, 20pt, w: 80pt, h: 13pt, bg: white, bd: c_amber_bd, text(size: 6.4pt, fill: c_obsidian)[#text(weight: "bold", fill: c_amber)[1H] always brighter])

  #fc_arrow(((195pt, 34pt), (85pt, 34pt)), c_slate_dark, width: 1.1pt)
  #fc_pill(104pt, 34pt, w: 78pt, h: 13pt, bg: white, bd: c_border, text(size: 6.4pt, fill: c_obsidian)[#text(weight: "bold", fill: c_slate_dark)[2H] always dimmer])
]

#v(3pt)

#grid(
  columns: (1fr, 1fr),
  gutter: 7pt,
  row-gutter: 4.5pt,
  info_card("Mode Memory", accent: c_amber, h: 50pt, inset_y: 4.5pt, text_size: 7.7pt)[
    Turning off (#keycap("1C")), locking (#keycap("4C")), or starting SOS (#keycap("5C")) saves your steady brightness. #keycap("2C") *Turbo* never overwrites memory.
  ],
  info_card("Moonlight (1H from Off)", accent: c_slate_dark, h: 50pt, inset_y: 4.5pt, text_size: 7.7pt)[
    Hold #keycap("1H") from off for ultra-low light. Release within about 0.34 s to stay in moonlight, or keep holding to ramp up.
  ],
  info_card("Smooth or 5-Step Ramping", accent: c_ember, h: 50pt, inset_y: 4.5pt, text_size: 7.7pt)[
    While on, tap #keycap("3C") to switch: *1 blink* = smooth ramping; *2 blinks* = 5 evenly spaced steps (0.5 s/step on #keycap("1H") / #keycap("2H")).
  ],
  info_card("Lockout & Momentary Moonlight (4C)", accent: c_red, h: 50pt, inset_y: 4.5pt, text_size: 7.7pt)[
    #keycap("4C") locks (*0.5 s red aux*); hold #keycap("1H") for temporary moonlight. #keycap("4C") unlocks (*0.5 s green aux*, zero main flash).
  ],
)

= 3. Auxiliary LEDs & Side Button

// Custom Vector Battery Color Spectrum Bar: 532pt x 43pt
#block(
  fill: c_surface,
  stroke: 0.6pt + c_hairline,
  radius: 5pt,
  inset: 0pt,
  width: 532pt,
  height: 43pt,
)[
  #place(dx: 10pt, dy: 4pt, text(size: 7.5pt, weight: "bold", fill: c_obsidian)[Standby Battery Indicator (Default Aux Mode)])
  #let segs = (
    (c_red, "Red · < 3.25 V", "Recharge now"),
    (c_amber, "Amber · 3.25–3.54 V", "Low"),
    (c_green, "Green · 3.55–3.79 V", "Moderate"),
    (c_cyan, "Cyan · 3.80–3.99 V", "Healthy"),
    (c_blue, "Blue · ≥ 4.00 V", "Full"),
  )
  #for (i, s) in segs.enumerate() {
    let sx = 10pt + i * 102.5pt
    place(dx: sx, dy: 16pt, rect(width: 99pt, height: 8pt, radius: 2pt, fill: s.at(0)))
    place(dx: sx, dy: 26pt, box(width: 99pt)[
      #align(center)[
        #text(size: 6.5pt, weight: "bold", fill: c_obsidian, s.at(1))
        #v(-2.5pt)
        #text(size: 6.1pt, fill: c_muted, s.at(2))
      ]
    ])
  }
]

#v(3pt)

#grid(
  columns: (1.08fr, 0.92fr),
  gutter: 8pt,
  info_card("Aux LED Setup (6C from Off) & Side Button", accent: c_cyan, inset_y: 4.5pt, text_size: 7.5pt)[
    - *Enter setup (#keycap("6C")):* From off, tap #keycap("6C") (*0.5 s cyan flash*).
    - *Brightness (#keycap("2C")):* Cycles *off → low → high* immediately.
    - *Mode or color (#keycap("3C")):* Cycles *battery voltage → red → amber → green → cyan → blue → magenta → white → rainbow* (1.5 s preview; wakes to *low* if *off*).
    - *Exit (#keycap("1C")):* Tap #keycap("1C") when finished --- saves automatically.
    - *Side button LED:* Soft finder in standby/lockout, brighter at higher output, and glows *red* while USB-C charging.
  ],
  block(
    fill: white,
    stroke: 0.6pt + c_hairline,
    radius: 4pt,
    inset: 0pt,
    clip: true,
    width: 100%,
  )[
    #set text(size: 7.7pt)
    #table(
      columns: (auto, 1fr),
      align: left + horizon,
      inset: (x: 6pt, y: 3.3pt),
      stroke: (x: none, y: 0.5pt + c_hairline),
      fill: (x, y) => if y == 0 { c_obsidian } else if calc.odd(y) { white } else { c_surface },
      table.header(
        text(fill: white, weight: "bold", size: 7.8pt)[Aux Color],
        text(fill: white, weight: "bold", size: 7.8pt)[Status Indication],
      ),
      swatch(c_green, [*Green*]), [Unlocked (#keycap("4C"), 0.5 s)],
      swatch(c_red, [*Red*]), [Locked (#keycap("4C"), 0.5 s) or fault reset (1 s)],
      swatch(c_cyan, [*Cyan*]), [Aux setup entered (#keycap("6C"), 0.5 s)],
      swatch(c_amber, [*Amber / Blue*]), [Temperature readout: amber ≥ 0 °C · blue \< 0 °C],
      swatch(c_magenta, [*Magenta*]), [Model ID (1001) or safe-bringup boot],
    )
  ],
)

// =============================================================================
// PAGE 3: READING BLINKS (3C), EMERGENCY S-O-S (5C), BATTERY & CARE
// =============================================================================
#pagebreak()

= 4. Diagnostics (3C from Off)

From off, tap #keycap("3C") to blink out live readings in a continuous loop until you tap #keycap("1C") (or #keycap("1H")) to stop. Tap #keycap("2C") to advance to the next readout, or #keycap("4C") to lock.

// Custom Vector Visual Blink Decoder Diagram: 532pt x 94pt
#block(
  fill: c_surface,
  stroke: 0.6pt + c_hairline,
  radius: 5pt,
  inset: 0pt,
  width: 532pt,
  height: 94pt,
)[
  #place(dx: 10pt, dy: 7pt, text(size: 7.8pt, weight: "bold", fill: c_obsidian)[How to Read Blink-Out Digits --- Example: 4.0 V Battery])
  #place(dx: 422pt, dy: 7pt, text(size: 7.2pt, fill: c_blue)[Low-power blink output])

  // Timeline base
  #place(dx: 12pt, dy: 48pt, line(length: 508pt, stroke: 0.8pt + c_border))

  // 2s lead-in
  #place(dx: 14pt, dy: 27pt, box(width: 54pt)[#align(center, text(size: 6.7pt, fill: c_muted)[2 s pause])])
  #place(dx: 14pt, dy: 52pt, box(width: 54pt)[#align(center, text(size: 6.6pt, fill: c_muted)[Lead-in])])

  // 3 rapid start flashes
  #for i in (0, 1, 2) {
    place(dx: 76pt + i * 10pt, dy: 34pt, rect(width: 6pt, height: 14pt, radius: 1.5pt, fill: c_blue))
  }
  #place(dx: 68pt, dy: 52pt, box(width: 44pt)[#align(center, text(size: 6.5pt, weight: "bold", fill: c_blue)[3 rapid\ flashes])])

  // 2s pause
  #place(dx: 116pt, dy: 35pt, box(width: 48pt)[#align(center, text(size: 6.7pt, fill: c_muted)[2 s pause])])

  // 4 short dits = digit 4
  #for i in (0, 1, 2, 3) {
    place(dx: 170pt + i * 18pt, dy: 28pt, rect(width: 11pt, height: 20pt, radius: 2pt, fill: c_amber))
  }
  #place(dx: 168pt, dy: 52pt, box(width: 70pt)[#align(center, text(size: 7.2pt, weight: "bold", fill: c_obsidian)[4 short = "4"])])

  // 2s pause
  #place(dx: 244pt, dy: 35pt, box(width: 52pt)[#align(center, text(size: 6.7pt, fill: c_muted)[2 s pause])])

  // 1 long dah = digit 0
  #place(dx: 302pt, dy: 26pt, rect(width: 38pt, height: 22pt, radius: 2.5pt, fill: c_ember))
  #place(dx: 294pt, dy: 52pt, box(width: 56pt)[#align(center, text(size: 7.2pt, weight: "bold", fill: c_ember)[1 long = "0"])])

  // 2s pause + repeat
  #place(dx: 354pt, dy: 35pt, box(width: 66pt)[#align(center, text(size: 6.7pt, fill: c_muted)[2 s pause…])])
  #place(dx: 424pt, dy: 34pt, rect(width: 6pt, height: 14pt, radius: 1.5pt, fill: c_blue))
  #place(dx: 434pt, dy: 34pt, rect(width: 6pt, height: 14pt, radius: 1.5pt, fill: c_blue))
  #place(dx: 444pt, dy: 34pt, rect(width: 6pt, height: 14pt, radius: 1.5pt, fill: c_blue))
  #place(dx: 420pt, dy: 52pt, box(width: 96pt)[#align(center, text(size: 6.7pt, fill: c_muted)[Repeats until #keycap("1C")])])

  // Legend row at bottom
  #place(
    dx: 12pt, dy: 74pt,
    text(size: 7.4pt, fill: c_body)[
      *Key:* #text(weight: "bold", fill: c_amber)[Short blink (0.25 s)] = count 1–9 #h(8pt) · #h(8pt)
      #text(weight: "bold", fill: c_ember)[Long blink (0.75 s)] = *0* #h(8pt) · #h(8pt)
      *2 s dark pause* = separates digits #h(8pt) · #h(8pt)
      *3 rapid flashes* = cycle start
    ],
  )
]

#v(5pt)

#table(
  columns: (auto, auto, 1fr, auto),
  align: left + horizon,
  inset: (x: 7pt, y: 5pt),
  stroke: (x: none, y: 0.5pt + c_hairline),
  fill: (x, y) => if y == 0 { c_obsidian } else if calc.odd(y) { white } else { c_surface },
  table.header(
    text(fill: white, weight: "bold", size: 8.2pt)[Order (2C)],
    text(fill: white, weight: "bold", size: 8.2pt)[Aux Color],
    text(fill: white, weight: "bold", size: 8.2pt)[Reading],
    text(fill: white, weight: "bold", size: 8.2pt)[Example (/ = 2 s pause)],
  ),
  [*1. Battery Voltage*],
  [Live battery color],
  [Whole volts, pause, then tenths (rounded to nearest 0.1 V)],
  [4.0 V → `· · · ·  /  —`],

  [*2. Temperature (°C)*],
  [#swatch(c_amber, [Amber ≥ 0 °C]) · #swatch(c_blue, [Blue \< 0 °C])],
  [Internal chip temperature magnitude (0–99 °C)],
  [26 °C → `· ·  /  · · · · · ·`],

  [*3. Firmware Version*],
  swatch(c_cyan, [Cyan]),
  [Installed firmware version (v#fw_ver)],
  [0.2.5 → `—  /  · ·  /  · · · · ·`],

  [*4. Model ID*],
  swatch(c_magenta, [Magenta]),
  [4-digit hardware model code (1001)],
  [1001 → `·  /  —  /  —  /  ·`],
)

#v(2pt)
#callout(c_blue_bg, c_blue, "Low-Battery Diagnostics Fallback (about 3.05–3.30 V)")[
  If battery voltage is too low to energize the main beam safely, tapping #keycap("3C") from off displays live battery status on the RGB auxiliary LEDs for 1 second instead.
]

= 5. Emergency SOS Beacon (5C)

Tap #keycap("5C") from off, on, or Turbo to signal international Morse SOS (*· · · — — — · · ·*). Low red auxiliary LEDs stay lit so the light remains easy to locate. Tap #keycap("1C") or #keycap("1H") to stop, or #keycap("4C") to lock. *(Ignored in lockout.)*

// Custom Vector SOS Waveform: 532pt x 48pt
#block(
  fill: c_rose_bg,
  stroke: 0.6pt + c_rose_bd,
  radius: 5pt,
  inset: 0pt,
  width: 532pt,
  height: 48pt,
)[
  #place(dx: 10pt, dy: 7pt, text(size: 7.6pt, weight: "bold", fill: c_rose)[International Morse SOS Pattern])
  #place(dx: 12pt, dy: 30pt, line(length: 508pt, stroke: 0.7pt + c_rose_bd))
  // S = 3 dits
  #for i in (0, 1, 2) {
    place(dx: 18pt + i * 16pt, dy: 18pt, rect(width: 10pt, height: 12pt, radius: 1.5pt, fill: c_rose))
  }
  // O = 3 dahs
  #for i in (0, 1, 2) {
    place(dx: 76pt + i * 36pt, dy: 16pt, rect(width: 28pt, height: 14pt, radius: 2pt, fill: c_rose))
  }
  // S = 3 dits
  #for i in (0, 1, 2) {
    place(dx: 192pt + i * 16pt, dy: 18pt, rect(width: 10pt, height: 12pt, radius: 1.5pt, fill: c_rose))
  }
  #place(dx: 248pt, dy: 19pt, text(size: 7.2pt, fill: c_body)[← *about 4 s pause* (Endurance) or *2 s pause* (High-Visibility) → repeats])
  #place(dx: 18pt, dy: 34pt, text(size: 6.7pt, fill: c_muted)[0.25 s short · 0.75 s long · 0.25 s gap · low red aux finder])
]

#v(5pt)

#grid(
  columns: (1fr, 1fr),
  gutter: 8pt,
  info_card("Endurance SOS (Default on 5C)", accent: c_rose, h: 48pt)[
    *Balanced output · 31–37 hours* on a 21700 cell. Repeats about every 4 seconds for multi-day runtime.
  ],
  info_card("High-Visibility SOS (Tap 2C in SOS)", accent: c_turbo, h: 48pt)[
    *High output (about 1,120 lumens) · 3.9–4.7 hours.* Faster 2-second repeat pause. Tap #keycap("2C") again to toggle back.
  ],
)

= 6. Battery, USB-C Charging & Care

#grid(
  columns: (1fr, 1fr, 1fr),
  gutter: 8pt,
  info_card("USB-C Charging", accent: c_green, h: 74pt)[
    Connect any standard 5 V USB-C charger (works even in lockout). The *side button glows red* while charging (up to about 10 W) and changes or turns off when full.
  ],
  info_card("Battery & Contact Care", accent: c_amber, h: 74pt)[
    Use a single high-drain *21700* Li-ion cell (3.0–4.2 V). Keep tailcap threads and bare contact rings clean for reliable 40 W Turbo output and bounce-free resets.
  ],
  info_card("Waking After Deep Discharge", accent: c_blue, h: 74pt)[
    When a cell is depleted, Ember cuts all output (including aux LEDs) to protect the battery. After charging or inserting a fresh cell, *tap #keycap("1C") once* to wake the light.
  ],
)

// =============================================================================
// PAGE 4: TECHNICAL REFERENCE & SAFETY ENGINEERING
// =============================================================================
#pagebreak()

#block(
  fill: c_obsidian,
  radius: 5pt,
  inset: (x: 12pt, y: 6.5pt),
  width: 100%,
)[
  #grid(
    columns: (1fr, auto),
    align: (left + horizon, right + horizon),
    [
      #text(size: 11.8pt, weight: "bold", fill: white)[Technical Reference & Safety Engineering]
      #v(0.5pt)
      #text(size: 7.7pt, fill: rgb("#cbd5e1"))[
        Hardware Protections, Regulation Curves, Cutoffs, Reset Thresholds & Electrical Specifications
      ]
    ],
    text(font: ("PT Mono", "DejaVu Sans Mono"), size: 7.6pt, fill: rgb("#fdba74"))[
      lume-x1-attiny1616 · HWID 1001 · v#fw_ver
    ],
  )
]

#v(4pt)

// Dual Protection Envelope Diagrams: 532pt x 78pt
#grid(
  columns: (260pt, 260pt),
  gutter: 12pt,
  block(fill: c_surface, stroke: 0.6pt + c_hairline, radius: 4.5pt, width: 260pt, height: 78pt)[
    #place(dx: 8pt, dy: 5pt, text(size: 7.4pt, weight: "bold", fill: c_obsidian)[Thermal Envelope (°C ATtiny1616 Die)])
    #place(dx: 8pt, dy: 19pt, rect(width: 96pt, height: 9pt, radius: (left: 2pt), fill: c_green))
    #place(dx: 104pt, dy: 19pt, rect(width: 30pt, height: 9pt, fill: c_amber))
    #place(dx: 134pt, dy: 19pt, rect(width: 72pt, height: 9pt, fill: c_turbo))
    #place(dx: 206pt, dy: 19pt, rect(width: 46pt, height: 9pt, radius: (right: 2pt), fill: c_red))

    #place(dx: 8pt, dy: 31pt, text(size: 6.4pt, fill: c_green, weight: "bold")[≤ 45 °C])
    #place(dx: 8pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[Hard clear\ (4× cool)])

    #place(dx: 74pt, dy: 31pt, text(size: 6.4pt, fill: c_amber, weight: "bold")[≤ 47 °C])
    #place(dx: 72pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[Soft\ unlock])

    #place(dx: 122pt, dy: 31pt, text(size: 6.4pt, fill: c_turbo, weight: "bold")[50 °C ceiling])
    #place(dx: 122pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[3-band stepdown\ floor L61 (\~1.1 W)])

    #place(dx: 198pt, dy: 31pt, text(size: 6.4pt, fill: c_red, weight: "bold")[≥ 65 °C trip])
    #place(dx: 198pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[1-sample ISR\ hard shutoff])

    #place(dx: 8pt, dy: 63pt, text(size: 6.2pt, fill: c_muted)[Safe-bringup profile: 35 °C soft / 45 °C hard / 30 °C clear])
  ],
  block(fill: c_surface, stroke: 0.6pt + c_hairline, radius: 4.5pt, width: 260pt, height: 78pt)[
    #place(dx: 8pt, dy: 5pt, text(size: 7.4pt, weight: "bold", fill: c_obsidian)[Battery Voltage Envelope (1S Li-Ion VDD)])
    #place(dx: 8pt, dy: 19pt, rect(width: 42pt, height: 9pt, radius: (left: 2pt), fill: c_red))
    #place(dx: 50pt, dy: 19pt, rect(width: 42pt, height: 9pt, fill: c_turbo))
    #place(dx: 92pt, dy: 19pt, rect(width: 40pt, height: 9pt, fill: c_amber))
    #place(dx: 132pt, dy: 19pt, rect(width: 82pt, height: 9pt, fill: c_green))
    #place(dx: 214pt, dy: 19pt, rect(width: 38pt, height: 9pt, radius: (right: 2pt), fill: c_red))

    #place(dx: 8pt, dy: 31pt, text(size: 6.4pt, fill: c_red, weight: "bold")[\< 2.95 V])
    #place(dx: 8pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[Cut ×2\ power-down])

    #place(dx: 52pt, dy: 31pt, text(size: 6.4pt, fill: c_turbo, weight: "bold")[\< 3.05 V])
    #place(dx: 52pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[-24 ×2\ cut ×4])

    #place(dx: 92pt, dy: 31pt, text(size: 6.4pt, fill: c_amber, weight: "bold")[\< 3.15 V])
    #place(dx: 92pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[-12 lvl\ / 2.50 s])

    #place(dx: 134pt, dy: 31pt, text(size: 6.4pt, fill: c_green, weight: "bold")[3.30 / 3.45 V])
    #place(dx: 134pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[Rearm ×4 / full\ ceiling (V250 ≥ 3.35)])

    #place(dx: 213pt, dy: 31pt, text(size: 6.4pt, fill: c_red, weight: "bold")[> 4.50 V])
    #place(dx: 213pt, dy: 40pt, text(size: 6.1pt, fill: c_muted)[OVP ×2\ ≤ 4.45 ×4])

    #place(dx: 8pt, dy: 63pt, text(size: 6.2pt, fill: c_muted)[BOD brownout: 2.6 V (#text(font: ("PT Mono", "DejaVu Sans Mono"), size: 6pt)[BODCFG=0x5E], 125 Hz sampled sleep)])
  ],
)

= Safety Thresholds, Regulation & Fault Recovery

#set text(size: 8.1pt)
#table(
  columns: (112pt, 1fr),
  inset: (x: 6pt, y: 3.6pt),
  stroke: (x: none, y: 0.5pt + c_hairline),
  fill: (x, y) => if y == 0 { c_obsidian } else if calc.odd(y) { white } else { c_surface },
  table.header(
    text(fill: white, weight: "bold", size: 7.8pt)[Protection Layer],
    text(fill: white, weight: "bold", size: 7.8pt)[Exact Trigger, Firmware Action & Recovery Mechanics],
  ),
  [*Thermal Regulation*\ (50 °C die / 35 °C safe-bringup)],
  [
    Progressive 3-band stepdown above 50 °C MCU die to `min_therm_level = 61` (\~1.1 W): Band 1 gradual (-4 / -2 per 0.75 s), Band 2 (+4 °C) and Band 3 (+8 °C) immediate -6 / -12 cuts. Blocks #keycap("1H") / #keycap("2C") above ceiling; unlocks ≤ 47 °C (never auto-brightens). Discrete DD FET boards (`regulated_ceil < max_level`) preempt over-ceiling drive immediately with zero cooldown. \
    _Bench correlation:_ Front MCPCB leads MCU die by \~20–25 °C on cold 40 W Turbo bursts, peaking near \~77 °C (safe for solder/junction limits) before Band 2/3 regulation settles the head into the \~50 °C range.
  ],
  [*Hard Overtemp (65 °C)*\ & Dead Temp Sensor],
  [
    Single ADC reading ≥ 65 °C (45 °C safe-bringup) fires `safe_kill_outputs()` inside `__isr_adc0`, clears non-fault aux feedback, and latches `HARD_TEMP_LATCHED`. Clears after 4 consecutive readings ≤ 45 °C (≤ 30 °C safe-bringup). Missing (`None`) or frozen (≥ 2 s) temp sensor derates immediately and latches hard shutoff at 3 s (192 ticks).
  ],
  [*Low-Voltage Protection*\ & Stale Battery Guard],
  [
    - *Mild sag (\< 3.15 V, 8 fresh samples):* Sheds -12 levels (\~50% power) on 2.50 s (160-tick) cooldown.
    - *Heavy sag (\< 3.05 V, 2 fresh samples):* Bypasses cooldown, sheds -24 levels (\~75–80% power) before cutoff.
    - *Cutoff & Recovery:* \< 3.05 V ×4 or \< 2.95 V ×2 cuts main + aux into deep `PowerDown` (`RTC_PIT` off). Rearms after 4 samples ≥ 3.30 V (full ceiling ≥ 3.45 V); #keycap("1C") wakes MCU (\~0.25 s) to clear latch. Missing (0.25 s) or stale (≥ 2 s) battery reading latches cutoff.
  ],
  [*Overvoltage (> 4.50 V)*\ & Reset / Switch Guards],
  [
    - *OVP:* > 4.50 V ×2 kills main + aux until ≤ 4.45 V ×4 and wake.
    - *Brownout / Fault Reset:* `BODCFG = 0x5E` (2.6 V). Fault resets require post-reset cool + voltage check and blink 1.00 s red aux (if not OVP). Held/shorted e-switch at boot is ignored until debounced release.
  ],
)
#set text(size: 9pt)

= Hardware Architecture, UDR Curve & Timing Specifications

#grid(
  columns: (1fr, 1fr),
  gutter: 8pt,
  info_card("UDR Boost Driver & 136-Level Ramp", accent: c_ember, h: 158pt, inset_y: 5pt, text_size: 7.5pt)[
    - *Perceptual Curve:* Stevens *p = 5.0* across levels 1–136 (≤ 2.7% max DAC error, 0 forced bumps); bench-calibrated 1 : 100 : 11,200 shunts: Path 1 (1–12), Path 2 (13–46), Path 3 (47–136).
    - *Key Levels:* Moon 1, Blinky 19 (\~13.2 mW), Default 55 (\~0.72 W), SOS 64 (\~1.38 W, \~3.98 s gap) / High-Vis 97 (\~8.52 W, 2.00 s gap), Stepped `[13, 39, 65, 91, 117]` (0.50 s/step), Ceiling 117 (\~20 W), Turbo 136 (40 W).
    - *Glitch-Free Shifting:* Active shifts use #text(font: ("PT Mono", "DejaVu Sans Mono"), size: 7pt)[lower → 15 µs settle → raise] (zero `DAC = 0` blanking). Cold start: #text(font: ("PT Mono", "DejaVu Sans Mono"), size: 7pt)[DAC=0 → PB3 → 9 ms → V055 pilot (≤ 6) → staged ramp (31, 68, 97, 98, 116)].
    - *2.50 V VREF:* Boots locked out; off \< 3.25 V, rearm ≥ 3.35 V, \~2 s sag backoff.
  ],
  info_card("MCU Clocks, Timers, NVRAM & USB-C", accent: c_slate_dark, h: 158pt, inset_y: 5pt, text_size: 7.5pt)[
    - *MCU & Clocks:* ATtiny1616 at 5 MHz (20 MHz / 4, verified before `sei`); `RTC_PIT` runs 64 Hz Active (15.625 ms tick) and 8 Hz Standby.
    - *UI & CW Timings:* #keycap("1H") Moon-to-ramp 22 ticks (\~0.34 s); aux confirm 0.50 s (32), alert 1.00 s (64), preview \~1.48 s (95); CW dit 0.25 s (16), intra-digit 0.50 s (32), dah 0 = 0.75 s (48), digit/lead-in gap 2.00 s (128), 3× marker \~0.31 s.
    - *Wear-Leveled NVRAM:* 3-phase commit across 8 × 32 B EEPROM pages (#text(font: ("PT Mono", "DejaVu Sans Mono"), size: 7pt)[ER → ERWP+CRC8 → batt check → WP 0xC3 → readback]), post-off only (`CONFIG_VERSION` guarded).
    - *USB-C:* TI `BQ25616` (5 V, \~10 W / \~2.2 A CC/CV). OTG (`7C`) disabled (`PA4` LOW; no VBUS-sense or `Rp`/DRP).
  ],
)

#v(4pt)

#callout(c_red_bg, c_red, "CRITICAL: If Power Was Lost During a Firmware Update")[
  Ember's UPDI flasher (`ember-cli`) verifies chip signature, serial number, and fuses before writing. *Do not insert a battery or apply main power* after a slipped UPDI probe or interrupted flash until a complete, byte-verified flash succeeds.
]
