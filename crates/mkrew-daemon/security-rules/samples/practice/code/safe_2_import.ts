import express from "express";
const app = express();
const OPS: Record<string, (a: number) => number> = { double: (a) => a * 2 };
app.post("/run", (req, res) => {
  const op = OPS[req.body.op];
  res.json({ value: op ? op(Number(req.body.n)) : null });
});
