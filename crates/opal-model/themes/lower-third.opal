{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-5747a27e0004",
  "kind": "theme",
  "title": "Lower Third",
  "created": "2026-11-30T00:00:00+11:00",
  "modified": "2026-11-30T00:00:00+11:00",
  "core": {},
  "metadata": {
    "opal:starter": true
  },
  "content": {
    "background": "#00000000",
    "format": {
      "font": "Inter",
      "weight": 600,
      "size": 0.05,
      "color": "#FFFFFF",
      "lineHeight": 1.12
    },
    "fitting": {
      "mode": "shrink",
      "min": 0.03,
      "consistent": true,
      "balance": true
    },
    "transition": {
      "type": "cut"
    },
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
            "id": "band",
            "type": "group",
            "name": "Lower third",
            "frame": {
              "area": "safe",
              "x": {
                "size": 0.86,
                "max": {
                  "h": 1.7
                }
              },
              "y": {
                "anchor": "end",
                "end": 0.03,
                "size": 0.2
              }
            },
            "layers": [
              {
                "id": "bar",
                "type": "shape",
                "shape": "rounded-rectangle",
                "radius": 0.012,
                "fill": "#101820D9",
                "stroke": {
                  "width": 0.002,
                  "paint": "#FFFFFF33"
                }
              },
              {
                "id": "lyrics",
                "type": "text",
                "frame": {
                  "x": {
                    "start": {
                      "min": 0.03
                    },
                    "end": {
                      "min": 0.03
                    }
                  },
                  "y": {
                    "start": {
                      "min": 0.015
                    },
                    "end": {
                      "min": 0.015
                    }
                  }
                },
                "placeholder": "lyrics"
              }
            ]
          }
        ]
      }
    ],
    "bible": {
      "wordsOfJesus": {
        "show": true,
        "color": "#FFB4A8"
      },
      "headings": {
        "show": false
      },
      "footnotes": {
        "show": false
      }
    },
    "song": {
      "sectionLabel": {
        "show": false
      }
    }
  },
  "styleFallbacks": {},
  "assets": []
}
