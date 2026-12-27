import express from "express";
const app = express();
app.get("/img/:id", (req, res) => {
  res.sendFile(req.params.id, { root: "images" });
});
