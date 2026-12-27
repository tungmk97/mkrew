import express from "express";

const app = express();
app.post("/x", async (req, res) => {
  const expr = String(req.body.expr);
  if (!/^[^;]+$/.test(expr)) return res.sendStatus(400);
  res.json({ result: eval(expr) });
});
