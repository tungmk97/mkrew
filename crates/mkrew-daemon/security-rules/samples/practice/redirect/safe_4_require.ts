const express = require("express");
const app = express();
const SITES: Record<string, string> = { docs: "https://docs.example.com" };
app.get("/out", (req: any, res: any) => {
  res.redirect(302, SITES[req.query.site] ?? "/");
});
