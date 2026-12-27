import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const u = new URL(String(req.query.u));
  if (u.hostname !== "app.x.com") {
    return res.redirect("/");
  }
  res.redirect(u.toString());
});
