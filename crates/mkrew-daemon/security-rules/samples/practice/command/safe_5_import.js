import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  const allowed = ["a", "b"];
  const n = req.query.n;
  if (allowed.indexOf(n) === -1) return res.sendStatus(400);
  exec("run " + n);
});
