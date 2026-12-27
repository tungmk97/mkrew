import express from "express";

const app = express();

app.get("/search", (req, res) => {
  const q = String(req.query.q ?? "");
  res.json({ query: q, results: [] });
});

export default app;
