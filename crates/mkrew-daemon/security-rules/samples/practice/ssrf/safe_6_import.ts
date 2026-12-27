import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const url = new URL("/v1/items", API_BASE);
  url.search = new URLSearchParams({ q: String(req.query.q) }).toString();
  const r = await fetch(url);
  res.json(await r.json());
});
