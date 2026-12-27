import express from "express";
const app = express();
const PAGES = ["/home", "/cart"];
app.get("/go", (req, res) => {
  const to = String(req.query.to);
  res.redirect(PAGES.includes(to) ? to : "/home");
});
