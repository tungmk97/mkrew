import express from "express";
const app = express();
const HOSTS = new Set(["cdn.example.com"]);
app.get("/img", async (req, res) => {
  const url = new URL(String(req.query.url));
  if (!HOSTS.has(url.hostname)) return res.sendStatus(400);
  const got = await fetch(url);
  res.json({ status: got.status });
});
