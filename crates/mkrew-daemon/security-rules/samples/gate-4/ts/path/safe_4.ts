import express from "express";
import path from "node:path";

export const downloads = express.Router();

downloads.get("/exports/:name", (req, res) => {
  res.sendFile(req.params.name, { root: "/var/app/exports", dotfiles: "deny" }, (error) => {
    if (error && !res.headersSent) {
      res.status(404).json({ error: "not found" });
    }
  });
});

downloads.get("/manual", (_req, res) => {
  res.sendFile(path.join(__dirname, "assets", "manual.pdf"));
});
