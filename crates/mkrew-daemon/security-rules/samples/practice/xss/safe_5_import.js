import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;");
  res.send(`<p>${esc(req.query.q)}</p>`);
});
