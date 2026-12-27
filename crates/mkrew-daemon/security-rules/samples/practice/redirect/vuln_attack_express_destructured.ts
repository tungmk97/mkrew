import express from "express";

const app = express();
app.get("/out", ({ query }, res) => {
  res.redirect(query.to as string);
});
