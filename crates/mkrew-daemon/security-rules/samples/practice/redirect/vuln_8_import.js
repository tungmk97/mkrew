import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  res.location(req.query.to);
  res.status(302).end();
});
