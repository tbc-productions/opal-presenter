{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-5747a27e0009",
  "kind": "theme",
  "title": "Flow",
  "created": "2026-12-07T00:00:00+11:00",
  "modified": "2026-12-07T00:00:00+11:00",
  "core": {},
  "metadata": {
    "opal:starter": true
  },
  "content": {
    "for": "songsAndPresentations",
    "palette": {
      "background": "#E7D4FF",
      "text": "#1B1F3A",
      "subtle": "#3E4466",
      "accent": "#5B3FD6",
      "accent2": "#B3261E",
      "surface": "#F6F0FF"
    },
    "background": "background",
    "format": {
      "font": "Inter",
      "weight": 600,
      "size": {
        "min": 0.072
      },
      "color": "text",
      "lineHeight": 1.25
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
        "id": "flow",
        "type": "shape",
        "name": "Flow",
        "shape": "rectangle",
        "fill": {
          "type": "linear",
          "angle": 120,
          "stops": [
            {"at": 0, "color": "#FFD6C2"},
            {"at": 0.33, "color": "#E7D4FF"},
            {"at": 0.67, "color": "#C9E8FF"},
            {"at": 1, "color": "#D9F5E6"}
          ],
          "animation": {
            "effect": "flow",
            "duration": 30
          }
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
