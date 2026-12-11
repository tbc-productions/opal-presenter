{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-5747a27e0008",
  "kind": "theme",
  "title": "Plain Bible",
  "created": "2026-12-07T00:00:00+11:00",
  "modified": "2026-12-07T00:00:00+11:00",
  "core": {},
  "metadata": {
    "opal:starter": true
  },
  "content": {
    "for": "bible",
    "palette": {
      "background": "#000000",
      "text": "#FFFFFF",
      "subtle": "#A6A6A6",
      "accent": "#E0E0E0",
      "accent2": "#FF8F8F",
      "surface": "#262626"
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
      "verticalAlign": "start"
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
              "color": "text",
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
              "color": "#8C8C8C",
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
        "caps": "all"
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
