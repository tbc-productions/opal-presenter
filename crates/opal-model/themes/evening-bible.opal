{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-5747a27e0006",
  "kind": "theme",
  "title": "Evening Bible",
  "created": "2026-12-07T00:00:00+11:00",
  "modified": "2026-12-07T00:00:00+11:00",
  "core": {},
  "metadata": {
    "opal:starter": true
  },
  "content": {
    "for": "bible",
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
      "weight": 500,
      "size": {
        "min": 0.046
      },
      "color": "text",
      "lineHeight": 1.32,
      "align": "start",
      "verticalAlign": "start",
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
        "min": 0.03
      },
      "consistent": false,
      "balance": false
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
        "id": "passage",
        "name": "Passage",
        "for": [
          "song",
          "slides"
        ],
        "layers": [
          {
            "id": "reference",
            "type": "text",
            "name": "Reference",
            "frame": {
              "area": "safe",
              "x": {
                "start": {
                  "min": 0.11
                },
                "end": {
                  "min": 0.11
                }
              },
              "y": {
                "anchor": "start",
                "start": {
                  "min": 0.05
                },
                "size": 0.07
              }
            },
            "placeholder": "reference",
            "format": {
              "font": "Inter",
              "weight": 600,
              "size": {
                "min": 0.034
              },
              "color": "accent",
              "lineHeight": 1.2
            },
            "fitting": {
              "mode": "shrink",
              "min": {
                "min": 0.022
              },
              "consistent": false,
              "balance": false
            }
          },
          {
            "id": "lyrics",
            "type": "text",
            "name": "Body text",
            "frame": {
              "area": "safe",
              "x": {
                "start": {
                  "min": 0.11
                },
                "end": {
                  "min": 0.11
                }
              },
              "y": {
                "anchor": "stretch",
                "start": {
                  "base": 0.09,
                  "min": 0.05
                },
                "end": {
                  "base": 0.2,
                  "min": 0.05
                }
              }
            },
            "placeholder": "lyrics"
          },
          {
            "id": "footnotes",
            "type": "text",
            "name": "Footnotes",
            "frame": {
              "area": "safe",
              "x": {
                "start": {
                  "min": 0.11
                },
                "end": {
                  "min": 0.11
                }
              },
              "y": {
                "anchor": "end",
                "end": {
                  "base": 0.07,
                  "min": 0.05
                },
                "size": 0.11
              }
            },
            "placeholder": "footnotes",
            "format": {
              "font": "Inter",
              "weight": 400,
              "size": {
                "min": 0.026
              },
              "color": "subtle",
              "lineHeight": 1.4
            },
            "fitting": {
              "mode": "shrink",
              "min": {
                "min": 0.018
              },
              "consistent": false,
              "balance": false
            }
          },
          {
            "id": "copyright",
            "type": "text",
            "name": "Footer",
            "frame": {
              "area": "safe",
              "x": {
                "start": {
                  "min": 0.11
                },
                "end": {
                  "min": 0.11
                }
              },
              "y": {
                "anchor": "end",
                "end": {
                  "min": 0.05
                },
                "size": 0.05
              }
            },
            "placeholder": "copyright",
            "format": {
              "font": "Inter",
              "weight": 400,
              "size": {
                "min": 0.02
              },
              "color": "#B7C2E3",
              "lineHeight": 1.2,
              "letterSpacing": 0.04,
              "align": "end",
              "verticalAlign": "end"
            },
            "fitting": {
              "mode": "shrink",
              "min": {
                "min": 0.014
              },
              "consistent": false,
              "balance": false
            }
          }
        ]
      }
    ],
    "bible": {
      "wordsOfJesus": {
        "show": true,
        "color": "accent2"
      },
      "headings": {
        "show": true,
        "color": "accent",
        "weight": 600,
        "size": {
          "min": 0.03
        },
        "font": "Inter",
        "caps": "small"
      },
      "footnotes": {
        "show": true,
        "color": "subtle",
        "size": {
          "min": 0.026
        },
        "rule": true
      }
    }
  },
  "styleFallbacks": {},
  "assets": []
}
