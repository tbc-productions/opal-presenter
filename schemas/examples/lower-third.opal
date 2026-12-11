{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a18",
  "kind": "theme",
  "title": "Lower third for streaming",
  "created": "2026-11-29T09:00:00+11:00",
  "modified": "2026-11-29T09:00:00+11:00",
  "core": {},
  "metadata": {},
  "content": {
    "background": "#00000000",
    "format": {
      "font": "Source Sans 3",
      "weight": 600,
      "color": "#FFFFFF",
      "lineHeight": 1.1
    },
    "fitting": {
      "mode": "shrink",
      "min": 0.03,
      "consistent": true,
      "balance": true
    },
    "transition": {
      "type": "fade",
      "duration": 0.25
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
                "end": 0.02,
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
                "placeholder": "lyrics",
                "format": {
                  "size": 0.05
                }
              }
            ]
          }
        ]
      },
      {
        "id": "title",
        "name": "Title",
        "layers": [
          {
            "id": "title-band",
            "type": "shape",
            "frame": {
              "area": "safe",
              "x": {
                "anchor": "start",
                "size": 0.45
              },
              "y": {
                "anchor": "end",
                "end": 0.02,
                "size": 0.12
              }
            },
            "shape": "rectangle",
            "fill": "#2F6F73E6"
          },
          {
            "id": "title",
            "type": "text",
            "frame": {
              "area": "safe",
              "x": {
                "anchor": "start",
                "start": 0.02,
                "size": 0.41
              },
              "y": {
                "anchor": "end",
                "end": 0.06,
                "size": 0.06
              }
            },
            "placeholder": "title",
            "format": {
              "size": 0.045,
              "align": "start"
            }
          },
          {
            "id": "copyright",
            "type": "text",
            "frame": {
              "area": "safe",
              "x": {
                "anchor": "start",
                "start": 0.02,
                "size": 0.41
              },
              "y": {
                "anchor": "end",
                "end": 0.025,
                "size": 0.035
              }
            },
            "placeholder": "copyright",
            "format": {
              "weight": 400,
              "size": 0.022,
              "align": "start"
            },
            "fitting": {
              "consistent": false
            }
          }
        ]
      }
    ]
  },
  "styleFallbacks": {},
  "assets": [
    {"path": "fonts/SourceSans3-Semibold.ttf", "blake3": "5b1e0c9a7d3f2468ace0135792468ace0135792468ace0135792468ace013575"}
  ]
}
