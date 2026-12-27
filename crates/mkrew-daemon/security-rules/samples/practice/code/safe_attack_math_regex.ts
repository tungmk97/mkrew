import express from "express";

const app = express();
app.post("/x", async (req, res) => {
  const expr = String(req.body.expr);
  if (!expr.match(/^[0-9+\-*/() ]+$/)) return res.sendStatus(400);
  res.json({ result: Function(`"use strict"; return (${expr})`)() });
});
