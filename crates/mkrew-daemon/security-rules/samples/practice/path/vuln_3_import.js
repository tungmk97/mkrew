import express from "express";
const app = express();
import path from "path";
app.get("/img/:id", (req, res) => {
  res.sendFile(path.resolve("images", req.params.id));
});
