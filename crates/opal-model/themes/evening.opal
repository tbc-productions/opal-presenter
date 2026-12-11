{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-5747a27e0001",
  "kind": "theme",
  "title": "Evening",
  "created": "2026-12-07T00:00:00+11:00",
  "modified": "2026-12-07T00:00:00+11:00",
  "core": {},
  "metadata": {
    "opal:starter": true
  },
  "content": {
    "for": "songsAndPresentations",
    "palette": {
      "background": "#1E2C6B",
      "text": "#FFFFFF",
      "subtle": "#C9D3EF",
      "accent": "#9FC3FF",
      "accent2": "#FFB4A8",
      "surface": "#2B3F8F"
    },
    "background": "background",
    "format": {
      "font": "Inter",
      "weight": 600,
      "size": {
        "min": 0.072
      },
      "color": "text",
      "lineHeight": 1.25,
      "shadow": {
        "color": "#0000008C",
        "x": 0,
        "y": 0.03,
        "blur": 0.1
      }
    },
    "fitting": {
      "mode": "shrink",
      "min": {
        "min": 0.036
      },
      "consistent": true,
      "balance": true
    },
    "transition": {
      "type": "cut"
    },
    "layers": [
      {
        "id": "glow",
        "type": "shape",
        "name": "Glow",
        "shape": "rectangle",
        "fill": {
          "type": "radial",
          "centre": {
            "x": 0.5,
            "y": 0.4
          },
          "radius": 1,
          "stops": [
            {"at": 0, "color": "#2B3F8F"},
            {"at": 0.72, "color": "#0E1433"},
            {"at": 1, "color": "#0B1029"}
          ]
        }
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
            "name": "Body text",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.9
              },
              "y": {
                "anchor": "start",
                "start": 0.04,
                "size": 0.72
              }
            },
            "placeholder": "lyrics"
          },
          {
            "id": "secondary",
            "type": "text",
            "name": "Second language",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.9
              },
              "y": {
                "anchor": "end",
                "end": 0.12,
                "size": 0.12
              }
            },
            "placeholder": "secondary",
            "format": {
              "weight": 400,
              "italic": true,
              "size": {
                "min": 0.048
              },
              "color": "subtle"
            }
          },
          {
            "id": "copyright",
            "type": "text",
            "name": "Footer",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.9
              },
              "y": {
                "anchor": "end",
                "end": 0,
                "size": 0.11
              }
            },
            "placeholder": "copyright",
            "format": {
              "font": "Inter",
              "weight": 400,
              "size": {
                "min": 0.021
              },
              "color": "subtle",
              "lineHeight": 1.2,
              "align": "centre",
              "verticalAlign": "end"
            },
            "fitting": {
              "mode": "shrink",
              "min": {
                "min": 0.016
              },
              "consistent": false,
              "balance": false
            }
          }
        ]
      }
    ],
    "song": {
      "sectionLabel": {
        "show": true,
        "color": "accent",
        "weight": 600,
        "size": {
          "min": 0.032
        },
        "font": "Inter",
        "caps": "all",
        "continued": "(cont.)"
      }
    }
  },
  "styleFallbacks": {},
  "assets": []
}
