import express from "express";
const app = express();
import vm from "vm";
app.get("/run", (req, res) => {
  res.json({ value: vm.runInNewContext("n * 2", { n: Number(req.query.n) }) });
});
