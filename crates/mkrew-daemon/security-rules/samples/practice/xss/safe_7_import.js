import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  res.set("Content-Type", "text/plain").send(String(req.query.q));
});
