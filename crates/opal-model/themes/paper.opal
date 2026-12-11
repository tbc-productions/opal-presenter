{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-5747a27e000b",
  "kind": "theme",
  "title": "Paper",
  "created": "2026-12-07T00:00:00+11:00",
  "modified": "2026-12-07T00:00:00+11:00",
  "core": {},
  "metadata": {
    "opal:starter": true
  },
  "content": {
    "for": "songsAndPresentations",
    "palette": {
      "background": "#FFFFFF",
      "text": "#222222",
      "subtle": "#555555",
      "accent": "#2B4C7E",
      "accent2": "#A3242A",
      "surface": "#F2F2F2"
    },
    "background": "background",
    "format": {
      "font": "Source Serif 4",
      "weight": 700,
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
        "id": "paper",
        "type": "shape",
        "name": "Paper",
        "filters": [
          {"type": "noise", "amount": 0.35}
        ],
        "shape": "rectangle",
        "fill": "background"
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
        "weight": 700,
        "size": {
          "min": 0.032
        },
        "font": "Source Serif 4",
        "caps": "small",
        "continued": "(cont.)"
      }
    }
  },
  "styleFallbacks": {},
  "assets": []
}
