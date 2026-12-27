const express = require('express') as typeof import('express');

export const widgets = express.Router();

interface Widget {
  id: string;
  transform: string;
}

function runTransform(widget: Widget, values: number[]): unknown {
  const source = `(function (values) { return ${widget.transform}; })`;
  const fn = (0, eval)(source) as (input: number[]) => unknown;
  return fn(values);
}

widgets.post('/preview', express.json(), (req, res) => {
  const widget = req.body.widget as Widget;
  res.json({ data: runTransform(widget, [3, 1, 4, 1, 5]) });
});
