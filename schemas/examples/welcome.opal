{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a14",
  "kind": "slides",
  "title": "Welcome",
  "created": "2026-11-29T09:00:00+11:00",
  "modified": "2026-11-29T09:15:00+11:00",
  "core": {},
  "metadata": {
    "org.mychurch:campus": "South"
  },
  "content": {
    "language": "en",
    "sections": [
      {
        "id": "welcome",
        "type": "other",
        "label": "Welcome",
        "slides": [
          [
            "Welcome to church!",
            "We're glad you're here"
          ]
        ]
      },
      {
        "id": "notices",
        "type": "other",
        "label": "Notices",
        "slides": [
          [
            "Morning tea after the service",
            "in the hall"
          ],
          [
            [{"text": "Kids' club", "b": true}, {"text": " meets on Fridays at 4 pm"}]
          ]
        ]
      },
      {
        "id": "wifi",
        "type": "other",
        "label": "Wi-Fi",
        "slides": [
          [
            "Wi-Fi: Guest \\[ask at the desk]",
            "Password on the noticeboard"
          ]
        ]
      }
    ],
    "variations": [
      {
        "id": "default",
        "name": "Everything",
        "order": [
          "welcome",
          "notices",
          "wifi",
          "welcome"
        ]
      },
      {
        "id": "short",
        "name": "Welcome only",
        "order": [
          "welcome"
        ],
        "languages": [
          "en",
          "zh-Hans"
        ]
      }
    ],
    "translations": {
      "zh-Hans": {
        "welcome": {
          "slides": [
            [
              "欢迎来到教会！",
              "很高兴你来了"
            ]
          ]
        }
      }
    }
  },
  "theme": {
    "ref": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a17",
    "overrides": {
      "layers": {
        "lyrics": {
          "format": {
            "weight": 600
          }
        }
      },
      "sections": {
        "wifi": {
          "layers": {
            "logo": {
              "hidden": true
            }
          },
          "slides": {
            "0": {
              "transition": {
                "type": "cut"
              },
              "layers": {
                "lyrics": {
                  "format": {
                    "size": 0.06,
                    "color": "#2F6F73"
                  }
                }
              }
            }
          }
        }
      }
    }
  },
  "styleFallbacks": {},
  "assets": []
}
