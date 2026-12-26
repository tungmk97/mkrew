import express from "express";
const app = express();
import https from "https";
app.get("/ping", (req, res) => {
  https.get(`https://${req.query.host}/health`, (r) => res.json({ s: r.statusCode }));
});
