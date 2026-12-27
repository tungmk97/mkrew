import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const next = PAGES.includes(req.query.next) ? req.query.next : "/";
  res.redirect(next);
});
