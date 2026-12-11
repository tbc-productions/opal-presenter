{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b01",
  "kind": "song",
  "title": "Unknown fields everywhere",
  "created": "2026-11-29T10:00:00Z",
  "core": {
    "authors": [
      {"name": "A. Writer", "x-author": 1}
    ],
    "key": "E",
    "songbooks": [
      {
        "name": "Book",
        "entry": "1",
        "x-book": {
          "a": 1,
          "b": 2
        }
      }
    ],
    "x-core": "kept"
  },
  "metadata": {
    "opal:favourite": true,
    "org.example:notes": {
      "a": "first",
      "z": "last"
    }
  },
  "content": {
    "sections": [
      {
        "id": "v1",
        "type": "verse",
        "slides": [
          [
            "[E]Line one",
            [{"text": "Line ", "glow": 0.5, "x-run": "r"}, {"chord": "B7", "x-chord": true}, {"text": "two", "b": true}]
          ]
        ],
        "x-section": "s"
      },
      {
        "id": "c",
        "type": "chorus",
        "slides": [
          [
            "Chorus"
          ]
        ],
        "x-later": null
      }
    ],
    "variations": [
      {
        "id": "default",
        "name": "Default",
        "overrides": {
          "c": {
            "slides": [
              [
                "Changed chorus"
              ]
            ],
            "x-override": "o"
          }
        },
        "x-variation": {
          "deep": {
            "deeper": [
              {}
            ]
          }
        }
      }
    ],
    "translations": {
      "fr": {
        "v1": {
          "slides": [
            [
              "Ligne un"
            ]
          ],
          "x-translation": "t"
        }
      }
    },
    "x-content": [
      1,
      2.5,
      "three"
    ]
  },
  "theme": {
    "ref": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7b02",
    "overrides": {
      "layers": {
        "title": {
          "hidden": true
        }
      }
    },
    "x-theme": "d"
  },
  "styleFallbacks": {
    "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11": {
      "name": "Emphasis",
      "i": true,
      "glow": 0.25,
      "x-fallback": "f"
    }
  },
  "assets": [],
  "x-after": "end",
  "x-envelope": {
    "alpha": [
      true,
      null
    ],
    "zeta": 1
  }
}
