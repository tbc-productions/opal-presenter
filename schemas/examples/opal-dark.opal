{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a16",
  "kind": "theme",
  "title": "Opal Dark",
  "created": "2026-11-29T09:00:00+11:00",
  "modified": "2026-11-29T09:00:00+11:00",
  "core": {},
  "metadata": {},
  "content": {
    "background": "#000000",
    "format": {
      "font": "Source Sans 3",
      "weight": 600,
      "size": 0.075,
      "color": "#FFFFFF",
      "lineHeight": 1.15,
      "outline": {
        "width": 0.03,
        "color": "#000000CC"
      },
      "shadow": {
        "color": "#000000B3",
        "x": 0.03,
        "y": 0.04,
        "blur": 0.08
      }
    },
    "fitting": {
      "mode": "shrink",
      "min": 0.035,
      "consistent": true
    },
    "transition": {
      "type": "fade",
      "duration": 0.6
    },
    "styleOverrides": {
      "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11": {
        "color": "#FFD36E"
      }
    },
    "fonts": [
      {
        "family": "Source Sans 3",
        "faces": [
          {"asset": "blake3:5b1e0c9a7d3f2468ace0135792468ace0135792468ace0135792468ace013575", "weight": 600, "embeddable": true},
          {"asset": "blake3:6c2f1dab8e4035790bdf1246803579bdf1246803579bdf1246803579bdf12468", "weight": 600, "italic": true, "embeddable": true}
        ],
        "fallbacks": [
          "Noto Sans"
        ]
      }
    ],
    "layers": [
      {
        "id": "background",
        "type": "video",
        "name": "Background video",
        "filters": [
          {"type": "brightness", "amount": 0.7},
          {"type": "blur", "radius": 0.004},
          {"type": "vignette", "amount": 0.4, "size": 0.6}
        ],
        "asset": "blake3:3fa9c1d2e3f405162738495a6b7c8d9e0f1a2b3c4d5e6f708192a3b4c5d6e7f8",
        "fit": "cover",
        "focus": {
          "x": 0.5,
          "y": 0.35
        },
        "loop": true,
        "muted": true
      }
    ],
    "masters": [
      {
        "id": "lyrics",
        "name": "Lyrics",
        "for": [
          "song",
          "slides"
        ],
        "layers": [
          {
            "id": "lyrics",
            "type": "text",
            "name": "Lyrics",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.9,
                "max": {
                  "h": 1.6
                }
              },
              "y": {
                "anchor": "start",
                "start": 0.06,
                "size": 0.66
              }
            },
            "placeholder": "lyrics",
            "fitting": {
              "balance": true,
              "group": "lyrics"
            }
          },
          {
            "id": "secondary",
            "type": "text",
            "name": "Second language",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.9,
                "max": {
                  "h": 1.6
                }
              },
              "y": {
                "anchor": "end",
                "end": 0.05,
                "size": 0.2
              }
            },
            "placeholder": "secondary",
            "format": {
              "italic": true,
              "size": 0.05,
              "color": "#D8E2F0"
            },
            "fitting": {
              "group": "lyrics"
            }
          }
        ]
      },
      {
        "id": "title",
        "name": "Title",
        "layers": [
          {
            "id": "title",
            "type": "text",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.8
              },
              "y": {
                "size": 0.3
              }
            },
            "placeholder": "title",
            "format": {
              "weight": 700,
              "size": 0.11
            },
            "fitting": {
              "mode": "fill",
              "max": 0.14,
              "consistent": false
            }
          },
          {
            "id": "copyright",
            "type": "text",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.8
              },
              "y": {
                "anchor": "end",
                "size": 0.12
              }
            },
            "placeholder": "copyright",
            "format": {
              "weight": 400,
              "size": 0.03,
              "outline": {
                "width": 0
              }
            },
            "fitting": {
              "consistent": false
            }
          }
        ]
      },
      {
        "id": "blank",
        "name": "Blank",
        "transition": {
          "type": "blur-in",
          "duration": 1
        },
        "layerOverrides": {
          "background": {
            "filters": [
              {"type": "brightness", "amount": 0.4},
              {"type": "blur", "radius": 0.01}
            ]
          }
        }
      }
    ]
  },
  "styleFallbacks": {
    "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11": {
      "name": "Emphasis",
      "i": true,
      "color": "#F5C542"
    }
  },
  "assets": [
    {"path": "media/2026/11/sunrise-loop.mp4", "blake3": "3fa9c1d2e3f405162738495a6b7c8d9e0f1a2b3c4d5e6f708192a3b4c5d6e7f8"},
    {"path": "fonts/SourceSans3-Semibold.ttf", "blake3": "5b1e0c9a7d3f2468ace0135792468ace0135792468ace0135792468ace013575"},
    {"path": "fonts/SourceSans3-SemiboldItalic.ttf", "blake3": "6c2f1dab8e4035790bdf1246803579bdf1246803579bdf1246803579bdf12468"}
  ]
}
