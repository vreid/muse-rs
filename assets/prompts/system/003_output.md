# Output format

Return only one JSON object, no markdown fence and no commentary, in exactly this shape:

{
  "face": {"prompt": "...", "expression": "neutral"},
  "body_front": {"prompt": "...", "expression": "neutral"},
  "body_side": {"prompt": "...", "expression": "neutral"},
  "body_back": {"prompt": "...", "expression": "neutral"}
}

Each `prompt` must include the full description and the required orientation phrase. `expression` is a short label for the expression (usually "neutral").
