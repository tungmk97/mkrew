const express = require("express");
const app = express();
const TARGETS: Record<string, string> = { eu: "https://eu.example.com", us: "https://us.example.com" };
app.get("/r", async (req: any, res: any) => {
  const got = await fetch(TARGETS[req.query.region]);
  res.json({ status: got.status });
});
