{
  "format": "opal-item",
  "version": 1,
  "id": "00000000-0000-7000-8000-000000000002",
  "kind": "theme",
  "title": "Test Picture",
  "core": {},
  "metadata": {
    "opal.import:source": "openlp",
    "opal.import:source-id": "Test Picture"
  },
  "content": {
    "background": "#102030",
    "transition": {
      "type": "cut"
    },
    "layers": [
      {"id": "background", "type": "image", "asset": "blake3:1bf86db4da5e9ed0165aedf199e21a59085b1d427677d42189c58ddd61f398cd", "fit": "contain"}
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
                "start": 0.02,
                "size": 0.96
              },
              "y": {
                "anchor": "start",
                "start": 0.02,
                "size": 0.86
              }
            },
            "placeholder": "lyrics",
            "format": {
              "font": "Arial",
              "weight": 400,
              "size": 0.0696,
              "color": "#FFFF00",
              "align": "centre",
              "verticalAlign": "centre",
              "shadow": {
                "color": "#000000",
                "x": 0.125,
                "y": 0.125,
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
              "font": "Arial",
              "weight": 400,
              "size": 0.0209,
              "color": "#FFFFFF",
              "align": "start",
              "verticalAlign": "start"
            }
          }
        ]
      }
    ]
  },
  "styleFallbacks": {},
  "assets": [
    {"blake3": "1bf86db4da5e9ed0165aedf199e21a59085b1d427677d42189c58ddd61f398cd"}
  ]
}
