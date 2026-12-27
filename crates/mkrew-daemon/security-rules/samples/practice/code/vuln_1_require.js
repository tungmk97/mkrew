const express = require("express");
const app = express();
app.post("/calc", (req, res) => {
  const run = new Function("x", "return " + req.body.formula);
  res.json({ value: run(2) });
});
