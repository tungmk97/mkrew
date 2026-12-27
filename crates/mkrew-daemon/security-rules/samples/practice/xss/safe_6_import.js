import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  res.type("text/plain");
  res.send(req.query.q);
});
