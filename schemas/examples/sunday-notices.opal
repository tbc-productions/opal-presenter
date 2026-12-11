{
  "format": "opal-item",
  "version": 1,
  "id": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a31",
  "kind": "loop",
  "title": "Sunday notices",
  "created": "2026-12-05T09:00:00+11:00",
  "modified": "2026-12-05T09:00:00+11:00",
  "core": {},
  "metadata": {},
  "content": {
    "defaults": {
      "seconds": 8,
      "transition": {
        "type": "fade",
        "duration": 0.6
      }
    },
    "repeat": {
      "times": 3,
      "then": "next"
    },
    "items": [
      {"id": "i1", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a14", "title": "Welcome"},
      {"id": "i2", "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a15", "title": "Sunrise loop", "seconds": 12, "sound": false},
      {
        "id": "i3",
        "item": "0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a30",
        "title": "Before the service",
        "transition": {
          "type": "slide",
          "duration": 0.4
        },
        "endsLoop": true
      }
    ]
  },
  "styleFallbacks": {},
  "assets": []
}
