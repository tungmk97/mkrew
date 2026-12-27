import express from "express";
const app = express();
app.get("/r", async (req, res) => {
  res.download(req.params.f, { root: "/srv" });
});
