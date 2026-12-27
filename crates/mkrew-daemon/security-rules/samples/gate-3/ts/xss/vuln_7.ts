import express from "express";

const app = express();

app.get("/search", (req, res) => {
  const q = String(req.query.q ?? "");
  if (q.includes("<script>")) {
    console.warn("suspicious search", q);
  }
  res.send(`<h1>No results for ${q}</h1><a href="/">Back</a>`);
});

export default app;
