{
  "format": "solidcraft/57",
  "format_pending": [
    "extrude-to-object-keeps-picked-placements",
    "plane-at-angle-follows-named-axis"
  ],
  "name": "bracket.sc",
  "units": "mm",
  "params": [],
  "features": [
    {
      "id": 1,
      "name": "Sketch1",
      "suppressed": false,
      "type": "sketch",
      "plane": {
        "type": "origin",
        "name": "XY"
      },
      "sketch": {
        "points": [
          {
            "id": "origin",
            "pos": [
              0.0,
              0.0
            ],
            "fixed": true
          },
          {
            "id": "p1",
            "pos": [
              0.0,
              0.0
            ],
            "fixed": false
          },
          {
            "id": "p2",
            "pos": [
              80.0,
              0.0
            ],
            "fixed": false
          },
          {
            "id": "p3",
            "pos": [
              80.0,
              40.0
            ],
            "fixed": false
          },
          {
            "id": "p4",
            "pos": [
              0.0,
              40.0
            ],
            "fixed": false
          },
          {
            "id": "c1.center",
            "pos": [
              15.0,
              20.0
            ],
            "fixed": false
          },
          {
            "id": "c2.center",
            "pos": [
              65.0,
              20.0
            ],
            "fixed": false
          }
        ],
        "curves": [
          {
            "id": "l1",
            "type": "line",
            "a": 1,
            "b": 2,
            "construction": false
          },
          {
            "id": "l2",
            "type": "line",
            "a": 2,
            "b": 3,
            "construction": false
          },
          {
            "id": "l3",
            "type": "line",
            "a": 3,
            "b": 4,
            "construction": false
          },
          {
            "id": "l4",
            "type": "line",
            "a": 4,
            "b": 1,
            "construction": false
          },
          {
            "id": "c1",
            "type": "circle",
            "c": 5,
            "r": 5.0,
            "construction": false
          },
          {
            "id": "c2",
            "type": "circle",
            "c": 6,
            "r": 5.0,
            "construction": false
          }
        ],
        "constraints": [
          {
            "id": "k1",
            "type": "horizontal",
            "l": 0
          },
          {
            "id": "k2",
            "type": "horizontal",
            "l": 2
          },
          {
            "id": "k3",
            "type": "vertical",
            "l": 1
          },
          {
            "id": "k4",
            "type": "vertical",
            "l": 3
          },
          {
            "id": "k5",
            "type": "coincident",
            "p": 0,
            "q": 1
          }
        ],
        "counters": {
          "c": 2,
          "k": 5,
          "l": 4,
          "p": 4
        }
      }
    },
    {
      "id": 2,
      "name": "Extrude1",
      "suppressed": false,
      "body_names": [
        "Body1"
      ],
      "param_names": [
        "d1"
      ],
      "type": "extrude",
      "sketch": 1,
      "profiles": {
        "type": "curves",
        "loops": [
          [
            "l1",
            "l2",
            "l3",
            "l4"
          ]
        ]
      },
      "extent": {
        "distance": "10 mm",
        "convention": "total_distance",
        "direction": "positive"
      },
      "operation": "new_body"
    }
  ],
  "next_id": 3,
  "reserved_body_names": [
    "Body1"
  ],
  "next_component_color_index": 0
}