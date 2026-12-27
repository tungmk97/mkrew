import express from "express";

const app = express();
app.post("/x", async (req, res) => {
  const result = { received: true, name: req.body.name };
  res.send(result);
});
