{
  "format": "opal-item",
  "version": 1,
  "id": "00000000-0000-7000-8000-000000000001",
  "kind": "theme",
  "title": "Test Gradient",
  "core": {},
  "metadata": {
    "opal.import:source": "openlp",
    "opal.import:source-id": "Test Gradient"
  },
  "content": {
    "background": "#3C5A99",
    "transition": {
      "type": "slide",
      "duration": 0.4,
      "direction": "down"
    },
    "layers": [
      {
        "id": "background",
        "type": "shape",
        "shape": "rectangle",
        "fill": {
          "type": "linear",
          "angle": 135,
          "stops": [
            {"at": 0, "color": "#3C5A99"},
            {"at": 1, "color": "#0A1A3C"}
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
            "frame": {
              "x": {
                "anchor": "start",
                "start": 0.0833,
                "size": 0.8334
              },
              "y": {
                "anchor": "start",
                "start": 0.0926,
                "size": 0.5556
              }
            },
            "placeholder": "lyrics",
            "format": {
              "font": "Gill Sans",
              "weight": 700,
              "size": 0.0667,
              "color": "#FFFFFF",
              "lineHeight": 1.1,
              "letterSpacing": 0.0278,
              "align": "start",
              "verticalAlign": "end",
              "outline": {
                "width": 0.0741,
                "color": "#202020"
              },
              "shadow": {
                "color": "#000000",
                "x": 0.0741,
                "y": 0.0741,
                "blur": 0
              }
            }
          },
          {
            "id": "copyright",
            "type": "text",
            "frame": {
              "x": {
                "anchor": "start",
                "start": 0.02,
                "size": 0.96
              },
              "y": {
                "anchor": "start",
                "start": 0.9,
                "size": 0.08
              }
            },
            "placeholder": "copyright",
            "format": {
              "font": "Source Serif 4",
              "weight": 400,
              "italic": true,
              "size": 0.0148,
              "color": "#CCCCCC",
              "align": "start",
              "verticalAlign": "start"
            }
          }
        ]
      }
    ]
  },
  "styleFallbacks": {},
  "assets": []
}
