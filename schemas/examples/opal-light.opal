{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a17",
  "kind": "theme",
  "title": "Opal Light",
  "created": "2026-11-29T09:00:00+11:00",
  "modified": "2026-11-29T09:00:00+11:00",
  "core": {},
  "metadata": {},
  "content": {
    "background": "#F7F5F0",
    "format": {
      "font": "Source Sans 3",
      "weight": 500,
      "color": "#1F2A37",
      "lineHeight": 1.25
    },
    "fitting": {
      "mode": "shrink",
      "consistent": true,
      "balance": true
    },
    "transition": {
      "type": "slide",
      "duration": 0.4,
      "direction": "left"
    },
    "fonts": [
      {
        "family": "Source Sans 3",
        "faces": [
          {"asset": "blake3:5b1e0c9a7d3f2468ace0135792468ace0135792468ace0135792468ace013575", "weight": 600, "embeddable": true}
        ],
        "fallbacks": [
          "Noto Sans"
        ]
      }
    ],
    "layers": [
      {
        "id": "band",
        "type": "shape",
        "name": "Colour band",
        "frame": {
          "y": {
            "anchor": "end",
            "size": 0.08
          }
        },
        "shape": "rectangle",
        "fill": {
          "type": "linear",
          "angle": 90,
          "stops": [
            {"at": 0, "color": "#2F6F73"},
            {"at": 1, "color": "#8FC1B5"}
          ]
        }
      },
      {
        "id": "logo",
        "type": "image",
        "name": "Church logo",
        "frame": {
          "area": "safe",
          "x": {
            "anchor": "end",
            "size": {
              "h": 0.12
            }
          },
          "y": {
            "anchor": "start",
            "size": {
              "h": 0.12
            }
          },
          "aspect": 1
        },
        "asset": "blake3:7d30e2bc9f51468a1ce02357914680ace13579bdf02468ace13579bdf0246813",
        "fit": "contain"
      },
      {
        "id": "lyrics",
        "type": "text",
        "frame": {
          "area": "safe",
          "x": {
            "size": 0.8,
            "max": {
              "h": 1.5
            }
          },
          "y": {
            "anchor": "start",
            "start": 0.12,
            "size": 0.6
          }
        },
        "placeholder": "lyrics",
        "format": {
          "size": 0.07
        },
        "fitting": {
          "group": "lyrics"
        }
      },
      {
        "id": "secondary",
        "type": "text",
        "frame": {
          "area": "safe",
          "x": {
            "size": 0.8,
            "max": {
              "h": 1.5
            }
          },
          "y": {
            "anchor": "end",
            "end": 0.1,
            "size": 0.16
          }
        },
        "placeholder": "secondary",
        "format": {
          "italic": true,
          "size": 0.045,
          "color": "#4B5563"
        },
        "fitting": {
          "group": "lyrics"
        }
      }
    ]
  },
  "styleFallbacks": {},
  "assets": [
    {"path": "fonts/SourceSans3-Semibold.ttf", "blake3": "5b1e0c9a7d3f2468ace0135792468ace0135792468ace0135792468ace013575"},
    {"path": "themes/opal-light.opal.files/Linen.jpg", "blake3": "7d30e2bc9f51468a1ce02357914680ace13579bdf02468ace13579bdf0246813"}
  ]
}
