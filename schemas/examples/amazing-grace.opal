{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a10",
  "kind": "song",
  "title": "Amazing Grace",
  "created": "2026-11-29T10:00:00+11:00",
  "modified": "2026-11-29T10:00:00+11:00",
  "core": {
    "authors": [
      {"name": "John Newton", "role": "words"}
    ],
    "copyright": "Public domain",
    "key": "G",
    "tempo": 72,
    "songbooks": [
      {"name": "Hymns", "entry": "103"}
    ],
    "topics": [
      "Grace"
    ]
  },
  "metadata": {
    "org.mychurch:campus": "North",
    "org.mychurch:season": [
      "Lent",
      "Easter"
    ]
  },
  "content": {
    "language": "en",
    "sections": [
      {
        "id": "v1",
        "type": "verse",
        "label": "Verse 1",
        "slides": [
          [
            "Amazing [G]grace, how [C]sweet the [G]sound",
            "That saved a wretch like [D]me"
          ],
          [
            "I once was lost, but now am found",
            [{"text": "Was blind, but "}, {"chord": "D"}, {"text": "now", "style": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11"}, {"text": " I see", "i": true}]
          ]
        ]
      },
      {
        "id": "v2",
        "type": "verse",
        "label": "Verse 2",
        "slides": [
          [
            "'Twas [G]grace that taught my [C]heart to [G]fear",
            "And grace my fears re[D]lieved"
          ]
        ]
      }
    ],
    "variations": [
      {
        "id": "default",
        "name": "Default",
        "order": [
          "v1",
          "v2"
        ]
      },
      {
        "id": "youth",
        "name": "Youth band",
        "order": [
          "v1",
          "v2",
          "v1"
        ],
        "key": "A",
        "languages": [
          "en",
          "es"
        ]
      },
      {
        "id": "short",
        "name": "Short",
        "order": [
          "v1"
        ],
        "overrides": {
          "v1": {
            "slides": [
              [
                "Amazing [G]grace, how [C]sweet the [G]sound",
                "That saved a [D]soul like me"
              ]
            ]
          }
        }
      }
    ],
    "translations": {
      "es": {
        "v1": {
          "slides": [
            [
              "Sublime [G]gracia del [C]Señor",
              "Que a mí, pe[G]cador, sal[D]vó"
            ]
          ]
        }
      }
    }
  },
  "styleFallbacks": {
    "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a11": {
      "name": "Emphasis",
      "i": true,
      "color": "#F5C542"
    }
  },
  "assets": []
}
